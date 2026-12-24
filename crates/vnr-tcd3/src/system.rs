//! What outlives a play-through: the three save books (栞) and their
//! progress, the `Z` flags and `SYS` variables, and the CGs seen.
//!
//! The original keeps all of it in `SAVE\SYSTEM.DAT` (`SystemData_Transfer`,
//! `0x41d090`). VNRevival keeps the same values in `system.json` in its data
//! folder, imported once from `SYSTEM.DAT` when there is one.
//!
//! **Books.** The title offers three books, each a separate play-through.
//! What a book has reached is kept in the settings block (indices below) and
//! in twenty `Z` flags per book, `Z(book·20 + 1)`–`Z(book·20 + 20)`: the
//! season flags of [`SEASON_FLAGS`] as they stood when the season ended
//! (`Ending_Record`, `0x407870`). Starting a later season sets the season
//! flags back from them (`0x407b20`), so the scripts see the choices of the
//! seasons before.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::vm::{Machine, flag_value};

/// Save books on the title.
pub const BOOKS: usize = 3;

/// Seasons of the season select (`KISETU`): 1 the start, 2 spring, 3
/// summer, 4 autumn, 5 winter, 6 the extra story.
pub const SEASONS: usize = 6;

/// Indices of the settings block (`0x4e84e0`) the books use, each followed
/// by one value per book.
pub mod setting {
    /// `H6ED` as the extra story left it (`0x4e8540`).
    pub const H6ED: usize = 24;
    /// Which bookmark the book shows: 0 white, 1 blue (`H0ED` 1), 2 pink
    /// (`H6ED` 2) (`0x4e854c`).
    pub const MARK: usize = 27;
    /// Play time in milliseconds (`0x4e8558`).
    pub const PLAY_MS: usize = 30;
    /// The heroines' endings of winter, two bits each in the order 雨音,
    /// 悠夏, 藍, 明日菜, 文乃 (`H1ED`–`H5ED`, `0x4e8564`).
    pub const HEROINES: usize = 33;
    /// The last season finished, 0–5 (`0x4e8570`).
    pub const PROGRESS: usize = 36;
    /// `EX_SC` as the extra story left it (`0x4e857c`).
    pub const EX_SC: usize = 39;
}

/// The season flags (`0x459228`), kept per book in its `Z` flags.
pub const SEASON_FLAGS: [&str; 20] = [
    "S01D", "S02G", "S02H", "S02I", "S03K", "S03L", "S03M", "S03N", "S04I", "S04J", "S04K", "S04L",
    "S04V", "S04X", "S04W", "S14A", "S15M", "S15N", "S16A", "S16B",
];

/// The season flags each season decides (`0x4591b0`): `Ending_Record`
/// copies these into the book.
const DECIDES: [(usize, usize); 7] = [(0, 0), (0, 1), (1, 4), (4, 8), (8, 20), (0, 0), (0, 0)];

/// The season flags each season starts with (`0x459140`), two ranges.
const STARTS_WITH: [[usize; 4]; 7] = [
    [0, 0, 0, 0],
    [1, 20, 0, 0],
    [0, 1, 4, 20],
    [0, 4, 8, 20],
    [0, 8, 0, 0],
    [0, 20, 0, 0],
    [0, 20, 0, 0],
];

/// The `Z` flag that keeps season flag `i` of `book`.
pub fn book_flag(book: usize, i: usize) -> u32 {
    flag_value(&format!("Z{}", book * 20 + i + 1)).expect("book flags are Z1-Z60")
}

fn season_flag(i: usize) -> u32 {
    flag_value(SEASON_FLAGS[i]).expect("season flags are valid")
}

/// The stored values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemData {
    pub settings: Vec<u32>,
    pub sys: Vec<i32>,
    pub z_flags: Vec<u32>,
    pub cg_seen: Vec<u32>,
    /// The book chosen last.
    #[serde(default)]
    pub book: usize,
    /// One bit per global source line read (`ReadFlag_MarkLine`,
    /// `0x40bbc0`).
    #[serde(default)]
    pub read_lines: Vec<u8>,
    /// Scenes (`SC` labels) played to their end, for the scene jump
    /// (`Cmd_SC`, `0x413380`, keeps them at `0x4e74ac`).
    #[serde(default)]
    pub scenes_done: Vec<String>,
    /// Each book's row last saved or loaded on the save screens, as page
    /// × 10 + row (100 the quick save; the original keeps it in the
    /// header of `SYSTEM.DAT`).
    #[serde(default)]
    pub last_slots: Vec<Option<usize>>,
}

