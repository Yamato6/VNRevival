//! VNRevival backend for build 201 of OverflowADV2, the engine of
//! ぷれじゃ〜ボックス (Pleasure Box, 2001).
//!
//! The bytecode is Pure Mail's, so the script machine, transitions,
//! characters and movies come from `vnr-adv2`; this crate has the build's
//! own function table and its minigame screens. Data formats are read
//! through the `overflow-adv2` crate from VNTools-rs, whose `FORMATS.md`
//! documents the build 201 layout.

pub mod choice;
pub mod extras;
pub mod game;
pub mod global;
pub mod history;
pub mod mods;
pub mod names;
pub mod options;
pub mod roll;
pub mod sanm;
pub mod save;
pub mod screens;
pub mod session;
pub mod stage;
pub mod window;

use std::path::Path;

use overflow_adv2::Pack;
use overflow_adv2::pack::Layout;
use vnr_adv2::PACKS;
use vnr_core::{Backend, BackendError, GameInfo, LaunchOptions, Session, find_ci, resolve_ci};

/// Known titles, recognised by their executable.
const TITLES: &[(&str, &str)] = &[("pleasure.exe", "ぷれじゃ〜ボックス")];

/// The OverflowADV2 build 201 backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct Pbox;

/// The number of entries of a pack, which must be in the build 201 layout.
fn entry_count(path: &Path) -> Result<usize, BackendError> {
    let pack = Pack::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if pack.layout() != Layout::Adv201 {
        return Err(format!("{}: not a build 201 pack", path.display()).into());
    }
    Ok(pack.entries().len())
}

impl Backend for Pbox {
    fn id(&self) -> &'static str {
        "pbox"
    }

    fn name(&self) -> &'static str {
        "OverflowADV2 build 201"
    }

    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, BackendError> {
        // Build 201 writes OF_ADV21.INI; Pure Mail's build writes
        // OF_ADV2.INI and keeps its packs in another layout.
        let has_ini = find_ci(dir, "OF_ADV21.INI").is_some();
        if !has_ini && find_ci(dir, "OF_ADV2.INI").is_some() {
            return Ok(None);
        }
        let Some(script) = resolve_ci(dir, "PACK/SCRIPT.DAT") else {
            if has_ini {
                return Err("OF_ADV21.INI found but PACK/SCRIPT.DAT is missing".into());
            }
            return Ok(None);
        };
        // Without the INI, only a build 201 script pack marks the folder.
        if !has_ini && !Pack::open(&script).is_ok_and(|pack| pack.layout() == Layout::Adv201) {
            return Ok(None);
        }

        let title = TITLES
            .iter()
            .find(|(exe, _)| find_ci(dir, exe).is_some())
            .map_or("Unknown OverflowADV2 build 201 game", |(_, title)| *title)
            .to_string();

        let mut details = Vec::new();
        for name in PACKS {
            let value = match resolve_ci(dir, &format!("PACK/{name}")) {
                Some(path) => format!("{} entries", entry_count(&path)?),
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
        let mut play = session::Play::new(
            &game.root,
            game.title.clone(),
            options.entry.as_deref(),
            options.font.clone(),
        )?;
        play.set_data_dir(options.saves.clone().or_else(|| vnr_core::save_dir(game)));
        play.set_mods_dir(options.mods.clone().or_else(|| vnr_core::mods_dir(game)));
        Ok(Box::new(play))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn scratch_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vnr-pbox-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn ini_without_scripts_is_an_error() {
        let dir = scratch_dir("ini");
        fs::write(dir.join("OF_ADV21.INI"), "[OverflowADV2]\n").unwrap();
        assert!(Pbox.detect(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Empty folders, Pure Mail's INI and the other games' installs are
    /// not ours.
    #[test]
    fn detects_only_its_folders() {
        let dir = scratch_dir("only");
        assert_eq!(Pbox.detect(&dir).unwrap(), None);
        fs::write(dir.join("OF_ADV2.INI"), "[OverflowADV2]\n").unwrap();
        assert_eq!(Pbox.detect(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();

        for var in [
            "ADV2_GAME_DIR",
            "ADV3_GAME_DIR",
            "LPP_GAME_DIR",
            "TCD3_GAME_DIR",
            "MAINSYSTEM_GAME_DIR",
        ] {
            let Some(dir) = std::env::var_os(var) else {
                eprintln!("{var} not set, skipping");
                continue;
            };
            assert_eq!(Pbox.detect(Path::new(&dir)).unwrap(), None, "{var}");
        }
    }

    /// Runs against a real install when `PBOX_GAME_DIR` is set.
    #[test]
    fn detects_pleasure_box() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let info = Pbox.detect(Path::new(&dir)).unwrap().expect("not detected");
        assert_eq!(info.engine, "pbox");
        assert_eq!(info.title, "ぷれじゃ〜ボックス");
        assert_eq!(info.details.len(), 4);
        for (pack, value) in &info.details {
            assert!(value.ends_with(" entries"), "{pack}: {value}");
        }
        let session = Pbox.open(&info, &LaunchOptions::default()).unwrap();
        assert_eq!(session.resolution(), (800, 600));
    }
}
