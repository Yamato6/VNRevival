//! What outlives a playthrough: the global flags, the messages read and
//! the music heard.
//!
//! **Global flags.** Bytes `0x80`–`0x1FF` of the flag block (`f1024`–
//! `f4095`: CG unlocks, scenes, `f4000` "finished") are kept across saves:
//! the original ORs them from every save slot it reads into a global copy,
//! and every load ORs that copy back (`Ini_LoadMainSys` `0x413a30`, save
//! reading `0x4150d0`). VNRevival keeps the copy in `global.json`, imported
//! once from the original's `SAVEDATA/SAVEDATAnn.DAT`.
//!
//! **Endings seen.** `ENDING.OBJ` counts the playthroughs finished in
//! `b21` (up to 100), and キリシマ's events want at least one. The original
//! keeps the count in the automatic save, file 99: reading that file takes
//! its byte `0x215` (`b21`), and reading any file puts it back into the
//! variables (`0x4150d0`). It reads every file at start-up, so a new game
//! has it too. VNRevival keeps it in `global.json` with the flags.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The global part of the flag block, in bytes.
pub const GLOBAL_START: usize = 0x80;
pub const GLOBAL_END: usize = 0x200;
const GLOBAL_LEN: usize = GLOBAL_END - GLOBAL_START;

/// Where the variable block starts in an original save file.
const SAVE_BLOCK: usize = 0x20;

/// `b21`, the playthroughs finished, and where the original keeps it.
pub const PLAYS_BYTE: usize = 21;
const PLAYS_OFFSET: usize = 0x200 + PLAYS_BYTE;
const AUTOSAVE: &str = "SAVEDATA99.DAT";

/// `global.json`: the flags, and the playthroughs finished. Older files
/// hold only the flags.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum Stored {
    Both { flags: Vec<u8>, plays: u8 },
    Flags(Vec<u8>),
}

/// The global flags.
#[derive(Debug, Clone)]
pub struct GlobalFlags {
    bytes: Vec<u8>,
    plays: u8,
    path: Option<PathBuf>,
    dirty: bool,
}

impl Default for GlobalFlags {
    fn default() -> Self {
        Self {
            bytes: vec![0; GLOBAL_LEN],
            plays: 0,
            path: None,
            dirty: false,
        }
    }
}

