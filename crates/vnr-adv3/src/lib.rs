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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vnr-adv3-detect-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_only_its_folders() {
        let dir = scratch_dir("only");
        assert_eq!(Adv3.detect(&dir).unwrap(), None);
        // A folder of the ADV2 engine, with its own pack.
        fs::write(dir.join("OF_ADV2.INI"), "[OverflowADV2]\n").unwrap();
        fs::create_dir_all(dir.join("PACK")).unwrap();
        fs::write(dir.join("PACK").join("SCRIPT.DAT"), b"").unwrap();
        assert_eq!(Adv3.detect(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    /// The executable or the settings, in any case, claim the folder; then
    /// the scripts must be there.
    #[test]
    fn executable_or_settings_without_scripts_is_an_error() {
        for name in ["of_adv3.exe", "Of_Adv3.ini"] {
            let dir = scratch_dir(name);
            fs::write(dir.join(name), b"").unwrap();
            let err = Adv3.detect(&dir).unwrap_err();
            assert!(err.to_string().contains("SCRIPT.DAT"), "{name}: {err}");
            fs::remove_dir_all(dir).unwrap();
        }
    }

    /// A pack that is not one is reported, not taken for a game.
    #[test]
    fn a_broken_pack_is_an_error() {
        let dir = scratch_dir("broken");
        fs::write(dir.join("OF_ADV3.INI"), "[0verflowADV3]\n").unwrap();
        fs::create_dir_all(dir.join("PACK")).unwrap();
        fs::write(dir.join("PACK").join("SCRIPT.DAT"), b"not a pack").unwrap();
        assert!(Adv3.detect(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Runs against a real install when `ADV3_GAME_DIR` is set.
    #[test]
    fn detects_snow_radish() {
        let Some(dir) = std::env::var_os("ADV3_GAME_DIR") else {
            eprintln!("ADV3_GAME_DIR not set, skipping");
            return;
        };
        let info = Adv3.detect(Path::new(&dir)).unwrap().expect("not detected");
        assert_eq!(info.engine, "adv3");
        assert_eq!(info.title, "Snow Radish Vacation");
        let packs: Vec<&str> = info.details.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(packs, PACKS);
        for (pack, value) in &info.details {
            assert!(value.ends_with(" entries"), "{pack}: {value}");
        }
        assert_eq!(load_library(Path::new(&dir)).unwrap().names().count(), 33);
    }

    /// Large PonPon also has a PACK/SCRIPT.DAT, but no OF_ADV3 files.
    #[test]
    fn leaves_large_ponpon_to_its_backend() {
        let Some(dir) = std::env::var_os("LPP_GAME_DIR") else {
            eprintln!("LPP_GAME_DIR not set, skipping");
            return;
        };
        assert!(Adv3.detect(Path::new(&dir)).unwrap().is_none());
    }
}
