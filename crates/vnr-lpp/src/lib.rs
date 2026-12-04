//! VNRevival backend for Overflow's first engine (`MAIN.EXE`), the one of
//! Large PonPon (1999).
//!
//! Data formats are read through the `overflow-lpp` crate from VNTools-rs,
//! whose `FORMATS.md` documents the engine this backend follows.

pub mod assets;
pub mod extras;
pub mod game;
pub mod options;
pub mod scene;
pub mod screens;
pub mod system;
pub mod text;
pub mod transition;
pub mod vm;
pub mod window;

use std::path::Path;

use overflow_lpp::Pack;
use vnr_core::{Backend, BackendError, GameInfo, LaunchOptions, Session, find_ci, resolve_ci};

/// Packs the engine loads, in the order they are reported.
pub const PACKS: [&str; 3] = ["SCRIPT.DAT", "GRAPHIC.DAT", "SOUND.DAT"];

/// The backend of `MAIN.EXE`.
#[derive(Debug, Default, Clone, Copy)]
pub struct Lpp;

impl Backend for Lpp {
    fn id(&self) -> &'static str {
        "lpp"
    }

    fn name(&self) -> &'static str {
        "Overflow (Large PonPon)"
    }

    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, BackendError> {
        // MAINSYS.INI is this engine's; its scripts are required to play.
        if find_ci(dir, "MAINSYS.INI").is_none() {
            return Ok(None);
        }
        let Some(script) = resolve_ci(dir, "PACK/SCRIPT.DAT") else {
            return Err("MAINSYS.INI found but PACK/SCRIPT.DAT is missing".into());
        };
        let mut details = Vec::new();
        for name in PACKS {
            let path = if name == "SCRIPT.DAT" {
                Some(script.clone())
            } else {
                resolve_ci(dir, &format!("PACK/{name}"))
            };
            let value = match path {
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
            title: "Large PonPon".to_string(),
            root: dir.to_path_buf(),
            details,
        }))
    }

    fn open(
        &self,
        game: &GameInfo,
        options: &LaunchOptions,
    ) -> Result<Box<dyn Session>, BackendError> {
        let mut running = game::Game::new(
            &game.root,
            game.title.clone(),
            options.entry.as_deref(),
            options.font.clone(),
        )?;
        running.set_data_dir(options.saves.clone().or_else(|| vnr_core::save_dir(game)));
        running.set_mods_dir(options.mods.clone().or_else(|| vnr_core::mods_dir(game)));
        Ok(Box::new(running))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn detects_only_its_folders() {
        let dir = std::env::temp_dir().join(format!("vnr-lpp-detect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(Lpp.detect(&dir).unwrap(), None);
        fs::write(
            dir.join("MAINSYS.INI"),
            "[ConfigData]
",
        )
        .unwrap();
        assert!(Lpp.detect(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Runs against a real install when `LPP_GAME_DIR` is set.
    #[test]
    fn detects_large_ponpon() {
        let Some(dir) = std::env::var_os("LPP_GAME_DIR") else {
            eprintln!("LPP_GAME_DIR not set, skipping");
            return;
        };
        let info = Lpp.detect(Path::new(&dir)).unwrap().expect("not detected");
        assert_eq!(info.title, "Large PonPon");
        assert_eq!(info.details.len(), 3);
    }
}