impl GlobalFlags {
    /// Reads `path`, or the original's save slots in `import` (a
    /// `SAVEDATA` folder) the first time.
    pub fn open(path: PathBuf, import: Option<&Path>) -> Self {
        let mut flags = Self {
            path: Some(path.clone()),
            ..Self::default()
        };
        let stored: Option<Stored> = fs::read(&path)
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok());
        match stored {
            Some(Stored::Both {
                flags: bytes,
                plays,
            }) => {
                flags.merge(&bytes);
                flags.plays = plays;
            }
            Some(Stored::Flags(bytes)) => {
                flags.merge(&bytes);
            }
            None => {
                if let Some(dir) = import {
                    flags.import(dir);
                }
                flags.dirty = true;
                if let Err(e) = flags.store() {
                    eprintln!("could not save the global flags: {e}");
                }
            }
        }
        flags.dirty = false;
        flags
    }

    /// ORs in the global flags of every `SAVEDATAnn.DAT` in `dir`.
    fn import(&mut self, dir: &Path) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_uppercase();
            if !(name.starts_with("SAVEDATA") && name.ends_with(".DAT")) {
                continue;
            }
            if let Ok(data) = fs::read(entry.path())
                && data.len() >= SAVE_BLOCK + GLOBAL_END
            {
                self.merge(&data[SAVE_BLOCK + GLOBAL_START..SAVE_BLOCK + GLOBAL_END]);
                if name == AUTOSAVE
                    && let Some(&plays) = data.get(SAVE_BLOCK + PLAYS_OFFSET)
                {
                    self.plays = plays;
                }
            }
        }
    }

    /// ORs `bytes` (the global part) in; returns whether anything new
    /// was set.
    pub fn merge(&mut self, bytes: &[u8]) -> bool {
        let mut new = false;
        for (d, s) in self.bytes.iter_mut().zip(bytes) {
            if *d | s != *d {
                *d |= s;
                new = true;
            }
        }
        self.dirty |= new;
        new
    }

    /// ORs the global flags of a whole flag block in.
    pub fn merge_block(&mut self, flags: &[u8]) -> bool {
        flags
            .get(GLOBAL_START..GLOBAL_END)
            .is_some_and(|g| self.merge(g))
    }

    /// Takes the playthroughs finished from `b21` of the machine;
    /// returns whether the count grew.
    pub fn merge_plays(&mut self, bytes: &[u8]) -> bool {
        let plays = bytes.get(PLAYS_BYTE).copied().unwrap_or(0);
        let new = plays > self.plays;
        if new {
            self.plays = plays;
            self.dirty = true;
        }
        new
    }

    /// Puts the playthroughs finished into `b21`.
    pub fn apply_plays(&self, bytes: &mut [u8]) {
        if let Some(b) = bytes.get_mut(PLAYS_BYTE) {
            *b = self.plays;
        }
    }

    /// The playthroughs finished.
    pub fn plays(&self) -> u8 {
        self.plays
    }

    /// ORs the global flags into a whole flag block.
    pub fn apply(&self, flags: &mut [u8]) {
        if let Some(g) = flags.get_mut(GLOBAL_START..GLOBAL_END) {
            for (d, s) in g.iter_mut().zip(&self.bytes) {
                *d |= s;
            }
        }
    }

    /// Flag `n` (a number of the whole block).
    pub fn flag(&self, n: usize) -> bool {
        n.checked_sub(GLOBAL_START * 8)
            .and_then(|n| self.bytes.get(n / 8).map(|b| b & (1 << (n % 8)) != 0))
            .unwrap_or(false)
    }

    /// Writes `global.json` if anything changed.
    pub fn store(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if !self.dirty {
            return Ok(());
        }
        let stored = Stored::Both {
            flags: self.bytes.clone(),
            plays: self.plays,
        };
        write_json(path, &stored)?;
        self.dirty = false;
        Ok(())
    }
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, serde_json::to_vec(value).map_err(io::Error::other)?)
}

fn read_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    fs::read(path)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}

/// Messages read in any playthrough, by script and offset, so that
/// skipping stops at new text. Kept in `read.json`, written every few
/// new messages and when dropped.
#[derive(Debug, Default)]
pub struct ReadMessages {
    read: BTreeMap<String, BTreeSet<usize>>,
    path: Option<PathBuf>,
    unsaved: usize,
}

/// New messages kept in memory before `read.json` is written again.
const READ_BATCH: usize = 20;

impl ReadMessages {
    pub fn open(path: PathBuf) -> Self {
        Self {
            read: read_json(&path),
            path: Some(path),
            unsaved: 0,
        }
    }

    pub fn is_read(&self, script: &str, offset: usize) -> bool {
        self.read
            .get(&script.to_ascii_uppercase())
            .is_some_and(|s| s.contains(&offset))
    }

    /// Records a message; returns whether it is new.
    pub fn mark(&mut self, script: &str, offset: usize) -> bool {
        let new = (self.read.entry(script.to_ascii_uppercase()).or_default()).insert(offset);
        if new {
            self.unsaved += 1;
            if self.unsaved >= READ_BATCH
                && let Err(e) = self.flush()
            {
                eprintln!("could not save the messages read: {e}");
            }
        }
        new
    }

    pub fn flush(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if self.unsaved == 0 {
            return Ok(());
        }
        write_json(path, &self.read)?;
        self.unsaved = 0;
        Ok(())
    }
}

