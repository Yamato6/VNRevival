//! The message window as `OF_ADV3.EXE` draws it: the frame `WAKUH.CHD`
//! tinted by `MesWin_R/G/B`, the button bar `BOT.CHD` (history and auto),
//! the click-wait mark (`CURSOR01.ANM`, `CURSOR02.ANM` in auto mode) and
//! the glyphs with their shadow. Loaded by `FUN_0041f20f`, drawn by
//! `screen_present_mode` (`0x4107d0`) and `menu_loop_run` (`0x4273db`).

use std::sync::Arc;

use vnr_core::{Canvas, Color, Font, FontFamily, Sprite, TextStyle};

use crate::assets::{Assets, Placed};
use crate::ini::{Ini, Style};
use crate::text::{self, Frame, Glyph};

/// Height of the window band (`DAT_00bf0b48`).
pub const HEIGHT: i32 = 0x98;
/// Top of the window on the 800 × 600 screen (`DAT_00bf0b50`).
pub const TOP: i32 = 600 - HEIGHT;
/// Where the click-wait mark goes, and its size (`menu_loop_run`).
pub const MARK: (i32, i32, u32) = (0x2cb, 0x22b, 0x20);
/// The click-wait mark moves on every 10 steps of 17 ms.
pub const MARK_STEP_MS: u64 = 170;
/// Base glyph size (`DAT_00bf0b74`).
pub const GLYPH_SIZE: i32 = 0x1c;

/// Where a speaker's name goes: from `(0x38, 0x14)` in the window.
pub const NAME_FRAME: Frame = Frame {
    left: 0x38,
    top: 0x14,
    page_top: 0x14,
    right_room: 0x54,
    bottom_room: 4,
    gap: 4,
    width: 800,
    height: HEIGHT,
};

/// Where the text goes: one glyph further in than the name
/// (`DAT_00bf0b64 + DAT_00bf0b74`).
pub const TEXT_FRAME: Frame = Frame {
    left: 0x38 + GLYPH_SIZE,
    ..NAME_FRAME
};

/// The buttons of the bar, by the codes of their hit map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// `BSC.CHD`, code `0xfc`: opens the history (command `0xdae`).
    History,
    /// `AUTO_OFF.CHD`, code `0xfd`: toggles auto mode (command `0xdac`).
    Auto,
}

/// The pictures of the window.
pub struct Skin {
    frame: Placed,
    bar: Option<Placed>,
    history: Option<Placed>,
    auto_off: Option<Placed>,
    auto_on: Option<Placed>,
    marks: [Option<Arc<Vec<Placed>>>; 2],
}

/// `sprite` with each channel scaled by `tint / 256` (`SubRgbChr` for
/// values up to 256), and the part over 256 added (`AddRgbChr`).
pub fn tinted(p: &Placed, tint: [i32; 3]) -> Placed {
    let mut pixels = p.sprite.pixels.clone();
    for px in pixels.chunks_exact_mut(4) {
        for (c, t) in px[..3].iter_mut().zip(tint) {
            let scaled = (u32::from(*c) * t.clamp(0, 256) as u32) >> 8;
            let added = (t - 256).max(0) as u32;
            *c = (scaled + added).min(255) as u8;
        }
    }
    Placed {
        sprite: Arc::new(Sprite {
            width: p.sprite.width,
            height: p.sprite.height,
            pixels,
        }),
        x: p.x,
        y: p.y,
    }
}

fn draw(canvas: &mut Canvas, p: &Placed) {
    canvas.draw(&p.sprite, p.x, p.y, 255);
}

pub(crate) fn covers(p: &Placed, x: i32, y: i32) -> bool {
    let (px, py) = (x - p.x, y - p.y);
    if px < 0 || py < 0 || px >= p.sprite.width as i32 || py >= p.sprite.height as i32 {
        return false;
    }
    let i = (py as usize * p.sprite.width as usize + px as usize) * 4 + 3;
    p.sprite.pixels[i] != 0
}

