//! MIDI music, synthesized with a SoundFont as it plays.
//!
//! A game turns its music format into a [`Song`] (timed channel messages
//! and tempo changes); [`stream`] makes a [`Stream`] that the
//! [`Mixer`](crate::Mixer) plays like any clip, so volume, fades and
//! pausing work the same. The synthesizer is
//! [rustysynth](https://github.com/sinshu/rustysynth).
//!
//! The SoundFont is looked up once (see [`soundfont_path`]); without one
//! the games run without music.

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

use crate::audio::{SAMPLE_RATE, Stream};

/// Tempo until the song sets one: 120 beats per minute.
pub const DEFAULT_TEMPO: u32 = 500_000;

/// The SoundFont shipped with the release packages.
pub const BUNDLED_SOUNDFONT: &str = "GeneralUser-GS.sf2";

/// Environment variable that names a `.sf2` file to use instead.
pub const SOUNDFONT_VAR: &str = "VNR_SOUNDFONT";

/// How long notes may ring after a song that does not loop ends.
const TAIL_FRAMES: u64 = SAMPLE_RATE as u64;

/// Most frames synthesized in one go (the synthesizer's scratch buffers).
const CHUNK_FRAMES: usize = 1024;

/// One MIDI event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// A channel message: status `0x80..=0xEF` and its data bytes (`data2`
    /// is 0 for messages with one).
    Channel { status: u8, data1: u8, data2: u8 },
    /// Tempo change, in µs per quarter note.
    Tempo(u32),
}

/// A piece of music: one track of timed events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    /// Ticks per quarter note.
    pub division: u16,
    /// Each event with the ticks since the previous one.
    pub events: Vec<(u32, Message)>,
    /// Ticks from the last event to the end of the song. Looping songs
    /// start over right after the last event, without them.
    pub end_delta: u32,
}

impl Song {
    /// Reads a Standard MIDI File (format 0, or format 1 with its tracks
    /// merged). Keeps channel messages and tempo changes; other meta
    /// events and SysEx are skipped. Time code divisions are refused.
    pub fn from_smf(data: &[u8]) -> Result<Self, String> {
        let mut at = 0usize;
        let chunk = |at: &mut usize| -> Option<(&[u8], &[u8])> {
            let tag = data.get(*at..*at + 4)?;
            let len = u32::from_be_bytes(data.get(*at + 4..*at + 8)?.try_into().ok()?) as usize;
            let body = data.get(*at + 8..at.checked_add(8 + len)?)?;
            *at += 8 + len;
            Some((tag, body))
        };
        let header = match chunk(&mut at) {
            Some((b"MThd", body)) if body.len() >= 6 => body,
            _ => return Err("not a MIDI file".into()),
        };
        let format = u16::from_be_bytes([header[0], header[1]]);
        let division = u16::from_be_bytes([header[4], header[5]]);
        if format > 1 {
            return Err(format!("MIDI format {format} is not supported"));
        }
        if division & 0x8000 != 0 || division == 0 {
            return Err("MIDI time code divisions are not supported".into());
        }
        // Every event at its absolute tick, in track order.
        let mut events: Vec<(u64, Message)> = Vec::new();
        let mut end = 0u64;
        while at < data.len() {
            let (tag, body) = chunk(&mut at).ok_or("truncated MIDI file")?;
            if tag == b"MTrk" {
                end = end.max(read_track(body, &mut events)?);
            }
        }
        // Stable: at the same tick, earlier tracks and events come first.
        events.sort_by_key(|&(tick, _)| tick);
        let mut last = 0u64;
        let events = events
            .into_iter()
            .map(|(tick, message)| {
                let delta = (tick - last) as u32;
                last = tick;
                (delta, message)
            })
            .collect();
        Ok(Self {
            division,
            events,
            end_delta: end.saturating_sub(last) as u32,
        })
    }
}

