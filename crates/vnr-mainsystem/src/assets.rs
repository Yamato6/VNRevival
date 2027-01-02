//! The game's data: the `.CMP` packs of the pack folder, and the pictures
//! and sounds in them, decoded on demand and kept in small caches.
//!
//! The engine names a member by pack and file, `BGDATA/title.BGD`
//! (`FileSystem.mod`, `FUN_100043e0`): the pack is the folder, and names
//! are compared without case. A patch pack (`<pack>099.CMP` down to
//! `<pack>000.CMP`) is searched before the pack itself; none ships with
//! the game.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_mainsystem::graphic::{self, AnimPart, Image};
use overflow_mainsystem::{Bgd, Cgd, Chr, Cmap, Pack, PackError};
use vnr_core::ogg::Ogg;
use vnr_core::{Clip, Sprite, find_ci};

/// The packs the engine opens (`FUN_1000f4d0`, state 100).
pub const PACKS: [&str; 8] = [
    "BGDATA", "CHRDATA", "BGMDATA", "VDATA", "EVDATA", "SEDATA", "SCRIPT", "SYSDAT",
];
/// Pictures kept decoded.
const PICTURE_CACHE: usize = 96;
/// Sounds kept decoded.
const SOUND_CACHE: usize = 48;

/// A small cache that forgets the least recently used entry.
#[derive(Debug)]
struct Lru<V> {
    map: HashMap<String, V>,
    order: VecDeque<String>,
    cap: usize,
}

impl<V: Clone> Lru<V> {
    fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            cap,
        }
    }

    fn get(&mut self, key: &str) -> Option<V> {
        let v = self.map.get(key)?.clone();
        if let Some(i) = self.order.iter().position(|k| k == key) {
            let k = self.order.remove(i).unwrap_or_default();
            self.order.push_back(k);
        }
        Some(v)
    }

    fn put(&mut self, key: String, value: V) {
        if self.map.insert(key.clone(), value).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > self.cap {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
    }
}

/// A mouth of a picture (`GObj_SubAnime.mod`): its place in the picture
/// and its frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mouth {
    /// `chr_set`'s character number it belongs to.
    pub character: i32,
    /// From the picture's top left.
    pub x: i32,
    pub y: i32,
    pub frames: Vec<Arc<Sprite>>,
}

/// A decoded picture with where the engine puts it and its mouths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub sprite: Arc<Sprite>,
    /// A `.CHR`'s own position on the screen; (0, 0) for the others.
    pub x: i32,
    pub y: i32,
    pub mouths: Vec<Mouth>,
}

fn sprite(image: Image) -> Arc<Sprite> {
    Arc::new(Sprite::from_rgba(image.width, image.height, image.rgba))
}

