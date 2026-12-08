//! The opening movie, `TITLE.DAT` (`Title_LogoAndMovie`, `0x433b60`;
//! `Movie_Play`, `0x42b3c0`): an MPEG-1 program stream, 640 × 480 video
//! and Layer II sound, decoded by the `mpeg1` crate from VNTools-rs.
//!
//! The original plays it once, the first time the game starts (setting 0
//! marks it seen), at the music volume, and stretches it over the
//! 800 × 600 screen; a click ends it. VNRevival plays it from the scene
//! list of the extras, as Pure Mail's.
//!
//! The sound is decoded whole when the movie opens and is the clock: the
//! picture shown is the one for the sound's position. The video is
//! decoded as it plays, from its elementary stream.

use std::path::Path;
use std::sync::Arc;

use mpeg1::VideoDecoder;
use vnr_core::audio::SAMPLE_RATE;
use vnr_core::{Canvas, Clip, Color, FPS, Mixer, Sprite};

/// The movie's file, next to the executable.
pub const FILE: &str = "TITLE.DAT";

/// Bytes of the video stream given to the decoder at a time.
const CHUNK: usize = 16 * 1024;

/// The opening movie being played.
pub struct Movie {
    video: Vec<u8>,
    /// Bytes of `video` given to the decoder.
    fed: usize,
    decoder: VideoDecoder,
    /// Pictures decoded and not shown yet, in display order.
    ready: std::collections::VecDeque<mpeg1::Frame>,
    /// Pictures shown so far.
    shown: u64,
    frame_rate: f64,
    picture: Option<Sprite>,
    sound: Option<Arc<Clip>>,
    started: u64,
    finished: bool,
}

impl Movie {
    /// Opens `TITLE.DAT` in `root`.
    pub fn open(root: &Path) -> Result<Self, String> {
        let path = vnr_core::resolve_ci(root, FILE).ok_or_else(|| format!("{FILE} not found"))?;
        let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut streams =
            mpeg1::ps::elementary_streams(&data).map_err(|e| format!("{FILE}: {e}"))?;
        let video = streams
            .remove(&0xE0)
            .ok_or_else(|| format!("{FILE}: no video"))?;
        let sound = match mpeg1::audio_samples(&data) {
            Ok(Some((header, samples))) => {
                let stereo = header.mode != 3;
                let pcm: Vec<i16> = samples
                    .iter()
                    .map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16)
                    .collect();
                let pcm = if stereo {
                    pcm
                } else {
                    pcm.iter().flat_map(|&s| [s, s]).collect()
                };
                let pcm = if header.sample_rate == SAMPLE_RATE {
                    pcm
                } else {
                    vnr_core::ogg::resample_stereo(&pcm, header.sample_rate, SAMPLE_RATE)
                };
                Some(Arc::new(Clip::stereo(pcm)))
            }
            Ok(None) => None,
            Err(e) => {
                eprintln!("{FILE}: sound: {e}");
                None
            }
        };
        Ok(Self {
            video,
            fed: 0,
            decoder: VideoDecoder::new(),
            ready: Default::default(),
            shown: 0,
            frame_rate: 30.0,
            picture: None,
            sound,
            started: 0,
            finished: false,
        })
    }

    /// Starts the sound on `channel` at `volume`, and the clock at game
    /// frame `now`.
    pub fn start(&mut self, mixer: Option<&Mixer>, channel: usize, volume: u16, now: u64) {
        self.started = now;
        if let (Some(mixer), Some(sound)) = (mixer, &self.sound) {
            mixer.play(channel, sound.clone(), volume);
        }
    }

    /// The next picture in display order, decoding more of the stream as
    /// needed; `None` at the end.
    fn next_picture(&mut self) -> Option<mpeg1::Frame> {
        loop {
            if let Some(frame) = self.ready.pop_front() {
                return Some(frame);
            }
            if self.finished {
                return None;
            }
            let step = if self.fed < self.video.len() {
                let end = (self.fed + CHUNK).min(self.video.len());
                let step = self.decoder.push(&self.video[self.fed..end]);
                self.fed = end;
                step
            } else {
                self.finished = true;
                self.decoder.finish()
            };
            match step {
                Ok(frames) => self.ready.extend(frames),
                Err(e) => {
                    eprintln!("{FILE}: {e}");
                    self.finished = true;
                }
            }
            if let Some(rate) = self.decoder.sequence().and_then(|s| s.frame_rate()) {
                self.frame_rate = rate;
            }
        }
    }

    /// Decodes up to the picture for the current time. Returns `false`
    /// once the movie is over.
    pub fn advance(&mut self, mixer: Option<&Mixer>, channel: usize, now: u64) -> bool {
        let seconds = match (&self.sound, mixer) {
            (Some(_), Some(mixer)) => match mixer.position(channel) {
                Some(position) => position as f64 / f64::from(SAMPLE_RATE),
                None => return false,
            },
            _ => now.saturating_sub(self.started) as f64 / f64::from(FPS),
        };
        let wanted = (seconds * self.frame_rate) as u64;
        let mut last = None;
        while self.shown <= wanted {
            match self.next_picture() {
                Some(frame) => {
                    self.shown += 1;
                    last = Some(frame);
                }
                None => return self.sound.is_some() && mixer.is_some(),
            }
        }
        if let Some(frame) = last {
            self.picture = Some(Sprite::from_rgba(
                frame.width as u32,
                frame.height as u32,
                frame.to_rgba(),
            ));
        }
        true
    }

    /// Draws the current picture over the whole canvas.
    pub fn draw(&self, canvas: &mut Canvas) {
        canvas.clear(Color::BLACK);
        if let Some(picture) = &self.picture {
            canvas.draw_sprite_scaled(picture, 0, 0, canvas.width(), canvas.height());
        }
    }
}
