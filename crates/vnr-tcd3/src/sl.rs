//! The save and load screens (`SaveLoad_Screen`, `0x40a5e0`): a notebook
//! in the colour of the book's bookmark (`SAVE_*`, `LOAD_*`), ten pages of
//! ten rows, and on the load screen an eleventh row for the quick save.
//!
//! A row is a line of digit pictures (`FUN_00407f20`): the number, then
//! for a used slot the season (`SHIORI_KAN_*`) and the date and time of
//! the save, `SHIORI_ANK_NO` for an empty one; the row last saved or
//! loaded uses the red digits (`*_R`). The row under the pointer is lit
//! (`SL_DATA_SEL`) and shows its thumbnail in the frame on the left
//! (`0x4083d0`). The arrows and the wheel turn the pages (`SL_PAGE_nn`),
//! a click asks first (`KAKUNIN_SAVE_BASE`, `KAKUNIN_LOAD_BASE`), a right
//! click closes.
//!
//! The slots are VNRevival's: the first page of the first book is the
//! interface's own ten slots, the quick row its quick slot, and the
//! others are kept beside them (see [`slot_index`]).

use std::sync::Arc;

use vnr_core::Canvas;
use vnr_core::Sprite;
use vnr_core::saves::QUICK;

use crate::assets::Assets;

/// A hit box: x, y, width, height.
type Rect = (i32, i32, u32, u32);

/// Pages, and rows on a page.
pub const PAGES: usize = 10;
pub const ROWS: usize = 10;
/// The quick save's row (load screen only).
pub const QUICK_ROW: usize = 10;

/// Where the notebook goes in the game; on the title it goes by the book
/// (its corner − (24, 46)).
pub const GAME_AT: (i32, i32) = (0x50, 0xb8);
pub const TITLE_OFFSET: (i32, i32) = (-24, -46);

/// The notebooks by bookmark (`0x4593dc`, `0x4593e8`).
const SAVE_BOOKS: [&str; 3] = [
    "GD\\SYS\\SAVE_WHITE",
    "GD\\SYS\\SAVE_BLUE",
    "GD\\SYS\\SAVE_RED",
];
const LOAD_BOOKS: [&str; 3] = [
    "GD\\SYS\\LOAD_WHITE",
    "GD\\SYS\\LOAD_BLUE",
    "GD\\SYS\\LOAD_RED",
];

/// The rows (`0x4593f8`), from the notebook's corner.
fn row_rect(row: usize) -> Rect {
    let y = if row == QUICK_ROW {
        194
    } else {
        30 + 16 * row as i32
    };
    (304, y, 192, 16)
}
/// The page number, the arrows (`0x459524`, `0x459554`) and the thumbnail.
const PAGE_AT: (i32, i32) = (499, 104);
const ARROWS: [(&str, Rect); 2] = [
    ("GD\\SYS\\SL_PREV", (521, 25, 27, 55)),
    ("GD\\SYS\\SL_NEXT", (521, 147, 27, 55)),
];
const THUMB_AT: (i32, i32) = (0x4e, 0x37);
pub const THUMB_SIZE: (u32, u32) = (160, 120);

/// The digit pictures (`0x4594a8`): 0–9, 100, quick, colon, slash, the
/// seasons 始め 春 夏 秋 冬 終わり, and "no data".
const ANK: [&str; 21] = [
    "GD\\SYS\\SHIORI_ANK_0",
    "GD\\SYS\\SHIORI_ANK_1",
    "GD\\SYS\\SHIORI_ANK_2",
    "GD\\SYS\\SHIORI_ANK_3",
    "GD\\SYS\\SHIORI_ANK_4",
    "GD\\SYS\\SHIORI_ANK_5",
    "GD\\SYS\\SHIORI_ANK_6",
    "GD\\SYS\\SHIORI_ANK_7",
    "GD\\SYS\\SHIORI_ANK_8",
    "GD\\SYS\\SHIORI_ANK_9",
    "GD\\SYS\\SHIORI_ANK_100",
    "GD\\SYS\\SL_QUICK",
    "GD\\SYS\\SHIORI_ANK_CORON",
    "GD\\SYS\\SHIORI_ANK_SLASH",
    "GD\\SYS\\SHIORI_KAN_HAJI",
    "GD\\SYS\\SHIORI_KAN_HARU",
    "GD\\SYS\\SHIORI_KAN_NATU",
    "GD\\SYS\\SHIORI_KAN_AKI",
    "GD\\SYS\\SHIORI_KAN_FUYU",
    "GD\\SYS\\SHIORI_KAN_OWARI",
    "GD\\SYS\\SHIORI_ANK_NO",
];
const QUICK_PIC: usize = 11;
const COLON: usize = 12;
const SLASH: usize = 13;
const SEASONS: usize = 14;
const NO_DATA: usize = 20;