/// Bytes of [`SystemData::read_lines`]: lines up to `0x3FFFF`.
pub const READ_LINES_SIZE: usize = 0x8000;

impl Default for SystemData {
    fn default() -> Self {
        let mut settings = vec![0; 100];
        crate::config::defaults(&mut settings);
        Self {
            settings,
            sys: vec![0; 50],
            z_flags: vec![0; 10],
            cg_seen: vec![0; 32],
            book: 0,
            read_lines: vec![0; READ_LINES_SIZE],
            scenes_done: Vec::new(),
            last_slots: Vec::new(),
        }
    }
}

impl SystemData {
    /// The values of the original's `SYSTEM.DAT`. Its scenes visited are
    /// numbers (`scene_id` of a label, `Cmd_SC`); `labels` turns them back
    /// into the label names the scene jump compares.
    pub fn from_original(data: &[u8], labels: &[String]) -> Option<Self> {
        let s = topcat_tcd3::save::SystemData::parse(data).ok()?;
        let scenes_done = (s.scenes_visited().iter())
            .filter_map(|&id| (labels.iter()).find(|l| topcat_tcd3::save::scene_id(l) == Some(id)))
            .cloned()
            .collect();
        Some(Self {
            settings: s.settings.to_vec(),
            sys: s.sys_vars.iter().map(|&v| v as i32).collect(),
            z_flags: s.z_flags.to_vec(),
            cg_seen: s.cg_seen.to_vec(),
            book: 0,
            read_lines: s.read_lines.clone(),
            scenes_done,
            last_slots: Vec::new(),
        })
    }

    /// Marks global line `line` read; returns whether it was already.
    pub fn read_line(&mut self, line: usize) -> bool {
        let Some(byte) = self.read_lines.get_mut(line / 8) else {
            return true;
        };
        let bit = 1 << (line % 8);
        let was = *byte & bit != 0;
        *byte |= bit;
        was
    }

    pub fn get(&self, index: usize, book: usize) -> u32 {
        self.settings.get(index + book).copied().unwrap_or(0)
    }

    fn set(&mut self, index: usize, book: usize, value: u32) {
        if let Some(v) = self.settings.get_mut(index + book) {
            *v = value;
        }
    }

    pub fn progress(&self, book: usize) -> u32 {
        self.get(setting::PROGRESS, book)
    }

    pub fn mark(&self, book: usize) -> u32 {
        self.get(setting::MARK, book)
    }

    pub fn play_ms(&self, book: usize) -> u32 {
        self.get(setting::PLAY_MS, book)
    }

    pub fn heroines(&self, book: usize) -> u32 {
        self.get(setting::HEROINES, book)
    }

    pub fn h6ed(&self, book: usize) -> u32 {
        self.get(setting::H6ED, book)
    }

    /// Whether no book has finished winter: the title then shows
    /// `SHIORI_BASE2` and the music room is closed.
    pub fn before_winter(&self) -> bool {
        (0..BOOKS).all(|b| self.progress(b) < 5)
    }

    /// Seasons a book may start: the rows of the season select after
    /// `MODORU` (`0x408d80` state 200).
    pub fn seasons(&self, book: usize) -> usize {
        (1..=SEASONS)
            .take_while(|&s| {
                (s as u32) <= self.progress(book) + 1 && (s != 6 || self.h6ed(book) != 0)
            })
            .count()
    }

    fn z(&self, value: u32) -> bool {
        let mut m = Machine::new(crate::vm::Pc {
            script: 0,
            record: 0,
        });
        m.z_flags.clone_from(&self.z_flags);
        m.flag(value)
    }

    /// Book flag `i` (`Z(book·20 + i + 1)`).
    pub fn book_flag(&self, book: usize, i: usize) -> bool {
        self.z(book_flag(book, i))
    }

    /// Takes the `Z` flags and `SYS` variables into `vm`.
    pub fn lend(&self, vm: &mut Machine) {
        vm.z_flags.clone_from(&self.z_flags);
        vm.sys.clone_from(&self.sys);
    }

