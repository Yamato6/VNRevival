//! The flag buffers of `scrth.dll`: the game's (`CScrTh+0x56e8`) and the
//! system's (`+0x56ec`, `SYSTEM.BIN`), 0x2300 bytes each. Layout and merge
//! rules in VNTools-rs `overflow-mainsystem/FORMATS.md`, "Flags".
//!
//! VNRevival keeps the system buffer as `SYSTEM.BIN` in its saves folder,
//! the first time copied from the original's `SAVE` folder, and the read
//! bits of each script (`.BIT`) in `read/`.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use overflow_mainsystem::save::{BIT_SIZE, SYSTEM_SIZE};
use serde::{Deserialize, Serialize};

/// Where the scripts' flags start (byte 0x80).
const FLAG_BASE: usize = 0x80 * 8;
/// Flags of the event pictures seen (`Ldev`, `Setrcflag`).
pub const PICTURE_FLAGS: u32 = 0x400;
/// Flags of the choice options picked.
pub const CHOICE_FLAGS: u32 = 0x800;
/// Byte ranges and how a merge treats them.
const ORED: [(usize, usize); 3] = [(0x000, 0x080), (0x100, 0x180), (0x180, 0x280)];
const COPIED: (usize, usize) = (0x300, 0x1300);
/// Cleared when a game ends (`FUN_10005f50`).
const CLEARED: [(usize, usize); 3] = [(0x080, 0x100), (0x280, 0x300), (0x1300, 0x2300)];

/// One flag buffer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flags {
    #[serde(with = "hex")]
    bytes: Vec<u8>,
}

impl Default for Flags {
    fn default() -> Self {
        Self {
            bytes: vec![0; SYSTEM_SIZE],
        }
    }
}

mod hex {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        let mut out = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            out.push_str(&format!("{b:02x}"));
        }
        s.serialize_str(&out)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(d)?;
        (0..text.len() / 2)
            .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16))
            .collect::<Result<_, _>>()
            .map_err(serde::de::Error::custom)
    }
}

