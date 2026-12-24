//! The in-game PC of Pure Mail: the chat client, the mailer, letters,
//! text labels, the taskbar clock and small pop-up animations.
//!
//! What is on the PC screen is part of the [`Scene`](crate::game) so it
//! cross-fades with the background. Backgrounds (`sys 30`) and colour
//! fills (`sys 45`) clear every overlay, like the engine's `0x4236c0`; the
//! chat log itself survives until `sys a1`.
//!
//! | `sys` | Meaning | Basis |
//! |---|---|---|
//! | `a0`, `a2`, `a4` | add a chat line and wait for a click | handlers `0x422e10`, `0x422e90`, `0x422f10`; runs of up to 113 lines |
//! | `a1` | clear the chat log | `0x409c50` |
//! | `a3` | show the chat log (last 15 rows, text from x = 80, drawn twice as large) | `0x40a120`, `0x40a370` |
//! | `b2`, `b0` | add a mail line (style 1: subject, sender, date) | `0x422f80`, `0x422ff0` |
//! | `b3` | open the mail window (x, y, w, h, text size, line gap) and wait for a click | `0x423080`; `b1` always follows |
//! | `b1` | close the mail window and forget its lines | `0x423070` |
//! | `c2` | add a letter paragraph | `0x423130` |
//! | `c3` | show letter paragraph *n* on a white page | `0x413250` |
//! | `c1` | close the letter | `0x423220` |
//! | `33` | pop-up animation by number at x, y, played once while the script waits | `0x42410c` (switch), `0x407360` |
//! | `34` | text label: text, x, y, w, h, character size, line gap | `0x4235b0` (10 slots) |
//! | `50` | taskbar clock, from the `MNUM` pictures | `0x423530`, `0x415440` |
//!
//! `sys 32` places shortcut icons of other installed games on the
//! desktop (found through the registry); it is ignored.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vnr_core::{Canvas, Color, Font, Sprite, TextStyle};

/// Rows the chat window shows.
pub const CHAT_ROWS: usize = 15;
/// The chat (`0x40a120`): the tenth character style at 10 pixels, drawn
/// twice as large, its rows 24 pixels apart from (80, 4) and wrapped at
/// 640 pixels.
const CHAT_LEFT: i32 = 80;
const CHAT_TOP: i32 = 4;
const CHAT_SIZE: f32 = 10.0;
const CHAT_LINE: i32 = 24;
pub const CHAT_WIDTH: f32 = 320.0;
/// Labels, mails and letters use font slot 30 (`0x415800`): ＭＳ Ｐゴシック
/// in black, without shadow.
const INK: Color = Color::BLACK;
/// Mail window (`0x419a60`): the frame is 273 pixels wide at x = 352; its
/// top is 50 high, each row of text adds a middle piece and the bottom
/// closes it. The first
/// three lines (subject, sender, date) go in the title fields at
/// 5 pixels.
const MAIL_X: i32 = 352;
const MAIL_TOP: i32 = 50;
const MAIL_HEADER: [(i32, i32); 3] = [(384, -34), (371, -24), (568, -34)];
const MAIL_HEADER_SIZE: f32 = 5.0;
const MAIL_ROWS: usize = 60;
/// Letters (`0x413060`, `0x413250`): 28-pixel text from x = 84 wrapped at
/// 632, 12 pixels between rows and 48 between paragraphs, on white.
const LETTER_LEFT: f32 = 84.0;
const LETTER_WIDTH: f32 = 632.0;
const LETTER_SIZE: f32 = 28.0;
const LETTER_GAP: f32 = 12.0;
const LETTER_SPACING: f32 = 48.0;
/// Taskbar clock (`0x415440`): pictures of its first six characters at
/// these x, at y = 585, ten pixels high.
const CLOCK_X: [i32; 6] = [692, 704, 718, 735, 747, 762];
const CLOCK_Y: i32 = 585;
/// The clock's pictures (`0x415370`): digits 0–9, AM, PM and the colon.
pub const CLOCK_DIGITS: [&str; 13] = [
    "mnum0", "mnum1", "mnum2", "mnum3", "mnum4", "mnum5", "mnum6", "mnum7", "mnum8", "mnum9",
    "mnum_a", "mnum_p", "mnum_c",
];
/// Most text labels at once (`sys 34`).
pub const MAX_LABELS: usize = 10;