    /// Keeps the `Z` flags and `SYS` variables of `vm`.
    pub fn keep(&mut self, vm: &Machine) {
        self.z_flags.clone_from(&vm.z_flags);
        self.sys.clone_from(&vm.sys);
    }

    /// Sets the season flags `season` starts with from `book`, and for
    /// winter and the extra story the variables their scripts read
    /// (`0x407b20`).
    pub fn start_season(&self, vm: &mut Machine, book: usize, season: usize) {
        self.lend(vm);
        let r = STARTS_WITH[season.min(6)];
        for i in (r[0]..r[1]).chain(r[2]..r[3]) {
            if vm.flag(book_flag(book, i)) {
                vm.set_flag(season_flag(i), true);
            }
        }
        let mut set = |name: &str, value: u32| {
            if let Some(n) = vm.var_index(name) {
                vm.set_var(n, value as i32);
            }
        };
        if season == 5 {
            set("H0ED", u32::from(self.mark(book) == 1));
            let bits = self.heroines(book);
            for (k, name) in ["H1ED", "H2ED", "H3ED", "H4ED", "H5ED"].iter().enumerate() {
                let v = (bits >> (2 * k)) & 3;
                set(name, if v > 2 { 1 } else { v });
            }
        }
        if season == 6 {
            set("EX_SC", self.get(setting::EX_SC, book));
            set("H6ED", self.h6ed(book));
        }
    }

    /// Keeps what `season` decided in `book` (`Ending_Record`, `0x407870`):
    /// `END 1` and `END 3` record the season (`full`), `END 2` only
    /// `EX_SC`. Adds `played_ms` to the book's time.
    pub fn end_season(
        &mut self,
        vm: &mut Machine,
        book: usize,
        season: usize,
        full: bool,
        played_ms: u64,
    ) {
        let var = |vm: &Machine, name: &str| vm.var_index(name).map_or(0, |n| vm.var(n)) as u32;
        if full {
            if var(vm, "H0ED") == 1 && self.mark(book) != 2 {
                self.set(setting::MARK, book, 1);
            } else if var(vm, "H6ED") == 2 {
                self.set(setting::MARK, book, 2);
            }
            let h6 = var(vm, "H6ED");
            if h6 != 0 && self.h6ed(book) != 2 {
                self.set(setting::H6ED, book, h6);
            }
            if season == 5 {
                let mut bits = self.heroines(book);
                for (k, name) in ["H1ED", "H2ED", "H3ED", "H4ED", "H5ED"].iter().enumerate() {
                    let v = var(vm, name);
                    if v != 0 {
                        bits = bits & !(3 << (2 * k)) | v << (2 * k);
                    }
                }
                self.set(setting::HEROINES, book, bits);
            }
            let (from, to) = DECIDES[season.min(6)];
            for i in from..to {
                let on = vm.flag(season_flag(i));
                vm.set_flag(book_flag(book, i), on);
            }
        } else {
            self.set(setting::EX_SC, book, var(vm, "EX_SC"));
        }
        let progress = (season as u32).max(self.progress(book)).min(5);
        self.set(setting::PROGRESS, book, progress);
        let time = self.play_ms(book).wrapping_add(played_ms as u32);
        self.set(setting::PLAY_MS, book, time);
        self.keep(vm);
    }

    /// Empties `book` (the title's 初期化, `0x408d80` state 500): its
    /// progress and its first eighteen flags.
    pub fn reset_book(&mut self, book: usize) {
        for index in [
            setting::MARK,
            setting::PLAY_MS,
            setting::HEROINES,
            setting::PROGRESS,
            setting::EX_SC,
            setting::H6ED,
        ] {
            self.set(index, book, 0);
        }
        let mut m = Machine::new(crate::vm::Pc {
            script: 0,
            record: 0,
        });
        self.lend(&mut m);
        for i in 0..18 {
            m.set_flag(book_flag(book, i), false);
        }
        self.keep(&m);
    }
}

/// [`SystemData`] and where it is kept.
#[derive(Debug, Default)]
pub struct System {
    pub data: SystemData,
    path: Option<PathBuf>,
    /// Lines read since the last write.
    unsaved: usize,
}

