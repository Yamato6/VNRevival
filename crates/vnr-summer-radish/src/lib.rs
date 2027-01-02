//! VNRevival backend for the later MainSystem engine (`MainSystem.dll`
//! with `SCRIPT.mod`), the one of サマー・ラディッシュ・バケーション！！
//! (Summer Radish Vacation!!, 2004), also played by サマーラディッシュ２ and
//! ＬＯＳＴ－Ｍ.
//!
//! Packs and pictures are those of 妹でいこう！, so their helpers come from
//! `vnr-mainsystem`; the scripts are XML and every module has functions
//! of its own. Data formats are read through the `overflow-mainsystem`
//! crate from VNTools-rs, whose `FORMATS.md` documents the engine this
//! backend follows.

pub mod assets;
pub mod config;
pub mod extras;
pub mod game;
pub mod names;
pub mod options;
pub mod originals;
pub mod screens;
pub mod stage;
pub mod store;
pub mod title;
pub mod vm;
pub mod window;

use std::path::Path;

use overflow_mainsystem::xml_script::{
    self, PLACES, SUMMER_RADISH2_PLACES, Signature, UNIFORM_BASES,
};
use overflow_mainsystem::{Pack, PackError};
use vnr_core::{Backend, BackendError, GameInfo, LaunchOptions, Session, find_ci, resolve_ci};
use vnr_mainsystem::assets::{pack_dir, property_file};

/// The packs of the pack folder.
pub const PACKS: [&str; 5] = ["GRAPHIC", "INI", "SCRIPT", "SOUND", "VOICE"];

/// The games this crate plays: they share every module but the game's
/// own one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    /// サマー・ラディッシュ・バケーション！！ Ver1.1 (`SummerRadish.sdll`).
    Vacation,
    /// サマーラディッシュ２ (`SummerRadish2.sdll`, patch packs).
    Two,
    /// ＬＯＳＴ－Ｍ (`Lost-M.conf`): Summer Radish 2's modules without a
    /// module of its own, so only the stock screens; patch packs.
    LostM,
}

