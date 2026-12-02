//! The game's data: the three packs of `PACK/`, decoded on demand into
//! what the runtime draws and plays.
//!
//! Pictures are full-screen and large, so only the most recent ones are
//! kept ([`PICTURE_CACHE`]); scripts, menus and masks are small and kept.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use overflow_lpp::graphic::{
    self, ALPF_SIZE, Canm as CanmFile, FrameTable, ICON_SIZE, Image, P256, PixelFormat,
};
use overflow_lpp::text::Translation;
use overflow_lpp::{Pack, Script, Smfd};
use vnr_core::midi::{Message, Song};
use vnr_core::{BackendError, Clip, Sprite, resolve_ci};

use crate::vm::Code;

/// Packs of `PACK/`.
pub const SCRIPT_PACK: &str = "SCRIPT.DAT";
pub const GRAPHIC_PACK: &str = "GRAPHIC.DAT";
pub const SOUND_PACK: &str = "SOUND.DAT";

/// Full-screen pictures kept decoded.
const PICTURE_CACHE: usize = 40;
/// Sounds kept decoded (voices are played once, effects again and again).
const SOUND_CACHE: usize = 48;

type PackFile = Pack<BufReader<File>>;

fn open_pack(root: &Path, name: &str) -> Result<Option<PackFile>, BackendError> {
    match resolve_ci(root, &format!("PACK/{name}")) {
        Some(path) => Pack::open(&path)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display()).into()),
        None => Ok(None),
    }
}

/// A small most-recently-used cache.
struct Recent<T> {
    limit: usize,
    items: HashMap<String, T>,
    order: VecDeque<String>,
}

impl<T: Clone> Recent<T> {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            items: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &str) -> Option<T> {
        let item = self.items.get(key)?.clone();
        if let Some(at) = self.order.iter().position(|k| k == key) {
            let key = self.order.remove(at).expect("found");
            self.order.push_back(key);
        }
        Some(item)
    }

    fn insert(&mut self, key: String, item: T) {
        if self.items.insert(key.clone(), item).is_none() {
            self.order.push_back(key);
            while self.order.len() > self.limit {
                if let Some(old) = self.order.pop_front() {
                    self.items.remove(&old);
                }
            }
        }
    }
}

/// One track of a `.CANM`: a rectangle and its frames.
#[derive(Debug)]
pub struct CanmTrack {
    pub x: i32,
    pub y: i32,
    /// 1 = mouth (lip sync), 3 = pubic hair patch.
    pub kind: u8,
    /// The `voice_char` value whose voice moves it.
    pub character: u8,
    pub frames: Vec<Arc<Sprite>>,
}

/// A decoded `.CANM`.
#[derive(Debug)]
pub struct Canm {
    pub tracks: Vec<CanmTrack>,
}

/// The game's packs.
pub struct Assets {
    scripts: Option<PackFile>,
    graphics: Option<PackFile>,
    sounds: Option<PackFile>,
    code: HashMap<String, Arc<Code>>,
    pictures: Recent<Option<Arc<Sprite>>>,
    sounds_cache: Recent<Option<Arc<Clip>>>,
    kept: HashMap<String, Option<Arc<Vec<Arc<Sprite>>>>>,
    canms: Recent<Option<Arc<Canm>>>,
    masks: HashMap<String, Option<Arc<Vec<u8>>>>,
    /// The translation in use and its mod's id.
    translation: Option<(String, Translation)>,
    /// Missing members already reported.
    reported: std::collections::HashSet<String>,
}

impl Assets {
    pub fn open(root: &Path) -> Result<Self, BackendError> {
        Ok(Self {
            scripts: open_pack(root, SCRIPT_PACK)?,
            graphics: open_pack(root, GRAPHIC_PACK)?,
            sounds: open_pack(root, SOUND_PACK)?,
            code: HashMap::new(),
            pictures: Recent::new(PICTURE_CACHE),
            sounds_cache: Recent::new(SOUND_CACHE),
            kept: HashMap::new(),
            canms: Recent::new(PICTURE_CACHE),
            masks: HashMap::new(),
            translation: None,
            reported: std::collections::HashSet::new(),
        })
    }

    /// Reads a member of a pack; `None` (reported once) if it is missing.
    fn read(&mut self, pack: &str, name: &str) -> Option<Vec<u8>> {
        let file = match pack {
            SCRIPT_PACK => self.scripts.as_mut(),
            GRAPHIC_PACK => self.graphics.as_mut(),
            _ => self.sounds.as_mut(),
        };
        let found = file.and_then(|p| {
            let entry = p.find(name)?.clone();
            p.read(&entry).ok()
        });
        if found.is_none() && self.reported.insert(name.to_string()) {
            eprintln!("{name} is not in {pack}");
        }
        found
    }

