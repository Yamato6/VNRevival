//! Scene replay.
//!
//! The original has no scene list: it writes a save when a scene begins
//! (`sys 13`, then `sys e4` with the slot and the scene's name, into
//! slots 20-39) and the player loads it from the load screen. Here the
//! starts of those saves are kept in [`SCENES`] and replayed from the
//! extras. A replay ends where the scene's section does: at the next
//! scene mark, a script change, the map or the title.
//!
//! The opening comes first in the list, as in the other games: `start.obj`
//! from its start (the snow of `sys dd`) up to the title menu. The ending
//! comes last once the game was finished: `end.obj`, the staff roll of
//! `sys df`, up to its jump back to `start.obj`.

mod data;

pub use data::SCENES;

use crate::stage::{NO_TINT, Stage};
use crate::vm::{Library, Place, Snapshot};

/// What [`vnr_core::Start::Scene`] takes for the opening.
pub const OPENING: &str = "opening";

/// What [`vnr_core::Start::Scene`] takes for the ending.
pub const ENDING: &str = "ending";

/// The machine at the start of `script`.
pub fn from_start(script: &str, seed: u32) -> Snapshot {
    Snapshot {
        main: script.to_string(),
        pc: 0,
        place: Some(Place::Main),
        slots: Vec::new(),
        accumulator: 0,
        stack: Vec::new(),
        text: Vec::new(),
        variables: Vec::new(),
        calls: Vec::new(),
        seed,
    }
}

/// One scene, as its save left the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scene {
    /// The original's save slot.
    pub slot: u8,
    pub title: &'static str,
    /// Heroine.
    pub group: &'static str,
    pub script: &'static str,
    /// Where it starts.
    pub pc: u32,
    /// String index of its first message: the scene is unlocked once that
    /// message was read.
    pub first_text: u16,
    /// Event picture under the sprites (`sys 30`), if any.
    pub background: &'static str,
    /// Sprites by layer: name, layer, x, y.
    pub sprites: &'static [(&'static str, i32, i32, i32)],
    /// Music track, or -1.
    pub music: i32,
    /// Non-zero variables of the save.
    pub variables: &'static [(u16, u32)],
}

impl Scene {
    /// What [`vnr_core::Start::Scene`] takes.
    pub fn id(&self) -> String {
        format!("scene{}", self.slot)
    }

    /// The scene with `id`.
    pub fn find(id: &str) -> Option<&'static Scene> {
        SCENES.iter().find(|s| s.id() == id)
    }

    /// The title as shown: the translation of the scene's name in its
    /// script (`sys e4`), if there is one.
    pub fn shown_title(&self, library: &Library) -> String {
        library
            .get(self.script)
            .and_then(|s| {
                let index = (0..s.strings.len() as u16).find(|&i| {
                    s.has_replacement(i) && s.original_text(i).as_deref() == Some(self.title)
                })?;
                s.text(index)
            })
            .unwrap_or_else(|| self.title.to_string())
    }

    /// Read-mark key of its first message.
    pub fn first_message(&self, library: &Library) -> Option<(u16, u16)> {
        library.get(self.script).map(|s| (s.id, self.first_text))
    }

    /// The machine at the start.
    pub fn snapshot(&self, seed: u32) -> Snapshot {
        Snapshot {
            main: self.script.to_string(),
            pc: self.pc,
            place: Some(Place::Main),
            slots: Vec::new(),
            accumulator: 0,
            stack: Vec::new(),
            text: Vec::new(),
            variables: self.variables.to_vec(),
            calls: Vec::new(),
            seed,
        }
    }

    /// The stage at the start.
    pub fn stage(&self) -> Stage {
        let mut stage = Stage::default();
        if !self.background.is_empty() {
            stage.event(self.background);
        }
        for &(name, layer, x, y) in self.sprites {
            stage.sprite(name, x, y, layer, NO_TINT);
        }
        stage
    }

    /// Music track, if one plays.
    pub fn track(&self) -> Option<i32> {
        (self.music >= 0).then_some(self.music)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        for (i, s) in SCENES.iter().enumerate() {
            assert_eq!(Scene::find(&s.id()), Some(&SCENES[i]));
        }
        assert_eq!(SCENES.len(), 22);
    }

    #[test]
    fn sprites_follow_the_background() {
        let s = Scene::find("scene21").unwrap();
        let ops = s.stage().ops;
        assert_eq!(ops.len(), 3);
        assert_eq!(ops[0], crate::stage::Op::Event("BG08b".into()));
    }
}
