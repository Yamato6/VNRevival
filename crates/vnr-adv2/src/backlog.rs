//! The message history (backlog).
//!
//! The original adds an entry (`0x405ae0`) for messages (`sys 01`), chat
//! lines (`sys a0`/`a2`) and the lines of `sys 04`, which are text that is
//! otherwise only in pictures or windows (the monologues, mails read
//! aloud). [`History`] keeps the last [`LIMIT`] of them, for the
//! interface's history screen or for the original's, which [`View`] and
//! [`layout`] follow (`0x4066a0`).

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// Entries kept.
pub const LIMIT: usize = 300;

/// One line of the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub speaker: Option<String>,
    pub text: String,
    /// Voice file to replay.
    pub voice: Option<String>,
    /// The text's style (`CharNN` of the INI); 0 in older saves.
    #[serde(default)]
    pub style: usize,
}

/// The entries so far, oldest first.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct History {
    entries: VecDeque<Entry>,
}

impl History {
    pub fn push(&mut self, entry: Entry) {
        if entry.text.trim().is_empty() {
            return;
        }
        if self.entries.len() == LIMIT {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    pub fn get(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index)
    }
}

/// Entries a page moves (the original steps four times).
pub const PAGE: usize = 4;
/// Space between two entries.
pub const ENTRY_GAP: i32 = 16;

/// A button of the original's history bar (`RIREB1`–`RIREB5`), in the
/// order of the pictures and of their values in `RIRE.MAP`
/// (`0xfa`–`0xfe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    PageBack,
    Back,
    Forward,
    PageForward,
    Close,
}

impl Button {
    pub const ALL: [Button; 5] = [
        Button::PageBack,
        Button::Back,
        Button::Forward,
        Button::PageForward,
        Button::Close,
    ];

    /// The button a value of `RIRE.MAP` marks, if any.
    pub fn from_map(value: u8) -> Option<Self> {
        Self::ALL
            .get(usize::from(value.checked_sub(0xfa)?))
            .copied()
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Which way the history is being dragged with the middle button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    Back,
    Forward,
    /// Back in the middle after a move.
    Still,
}

/// A drag with the middle button: the grip (`guri`) stays where it
/// started, and the pointer's distance from it scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drag {
    pub x: i32,
    pub y: i32,
    /// The last move, `None` before the first.
    pub pull: Option<Pull>,
    /// Frame of the next step while the pointer stays away.
    pub next: u64,
}

impl Drag {
    /// Entries a pointer `dy` pixels below the grip moves (negative is
    /// back): one past 32 pixels, a page past 100 (`0x406b59`).
    pub fn steps(dy: i32) -> i32 {
        match dy {
            ..-99 => -(PAGE as i32),
            -99..-31 => -1,
            -31..32 => 0,
            32..100 => 1,
            100.. => PAGE as i32,
        }
    }
}

/// The original's history screen: one entry in the middle, the others
/// around it at half brightness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    /// The entry in the middle.
    pub current: usize,
    /// The bar's button under the pointer.
    pub hover: Option<Button>,
    /// The buttons are drawn dark (`RIREA`) once the pointer has been
    /// over one, until the entries move.
    pub dimmed: bool,
    pub drag: Option<Drag>,
    pub pointer: (i32, i32),
}

impl View {
    /// Opens at the last of `len` entries.
    pub fn new(len: usize) -> Self {
        Self {
            current: len.saturating_sub(1),
            hover: None,
            dimmed: false,
            drag: None,
            pointer: (0, 0),
        }
    }

    /// Moves `steps` entries (negative is back) among `len`; `false` when
    /// a single step forward is taken at the last entry, which closes the
    /// history.
    pub fn step(&mut self, steps: i32, len: usize) -> bool {
        let last = len.saturating_sub(1);
        if steps == 1 && self.current >= last {
            return false;
        }
        let target = (self.current as i64 + i64::from(steps)).clamp(0, last as i64) as usize;
        self.centre(target);
        true
    }

    /// Puts entry `index` in the middle.
    pub fn centre(&mut self, index: usize) {
        if index != self.current {
            self.current = index;
            self.dimmed = false;
        }
    }
}

/// Where the entries go, as `(entry, top)`: entry `current` of `len` in
/// the middle of a screen `height` pixels high, the others above and
/// below it with [`ENTRY_GAP`] between them, as long as some of each is
/// on the screen. `entry_height` measures an entry; only the entries
/// placed are measured.
pub fn layout(
    len: usize,
    current: usize,
    height: i32,
    mut entry_height: impl FnMut(usize) -> i32,
) -> Vec<(usize, i32)> {
    if current >= len {
        return Vec::new();
    }
    let own = entry_height(current);
    let top = (height - own) / 2;
    let mut placed = vec![(current, top)];
    let mut y = top;
    for i in (0..current).rev() {
        y -= entry_height(i) + ENTRY_GAP;
        placed.insert(0, (i, y));
        if y <= 0 {
            break;
        }
    }
    let mut bottom = top + own;
    for i in current + 1..len {
        let y = bottom + ENTRY_GAP;
        placed.push((i, y));
        bottom = y + entry_height(i);
        if bottom >= height {
            break;
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> Entry {
        Entry {
            speaker: None,
            text: text.into(),
            voice: None,
            style: 1,
        }
    }

    #[test]
    fn keeps_the_newest_entries() {
        let mut history = History::default();
        for i in 0..LIMIT + 5 {
            history.push(entry(&i.to_string()));
        }
        history.push(entry("  "));
        assert_eq!(history.len(), LIMIT);
        assert_eq!(history.entries().next().unwrap().text, "5");
    }

    #[test]
    fn lays_out_around_the_current_entry() {
        let heights = [100, 50, 40, 300, 30];
        let placed = layout(5, 2, 600, |i| heights[i]);
        // 40 high in the middle, the others 16 apart.
        assert_eq!(placed, vec![(0, 98), (1, 214), (2, 280), (3, 336)]);
        // The first entry from the top stays even if it starts above it.
        let placed = layout(2, 1, 600, |i| [400, 100][i]);
        assert_eq!(placed, vec![(0, -166), (1, 250)]);
        assert!(layout(0, 0, 600, |_| 0).is_empty());
    }

    #[test]
    fn steps_through_the_entries() {
        let mut view = View::new(10);
        assert_eq!(view.current, 9);
        // One step forward at the end closes.
        assert!(!view.step(1, 10));
        // A page forward does not.
        assert!(view.step(PAGE as i32, 10));
        view.dimmed = true;
        assert!(view.step(-(PAGE as i32), 10));
        assert_eq!(view.current, 5);
        assert!(!view.dimmed, "moving redraws the bar");
        assert!(view.step(-100, 10));
        assert_eq!(view.current, 0);
        assert!(view.step(1, 10));
        assert_eq!(view.current, 1);
    }

    #[test]
    fn reads_the_bar_and_the_drag() {
        assert_eq!(Button::from_map(0xfa), Some(Button::PageBack));
        assert_eq!(Button::from_map(0xfe), Some(Button::Close));
        assert_eq!(Button::from_map(0xff), None);
        assert_eq!(Button::from_map(3), None);
        assert_eq!(Drag::steps(0), 0);
        assert_eq!(Drag::steps(-31), 0);
        assert_eq!(Drag::steps(-32), -1);
        assert_eq!(Drag::steps(32), 1);
        assert_eq!(Drag::steps(99), 1);
        assert_eq!(Drag::steps(100), 4);
        assert_eq!(Drag::steps(-100), -4);
    }
}
