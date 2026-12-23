//! The original's history screen (`0x405260`), which is Pure Mail's
//! (`0x4066a0`) but for how an entry is laid out.
//!
//! * **Entries** (`0x405d70`): from the records of `PushTraceRecord`
//!   (`0x4051a0`), a name in style 0 at `0x38` and the text in its own
//!   style from `0x54`, both `0x54` from the right edge with 4 pixels
//!   between lines, laid out again from the script's text with its markup
//!   (the message window's [`text`](vnr_adv3::text)). The entry in the
//!   middle is at full brightness, the others at half
//!   ([`vnr_adv2::backlog::layout`] places them).
//! * **Bar** (`RIRE`, `RIREA`, `RIREB1`–`RIREB5`, `RIRE.MAP`, the drag's
//!   `guri` pictures): Pure Mail's, with the program's pointers while it
//!   is dragged ([`vnr_adv2::cursor::Pointers`]). The input is Pure
//!   Mail's too ([`crate::session`]).

use std::collections::BTreeMap;

use vnr_adv2::assets::Assets;
use vnr_adv2::backlog::{self, Button, View};
use vnr_adv2::ini::Settings;
use vnr_adv3::text::Frame;
use vnr_core::ui::Surface;
use vnr_core::{Color, Font};

use crate::game::Spoken;
use crate::window::{self, Cell, Geometry, Look, Piece};

/// The screen's size.
const WIDTH: i32 = 800;
const HEIGHT: i32 = 600;
/// Where names and text start, and the room at the right (`0x405d70`).
const NAME_X: i32 = 0x38;
const RIGHT: i32 = 0x54;
/// Glyph size and room between lines: window style 0's.
const GLYPHS: (i32, i32) = Geometry::START;
/// The scene shows behind the history at a quarter of its brightness
/// (`HalfTone25P`): black at this opacity over it.
const SHADE: u8 = 191;
/// Where the grip's picture goes from the point the drag started.
const GRIP_OFFSET: (i32, i32) = (-15, -16);
/// The style of names.
const NAME_STYLE: usize = 0;

/// The bar's pictures (loaded at `0x41c7b0` with the windows'): the bar
/// with its buttons, the buttons dark, each button lit, the map of where
/// they are, and the grip of a drag with its marks for still, back and
/// forward.
pub struct Art {
    bar: Piece,
    dark: Piece,
    lit: [Piece; 5],
    /// `RIRE.MAP`: `(width, values)` of the screen, a button where a
    /// value is `0xfa`–`0xfe`.
    map: (u32, Vec<u8>),
    /// `guri`, `guri00`, `guri01`, `guri02`, if they are all there.
    grip: Option<[Piece; 4]>,
}

impl Art {
    /// `None` if a picture of the bar is missing.
    pub fn load(assets: &mut Assets) -> Option<Self> {
        let mut pieces = |names: &[&str]| -> Option<Vec<Piece>> {
            (names.iter())
                .map(|name| Piece::load(assets, name, None))
                .collect()
        };
        let [bar, dark] = <[Piece; 2]>::try_from(pieces(&["RIRE", "RIREA"])?).ok()?;
        let lit = pieces(&["RIREB1", "RIREB2", "RIREB3", "RIREB4", "RIREB5"])?
            .try_into()
            .ok()?;
        let grip = pieces(&["guri", "guri00", "guri01", "guri02"]).and_then(|p| p.try_into().ok());
        let (width, _, values) = assets.gray("RIRE.MAP")?;
        Some(Self {
            bar,
            dark,
            lit,
            map: (width, values),
            grip,
        })
    }

    /// The button at `(x, y)`, if any.
    pub fn button(&self, x: i32, y: i32) -> Option<Button> {
        let (width, values) = &self.map;
        if x < 0 || y < 0 || x >= *width as i32 {
            return None;
        }
        let value = values.get(y as usize * *width as usize + x as usize)?;
        Button::from_map(*value)
    }
}

/// An entry laid out from its top.
#[derive(Debug, Clone)]
pub struct Laid {
    pub cells: Vec<Cell>,
    pub height: i32,
}

impl Laid {
    /// Whether `(x, y)` is on the entry, placed at `top`.
    fn contains(&self, top: i32, x: i32, y: i32) -> bool {
        (NAME_X..WIDTH - RIGHT).contains(&x) && (top..top + self.height).contains(&y)
    }
}