impl Skin {
    /// Loads the window's pictures; `None` without `WAKUH.CHD`.
    pub fn load(assets: &mut Assets, ini: &Ini) -> Option<Self> {
        let frame = tinted(&assets.picture("WAKUH.CHD")?, ini.window);
        Some(Self {
            frame,
            bar: assets.picture("BOT.CHD"),
            history: assets.picture("BSC.CHD"),
            auto_off: assets.picture("AUTO_OFF.CHD"),
            auto_on: assets.picture("AUTO_ON.CHD"),
            marks: [
                assets.animation("CURSOR01.ANM"),
                assets.animation("CURSOR02.ANM"),
            ],
        })
    }

    /// Draws the window with its bar (`screen_present_mode` 1 and 3):
    /// the hovered button lit and `AUTO_ON` while auto mode is on.
    pub fn draw(&self, canvas: &mut Canvas, auto: bool, hover: Option<Button>) {
        draw(canvas, &self.frame);
        if let Some(bar) = &self.bar {
            draw(canvas, bar);
        }
        match hover {
            Some(Button::History) => self.history.iter().for_each(|p| draw(canvas, p)),
            Some(Button::Auto) => self.auto_off.iter().for_each(|p| draw(canvas, p)),
            None => {}
        }
        if auto && let Some(on) = &self.auto_on {
            draw(canvas, on);
        }
    }

    /// The button under `(x, y)`, from the pixels of `BSC` and `AUTO_OFF`
    /// (the hit map `FUN_004255bb` builds).
    pub fn button_at(&self, x: i32, y: i32) -> Option<Button> {
        if self.history.as_ref().is_some_and(|p| covers(p, x, y)) {
            Some(Button::History)
        } else if self.auto_off.as_ref().is_some_and(|p| covers(p, x, y)) {
            Some(Button::Auto)
        } else {
            None
        }
    }

    /// Draws the click-wait mark, `elapsed_ms` into the wait: the first
    /// three frames of `CURSOR01` in turn, or the four of `CURSOR02` in
    /// auto mode.
    pub fn draw_mark(&self, canvas: &mut Canvas, auto: bool, elapsed_ms: u64) {
        let (index, count) = if auto { (1, 4) } else { (0, 3) };
        let Some(frames) = &self.marks[index] else {
            return;
        };
        let count = count.min(frames.len());
        if count == 0 {
            return;
        }
        let f = &frames[(elapsed_ms / MARK_STEP_MS) as usize % count];
        canvas.draw(&f.sprite, MARK.0 + f.x, MARK.1 + f.y, 255);
    }
}

/// The fonts of the styles: `ＭＳ Ｐゴシック` and `ＭＳ Ｐ明朝`.
pub struct Fonts {
    pub gothic: Font,
    pub mincho: Option<Font>,
}

impl Fonts {
    pub fn get(&mut self, family: FontFamily) -> &mut Font {
        match family {
            FontFamily::Mincho if self.mincho.is_some() => self.mincho.as_mut().expect("checked"),
            _ => &mut self.gothic,
        }
    }

    /// A glyph's advance and height.
    pub fn measure(&mut self, family: FontFamily, ch: char, size: i32) -> (i32, i32) {
        let mut buf = [0u8; 4];
        let w = self
            .get(family)
            .measure(ch.encode_utf8(&mut buf), size as f32);
        (w.round() as i32, size)
    }
}

/// A glyph ready to draw: screen position and look.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub ch: char,
    pub x: i32,
    pub y: i32,
    pub size: i32,
    pub style: Style,
}