/// Reads one `MTrk` body into `out` with absolute ticks; returns the tick
/// of its end.
fn read_track(body: &[u8], out: &mut Vec<(u64, Message)>) -> Result<u64, String> {
    let bad = || "truncated MIDI track".to_string();
    let mut i = 0usize;
    let mut tick = 0u64;
    let mut running = 0u8;
    let mut byte = |i: &mut usize| -> Result<u8, String> {
        let b = *body.get(*i).ok_or_else(bad)?;
        *i += 1;
        Ok(b)
    };
    let varlen = |i: &mut usize, byte: &mut dyn FnMut(&mut usize) -> Result<u8, String>| {
        let mut value = 0u64;
        for _ in 0..4 {
            let b = byte(i)?;
            value = (value << 7) | u64::from(b & 0x7f);
            if b & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("bad MIDI length".to_string())
    };
    while i < body.len() {
        tick += varlen(&mut i, &mut byte)?;
        let mut status = byte(&mut i)?;
        match status {
            0xff => {
                let kind = byte(&mut i)?;
                let len = varlen(&mut i, &mut byte)? as usize;
                let data = body.get(i..i + len).ok_or_else(bad)?;
                i += len;
                match kind {
                    0x2f => return Ok(tick),
                    0x51 if len == 3 => {
                        let tempo = u32::from_be_bytes([0, data[0], data[1], data[2]]);
                        out.push((tick, Message::Tempo(tempo)));
                    }
                    _ => {}
                }
            }
            0xf0 | 0xf7 => {
                let len = varlen(&mut i, &mut byte)? as usize;
                i = i
                    .checked_add(len)
                    .filter(|&e| e <= body.len())
                    .ok_or_else(bad)?;
            }
            _ => {
                let data1 = if status < 0x80 {
                    // Running status: this byte is the first data byte.
                    if running == 0 {
                        return Err("MIDI data without a status".into());
                    }
                    let data1 = status;
                    status = running;
                    data1
                } else {
                    running = status;
                    byte(&mut i)?
                };
                let data2 = match status & 0xf0 {
                    0xc0 | 0xd0 => 0,
                    _ => byte(&mut i)?,
                };
                out.push((
                    tick,
                    Message::Channel {
                        status,
                        data1,
                        data2,
                    },
                ));
            }
        }
    }
    Ok(tick)
}

/// Plays a [`Song`]'s events against the clock of the output, in frames.
#[derive(Debug)]
struct Sequencer {
    song: Arc<Song>,
    looping: bool,
    /// Next event to play.
    index: usize,
    /// When it plays, in frames from the start (fractional, so that
    /// rounding does not add up).
    next_at: f64,
    /// Frames played.
    now: u64,
    /// µs per quarter note.
    tempo: u32,
    /// When the song ends (without looping), once the last event played.
    end_at: Option<f64>,
}

impl Sequencer {
    fn new(song: Arc<Song>, looping: bool) -> Self {
        // A loop that takes no time would never let the clock move.
        let looping = looping && song.events.iter().any(|e| e.0 > 0);
        let mut seq = Self {
            song,
            looping,
            index: 0,
            next_at: 0.0,
            now: 0,
            tempo: DEFAULT_TEMPO,
            end_at: None,
        };
        seq.next_at = seq.ticks(seq.delta(0));
        if seq.song.events.is_empty() {
            seq.end_at = Some(seq.ticks(seq.song.end_delta));
        }
        seq
    }

    fn delta(&self, index: usize) -> u32 {
        self.song.events.get(index).map_or(0, |e| e.0)
    }

    /// `ticks` at the current tempo, in frames.
    fn ticks(&self, ticks: u32) -> f64 {
        let division = f64::from(self.song.division.max(1));
        f64::from(ticks) * f64::from(self.tempo) * f64::from(SAMPLE_RATE) / (1e6 * division)
    }

    /// The next event if it is due now.
    fn pop_due(&mut self) -> Option<Message> {
        if self.end_at.is_some() || self.next_at > self.now as f64 {
            return None;
        }
        let message = self.song.events[self.index].1;
        if let Message::Tempo(tempo) = message {
            self.tempo = tempo.max(1);
        }
        self.index += 1;
        if self.index == self.song.events.len() {
            if self.looping {
                self.index = 0;
                self.tempo = DEFAULT_TEMPO;
            } else {
                self.end_at = Some(self.next_at + self.ticks(self.song.end_delta));
                return Some(message);
            }
        }
        self.next_at += self.ticks(self.delta(self.index));
        Some(message)
    }

    /// Frames until the next event (or the end), at least 1.
    fn frames_to_next(&self) -> u64 {
        let at = self.end_at.unwrap_or(self.next_at);
        (at - self.now as f64).ceil().max(1.0) as u64
    }

    fn advance(&mut self, frames: u64) {
        self.now += frames;
    }

    /// Frames played past the end of a song that does not loop.
    fn past_end(&self) -> Option<u64> {
        self.end_at
            .filter(|&end| self.now as f64 >= end)
            .map(|end| self.now - end.ceil() as u64)
    }
}

/// A [`Song`] played by a synthesizer.
pub struct MidiStream {
    synth: Synthesizer,
    seq: Sequencer,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl MidiStream {
    /// A stream of `song` with `font`.
    pub fn new(font: &Arc<SoundFont>, song: Arc<Song>, looping: bool) -> Result<Self, String> {
        let settings = SynthesizerSettings::new(SAMPLE_RATE as i32);
        let synth = Synthesizer::new(font, &settings).map_err(|e| e.to_string())?;
        Ok(Self {
            synth,
            seq: Sequencer::new(song, looping),
            left: vec![0.0; CHUNK_FRAMES],
            right: vec![0.0; CHUNK_FRAMES],
        })
    }

    fn send(&mut self, message: Message) {
        if let Message::Channel {
            status,
            data1,
            data2,
        } = message
        {
            self.synth.process_midi_message(
                i32::from(status & 0x0F),
                i32::from(status & 0xF0),
                i32::from(data1),
                i32::from(data2),
            );
        }
    }
}

impl Stream for MidiStream {
    fn fill(&mut self, out: &mut [i16]) -> bool {
        let frames = out.len() / 2;
        let mut done = 0;
        while done < frames {
            while let Some(message) = self.seq.pop_due() {
                self.send(message);
            }
            let n = (frames - done)
                .min(CHUNK_FRAMES)
                .min(usize::try_from(self.seq.frames_to_next()).unwrap_or(usize::MAX));
            let (left, right) = (&mut self.left[..n], &mut self.right[..n]);
            self.synth.render(left, right);
            for (i, (l, r)) in left.iter().zip(right.iter()).enumerate() {
                let at = (done + i) * 2;
                out[at] = to_i16(*l);
                out[at + 1] = to_i16(*r);
            }
            self.seq.advance(n as u64);
            done += n;
        }
        self.seq.past_end().is_none_or(|past| past < TAIL_FRAMES)
    }
}

fn to_i16(sample: f32) -> i16 {
    (sample * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16
}

/// Where the SoundFont is: the file named by [`SOUNDFONT_VAR`], else the
/// first `.sf2` in `<user data>/soundfonts`, else the one the release
/// ships (see [`crate::bundled_dirs`]).
pub fn soundfont_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(SOUNDFONT_VAR).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let user = crate::user_data_dir().map(|d| d.join("soundfonts"));
    if let Some(found) = user.and_then(|dir| first_sf2(&dir)) {
        return Some(found);
    }
    crate::bundled_dirs("soundfonts")
        .into_iter()
        .map(|dir| dir.join(BUNDLED_SOUNDFONT))
        .find(|p| p.is_file())
}

fn first_sf2(dir: &std::path::Path) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sf2")))
        .collect();
    files.sort();
    files.into_iter().next()
}

/// Reads a SoundFont file.
pub fn load_soundfont(path: &std::path::Path) -> Result<Arc<SoundFont>, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    SoundFont::new(&mut BufReader::new(file))
        .map(Arc::new)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The SoundFont, read on first use (see [`soundfont_path`]). `None`, said
/// once on stderr, when there is none or it does not load.
pub fn soundfont() -> Option<Arc<SoundFont>> {
    static FONT: OnceLock<Option<Arc<SoundFont>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let Some(path) = soundfont_path() else {
            eprintln!(
                "no SoundFont found: music is off (put a .sf2 in the soundfonts folder, or set {SOUNDFONT_VAR})"
            );
            return None;
        };
        load_soundfont(&path)
            .map_err(|e| eprintln!("SoundFont not loaded, music is off: {e}"))
            .ok()
    })
    .clone()
}