/// Lays `entry` out as `0x405d70` does, for `look`.
pub fn lay(
    entry: &Spoken,
    settings: &Settings,
    look: &Look,
    font: &mut Font,
    mincho: &mut Option<Font>,
) -> Laid {
    let size = look.size(GLYPHS.0);
    let g = Geometry {
        x: 0,
        y: 0,
        width: WIDTH,
        // Never a second page: the whole entry is shown.
        height: i32::MAX / 4,
        left: NAME_X,
        right: RIGHT,
        top: 0,
        bottom: 0,
        size: GLYPHS.0,
        gap: GLYPHS.1,
    };
    let frame = Frame {
        left: g.left,
        top: 0,
        page_top: 0,
        right_room: g.right,
        bottom_room: 0,
        gap: look.gap(&g),
        width: g.width,
        height: g.height,
    };
    let mut cells = Vec::new();
    let mut top = 0;
    if let Some(name) = entry.speaker.as_ref().filter(|_| entry.style != 1) {
        // The name is kept without markup; a translated one keeps its
        // words whole.
        let name = (name.as_str(), vnr_adv3::text::literal(name));
        let style = settings.char_style(NAME_STYLE);
        let (pages, end) = window::cells(name, &style, frame, size, &g, font, mincho);
        cells.extend(pages.into_iter().flatten());
        top = end;
    }
    // Older saves have only the text without markup.
    let text = if entry.source.is_empty() {
        (entry.text.as_str(), true)
    } else {
        (entry.source.as_str(), entry.translated)
    };
    let style = settings.char_style(entry.style);
    let frame = Frame {
        left: g.left + size,
        top,
        ..frame
    };
    let (pages, end) = window::cells(text, &style, frame, size, &g, font, mincho);
    cells.extend(pages.into_iter().flatten());
    Laid { cells, height: end }
}

/// The original's history while it is open: where it is, and the entries
/// laid out so far for the look they were laid out for.
pub struct Screen {
    pub view: View,
    laid: BTreeMap<usize, Laid>,
    look: Option<Look>,
}

impl Screen {
    /// Opens at the last of `len` entries.
    pub fn new(len: usize) -> Self {
        Self {
            view: View::new(len),
            laid: BTreeMap::new(),
            look: None,
        }
    }

    /// The entries on screen, as `(entry, top)`, laid out for `look`.
    pub fn placed(
        &mut self,
        history: &[Spoken],
        settings: &Settings,
        look: &Look,
        font: &mut Font,
        mincho: &mut Option<Font>,
    ) -> Vec<(usize, i32)> {
        if self.look.as_ref() != Some(look) {
            self.laid.clear();
            self.look = Some(*look);
        }
        let laid = &mut self.laid;
        backlog::layout(history.len(), self.view.current, HEIGHT, |i| {
            (laid.entry(i))
                .or_insert_with(|| lay(&history[i], settings, look, font, mincho))
                .height
        })
    }

    /// The entry at `(x, y)`, if any, once [`Self::placed`] has laid the
    /// entries out.
    pub fn entry_at(&self, placed: &[(usize, i32)], x: i32, y: i32) -> Option<usize> {
        (placed.iter())
            .find(|&&(i, top)| self.laid.get(&i).is_some_and(|l| l.contains(top, x, y)))
            .map(|&(i, _)| i)
    }

    /// The scene darkened, the entries, and the bar over them.
    pub fn draw(
        &self,
        surface: &mut Surface,
        placed: &[(usize, i32)],
        art: &Art,
        look: &Look,
        font: &mut Font,
        mincho: &mut Option<Font>,
    ) {
        surface.fill_rect(
            0,
            0,
            WIDTH as u32,
            HEIGHT as u32,
            Color::rgba(0, 0, 0, SHADE),
        );
        let mut buf = [0u8; 4];
        for &(i, top) in placed {
            let Some(laid) = self.laid.get(&i) else {
                continue;
            };
            for cell in &laid.cells {
                let mut style = look.text_style(cell.size, &cell.style);
                if i != self.view.current {
                    style.color = half(style.color);
                }
                let font = window::font_for(font, mincho, cell.style.family);
                let s = cell.ch.encode_utf8(&mut buf);
                surface.text(font, cell.x as f32, (top + cell.y) as f32, s, style);
            }
        }
        let view = &self.view;
        art.bar.draw(surface);
        if view.dimmed {
            art.dark.draw(surface);
        }
        match (view.drag, &art.grip) {
            (Some(drag), Some(grip)) => {
                let (dx, dy) = (drag.x + GRIP_OFFSET.0, drag.y + GRIP_OFFSET.1);
                grip[0].draw_moved(surface, dx, dy);
                let mark = match drag.moved {
                    None => None,
                    Some(0) => Some(&grip[1]),
                    Some(..0) => Some(&grip[2]),
                    Some(_) => Some(&grip[3]),
                };
                if let Some(mark) = mark {
                    mark.draw_moved(surface, dx, dy);
                }
            }
            (Some(_), None) => {}
            (None, _) => {
                if let Some(button) = view.hover {
                    art.lit[button.index()].draw(surface);
                }
            }
        }
    }
}

/// `color` at half brightness, the original's second colour of a style.
fn half(color: Color) -> Color {
    Color::rgba(color.r / 2, color.g / 2, color.b / 2, color.a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_the_colour() {
        let c = half(Color::rgb(255, 100, 3));
        assert_eq!((c.r, c.g, c.b, c.a), (127, 50, 1, 255));
    }
}