/// Mail window frame: top (title, subject and date fields), a middle
/// piece tiled down the text, and the bottom edge.
pub const MAIL_FRAME: [&str; 3] = ["mailmes_u", "mailmes_c", "mailmes_d"];

/// Pictures shown by `sys 33`, with their size, frame time in
/// milliseconds, whether a click cuts them short, and whether each frame
/// is drawn on the background alone (else over the frames before it).
/// Every one plays once while the script waits (`0x407360`, called from
/// the switch at `0x42410c` with these as its last two arguments; the
/// whole call is skipped when INI `EffectAnime` is off, and the game's
/// INI has it on).
pub const POPUPS: [(&str, u32, u32, u32, bool, bool); 19] = [
    ("osboot", 320, 240, 54, true, false),
    ("ikari", 67, 87, 125, false, true),
    ("jitoase", 27, 97, 125, false, true),
    ("ase", 80, 131, 125, false, true),
    ("aser", 95, 120, 125, false, true),
    ("mouse", 40, 64, 160, false, true),
    ("ok", 98, 28, 200, false, true),
    ("error", 98, 28, 200, false, true),
    ("pass_o", 98, 28, 200, false, true),
    ("pass_c", 98, 28, 200, false, true),
    ("pass0103", 180, 12, 180, false, true),
    ("pass0104", 180, 12, 180, false, true),
    ("pass0105", 180, 12, 180, false, true),
    ("pass0106", 180, 12, 180, false, true),
    ("pass0107", 180, 12, 180, false, true),
    ("pass0108", 180, 12, 180, false, true),
    ("pass0109", 180, 12, 180, false, true),
    ("pass0110", 180, 12, 180, false, true),
    ("pass0111", 180, 12, 180, false, true),
];

/// A line of chat or mail and its character style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub style: i32,
    pub text: String,
}

/// Text placed with `sys 34`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub text: String,
    pub rect: (i32, i32, u32, u32),
    pub size: f32,
    pub gap: f32,
}

/// The open mail.
#[derive(Clone, Serialize, Deserialize)]
pub struct Mail {
    pub rect: (i32, i32, u32, u32),
    pub size: f32,
    pub gap: f32,
    pub lines: Vec<Line>,
    /// The window pictures ([`MAIL_FRAME`]); not saved, loaded again.
    #[serde(skip)]
    pub frame: [Option<Arc<Sprite>>; 3],
}

/// What the PC shows in a scene.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct PcView {
    /// The chat log, when its window is drawn.
    pub chat: Option<Vec<Line>>,
    pub mail: Option<Mail>,
    /// The letter paragraph on screen.
    pub letter: Option<String>,
    /// Every paragraph of that letter and which one is on screen; the
    /// ones around it show faded above and below.
    #[serde(default)]
    pub letter_pages: Vec<String>,
    #[serde(default)]
    pub letter_page: usize,
    pub labels: Vec<Label>,
    pub clock: Option<String>,
    /// The clock's pictures ([`CLOCK_DIGITS`]); not saved, loaded again.
    #[serde(skip)]
    pub digits: Vec<Option<Arc<Sprite>>>,
}

/// A pop-up animation (`sys 33`).
#[derive(Clone)]
pub struct Popup {
    pub frames: Arc<Vec<Sprite>>,
    pub at: (i32, i32),
    pub start: u64,
    /// Ticks (1/60 s) per frame.
    pub ticks: u64,
    /// Each frame on the background alone; without, over the frames
    /// before it.
    pub restore: bool,
}

