//! The state the game keeps across playthroughs.
//!
//! The original has no save slots. It keeps one global state in `SAVE\`
//! (see `overflow_adv2::save`): the 4096 flags behind the engine
//! variables (`SAVEFL99.SAV`), the messages read (`SAVERD99.SAV`), the
//! options picked at choices (`SAVESW99.SAV`) and a stamp of the script
//! pack (`SAVETM99.SAV`). It reads them at startup and writes them back
//! at the start of `sys 54`, `96` and `d5` (`0x431160`). When the stamp
//! no longer matches the scripts, it deletes the read and choice records
//! and keeps the flags.
//!
//! VNRevival keeps the same state in its save folder: the flags in
//! `system.sav` (the layout of `SAVEFL99.SAV`, written at the same three
//! points), the messages read in `read.json` and the options picked in
//! `chosen.json`. Each starts from the original's file the first time it
//! is opened; the read and choice records only while the stamp matches.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use overflow_adv2::pack::Pack;
use overflow_adv2::save::{self, SCENE_BASE};
use overflow_adv2::script::Script;
use vnr_adv2::system::{ReadMessages, SystemData};
use vnr_core::resolve_ci;

/// Flag `LoadFlags` (`0x417080`) clears after reading the file:
/// `start.obj` shows an introduction once per run with it.
const PER_RUN_FLAG: usize = 0x24;

/// The original's state files of an install.
pub struct Original {
    root: PathBuf,
    /// `SAVETM99.SAV` matches the script pack.
    current: bool,
}

impl Original {
    pub fn new(root: &Path) -> Self {
        let head = |path: Option<PathBuf>| -> Option<Vec<u8>> {
            let mut bytes = Vec::new();
            fs::File::open(path?)
                .ok()?
                .take(save::STAMP_LEN as u64)
                .read_to_end(&mut bytes)
                .ok()?;
            Some(bytes)
        };
        let stamp = head(resolve_ci(root, "SAVE/SAVETM99.SAV"));
        let pack = head(resolve_ci(root, "PACK/SUB.DAT"))
            .or_else(|| head(resolve_ci(root, "PACK/SCRIPT.DAT")));
        let current = matches!((stamp, pack), (Some(s), Some(p)) if save::stamp_matches(&s, &p));
        Self {
            root: root.to_path_buf(),
            current,
        }
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        resolve_ci(&self.root, &format!("SAVE/{name}"))
    }

    /// `SAVEFL99.SAV`, kept whatever the stamp says.
    pub fn flags(&self) -> Option<PathBuf> {
        self.file("SAVEFL99.SAV")
    }

    /// `SAVERD99.SAV`, if it still belongs to the scripts.
    pub fn read(&self) -> Option<PathBuf> {
        self.file("SAVERD99.SAV").filter(|_| self.current)
    }

    /// `SAVESW99.SAV`, if it still belongs to the scripts.
    pub fn switches(&self) -> Option<PathBuf> {
        self.file("SAVESW99.SAV").filter(|_| self.current)
    }
}

/// Opens the flags kept in `path`, the first time from the original's
/// file, as the engine starts.
pub fn open_flags(path: PathBuf, original: &Original) -> SystemData {
    let mut system = SystemData::open(path, original.flags().as_deref()).unwrap_or_else(|e| {
        eprintln!("could not read the system data: {e}");
        SystemData::default()
    });
    start_up(&mut system);
    system
}

/// What the engine does to the flags as it starts: `LoadFlags` clears
/// [`PER_RUN_FLAG`] and `InitGamePaths` (`0x41b3c0`) sets the first
/// scene flag.
pub fn start_up(system: &mut SystemData) {
    system.set_flag(PER_RUN_FLAG, 0);
    system.set_flag(SCENE_BASE, 1);
}

/// Adds the records of the original's `SAVERD99.SAV` at `file` to
/// `read`; returns how many name a script of `scripts` (`SCRIPT.DAT`).
pub fn import_read(read: &mut ReadMessages, file: &Path, scripts: &Path) -> Result<usize, String> {
    let data = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let records = save::parse_read(&data).map_err(|e| format!("{}: {e}", file.display()))?;
    if records.is_empty() {
        return Ok(0);
    }
    let names = script_names(scripts)?;
    let mut count = 0;
    for record in records {
        if let Some(name) = names.get(&record.script) {
            read.mark(name, record.string);
            count += 1;
        }
    }
    read.flush().map_err(|e| e.to_string())?;
    Ok(count)
}

/// The scripts of a pack by the id in their header, named as the read
/// marks name them (lowercase, with `.obj`).
pub(crate) fn script_names(path: &Path) -> Result<BTreeMap<u16, String>, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut pack = Pack::open(path).map_err(|e| fail(&e))?;
    let entries = pack.entries().to_vec();
    let mut names = BTreeMap::new();
    for entry in entries {
        let name = entry.name.to_ascii_lowercase();
        if !name.ends_with(".obj") {
            continue;
        }
        let data = pack.read(&entry).map_err(|e| fail(&e))?;
        if let Ok(script) = Script::parse(&data) {
            names.insert(script.id, name);
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vnr-pbox-global-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The flags start from `SAVEFL99.SAV` with the startup changes;
    /// the records only while the stamp matches the scripts.
    #[test]
    fn imports_by_the_stamp() {
        let dir = scratch("stamp");
        fs::create_dir_all(dir.join("SAVE")).unwrap();
        fs::create_dir_all(dir.join("PACK")).unwrap();
        fs::write(dir.join("PACK/SCRIPT.DAT"), [0u8, 1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        let mut flags = vec![0u8; save::FLAG_BLOCK];
        flags[PER_RUN_FLAG * 4] = 1;
        flags[0x191 * 4] = 1;
        fs::write(dir.join("SAVE/SAVEFL99.SAV"), flags).unwrap();
        fs::write(dir.join("SAVE/SAVERD99.SAV"), []).unwrap();
        fs::write(dir.join("SAVE/SAVESW99.SAV"), []).unwrap();

        fs::write(dir.join("SAVE/SAVETM99.SAV"), [0u8, 9, 9, 9, 9, 9, 9, 9]).unwrap();
        let original = Original::new(&dir);
        assert!(original.read().is_some() && original.switches().is_some());
        // A patched script pack: the records belong to older scripts.
        fs::write(dir.join("SAVE/SAVETM99.SAV"), *b"1aaaaaaa").unwrap();
        let original = Original::new(&dir);
        assert!(original.read().is_none() && original.switches().is_none());

        let system = open_flags(dir.join("data/system.sav"), &original);
        assert_eq!(system.flag(0x191), 1);
        assert_eq!(system.flag(PER_RUN_FLAG), 0);
        assert_eq!(system.flag(SCENE_BASE), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
