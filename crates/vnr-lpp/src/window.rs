//! The look of `MAIN.EXE`'s message window and choices, drawn into the
//! 800 × 600 picture: the window is the bottom of the scene darkened
//! (`0x416d30`–`0x416e80`), the choices are rows of the scene darkened
//! and tinted (`0x406f70`, `0x406d00`), and the mark of a page waiting for
//! a click is a frame of `MESICON.ICON` (`0x4072c0`, `0x4073c0`).

use vnr_core::gfx::Canvas;

/// Where the window's darkened band starts with the soft edge: the band
/// is the bottom 152 rows (`0x416c60`).
pub const WINDOW_TOP: i32 = 448;
/// The text area: from y = 472, 128 pixels tall (`0x4172d0` draws into
/// the bottom 0x80 rows).
pub const TEXT_TOP: i32 = 472;
pub const TEXT_HEIGHT: f32 = 128.0;
/// The speaker's name starts at x = 48, the text at x = 96 and wraps at
/// 656 pixels (`MsgWin_Update` state `0x5a`, `Msg_ShowPage` `0x408000`).
pub const SPEAKER_LEFT: f32 = 48.0;
pub const TEXT_LEFT: f32 = 96.0;
pub const TEXT_WIDTH: f32 = 656.0;
/// The wait mark: 32 × 32 at (756, 564) (`0x4073c0`).
pub const MARK_POS: (i32, i32) = (756, 564);
/// The mark's `MESICON.ICON` frames while a page waits, 100 ms each
/// (table `0x42134c`, one less than the original's indices, whose 0 is
/// the window without the mark); auto mode adds 4.
pub const MARK_CYCLE: [usize; 5] = [3, 2, 1, 0, 2];
pub const MARK_STEP_MS: u64 = 100;

/// How the window darkens the scene: `Config17` (soft edge) and
/// `Config18` (darker) pick one of four (`0x414810`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowStyle {
    pub soft: bool,
    pub dark: bool,
}

impl WindowStyle {
    pub fn new(config17: i32, config18: i32) -> Self {
        Self {
            soft: config17 != 0,
            dark: config18 != 0,
        }
    }
}

/// One channel darkened to a quarter or a half, as the original's
/// `>> 2 & 0x3f` and `>> 1 & 0x7f`.
fn dim(v: u8, dark: bool) -> u8 {
    if dark { v >> 2 } else { v >> 1 }
}

/// One channel times `factor` / 128, clamped.
fn scale(v: u8, factor: u16) -> u8 {
    ((u16::from(v) * factor) >> 7).min(255) as u8
}

fn rows(canvas: &mut Canvas, y: i32, f: impl Fn(&mut [u8])) {
    let (width, height) = (canvas.width() as usize, canvas.height() as i32);
    if !(0..height).contains(&y) {
        return;
    }
    let start = y as usize * width * 4;
    for px in canvas.rgba_mut()[start..start + width * 4].chunks_exact_mut(4) {
        f(px);
    }
}

/// Darkens the bottom of `canvas` into the message window
/// (`0x416d30`, `0x416d70`, `0x416db0`, `0x416e80`): 136 rows at a
/// quarter or half brightness; with the soft edge, 120 rows, and above
/// them 32 rows that fade back to the scene.
pub fn darken_window(canvas: &mut Canvas, style: WindowStyle) {
    let height = canvas.height() as i32;
    let solid = if style.soft { 120 } else { 136 };
    for y in height - solid..height {
        rows(canvas, y, |px| {
            for c in &mut px[..3] {
                *c = dim(*c, style.dark);
            }
        });
    }
    if style.soft {
        // Row i above the band: 32 + 96 (i + 1) / 33, or 64 + 64 (i + 1)
        // / 33 for the lighter window (`0x416c60`).
        let (m, c) = if style.dark { (96, 32) } else { (64, 64) };
        for i in 0..32 {
            let factor = (m * (i + 1) / 33 + c) as u16;
            rows(canvas, height - solid - 1 - i, |px| {
                for v in &mut px[..3] {
                    *v = scale(*v, factor);
                }
            });
        }
    }
}

/// Darkens the whole picture to a half or, when `dark`, a quarter, as
/// under the message log (`0x407860`).
pub fn darken(canvas: &mut Canvas, dark: bool) {
    for px in canvas.rgba_mut().chunks_exact_mut(4) {
        for c in &mut px[..3] {
            *c = dim(*c, dark);
        }
    }
}

/// The box of `count` choices whose widest text is `widest` pixels:
/// (x, top, width), rows 40 pixels tall (`0x408430`).
pub fn choice_box(count: usize, widest: f32) -> (i32, i32, u32) {
    let width = ((widest.ceil() as i32 + 39) & !7).max(0);
    ((800 - width) / 2, (15 - count as i32) * 20, width as u32)
}