impl Flags {
    pub fn from_bytes(data: &[u8]) -> Self {
        let mut bytes = data.to_vec();
        bytes.resize(SYSTEM_SIZE, 0);
        Self { bytes }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    fn bit(&self, n: usize) -> bool {
        self.bytes
            .get(n / 8)
            .is_some_and(|b| b & (1 << (n % 8)) != 0)
    }

    fn set_bit(&mut self, n: usize, on: bool) {
        if let Some(b) = self.bytes.get_mut(n / 8) {
            if on {
                *b |= 1 << (n % 8);
            } else {
                *b &= !(1 << (n % 8));
            }
        }
    }

    /// System bit `n` (< 0x400, `Getsysbit`).
    pub fn system(&self, n: u32) -> bool {
        n < 0x400 && self.bit(n as usize)
    }

    pub fn set_system(&mut self, n: u32, on: bool) {
        if n < 0x400 {
            self.set_bit(n as usize, on);
        }
    }

    /// Flag `n` (`Getflag`; pictures and choices are flags too).
    pub fn flag(&self, n: u32) -> bool {
        self.bit(FLAG_BASE + n as usize)
    }

    /// `Setflag` / `Resetflag`: past the buffer is ignored.
    pub fn set_flag(&mut self, n: u32, on: bool) {
        self.set_bit(FLAG_BASE + n as usize, on);
    }

    /// `FUN_10009390(self, from)`: ORs the kept rows and copies the global
    /// one.
    pub fn merge(&mut self, from: &Flags) {
        for (a, b) in ORED {
            for i in a..b {
                self.bytes[i] |= from.bytes[i];
            }
        }
        self.bytes[COPIED.0..COPIED.1].copy_from_slice(&from.bytes[COPIED.0..COPIED.1]);
    }

    /// `FUN_10005f50`: what a game keeps no longer once it ends.
    pub fn end_game(&mut self) {
        for (a, b) in CLEARED {
            self.bytes[a..b].fill(0);
        }
    }
}

/// What [`Store::store`] last wrote.
type Written = (Flags, HashMap<String, Vec<u8>>, BTreeSet<String>);

/// What the game keeps across playthroughs, on disk.
#[derive(Debug, Default)]
pub struct Store {
    dir: Option<PathBuf>,
    pub system: Flags,
    /// Read bits by script key.
    pub read: HashMap<String, Vec<u8>>,
    /// The music played, by file (`M01`), for VNRevival's extras.
    pub heard: BTreeSet<String>,
    written: Option<Written>,
}

impl Store {
    /// Reads `dir`, or the first time the original's `SAVE` folder in
    /// `root`.
    pub fn open(dir: PathBuf, root: &Path) -> Self {
        let original = vnr_core::resolve_ci(root, "SAVE");
        let system = std::fs::read(dir.join("SYSTEM.BIN"))
            .ok()
            .or_else(|| {
                let path = vnr_core::find_ci(original.as_deref()?, "SYSTEM.BIN")?;
                std::fs::read(path).ok()
            })
            .map(|d| Flags::from_bytes(&d))
            .unwrap_or_default();
        let read_dir = dir.join("read");
        let mut read = HashMap::new();
        let from = if read_dir.is_dir() {
            Some(read_dir.clone())
        } else {
            original
        };
        if let Some(from) = from
            && let Ok(entries) = std::fs::read_dir(&from)
        {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some(stem) = name
                    .strip_suffix(".BIT")
                    .or_else(|| name.strip_suffix(".bit"))
                else {
                    continue;
                };
                if let Ok(mut bits) = std::fs::read(entry.path()) {
                    bits.resize(BIT_SIZE, 0);
                    read.insert(crate::vm::script_key(stem), bits);
                }
            }
        }
        let heard = std::fs::read(dir.join("music.json"))
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default();
        let mut store = Self {
            dir: Some(dir),
            system,
            read,
            heard,
            written: None,
        };
        store.written = Some((
            store.system.clone(),
            store.read.clone(),
            store.heard.clone(),
        ));
        store
    }

    /// Writes what changed since the last time.
    pub fn store(&mut self) -> std::io::Result<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let (old_system, old_read, old_heard) = self.written.get_or_insert_with(Default::default);
        if *old_heard != self.heard {
            std::fs::create_dir_all(dir)?;
            let json = serde_json::to_vec(&self.heard).map_err(std::io::Error::other)?;
            std::fs::write(dir.join("music.json"), json)?;
            *old_heard = self.heard.clone();
        }
        if *old_system != self.system {
            std::fs::create_dir_all(dir)?;
            std::fs::write(dir.join("SYSTEM.BIN"), self.system.bytes())?;
            *old_system = self.system.clone();
        }
        for (name, bits) in &self.read {
            if old_read.get(name) != Some(bits) {
                let read_dir = dir.join("read");
                std::fs::create_dir_all(&read_dir)?;
                std::fs::write(read_dir.join(format!("{name}.BIT")), bits)?;
                old_read.insert(name.clone(), bits.clone());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_as_the_original() {
        let mut game = Flags::default();
        game.set_system(3, true);
        game.set_flag(120, true);
        game.set_flag(PICTURE_FLAGS + 451, true);
        game.set_flag(CHOICE_FLAGS + 246, true);
        let mut system = Flags::default();
        system.set_system(5, true);
        system.merge(&game);
        assert!(system.system(3) && system.system(5));
        assert!(!system.flag(120), "the scripts' flags are not kept");
        assert!(system.flag(PICTURE_FLAGS + 451));
        assert!(system.flag(CHOICE_FLAGS + 246));
        game.end_game();
        assert!(!game.flag(120));
        assert!(game.system(3) && game.flag(PICTURE_FLAGS + 451));
    }

    #[test]
    fn serialises_as_hex() {
        let mut f = Flags::default();
        f.set_flag(7, true);
        let json = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<Flags>(&json).unwrap(), f);
    }
}