    /// Whether `name` is a member of the graphics pack.
    pub fn has_picture(&self, name: &str) -> bool {
        self.graphics
            .as_ref()
            .is_some_and(|p| p.find(name).is_some())
    }

    /// The names in the sound pack with extension `ext` (`.SMFD`), sorted.
    pub fn sound_names(&self, ext: &str) -> Vec<String> {
        let mut names: Vec<String> = (self.sounds.iter())
            .flat_map(|p| p.entries())
            .filter(|e| e.name.ends_with(ext))
            .map(|e| e.name.clone())
            .collect();
        names.sort();
        names
    }

    /// Script `name` (without extension), translated when a translation
    /// is in use.
    pub fn script(&mut self, name: &str) -> Result<Arc<Code>, String> {
        let name = name.to_ascii_uppercase();
        if let Some(code) = self.code.get(&name) {
            return Ok(code.clone());
        }
        let file = format!("{name}.OBJ");
        let data = self
            .read(SCRIPT_PACK, &file)
            .ok_or_else(|| format!("{file} is not in {SCRIPT_PACK}"))?;
        let mut script = Script::parse(&data).map_err(|e| format!("{file}: {e}"))?;
        if let Some((id, translation)) = &self.translation {
            let (_, issues) = translation.apply(&file, &mut script);
            vnr_core::mods::report(id, &issues);
        }
        let code = Arc::new(Code::new(&name, script));
        self.code.insert(name, code.clone());
        Ok(code)
    }

    /// Uses a translation (`(mod id, texts)`), or the original texts; the
    /// scripts are read again on their next use.
    pub fn set_translation(&mut self, translation: Option<(String, Translation)>) {
        self.translation = translation;
        self.code.clear();
    }

    /// A full-screen picture (`.CRGB`, `.BGD` or `.CHAR`).
    pub fn picture(&mut self, name: &str, ext: &str) -> Option<Arc<Sprite>> {
        let key = format!("{name}.{ext}");
        if let Some(found) = self.pictures.get(&key) {
            return found;
        }
        let decoded = self.read(GRAPHIC_PACK, &key).and_then(|data| {
            let image = match ext {
                "CHAR" => graphic::decode_screen_char(&data),
                _ => graphic::decode_screen_rgb(&data),
            };
            match image {
                Ok(image) => Some(Arc::new(sprite(&image))),
                Err(e) => {
                    eprintln!("{key}: {e}");
                    None
                }
            }
        });
        self.pictures.insert(key, decoded.clone());
        decoded
    }

    /// The frames of a frame table (`.PCHR`, `.PRGB`, `.ICON`), kept.
    pub fn frames(&mut self, name: &str, ext: &str) -> Option<Arc<Vec<Arc<Sprite>>>> {
        let key = format!("{name}.{ext}");
        if let Some(found) = self.kept.get(&key) {
            return found.clone();
        }
        let decoded = self.read(GRAPHIC_PACK, &key).and_then(|data| {
            let table = FrameTable::parse(&data).ok()?;
            let frames: Result<Vec<Arc<Sprite>>, _> = (table.frames.iter())
                .map(|frame| {
                    let image = match ext {
                        "PRGB" => graphic::decode_prgb_frame(frame),
                        "ICON" => graphic::decode_char(frame, ICON_SIZE.0, ICON_SIZE.1),
                        _ => graphic::decode_screen_char(frame),
                    };
                    image.map(|i| Arc::new(sprite(&i)))
                })
                .collect();
            match frames {
                Ok(frames) => Some(Arc::new(frames)),
                Err(e) => {
                    eprintln!("{key}: {e}");
                    None
                }
            }
        });
        self.kept.insert(key, decoded.clone());
        decoded
    }

    /// A `.CANM` with its frames.
    pub fn canm(&mut self, name: &str) -> Option<Arc<Canm>> {
        let key = format!("{name}.CANM");
        if let Some(found) = self.canms.get(&key) {
            return found;
        }
        let decoded = self.read(GRAPHIC_PACK, &key).and_then(|data| {
            let file = CanmFile::parse(&data).ok()?;
            let mut tracks = Vec::new();
            for t in file.tracks.iter().filter(|t| t.kind != 0) {
                let frames: Result<Vec<_>, _> = (0..usize::from(t.frame_count))
                    .map(|f| CanmFile::decode_frame(&data, t, f).map(|i| Arc::new(sprite(&i))))
                    .collect();
                match frames {
                    Ok(frames) => tracks.push(CanmTrack {
                        x: i32::from(t.x),
                        y: i32::from(t.y),
                        kind: t.kind,
                        character: t.character,
                        frames,
                    }),
                    Err(e) => eprintln!("{key}: {e}"),
                }
            }
            Some(Arc::new(Canm { tracks }))
        });
        self.canms.insert(key, decoded.clone());
        decoded
    }