impl Popup {
    /// Ticks until the pop-up shows its last frame.
    pub fn length(&self) -> u64 {
        self.ticks * self.frames.len() as u64
    }

    pub fn draw(&self, canvas: &mut Canvas, now: u64) {
        let n = self.frames.len() as u64;
        if n == 0 {
            return;
        }
        let step = now.saturating_sub(self.start) / self.ticks.max(1);
        let (first, last) = if step >= n - 1 {
            (n - 1, n - 1)
        } else if self.restore {
            (step, step)
        } else {
            (0, step)
        };
        for frame in &self.frames[first as usize..=last as usize] {
            canvas.draw(frame, self.at.0, self.at.1, 255);
        }
    }
}

fn plain(size: f32, color: Color) -> TextStyle {
    TextStyle {
        size,
        color,
        shadow: None,
        outline: false,
        shadow_offset: (1, 1),
        bold: false,
    }
}

/// Wraps `lines` and keeps the last `rows` rows, with their style.
pub fn tail_rows(
    font: &mut Font,
    lines: &[Line],
    size: f32,
    width: f32,
    rows: usize,
) -> Vec<(i32, String)> {
    let mut out: Vec<(i32, String)> = Vec::new();
    for line in lines.iter().rev() {
        let wrapped = font.wrap(&line.text, size, width);
        for row in wrapped.into_iter().rev() {
            out.push((line.style, row));
            if out.len() == rows {
                out.reverse();
                return out;
            }
        }
    }
    out.reverse();
    out
}

/// The rows of `text` wrapped at `width`, each with whether it is
/// justified: rows broken by the width are, the last of a paragraph is
/// not.
pub fn justified_rows(font: &mut Font, text: &str, size: f32, width: f32) -> Vec<(String, bool)> {
    let mut rows = Vec::new();
    for paragraph in text.split('\n') {
        let wrapped = font.wrap(paragraph, size, width);
        let last = wrapped.len().saturating_sub(1);
        rows.extend(
            wrapped
                .into_iter()
                .enumerate()
                .map(|(i, row)| (row, i < last)),
        );
    }
    rows
}

/// Draws a row; a justified one spreads what is left of `width` between
/// its characters, the `k`-th of `n` moving by `k × left / n` pixels
/// (`0x41afc0`).
pub fn draw_row(
    canvas: &mut Canvas,
    font: &mut Font,
    (x, y): (f32, f32),
    row: &str,
    justify: Option<f32>,
    style: TextStyle,
) {
    let Some(width) = justify else {
        font.draw_line(canvas, x, y, row, style);
        return;
    };
    let n = row.chars().count() as f32;
    let left = (width - font.measure(row, style.size)).max(0.0);
    // The pen without the spreading.
    let mut pen = x;
    let mut buf = [0u8; 4];
    for (k, c) in row.chars().enumerate() {
        let shift = (k as f32 * left / n).floor();
        let c = c.encode_utf8(&mut buf);
        pen = font.draw_line(canvas, pen + shift, y, c, style) - shift;
    }
}

/// Draws a chat row as the engine does (`0x40a370`): each character
/// rendered without smoothing at 10 pixels, every pixel then doubled, the
/// lower copy at half strength, and a shadow 2 pixels down and right.
fn draw_doubled(canvas: &mut Canvas, font: &mut Font, x: i32, y: i32, row: &str, bold: bool) {
    let w = (font.measure(row, CHAT_SIZE) + 4.0).ceil() as u32;
    let h = (CHAT_SIZE * 1.5).ceil() as u32;
    let mut small = Canvas::new(w, h);
    small.clear(Color::BLACK);
    let style = TextStyle {
        bold,
        ..plain(CHAT_SIZE, Color::WHITE)
    };
    font.draw_line(&mut small, 0.0, 0.0, row, style);
    let (dw, dh) = (w as usize * 2, h as usize * 2);
    let mut mask = vec![0u8; dw * dh];
    for sy in 0..h as usize {
        for sx in 0..w as usize {
            let on = if small.pixel(sx as u32, sy as u32).r >= 128 {
                255
            } else {
                0
            };
            for dx in 0..2 {
                mask[2 * sy * dw + 2 * sx + dx] = on;
                mask[(2 * sy + 1) * dw + 2 * sx + dx] = on / 2;
            }
        }
    }
    let (dw, dh) = (dw as u32, dh as u32);
    canvas.draw_mask(dw, dh, &mask, x + 2, y + 2, Color::BLACK);
    canvas.draw_mask(dw, dh, &mask, x, y, Color::BLACK);
}