impl Edition {
    /// The game's own module, which tells the editions apart; ＬＯＳＴ－Ｍ
    /// has none.
    pub fn module(self) -> Option<&'static str> {
        match self {
            Edition::Vacation => Some("module/SummerRadish.sdll"),
            Edition::Two => Some("module/SummerRadish2.sdll"),
            Edition::LostM => None,
        }
    }

    /// The engine function `name` as this edition's modules register it;
    /// `None` for a function the game does not have.
    pub fn signature(self, name: &str) -> Option<&'static Signature> {
        match self {
            Edition::Vacation => xml_script::signature(name),
            Edition::Two => xml_script::summer_radish2_signature(name),
            Edition::LostM => {
                xml_script::signature(name).filter(|s| s.module != "SummerRadish.sdll")
            }
        }
    }

    /// What each name plate says, by row.
    pub fn speakers(self) -> &'static [&'static str] {
        match self {
            Edition::Vacation => &window::SPEAKERS,
            Edition::Two => &window::SPEAKERS2,
            Edition::LostM => &window::LOST_M_SPEAKERS,
        }
    }

    /// Whether name plate 0 is the hero's, written with his name once he
    /// is renamed (Ver1.1, ＬＯＳＴ－Ｍ; in Summer Radish 2 it is りでる's).
    pub fn hero_plate(self) -> bool {
        self != Edition::Two
    }

    /// The places by number, which `MAPSELECT` gives and whose variable
    /// `CHAR_<place>` says who is there.
    pub fn places(self) -> &'static [&'static str] {
        match self {
            Edition::Vacation => &PLACES,
            Edition::Two => &SUMMER_RADISH2_PLACES,
            Edition::LostM => &[],
        }
    }

    /// The opening movie, in the game's folder: `S2_000` plays it in
    /// Summer Radish 2, `0G` in ＬＯＳＴ－Ｍ, `proro` in Ver1.1.
    pub fn opening_movie(self) -> &'static str {
        match self {
            Edition::Vacation => "summer_op.mpg",
            Edition::Two | Edition::LostM => "opening.mpg",
        }
    }

    /// The movie the title's extras play once the game is cleared
    /// (`_SPMOVIE` of ＬＯＳＴ－Ｍ's `START`), in the game's folder.
    pub fn extra_movie(self) -> Option<&'static str> {
        (self == Edition::LostM).then_some("spmovie.mpg")
    }

    /// What `UNISELECT` adds to the uniform chosen to set `制服番号` and
    /// `EV制服` (ＬＯＳＴ－Ｍ has no `UNISELECT`).
    pub fn uniform_bases(self) -> (i32, i32) {
        UNIFORM_BASES[match self {
            Edition::Vacation | Edition::LostM => 0,
            Edition::Two => 1,
        }]
    }

    /// Whether a new game begins with the uniforms (`UNISELECT`); in
    /// ＬＯＳＴ－Ｍ it begins after the name entry.
    pub fn chooses_uniform(self) -> bool {
        self != Edition::LostM
    }

    /// Whether saves are made in `EasySaveLoad.sdll`'s dialog (Summer
    /// Radish 2, ＬＯＳＴ－Ｍ): titles without the progress, and the text of
    /// the last `RESOURCE` as the comment, where Ver1.1's own dialog names
    /// `進行状況` and leaves the comment empty.
    pub fn easy_save_load(self) -> bool {
        self != Edition::Vacation
    }

    /// The edition of a folder that holds the XML engine (`SCRIPT.mod`).
    /// ＬＯＳＴ－Ｍ is known by its property file; a folder without either
    /// Summer Radish's module is taken as Ver1.1, as before Summer Radish
    /// 2 was known.
    pub fn of(dir: &Path) -> Option<Edition> {
        let property = property_file(dir)?;
        resolve_ci(dir, "module/SCRIPT.mod")?;
        let name = property.file_name()?.to_string_lossy();
        Some(if name.eq_ignore_ascii_case("Lost-M.conf") {
            Edition::LostM
        } else if Edition::Two
            .module()
            .and_then(|m| resolve_ci(dir, m))
            .is_some()
        {
            Edition::Two
        } else {
            Edition::Vacation
        })
    }
}

/// Patch packs (`SCRIPT000.cmp`, …), which the engine searches before the
/// main pack of the same name, sorted by name.
pub fn patch_packs(packs: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(packs)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| {
            let Some(stem) = name
                .strip_suffix(".cmp")
                .or_else(|| name.strip_suffix(".CMP"))
            else {
                return false;
            };
            let (base, number) = stem.split_at(stem.len().saturating_sub(3));
            number.len() == 3
                && number.bytes().all(|b| b.is_ascii_digit())
                && PACKS.iter().any(|p| p.eq_ignore_ascii_case(base))
        })
        .collect();
    names.sort();
    names
}

