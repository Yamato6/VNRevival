//! Pictures and sounds of the packs (`PACK\GRAPHIC.DAT`, `SOUND.DAT`,
//! `VOICE.DAT`), decoded with `overflow-adv3` and kept once read.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use overflow_adv2::anim::{Anim, FrameEncoding};
use overflow_adv2::audio;
use overflow_adv2::image::{Image, PixelFormat};
use overflow_adv3::Pack;
use overflow_adv3::graphic;
use vnr_core::{BackendError, Clip, Color, Sprite};

type PackFile = Pack<BufReader<File>>;

/// A picture and where it goes on the 800 × 600 screen. Sprites decode to
/// the whole screen; they are kept cut to the pixels they cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub sprite: Arc<Sprite>,
    pub x: i32,
    pub y: i32,
}

/// The packs of an install.
pub struct Assets {
    graphic: PackFile,
    sound: Option<PackFile>,
    voice: Option<PackFile>,
    pictures: HashMap<String, Option<Placed>>,
    animations: HashMap<String, Option<Arc<Vec<Placed>>>>,
    overlays: HashMap<String, Option<Arc<Overlay>>>,
    music: HashMap<String, Option<Arc<Clip>>>,
}

/// One track of an overlay animation (`.anm` next to an `.evd` or a
/// `.chd`): the mouth of the character whose text mode is `id`.
#[derive(Debug, Clone)]
pub struct Track {
    /// The text mode (`sys 05`) whose voice moves it.
    pub id: u32,
    /// Slots 1 to 3, the mouth closed to open; `None` where the file has
    /// none.
    pub frames: [Option<Placed>; 3],
}

/// The tracks of an overlay animation.
#[derive(Debug, Clone, Default)]
pub struct Overlay {
    pub tracks: Vec<Track>,
}

fn open_pack(root: &Path, name: &str) -> Result<Option<PackFile>, BackendError> {
    let Some(path) = vnr_core::find_ci(&root.join("PACK"), name) else {
        return Ok(None);
    };
    Pack::open(&path)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()).into())
}

impl Assets {
    pub fn open(root: &Path) -> Result<Self, BackendError> {
        Ok(Self {
            graphic: open_pack(root, "GRAPHIC.DAT")?.ok_or("PACK/GRAPHIC.DAT is missing")?,
            sound: open_pack(root, "SOUND.DAT")?,
            voice: open_pack(root, "VOICE.DAT")?,
            pictures: HashMap::new(),
            animations: HashMap::new(),
            overlays: HashMap::new(),
            music: HashMap::new(),
        })
    }

