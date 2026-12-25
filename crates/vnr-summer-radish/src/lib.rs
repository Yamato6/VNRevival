//! VNRevival backend for the later MainSystem engine (`MainSystem.dll`
//! with `SCRIPT.mod`), the one of サマー・ラディッシュ・バケーション！！
//! (Summer Radish Vacation!!, 2004).
//!
//! Packs and pictures are those of 妹でいこう！, so their helpers come from
//! `vnr-mainsystem`; the scripts are XML and every module has functions
//! of its own. Data formats are read through the `overflow-mainsystem`
//! crate from VNTools-rs, whose `FORMATS.md` documents the engine this
//! backend follows.

pub mod assets;
pub mod config;
pub mod game;
pub mod names;
pub mod screens;
pub mod stage;
pub mod title;
pub mod vm;
pub mod window;

use std::path::Path;

use overflow_mainsystem::Pack;
use vnr_core::{Backend, BackendError, GameInfo, LaunchOptions, Session, find_ci, resolve_ci};
use vnr_mainsystem::assets::pack_dir;

/// The packs of the pack folder.
pub const PACKS: [&str; 5] = ["GRAPHIC", "INI", "SCRIPT", "SOUND", "VOICE"];

/// The backend of MainSystem with XML scripts.
#[derive(Debug, Default, Clone, Copy)]
pub struct SummerRadish;

impl Backend for SummerRadish {
    fn id(&self) -> &'static str {
        "summer-radish"
    }

    fn name(&self) -> &'static str {
        "Overflow MainSystem (XML scripts)"
    }

    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, BackendError> {
        // SCRIPT.mod is the module that reads XML scripts; the engine of
        // 妹でいこう！ has ScriptSystem.mod in its place.
        if find_ci(dir, "PROPERTY.CNF").is_none() || resolve_ci(dir, "module/SCRIPT.mod").is_none()
        {
            return Ok(None);
        }
        let Some(packs) = pack_dir(dir) else {
            return Err("MainSystem found but its pack folder is missing".into());
        };
        let mut details = Vec::new();
        for name in PACKS {
            let value = match find_ci(&packs, &format!("{name}.cmp")) {
                Some(path) => {
                    let pack = Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    format!("{} entries", pack.entries().len())
                }
                None if name == "SCRIPT" => {
                    return Err("MainSystem found but SCRIPT.cmp is missing".into());
                }
                None => "missing".to_string(),
            };
            details.push((format!("{name}.cmp"), value));
        }
        Ok(Some(GameInfo {
            engine: self.id(),
            title: vnr_mainsystem::title(dir)
                .unwrap_or_else(|| "Unknown MainSystem game".to_string()),
            root: dir.to_path_buf(),
            details,
        }))
    }

    fn open(
        &self,
        game: &GameInfo,
        _options: &LaunchOptions,
    ) -> Result<Box<dyn Session>, BackendError> {
        Ok(Box::new(game::Game::new(&game.root, game.title.clone())?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vnr-sr-detect-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_only_its_folders() {
        let dir = scratch_dir("only");
        assert_eq!(SummerRadish.detect(&dir).unwrap(), None);
        // The older engine: the same property file, other modules.
        fs::write(dir.join("PROPERTY.CNF"), "PackFolder = PACK\\\n").unwrap();
        fs::create_dir_all(dir.join("module")).unwrap();
        fs::write(dir.join("module/ScriptSystem.mod"), b"").unwrap();
        fs::write(dir.join("module/scrth.dll"), b"").unwrap();
        assert_eq!(SummerRadish.detect(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn modules_without_packs_are_an_error() {
        let dir = scratch_dir("nopacks");
        fs::write(dir.join("PROPERTY.CNF"), "PackFolder = PACK\\\n").unwrap();
        fs::create_dir_all(dir.join("module")).unwrap();
        fs::write(dir.join("module/script.MOD"), b"").unwrap();
        let err = SummerRadish.detect(&dir).unwrap_err();
        assert!(err.to_string().contains("pack"), "{err}");
        fs::create_dir_all(dir.join("pack")).unwrap();
        let err = SummerRadish.detect(&dir).unwrap_err();
        assert!(err.to_string().contains("SCRIPT"), "{err}");
        fs::remove_dir_all(dir).unwrap();
    }

    /// Runs against a real install when `SUMMER_RADISH_GAME_DIR` is set.
    #[test]
    fn detects_summer_radish() {
        let Some(dir) = std::env::var_os("SUMMER_RADISH_GAME_DIR") else {
            eprintln!("SUMMER_RADISH_GAME_DIR not set, skipping");
            return;
        };
        let info = SummerRadish
            .detect(Path::new(&dir))
            .unwrap()
            .expect("not detected");
        assert_eq!(info.engine, "summer-radish");
        assert_eq!(info.title, "サマー・ラディッシュ・バケーション！！ Ver1.1");
        let counts: Vec<&str> = info.details.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(
            counts,
            [
                "379 entries",
                "8 entries",
                "167 entries",
                "186 entries",
                "5236 entries"
            ]
        );
    }
}
