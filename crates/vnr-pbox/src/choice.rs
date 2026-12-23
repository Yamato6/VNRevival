//! The choices of build 201 (`sys 07`, `sys 09`), as `pleasure.exe` shows
//! them (`FUN_00423bc0`).
//!
//! * **Slots**: one per option, 52 pixels high and 68 apart, centred on
//!   the screen. Style 0 (`sys 07`, after `SetMessageWindowStyle(0)`) has
//!   slots 512 wide; style 1 (`sys 09`, the quiz) as wide as its longest
//!   option plus 87, rounded down to a multiple of 64. The message window
//!   is not drawn while a choice is up (`0x411b20` mode 2).
//! * **Pictures** (`FUN_00412240`, loaded by `0x41c7b0`; this player draws
//!   as mode 3): style 0 is a `SELH` fill under `SEL`, both moved from row
//!   206 to the slot's top. The fill is black, or under the pointer the
//!   window's colour (`MesWin_R/G/B`), green (0, 150, 0) for an option
//!   picked in an earlier playthrough. Style 1 repeats the 8-pixel-wide
//!   `qpms01` across the slot, 7 pixels down: black, or blue (0, 0, 150)
//!   under the pointer.
//! * **Text** (`FUN_00425560` in a 512-wide frame with margins of 28 and
//!   12, drawn by `FUN_00426570`): speaker style 1's font, centred in the
//!   slot, at half brightness unless under the pointer. In style 0 an
//!   option picked before takes the colour of font style `0x2e`
//!   (184, 248, 255, set by `FUN_00424600`).
//! * **Input**: the slot under the pointer is lit (hit map filled by
//!   `FUN_004236e0`); Up and Down and the wheel move the pointer to the
//!   slot before or after, going round; a click or Enter takes the slot
//!   under the pointer. With the INI's `MouseMove` (`0x153ca4e`) the
//!   pointer starts on the variable's current answer.
//! * **Records**: `sys 07` keeps the option picked for every playthrough
//!   (`AddSwitchRecord` `0x404ff0`, `SAVE/SAVESW99.SAV`; VNRevival's
//!   `chosen.json`); `sys 09` only reads them. Picking ends auto mode
//!   (`FUN_00424cb0`).

use vnr_adv2::ini::{CharStyle, Settings};
use vnr_adv3::text::Frame;
use vnr_core::ui::Surface;
use vnr_core::{Color, Font};

use crate::window::{self, Cell, Geometry, Look, font_for};

/// A slot's height and the distance between two slots' tops.
pub const SLOT_HEIGHT: i32 = 0x34;
pub const SLOT_STEP: i32 = 0x44;
/// The row of `SEL` and `SELH` drawn at a slot's top.
pub const ART_TOP: i32 = 206;
/// Width of a `qpms01` tile and its distance below the slot's top.
pub const TILE: i32 = 8;
pub const TILE_TOP: i32 = 7;
/// Style 0's slot width, and the width of the frame the options are laid
/// out in.
const WIDE: i32 = 0x200;
const SCREEN: (i32, i32) = (800, 600);
/// The text's margins in its frame: left and right, top and bottom.
const TEXT_LEFT: i32 = 0x1c;
const TEXT_TOP: i32 = 0xc;
/// The speaker style the options are drawn in.
const OPTION_STYLE: usize = 1;
/// Colour of style 0's options picked before (font style `0x2e`).
pub const CHOSEN_TEXT: Color = Color::rgb(0xb8, 0xf8, 0xff);

/// A choice on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// 0 for `sys 07`, 1 for `sys 09`.
    pub style: u8,
    pub options: Vec<String>,
    /// Which options come from a translation (no markup).
    pub translated: Vec<bool>,
    /// Each option's pool entry (script id, index), which the records
    /// keep.
    pub refs: Vec<(u16, u16)>,
    /// Which options were picked in an earlier playthrough.
    pub chosen: Vec<bool>,
    /// The slot under the pointer.
    pub hover: Option<usize>,
    /// The last slot under the pointer, where Up and Down start from.
    last: Option<usize>,
    /// The glyphs of the window style before (size, gap).
    geometry: Geometry,
    /// Each option's glyphs, at the slot's top left, and its width.
    lines: Vec<(Vec<Cell>, i32)>,
    width: i32,
    look: Option<Look>,
}

impl Choice {
    /// A choice of `style` whose text has the glyphs of `geometry`;
    /// `start` is the slot the pointer starts on.
    pub fn new(
        style: u8,
        (options, translated): (Vec<String>, Vec<bool>),
        refs: Vec<(u16, u16)>,
        chosen: Vec<bool>,
        geometry: Geometry,
        start: Option<usize>,
    ) -> Self {
        let start = start.filter(|&i| i < options.len());
        Self {
            style,
            options,
            translated,
            refs,
            chosen,
            hover: start,
            last: start,
            geometry,
            lines: Vec::new(),
            width: WIDE,
            look: None,
        }
    }

