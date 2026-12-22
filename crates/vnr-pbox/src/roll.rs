//! The staff roll after the last chapter of the main story (`pm0926ga`;
//! `sys d3`, `0x431820` → `0x417410`): `sys d3 (seen, track)`.
//!
//! It is Pure Mail's roll ([`vnr_adv2::roll`]) with tables of its own:
//! music track `track` plays in a loop over
//!
//! 1. `END01_00`, then `END01_01`, each through a cross-fade;
//! 2. five times: a picture (`END01_02` … `END01_06`), then a page of the
//!    roll (`Roll_00` … `Roll_04`, 500 rows each) scrolling up through
//!    the window at 556, 70 (200 × 460), a pixel every 13 ms, then
//!    `END01_01` again;
//! 3. `END01_07` and `END01_08` through slow cross-fades, the music
//!    fading out with the last one.
//!
//! The engine waits for absolute times on a clock it restarts after the
//! first two pictures (the waits before that never wait), and its
//! cross-fades block for their whole length.
//!
//! The rows are drawn (`0x417bc0`) skipping the eight marker bytes in the
//! page and on the screen alike, so the text is 8 *bytes* right of the
//! window's edge: two pixels and two thirds.
//!
//! The first number is the script's "seen before" variable: when it is
//! on, the original leaves the roll with Enter from the second page on,
//! once the page ends. Here a click, Enter or Space leaves it at once, as
//! in Pure Mail.

use vnr_adv2::roll::{FADE_MS, SLOW_FADE_MS};
use vnr_core::Canvas;

/// Pages of the roll.
pub const PAGES: usize = 5;
/// Rows of every page (the table at `0x417410`'s start).
const PAGE_ROWS: usize = 500;
/// Bytes per row: eight whose first marks an empty row, 200 pixels.
const ROW: usize = 608;
const MARKER: usize = 8;
/// Where the page scrolls: x, y, width, height.
const WINDOW: (usize, usize, usize, usize) = (556, 70, 200, 460);
const MS_PER_PIXEL: u64 = 13;
/// The restarted clock's time when the first page's picture is due.
const FIRST_PICTURE_MS: u64 = 3000;
/// Pause before a page starts, and after it.
const PAUSE_MS: u64 = 1500;

/// The file of picture `n`.
pub fn picture_file(n: usize) -> String {
    format!("END01_{n:02}")
}

/// The file of page `n`.
pub fn page_file(n: usize) -> String {
    format!("Roll_{n:02}.ROL")
}

/// Every file of the roll.
pub fn files() -> impl Iterator<Item = String> {
    let pictures = (0..PAGES + 4).map(|n| format!("{}.crgb", picture_file(n)));
    pictures.chain((0..PAGES).map(page_file))
}

/// What happens at a point of the roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    /// Picture `n` comes in through a cross-fade (slow or not).
    Picture {
        n: usize,
        slow: bool,
    },
    /// Page `n` starts scrolling.
    Page(usize),
    /// The music starts fading out.
    FadeMusic,
    End,
}

/// The cues in order, with their time in milliseconds.
pub fn timeline() -> Vec<(u64, Cue)> {
    let picture = |n| Cue::Picture { n, slow: false };
    let mut cues = vec![(0, picture(0)), (FADE_MS, picture(1))];
    let base = 2 * FADE_MS;
    let mut clock = FIRST_PICTURE_MS;
    let mut shown = base;
    for page in 0..PAGES {
        cues.push((shown, picture(page + 2)));
        clock += PAUSE_MS;
        cues.push((base + clock, Cue::Page(page)));
        clock += (PAGE_ROWS + WINDOW.3) as u64 * MS_PER_PIXEL;
        let end = base + clock + 2;
        cues.push((end, picture(1)));
        clock += PAUSE_MS;
        shown = end + FADE_MS;
    }
    cues.extend(tail(shown));
    cues
}

/// The last cues, from `at` (also what leaving the roll jumps to).
fn tail(at: u64) -> [(u64, Cue); 4] {
    let picture = |n| Cue::Picture { n, slow: true };
    [
        (at, picture(PAGES + 2)),
        (at + SLOW_FADE_MS, picture(PAGES + 3)),
        (at + SLOW_FADE_MS, Cue::FadeMusic),
        (at + 2 * SLOW_FADE_MS, Cue::End),
    ]
}

/// A staff roll in progress.
pub struct Roll {
    /// Frame it started at.
    start: u64,
    /// Milliseconds since then, as of the last frame.
    now: u64,
    cues: Vec<(u64, Cue)>,
    next: usize,
    /// The player has seen it before, and may leave it.
    seen: bool,
    /// The page scrolling, top row first, and when it started.
    page: Option<(Vec<u8>, u64)>,
}

impl Roll {
    pub fn new(frame: u64, seen: bool) -> Self {
        Self {
            start: frame,
            now: 0,
            cues: timeline(),
            next: 0,
            seen,
            page: None,
        }
    }