fn detect(
    dir: &Path,
    edition: Edition,
    engine: &'static str,
) -> Result<Option<GameInfo>, BackendError> {
    // SCRIPT.mod is the module that reads XML scripts; the engine of
    // 妹でいこう！ has ScriptSystem.mod in its place.
    if Edition::of(dir) != Some(edition) {
        return Ok(None);
    }
    let Some(packs) = pack_dir(dir) else {
        return Err("MainSystem found but its pack folder is missing".into());
    };
    let mut details = Vec::new();
    let entries = |name: &str| -> Result<String, BackendError> {
        let path = packs.join(name);
        let pack = Pack::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(format!("{} entries", pack.entries().len()))
    };
    for name in PACKS {
        let value = match find_ci(&packs, &format!("{name}.cmp")) {
            Some(path) => entries(&path.file_name().unwrap().to_string_lossy())?,
            None if name == "SCRIPT" => {
                return Err("MainSystem found but SCRIPT.cmp is missing".into());
            }
            None => "missing".to_string(),
        };
        details.push((format!("{name}.cmp"), value));
    }
    for name in patch_packs(&packs) {
        // The engine skips a patch pack that does not open, such as
        // ＬＯＳＴ－Ｍ's `VOICE000.cmp`, which is the stub alone.
        let value = match Pack::open(packs.join(&name)) {
            Ok(pack) => format!("{} entries", pack.entries().len()),
            Err(PackError::StubOnly) => "stub only, skipped".to_string(),
            Err(_) => "unreadable, skipped".to_string(),
        };
        details.push((name, value));
    }
    Ok(Some(GameInfo {
        engine,
        title: vnr_mainsystem::title(dir).unwrap_or_else(|| "Unknown MainSystem game".to_string()),
        root: dir.to_path_buf(),
        details,
    }))
}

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
        detect(dir, Edition::Vacation, self.id())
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

/// The backend of サマーラディッシュ２: the same engine with its own module
/// and patch packs.
#[derive(Debug, Default, Clone, Copy)]
pub struct SummerRadish2;

impl Backend for SummerRadish2 {
    fn id(&self) -> &'static str {
        "summer-radish2"
    }

    fn name(&self) -> &'static str {
        "Overflow MainSystem (XML scripts, Summer Radish 2)"
    }

    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, BackendError> {
        detect(dir, Edition::Two, self.id())
    }

    fn open(
        &self,
        game: &GameInfo,
        options: &LaunchOptions,
    ) -> Result<Box<dyn Session>, BackendError> {
        SummerRadish.open(game, options)
    }
}

/// The backend of ＬＯＳＴ－Ｍ: Summer Radish 2's engine without a module
/// of its own.
#[derive(Debug, Default, Clone, Copy)]
pub struct LostM;