    /// Lays the options out for `look`, unless they already are.
    pub fn lay_out(
        &mut self,
        settings: &Settings,
        look: &Look,
        font: &mut Font,
        mincho: &mut Option<Font>,
    ) {
        if self.look.as_ref() == Some(look) {
            return;
        }
        let g = Geometry {
            x: 0,
            y: 0,
            width: WIDE,
            height: SCREEN.1,
            left: TEXT_LEFT,
            right: TEXT_LEFT,
            top: TEXT_TOP,
            bottom: TEXT_TOP,
            ..self.geometry
        };
        let frame = Frame {
            left: TEXT_LEFT,
            top: TEXT_TOP,
            page_top: TEXT_TOP,
            right_room: TEXT_LEFT,
            bottom_room: TEXT_TOP,
            gap: look.gap(&g),
            width: WIDE,
            height: SCREEN.1,
        };
        let size = look.size(g.size);
        let style = settings.char_style(OPTION_STYLE);
        let mut buf = [0u8; 4];
        self.lines = (self.options.iter().enumerate())
            .map(|(i, option)| {
                let text = (option.as_str(), self.translated.get(i) == Some(&true));
                let (pages, _) = window::cells(text, &style, frame, size, &g, font, mincho);
                let cells: Vec<Cell> = pages.into_iter().flatten().collect();
                let f = font_for(font, mincho, style.family);
                let right = (cells.iter())
                    .map(|c| c.x + f.measure(c.ch.encode_utf8(&mut buf), c.size as f32) as i32)
                    .max()
                    .unwrap_or(TEXT_LEFT);
                (cells, right - TEXT_LEFT)
            })
            .collect();
        self.width = match self.style {
            0 => WIDE,
            _ => {
                let widest = self.lines.iter().map(|(_, w)| *w).max().unwrap_or(0);
                (widest + 0x57) & !0x3f
            }
        };
        self.look = Some(*look);
    }

    /// Slot `i`: left, top, width and height.
    pub fn slot(&self, i: usize) -> (i32, i32, i32, i32) {
        let count = self.options.len() as i32;
        let top = (SCREEN.1 - count * SLOT_STEP) / 2;
        let x = (SCREEN.0 - self.width) / 2;
        (x, top + i as i32 * SLOT_STEP, self.width, SLOT_HEIGHT)
    }

    /// The slot at `(x, y)`, if any.
    pub fn at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.options.len()).find(|&i| {
            let (sx, sy, w, h) = self.slot(i);
            x >= sx && x < sx + w && y >= sy && y < sy + h
        })
    }

    /// The pointer moved to `(x, y)`.
    pub fn point(&mut self, x: i32, y: i32) {
        self.set_hover(self.at(x, y));
    }

    /// Moves `steps` slots down (up if negative), going round.
    pub fn step(&mut self, steps: i32) {
        let count = self.options.len() as i32;
        if steps == 0 || count == 0 {
            return;
        }
        let from = (self.hover.or(self.last)).map_or(if steps > 0 { -1 } else { 0 }, |h| h as i32);
        self.set_hover(Some((from + steps).rem_euclid(count) as usize));
    }

    fn set_hover(&mut self, hover: Option<usize>) {
        self.hover = hover;
        if hover.is_some() {
            self.last = hover;
        }
    }

    /// Whether option `i` shows as picked before (style 0 only).
    pub fn shows_chosen(&self, i: usize) -> bool {
        self.style == 0 && self.chosen.get(i).copied().unwrap_or(false)
    }

    /// Draws the options' text.
    pub fn draw_text(
        &self,
        surface: &mut Surface,
        settings: &Settings,
        look: &Look,
        font: &mut Font,
        mincho: &mut Option<Font>,
    ) {
        let base = settings.char_style(OPTION_STYLE);
        let mut buf = [0u8; 4];
        for (i, (cells, width)) in self.lines.iter().enumerate() {
            let (x, y, w, _) = self.slot(i);
            let dx = x + (w - width) / 2 - TEXT_LEFT;
            let color = if self.shows_chosen(i) {
                CHOSEN_TEXT
            } else {
                base.color
            };
            let style = CharStyle {
                color: if self.hover == Some(i) {
                    color
                } else {
                    half(color)
                },
                ..base
            };
            for cell in cells {
                let font = font_for(font, mincho, style.family);
                let s = cell.ch.encode_utf8(&mut buf);
                let ts = look.text_style(cell.size, &style);
                surface.text(font, (cell.x + dx) as f32, (cell.y + y) as f32, s, ts);
            }
        }
    }
}

/// A text colour at half brightness (the second colour set of each font
/// style, `FUN_004247c0`).
fn half(color: Color) -> Color {
    Color::rgb(color.r / 2, color.g / 2, color.b / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(style: u8, count: usize) -> Choice {
        let options = (0..count).map(|i| format!("option {i}")).collect();
        Choice::new(
            style,
            (options, Vec::new()),
            Vec::new(),
            vec![false; count],
            Geometry::of(0, Geometry::START),
            None,
        )
    }

    #[test]
    fn slots_are_centred_as_the_original() {
        let c = choice(0, 2);
        // (600 − 2·68) / 2 = 232; x = (800 − 512) / 2.
        assert_eq!(c.slot(0), (144, 232, 512, 52));
        assert_eq!(c.slot(1), (144, 300, 512, 52));
        assert_eq!(c.at(150, 300), Some(1));
        assert_eq!(c.at(150, 290), None);
        assert_eq!(c.at(143, 240), None);
    }

    #[test]
    fn up_and_down_go_round() {
        let mut c = choice(0, 3);
        c.step(1);
        assert_eq!(c.hover, Some(0));
        c.step(-1);
        assert_eq!(c.hover, Some(2));
        // Away from the slots, the keys start from the last one lit.
        c.point(0, 0);
        assert_eq!(c.hover, None);
        c.step(1);
        assert_eq!(c.hover, Some(0));
        let started = Choice::new(
            0,
            (vec!["a".into(), "b".into()], Vec::new()),
            Vec::new(),
            vec![false; 2],
            Geometry::of(0, Geometry::START),
            Some(1),
        );
        assert_eq!(started.hover, Some(1));
    }

    #[test]
    fn only_style_0_shows_options_picked_before() {
        let mut c = choice(0, 2);
        c.chosen = vec![true, false];
        assert!(c.shows_chosen(0) && !c.shows_chosen(1));
        c.style = 1;
        assert!(!c.shows_chosen(0));
    }
}
