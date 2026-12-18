//! The original's backlog (states 0xc8 and 0xc9, `FUN_1000bad0`).
//!
//! The message window goes (`FUN_100066c0`) and the scene stays, under a
//! black square at half opacity (`DAT_100511f8`). Over it the entries of
//! the history (`CURRENT.HIS`) are laid out as `FUN_10012990` does: the
//! current one centred on the screen (`(600 - height) / 2`), the ones
//! before above it and the ones after below, 16 pixels apart, while they
//! fit. An entry is written at x 0x1c, 0x2a0 wide, in 28-pixel text
//! 32 pixels a line, in the colour of its character; a message by a
//! character other than 18 (the narration) has its speaker's name above
//! it, one line higher. A picked choice is written in white.
//!
//! The bar of `BKLOG.TEXB` (piece 0) goes down the right edge, with six
//! buttons, each a plain piece and a lit one under the pointer
//! (`FUN_10006850`): half a page back, one back, the current voice, one
//! on, half a page on, close. Half a page is half the entries on the
//! screen, plus one (`+0x5860`).
//!
//! Clicking an entry left of x 0x2a0 makes it the current one and plays
//! its voice, or plays it again if it already is. The wheel up and the
//! first key move one back, the wheel down and the second one on, or
//! closes the screen when the last is the current one; a turn of more
//! than one notch moves half a page. The third and fourth keys move half
//! a page, the fifth plays the voice and the sixth, like a right click,
//! closes the screen. The keys are read through `InputKeybord.mod` by
//! index; VNRevival gives them the up and down arrows, Page Up and Page
//! Down (and left and right), Enter or Space, and Escape or Backspace.
//! Opening and closing the screen stops the voice (`FUN_1001b370`).
//!
//! Entries take VNRevival's text size and spacing ([`Look`]).

use vnr_core::{Canvas, Color, Font, Sprite};

use crate::assets::Assets;
use crate::message::{Look, Pen, cut};

/// Room between entries.
const GAP: i32 = 0x10;
/// Where the text starts, and how wide it may run.
const LEFT: i32 = 0x1c;
const WIDTH: i32 = 0x2a0;
/// The narration's character: no name.
pub const NARRATOR: i32 = 0x12;

/// The pieces of `BKLOG.TEXB` (table at `0x10041b50`): width, height,
/// place on the sheet, place on the screen. The bar, then a plain and a
/// lit piece for each button, top to bottom.
const PIECES: [(u32, u32, u32, u32, i32, i32); 13] = [
    (56, 600, 0, 0, 744, 0),
    (29, 43, 56, 0, 762, 137),
    (29, 43, 56, 43, 762, 137),
    (29, 43, 56, 86, 762, 210),
    (29, 43, 56, 129, 762, 210),
    (29, 34, 56, 172, 762, 285),
    (29, 34, 56, 206, 762, 285),
    (29, 43, 56, 240, 762, 347),
    (29, 43, 56, 283, 762, 347),
    (29, 43, 56, 326, 762, 420),
    (29, 43, 56, 369, 762, 420),
    (29, 34, 56, 412, 762, 544),
    (29, 34, 56, 446, 762, 544),
];

/// The buttons, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    PageBack,
    Back,
    Voice,
    On,
    PageOn,
    Close,
}

const BUTTONS: [Button; 6] = [
    Button::PageBack,
    Button::Back,
    Button::Voice,
    Button::On,
    Button::PageOn,
    Button::Close,
];

/// The button under `(x, y)`: its plain piece's rectangle, edges
/// included (`FUN_10006850`).
pub fn button_at(x: i32, y: i32) -> Option<Button> {
    BUTTONS.iter().enumerate().find_map(|(i, &b)| {
        let (w, h, _, _, bx, by) = PIECES[1 + 2 * i];
        let inside = x >= bx && x <= bx + w as i32 && y >= by && y <= by + h as i32;
        inside.then_some(b)
    })
}

/// The pictures of the screen.
#[derive(Debug, Clone)]
pub struct Art {
    bar: Sprite,
    /// Each button's plain and lit piece.
    buttons: Vec<[Sprite; 2]>,
}

impl Art {
    pub fn load(assets: &mut Assets) -> Option<Self> {
        let sheet = assets.picture("SYSDAT/BKLOG.TEXB")?.sprite;
        let piece = |i: usize| {
            let (w, h, sx, sy, _, _) = PIECES[i];
            cut(&sheet, sx, sy, w, h)
        };
        Some(Self {
            bar: piece(0),
            buttons: (0..BUTTONS.len())
                .map(|i| [piece(1 + 2 * i), piece(2 + 2 * i)])
                .collect(),
        })
    }

    #[cfg(test)]
    pub fn bar_for_tests(&self) -> Sprite {
        self.bar.clone()
    }

    fn draw(&self, canvas: &mut Canvas, hover: Option<Button>) {
        let (_, _, _, _, x, y) = PIECES[0];
        canvas.draw(&self.bar, x, y, 255);
        for (i, (pieces, &b)) in self.buttons.iter().zip(&BUTTONS).enumerate() {
            let (_, _, _, _, x, y) = PIECES[1 + 2 * i];
            let lit = usize::from(hover == Some(b));
            canvas.draw(&pieces[lit], x, y, 255);
        }
    }
}

/// One entry of the history, as the screen needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The speaker's name above the text (`【…】`), for a message by a
    /// character other than the narration's: empty if it has none.
    pub name: Option<String>,
    pub text: String,
    pub color: Color,
    pub voice: Option<String>,
}

