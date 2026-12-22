//! The staff room (`sys 7a`, `CategoryMenu`, `0x43db10`; pictures loaded
//! by `0x43e340` into the table at `0xe3083c`).
//!
//! `STAF.crgb` holds the room at rest. Ids 1 to 11, hit by the drawn
//! pixels of their pictures (`0x423910`): the seven categories
//! `STAF1M`–`STAF7M`, `STAFEX` (leave), the arrows `STAFOL` and `STAFOR`
//! and `STAFSY` (open the page). The pictures are each id's lit look,
//! drawn over the room; putting an id back copies its rectangle of the
//! room (`0x413a50`, saved before anything is drawn). The pages of a
//! category, 2, 1, 1, 3, 10, 2 and 7, are `STAF<n>M<page>`; `STAFPL<n>`
//! shows the page (from 1) and `STAFPR<n>` the count. The page of each
//! category (`0xe30a3c`) lasts as long as the game runs.
//!
//! The answer is `category × 100 + page`, or 0 to leave. It comes in
//! showing the category and page of the variable's value, with a
//! cross-fade (1, 0, 1). Nothing changes under the pointer. Up and Down
//! go round ids 1 to 8 with `SE082`; Left and Right are the arrows,
//! Escape leaves, Enter clicks. A category lights with `SE082`, and its
//! page shows; the category already lit, or `STAFSY`, opens the page with
//! `SE080`. An arrow lights for 300 ms and turns the page, round the
//! ends, with `SE082`. Leaving lights `STAFEX` for 500 ms, then `SE081`.

use vnr_adv2::assets::Assets;
use vnr_core::Canvas;

use super::{Cue, SCREEN, at, canvas_of, centre, crop, mark};
use crate::window::Piece;

/// Pages per category (from 1).
pub const PAGES: [i32; 8] = [0, 2, 1, 1, 3, 10, 2, 7];
/// The ids past the categories.
const LEAVE: usize = 8;
const LEFT: usize = 9;
const RIGHT: usize = 10;
const OPEN: usize = 11;
/// Table indices of the page number, the count and the first page.
const PAGE_NUMBER: usize = 12;
/// The count of a category is at this index plus the count.
const PAGE_COUNT: usize = 21;
const FIRST_PAGE: usize = 32;

/// Opening a page.
pub const SOUND_OPEN: &str = "SE080";
/// Leaving.
pub const SOUND_LEAVE: &str = "SE081";
/// Lighting a category, an arrow, the keys.
pub const SOUND_MOVE: &str = "SE082";
const ARROW_MS: u64 = 300;
const LEAVE_MS: u64 = 500;

/// The pictures in the order of the table (`0x43e340`), from index 1.
fn names() -> Vec<String> {
    let mut names: Vec<String> = (1..=7).map(|n| format!("STAF{n}M")).collect();
    names.extend(["STAFEX", "STAFOL", "STAFOR", "STAFSY"].map(String::from));
    names.extend((1..=10).map(|n| format!("STAFPL{n:02}")));
    names.extend((1..=10).map(|n| format!("STAFPR{n:02}")));
    for (category, &pages) in PAGES.iter().enumerate().skip(1) {
        names.extend((1..=pages).map(|page| format!("STAF{category}M{page:02}")));
    }
    names
}

#[derive(Clone)]
pub struct StaffMenu {
    /// The room at rest.
    room: Canvas,
    /// The screen as it is.
    canvas: Canvas,
    /// By table index; index 0 (the room) is `None`.
    pictures: Vec<Option<Piece>>,
    /// Id at each pixel, 0 for none.
    map: Vec<u8>,
    /// The lit category, 0 for none.
    selected: usize,
    /// The page of each category.
    pub pages: [i32; 8],
    /// The id under the pointer.
    pub hover: Option<usize>,
    /// The last id under the pointer (the keys move from it).
    last: usize,
    /// An id lit for a while: when it goes out.
    lit: Option<(usize, u64)>,
    now: u64,
}

impl StaffMenu {
    /// The room showing `current` (`category × 100 + page`), with the
    /// pages of each category as the game left them.
    pub fn new(assets: &mut Assets, current: i32, pages: [i32; 8]) -> Self {
        let room = canvas_of(assets.picture("STAF", &["crgb"]).as_ref());
        let mut pictures = vec![None];
        for name in names() {
            let picture = assets.picture(&name, &["char"]);
            pictures.push(picture.and_then(|p| Piece::cut(&p, (0, 0))));
        }
        let mut map = vec![0u8; SCREEN.0 * SCREEN.1];
        for (id, piece) in pictures.iter().enumerate().take(OPEN + 1) {
            if let Some(piece) = piece {
                mark(&mut map, piece, id as u8);
            }
        }
        let selected = (current / 100).clamp(0, 7) as usize;
        let mut menu = Self {
            canvas: room.clone(),
            room,
            pictures,
            map,
            selected,
            pages,
            hover: None,
            last: 0,
            lit: None,
            now: 0,
        };
        // As `CategoryMenu` draws it: the count and the page number of
        // the value, the page as the category left it.
        menu.light(PAGE_COUNT + PAGES[selected] as usize);
        menu.light(PAGE_NUMBER + (current % 100).max(0) as usize);
        if current != 0 {
            menu.light(menu.page_index());
            menu.put_back(selected);
            menu.light(selected);
        }
        menu
    }

    /// Whether a lit id still waits to go out.
    pub fn busy(&self) -> bool {
        self.lit.is_some()
    }

    /// The centre of id `id`'s picture.
    pub fn centre(&self, id: usize) -> Option<(i32, i32)> {
        self.pictures.get(id)?.as_ref().map(centre)
    }

