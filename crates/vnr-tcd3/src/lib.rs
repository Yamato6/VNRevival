//! VNRevival backend for TOPCAT's engine with `TCD3` packs (`AO_VO.exe`),
//! the one of 果てしなく青い、この空の下で…。[完全版] (2009).
//!
//! Data formats are read through the `topcat-tcd3` crate from VNTools-rs,
//! whose `FORMATS.md` documents the engine this backend follows.

pub mod assets;
pub mod cockpit;
pub mod config;
pub mod extras;
pub mod game;
pub mod movie;
pub mod options;
pub mod rec;
pub mod scene;
pub mod screens;
pub mod sl;
pub mod sound;
pub mod system;
pub mod text;
pub mod vm;
pub mod window;

use std::path::Path;

use vnr_core::{Backend, BackendError, GameInfo, LaunchOptions, Session};

/// The title shown in the library.
pub const TITLE: &str = "果てしなく青い、この空の下で…。";

/// The backend of `AO_VO.exe`.
#[derive(Debug, Default, Clone, Copy)]
pub struct Tcd3;

impl Backend for Tcd3 {
    fn id(&self) -> &'static str {
        "tcd3"
    }

    fn name(&self) -> &'static str {
        "TOPCAT (TCD3)"
    }

    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, BackendError> {
        // The start-up list named after the executable is this engine's.
        if assets::find_startup(dir).is_none() {
            return Ok(None);
        }
        let assets = assets::Assets::open(dir)?;
        if assets.startup.packs().next().is_none() {
            return Err("the start-up list names no .TCD packs".into());
        }
        let details = assets
            .startup
            .packs()
            .map(|p| (format!("{p}.TCD"), "found".to_string()))
            .collect();
        Ok(Some(GameInfo {
            engine: self.id(),
            title: TITLE.to_string(),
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
        let dir = std::env::temp_dir().join(format!("vnr-tcd3-detect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(Tcd3.detect(&dir).unwrap(), None);
        // A .TSD alone is not the start-up list: it is named after the
        // executable beside it.
        fs::write(dir.join("AO_VO.TSD"), b"").unwrap();
        assert_eq!(Tcd3.detect(&dir).unwrap(), None);
        // With the executable, a list that names no packs is an error.
        fs::write(dir.join("ao_vo.exe"), b"").unwrap();
        assert!(Tcd3.detect(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Runs against a real install when `TCD3_GAME_DIR` is set.
    #[test]
    fn detects_aozora() {
        let Some(dir) = std::env::var_os("TCD3_GAME_DIR") else {
            eprintln!("TCD3_GAME_DIR not set, skipping");
            return;
        };
        let info = Tcd3.detect(Path::new(&dir)).unwrap().expect("not detected");
        assert_eq!(info.engine, "tcd3");
        assert_eq!(info.title, TITLE);
        let packs: Vec<&str> = info.details.iter().map(|(p, _)| p.as_str()).collect();
        assert!(packs.contains(&"DATA2.TCD"), "{packs:?}");
    }
}
