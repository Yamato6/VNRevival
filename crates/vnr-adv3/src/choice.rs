//! The choice menu as `choice_menu_run` (`0x425a70`) draws it: one bar per
//! item, centred on the stage, the window put away.
//!
//! Every bar is `SELH.CHD` (an 8 × 38 white strip, faded at the top and
//! bottom) repeated across the item's width, seven pixels below the top
//! of a 52-pixel row; rows are 16 pixels apart (`FUN_00410cbf`). The bar
//! is tinted black, or under the pointer by the item's kind: teal for
//! `sys 09`, green for an item picked in an earlier playthrough, the
//! window's `MesWin_R/G/B` for the rest (`FUN_0041f20f`). The text, in
//! style 1, is centred on the bar at half brightness, full under the
//! pointer, light blue for an item picked before.

use vnr_core::{Canvas, Color, TextStyle};

use crate::assets::Placed;
use crate::ini::Ini;
use crate::window::{Fonts, GLYPH_SIZE, tinted};

/// What an item is, for its colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `sys 0b` and the like: an item not picked before.
    Plain,
    /// An item picked in an earlier playthrough (`FUN_00406172`).
    Seen,
    /// `sys 09`: the value goes straight to a variable.
    Store,
}

/// Height of a row, and the gap between rows.
const ROW: i32 = 0x34;
const GAP: i32 = 0x10;
/// The bar's offset in its row, and the width of one piece of it.
const BAR_TOP: i32 = 7;
const BAR_PIECE: i32 = 8;
/// The text's offset in its row (the layout's top margin).
const TEXT_TOP: i32 = 0xc;
/// Text style of the items.
const STYLE: usize = 1;
/// Colour slot `0x33`: the text of an item picked before.
const SEEN_TEXT: Color = Color::rgb(0xb8, 0xf8, 0xff);
const SEEN_BAR: [i32; 3] = [0, 0x96, 0];
const STORE_BAR: [i32; 3] = [0, 0x96, 0x96];
const DARK_BAR: [i32; 3] = [0, 0, 0];

/// Where the items go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Left edge and width of every bar.
    pub x: i32,
    pub width: i32,
    /// Top of the first row.
    pub top: i32,
    /// The width of each item's text.
    pub text: Vec<i32>,
}

impl Layout {
    /// Bars as wide as the widest text plus 87, in steps of 64, centred.
    pub fn new(text: Vec<i32>, screen: (i32, i32)) -> Self {
        let widest = text.iter().copied().max().unwrap_or(0);
        let width = (widest + 0x57) & !0x3f;
        let n = text.len() as i32;
        Self {
            x: (screen.0 - width) / 2,
            width,
            top: (screen.1 - n * (GAP + ROW)) >> 1,
            text,
        }
    }

    pub fn row_top(&self, i: usize) -> i32 {
        self.top + i as i32 * (GAP + ROW)
    }

    /// The item whose row holds `(x, y)`.
    pub fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        if !(self.x..self.x + self.width).contains(&x) {
            return None;
        }
        (0..self.text.len()).find(|&i| {
            let top = self.row_top(i);
            (top..top + ROW).contains(&y)
        })
    }
}

/// The item the arrow keys go to: one up or down from the lit one, or
/// from `last` (the item lit before, or the one the menu started at)
/// when none is lit, wrapping.
pub fn step(hover: Option<usize>, last: usize, count: usize, d: i32) -> usize {
    let from = hover.unwrap_or(last) as i32;
    (from + d).rem_euclid(count.max(1) as i32) as usize
}

/// The width of `text` in the items' style.
pub fn text_width(fonts: &mut Fonts, ini: &Ini, text: &str) -> i32 {
    let family = ini.style(STYLE).family;
    text.chars()
        .map(|c| fonts.measure(family, c, GLYPH_SIZE).0)
        .sum()
}

/// Draws the menu.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    canvas: &mut Canvas,
    fonts: &mut Fonts,
    bar: Option<&Placed>,
    ini: &Ini,
    layout: &Layout,
    items: &[String],
    kinds: &[Kind],
    hover: Option<usize>,
    high_contrast: bool,
) {
    let style = ini.style(STYLE);
    for (i, item) in items.iter().enumerate() {
        let lit = hover == Some(i);
        let kind = kinds.get(i).copied().unwrap_or(Kind::Plain);
        let top = layout.row_top(i);
        if let Some(bar) = bar {
            let tint = match (lit, kind) {
                (false, _) => DARK_BAR,
                (true, Kind::Seen) => SEEN_BAR,
                (true, Kind::Store) => STORE_BAR,
                (true, Kind::Plain) => ini.window,
            };
            let piece = tinted(bar, tint);
            for n in 0..layout.width / BAR_PIECE {
                canvas.draw(
                    &piece.sprite,
                    piece.x + layout.x + n * BAR_PIECE,
                    piece.y + top + BAR_TOP,
                    255,
                );
            }
        }
        let full = if kind == Kind::Seen {
            SEEN_TEXT
        } else {
            style.color
        };
        let color = if high_contrast {
            Color::WHITE
        } else if lit {
            full
        } else {
            Color::rgb(full.r / 2, full.g / 2, full.b / 2)
        };
        let text_width = layout.text.get(i).copied().unwrap_or(0);
        let x = layout.x + (layout.width - text_width) / 2;
        let y = top + TEXT_TOP;
        let font = fonts.get(style.family);
        let text = TextStyle {
            size: GLYPH_SIZE as f32,
            color,
            shadow: None,
            outline: false,
            bold: style.bold,
        };
        if style.shadow || high_contrast {
            let shadow = TextStyle {
                color: Color::BLACK,
                ..text
            };
            font.draw_line(canvas, (x + 2) as f32, (y + 2) as f32, item, shadow);
        }
        font.draw_line(canvas, x as f32, y as f32, item, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_are_centred_in_steps_of_64() {
        let l = Layout::new(vec![100, 200], (800, 600));
        assert_eq!(l.width, 256);
        assert_eq!(l.x, 272);
        assert_eq!(l.top, (600 - 2 * 68) / 2);
        assert_eq!(l.item_at(272, l.top), Some(0));
        assert_eq!(l.item_at(272, l.top + 52), None);
        assert_eq!(l.item_at(272, l.top + 68), Some(1));
        assert_eq!(l.item_at(271, l.top), None);
    }

    #[test]
    fn arrows_start_from_the_last_item() {
        assert_eq!(step(None, 0, 3, 1), 1);
        assert_eq!(step(None, 0, 3, -1), 2);
        assert_eq!(step(Some(2), 0, 3, 1), 0);
    }
}
