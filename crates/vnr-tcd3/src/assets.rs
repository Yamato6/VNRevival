//! The game's data: the packs named by the start-up list, pictures and
//! sounds decoded on demand and kept in small caches, and the scripts.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_adv2::{Image, PixelFormat};
use topcat_tcd3::save::Startup;
use topcat_tcd3::script::{Folder, Script, resolve_path};
use topcat_tcd3::{Entry, Kind, Labels, Pack};
use vnr_core::ogg::Ogg;
use vnr_core::{Clip, Sprite, find_ci};

use crate::vm::{Code, Program};

/// Pictures kept decoded.
const PICTURE_CACHE: usize = 160;
/// Sounds kept decoded (voices are short; music is long but few).
const SOUND_CACHE: usize = 48;

/// The start-up list next to the executable: `<exe>.TSD`.
pub fn find_startup(root: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut names: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
    names.sort();
    names.into_iter().find(|p| {
        p.extension().is_some_and(|e| e.eq_ignore_ascii_case("tsd"))
            && p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|stem| find_ci(root, &format!("{stem}.exe")).is_some())
    })
}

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

/// The open game data.
pub struct Assets {
    pub root: PathBuf,
    pub startup: Startup,
    packs: Vec<Pack<BufReader<File>>>,
    /// `(kind, NAME\PATH)` → (pack, member).
    index: HashMap<(Kind, String), (usize, Entry)>,
    pictures: Lru<Option<Arc<Sprite>>>,
    sounds: Lru<Option<Arc<Clip>>>,
    /// Names already reported missing, so each is reported once.
    missing: std::collections::HashSet<String>,
}

impl std::fmt::Debug for Assets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Assets")
            .field("root", &self.root)
            .field("members", &self.index.len())
            .finish()
    }
}

impl Assets {
    /// Opens the packs of the start-up list, in its order
    /// (`Tcd_OpenPacks`, `0x432340`). A later pack does not replace a
    /// member found in an earlier one.
    pub fn open(root: &Path) -> Result<Self, String> {
        let tsd = find_startup(root).ok_or("no start-up list (<exe>.TSD) found")?;
        let data = std::fs::read(&tsd).map_err(|e| format!("{}: {e}", tsd.display()))?;
        let startup = Startup::parse(&data).map_err(|e| format!("{}: {e}", tsd.display()))?;
        let mut packs = Vec::new();
        let mut index = HashMap::new();
        for name in startup.packs() {
            let file = format!("{name}.TCD");
            let Some(path) = find_ci(root, &file) else {
                return Err(format!("{file} is missing"));
            };
            let pack = Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let n = packs.len();
            for entry in pack.entries() {
                let key = (entry.kind, entry.path().to_ascii_uppercase());
                index.entry(key).or_insert_with(|| (n, entry.clone()));
            }
            packs.push(pack);
        }
        Ok(Self {
            root: root.to_path_buf(),
            startup,
            packs,
            index,
            pictures: Lru::new(PICTURE_CACHE),
            sounds: Lru::new(SOUND_CACHE),
            missing: Default::default(),
        })
    }

    /// The folder name for names without a `\` (`Path_WithFolder`).
    pub fn folder(&self, folder: Folder) -> String {
        self.startup
            .folder(folder.key())
            .unwrap_or(folder.default_name())
            .to_string()
    }

    /// The full member path of a name the engine or a script gives.
    pub fn path(&self, folder: Folder, name: &str) -> String {
        resolve_path(&self.folder(folder), name)
    }

    /// Whether a member exists.
    pub fn has(&self, kind: Kind, path: &str) -> bool {
        self.index.contains_key(&(kind, path.to_ascii_uppercase()))
    }

    /// Every member of a kind, as `NAME\PATH` without extension.
    pub fn members(&self, kind: Kind) -> Vec<String> {
        let mut out: Vec<String> = (self.index.keys())
            .filter(|(k, _)| *k == kind)
            .map(|(_, p)| p.clone())
            .collect();
        out.sort();
        out
    }

    /// Reads a member as stored.
    pub fn read(&mut self, kind: Kind, path: &str) -> Option<Vec<u8>> {
        let key = (kind, path.to_ascii_uppercase());
        let Some((pack, entry)) = self.index.get(&key).cloned() else {
            self.report(&format!("{path}.{}", kind.extension()), "not in the packs");
            return None;
        };
        match self.packs[pack].read(&entry) {
            Ok(data) => Some(data),
            Err(e) => {
                self.report(&entry.name, &e.to_string());
                None
            }
        }
    }

    fn report(&mut self, name: &str, what: &str) {
        if self.missing.insert(name.to_string()) {
            eprintln!("{name}: {what}");
        }
    }

