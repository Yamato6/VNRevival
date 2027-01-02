//! How VNRevival's text settings show a scene's line (D5): the original's
//! box and look at their defaults; a box of VNRevival's own when the line
//! no longer fits the original's or high contrast is on.

use vnr_core::{Canvas, Color, Font, Outline, Settings as PlayerSettings, TextStyle};

/// The scene's text box (`Stage + 0x1c`, `Stage_Construct`): 658 × 120 at
/// (71, 437). Line `i` starts `8 + 40 i` pixels down (`Scene_ShowLine`).
pub const TEXT_AT: (i32, i32) = (0x47, 0x1b5);
pub const TEXT_WIDTH: i32 = 0x292;
pub const TEXT_HEIGHT: i32 = 0x78;
pub const TEXT_TOP: i32 = 8;
pub const TEXT_LINE: i32 = 0x28;
#[cfg(test)]
pub const TEXT_LINES: usize = 3;
/// Font 2 of `Game_Construct`: ＭＳ Ｐゴシック, 28 px, weight 700, colour 2
/// registered as black; no shadow (`GObj_Font` messages 9 and 0x1f).
pub const TEXT_SIZE: f32 = 28.0;
/// `GObj_Font`'s line break.
pub const BREAK: char = '\u{F400}';

/// VNRevival's own box: as wide as the screen but 20 pixels each side,
/// down to 10 pixels above the bottom, at most up to `OWN_TOP`.
const OWN_BOX: (i32, u32, i32) = (20, 760, 590);
const OWN_TOP: i32 = 200;
const OWN_PADDING: i32 = 12;

/// The text settings in the game's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub size: f32,
    pub line: i32,
    pub outline: Outline,
    pub high_contrast: bool,
    pub window: u8,
}

impl Look {
    pub fn new(player: &PlayerSettings) -> Self {
        let default = PlayerSettings::default();
        let size = (TEXT_SIZE * player.text_px() / default.text_px()).round();
        let more = player.line_height(size) - default.line_height(size);
        let line = (size as i32 + (TEXT_LINE - TEXT_SIZE as i32) + more as i32).max(size as i32);
        Self {
            size,
            line,
            outline: player.outline,
            high_contrast: player.high_contrast,
            window: player.window_alpha(),
        }
    }

    /// Black bold text in the original's box, which has no shadow; an
    /// outline when asked for sets it off in white.
    fn framed_style(&self) -> TextStyle {
        TextStyle {
            bold: true,
            shadow: (self.outline == Outline::Outline).then_some(Color::WHITE),
            outline: true,
            ..TextStyle::plain(self.size, Color::BLACK)
        }
    }

    /// White bold text in VNRevival's box, with the player's shadow.
    fn own_style(&self) -> TextStyle {
        TextStyle {
            bold: true,
            shadow: (self.outline != Outline::Off || self.high_contrast).then_some(Color::BLACK),
            outline: self.outline == Outline::Outline,
            ..TextStyle::plain(self.size, Color::WHITE)
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Self::new(&PlayerSettings::default())
    }
}

/// A line laid out: speaker, then the text wrapped, in the original's box
/// or VNRevival's.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub lines: Vec<String>,
    pub framed: bool,
}

/// Wraps each part (speaker, text) to `width`.
fn wrap(font: &mut Font, parts: &[String], size: f32, width: i32) -> Vec<String> {
    let mut lines = Vec::new();
    for part in parts {
        let wrapped = font.wrap_bold(part, size, width as f32);
        if wrapped.is_empty() {
            lines.push(String::new());
        }
        lines.extend(wrapped);
    }
    lines
}

/// The rows the original's box holds at this look: the last row's glyphs
/// end inside it (2 pixels of slack).
fn framed_rows(look: &Look) -> usize {
    let room = TEXT_HEIGHT + 2 - TEXT_TOP - look.size as i32;
    (room.max(0) / look.line) as usize + 1
}

pub fn layout(font: &mut Font, look: &Look, parts: &[String]) -> Layout {
    if !look.high_contrast {
        let lines = wrap(font, parts, look.size, TEXT_WIDTH);
        if lines.len() <= framed_rows(look) {
            return Layout {
                lines,
                framed: true,
            };
        }
    }
    let width = OWN_BOX.1 as i32 - 2 * OWN_PADDING;
    Layout {
        lines: wrap(font, parts, look.size, width),
        framed: false,
    }
}

/// VNRevival's box for `rows` rows: (x, y, w, h), and the rows that fit.
fn own_box(look: &Look, rows: usize) -> ((i32, i32, u32, u32), usize) {
    let (x, w, bottom) = OWN_BOX;
    let most =
        ((bottom - OWN_TOP - 2 * OWN_PADDING - look.size as i32).max(0) / look.line) as usize + 1;
    let rows = rows.clamp(1, most);
    let h = 2 * OWN_PADDING + (rows as i32 - 1) * look.line + look.size as i32;
    let h = h.max(TEXT_HEIGHT + 2 * OWN_PADDING);
    ((x, bottom - h, w, h as u32), rows)
}

/// Where each row goes and in what style; draws VNRevival's box if the
/// layout needs it.
pub fn place(canvas: &mut Canvas, look: &Look, layout: &Layout) -> Vec<(f32, f32, TextStyle)> {
    if layout.framed {
        let style = look.framed_style();
        return (0..layout.lines.len())
            .map(|i| {
                let y = TEXT_AT.1 + TEXT_TOP + look.line * i as i32;
                (TEXT_AT.0 as f32, y as f32, style)
            })
            .collect();
    }
    let ((x, y, w, h), rows) = own_box(look, layout.lines.len());
    canvas.fill_rect(x, y, w, h, Color::rgba(0, 0, 0, look.window.max(1)));
    let style = look.own_style();
    (0..rows)
        .map(|i| {
            let ty = y + OWN_PADDING + look.line * i as i32;
            ((x + OWN_PADDING) as f32, ty as f32, style)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_look_is_the_original() {
        let look = Look::default();
        assert_eq!((look.size, look.line), (TEXT_SIZE, TEXT_LINE));
        assert_eq!(framed_rows(&look), TEXT_LINES);
        let style = look.framed_style();
        assert_eq!(
            (style.color, style.shadow, style.bold),
            (Color::BLACK, None, true)
        );
    }

    #[test]
    fn larger_text_holds_fewer_rows() {
        let player = PlayerSettings {
            text_size: 4,
            ..PlayerSettings::default()
        };
        let look = Look::new(&player);
        assert!(look.size > TEXT_SIZE);
        assert!(framed_rows(&look) < TEXT_LINES);
    }

    #[test]
    fn the_own_box_grows_upwards_within_the_screen() {
        let look = Look::default();
        let ((_, y, _, h), rows) = own_box(&look, 3);
        assert_eq!((y + h as i32, rows), (OWN_BOX.2, 3));
        let ((_, y, _, _), rows) = own_box(&look, 100);
        assert!(y >= OWN_TOP && rows < 100);
    }
}
