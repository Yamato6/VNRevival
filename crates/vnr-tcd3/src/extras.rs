//! The extras, as `OMAKE` sets them up (`Cmd_SET_GM`, `0x40f3d0`): the
//! CGs (`SET_GM`), the memories (`SET_MM`) and the music (`SET_SM`).
//!
//! * A CG counts as seen once any command shows it (`CgSeen_Mark`,
//!   `0x4105b0`, from `Gfx_ShowLayer`, `CF` and `ROLL`); the original's
//!   gallery (`ETURAN`) has ten pages, one per part of the year
//!   ([`CG_PAGES`]), and shows `TH_<name>` for each (`Gallery_ShowPage`,
//!   `0x4058c0`).
//! * A memory is a scene's script and a label in it (`SET_MM
//!   "S3-R1-03-C", "MEM", ...`), open once its `Z` flag is set (`KAISOU`,
//!   `0x405b40`). Replaying one sets `S55H`, and the scene ends at its
//!   `IF L(S55H) END 10`; played normally it goes on to `FL Z61 = 1`.
//! * The music room (`KANSYOU`) opens once a book has finished winter.

use crate::vm::{Machine, Pc, Program, Value, flag_value};

/// Opcode of `SET_GM`, `SET_GMD`, `SET_MM`, `SET_SM`.
const SET_GALLERY: u16 = 60;

/// The gallery's pages (`0x4587c0`): name, first CG, count
/// (`0x458830`, `0x458808`).
pub const CG_PAGES: [(&str, usize, usize); 10] = [
    ("始業", 0, 3),
    ("春", 3, 15),
    ("夏 1", 18, 16),
    ("夏 2", 34, 16),
    ("夏 3", 50, 4),
    ("秋 1", 54, 16),
    ("秋 2", 70, 12),
    ("冬 1", 82, 16),
    ("冬 2", 98, 16),
    ("冬 3", 114, 13),
];

/// The memories' pages by heroine (`0x458860`): name, first, count
/// (`0x458890`, `0x458878`).
pub const MEMORY_PAGES: [(&str, usize, usize); 6] = [
    ("悠夏", 0, 7),
    ("雨音", 7, 7),
    ("藍", 14, 4),
    ("明日菜", 18, 3),
    ("文乃", 21, 2),
    ("英里子", 23, 4),
];

/// One memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memory {
    /// The script of its scene, and the label in it the memory starts at.
    pub script: String,
    pub label: String,
    pub thumbnail: String,
    /// The `Z` flag that opens it.
    pub flag: u32,
}

/// One track of the music room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub file: String,
    pub title: String,
}

/// The tables of `OMAKE`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extras {
    /// CG pictures, in gallery order.
    pub cgs: Vec<String>,
    pub memories: Vec<Memory>,
    pub songs: Vec<Song>,
}

impl Extras {
    pub fn read(program: &Program) -> Self {
        let mut out = Self::default();
        let Some(script) = program.script("OMAKE") else {
            return out;
        };
        let vm = Machine::new(Pc { script, record: 0 });
        let mut number = 0;
        for record in &program.codes[script].script.records {
            if record.opcode != SET_GALLERY {
                continue;
            }
            let Ok(args) = vm.args(record) else { continue };
            let text = |i: usize| {
                args.get(i)
                    .and_then(Value::str)
                    .unwrap_or_default()
                    .to_string()
            };
            match record.sub {
                0 | 1 => out.cgs.push(text(0)),
                2 => {
                    number = args.get(3).and_then(Value::int).unwrap_or(number + 1);
                    if let Some(flag) = flag_value(&format!("Z{number}")) {
                        out.memories.push(Memory {
                            script: text(0),
                            label: text(1),
                            thumbnail: text(2),
                            flag,
                        });
                    }
                }
                3 => out.songs.push(Song {
                    file: text(0),
                    title: text(1),
                }),
                _ => {}
            }
        }
        out
    }

    /// Where memory `id` (its script) starts.
    pub fn memory_start(&self, program: &Program, id: &str) -> Option<Pc> {
        let m = self
            .memories
            .iter()
            .find(|m| m.script.eq_ignore_ascii_case(id))?;
        program.label_in(program.script(&m.script)?, &m.label)
    }

    /// The CG called `file` (without its folder), if it is one.
    pub fn cg(&self, file: &str) -> Option<usize> {
        let name = file.rsplit('\\').next().unwrap_or(file);
        self.cgs.iter().position(|c| c.eq_ignore_ascii_case(name))
    }

    /// The heroine a memory is listed under.
    pub fn memory_group(index: usize) -> &'static str {
        MEMORY_PAGES
            .iter()
            .find(|(_, first, count)| (*first..first + count).contains(&index))
            .map_or("", |p| p.0)
    }
}

/// Whether bit `index` of `words` is set.
pub fn bit(words: &[u32], index: usize) -> bool {
    words
        .get(index / 32)
        .is_some_and(|w| w & (1 << (index % 32)) != 0)
}

/// Sets bit `index` of `words`; returns whether it was clear.
pub fn set_bit(words: &mut [u32], index: usize) -> bool {
    match words.get_mut(index / 32) {
        Some(w) => {
            let was = *w & (1 << (index % 32)) != 0;
            *w |= 1 << (index % 32);
            !was
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{Assets, tests::game_dir};

    #[test]
    fn omake_sets_up_the_extras() {
        let Some(dir) = game_dir() else { return };
        let program = Assets::open(&dir).unwrap().program().unwrap();
        let extras = Extras::read(&program);
        assert_eq!(extras.cgs.len(), 127);
        assert_eq!(
            extras.cgs.len(),
            CG_PAGES.iter().map(|p| p.2).sum::<usize>()
        );
        assert_eq!(extras.cgs[0], "HGRP01");
        assert_eq!(extras.cg("GD\\hgrp01b"), Some(1));
        assert_eq!(extras.memories.len(), 27);
        assert_eq!(extras.memories[0].script, "S3-R1-03-C");
        assert_eq!(extras.memories[0].label, "MEM");
        assert_eq!(extras.memories[0].flag, flag_value("Z61").unwrap());
        assert_eq!(extras.memories[26].flag, flag_value("Z87").unwrap());
        for m in &extras.memories {
            let pc = extras.memory_start(&program, &m.script).unwrap();
            assert_eq!(
                program.codes[pc.script].name.rsplit('\\').next(),
                Some(m.script.as_str())
            );
        }
        assert_eq!(extras.songs.len(), 37);
        assert_eq!(extras.songs[0].file, "BG_TITLE");
        assert_eq!(Extras::memory_group(26), "英里子");
    }
}