impl Backend for LostM {
    fn id(&self) -> &'static str {
        "lost-m"
    }

    fn name(&self) -> &'static str {
        "Overflow MainSystem (XML scripts, LOST-M)"
    }

    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, BackendError> {
        detect(dir, Edition::LostM, self.id())
    }

    fn open(
        &self,
        game: &GameInfo,
        options: &LaunchOptions,
    ) -> Result<Box<dyn Session>, BackendError> {
        SummerRadish.open(game, options)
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
        assert_eq!(SummerRadish2.detect(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn each_edition_claims_only_its_folders() {
        let dir = scratch_dir("editions");
        fs::write(dir.join("SRadish2.conf"), "PackFolder = PACK\\\n").unwrap();
        fs::create_dir_all(dir.join("module")).unwrap();
        fs::write(dir.join("module/SCRIPT.mod"), b"").unwrap();
        fs::create_dir_all(dir.join("PACK")).unwrap();
        // Ver1.1: no module of Summer Radish 2.
        assert_eq!(Edition::of(&dir), Some(Edition::Vacation));
        assert_eq!(SummerRadish2.detect(&dir).unwrap(), None);
        assert!(SummerRadish.detect(&dir).is_err(), "SCRIPT.cmp is missing");
        fs::write(dir.join("module/summerradish2.SDLL"), b"").unwrap();
        assert_eq!(Edition::of(&dir), Some(Edition::Two));
        assert_eq!(SummerRadish.detect(&dir).unwrap(), None);
        let err = SummerRadish2.detect(&dir).unwrap_err();
        assert!(err.to_string().contains("SCRIPT"), "{err}");
        assert_eq!(LostM.detect(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lost_m_is_known_by_its_property_file() {
        let dir = scratch_dir("lostm");
        fs::write(dir.join("lost-m.CONF"), "PackFolder = PACK\\\n").unwrap();
        // Without SCRIPT.mod the folder is no XML engine.
        assert_eq!(Edition::of(&dir), None);
        fs::create_dir_all(dir.join("module")).unwrap();
        fs::write(dir.join("module/SCRIPT.mod"), b"").unwrap();
        assert_eq!(Edition::of(&dir), Some(Edition::LostM));
        assert_eq!(SummerRadish.detect(&dir).unwrap(), None);
        assert_eq!(SummerRadish2.detect(&dir).unwrap(), None);
        let err = LostM.detect(&dir).unwrap_err();
        assert!(err.to_string().contains("pack"), "{err}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lost_m_has_only_the_shared_functions() {
        let lost_m = Edition::LostM;
        assert!(lost_m.signature("MESSAGE").is_some());
        assert!(lost_m.signature("EASYCGMODE").is_some());
        for name in ["MAPSELECT", "UNISELECT", "TOPLADY"] {
            assert!(lost_m.signature(name).is_none(), "{name}");
        }
    }

    #[test]
    fn patch_packs_are_numbered_main_packs() {
        let dir = scratch_dir("patches");
        for name in [
            "SCRIPT.cmp",
            "SCRIPT000.cmp",
            "graphic099.CMP",
            "VOICE00.cmp",
            "OTHER000.cmp",
            "INI000.txt",
        ] {
            fs::write(dir.join(name), b"").unwrap();
        }
        assert_eq!(patch_packs(&dir), ["SCRIPT000.cmp", "graphic099.CMP"]);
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

    /// Runs against a real install when `SUMMER_RADISH2_GAME_DIR` is set.
    #[test]
    fn detects_summer_radish2() {
        let Some(dir) = std::env::var_os("SUMMER_RADISH2_GAME_DIR") else {
            eprintln!("SUMMER_RADISH2_GAME_DIR not set, skipping");
            return;
        };
        let dir = Path::new(&dir);
        assert_eq!(SummerRadish.detect(dir).unwrap(), None);
        let info = SummerRadish2.detect(dir).unwrap().expect("not detected");
        assert_eq!(info.engine, "summer-radish2");
        assert_eq!(info.title, "サマーラディッシュ２");
        let details: Vec<String> = info
            .details
            .iter()
            .map(|(k, v)| format!("{k} {v}"))
            .collect();
        assert_eq!(
            details,
            [
                "GRAPHIC.cmp 586 entries",
                "INI.cmp 10 entries",
                "SCRIPT.cmp 65 entries",
                "SOUND.cmp 144 entries",
                "VOICE.cmp 6955 entries",
                "GRAPHIC000.cmp 2 entries",
                "INI000.cmp 4 entries",
                "SCRIPT000.cmp 53 entries",
                "VOICE000.cmp 4 entries"
            ]
        );
    }

    /// Runs against a real install when `LOST_M_GAME_DIR` is set.
    #[test]
    fn detects_lost_m() {
        let Some(dir) = std::env::var_os("LOST_M_GAME_DIR") else {
            eprintln!("LOST_M_GAME_DIR not set, skipping");
            return;
        };
        let dir = Path::new(&dir);
        assert_eq!(SummerRadish.detect(dir).unwrap(), None);
        assert_eq!(SummerRadish2.detect(dir).unwrap(), None);
        let info = LostM.detect(dir).unwrap().expect("not detected");
        assert_eq!(info.engine, "lost-m");
        assert_eq!(info.title, "ＬＯＳＴ－Ｍ");
        let details: Vec<String> = info
            .details
            .iter()
            .map(|(k, v)| format!("{k} {v}"))
            .collect();
        assert_eq!(
            details,
            [
                "GRAPHIC.cmp 644 entries",
                "INI.cmp 10 entries",
                "SCRIPT.cmp 103 entries",
                "SOUND.cmp 449 entries",
                "VOICE.cmp 4435 entries",
                "GRAPHIC000.cmp 6 entries",
                "VOICE000.cmp stub only, skipped"
            ]
        );
    }
}