/// The confirmations (`0x45955c`) and their buttons.
const CONFIRMS: [&str; 2] = ["GD\\SYS\\KAKUNIN_SAVE_BASE", "GD\\SYS\\KAKUNIN_LOAD_BASE"];
const CONFIRM_AT: (i32, i32) = (0x128, 0xf6);
const CONFIRM_BUTTONS: [(&str, (i32, i32), Rect); 2] = [
    ("GD\\SYS\\KAKUNIN_YES_ON", (313, 315), (313, 315, 82, 25)),
    ("GD\\SYS\\KAKUNIN_NO_ON", (407, 315), (405, 315, 82, 25)),
];

/// VNRevival's slot for `row` of `page` of `book`: the first page of the
/// first book is the interface's own slots 0–9, the quick row its quick
/// slot; the rest start at 110.
pub fn slot_index(book: usize, page: usize, row: usize) -> usize {
    if row == QUICK_ROW {
        QUICK
    } else if book == 0 && page == 0 {
        row
    } else {
        100 * (book + 1) + page * 10 + row
    }
}

/// What a used slot shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    /// Year, month, day, hour, minute.
    pub time: [u32; 5],
    /// The season, 1–6 (`0x52fbfc`).
    pub season: usize,
}

impl Slot {
    /// From VNRevival's `YYYY-MM-DD HH:MM`.
    pub fn new(saved_at: &str, season: usize) -> Self {
        let mut time = [0u32; 5];
        let numbers = saved_at
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok());
        for (t, n) in time.iter_mut().zip(numbers) {
            *t = n;
        }
        Self { time, season }
    }
}

fn contains((x, y, w, h): Rect, (px, py): (i32, i32)) -> bool {
    px >= x && py >= y && px < x + w as i32 && py < y + h as i32
}

/// What the player did this frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Input {
    pub pointer: Option<(i32, i32)>,
    pub click: bool,
    pub back: bool,
    /// −1 a page back, 1 on.
    pub turn: i32,
}

/// What the screen asks of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// Another page shows: read its slots ([`SaveLoad::set_slots`]).
    Turned,
    /// Save to, or load, this row of the page (confirmed).
    Save(usize),
    Load(usize),
    Close,
}

/// Under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Row(usize),
    Arrow(usize),
}

/// The screen, open.
pub struct SaveLoad {
    pub saving: bool,
    pub book: usize,
    /// The notebook's corner.
    pub origin: (i32, i32),
    /// The bookmark's colour, 0–2.
    pub mark: usize,
    pub page: usize,
    /// The row last saved or loaded, as page × 10 + row (100 the quick
    /// one).
    pub last: Option<usize>,
    /// Over the game, which shows darkened behind it.
    pub in_game: bool,
    hover: Option<Hit>,
    slots: Vec<Option<Slot>>,
    thumbnails: Vec<Option<Arc<Sprite>>>,
    /// The row asked about, and the confirmation's button under the
    /// pointer.
    confirm: Option<(usize, Option<usize>)>,
}

impl SaveLoad {
    pub fn new(
        saving: bool,
        book: usize,
        origin: (i32, i32),
        mark: usize,
        last: Option<usize>,
        in_game: bool,
    ) -> Self {
        let page = last.filter(|&l| l < 100).map_or(0, |l| l / 10);
        Self {
            saving,
            book,
            origin,
            mark: mark.min(2),
            page,
            last,
            in_game,
            hover: None,
            slots: vec![None; ROWS + 1],
            thumbnails: vec![None; ROWS + 1],
            confirm: None,
        }
    }

    /// Rows there are: the quick one only to load.
    fn rows(&self) -> usize {
        if self.saving { ROWS } else { ROWS + 1 }
    }

    /// What the page's rows hold.
    pub fn set_slots(&mut self, slots: Vec<Option<Slot>>, thumbnails: Vec<Option<Arc<Sprite>>>) {
        self.slots = slots;
        self.thumbnails = thumbnails;
        self.slots.resize(ROWS + 1, None);
        self.thumbnails.resize(ROWS + 1, None);
    }