/// Lays `text` out in `frame` with `style`, as screen cells, page by page.
/// Returns the pages and the top of the next line, in window pixels.
/// `plain` text is a translation's, without markup ([`text::parse_plain`]).
pub fn cells(
    fonts: &mut Fonts,
    text: &str,
    style: &Style,
    frame: Frame,
    plain: bool,
) -> (Vec<Vec<Cell>>, i32, Vec<Glyph>) {
    let glyphs = if plain {
        text::parse_plain(text, GLYPH_SIZE, 0)
    } else {
        text::parse(text, GLYPH_SIZE, 0)
    };
    let family = style.family;
    let sizes: Vec<(i32, i32)> = glyphs
        .iter()
        .map(|g| fonts.measure(family, g.ch, g.size))
        .collect();
    let layout = if plain {
        text::layout_words(&glyphs, frame, &sizes)
    } else {
        text::layout(&glyphs, frame, &sizes)
    };
    let pages = layout
        .pages
        .iter()
        .map(|page| {
            page.iter()
                .filter(|p| !glyphs[p.index].newline)
                .map(|p| Cell {
                    ch: glyphs[p.index].ch,
                    x: p.x,
                    y: TOP + p.y,
                    size: glyphs[p.index].size,
                    style: style.clone(),
                })
                .collect()
        })
        .collect();
    (pages, layout.end, glyphs)
}

/// Draws one glyph: its shadow two pixels down and right (the 4-level
/// darkening of `FUN_00429714`), then the glyph in the style's colour.
pub fn draw_cell(canvas: &mut Canvas, fonts: &mut Fonts, cell: &Cell, high_contrast: bool) {
    let mut buf = [0u8; 4];
    let s = cell.ch.encode_utf8(&mut buf);
    let font = fonts.get(cell.style.family);
    let color = if high_contrast {
        Color::WHITE
    } else {
        cell.style.color
    };
    let style = TextStyle {
        size: cell.size as f32,
        color,
        shadow: None,
        outline: false,
        bold: cell.style.bold,
    };
    if cell.style.shadow || high_contrast {
        let shadow = TextStyle {
            color: Color::BLACK,
            ..style
        };
        font.draw_line(canvas, (cell.x + 2) as f32, (cell.y + 2) as f32, s, shadow);
    }
    font.draw_line(canvas, cell.x as f32, cell.y as f32, s, style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use vnr_core::FontChoice;

    /// Draws a message over a background into `VNR_SHOT_DIR/window.png`.
    /// Runs when `ADV3_GAME_DIR` names the install.
    #[test]
    fn draws_a_message() {
        let Some(dir) = std::env::var_os("ADV3_GAME_DIR").map(PathBuf::from) else {
            eprintln!("ADV3_GAME_DIR not set, skipping");
            return;
        };
        let ini = Ini::load(&dir);
        let mut assets = Assets::open(&dir).unwrap();
        let skin = Skin::load(&mut assets, &ini).expect("window pictures");
        let mut fonts = Fonts {
            gothic: FontChoice::default().load(FontFamily::Gothic).unwrap(),
            mincho: FontChoice::default().load(FontFamily::Mincho).ok(),
        };
        let mut canvas = Canvas::new(800, 600);
        let bg = assets.picture("bg07b.IMG").expect("background");
        canvas.draw(&bg.sprite, bg.x, bg.y, 255);
        skin.draw(&mut canvas, false, Some(Button::History));
        let name_style = ini.style(0);
        let style = ini.style(Ini::style_index(2));
        let (name, end, _) = cells(&mut fonts, "【神楽】", &name_style, NAME_FRAME, false);
        let frame = Frame {
            top: end,
            ..TEXT_FRAME
        };
        let text = "親戚のおうちが大波良市にある初花ちゃんが、夏休みに一度それらしい大学をいくつか見て回ってくれたけど・・・それでも、お兄さんは見つからなかった。";
        let (pages, _, _) = cells(&mut fonts, text, &style, frame, false);
        for c in name[0].iter().chain(&pages[0]) {
            draw_cell(&mut canvas, &mut fonts, c, false);
        }
        skin.draw_mark(&mut canvas, false, 0);
        // The first text line is right under the name.
        assert_eq!(pages[0][0].y, TOP + 0x14 + 32);
        if let Some(out) = std::env::var_os("VNR_SHOT_DIR") {
            canvas
                .save_png(&PathBuf::from(out).join("window.png"))
                .unwrap();
        }
    }
}