    /// With `MouseMove`: the pointer on the lit category (or the first).
    pub fn pointer_to_selected(&mut self) -> Vec<Cue> {
        let id = self.selected.clamp(1, OPEN);
        self.hover = Some(id);
        self.last = id;
        Vec::new()
    }

    pub fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        self.hover = at(&self.map, x, y);
        if let Some(id) = self.hover {
            self.last = id;
        }
        Vec::new()
    }

    /// Up or Down: round the categories and the way out.
    pub fn step(&mut self, direction: i32) -> Vec<Cue> {
        let next = match (self.last, direction < 0) {
            (0 | 1, true) => LEAVE,
            (id, true) => id - 1,
            (0 | LEAVE, false) => 1,
            (id, false) => id + 1,
        };
        self.hover = Some(next);
        self.last = next;
        vec![Cue::Sound(SOUND_MOVE)]
    }

    /// Left or Right: the arrows.
    pub fn side(&mut self, direction: i32) -> Vec<Cue> {
        self.act(if direction < 0 { LEFT } else { RIGHT })
    }

    pub fn cancel(&mut self) -> Vec<Cue> {
        self.act(LEAVE)
    }

    pub fn pick(&mut self, at: Option<(i32, i32)>) -> Vec<Cue> {
        let id = match at {
            Some((x, y)) => super::at(&self.map, x, y),
            None => self.hover,
        };
        id.map_or_else(Vec::new, |id| self.act(id))
    }

    fn act(&mut self, id: usize) -> Vec<Cue> {
        match id {
            1..=7 if id == self.selected => self.open(),
            1..=7 => {
                if self.selected != 0 {
                    self.put_back(self.selected);
                }
                self.put_back(id);
                self.light(id);
                self.selected = id;
                self.show_page();
                vec![Cue::Sound(SOUND_MOVE), Cue::Redraw]
            }
            LEAVE => {
                self.light(LEAVE);
                self.lit = Some((LEAVE, self.now + LEAVE_MS));
                vec![Cue::Redraw]
            }
            LEFT | RIGHT if self.selected == 0 => Vec::new(),
            LEFT | RIGHT => {
                let count = PAGES[self.selected];
                let page = &mut self.pages[self.selected];
                *page = match id {
                    LEFT if *page == 0 => count - 1,
                    LEFT => *page - 1,
                    _ if *page == count - 1 => 0,
                    _ => *page + 1,
                };
                self.put_back(id);
                self.light(id);
                self.lit = Some((id, self.now + ARROW_MS));
                vec![Cue::Redraw]
            }
            OPEN => self.open(),
            _ => Vec::new(),
        }
    }

    fn open(&mut self) -> Vec<Cue> {
        let answer = self.pages[self.selected] + self.selected as i32 * 100;
        vec![Cue::Sound(SOUND_OPEN), Cue::Answer(answer)]
    }

    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        self.now = now;
        match self.lit {
            Some((id, until)) if now >= until => {
                self.lit = None;
                self.put_back(id);
                if id == LEAVE {
                    vec![Cue::Sound(SOUND_LEAVE), Cue::Redraw, Cue::Answer(0)]
                } else {
                    self.show_page();
                    vec![Cue::Sound(SOUND_MOVE), Cue::Redraw]
                }
            }
            _ => Vec::new(),
        }
    }

    /// The table index of the lit category's page.
    fn page_index(&self) -> usize {
        let before: i32 = PAGES[..self.selected].iter().sum();
        FIRST_PAGE + (before + self.pages[self.selected]) as usize
    }

    /// The count, the page number and the page of the lit category.
    fn show_page(&mut self) {
        let selected = self.selected;
        self.light(PAGE_COUNT + PAGES[selected] as usize);
        self.light(PAGE_NUMBER + self.pages[selected] as usize);
        self.light(self.page_index());
    }

    /// Draws the picture at table index `i`.
    fn light(&mut self, i: usize) {
        if let Some(Some(piece)) = self.pictures.get(i) {
            piece.draw_on(&mut self.canvas);
        }
    }

    /// Copies id `id`'s rectangle of the room back.
    fn put_back(&mut self, id: usize) {
        if let Some(Some(piece)) = self.pictures.get(id) {
            let (w, h) = (piece.sprite.width, piece.sprite.height);
            let patch = crop(&self.room, piece.x, piece.y, w, h);
            (self.canvas).copy_rgba(piece.x, piece.y, w, h, &patch.pixels);
        }
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        canvas.copy_rgba(
            0,
            0,
            self.canvas.width(),
            self.canvas.height(),
            self.canvas.rgba(),
        );
    }
}

impl std::fmt::Debug for StaffMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (f.debug_struct("StaffMenu"))
            .field("selected", &self.selected)
            .field("pages", &self.pages)
            .field("hover", &self.hover)
            .field("lit", &self.lit)
            .finish()
    }
}

impl PartialEq for StaffMenu {
    fn eq(&self, other: &Self) -> bool {
        (self.selected, self.pages, self.hover, self.lit)
            == (other.selected, other.pages, other.hover, other.lit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_every_picture_in_place() {
        let names = names();
        // Index = position + 1 (index 0 is the room).
        assert_eq!(names[LEAVE - 1], "STAFEX");
        assert_eq!(names[OPEN - 1], "STAFSY");
        assert_eq!(names[PAGE_NUMBER - 1], "STAFPL01");
        assert_eq!(names[PAGE_COUNT + 1 - 1], "STAFPR01");
        assert_eq!(names[FIRST_PAGE - 1], "STAF1M01");
        assert_eq!(names.last().unwrap(), "STAF7M07");
        // With the room, the 58 of `0xe3083c`–`0xe30a0c`.
        assert_eq!(names.len(), 57);
    }
}
