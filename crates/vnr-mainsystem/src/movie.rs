//! `Movie` (`func_Movie`, `0x1001a7a0`; `Movie.mod`): an AVI in the game
//! folder (`OPEN.avi`, Indeo 5 at 640 × 480 with Microsoft ADPCM sound),
//! decoded by the `indeo` crate from VNTools-rs. With `CGWINDOW` at 1, the
//! shipped setting, it fills the screen. A click ends it (state 0xfa).
//!
//! The sound plays on its own channel and is the clock; without sound the
//! game's frame counter is.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use indeo::{Avi, Decoder};
use vnr_core::audio::SAMPLE_RATE;
use vnr_core::{Canvas, Clip, Color, Mixer, Sprite};

/// A movie being played.
pub struct Movie {
    avi: Avi<BufReader<File>>,
    decoder: Decoder,
    frames: usize,
    frame_micros: u64,
    next: usize,
    picture: Option<Sprite>,
    sound: Option<Arc<Clip>>,
    started: u64,
}

impl Movie {
    /// Opens `name` from the game folder.
    pub fn open(root: &Path, name: &str) -> Result<Self, String> {
        let path =
            vnr_core::resolve_ci(root, name).ok_or_else(|| format!("movie {name} not found"))?;
        let mut avi = Avi::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let video = avi
            .video()
            .ok_or_else(|| format!("{}: no video", path.display()))?;
        if !video.codec.eq_ignore_ascii_case(b"IV50") {
            return Err(format!(
                "{}: codec {} is not supported",
                path.display(),
                String::from_utf8_lossy(&video.codec)
            ));
        }
        let (frames, frame_micros) = (video.frame_count(), video.frame_micros().max(1));
        let sound = match avi.audio().cloned() {
            Some(a) if a.sample_rate == SAMPLE_RATE && a.channels <= 2 => {
                let data = avi.read_audio().map_err(|e| e.to_string())?;
                match a.decode(&data) {
                    Ok(samples) if a.channels == 2 => {
                        let even = samples.len() & !1;
                        Some(Arc::new(Clip::stereo(samples[..even].to_vec())))
                    }
                    Ok(samples) => Some(Arc::new(Clip::mono(&samples))),
                    Err(e) => {
                        eprintln!("{}: {e}", path.display());
                        None
                    }
                }
            }
            _ => None,
        };
        Ok(Self {
            avi,
            decoder: Decoder::new(),
            frames,
            frame_micros,
            next: 0,
            picture: None,
            sound,
            started: 0,
        })
    }

    /// Starts the sound and the clock at game frame `now`.
    pub fn start(&mut self, mixer: Option<&Mixer>, channel: usize, volume: u16, now: u64) {
        self.started = now;
        if let (Some(mixer), Some(sound)) = (mixer, &self.sound) {
            mixer.play(channel, sound.clone(), volume);
        }
    }

    /// Decodes up to the frame for the current time; `false` once over.
    pub fn advance(&mut self, mixer: Option<&Mixer>, channel: usize, now: u64) -> bool {
        let micros = match (&self.sound, mixer) {
            (Some(_), Some(mixer)) => match mixer.position(channel) {
                Some(position) => position as u64 * 1_000_000 / u64::from(SAMPLE_RATE),
                None => return false,
            },
            _ => now.saturating_sub(self.started) * 1_000_000 / u64::from(vnr_core::FPS),
        };
        let wanted = ((micros / self.frame_micros) as usize).min(self.frames.saturating_sub(1));
        let mut changed = false;
        while self.next <= wanted {
            let packet = match self.avi.read_video(self.next) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("movie: {e}");
                    return false;
                }
            };
            self.next += 1;
            if let Err(e) = self.decoder.decode(&packet) {
                eprintln!("movie frame {}: {e}", self.next - 1);
                return false;
            }
            changed = true;
        }
        if changed && let Ok(frame) = self.decoder.decode(&[]) {
            self.picture = Some(Sprite::from_rgba(
                frame.width as u32,
                frame.height as u32,
                frame.to_rgba(),
            ));
        }
        micros < self.frames as u64 * self.frame_micros
    }

    /// The last frame decoded.
    pub fn picture(&self) -> Option<&Sprite> {
        self.picture.as_ref()
    }

    /// Draws the picture at its own size, centred, over what is drawn.
    pub fn draw_centred(&self, canvas: &mut Canvas) {
        if let Some(p) = &self.picture {
            let x = (canvas.width() as i32 - p.width as i32) / 2;
            let y = (canvas.height() as i32 - p.height as i32) / 2;
            canvas.draw(p, x, y, 255);
        }
    }

    /// Draws the picture over the whole screen.
    pub fn draw(&self, canvas: &mut Canvas) {
        canvas.clear(Color::BLACK);
        if let Some(p) = &self.picture {
            canvas.draw_sprite_scaled(p, 0, 0, canvas.width(), canvas.height());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decodes the first 20 s of `OPEN.avi` and its whole sound (needs
    /// `MAINSYSTEM_GAME_DIR`; a picture goes to `MAINSYSTEM_SHOTS`).
    #[test]
    fn the_opening_plays() {
        let Some(dir) = std::env::var_os("MAINSYSTEM_GAME_DIR") else {
            eprintln!("MAINSYSTEM_GAME_DIR not set, skipping");
            return;
        };
        let mut movie = Movie::open(Path::new(&dir), "OPEN.avi").unwrap();
        assert!(movie.sound.is_some(), "the ADPCM sound is decoded");
        movie.start(None, 0, 0, 0);
        assert!(movie.advance(None, 0, 20 * u64::from(vnr_core::FPS)));
        let p = movie.picture.as_ref().unwrap();
        assert_eq!((p.width, p.height), (640, 480));
        if let Some(shots) = std::env::var_os("MAINSYSTEM_SHOTS") {
            let mut canvas = Canvas::new(800, 600);
            movie.draw(&mut canvas);
            canvas
                .save_png(&Path::new(&shots).join("movie.png"))
                .unwrap();
        }
    }
}
