//! Pictures and sounds of the packs (`PACK\GRAPHIC.DAT`, `SOUND.DAT`,
//! `VOICE.DAT`), decoded with `overflow-adv3` and kept once read.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use overflow_adv2::image::{Image, PixelFormat};
use overflow_adv3::Pack;
use overflow_adv3::graphic;
use vnr_core::{BackendError, Color, Sprite};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_keeps_the_position() {
        let mut px = vec![0u8; 4 * 4 * 4];
        px[(2 * 4 + 1) * 4 + 3] = 255;
        let p = crop(&Sprite::from_rgba(4, 4, px));
        assert_eq!((p.x, p.y, p.sprite.width, p.sprite.height), (1, 2, 1, 1));
    }
}
