//! What outlives a playthrough: the global flags, the messages read and
//! the music heard.
//!
//! **Global flags.** Bytes `0x80`–`0x1FF` of the flag block (`f1024`–
//! `f4095`: CG unlocks, scenes, `f4000` "finished") are kept across saves:
//! the original ORs them from every save slot it reads into a global copy,
//! and every load ORs that copy back (`Ini_LoadMainSys` `0x413a30`, save
//! reading `0x4150d0`). VNRevival keeps the copy in `global.json`, imported
//! once from the original's `SAVEDATA/SAVEDATAnn.DAT`.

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

/// The global flags.
#[derive(Debug, Clone)]
pub struct GlobalFlags {
    bytes: Vec<u8>,
    path: Option<PathBuf>,
    dirty: bool,
}

impl Default for GlobalFlags {
    fn default() -> Self {
        Self {
            bytes: vec![0; GLOBAL_LEN],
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
        let stored: Option<Vec<u8>> = fs::read(&path)
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok());
        match stored {
            Some(bytes) => {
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
        write_json(path, &self.bytes)?;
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
        let mut flags = GlobalFlags::open(dir.join("global.json"), Some(&saves));
        assert!(flags.flag(4000));
        assert!(!flags.flag(8) && !flags.flag(4001));

        let mut block = vec![0u8; 512];
        block[0x80] = 0b10;
        assert!(flags.merge_block(&block));
        assert!(!flags.merge_block(&block));
        flags.store().unwrap();
        let again = GlobalFlags::open(dir.join("global.json"), None);
        assert!(again.flag(1025) && again.flag(4000));
        let mut fresh = vec![0u8; 512];
        again.apply(&mut fresh);
        assert_eq!((fresh[0x80], fresh[500]), (0b10, 1));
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