    fn at(&self, (x, y): (i32, i32)) -> Option<Hit> {
        let p = (x - self.origin.0, y - self.origin.1);
        if let Some(row) = (0..self.rows()).find(|&r| contains(row_rect(r), p)) {
            return Some(Hit::Row(row));
        }
        ARROWS.iter().position(|a| contains(a.1, p)).map(Hit::Arrow)
    }

    fn turn(&mut self, by: i32) {
        self.page = (self.page as i32 + by).rem_euclid(PAGES as i32) as usize;
    }

    pub fn input(&mut self, input: Input) -> Vec<Reply> {
        let mut replies = Vec::new();
        if let Some((row, hover)) = &mut self.confirm {
            if let Some(p) = input.pointer {
                *hover = CONFIRM_BUTTONS.iter().position(|b| contains(b.2, p));
            }
            if input.back {
                self.confirm = None;
            } else if input.click {
                let row = *row;
                match *hover {
                    Some(0) => {
                        self.confirm = None;
                        replies.push(if self.saving {
                            Reply::Save(row)
                        } else {
                            Reply::Load(row)
                        });
                    }
                    Some(_) => self.confirm = None,
                    None => {}
                }
            }
            return replies;
        }
        if let Some(p) = input.pointer {
            self.hover = self.at(p);
        }
        if input.back {
            replies.push(Reply::Close);
            return replies;
        }
        let mut turn = input.turn;
        if input.click {
            match self.hover {
                Some(Hit::Arrow(a)) => turn = if a == 0 { -1 } else { 1 },
                // An empty slot does not load.
                Some(Hit::Row(row)) if self.saving || self.slots[row].is_some() => {
                    self.confirm = Some((row, None));
                }
                _ => {}
            }
        }
        if turn != 0 {
            self.turn(turn.signum());
            replies.push(Reply::Turned);
        }
        replies
    }

    /// The row last used, if it shows on this page.
    fn red_row(&self) -> Option<usize> {
        match self.last? {
            100 => Some(QUICK_ROW),
            l if l / 10 == self.page => Some(l % 10),
            _ => None,
        }
    }