pub const CHOICE_ROW: i32 = 40;
/// The text's offset in its row.
pub const CHOICE_TEXT_TOP: f32 = 4.0;

/// Darkens choice row `y`…`y + 40` across `x`…`x + width`, and tints it
/// when it is `selected`: blue (+0x80) for a new option, green (+0x60)
/// for one taken before (`0x406f70`, `0x406d00`). Without `soft`, the top
/// and bottom edges darken every other line; with it they fade.
pub fn choice_row(
    canvas: &mut Canvas,
    (x, y, width): (i32, i32, u32),
    selected: bool,
    seen: bool,
    soft: bool,
) {
    // Rows are counted from the bottom, as in the original's bottom-up
    // picture: 0 and 39 stay as they are.
    let tint = |px: &mut [u8], amount: u8| {
        if !selected {
            return;
        }
        if seen {
            px[1] = px[1].wrapping_add(amount);
        } else {
            px[2] = px[2].wrapping_add(amount);
        }
    };
    let full: u8 = if seen { 0x60 } else { 0x80 };
    for j in 0..CHOICE_ROW {
        // The edge's step, k = 0 at the outside: (factor, tint).
        let edge = if soft {
            match j {
                1..=8 => Some((j - 1) as u16),
                31..=38 => Some((38 - j) as u16),
                _ => None,
            }
        } else {
            None
        };
        let dark = if soft {
            (9..=30).contains(&j)
        } else {
            matches!(j, 1 | 3 | 5 | 7 | 32 | 34 | 36 | 38) || (9..=31).contains(&j)
        };
        if edge.is_none() && !dark {
            continue;
        }
        let row = y + CHOICE_ROW - 1 - j;
        let (cw, ch) = (canvas.width() as i32, canvas.height() as i32);
        if !(0..ch).contains(&row) {
            continue;
        }
        let stride = cw as usize * 4;
        let pixels = canvas.rgba_mut();
        for px_x in x.max(0)..(x + width as i32).min(cw) {
            let at = row as usize * stride + px_x as usize * 4;
            let px = &mut pixels[at..at + 4];
            if let Some(k) = edge {
                for v in &mut px[..3] {
                    *v = scale(*v, 122 - 12 * k);
                }
                let step = if seen { 12 * k } else { 16 * k };
                tint(px, step as u8);
            } else {
                for v in &mut px[..3] {
                    *v >>= 2;
                }
                tint(px, full);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vnr_core::gfx::Color;

    fn grey(v: u8) -> Canvas {
        let mut c = Canvas::new(800, 600);
        c.clear(Color::rgb(v, v, v));
        c
    }

    #[test]
    fn the_window_darkens_the_bottom() {
        let mut c = grey(200);
        darken_window(&mut c, WindowStyle::new(0, 0));
        assert_eq!(c.pixel(0, 463).r, 200);
        assert_eq!(c.pixel(0, 464).r, 100);
        let mut c = grey(200);
        darken_window(&mut c, WindowStyle::new(0, 1));
        assert_eq!(c.pixel(0, 599).r, 50);
        // The soft edge: 64 + 64 / 33 just above the band, 126 at its top.
        let mut c = grey(200);
        darken_window(&mut c, WindowStyle::new(1, 0));
        assert_eq!(c.pixel(0, 480).r, 100);
        assert_eq!(c.pixel(0, 479).r, (200 * 65 / 128) as u8);
        assert_eq!(c.pixel(0, 448).r, (200 * 126 / 128) as u8);
        assert_eq!(c.pixel(0, 447).r, 200);
    }

    #[test]
    fn choice_rows_tint_the_selection() {
        assert_eq!(choice_box(3, 300.0), (232, 240, 336));
        let mut c = grey(200);
        choice_row(&mut c, (100, 100, 50), true, false, false);
        let mid = c.pixel(120, 120);
        assert_eq!((mid.r, mid.g, mid.b), (50, 50, 50 + 0x80));
        // The top line stays, the next is darkened, the one after not.
        assert_eq!(c.pixel(120, 100).r, 200);
        assert_eq!(c.pixel(120, 101).r, 50);
        assert_eq!(c.pixel(120, 102).r, 200);
        assert_eq!(c.pixel(120, 103).r, 50);
        assert_eq!(c.pixel(99, 120).r, 200);
        let mut c = grey(200);
        choice_row(&mut c, (100, 100, 50), true, true, true);
        let edge = c.pixel(120, 138);
        assert_eq!(
            (edge.r, edge.g),
            ((200 * 122 / 128) as u8, (200 * 122 / 128) as u8)
        );
        let inner = c.pixel(120, 131);
        assert_eq!(inner.g, (200 * 38 / 128) as u8 + 84);
    }
}