fn mouths(parts: &[AnimPart<'_>]) -> Vec<Mouth> {
    parts
        .iter()
        .map(|p| Mouth {
            character: i32::from(p.character),
            x: i32::from(p.x),
            y: i32::from(p.y),
            frames: (0..usize::from(p.frame_count))
                .filter_map(|i| p.frame(i).map(sprite))
                .collect(),
        })
        .collect()
}

/// Decodes a picture by its extension.
pub fn decode_picture(name: &str, data: &[u8]) -> Result<Picture, String> {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_uppercase();
    let e = |err: graphic::ImageError| format!("{name}: {err}");
    let plain = |image: Image| Picture {
        sprite: sprite(image),
        x: 0,
        y: 0,
        mouths: Vec::new(),
    };
    match ext.as_str() {
        "BGD" => Ok(plain(Bgd::decode(data).map_err(e)?)),
        "TEXB" => Ok(plain(graphic::decode_texb(data).map_err(e)?)),
        "CGD" => {
            let header = Cgd::parse(data).map_err(e)?;
            let (image, _) = Cgd::decode(data).map_err(e)?;
            let parts = match header.anim_block(data).map_err(e)? {
                Some(block) => graphic::parse_anim(block).map_err(e)?.0,
                None => Vec::new(),
            };
            Ok(Picture {
                mouths: mouths(&parts),
                ..plain(image)
            })
        }
        "CHR" => {
            let header = Chr::parse(data).map_err(e)?;
            let (image, _) = Chr::decode(data).map_err(e)?;
            let block = header.anim_block(data).map_err(e)?;
            let parts = graphic::parse_anim(block).map_err(e)?.0;
            Ok(Picture {
                sprite: sprite(image),
                x: header.x,
                y: header.y,
                // The parts are placed in screen coordinates, like the
                // sprite: make them relative to it.
                mouths: mouths(&parts)
                    .into_iter()
                    .map(|m| Mouth {
                        x: m.x - header.x,
                        y: m.y - header.y,
                        ..m
                    })
                    .collect(),
            })
        }
        _ => Err(format!("{name}: not a picture")),
    }
}

/// The open game data.
pub struct Assets {
    pub root: PathBuf,
    /// Packs by name (`BGDATA`), each with its patch packs first.
    packs: HashMap<String, Vec<Pack<BufReader<File>>>>,
    pictures: Lru<Option<Picture>>,
    sounds: Lru<Option<Arc<Clip>>>,
    missing: HashSet<String>,
}

impl std::fmt::Debug for Assets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Assets").field("root", &self.root).finish()
    }
}

/// The property files the games' loaders name: `PROPERTY.CNF`, or
/// `SRadish2.conf` for サマーラディッシュ２ (its exe passes the name to
/// `MainSystem.dll`), `M-UNITY.CNF` for マジカル★ユニティー, or `Lost-M.conf`
/// for ＬＯＳＴ－Ｍ.
pub const PROPERTY_FILES: [&str; 4] = [
    "PROPERTY.CNF",
    "SRadish2.conf",
    "M-UNITY.CNF",
    "Lost-M.conf",
];

/// The game's property file (one of [`PROPERTY_FILES`]), if any.
pub fn property_file(root: &Path) -> Option<PathBuf> {
    PROPERTY_FILES
        .iter()
        .find_map(|name| vnr_core::find_ci(root, name))
}

/// A `key = value` of the game's property file, decoded from Shift-JIS.
pub fn property_of(root: &Path, key: &str) -> Option<String> {
    let data = std::fs::read(property_file(root)?).ok()?;
    let text = encoding_rs::SHIFT_JIS.decode(&data).0.into_owned();
    property(&text, key)
}

/// The pack folder named by the property file (`PackFolder`), or `PACK`.
pub fn pack_dir(root: &Path) -> Option<PathBuf> {
    let folder = property_of(root, "PackFolder").unwrap_or_else(|| "PACK".to_string());
    let folder = folder.trim_end_matches(['\\', '/']);
    vnr_core::resolve_ci(root, folder)
}

/// A `key = value` of `PROPERTY.CNF` (`#` starts a comment line).
pub fn property(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim().to_string())
}

impl Assets {
    pub fn open(root: &Path) -> Result<Self, String> {
        Self::open_packs(root, &PACKS)
    }

    /// Opens the packs of `names` (`BGDATA`) from the pack folder.
    pub fn open_packs(root: &Path, names: &[&str]) -> Result<Self, String> {
        let dir = pack_dir(root).ok_or("the pack folder is missing")?;
        let mut packs = HashMap::new();
        for &name in names {
            let mut list = Vec::new();
            for n in (0..100).rev() {
                if let Some(path) = find_ci(&dir, &format!("{name}{n:03}.CMP")) {
                    match Pack::open(&path) {
                        Ok(pack) => list.push(pack),
                        // The engine skips a patch pack that is only the
                        // stub (ＬＯＳＴ－Ｍ's `VOICE000.cmp`).
                        Err(PackError::StubOnly) => {}
                        Err(e) => return Err(format!("{}: {e}", path.display())),
                    }
                }
            }
            match find_ci(&dir, &format!("{name}.CMP")) {
                Some(path) => {
                    list.push(Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?)
                }
                None => return Err(format!("{name}.CMP is missing")),
            }
            packs.insert(name.to_string(), list);
        }
        Ok(Self {
            root: root.to_path_buf(),
            packs,
            pictures: Lru::new(PICTURE_CACHE),
            sounds: Lru::new(SOUND_CACHE),
            missing: HashSet::new(),
        })
    }

