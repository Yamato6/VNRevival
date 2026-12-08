//! Ogg Vorbis sound, decoded whole into a [`Clip`].
//!
//! Games that ship their sound as Ogg Vorbis (TOPCAT's TCD3 engine, for
//! one) also mark loop points in a comment; [`Ogg::loop_comment`] reads
//! the `lp=start,end` form, and [`Ogg::looping`] turns it into a looping
//! clip.

use std::io::Cursor;

use lewton::inside_ogg::OggStreamReader;

use crate::audio::{Clip, SAMPLE_RATE};

/// A decoded Ogg Vorbis stream.
#[derive(Debug, Clone)]
pub struct Ogg {
    /// Interleaved stereo samples at the mixer's rate.
    samples: Vec<i16>,
    /// The stream's own sample rate.
    pub rate: u32,
    /// The stream's channel count.
    pub channels: u8,
    /// The comments, `NAME=value` as stored.
    pub comments: Vec<String>,
}

impl Ogg {
    /// Decodes a whole stream. Mono becomes stereo and other rates are
    /// resampled to [`SAMPLE_RATE`].
    pub fn decode(data: &[u8]) -> Result<Self, String> {
        let data = with_page_checksums(data);
        let mut reader = OggStreamReader::new(Cursor::new(&data[..])).map_err(|e| e.to_string())?;
        let channels = reader.ident_hdr.audio_channels;
        let rate = reader.ident_hdr.audio_sample_rate;
        if channels == 0 || channels > 2 {
            return Err(format!("{channels} channels"));
        }
        let comments = reader
            .comment_hdr
            .comment_list
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let mut raw = Vec::new();
        while let Some(packet) = reader.read_dec_packet_itl().map_err(|e| e.to_string())? {
            raw.extend_from_slice(&packet);
        }
        let stereo = if channels == 1 {
            raw.iter().flat_map(|&s| [s, s]).collect()
        } else {
            raw
        };
        Ok(Self {
            samples: resample_stereo(&stereo, rate, SAMPLE_RATE),
            rate,
            channels,
            comments,
        })
    }

    /// Length in stereo frames at the stream's own rate.
    pub fn source_frames(&self) -> u64 {
        let frames = self.samples.len() as u64 / 2;
        frames * u64::from(self.rate) / u64::from(SAMPLE_RATE)
    }

    /// The loop of an `lp=start,end` comment, in frames at the stream's
    /// own rate, as TOPCAT's engine reads it: only the first comment
    /// counts; each number is the digits that follow (none = 0); a start
    /// at or past the end of the stream becomes 0 and an end past it
    /// becomes the end. `None` without such a comment.
    pub fn loop_comment(&self) -> Option<(u64, u64)> {
        let first = self.comments.first()?;
        let rest = first.strip_prefix("lp=")?;
        let total = self.source_frames();
        let (a, tail) = leading_number(rest);
        let (b, _) = leading_number(tail.get(1..).unwrap_or(""));
        let start = if a >= total { 0 } else { a };
        Some((start, b.min(total)))
    }

    /// The whole stream, played once.
    pub fn clip(self) -> Clip {
        Clip::stereo(self.samples)
    }

    /// The stream as a looping clip: it plays up to the loop's end, then
    /// again from its start. Without a loop comment, the whole stream
    /// repeats.
    pub fn looping(self) -> Clip {
        let (start, end) = self.loop_comment().unwrap_or((0, self.source_frames()));
        let scale = |f: u64| (f * u64::from(SAMPLE_RATE) / u64::from(self.rate)) as usize;
        let (start, end) = (scale(start), scale(end));
        let mut samples = self.samples;
        if end > start && end * 2 <= samples.len() {
            samples.truncate(end * 2);
        }
        Clip::stereo(samples).looping_from(start)
    }
}

/// A copy of `data` with the checksum of every Ogg page computed again.
///
/// Some games edit the comment page (to add loop points) without fixing
/// its checksum; their own decoders do not check it, but lewton does. The
/// pages are walked as far as they are well formed; the rest is kept.
pub fn with_page_checksums(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    let mut at = 0;
    while out.get(at..at + 4) == Some(b"OggS") {
        let Some(&segments) = out.get(at + 26) else {
            break;
        };
        let table = at + 27;
        let Some(lacing) = out.get(table..table + usize::from(segments)) else {
            break;
        };
        let size =
            27 + usize::from(segments) + lacing.iter().map(|&l| usize::from(l)).sum::<usize>();
        if at + size > out.len() {
            break;
        }
        out[at + 22..at + 26].fill(0);
        let crc = ogg_crc(&out[at..at + size]);
        out[at + 22..at + 26].copy_from_slice(&crc.to_le_bytes());
        at += size;
    }
    out
}

/// The Ogg page checksum: CRC-32 with polynomial `0x04C11DB7`, no
/// reflection, starting from 0.
fn ogg_crc(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, entry) in t.iter_mut().enumerate() {
            let mut r = (i as u32) << 24;
            for _ in 0..8 {
                r = if r & 0x8000_0000 != 0 {
                    (r << 1) ^ 0x04C1_1DB7
                } else {
                    r << 1
                };
            }
            *entry = r;
        }
        t
    });
    bytes.iter().fold(0u32, |c, &b| {
        (c << 8) ^ table[((c >> 24) as u8 ^ b) as usize]
    })
}

/// The decimal number at the start of `s` and what follows it.
fn leading_number(s: &str) -> (u64, &str) {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let value = s[..digits].bytes().fold(0u64, |n, d| {
        n.saturating_mul(10).saturating_add(u64::from(d - b'0'))
    });
    (value, &s[digits..])
}

/// Linear resampling of interleaved stereo samples.
pub fn resample_stereo(samples: &[i16], from: u32, to: u32) -> Vec<i16> {
    if from == to || from == 0 || samples.len() < 4 {
        return samples.to_vec();
    }
    let frames = samples.len() / 2;
    let out_frames = (frames as u64 * u64::from(to) / u64::from(from)) as usize;
    let mut out = Vec::with_capacity(out_frames * 2);
    for i in 0..out_frames {
        let pos = i as u64 * u64::from(from);
        let j = (pos / u64::from(to)) as usize;
        let frac = (pos % u64::from(to)) as i64;
        let next = (j + 1).min(frames - 1);
        for c in 0..2 {
            let a = i64::from(samples[j * 2 + c]);
            let b = i64::from(samples[next * 2 + c]);
            out.push((a + (b - a) * frac / i64::from(to)) as i16);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_comment(comment: &str, frames: usize) -> Ogg {
        Ogg {
            samples: vec![0; frames * 2],
            rate: SAMPLE_RATE,
            channels: 2,
            comments: vec![comment.to_string()],
        }
    }

    #[test]
    fn reads_loop_comments_like_the_engine() {
        assert_eq!(with_comment("lp=10,90", 100).loop_comment(), Some((10, 90)));
        assert_eq!(
            with_comment("lp=100,200", 100).loop_comment(),
            Some((0, 100))
        );
        assert_eq!(with_comment("lp=,", 100).loop_comment(), Some((0, 0)));
        assert_eq!(with_comment("title=x", 100).loop_comment(), None);
    }

    #[test]
    fn a_looping_clip_ends_at_the_loop_end() {
        let clip = with_comment("lp=10,90", 100).looping();
        assert_eq!(clip.frames(), 90);
        assert!(clip.is_looping());
    }

    #[test]
    fn resampling_doubles_the_length() {
        let out = resample_stereo(&[0, 0, 100, 100], 22_050, 44_100);
        assert_eq!(out, vec![0, 0, 50, 50, 100, 100, 100, 100]);
    }
}