/// A stream of `song` with the SoundFont, if there is one.
pub fn stream(song: Arc<Song>, looping: bool) -> Option<Box<dyn Stream>> {
    let font = soundfont()?;
    match MidiStream::new(&font, song, looping) {
        Ok(stream) => Some(Box::new(stream)),
        Err(e) => {
            eprintln!("music not played: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(delta: u32, on: bool) -> (u32, Message) {
        let message = Message::Channel {
            status: if on { 0x90 } else { 0x80 },
            data1: 60,
            data2: 100,
        };
        (delta, message)
    }

    /// Plays `seq` for `frames`, returning when each message came.
    fn run(seq: &mut Sequencer, frames: u64) -> Vec<(u64, Message)> {
        let mut out = Vec::new();
        while seq.now < frames {
            while let Some(m) = seq.pop_due() {
                out.push((seq.now, m));
            }
            let n = seq.frames_to_next().min(frames - seq.now);
            seq.advance(n);
        }
        out
    }

    #[test]
    fn times_events_by_the_tempo() {
        // 480 ticks per beat at 120 BPM: a beat is 22 050 frames.
        let song = Song {
            division: 480,
            events: vec![
                note(0, true),
                note(480, false),
                (0, Message::Tempo(250_000)),
                note(480, true),
            ],
            end_delta: 960,
        };
        let mut seq = Sequencer::new(Arc::new(song), false);
        let times: Vec<u64> = run(&mut seq, 60_000).iter().map(|e| e.0).collect();
        assert_eq!(times, [0, 22_050, 22_050, 33_075]);
        // The end comes 960 ticks at the new tempo after the last event.
        assert_eq!(seq.past_end(), Some(60_000 - 55_125));
    }

    #[test]
    fn reads_a_standard_midi_file() {
        let track: &[u8] = &[
            0x00, 0xff, 0x03, 0x02, b'h', b'i', // name, skipped
            0x00, 0xff, 0x51, 0x03, 0x03, 0xd0, 0x90, // tempo 250 000
            0x00, 0x90, 60, 100, // note on
            0x83, 0x60, 60, 0, // running status, 480 ticks later
            0x00, 0xc0, 5, // program change: one data byte
            0x60, 0xff, 0x2f, 0x00, // end 96 ticks later
        ];
        let mut smf = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
        smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
        smf.extend_from_slice(track);
        let song = Song::from_smf(&smf).unwrap();
        assert_eq!(song.division, 480);
        let on = |data2| Message::Channel {
            status: 0x90,
            data1: 60,
            data2,
        };
        let program = Message::Channel {
            status: 0xc0,
            data1: 5,
            data2: 0,
        };
        assert_eq!(
            song.events,
            [
                (0, Message::Tempo(250_000)),
                (0, on(100)),
                (480, on(0)),
                (0, program)
            ]
        );
        assert_eq!(song.end_delta, 96);
        assert!(Song::from_smf(b"RIFF").is_err());
        assert!(Song::from_smf(&smf[..smf.len() - 3]).is_err());
    }

    #[test]
    fn loops_without_the_end_delta() {
        let song = Song {
            division: 480,
            events: vec![note(240, true), note(480, false)],
            end_delta: 100_000,
        };
        let mut seq = Sequencer::new(Arc::new(song), true);
        let times: Vec<u64> = run(&mut seq, 50_000).iter().map(|e| e.0).collect();
        // 240 ticks = 11 025 frames.
        assert_eq!(times, [11_025, 33_075, 44_100]);
        assert_eq!(seq.past_end(), None);
    }

    #[test]
    fn synthesizes_with_a_soundfont() {
        let Some(path) = soundfont_path() else {
            eprintln!("skipped: no SoundFont (set {SOUNDFONT_VAR})");
            return;
        };
        let font = load_soundfont(&path).unwrap();
        let song = Song {
            division: 480,
            events: vec![note(0, true), note(480, false)],
            end_delta: 0,
        };
        let mut stream = MidiStream::new(&font, Arc::new(song), false).unwrap();
        let mut out = vec![0i16; 44_100 * 2];
        assert!(stream.fill(&mut out));
        let peak = out.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 1000, "peak {peak}");
        assert!(out.iter().filter(|s| s.unsigned_abs() >= 32_767).count() < 10);
        // After the note and the tail, the stream ends.
        let mut ended = false;
        for _ in 0..4 {
            if !stream.fill(&mut out) {
                ended = true;
                break;
            }
        }
        assert!(ended);
    }
}