    /// Whether the graphic pack has `name` (with its extension).
    pub fn has(&self, name: &str) -> bool {
        self.graphic.find(name).is_some()
    }

    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        let entry = self.graphic.find(name)?.clone();
        self.graphic.read(&entry).ok()
    }

    /// The names in the graphic pack.
    pub fn picture_names(&self) -> Vec<String> {
        self.graphic
            .entries()
            .iter()
            .map(|e| e.name.clone())
            .collect()
    }

    /// The names in the sound pack.
    pub fn sound_names(&self) -> Vec<String> {
        self.sound
            .as_ref()
            .map(|p| p.entries().iter().map(|e| e.name.clone()).collect())
            .unwrap_or_default()
    }

    /// The bytes of `name` in the graphic pack.
    pub fn data(&mut self, name: &str) -> Option<Vec<u8>> {
        self.read(name)
    }

    /// Picture `name` (`.evd`, `.img` or `.chd`, by its extension).
    pub fn picture(&mut self, name: &str) -> Option<Placed> {
        let key = name.to_ascii_lowercase();
        if let Some(p) = self.pictures.get(&key) {
            return p.clone();
        }
        let picture = (|| {
            let data = self.read(name)?;
            let image = match key.rsplit('.').next()? {
                "evd" => graphic::decode_evd(&data).ok()?,
                "img" => graphic::decode_img(&data).ok()?,
                "chd" => graphic::decode_sprite(&data).ok()?,
                _ => return None,
            };
            Some(placed(image))
        })();
        if picture.is_none() {
            eprintln!("adv3: missing or undecodable picture {name}");
        }
        self.pictures.insert(key, picture.clone());
        picture
    }

    /// The frames of animation `name` (`.anm`): a count, then (offset,
    /// size) pairs, each frame a sprite placed from the screen's corner.
    pub fn animation(&mut self, name: &str) -> Option<Arc<Vec<Placed>>> {
        let key = name.to_ascii_lowercase();
        if let Some(a) = self.animations.get(&key) {
            return a.clone();
        }
        let frames = (|| {
            let data = self.read(name)?;
            let word = |at: usize| {
                data.get(at..at + 4)
                    .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            };
            let count = word(0)?;
            let mut frames = Vec::with_capacity(count);
            for i in 0..count {
                let (offset, size) = (word(4 + i * 8)?, word(8 + i * 8)?);
                let bytes = data.get(offset..offset + size)?;
                frames.push(placed(graphic::decode_sprite(bytes).ok()?));
            }
            (!frames.is_empty()).then(|| Arc::new(frames))
        })();
        if frames.is_none() {
            eprintln!("adv3: missing or undecodable animation {name}");
        }
        self.animations.insert(key, frames.clone());
        frames
    }

    /// The `(x, y)` of a sprite's header (`.chd`): where the engine
    /// takes its corner to be (`FUN_004228c8`, `FUN_004228f3`).
    pub fn origin(&mut self, name: &str) -> Option<(i32, i32)> {
        let data = self.read(name)?;
        let word = |at: usize| {
            data.get(at..at + 4)
                .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        Some((word(4)?, word(8)?))
    }

    /// The overlay animation `name` (`.anm`, overlay layout), `None` if
    /// the pack has none. Raw frames go where their track says; sprite
    /// frames (`.char` with the sprite header) are placed like a `.chd`,
    /// from the screen's corner.
    pub fn overlay(&mut self, name: &str) -> Option<Arc<Overlay>> {
        let key = name.to_ascii_lowercase();
        if let Some(o) = self.overlays.get(&key) {
            return o.clone();
        }
        let overlay = (|| {
            let data = self.read(name)?;
            let anim = Anim::parse(&data).ok()?;
            let mut tracks: Vec<Track> = anim
                .tracks
                .iter()
                .map(|t| Track {
                    id: t.unknown,
                    frames: [None, None, None],
                })
                .collect();
            for frame in &anim.frames {
                let Some(slot) = frame.slot.checked_sub(1).filter(|s| *s < 3) else {
                    continue;
                };
                let Some(track) = tracks.get_mut(frame.track) else {
                    continue;
                };
                let placed = match frame.encoding {
                    FrameEncoding::Bgr => {
                        let rect = anim.tracks[frame.track].rect;
                        let image = anim.decode_frame(&data, frame).ok()?;
                        let mut p = placed(image);
                        p.x += rect.x as i32;
                        p.y += rect.y as i32;
                        p
                    }
                    FrameEncoding::Char => {
                        let bytes = data.get(frame.offset..frame.offset + frame.size)?;
                        placed(graphic::decode_sprite(bytes).ok()?)
                    }
                };
                track.frames[slot] = Some(placed);
            }
            Some(Arc::new(Overlay { tracks }))
        })();
        self.overlays.insert(key, overlay.clone());
        overlay
    }

    /// A grey picture (`.ALPF` rule): width, height and one byte a pixel.
    pub fn gray(&mut self, name: &str) -> Option<(u32, u32, Vec<u8>)> {
        let entry = self.graphic.find(name)?.clone();
        let data = self.graphic.read(&entry).ok()?;
        let image = overflow_adv2::graphic::decode(&entry.name, &data)
            .ok()?
            .into_iter()
            .next()?
            .image;
        (image.format == PixelFormat::Gray8).then_some((image.width, image.height, image.pixels))
    }

    /// Sound `name` of the sound pack (`.ADPS`), looping after its intro
    /// when `looping`.
    pub fn sound(&mut self, name: &str, looping: bool) -> Option<Arc<Clip>> {
        let key = format!("{}|{looping}", name.to_ascii_lowercase());
        if let Some(c) = self.music.get(&key) {
            return c.clone();
        }
        let clip = (|| {
            let data = self.sound_data(&format!("{name}.ADPS"))?;
            let music = audio::decode_adps(&data).ok()?;
            // In frames at the mixer's rate, twice the source's.
            let start = music.intro.len() / 2 * 2;
            let mut samples = music.intro;
            samples.extend_from_slice(&music.looped);
            let clip = Clip::stereo(at_mixer_rate(&samples)).lossy();
            Some(Arc::new(if looping {
                clip.looping_from(start)
            } else {
                clip
            }))
        })();
        if clip.is_none() {
            eprintln!("adv3: missing or undecodable sound {name}");
        }
        self.music.insert(key, clip.clone());
        clip
    }

    /// Voice `name` of the voice pack (`.ADP4`).
    pub fn voice(&mut self, name: &str) -> Option<Arc<Clip>> {
        let data = self.voice_data(&format!("{name}.ADP4"))?;
        let mono = audio::decode_adp4(&data).ok()?;
        let stereo: Vec<i16> = mono.iter().flat_map(|&s| [s, s]).collect();
        Some(Arc::new(Clip::stereo(at_mixer_rate(&stereo)).lossy()))
    }

    /// The bytes of `name` in the sound pack.
    pub fn sound_data(&mut self, name: &str) -> Option<Vec<u8>> {
        let pack = self.sound.as_mut()?;
        let entry = pack.find(name)?.clone();
        pack.read(&entry).ok()
    }

    /// The bytes of `name` in the voice pack.
    pub fn voice_data(&mut self, name: &str) -> Option<Vec<u8>> {
        let pack = self.voice.as_mut()?;
        let entry = pack.find(name)?.clone();
        pack.read(&entry).ok()
    }
}

