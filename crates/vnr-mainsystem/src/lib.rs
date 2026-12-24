//! VNRevival backend for Overflow's modular MainSystem engine
//! (`MainSystem.exe` with `scrth.dll`), the one of 妹でいこう！ (Imouto de
//! Ikou!, 2002).
//!
//! Data formats are read through the `overflow-mainsystem` crate from
//! VNTools-rs, whose `FORMATS.md` documents the engine this backend
//! follows.

pub mod assets;
pub mod backlog;
pub mod flags;
pub mod gallery;
pub mod game;
pub mod ini;
pub mod manpu;
pub mod message;
pub mod movie;
pub mod options;
pub mod stage;
pub mod title;
pub mod vm;
pub mod wipe;

use std::path::Path;
use std::sync::Arc;

use overflow_mainsystem::{Pack, Script};
use vnr_core::{Backend, BackendError, GameInfo, LaunchOptions, Session, find_ci};

use crate::assets::{PACKS, pack_dir, property};

/// The MainSystem backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct MainSystem;

/// The game's title from `PROPERTY.CNF` (`ApplicationTitle`).
pub fn title(dir: &Path) -> Option<String> {
    let data = std::fs::read(find_ci(dir, "PROPERTY.CNF")?).ok()?;
    let text = encoding_rs::SHIFT_JIS.decode(&data).0.into_owned();
    property(&text, "ApplicationTitle").filter(|t| !t.is_empty())
}

impl Backend for MainSystem {
    fn id(&self) -> &'static str {
        "mainsystem"
    }

    fn name(&self) -> &'static str {
        "Overflow MainSystem"
    }

    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, BackendError> {
        let ours = find_ci(dir, "MainSystem.exe").is_some()
            || (find_ci(dir, "PROPERTY.CNF").is_some()
                && vnr_core::resolve_ci(dir, "module/scrth.dll").is_some());
        if !ours {
            return Ok(None);
        }
        let Some(packs) = pack_dir(dir) else {
            return Err("MainSystem found but its pack folder is missing".into());
        };
        let mut details = Vec::new();
        for name in PACKS {
            let value = match find_ci(&packs, &format!("{name}.CMP")) {
                Some(path) => {
                    let pack = Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    format!("{} entries", pack.entries().len())
                }
                None if name == "SCRIPT" => {
                    return Err("MainSystem found but SCRIPT.CMP is missing".into());
                }
                None => "missing".to_string(),
            };
            details.push((format!("{name}.CMP"), value));
        }
        Ok(Some(GameInfo {
            engine: self.id(),
            title: title(dir).unwrap_or_else(|| "Unknown MainSystem game".to_string()),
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

/// Reads every script of `SCRIPT.CMP`.
pub fn load_library(root: &Path) -> Result<vm::Library, String> {
    let dir = pack_dir(root).ok_or("the pack folder is missing")?;
    let path = find_ci(&dir, "SCRIPT.CMP").ok_or("SCRIPT.CMP is missing")?;
    let mut pack = Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut library = vm::Library::default();
    for entry in pack.entries().to_vec() {
        if !entry.name.to_ascii_lowercase().ends_with(".scr") {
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
        let dir = std::env::temp_dir().join(format!("vnr-ms-detect-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_only_its_folders() {
        let dir = scratch_dir("only");
        assert_eq!(MainSystem.detect(&dir).unwrap(), None);
        fs::write(dir.join("OF_ADV2.INI"), "[OverflowADV2]\n").unwrap();
        assert_eq!(MainSystem.detect(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn executable_without_packs_is_an_error() {
        let dir = scratch_dir("nopacks");
        fs::write(dir.join("mainsystem.EXE"), b"").unwrap();
        let err = MainSystem.detect(&dir).unwrap_err();
        assert!(err.to_string().contains("pack"), "{err}");
        fs::create_dir_all(dir.join("pack")).unwrap();
        let err = MainSystem.detect(&dir).unwrap_err();
        assert!(err.to_string().contains("SCRIPT"), "{err}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn properties_are_read_without_comments() {
        let text = "#ApplicationData\nApplicationTitle = 妹でいこう！\n#PackFolder = X\nPackFolder  = PACK\\\n";
        assert_eq!(property(text, "applicationtitle").unwrap(), "妹でいこう！");
        assert_eq!(property(text, "PackFolder").unwrap(), "PACK\\");
    }

    /// Runs against a real install when `MAINSYSTEM_GAME_DIR` is set.
    #[test]
    fn detects_imouto_de_ikou() {
        let Some(dir) = std::env::var_os("MAINSYSTEM_GAME_DIR") else {
            eprintln!("MAINSYSTEM_GAME_DIR not set, skipping");
            return;
        };
        let info = MainSystem
            .detect(Path::new(&dir))
            .unwrap()
            .expect("not detected");
        assert_eq!(info.engine, "mainsystem");
        assert_eq!(info.title, "妹でいこう！");
        for (pack, value) in &info.details {
            assert!(value.ends_with(" entries"), "{pack}: {value}");
        }
        assert_eq!(load_library(Path::new(&dir)).unwrap().len(), 166);
    }
}
