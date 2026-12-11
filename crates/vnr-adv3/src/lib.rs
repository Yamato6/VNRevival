//! VNRevival backend for Overflow's ADV3 engine (`OF_ADV3.EXE`), the one of
//! Snow Radish Vacation (2001).
//!
//! Data formats are read through the `overflow-adv3` crate from VNTools-rs,
//! whose `FORMATS.md` documents the engine this backend follows.

pub mod assets;
pub mod choice;
pub mod gallery;
pub mod game;
pub mod history;
pub mod ini;
pub mod map;
pub mod message;
pub mod options;
pub mod scenes;
pub mod snow;
pub mod stage;
pub mod system;
pub mod text;
pub mod title;
pub mod vm;
pub mod window;
pub mod wipe;

use std::path::Path;
use std::sync::Arc;

use overflow_adv3::Pack;
use overflow_adv3::script::Script;
use vnr_core::{Backend, BackendError, GameInfo, LaunchOptions, Session, find_ci, resolve_ci};

/// Packs the engine loads, in the order they are reported.
pub const PACKS: [&str; 4] = ["SCRIPT.DAT", "GRAPHIC.DAT", "SOUND.DAT", "VOICE.DAT"];

/// Known titles, recognised by their executable.
const TITLES: &[(&str, &str)] = &[("OF_ADV3.EXE", "Snow Radish Vacation")];

/// The OverflowADV3 backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct Adv3;

impl Backend for Adv3 {
    fn id(&self) -> &'static str {
        "adv3"
    }

    fn name(&self) -> &'static str {
        "OverflowADV3"
    }

    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, BackendError> {
        let ours = find_ci(dir, "OF_ADV3.INI").is_some() || find_ci(dir, "OF_ADV3.EXE").is_some();
        if !ours {
            return Ok(None);
        }
        if resolve_ci(dir, "PACK/SCRIPT.DAT").is_none() {
            return Err("OF_ADV3 found but PACK/SCRIPT.DAT is missing".into());
        }
        let title = TITLES
            .iter()
            .find(|(exe, _)| find_ci(dir, exe).is_some())
            .map_or("Unknown OverflowADV3 game", |(_, title)| *title)
            .to_string();
        let mut details = Vec::new();
        for name in PACKS {
            let value = match resolve_ci(dir, &format!("PACK/{name}")) {
                Some(path) => {
                    let pack = Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    format!("{} entries", pack.entries().len())
                }
                None => "missing".to_string(),
            };
            details.push((name.to_string(), value));
        }
        Ok(Some(GameInfo {
            engine: self.id(),
            title,
            root: dir.to_path_buf(),
            details,
        }))
    }

    fn open(
        &self,
        game: &GameInfo,
        options: &LaunchOptions,
    ) -> Result<Box<dyn Session>, BackendError> {
        let mut running = game::Game::new(&game.root, game.title.clone())?;
        running.set_saves_dir(options.saves.clone().or_else(|| vnr_core::save_dir(game)));
        running.set_mods_dir(options.mods.clone().or_else(|| vnr_core::mods_dir(game)));
        Ok(Box::new(running))
    }
}

/// Reads every script of `PACK\SCRIPT.DAT`.
pub fn load_library(root: &Path) -> Result<vm::Library, String> {
    let path = root.join("PACK").join("SCRIPT.DAT");
    let mut pack = Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut library = vm::Library::default();
    for entry in pack.entries().to_vec() {
        if !entry.name.to_ascii_lowercase().ends_with(".obj") {
            continue;
        }
        let bytes = pack
            .read(&entry)
            .map_err(|e| format!("{}: {e}", entry.name))?;
        let script = Script::parse(&bytes).map_err(|e| format!("{}: {e}", entry.name))?;
        library.add(&entry.name, script);
    }
    Ok(library)
}

/// [`load_library`] in an `Arc`, as the machine takes it.
pub fn library(root: &Path) -> Result<Arc<vm::Library>, String> {
    load_library(root).map(Arc::new)
}