/// A decoded image as a sprite cut to its visible pixels.
fn placed(image: Image) -> Placed {
    let sprite = match image.format {
        PixelFormat::Rgb8 => Sprite::from_rgb(image.width, image.height, &image.pixels),
        PixelFormat::Rgba8 => Sprite::from_rgba(image.width, image.height, image.pixels),
        PixelFormat::Gray8 => {
            Sprite::from_mask(image.width, image.height, &image.pixels, Color::WHITE)
        }
    };
    crop(&sprite)
}

/// `sprite` cut to the box of its non-transparent pixels.
pub fn crop(sprite: &Sprite) -> Placed {
    let (w, h) = (sprite.width as usize, sprite.height as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if sprite.pixels[(y * w + x) * 4 + 3] != 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x0 == 0 && y0 == 0 && x1 == w && y1 == h {
        return Placed {
            sprite: Arc::new(sprite.clone()),
            x: 0,
            y: 0,
        };
    }
    if x1 <= x0 || y1 <= y0 {
        return Placed {
            sprite: Arc::new(Sprite::from_rgba(1, 1, vec![0; 4])),
            x: 0,
            y: 0,
        };
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut pixels = Vec::with_capacity(cw * ch * 4);
    for y in y0..y1 {
        pixels.extend_from_slice(&sprite.pixels[(y * w + x0) * 4..(y * w + x1) * 4]);
    }
    Placed {
        sprite: Arc::new(Sprite::from_rgba(cw as u32, ch as u32, pixels)),
        x: x0 as i32,
        y: y0 as i32,
    }
}

/// Rate of every sound and voice: the engine opens `waveOut` at
/// `22050 × DAT_006cc648` Hz, and that factor is always 1 (`0x42e63a`), so
/// the mixer takes one source sample per output sample.
const SOURCE_RATE: u32 = 22_050;

/// Interleaved stereo samples at [`SOURCE_RATE`], resampled to the mixer's
/// rate (twice as many frames).
fn at_mixer_rate(stereo: &[i16]) -> Vec<i16> {
    vnr_core::ogg::resample_stereo(stereo, SOURCE_RATE, vnr_core::audio::SAMPLE_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_play_at_the_engine_rate() {
        // One second at the source rate lasts one second in the mixer.
        let second = vec![0i16; SOURCE_RATE as usize * 2];
        assert_eq!(
            at_mixer_rate(&second).len() / 2,
            vnr_core::audio::SAMPLE_RATE as usize
        );
    }

    #[test]
    fn crop_keeps_the_position() {
        let mut px = vec![0u8; 4 * 4 * 4];
        px[(2 * 4 + 1) * 4 + 3] = 255;
        let p = crop(&Sprite::from_rgba(4, 4, px));
        assert_eq!((p.x, p.y, p.sprite.width, p.sprite.height), (1, 2, 1, 1));
    }
}
