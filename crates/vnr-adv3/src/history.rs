//! The game's own history screen (`FUN_004062a3`).
//!
//! The screen stays as it is (`screen_present_mode` 4 copies it) with the
//! bar `BS.CHD` over it: five buttons down the right edge, lit by
//! `BS_A`-`BS_E.CHD` under the pointer (hit codes `0xfa`-`0xfe`): four
//! back, one back, the voice, one on, four on. One entry is the current
//! one, centred on the screen (`(600 - height) / 2`); the ones before it
//! go above and the ones after below, 16 pixels apart, as many as fit.
//! An entry is laid out as in the window (`FUN_00407550`): the name at
//! x `0x38` from the top in style 0, the text at x `0x54` under it, lines
//! 4 pixels apart, `0x54` kept free at the right. The current entry is
//! drawn in its colours, the others in half of them (the second colour
//! set of `FUN_00426bb4`).
//!
//! Clicking an entry makes it the current one, or replays its voice if
//! it already is; Enter replays the current voice. The wheel and the
//! arrows move one entry, Page Up and Down four. Moving on past the last
//! entry, a right click, Escape, Backspace or Space close the screen.
//! (The original also lets the middle button drag, with `anka01`-`04`
//! as the pointer; that is left out.)

use vnr_core::{Canvas, Color};

use crate::assets::{Assets, Placed};
use crate::ini::Ini;
use crate::text::{self, Frame};
use crate::window::{self, Cell, Fonts};

/// Room between entries.
const GAP: i32 = 0x10;
/// Entries a page button moves.
const PAGE: usize = 4;

/// Where an entry's name goes, from its top.
const NAME_FRAME: Frame = Frame {
    left: 0x38,
    top: 0,
    page_top: 0,
    right_room: 0x54,
    bottom_room: 0,
    gap: 4,
    width: 800,
    height: 0x10000,
};

/// Where its text goes.
const TEXT_FRAME: Frame = Frame {
    left: 0x54,
    ..NAME_FRAME
};

/// The buttons, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    PageBack,
    Back,
    Voice,
    On,
    PageOn,
}

const BUTTONS: [Button; 5] = [
    Button::PageBack,
    Button::Back,
    Button::Voice,
    Button::On,
    Button::PageOn,
];

/// The pictures of the screen.
pub struct Art {
    bar: Option<Placed>,
    lit: [Option<Placed>; 5],
}

impl Art {
    pub fn load(assets: &mut Assets) -> Self {
        let mut lit = |n: &str| assets.picture(n);
        let lit = [
            lit("BS_A.CHD"),
            lit("BS_B.CHD"),
            lit("BS_C.CHD"),
            lit("BS_D.CHD"),
            lit("BS_E.CHD"),
        ];
        Self {
            bar: assets.picture("BS.CHD"),
            lit,
        }
    }

    /// The button under `(x, y)`: an opaque pixel of its lit picture.
    pub fn button_at(&self, x: i32, y: i32) -> Option<Button> {
        self.lit.iter().zip(BUTTONS).find_map(|(p, b)| {
            let p = p.as_ref()?;
            let (px, py) = (x - p.x, y - p.y);
            let inside =
                px >= 0 && py >= 0 && (px as u32) < p.sprite.width && (py as u32) < p.sprite.height;
            let opaque = inside && {
                let i = ((py as u32 * p.sprite.width + px as u32) * 4 + 3) as usize;
                p.sprite.pixels.get(i).is_some_and(|&a| a > 0)
            };
            opaque.then_some(b)
        })
    }
}

/// One line of the history, as the screen needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The name as the script gives it (`【…】`), if any.
    pub name: Option<String>,
    pub text: String,
    /// Text mode (`sys 05`), for the style.
    pub mode: i32,
    pub voice: Option<String>,
}

/// An entry laid out from its top.
#[derive(Debug, Clone)]
pub struct Laid {
    cells: Vec<Cell>,
    height: i32,
}

/// Lays `line` out as `FUN_00407550` does.
pub fn lay(fonts: &mut Fonts, ini: &Ini, line: &Line) -> Laid {
    let mut cells = Vec::new();
    let mut top = 0;
    if let Some(name) = &line.name {
        let (pages, end, _) =
            window::cells(fonts, name, &ini.style(0), NAME_FRAME, text::literal(name));
        cells.extend(pages.into_iter().flatten());
        top = end;
    }
    let frame = Frame { top, ..TEXT_FRAME };
    let style = ini.style(Ini::style_index(line.mode));
    let plain = text::literal(&line.text);
    let (pages, end, _) = window::cells(fonts, &line.text, &style, frame, plain);
    cells.extend(pages.into_iter().flatten());
    // `cells` puts the window's top under them; this screen has none.
    for c in &mut cells {
        c.y -= window::TOP;
    }
    Laid { cells, height: end }
}