    /// The scripts and the label table, as the program the machine runs.
    pub fn program(&mut self) -> Result<Program, String> {
        let pack = (self.packs.iter())
            .position(|p| p.labels().is_some())
            .ok_or("no pack holds scripts")?;
        let labels: Labels = self.packs[pack].labels().cloned().unwrap_or_default();
        let mut entries: Vec<Entry> = (self.packs[pack].entries().iter())
            .filter(|e| e.kind == Kind::Tct)
            .cloned()
            .collect();
        entries.sort_by_key(|e| e.index);
        let mut codes = Vec::with_capacity(entries.len());
        for entry in entries {
            let data = self.packs[pack]
                .read(&entry)
                .map_err(|e| format!("{}: {e}", entry.name))?;
            let code =
                topcat_tcd3::tct::unpack(&data).map_err(|e| format!("{}: {e}", entry.name))?;
            let script = Script::parse(&code).map_err(|e| format!("{}: {e}", entry.name))?;
            codes.push(Code {
                name: entry.path(),
                script,
            });
        }
        Ok(Program::new(codes, &labels))
    }

    /// A picture (`GD\NAME`, or a bare name inside `GD`).
    pub fn picture(&mut self, name: &str) -> Option<Arc<Sprite>> {
        let path = self.path(Folder::Images, name).to_ascii_uppercase();
        if let Some(found) = self.pictures.get(&path) {
            return found;
        }
        let sprite =
            self.read(Kind::Spd, &path)
                .and_then(|data| match topcat_tcd3::spd::decode(&data) {
                    Ok(image) => Some(Arc::new(sprite(&image))),
                    Err(e) => {
                        self.report(&path, &e.to_string());
                        None
                    }
                });
        self.pictures.put(path, sprite.clone());
        sprite
    }

    /// A sound (`SE\NAME`, `VO\DIR\NAME`, or a bare name inside `SE`),
    /// played once or looping between its `lp=` points (`Ogg_Open`,
    /// `0x43f430`).
    pub fn sound(&mut self, name: &str, looping: bool) -> Option<Arc<Clip>> {
        let path = self.path(Folder::Sound, name).to_ascii_uppercase();
        let key = format!("{path}|{looping}");
        if let Some(found) = self.sounds.get(&key) {
            return found;
        }
        let clip = self
            .read(Kind::Ogg, &path)
            .and_then(|data| match Ogg::decode(&data) {
                Ok(ogg) => Some(Arc::new(if looping { ogg.looping() } else { ogg.clip() })),
                Err(e) => {
                    self.report(&path, &e);
                    None
                }
            });
        self.sounds.put(key, clip.clone());
        clip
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The game in `TCD3_GAME_DIR`; tests that need it pass without it.
    pub(crate) fn game_dir() -> Option<PathBuf> {
        let dir = std::env::var_os("TCD3_GAME_DIR");
        if dir.is_none() {
            eprintln!("TCD3_GAME_DIR not set, skipping");
        }
        dir.map(PathBuf::from)
    }

    #[test]
    fn opens_the_packs_and_the_program() {
        let Some(dir) = game_dir() else { return };
        let mut assets = Assets::open(&dir).unwrap();
        let program = assets.program().unwrap();
        assert_eq!(program.codes.len(), 660);
        assert!(program.labels.iter().all(Option::is_some));
        assert!(program.label("INITIALIZE").is_some());
        let logo = assets.picture("GD\\SYS\\T_TCLOGO").unwrap();
        assert!(logo.width > 0);
        assert!(assets.sound("BG_TITLE", true).unwrap().is_looping());
    }

    /// Every sound of the game decodes (slow: run with --release).
    #[test]
    #[ignore]
    fn every_sound_decodes() {
        let Some(dir) = game_dir() else { return };
        let mut assets = Assets::open(&dir).unwrap();
        let mut failed = Vec::new();
        for path in assets.members(Kind::Ogg) {
            let data = assets.read(Kind::Ogg, &path).unwrap();
            if let Err(e) = Ogg::decode(&data) {
                failed.push(format!("{path}: {e}"));
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }
}

#[cfg(test)]
mod walk {
    use super::*;
    use crate::vm::{Machine, Pc, Step, Value};

    /// Runs the program from `INIT` with every command a no-op, taking
    /// choice `pick % n` each time, until an `END` ending.
    fn walk(program: &Program, pick: usize) -> (usize, i32) {
        let start = program.script("INIT").unwrap();
        let mut m = Machine::new(Pc {
            script: start,
            record: 0,
        });
        let mut messages = 0;
        for _ in 0..2_000_000 {
            match m.step(program) {
                Step::Message { .. } => messages += 1,
                Step::Select(choices) => {
                    assert!(!choices.is_empty(), "empty SEL at {:?}", m.pc);
                    let c = choices[pick % choices.len()].clone();
                    m.choose(&c);
                }
                Step::Command(pc) => {
                    let r = program.record(pc).unwrap();
                    if r.keyword() == "END" {
                        let n = m.args(r).unwrap().first().and_then(Value::int).unwrap_or(1);
                        if n != 0 && n != 10 {
                            return (messages, n);
                        }
                    }
                }
                Step::Halt(e) => panic!("{e}"),
            }
        }
        panic!("no ending after 2M steps");
    }

    #[test]
    fn the_program_runs_to_an_ending() {
        let Some(dir) = std::env::var_os("TCD3_GAME_DIR") else {
            return;
        };
        let mut assets = Assets::open(Path::new(&dir)).unwrap();
        let program = assets.program().unwrap();
        for pick in 0..3 {
            let (messages, end) = walk(&program, pick);
            eprintln!("pick {pick}: {messages} messages, END {end}");
            assert!(messages > 100);
        }
    }
}