impl System {
    /// Reads `system.json` from `dir`; the first time, imports the
    /// original's `SAVE\SYSTEM.DAT` from `root` (`labels` are the
    /// program's label names).
    pub fn open(dir: Option<&Path>, root: &Path, labels: &[String]) -> Self {
        let path = dir.map(|d| d.join("system.json"));
        let stored = path
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|d| serde_json::from_slice::<SystemData>(&d).ok());
        let mut system = Self {
            data: stored.clone().unwrap_or_else(|| {
                vnr_core::resolve_ci(root, "SAVE/SYSTEM.DAT")
                    .and_then(|p| fs::read(p).ok())
                    .and_then(|d| SystemData::from_original(&d, labels))
                    .unwrap_or_default()
            }),
            path,
            unsaved: 0,
        };
        system.data.settings.resize(100, 0);
        system.data.sys.resize(50, 0);
        system.data.z_flags.resize(10, 0);
        system.data.cg_seen.resize(32, 0);
        system.data.read_lines.resize(READ_LINES_SIZE, 0);
        system.data.book = system.data.book.min(BOOKS - 1);
        if stored.is_none()
            && let Err(e) = system.store()
        {
            eprintln!("could not keep the system data: {e}");
        }
        system
    }

    pub fn store(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(
            path,
            serde_json::to_vec(&self.data).map_err(io::Error::other)?,
        )
    }

    pub fn save(&mut self) {
        self.unsaved = 0;
        if let Err(e) = self.store() {
            eprintln!("could not keep the system data: {e}");
        }
    }

    /// Marks the lines of a message read; returns whether one was new.
    /// Written every few new lines, and when dropped.
    pub fn read(&mut self, lines: impl IntoIterator<Item = usize>) -> bool {
        let mut new = 0;
        for line in lines {
            new += usize::from(!self.data.read_line(line));
        }
        self.unsaved += new;
        if self.unsaved >= 64 {
            self.save();
        }
        new > 0
    }
}

impl Drop for System {
    fn drop(&mut self) {
        if self.unsaved > 0 {
            self.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::{Pc, VarDef};

    fn machine() -> Machine {
        let mut m = Machine::new(Pc {
            script: 0,
            record: 0,
        });
        for name in [
            "H0ED", "H1ED", "H2ED", "H3ED", "H4ED", "H5ED", "H6ED", "EX_SC",
        ] {
            m.defs.push(VarDef {
                name: name.into(),
                init: 0,
                min: 0,
                max: 10,
            });
            m.vars.push(0);
        }
        m
    }

    #[test]
    fn a_season_hands_its_flags_to_the_next() {
        let mut data = SystemData::default();
        let mut vm = machine();
        // Spring (season 2) decides S02G, S02H, S02I.
        vm.set_flag(season_flag(2), true);
        data.end_season(&mut vm, 1, 2, true, 60_000);
        assert!(data.book_flag(1, 2));
        assert!(!data.book_flag(1, 1));
        assert!(!data.book_flag(0, 2));
        assert_eq!(data.progress(1), 2);
        assert_eq!(data.play_ms(1), 60_000);
        assert_eq!(data.seasons(1), 3);
        assert_eq!(data.seasons(0), 1);
        // Summer starts with the flags of the seasons before.
        let mut next = machine();
        data.start_season(&mut next, 1, 3);
        assert!(next.flag(season_flag(2)));
        // Book 1 emptied.
        data.reset_book(1);
        assert!(!data.book_flag(1, 2));
        assert_eq!(data.progress(1), 0);
    }

    #[test]
    fn winter_keeps_the_heroines() {
        let mut data = SystemData::default();
        let mut vm = machine();
        let h2 = vm.var_index("H2ED").unwrap();
        vm.set_var(h2, 2);
        let h0 = vm.var_index("H0ED").unwrap();
        vm.set_var(h0, 1);
        data.end_season(&mut vm, 0, 5, true, 0);
        assert_eq!(data.heroines(0), 2 << 2);
        assert_eq!(data.mark(0), 1);
        assert_eq!(data.progress(0), 5);
        assert!(!data.before_winter());
        let mut next = machine();
        data.start_season(&mut next, 0, 5);
        assert_eq!(next.var(h2), 2);
        assert_eq!(next.var(h0), 1);
    }
}
