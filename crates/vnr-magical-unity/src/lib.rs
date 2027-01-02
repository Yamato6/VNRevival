//! VNRevival backend for マジカル★ユニティー (MagicalUNITy, Overflow, 2003),
//! a quiz game with stages and bosses on the MainSystem generation of
//! サマー・ラディッシュ・バケーション！！ Ver1.1.
//!
//! The game has no scripts: its flow, scene lines and quiz rules are code
//! and tables in one module, `M-UNITY.sdll`. Packs and pictures are those
//! of 妹でいこう！, so their helpers come from `vnr-mainsystem`. Data formats
//! are read through the `overflow-mainsystem` crate from VNTools-rs, whose
//! `FORMATS.md` ("マジカル★ユニティー") documents what this backend follows.

pub mod extras;
pub mod flow;
pub mod game;
pub mod quiz;
pub mod store;

use std::path::Path;

use overflow_mainsystem::{GameModule, Pack};
use vnr_core::{Backend, BackendError, GameInfo, LaunchOptions, Session, find_ci, resolve_ci};
use vnr_mainsystem::assets::{pack_dir, property_file};

/// The packs of the pack folder.
pub const PACKS: [&str; 3] = ["GRAPHIC", "QUIZ", "SOUND"];

/// The game's own module, which holds the whole game.
pub const MODULE: &str = "module/M-UNITY.sdll";

/// The folder of the movies.
pub const MOVIES: &str = "MOVIE";

/// The backend of マジカル★ユニティー.
#[derive(Debug, Default, Clone, Copy)]
pub struct MagicalUnity;

impl Backend for MagicalUnity {
    fn id(&self) -> &'static str {
        "magical-unity"
    }

    fn name(&self) -> &'static str {
        "Overflow MainSystem (マジカル★ユニティー)"
    }

    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, BackendError> {
        let Some(module) = resolve_ci(dir, MODULE) else {
            return Ok(None);
        };
        if property_file(dir).is_none() {
            return Ok(None);
        }
        let data = std::fs::read(&module).map_err(|e| format!("{}: {e}", module.display()))?;
        let game = GameModule::read(&data).map_err(|e| format!("{}: {e}", module.display()))?;
        let Some(packs) = pack_dir(dir) else {
            return Err("M-UNITY.sdll found but its pack folder is missing".into());
        };
        let mut details = Vec::new();
        for name in PACKS {
            let Some(path) = find_ci(&packs, &format!("{name}.cmp")) else {
                return Err(format!("M-UNITY.sdll found but {name}.cmp is missing").into());
            };
            let pack = Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            details.push((
                format!("{name}.cmp"),
                format!("{} entries", pack.entries().len()),
            ));
        }
        let movies = resolve_ci(dir, MOVIES)
            .and_then(|d| std::fs::read_dir(d).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .ends_with(".avi")
            })
            .count();
        details.push((MOVIES.to_string(), format!("{movies} movies")));
        details.push((
            "M-UNITY.sdll".to_string(),
            format!(
                "{} stages, {} scene lines",
                game.stages.len(),
                game.scenes().map(|s| s.lines.len()).sum::<usize>()
            ),
        ));
        Ok(Some(GameInfo {
            engine: self.id(),
            title: vnr_mainsystem::title(dir).unwrap_or_else(|| "マジカル★ユニティー".to_string()),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vnr-mu-detect-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_only_its_folders() {
        let dir = scratch_dir("only");
        assert_eq!(MagicalUnity.detect(&dir).unwrap(), None);
        // The other MainSystem games: a property file, other modules.
        fs::write(dir.join("PROPERTY.CNF"), "PackFolder = PACK\\\n").unwrap();
        fs::create_dir_all(dir.join("module")).unwrap();
        fs::write(dir.join("module/SCRIPT.mod"), b"").unwrap();
        fs::write(dir.join("module/scrth.dll"), b"").unwrap();
        assert_eq!(MagicalUnity.detect(&dir).unwrap(), None);
        // The module without a property file is not a game folder.
        fs::remove_file(dir.join("PROPERTY.CNF")).unwrap();
        fs::write(dir.join("module/m-unity.SDLL"), b"").unwrap();
        assert_eq!(MagicalUnity.detect(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn another_build_of_the_module_is_an_error() {
        let dir = scratch_dir("build");
        fs::write(dir.join("M-UNITY.CNF"), "PackFolder = PACK\\\n").unwrap();
        fs::create_dir_all(dir.join("module")).unwrap();
        fs::write(dir.join("module/M-UNITY.sdll"), b"MZ").unwrap();
        let err = MagicalUnity.detect(&dir).unwrap_err();
        assert!(err.to_string().contains("M-UNITY.sdll"), "{err}");
        fs::remove_dir_all(dir).unwrap();
    }

    /// Runs against a real install when `MAGICAL_UNITY_GAME_DIR` is set.
    #[test]
    fn detects_magical_unity() {
        let Some(dir) = std::env::var_os("MAGICAL_UNITY_GAME_DIR") else {
            eprintln!("MAGICAL_UNITY_GAME_DIR not set, skipping");
            return;
        };
        let info = MagicalUnity
            .detect(Path::new(&dir))
            .unwrap()
            .expect("not detected");
        assert_eq!(info.engine, "magical-unity");
        assert_eq!(info.title, "マジカル★ユニティー");
        let details: Vec<String> = info
            .details
            .iter()
            .map(|(k, v)| format!("{k} {v}"))
            .collect();
        assert_eq!(
            details,
            [
                "GRAPHIC.cmp 139 entries",
                "QUIZ.cmp 1 entries",
                "SOUND.cmp 258 entries",
                "MOVIE 10 movies",
                "M-UNITY.sdll 5 stages, 51 scene lines"
            ]
        );
    }
}
