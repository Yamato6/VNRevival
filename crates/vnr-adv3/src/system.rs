//! What the game keeps across playthroughs, in the original's
//! `SAVE/SAVERD.SAV`, `SAVESW.SAV` and `SAVEFL.SAV` (`engine_startup_init`
//! names them; the title menu writes them):
//!
//! - **Read messages** (`SAVERD.SAV`, 5 bytes each: script and text index
//!   as little-endian 16-bit numbers, then a byte): `sys 04` records each
//!   message (`saverd_append`), and skipping stops at one not read
//!   (`skip_mode_set`).
//! - **Chosen items** (`SAVESW.SAV`, 7 bytes each, the format of ADV2's
//!   `SAVESW99.SAV`): items of `sys 07` and `0b` picked before show in
//!   other colours ([`crate::choice::Kind::Seen`]).
//! - **Flags** (`SAVEFL.SAV`, 4096 little-endian 32-bit numbers, as ADV2's
//!   `SAVEFL99.SAV`): the variables of class 5.
//!
//! VNRevival keeps them in the save folder (`read.json`, `chosen.json`,
//! `system.sav`), imported from the original's files the first time.
//!
//! The original's gallery never marks a picture (its table names files
//! the game does not have) and it keeps no record of the music; VNRevival
//! keeps its own: the event pictures shown ([`SeenPictures`],
//! `pictures.json`) and the tracks played (`music.json`, ADV2's
//! `HeardTracks`).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// New messages kept in memory before `read.json` is written again.
const READ_BATCH: usize = 20;

/// The messages read in any playthrough, by script and text index.
#[derive(Debug, Default)]
pub struct ReadMessages {
    read: BTreeSet<(u16, u16)>,
    path: Option<PathBuf>,
    /// New messages not written yet.
    unsaved: usize,
}

impl ReadMessages {
    /// Reads `path`; if it is missing, the original's `SAVERD.SAV` at
    /// `import`. Empty if neither can be read.
    pub fn open(path: PathBuf, import: Option<&Path>) -> Self {
        let (read, unsaved) = match fs::read(&path) {
            Ok(data) => (serde_json::from_slice(&data).unwrap_or_default(), 0),
            Err(_) => {
                let read: BTreeSet<_> = import
                    .and_then(|p| fs::read(p).ok())
                    .map(|data| parse_read(&data))
                    .unwrap_or_default();
                // An import is written to our own file on the next flush.
                let n = read.len();
                (read, n)
            }
        };
        Self {
            read,
            path: Some(path),
            unsaved,
        }
    }

    pub fn is_read(&self, key: (u16, u16)) -> bool {
        self.read.contains(&key)
    }

    /// Records a message; returns whether it had not been read before.
    pub fn mark(&mut self, key: (u16, u16)) -> bool {
        let new = self.read.insert(key);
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

    /// Writes the record if anything is new.
    pub fn flush(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if self.unsaved == 0 {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec(&self.read).map_err(io::Error::other)?;
        fs::write(path, json)?;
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

/// The entries of `SAVERD.SAV`.
fn parse_read(bytes: &[u8]) -> BTreeSet<(u16, u16)> {
    bytes
        .chunks_exact(5)
        .map(|e| {
            (
                u16::from_le_bytes([e[0], e[1]]),
                u16::from_le_bytes([e[2], e[3]]),
            )
        })
        .collect()
}

/// Event pictures shown in any playthrough, by name (upper case, no
/// extension), kept as a JSON list.
#[derive(Debug, Default)]
pub struct SeenPictures {
    seen: BTreeSet<String>,
    path: Option<PathBuf>,
}

impl SeenPictures {
    /// Reads `path`; empty if it is missing or unreadable.
    pub fn open(path: PathBuf) -> Self {
        let seen = fs::read(&path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self {
            seen,
            path: Some(path),
        }
    }

    pub fn seen(&self, name: &str) -> bool {
        self.seen.contains(&name.to_ascii_uppercase())
    }

    /// Records a picture; written at once when it is new.
    pub fn see(&mut self, name: &str) -> io::Result<()> {
        if !self.seen.insert(name.to_ascii_uppercase()) {
            return Ok(());
        }
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec(&self.seen).map_err(io::Error::other)?;
        fs::write(path, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_seen_are_kept() {
        let dir = std::env::temp_dir().join(format!("vnr-adv3-seen-{}", std::process::id()));
        let path = dir.join("pictures.json");
        let mut seen = SeenPictures::open(path.clone());
        seen.see("EV01NNa").unwrap();
        assert!(seen.seen("ev01nna"));
        let again = SeenPictures::open(path);
        assert!(again.seen("EV01NNa"));
        assert!(!again.seen("EV01NNb"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn imports_the_original_then_keeps_its_own() {
        let dir = std::env::temp_dir().join(format!("vnr-adv3-read-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let original = dir.join("SAVERD.SAV");
        fs::write(&original, [3, 0, 0x10, 0, 1, 4, 0, 0x20, 0, 1]).unwrap();
        let path = dir.join("read.json");
        {
            let mut read = ReadMessages::open(path.clone(), Some(&original));
            assert!(read.is_read((3, 0x10)) && read.is_read((4, 0x20)));
            assert!(read.mark((5, 1)));
            assert!(!read.mark((5, 1)));
        }
        fs::remove_file(&original).unwrap();
        let read = ReadMessages::open(path, Some(&original));
        assert!(read.is_read((3, 0x10)) && read.is_read((5, 1)));
        let _ = fs::remove_dir_all(&dir);
    }
}