    /// Moves on to frame `frame`; the cues now due. `leave` asks to go to
    /// the last pictures.
    pub fn tick(&mut self, frame: u64, leave: bool) -> Vec<Cue> {
        self.now = frame.saturating_sub(self.start) * 1000 / u64::from(vnr_core::FPS);
        let last = Cue::Picture {
            n: PAGES + 2,
            slow: true,
        };
        if leave && self.seen && self.cues[self.next..].iter().any(|c| c.1 == last) {
            self.cues.truncate(self.next);
            self.cues.extend(tail(self.now));
            self.page = None;
        }
        let due = (self.cues[self.next..].iter())
            .take_while(|c| c.0 <= self.now)
            .map(|c| c.1)
            .collect::<Vec<_>>();
        self.next += due.len();
        due
    }

    /// Starts scrolling a page, given its rows from the top.
    pub fn show_page(&mut self, rows: Vec<u8>) {
        self.page = Some((rows, self.now));
    }

    /// Draws the page over `canvas`, as far as it has scrolled.
    pub fn draw(&self, canvas: &mut Canvas) {
        let Some((rows, start)) = &self.page else {
            return;
        };
        let scrolled = (self.now.saturating_sub(*start) / MS_PER_PIXEL) as usize;
        draw_page(canvas, rows, scrolled);
    }
}

/// Subtracts a page scrolled `scrolled` pixels into the window.
fn draw_page(canvas: &mut Canvas, rows: &[u8], scrolled: usize) {
    let (x0, y0, width, height) = WINDOW;
    let stride = canvas.width() as usize * 4;
    let pixels = canvas.rgba_mut();
    for y in 0..height {
        // The page comes in at the bottom of the window.
        let Some(row) = (y + scrolled).checked_sub(height) else {
            continue;
        };
        let Some(row) = rows.chunks_exact(ROW).nth(row) else {
            break;
        };
        if row[0] != 0 {
            continue;
        }
        let line = &mut pixels[(y0 + y) * stride + x0 * 4..][..width * 4];
        // Bytes of the engine's B, G, R rows; what falls right of the
        // window is never copied to the screen.
        for (byte, &value) in row.iter().enumerate().take(width * 3).skip(MARKER) {
            let channel = &mut line[byte / 3 * 4 + 2 - byte % 3];
            *channel = channel.saturating_sub(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vnr_core::Color;

    #[test]
    fn the_timeline_follows_the_engine() {
        let cues = timeline();
        assert!(cues.windows(2).all(|w| w[0].0 <= w[1].0));
        let at = |cue| cues.iter().find(|c| c.1 == cue).unwrap().0;
        // The first page 4.5 s after the clock restarts; the next ones
        // 3 s after the page before ends.
        assert_eq!(at(Cue::Page(0)), 1920 + 4500);
        assert_eq!(at(Cue::Page(1)), 1920 + 4500 + 960 * 13 + 3000);
        let last_page_ends = at(Cue::Page(4)) + 960 * 13 + 2;
        assert_eq!(at(Cue::End), last_page_ends + FADE_MS + 2 * SLOW_FADE_MS);
        assert_eq!(files().count(), 14);
    }

    #[test]
    fn only_a_roll_seen_before_can_be_left() {
        let last = Cue::Picture { n: 7, slow: true };
        let mut roll = Roll::new(100, false);
        assert_eq!(roll.tick(100, true).len(), 1);
        assert!(!roll.tick(130, true).contains(&last));
        let mut roll = Roll::new(100, true);
        roll.tick(100, false);
        assert_eq!(roll.tick(130, true), [last]);
        // Leaving again does not start the end over.
        assert!(roll.tick(131, true).is_empty());
        let due = roll.tick(130 + 2 * 3840 * 60 / 1000 + 1, false);
        assert_eq!(due.last(), Some(&Cue::End));
    }

    #[test]
    fn pages_come_in_from_the_bottom() {
        // An empty row, then one of shade 100.
        let mut rows = vec![100; 2 * ROW];
        rows[ROW..ROW + MARKER].fill(0);
        let mut canvas = Canvas::new(800, 600);
        canvas.clear(Color::WHITE);
        draw_page(&mut canvas, &rows, 5);
        assert_eq!(canvas.pixel(600, 525), Color::WHITE);
        assert_eq!(canvas.pixel(600, 526), Color::rgb(155, 155, 155));
        assert_eq!(canvas.pixel(600, 527), Color::WHITE);
        // Eight bytes in: only the red of the third pixel.
        assert_eq!(canvas.pixel(557, 526), Color::WHITE);
        assert_eq!(canvas.pixel(558, 526), Color::rgb(155, 255, 255));
        assert_eq!(canvas.pixel(755, 526), Color::rgb(155, 155, 155));
        assert_eq!(canvas.pixel(756, 526), Color::WHITE);
    }
}