/// An entry laid out from its top.
#[derive(Debug, Clone)]
struct Laid {
    lines: Vec<String>,
    height: i32,
}

fn lay(font: &mut Font, look: &Look, line: &Line) -> Laid {
    let mut lines = font.wrap(&line.text, look.size, WIDTH as f32);
    if lines.is_empty() {
        lines.push(String::new());
    }
    let name = if line.name.is_some() { look.line } else { 0 };
    let height = name + lines.len() as i32 * look.line;
    Laid { lines, height }
}

/// The tops of the entries around `at`, given each one's height: `at`
/// centred, the ones before above it and the ones after below, while
/// they start on the screen.
pub fn tops(at: usize, count: usize, height: impl Fn(usize) -> i32) -> Vec<(usize, i32)> {
    let h = height(at);
    let top = (600 - h) / 2;
    let mut out = vec![(at, top)];
    let mut y = top;
    for i in (0..at).rev() {
        if y <= 0 {
            break;
        }
        y -= height(i) + GAP;
        out.push((i, y));
    }
    let mut y = top + h + GAP;
    for i in at + 1..count {
        if y >= 600 {
            break;
        }
        out.push((i, y));
        y += height(i) + GAP;
    }
    out.sort_unstable();
    out
}

/// What a click, key or turn of the wheel asks of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Move by this many entries (negative: back).
    Move(i32),
    /// Half a page back or on.
    Page(i32),
    /// One on, or half a page with `page`; at the last, close instead.
    OnOrClose {
        page: bool,
    },
    /// Make this entry the current one and play its voice.
    Show(usize),
    /// Play the current entry's voice.
    Voice,
    Close,
}

impl Button {
    pub fn action(self) -> Action {
        match self {
            Button::PageBack => Action::Page(-1),
            Button::Back => Action::Move(-1),
            Button::Voice => Action::Voice,
            Button::On => Action::Move(1),
            Button::PageOn => Action::Page(1),
            Button::Close => Action::Close,
        }
    }
}

/// The screen while it is open.
#[derive(Debug, Clone)]
pub struct View {
    /// The current entry.
    pub at: usize,
    pub hover: Option<Button>,
    pub lines: Vec<Line>,
    look: Look,
    /// Entries laid out, by index (laid out once).
    laid: Vec<Option<Laid>>,
}

impl View {
    /// Opens on the last of `lines`, laid out as `look` asks.
    pub fn new(lines: Vec<Line>, look: Look) -> Self {
        Self {
            at: lines.len().saturating_sub(1),
            hover: None,
            laid: vec![None; lines.len()],
            lines,
            look,
        }
    }

    /// Where each entry on the screen goes.
    fn placed(&mut self, font: &mut Font) -> Vec<(usize, i32)> {
        let count = self.lines.len();
        // A screen's worth around the current one.
        let from = self.at.saturating_sub(30);
        let to = (self.at + 30).min(count);
        for i in from..to {
            if self.laid[i].is_none() {
                self.laid[i] = Some(lay(font, &self.look, &self.lines[i]));
            }
        }
        let laid = &self.laid;
        tops(self.at, to, |i| laid[i].as_ref().map_or(0, |l| l.height))
            .into_iter()
            .filter(|&(i, _)| i >= from)
            .collect()
    }

    /// Half the entries on the screen, plus one.
    pub fn page(&mut self, font: &mut Font) -> i32 {
        self.placed(font).len() as i32 / 2 + 1
    }

    /// The entry under `(x, y)`: left of the bar, inside its lines.
    pub fn entry_at(&mut self, font: &mut Font, x: i32, y: i32) -> Option<usize> {
        if x >= WIDTH {
            return None;
        }
        let placed = self.placed(font);
        placed.into_iter().find_map(|(i, top)| {
            let h = self.laid[i].as_ref()?.height;
            (y > top && y < top + h).then_some(i)
        })
    }

    /// Moves by `n` entries, as far as there are.
    pub fn step(&mut self, n: i32) {
        let last = self.lines.len().saturating_sub(1) as i64;
        self.at = (self.at as i64 + i64::from(n)).clamp(0, last) as usize;
    }

    /// Whether the current entry is the last.
    pub fn at_last(&self) -> bool {
        self.at + 1 >= self.lines.len()
    }

    /// Draws the screen over the scene already on `canvas`.
    pub fn draw(&mut self, canvas: &mut Canvas, font: &mut Font, pen: &mut Pen, art: Option<&Art>) {
        canvas.fill_rect(0, 0, 800, 600, Color::rgba(0, 0, 0, 128));
        let look = self.look;
        for (i, top) in self.placed(font) {
            let (Some(laid), line) = (&self.laid[i], &self.lines[i]) else {
                continue;
            };
            let style = look.style(line.color);
            let mut y = top;
            if let Some(name) = &line.name {
                pen.line(canvas, font, LEFT as f32, y as f32, name, style);
                y += look.line;
            }
            for text in &laid.lines {
                if y < 600 && y + look.line > 0 {
                    pen.line(canvas, font, LEFT as f32, y as f32, text, style);
                }
                y += look.line;
            }
        }
        if let Some(art) = art {
            art.draw(canvas, self.hover);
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
    fn the_buttons_are_the_plain_pieces() {
        assert_eq!(button_at(762, 137), Some(Button::PageBack));
        assert_eq!(button_at(791, 180), Some(Button::PageBack));
        assert_eq!(button_at(770, 300), Some(Button::Voice));
        assert_eq!(button_at(770, 560), Some(Button::Close));
        assert_eq!(button_at(770, 100), None);
        assert_eq!(button_at(700, 300), None);
    }
}