    /// Reports a problem with `name` once.
    pub fn report(&mut self, name: &str, what: &str) {
        if self.missing.insert(name.to_ascii_uppercase()) {
            eprintln!("{name}: {what}");
        }
    }

    fn split(path: &str) -> Option<(String, &str)> {
        let (pack, file) = path.split_once(['/', '\\'])?;
        Some((pack.to_ascii_uppercase(), file))
    }

    /// Whether `PACK/file` exists.
    pub fn has(&self, path: &str) -> bool {
        let Some((pack, file)) = Self::split(path) else {
            return false;
        };
        (self.packs.get(&pack)).is_some_and(|l| l.iter().any(|p| p.find(file).is_some()))
    }

    /// Every member of a pack, by name.
    pub fn members(&self, pack: &str) -> Vec<String> {
        let mut out: Vec<String> = (self.packs.get(&pack.to_ascii_uppercase()))
            .into_iter()
            .flatten()
            .flat_map(|p| p.entries().iter().map(|e| e.name.clone()))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Reads `PACK/file`, unpacked; `None` (reported once) if missing.
    pub fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let (pack, file) = Self::split(path)?;
        let list = self.packs.get_mut(&pack)?;
        for p in list.iter_mut() {
            if let Some(entry) = p.find(file).cloned() {
                return match p.read(&entry) {
                    Ok(data) => Some(data),
                    Err(e) => {
                        let what = e.to_string();
                        self.report(path, &what);
                        None
                    }
                };
            }
        }
        self.report(path, "not in the packs");
        None
    }

    /// A picture, `BGDATA/title.BGD`; `None` if missing or broken.
    pub fn picture(&mut self, path: &str) -> Option<Picture> {
        let key = path.to_ascii_uppercase();
        if let Some(p) = self.pictures.get(&key) {
            return p;
        }
        let picture = self
            .read(path)
            .and_then(|data| match decode_picture(path, &data) {
                Ok(p) => Some(p),
                Err(e) => {
                    self.report(path, &e);
                    None
                }
            });
        self.pictures.put(key, picture.clone());
        picture
    }

    /// A wipe mask (`.ALP`), its bytes scaled to 0..=128
    /// (`Wipe_AlphaFade.mod`, `FUN_10001070`), top-down rows.
    pub fn mask(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)> {
        let data = self.read(path)?;
        match graphic::decode_alp(&data) {
            Ok(image) => {
                let values = image
                    .rgba
                    .chunks_exact(4)
                    .map(|p| (u32::from(p[0]) * 128 / 255) as u8)
                    .collect();
                Some((image.width, image.height, values))
            }
            Err(e) => {
                self.report(path, &e.to_string());
                None
            }
        }
    }

    /// A click map (`.CMAP`).
    pub fn click_map(&mut self, path: &str) -> Option<Cmap> {
        let data = self.read(path)?;
        Cmap::parse(&data).ok()
    }

    /// A sound, `BGMDATA/M01.ogg`: once, or looping from its start.
    pub fn sound(&mut self, path: &str, looping: bool) -> Option<Arc<Clip>> {
        let key = format!("{}|{looping}", path.to_ascii_uppercase());
        if let Some(c) = self.sounds.get(&key) {
            return c;
        }
        let clip = self.read(path).and_then(|data| match Ogg::decode(&data) {
            Ok(ogg) => {
                let clip = if looping {
                    ogg.clip().looping_from(0)
                } else {
                    ogg.clip()
                };
                Some(Arc::new(clip))
            }
            Err(e) => {
                self.report(path, &e);
                None
            }
        });
        self.sounds.put(key, clip.clone());
        clip
    }
}
