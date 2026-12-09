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
