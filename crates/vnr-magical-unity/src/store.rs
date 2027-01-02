//! What VNRevival keeps of the game on disk, in the game's save folder.
//! The original keeps nothing: no saves, no records.
//!
//! `extras.json` holds what was seen and heard, for VNRevival's extras:
//! the staff roll's pictures, the music, the endings and the movies.
//! `options.json` holds the player's options. A saved game is the state
//! a stage began with ([`Resume`]), which is played again from its start.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::flow::Resume;

const RECORD: &str = "extras.json";
const OPTIONS: &str = "options.json";
/// Version of [`SaveFile`].
const SAVE_VERSION: u32 = 1;

/// Writes a file through a temporary one, so that a failed write leaves
/// the old one.
fn write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, data)?;
    std::fs::rename(&temp, path)
}

/// What was seen and heard in any game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// Pictures of `GRAPHIC/EVT`, by name in lower case (`fin2a`).
    pub pictures: BTreeSet<String>,
    /// Music of `SOUND/BGM`, by name.
    pub tracks: BTreeSet<String>,
    /// Endings whose staff roll played, 1 … 8.
    pub endings: BTreeSet<u32>,
    /// Movies of `MOVIE`, by name in lower case.
    pub movies: BTreeSet<String>,
}

/// VNRevival's options for the game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// The mod whose texts are used.
    pub translation: Option<String>,
}

/// The record and the options on disk; without a folder nothing is
/// written.
#[derive(Debug, Default)]
pub struct Store {
    dir: Option<PathBuf>,
    pub record: Record,
    pub options: Options,
}

impl Store {
    /// Reads what `dir` holds; a file that cannot be read is reported and
    /// taken as empty.
    pub fn open(dir: PathBuf) -> Self {
        fn read<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
            let Ok(data) = std::fs::read(path) else {
                return T::default();
            };
            serde_json::from_slice(&data).unwrap_or_else(|e| {
                eprintln!("{}: {e}", path.display());
                T::default()
            })
        }
        Self {
            record: read(&dir.join(RECORD)),
            options: read(&dir.join(OPTIONS)),
            dir: Some(dir),
        }
    }

    /// Changes the record with `change`, and writes it if it changed.
    pub fn record(&mut self, change: impl FnOnce(&mut Record) -> bool) {
        if !change(&mut self.record) {
            return;
        }
        if let Err(e) = self.write(RECORD, &self.record) {
            eprintln!("could not save what was seen in the game: {e}");
        }
    }

    pub fn store_options(&self) {
        if let Err(e) = self.write(OPTIONS, &self.options) {
            eprintln!("could not save the game options: {e}");
        }
    }

    fn write(&self, name: &str, value: &impl Serialize) -> std::io::Result<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let json = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
        write(&dir.join(name), &json)
    }
}

/// A saved game: the state its stage began with. The drawn-question flags
/// are a string of `0` and `1`, one per question.
#[derive(Debug, Serialize, Deserialize)]
struct SaveFile {
    version: u32,
    stage: usize,
    lives: u32,
    clear_flags: u32,
    rand: u32,
    asked: String,
    current: usize,
}

pub fn save(resume: &Resume) -> Result<serde_json::Value, String> {
    serde_json::to_value(SaveFile {
        version: SAVE_VERSION,
        stage: resume.stage,
        lives: resume.lives,
        clear_flags: resume.clear_flags,
        rand: resume.rand,
        asked: resume
            .asked
            .iter()
            .map(|&a| if a { '1' } else { '0' })
            .collect(),
        current: resume.current,
    })
    .map_err(|e| e.to_string())
}

pub fn load(payload: &serde_json::Value) -> Result<Resume, String> {
    let fail = |e: &dyn std::fmt::Display| format!("this save cannot be read: {e}");
    let save = SaveFile::deserialize(payload).map_err(|e| fail(&e))?;
    if save.version != SAVE_VERSION {
        return Err(format!(
            "save format {} is not supported (expected {SAVE_VERSION})",
            save.version
        ));
    }
    let asked = (save.asked.chars())
        .map(|c| match c {
            '0' => Some(false),
            '1' => Some(true),
            _ => None,
        })
        .collect::<Option<Vec<bool>>>()
        .ok_or_else(|| fail(&"the asked questions are not 0 and 1"))?;
    Ok(Resume {
        stage: save.stage,
        lives: save.lives,
        clear_flags: save.clear_flags,
        rand: save.rand,
        asked,
        current: save.current,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_is_the_state_its_stage_began_with() {
        let resume = Resume {
            stage: 4,
            lives: 3,
            clear_flags: 3,
            rand: 0xdead_beef,
            asked: vec![true, false, false, true],
            current: 2,
        };
        let payload = save(&resume).unwrap();
        assert_eq!(payload["asked"], "1001");
        assert_eq!(load(&payload).unwrap(), resume);
        let mut other = payload.clone();
        other["version"] = 2.into();
        assert!(load(&other).unwrap_err().contains("format 2"));
        other = payload;
        other["asked"] = "10x1".into();
        assert!(load(&other).is_err());
    }

    #[test]
    fn the_record_is_written_when_it_changes() {
        let dir = std::env::temp_dir().join(format!("vnr-mu-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = Store::open(dir.clone());
        assert_eq!(store.record, Record::default());
        store.record(|r| r.endings.insert(3));
        store.record(|r| r.pictures.insert("fin3a".into()));
        store.options.translation = Some("en".into());
        store.store_options();
        let again = Store::open(dir.clone());
        assert_eq!(again.record.endings, BTreeSet::from([3]));
        assert!(again.record.pictures.contains("fin3a"));
        assert_eq!(again.options.translation.as_deref(), Some("en"));
        // Nothing new: nothing written.
        std::fs::remove_file(dir.join(RECORD)).unwrap();
        store.record(|r| r.endings.insert(3));
        assert!(!dir.join(RECORD).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