impl PcView {
    /// Drops everything a new background clears.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Draws the PC; `chat_font` is the chat's fixed-width font.
    pub fn draw(&self, canvas: &mut Canvas, font: &mut Font, chat_font: Option<&mut Font>) {
        if let Some(chat) = &self.chat {
            let chat_font = chat_font.unwrap_or(&mut *font);
            let rows = tail_rows(chat_font, chat, CHAT_SIZE, CHAT_WIDTH, CHAT_ROWS);
            for (i, (_, row)) in rows.iter().enumerate() {
                let y = CHAT_TOP + i as i32 * CHAT_LINE;
                draw_doubled(canvas, chat_font, CHAT_LEFT, y, row, true);
            }
        }
        for label in &self.labels {
            let (x, y, w, _) = label.rect;
            let rows = justified_rows(font, &label.text, label.size, w as f32);
            for (i, (row, justify)) in rows.iter().take(MAX_LABELS).enumerate() {
                let top = y as f32 + i as f32 * (label.size + label.gap);
                let justify = justify.then_some(w as f32);
                draw_row(
                    canvas,
                    font,
                    (x as f32, top),
                    row,
                    justify,
                    plain(label.size, INK),
                );
            }
        }
        if let Some(mail) = &self.mail {
            mail.draw(canvas, font);
        }
        if let Some(letter) = &self.letter {
            self.draw_letter(canvas, font, letter);
        }
        if let Some(clock) = &self.clock {
            self.draw_clock(canvas, clock);
        }
    }

    /// The paragraph centred on a white page, with as many of the ones
    /// before and after it as fit; the margins fade to white towards
    /// the edges (`0x413250`, `ColOffset`).
    fn draw_letter(&self, canvas: &mut Canvas, font: &mut Font, letter: &str) {
        let line = LETTER_SIZE + LETTER_GAP;
        let rows =
            |font: &mut Font, text: &str| justified_rows(font, text, LETTER_SIZE, LETTER_WIDTH);
        canvas.fill_rect(0, 0, 800, 600, Color::WHITE);
        let current = rows(font, letter);
        let height = current.len() as f32 * line;
        let margin = ((600.0 - height) / 2.0).floor().max(0.0);
        let mut placed = vec![(margin, current)];
        let pages = &self.letter_pages;
        let page = self.letter_page.min(pages.len());
        // Before, going up.
        let mut above = margin;
        for text in pages[..page].iter().rev() {
            let r = rows(font, text);
            let h = r.len() as f32 * line;
            if above <= h + LETTER_SPACING {
                break;
            }
            above -= h + LETTER_SPACING;
            placed.push((above, r));
        }
        // After, going down.
        let mut below = margin + height;
        for text in pages.iter().skip(page + 1) {
            let r = rows(font, text);
            let h = r.len() as f32 * line;
            if 600.0 - below <= h + LETTER_SPACING {
                break;
            }
            placed.push((below + LETTER_SPACING, r));
            below += h + LETTER_SPACING;
        }
        for (top, rows) in placed {
            for (i, (row, justify)) in rows.iter().enumerate() {
                let y = top + i as f32 * line;
                let justify = justify.then_some(LETTER_WIDTH);
                let style = plain(LETTER_SIZE, INK);
                draw_row(canvas, font, (LETTER_LEFT, y), row, justify, style);
            }
        }
        let margin = margin as i32;
        for i in 0..margin {
            let fade = (i * 255 / margin.max(1)).min(255) as u8;
            let white = Color::rgba(255, 255, 255, fade);
            canvas.fill_rect(0, margin - 1 - i, 800, 1, white);
            canvas.fill_rect(0, 600 - margin + i, 800, 1, white);
        }
    }