    pub fn draw(&self, canvas: &mut Canvas, assets: &mut Assets) {
        let (ox, oy) = self.origin;
        let mut put = |canvas: &mut Canvas, name: &str, (x, y): (i32, i32)| {
            if let Some(sprite) = assets.picture(name) {
                canvas.draw(&sprite, ox + x, oy + y, 255);
            }
        };
        if self.in_game {
            // The game, darkened (`0x402ee0`, `0x80`).
            for p in canvas.rgba_mut().chunks_exact_mut(4) {
                for c in &mut p[..3] {
                    *c /= 2;
                }
            }
        }
        let books = if self.saving { SAVE_BOOKS } else { LOAD_BOOKS };
        put(canvas, books[self.mark], (0, 0));
        put(
            canvas,
            &format!("GD\\SYS\\SL_PAGE_{:02}", self.page + 1),
            PAGE_AT,
        );
        let hover = if self.confirm.is_some() {
            None
        } else {
            self.hover
        };
        let red = self.red_row();
        for row in 0..self.rows() {
            let (x, y, _, _) = row_rect(row);
            if hover == Some(Hit::Row(row)) {
                put(canvas, "GD\\SYS\\SL_DATA_SEL", (x, y));
            }
            let suffix = if red == Some(row) { "_R" } else { "" };
            let mut ank = |canvas: &mut Canvas, i: usize, dx: i32| {
                put(canvas, &format!("{}{suffix}", ANK[i]), (x + dx, y));
            };
            let n = row + 1 + self.page * 10;
            if row == QUICK_ROW {
                ank(canvas, QUICK_PIC, 0);
            } else if n == 100 {
                ank(canvas, 10, 0);
            } else {
                ank(canvas, n / 10, 0);
                ank(canvas, n % 10, 8);
            }
            ank(canvas, COLON, 16);
            let Some(slot) = &self.slots[row] else {
                ank(canvas, NO_DATA, 64);
                continue;
            };
            let [year, month, day, hour, minute] = slot.time.map(|t| t as usize);
            ank(canvas, SEASONS + slot.season.clamp(1, 6) - 1, 24);
            ank(canvas, SLASH, 40);
            ank(canvas, year / 1000 % 10, 48);
            ank(canvas, year / 100 % 10, 56);
            ank(canvas, year / 10 % 10, 64);
            ank(canvas, year % 10, 72);
            ank(canvas, SLASH, 80);
            ank(canvas, month / 10 % 10, 88);
            ank(canvas, month % 10, 96);
            ank(canvas, SLASH, 104);
            ank(canvas, day / 10 % 10, 112);
            ank(canvas, day % 10, 120);
            ank(canvas, SLASH, 128);
            ank(canvas, hour / 10 % 10, 136);
            ank(canvas, hour % 10, 144);
            ank(canvas, COLON, 152);
            ank(canvas, minute / 10 % 10, 160);
            ank(canvas, minute % 10, 168);
        }
        match hover {
            Some(Hit::Arrow(a)) => put(canvas, ARROWS[a].0, (ARROWS[a].1.0, ARROWS[a].1.1)),
            Some(Hit::Row(row)) => {
                if let Some(thumb) = &self.thumbnails[row] {
                    canvas.draw(thumb, ox + THUMB_AT.0, oy + THUMB_AT.1, 255);
                }
            }
            None => {}
        }
        if let Some((_, hover)) = self.confirm {
            let mut put = |name: &str, (x, y): (i32, i32)| {
                if let Some(sprite) = assets.picture(name) {
                    canvas.draw(&sprite, x, y, 255);
                }
            };
            put(CONFIRMS[usize::from(!self.saving)], CONFIRM_AT);
            if let Some(b) = hover {
                put(CONFIRM_BUTTONS[b].0, CONFIRM_BUTTONS[b].1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(sl: &mut SaveLoad, (x, y): (i32, i32)) -> Vec<Reply> {
        let p = (x + 3, y + 3);
        sl.input(Input {
            pointer: Some(p),
            ..Input::default()
        });
        sl.input(Input {
            pointer: Some(p),
            click: true,
            ..Input::default()
        })
    }

    fn row_at(sl: &SaveLoad, row: usize) -> (i32, i32) {
        let (x, y, _, _) = row_rect(row);
        (sl.origin.0 + x, sl.origin.1 + y)
    }

    #[test]
    fn slots_do_not_meet() {
        let mut seen = std::collections::HashSet::new();
        for book in 0..3 {
            for page in 0..PAGES {
                for row in 0..ROWS {
                    assert!(seen.insert(slot_index(book, page, row)));
                }
            }
        }
        assert!(!seen.contains(&QUICK));
        assert_eq!(slot_index(0, 0, 3), 3);
        assert_eq!(slot_index(2, 0, QUICK_ROW), QUICK);
    }

    #[test]
    fn a_slot_reads_its_time() {
        let slot = Slot::new("2026-12-08 09:05", 3);
        assert_eq!(slot.time, [2026, 12, 8, 9, 5]);
    }

    #[test]
    fn saving_asks_first_and_loading_skips_empty_rows() {
        let mut sl = SaveLoad::new(true, 1, GAME_AT, 1, Some(23), true);
        assert_eq!(sl.page, 2);
        let at = row_at(&sl, 4);
        assert!(click(&mut sl, at).is_empty());
        assert!(sl.confirm.is_some());
        let yes = CONFIRM_BUTTONS[0].2;
        assert_eq!(click(&mut sl, (yes.0, yes.1)), vec![Reply::Save(4)]);
        // No quick row to save to.
        let at = row_at(&sl, QUICK_ROW);
        assert!(click(&mut sl, at).is_empty());
        assert!(sl.confirm.is_none());
        // The arrows turn the pages round.
        let (_, (x, y, _, _)) = ARROWS[0];
        let arrow = (sl.origin.0 + x, sl.origin.1 + y);
        click(&mut sl, arrow);
        click(&mut sl, arrow);
        click(&mut sl, arrow);
        assert_eq!(sl.page, 9);

        let mut sl = SaveLoad::new(false, 0, GAME_AT, 0, None, false);
        let at = row_at(&sl, 0);
        assert!(click(&mut sl, at).is_empty());
        assert!(sl.confirm.is_none(), "an empty slot");
        let mut slots = vec![None; ROWS + 1];
        slots[QUICK_ROW] = Some(Slot::new("2026-01-02 03:04", 1));
        sl.set_slots(slots, Vec::new());
        let at = row_at(&sl, QUICK_ROW);
        click(&mut sl, at);
        assert_eq!(click(&mut sl, (yes.0, yes.1)), vec![Reply::Load(QUICK_ROW)]);
        assert_eq!(
            sl.input(Input {
                back: true,
                ..Input::default()
            }),
            vec![Reply::Close]
        );
    }
}