/// The tops of the entries around `at`, given each one's height: `at`
/// centred, the ones before above it and the ones after below, while
/// they start on the screen (`FUN_004062a3`).
pub fn tops(at: usize, count: usize, height: impl Fn(usize) -> i32) -> Vec<(usize, i32)> {
    let h = height(at);
    let top = (600 - h) / 2;
    let mut out = vec![(at, top)];
    let mut y = top;
    for i in (0..at).rev() {
        y -= height(i) + GAP;
        out.push((i, y));
        if y <= 0 {
            break;
        }
    }
    let mut y = top + h + GAP;
    for i in at + 1..count {
        out.push((i, y));
        y += height(i) + GAP;
        if y >= 600 {
            break;
        }
    }
    out.sort_unstable();
    out
}

/// What a click or key asks of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Move by this many entries (negative: back).
    Move(i32),
    /// Make this entry the current one.
    Show(usize),
    /// Play the current entry's voice.
    Voice,
    Close,
}

impl Button {
    pub fn action(self) -> Action {
        match self {
            Button::PageBack => Action::Move(-(PAGE as i32)),
            Button::Back => Action::Move(-1),
            Button::Voice => Action::Voice,
            Button::On => Action::Move(1),
            Button::PageOn => Action::Move(PAGE as i32),
        }
    }
}

/// The screen while it is open.
#[derive(Debug, Clone)]
pub struct View {
    /// The current entry.
    pub at: usize,
    pub hover: Option<Button>,
    /// Entries laid out, by index (laid out once).
    laid: Vec<Option<Laid>>,
}

impl View {
    /// Opens on the last of `count` entries.
    pub fn new(count: usize) -> Self {
        Self {
            at: count.saturating_sub(1),
            hover: None,
            laid: vec![None; count],
        }
    }

    fn laid(&mut self, i: usize, fonts: &mut Fonts, ini: &Ini, lines: &[Line]) -> &Laid {
        self.laid[i].get_or_insert_with(|| lay(fonts, ini, &lines[i]))
    }

    /// Where each entry on screen goes.
    pub fn placed(&mut self, fonts: &mut Fonts, ini: &Ini, lines: &[Line]) -> Vec<(usize, i32)> {
        let count = lines.len().min(self.laid.len());
        // Lay out what may show: a screen's worth around the current one.
        let from = self.at.saturating_sub(30);
        let to = (self.at + 30).min(count);
        for i in from..to {
            self.laid(i, fonts, ini, lines);
        }
        let laid = &self.laid;
        tops(self.at, to, |i| laid[i].as_ref().map_or(0, |l| l.height))
            .into_iter()
            .filter(|&(i, _)| i >= from)
            .collect()
    }

    /// The entry under `y`.
    pub fn entry_at(
        &mut self,
        fonts: &mut Fonts,
        ini: &Ini,
        lines: &[Line],
        y: i32,
    ) -> Option<usize> {
        let placed = self.placed(fonts, ini, lines);
        placed.into_iter().find_map(|(i, top)| {
            let h = self.laid[i].as_ref()?.height;
            (y >= top && y < top + h).then_some(i)
        })
    }

    /// Moves by `n` entries; `false` when moving on past the last one,
    /// which closes the screen.
    pub fn step(&mut self, n: i32, count: usize) -> bool {
        let last = count.saturating_sub(1) as i64;
        let to = self.at as i64 + i64::from(n);
        if n > 0 && self.at as i64 >= last {
            return false;
        }
        self.at = to.clamp(0, last) as usize;
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        canvas: &mut Canvas,
        screen: &Canvas,
        fonts: &mut Fonts,
        ini: &Ini,
        lines: &[Line],
        art: &Art,
        high_contrast: bool,
    ) {
        canvas.blend_from(screen, 255);
        for (i, top) in self.placed(fonts, ini, lines) {
            let Some(laid) = &self.laid[i] else { continue };
            for cell in &laid.cells {
                let mut cell = cell.clone();
                cell.y += top;
                if cell.y >= 600 || cell.y + cell.size < 0 {
                    continue;
                }
                if i != self.at && !high_contrast {
                    let c = cell.style.color;
                    cell.style.color = Color::rgb(c.r / 2, c.g / 2, c.b / 2);
                }
                window::draw_cell(canvas, fonts, &cell, high_contrast);
            }
        }
        if let Some(p) = &art.bar {
            canvas.draw(&p.sprite, p.x, p.y, 255);
        }
        let lit = self
            .hover
            .and_then(|b| BUTTONS.iter().position(|&x| x == b))
            .and_then(|i| art.lit[i].as_ref());
        if let Some(p) = lit {
            canvas.draw(&p.sprite, p.x, p.y, 255);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_current_entry_is_centred() {
        let t = tops(5, 10, |_| 100);
        assert!(t.contains(&(5, 250)));
        // 16 pixels apart, above and below.
        assert!(t.contains(&(4, 134)));
        assert!(t.contains(&(6, 366)));
        // Stops once off the screen.
        assert!(t.contains(&(2, -98)));
        assert!(!t.iter().any(|&(i, _)| i == 1));
        assert!(t.contains(&(8, 598)));
        assert!(!t.iter().any(|&(i, _)| i == 9));
    }

    #[test]
    fn moving_on_past_the_last_closes() {
        let mut v = View::new(3);
        assert_eq!(v.at, 2);
        assert!(v.step(-4, 3));
        assert_eq!(v.at, 0);
        assert!(v.step(4, 3));
        assert_eq!(v.at, 2);
        assert!(!v.step(1, 3));
    }
}