    fn draw_clock(&self, canvas: &mut Canvas, clock: &str) {
        draw_clock(canvas, &self.digits, clock);
    }
}

/// The first six characters of `clock` as pictures, from `digits` (the
/// pictures of [`CLOCK_DIGITS`]).
pub fn draw_clock(canvas: &mut Canvas, digits: &[Option<Arc<Sprite>>], clock: &str) {
    for (x, c) in CLOCK_X.into_iter().zip(clock.chars()) {
        let Some((index, width)) = clock_piece(c) else {
            continue;
        };
        if let Some(Some(digit)) = digits.get(index) {
            let (w, h) = (width.min(digit.width), 10.min(digit.height));
            let mut part = Vec::with_capacity((w * h * 4) as usize);
            for row in 0..h as usize {
                let start = row * digit.width as usize * 4;
                part.extend_from_slice(&digit.pixels[start..start + w as usize * 4]);
            }
            canvas.copy_rgba(x, CLOCK_Y, w, h, &part);
        }
    }
}

/// The picture of a clock character ([`CLOCK_DIGITS`]) and how much of
/// its width shows; AM and PM are one picture each.
fn clock_piece(c: char) -> Option<(usize, u32)> {
    match c {
        '0'..='9' => Some((c as usize - '0' as usize, 11)),
        ':' => Some((12, 11)),
        'A' | 'a' => Some((10, 24)),
        'P' | 'p' => Some((11, 24)),
        _ => None,
    }
}