    /// A transition mask: `.ALPF` (200 × 150) or `.ALPM` (800 × 600),
    /// one byte per pixel, rows top-down.
    pub fn mask(&mut self, name: &str, ext: &str) -> Option<Arc<Vec<u8>>> {
        let key = format!("{name}.{ext}");
        if let Some(found) = self.masks.get(&key) {
            return found.clone();
        }
        let (w, h) = if ext == "ALPF" {
            ALPF_SIZE
        } else {
            (graphic::SCREEN_WIDTH, graphic::SCREEN_HEIGHT)
        };
        let len = (w * h) as usize;
        let mask = self
            .read(GRAPHIC_PACK, &key)
            .filter(|d| d.len() >= len)
            .map(|d| {
                // Stored bottom-up, like the screen buffers they mix.
                let rows: Vec<&[u8]> = d[..len].chunks_exact(w as usize).rev().collect();
                Arc::new(rows.concat())
            });
        self.masks.insert(key, mask.clone());
        mask
    }

    /// The thumbnails of a `.P256` (colour and grey per record).
    pub fn thumbnails(&mut self, name: &str) -> Option<Vec<(Arc<Sprite>, Arc<Sprite>)>> {
        let data = self.read(GRAPHIC_PACK, &format!("{name}.P256"))?;
        let file = P256::parse(&data);
        file.records
            .iter()
            .map(|r| {
                let colour = P256::decode(r, false).ok()?;
                let grey = P256::decode(r, true).ok()?;
                Some((Arc::new(sprite(&colour)), Arc::new(sprite(&grey))))
            })
            .collect()
    }

    /// An `.ADP4` sound, resampled from 22 050 Hz to the mixer's rate.
    pub fn sound(&mut self, name: &str) -> Option<Arc<Clip>> {
        let key = format!("{name}.ADP4");
        if let Some(found) = self.sounds_cache.get(&key) {
            return found;
        }
        let clip = self.read(SOUND_PACK, &key).and_then(|data| {
            match overflow_lpp::audio::decode_adp4(&data) {
                Ok(samples) => Some(Arc::new(Clip::mono(&double_rate(&samples)).lossy())),
                Err(e) => {
                    eprintln!("{key}: {e}");
                    None
                }
            }
        });
        self.sounds_cache.insert(key, clip.clone());
        clip
    }

    /// A `.SMFD` song.
    pub fn song(&mut self, name: &str) -> Option<Arc<Song>> {
        let key = format!("{name}.SMFD");
        let data = self.read(SOUND_PACK, &key)?;
        match Smfd::parse(&data) {
            Ok(smfd) => Some(Arc::new(song(&smfd))),
            Err(e) => {
                eprintln!("{key}: {e}");
                None
            }
        }
    }
}

/// A decoded picture as a sprite.
pub fn sprite(image: &Image) -> Sprite {
    match image.format {
        PixelFormat::Rgb8 => Sprite::from_rgb(image.width, image.height, &image.pixels),
        PixelFormat::Rgba8 => Sprite::from_rgba(image.width, image.height, image.pixels.clone()),
        PixelFormat::Gray8 => Sprite::from_rgba(
            image.width,
            image.height,
            image.pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        ),
    }
}

/// 22 050 Hz samples at 44 100 Hz, every other one the mean of its
/// neighbours.
pub fn double_rate(samples: &[i16]) -> Vec<i16> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for (i, &s) in samples.iter().enumerate() {
        let next = samples.get(i + 1).copied().unwrap_or(s);
        out.push(s);
        out.push(((i32::from(s) + i32::from(next)) / 2) as i16);
    }
    out
}

/// A `.SMFD` as the synthesizer's song.
pub fn song(smfd: &Smfd) -> Song {
    use overflow_lpp::smfd::Event;
    Song {
        division: smfd.division,
        events: (smfd.events.iter())
            .map(|e| {
                let message = match e.event {
                    Event::Channel { status, data } => Message::Channel {
                        status,
                        data1: data[0],
                        data2: data[1],
                    },
                    Event::Tempo(t) => Message::Tempo(t),
                };
                (e.delta, message)
            })
            .collect(),
        end_delta: smfd.end_delta,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_the_rate() {
        assert_eq!(double_rate(&[0, 10, -10]), [0, 5, 10, 0, -10, -10]);
    }

    #[test]
    fn recent_keeps_the_last_used() {
        let mut r = Recent::new(2);
        r.insert("a".into(), 1);
        r.insert("b".into(), 2);
        assert_eq!(r.get("a"), Some(1));
        r.insert("c".into(), 3);
        assert_eq!(r.get("b"), None);
        assert_eq!(r.get("a"), Some(1));
    }
}