impl Drop for ReadMessages {
    fn drop(&mut self) {
        if let Err(e) = self.flush() {
            eprintln!("could not save the messages read: {e}");
        }
    }
}

/// Songs heard (`TMnnn` numbers), kept in `music.json`.
#[derive(Debug, Clone, Default)]
pub struct HeardTracks {
    tracks: BTreeSet<i32>,
    path: Option<PathBuf>,
}

impl HeardTracks {
    pub fn open(path: PathBuf) -> Self {
        Self {
            tracks: read_json(&path),
            path: Some(path),
        }
    }

    pub fn heard(&self, track: i32) -> bool {
        self.tracks.contains(&track)
    }

    /// Records a track; written at once when it is new.
    pub fn hear(&mut self, track: i32) {
        if !self.tracks.insert(track) {
            return;
        }
        if let Some(path) = &self.path
            && let Err(e) = write_json(path, &self.tracks)
        {
            eprintln!("could not save the music heard: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vnr-lpp-system-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn global_flags_are_imported_and_merged() {
        let dir = temp("global");
        let saves = dir.join("SAVEDATA");
        fs::create_dir_all(&saves).unwrap();
        let mut slot = vec![0u8; SAVE_BLOCK + 0x600];
        // f4000: byte 500, bit 0.
        slot[SAVE_BLOCK + 500] = 1;
        // Not global: f8.
        slot[SAVE_BLOCK + 1] = 1;
        fs::write(saves.join("SAVEDATA03.DAT"), &slot).unwrap();
        // Two endings seen, kept by the automatic save only.
        slot[SAVE_BLOCK + PLAYS_OFFSET] = 2;
        fs::write(saves.join("SAVEDATA99.DAT"), &slot).unwrap();
        slot[SAVE_BLOCK + PLAYS_OFFSET] = 7;
        fs::write(saves.join("SAVEDATA04.DAT"), &slot).unwrap();
        let mut flags = GlobalFlags::open(dir.join("global.json"), Some(&saves));
        assert!(flags.flag(4000));
        assert_eq!(flags.plays(), 2);
        assert!(!flags.flag(8) && !flags.flag(4001));

        let mut block = vec![0u8; 512];
        block[0x80] = 0b10;
        assert!(flags.merge_block(&block));
        assert!(!flags.merge_block(&block));
        let mut bytes = vec![0u8; 512];
        bytes[PLAYS_BYTE] = 3;
        assert!(flags.merge_plays(&bytes));
        bytes[PLAYS_BYTE] = 1;
        assert!(!flags.merge_plays(&bytes));
        flags.store().unwrap();
        let again = GlobalFlags::open(dir.join("global.json"), None);
        assert!(again.flag(1025) && again.flag(4000));
        assert_eq!(again.plays(), 3);
        let mut fresh = vec![0u8; 512];
        again.apply(&mut fresh);
        assert_eq!((fresh[0x80], fresh[500]), (0b10, 1));
        let mut fresh = vec![0u8; 512];
        again.apply_plays(&mut fresh);
        assert_eq!(fresh[PLAYS_BYTE], 3);

        // The first format: the flags alone.
        fs::write(
            dir.join("old.json"),
            serde_json::to_vec(&vec![1u8; GLOBAL_LEN]).unwrap(),
        )
        .unwrap();
        let old = GlobalFlags::open(dir.join("old.json"), None);
        assert!(old.flag(1024) && old.plays() == 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_messages_and_tracks_persist() {
        let dir = temp("read");
        {
            let mut read = ReadMessages::open(dir.join("read.json"));
            assert!(read.mark("a01", 0x40));
            assert!(!read.mark("A01", 0x40));
        }
        assert!(ReadMessages::open(dir.join("read.json")).is_read("A01", 0x40));
        let mut heard = HeardTracks::open(dir.join("music.json"));
        heard.hear(3);
        assert!(HeardTracks::open(dir.join("music.json")).heard(3));
        fs::remove_dir_all(dir).unwrap();
    }
}