impl Mail {
    fn draw(&self, canvas: &mut Canvas, font: &mut Font) {
        let (x, y, w, _) = self.rect;
        let line = self.size + self.gap;
        let mut rows: Vec<(String, bool)> = Vec::new();
        for l in self.lines.iter().skip(MAIL_HEADER.len()) {
            rows.extend(justified_rows(font, &l.text, self.size, w as f32));
        }
        rows.truncate(MAIL_ROWS);
        if let [Some(top), Some(middle), Some(bottom)] = &self.frame {
            canvas.draw(top, MAIL_X, y - MAIL_TOP, 255);
            for i in 0..rows.len() {
                canvas.draw(middle, MAIL_X, y + (i as f32 * line) as i32, 255);
            }
            let end = y + (rows.len() as f32 * line) as i32;
            canvas.draw(bottom, MAIL_X, end, 255);
        } else {
            let h = MAIL_TOP + (rows.len() as f32 * line) as i32 + 18;
            canvas.fill_rect(MAIL_X, y - MAIL_TOP, 273, h as u32, Color::WHITE);
        }
        for (l, (fx, dy)) in self.lines.iter().zip(MAIL_HEADER) {
            let style = plain(MAIL_HEADER_SIZE, INK);
            font.draw_line(canvas, fx as f32, (y + dy) as f32, &l.text, style);
        }
        for (i, (row, justify)) in rows.iter().enumerate() {
            let top = y as f32 + i as f32 * line;
            let justify = justify.then_some(w as f32);
            draw_row(
                canvas,
                font,
                (x as f32, top),
                row,
                justify,
                plain(self.size, INK),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_length_counts_every_frame() {
        let sprite = || Sprite::from_rgb(1, 1, &[0, 0, 0]);
        let popup = Popup {
            frames: Arc::new(vec![sprite(), sprite(), sprite()]),
            at: (0, 0),
            start: 10,
            ticks: 4,
            restore: true,
        };
        assert_eq!(popup.length(), 12);
    }

    #[test]
    fn popups_play_once_on_the_background_or_over_their_frames() {
        // osboot alone is cut by a click and draws over its frames.
        assert!(POPUPS[0].4 && !POPUPS[0].5);
        assert!(POPUPS[1..].iter().all(|p| !p.4 && p.5));
        // Frame k: pixel k lit, so what a draw shows tells the frames.
        let frames: Vec<Sprite> = (0..3)
            .map(|k| {
                let mut rgba = vec![0u8; 3 * 4];
                rgba[k * 4..k * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
                Sprite::from_rgba(3, 1, rgba)
            })
            .collect();
        let lit = |restore: bool, now: u64| {
            let popup = Popup {
                frames: Arc::new(frames.clone()),
                at: (0, 0),
                start: 0,
                ticks: 2,
                restore,
            };
            let mut canvas = Canvas::new(3, 1);
            canvas.clear(Color::BLACK);
            popup.draw(&mut canvas, now);
            (0..3).map(|x| canvas.pixel(x, 0).r > 0).collect::<Vec<_>>()
        };
        assert_eq!(lit(true, 2), [false, true, false]);
        assert_eq!(lit(false, 2), [true, true, false]);
        // Once over, the last frame stays alone; it does not go round.
        assert_eq!(lit(false, 100), [false, false, true]);
        assert_eq!(lit(true, 6), [false, false, true]);
    }

    #[test]
    fn clock_characters_pick_their_pictures() {
        let pieces: Vec<_> = " 2:35AM".chars().map(clock_piece).collect();
        assert_eq!(
            pieces,
            [
                None,
                Some((2, 11)),
                Some((12, 11)),
                Some((3, 11)),
                Some((5, 11)),
                Some((10, 24)),
                None
            ]
        );
        assert_eq!(clock_piece('p'), Some((11, 24)));
    }

    /// Rows broken by the width are spread to it; the last row of each
    /// paragraph is not.
    #[test]
    fn wrapped_rows_are_justified() {
        let Ok(mut font) = vnr_core::FontChoice::Original.load(vnr_core::FontFamily::Gothic) else {
            eprintln!("no font, skipping");
            return;
        };
        let text = "ごめんなさい。ヘンな意味があった訳じゃなくて
でも";
        let rows = justified_rows(&mut font, text, 10.0, 60.0);
        assert!(rows.len() > 3);
        let flags: Vec<bool> = rows.iter().map(|r| r.1).collect();
        let last = flags.len() - 1;
        assert!(flags[..last - 1].iter().all(|&j| j));
        assert!(!flags[last - 1] && !flags[last]);
        assert_eq!(rows[last].0, "でも");

        // Spreading moves the row's end towards the width: a pixel more
        // per character than the row needs, whatever the font.
        let row = &rows[0].0;
        let n = row.chars().count() as f32;
        let width = font.measure(row, 10.0) + n;
        let right = |font: &mut Font, justify: Option<f32>| {
            let mut canvas = Canvas::new(80, 20);
            canvas.clear(Color::WHITE);
            draw_row(
                &mut canvas,
                font,
                (0.0, 0.0),
                row,
                justify,
                plain(10.0, INK),
            );
            let inked = |x: u32| (0..20).any(|y| canvas.pixel(x, y).r < 128);
            (0..80).rev().find(|&x| inked(x)).unwrap()
        };
        let left = width - font.measure(row, 10.0);
        let moved = (left * (n - 1.0) / n).floor() as u32;
        assert!(moved > 0);
        // Within a pixel: advances are not whole pixels.
        let spread = right(&mut font, Some(width)).abs_diff(right(&mut font, None) + moved);
        assert!(spread <= 1, "{spread}");
    }

    #[test]
    fn popup_table_matches_the_engine() {
        assert_eq!(POPUPS[0].0, "osboot");
        assert_eq!(POPUPS[18].0, "pass0111");
    }
}
