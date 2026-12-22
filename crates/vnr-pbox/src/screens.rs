//! The game's own menus drawn with its pictures, as `pleasure.exe` builds
//! them.
//!
//! * **Start menu** (`sys 7b` with the variable at 0, `StartMenu`,
//!   `0x42a730`; pictures loaded by `0x42ad30`): `TITLB.crgb` with
//!   `HAKAT00`, `MAYOT02` and `TP10`, and eight entries, `TP01A` to
//!   `TP08A` (`TP01B` to `TP08B` under the pointer): 1 to 4 down the
//!   right, 5 to 8 down the left. Entry 4 (the after-story) is there only
//!   with flag `0x118`; otherwise `TP09B` takes its place and the menu has
//!   seven entries. Under the pointer an entry also fills the big screen
//!   (the bounds of `TITLB.char`) with its picture, `TP01C` to `TP07C`
//!   (8 has `TITLB.char`), under the two hosts; leaving the entries puts
//!   `TITLB.char` back. The menu comes in with a cross-fade (`0x413c00`
//!   kind 1, mode 0, speed 1).
//! * **Greeting menu** (`sys 7b` with the variable not 0, `0x42aef0`;
//!   pictures loaded by `0x42b1f0`): `TP11A` (1) and `TP12A` (2) over the
//!   screen as it is, `TP11B` and `TP12B` under the pointer.
//!
//! Both: the hit map is the pictures' drawn pixels (`0x423910`, the later
//! entry winning); entering an entry plays `SE005`. Up (or the wheel up)
//! and Down move the pointer to the entry before or after the last one
//! under it, round the ends, with `SE005`; a click or Enter takes the
//! entry under the pointer, with `SE003` (`SE004` for the start menu's
//! quit). With the INI's `MouseMove` the pointer starts on the first
//! entry. Picking leaves the menu on the screen until the script draws
//! again.

use std::sync::Arc;

use vnr_adv2::assets::Assets;
use vnr_core::{Canvas, Sprite};

use crate::window::Piece;

/// The screen's size.
const SCREEN: (usize, usize) = (800, 600);

/// Entering an entry, and the keys.
pub const SOUND_MOVE: &str = "SE005";
/// Picking an entry.
pub const SOUND_PICK: &str = "SE003";
/// Picking the start menu's quit.
pub const SOUND_QUIT: &str = "SE004";

/// The start menu's quit.
const QUIT: i32 = 8;
/// The flag that opens the start menu's after-story entry.
pub const AFTER_STORY_FLAG: u16 = 0x118;
/// The start menu's entry that needs [`AFTER_STORY_FLAG`].
const AFTER_STORY: i32 = 4;

/// The transition the start menu comes in with (kind, mode, speed).
pub const START_TRANSITION: (i32, i32, i32) = (1, 0, 1);

/// One entry of a menu.
#[derive(Clone)]
struct Entry {
    value: i32,
    normal: Option<Piece>,
    hover: Option<Piece>,
    /// Index into [`PictureMenu::previews`].
    preview: Option<usize>,
}

/// The big screen of the start menu: its place and the picture of each
/// entry there.
#[derive(Clone)]
struct Previews {
    x: i32,
    y: i32,
    pictures: Vec<Arc<Sprite>>,
    /// The one shown with no entry under the pointer.
    rest: usize,
}

/// A menu of pictures.
#[derive(Clone)]
pub struct PictureMenu {
    /// The whole screen at rest (the start menu); without it the entries
    /// are drawn over the game's picture.
    base: Option<Canvas>,
    entries: Vec<Entry>,
    /// Index + 1 of the entry at each pixel, 0 for none.
    map: Vec<u8>,
    previews: Option<Previews>,
    /// The entry under the pointer.
    pub hover: Option<usize>,
    /// The last entry under the pointer (the keys move from it).
    last: Option<usize>,
    /// The picture on the big screen, once an entry changed it.
    preview: Option<usize>,
    /// Whether this is the start menu (its quit has its own sound).
    start: bool,
}

impl PictureMenu {
    /// The start menu; `after_story` opens entry 4.
    pub fn start_menu(assets: &mut Assets, after_story: bool) -> Self {
        let mut char = |name: &str| assets.picture(name, &["char"]);
        let hosts = [char("HAKAT00"), char("MAYOT02")];
        let stage = char("TP10");
        let locked = char("TP09B");
        let screen = char("TITLB");
        let shows: Vec<_> = (1..=7).map(|n| char(&format!("TP{n:02}C"))).collect();
        let mut entries = Vec::new();
        for value in 1..=8 {
            if value == AFTER_STORY && !after_story {
                continue;
            }
            entries.push(Entry {
                value,
                normal: char(&format!("TP{value:02}A")).and_then(|p| Piece::cut(&p, (0, 0))),
                hover: char(&format!("TP{value:02}B")).and_then(|p| Piece::cut(&p, (0, 0))),
                preview: Some(value as usize - 1),
            });
        }
        let background = assets.picture("TITLB", &["crgb"]);

        let mut base = Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32);
        if let Some(background) = &background {
            base.draw(background, 0, 0, 255);
        }
        // `0x413a50` keeps each entry's picture on the big screen as it
        // looks under the hosts.
        let previews = screen
            .as_ref()
            .and_then(|s| Piece::cut(s, (0, 0)))
            .map(|area| {
                let (w, h) = (area.sprite.width, area.sprite.height);
                let picture = |show: Option<&Arc<Sprite>>| {
                    let mut c = Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32);
                    if let Some(background) = &background {
                        c.draw(background, 0, 0, 255);
                    }
                    for layer in show.into_iter().chain(hosts.iter().flatten()) {
                        c.draw(layer, 0, 0, 255);
                    }
                    Arc::new(crop(&c, area.x, area.y, w, h))
                };
                let mut pictures: Vec<_> = shows.iter().map(|s| picture(s.as_ref())).collect();
                pictures.push(picture(screen.as_ref()));
                Previews {
                    x: area.x,
                    y: area.y,
                    rest: pictures.len() - 1,
                    pictures,
                }
            });
        for layer in hosts.iter().chain([&stage]).flatten() {
            base.draw(layer, 0, 0, 255);
        }
        if !after_story && let Some(locked) = &locked {
            base.draw(locked, 0, 0, 255);
        }
        for entry in &entries {
            if let Some(normal) = &entry.normal {
                normal.draw_on(&mut base);
            }
        }
        Self::new(Some(base), entries, previews, true)
    }

    /// The two entries after the greeting.
    pub fn greeting(assets: &mut Assets) -> Self {
        let mut piece = |name: &str| Piece::load(assets, name, None);
        let entries = (1..=2)
            .map(|value| Entry {
                value,
                normal: piece(&format!("TP{:02}A", 10 + value)),
                hover: piece(&format!("TP{:02}B", 10 + value)),
                preview: None,
            })
            .collect();
        Self::new(None, entries, None, false)
    }

    fn new(
        base: Option<Canvas>,
        entries: Vec<Entry>,
        previews: Option<Previews>,
        start: bool,
    ) -> Self {
        let mut map = vec![0u8; SCREEN.0 * SCREEN.1];
        for (i, entry) in entries.iter().enumerate() {
            if let Some(piece) = &entry.normal {
                mark(&mut map, piece, i as u8 + 1);
            }
        }
        Self {
            base,
            entries,
            map,
            previews,
            hover: None,
            last: None,
            preview: None,
            start,
        }
    }

    /// Whether this is the start menu.
    pub fn is_start_menu(&self) -> bool {
        self.start
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The value of entry `i`.
    pub fn value(&self, i: usize) -> i32 {
        self.entries[i].value
    }

    /// The centre of entry `i`'s picture, where the original puts the
    /// pointer (`0x427830` with the rectangle of `0x423ad0`).
    pub fn centre(&self, i: usize) -> Option<(i32, i32)> {
        let piece = self.entries.get(i)?.normal.as_ref()?;
        let (w, h) = (piece.sprite.width as i32, piece.sprite.height as i32);
        Some((piece.x + w / 2, piece.y + h / 2))
    }

    /// The entry at `(x, y)`.
    pub fn at(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x >= SCREEN.0 as i32 || y >= SCREEN.1 as i32 {
            return None;
        }
        match self.map[y as usize * SCREEN.0 + x as usize] {
            0 => None,
            n => Some(usize::from(n) - 1),
        }
    }

    /// The pointer is at `(x, y)`; whether the entry under it changed to
    /// another entry (which sounds).
    pub fn point(&mut self, x: i32, y: i32) -> bool {
        self.set_hover(self.at(x, y))
    }

    /// Up (`-1`) or Down (`1`): the entry before or after the last one
    /// under the pointer, round the ends.
    pub fn step(&mut self, direction: i32) {
        let count = self.entries.len();
        if direction == 0 || count == 0 {
            return;
        }
        let next = match (self.last, direction < 0) {
            (None, true) | (Some(0), true) => count - 1,
            (Some(i), true) => i - 1,
            (Some(i), false) if i + 1 < count => i + 1,
            _ => 0,
        };
        self.set_hover(Some(next));
    }

    fn set_hover(&mut self, hover: Option<usize>) -> bool {
        if hover == self.hover {
            return false;
        }
        self.hover = hover;
        if let Some(i) = hover {
            self.last = Some(i);
        }
        if let Some(previews) = &self.previews {
            self.preview = Some(match hover {
                Some(i) => self.entries[i].preview.unwrap_or(previews.rest),
                None => previews.rest,
            });
        }
        hover.is_some()
    }

    /// The sound of picking entry `i`.
    pub fn pick_sound(&self, i: usize) -> &'static str {
        if self.start && self.entries[i].value == QUIT {
            SOUND_QUIT
        } else {
            SOUND_PICK
        }
    }

    /// Draws the menu over the game's picture.
    pub fn draw(&self, canvas: &mut Canvas) {
        match &self.base {
            Some(base) => canvas.copy_rgba(0, 0, base.width(), base.height(), base.rgba()),
            None => {
                for entry in &self.entries {
                    if let Some(normal) = &entry.normal {
                        normal.draw_on(canvas);
                    }
                }
            }
        }
        if let (Some(previews), Some(i)) = (&self.previews, self.preview)
            && let Some(picture) = previews.pictures.get(i)
        {
            canvas.draw(picture, previews.x, previews.y, 255);
        }
        if let Some(i) = self.hover
            && let Some(hover) = &self.entries[i].hover
        {
            hover.draw_on(canvas);
        }
    }
}

impl std::fmt::Debug for PictureMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let values: Vec<i32> = self.entries.iter().map(|e| e.value).collect();
        (f.debug_struct("PictureMenu"))
            .field("values", &values)
            .field("hover", &self.hover)
            .field("preview", &self.preview)
            .finish()
    }
}

/// Two menus are the same when they offer the same entries and show the
/// same.
impl PartialEq for PictureMenu {
    fn eq(&self, other: &Self) -> bool {
        let values = |m: &Self| m.entries.iter().map(|e| e.value).collect::<Vec<_>>();
        self.start == other.start
            && self.hover == other.hover
            && self.preview == other.preview
            && values(self) == values(other)
    }
}

/// Marks the drawn pixels of `piece` in `map` with `id`.
fn mark(map: &mut [u8], piece: &Piece, id: u8) {
    let s = &piece.sprite;
    for (i, px) in s.pixels.chunks_exact(4).enumerate() {
        if px[3] == 0 {
            continue;
        }
        let x = piece.x + (i % s.width as usize) as i32;
        let y = piece.y + (i / s.width as usize) as i32;
        if (0..SCREEN.0 as i32).contains(&x) && (0..SCREEN.1 as i32).contains(&y) {
            map[y as usize * SCREEN.0 + x as usize] = id;
        }
    }
}

/// A rectangle of `canvas`, opaque.
fn crop(canvas: &Canvas, x: i32, y: i32, w: u32, h: u32) -> Sprite {
    let stride = canvas.width() as usize * 4;
    let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
    for row in 0..h as usize {
        let start = (y as usize + row) * stride + x as usize * 4;
        pixels.extend_from_slice(&canvas.rgba()[start..start + w as usize * 4]);
    }
    for px in pixels.chunks_exact_mut(4) {
        px[3] = 255;
    }
    Sprite::from_rgba(w, h, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(values: &[i32]) -> PictureMenu {
        let entries = values
            .iter()
            .map(|&value| Entry {
                value,
                normal: None,
                hover: None,
                preview: None,
            })
            .collect();
        PictureMenu::new(None, entries, None, true)
    }

    #[test]
    fn keys_go_round_from_the_last_entry() {
        let mut m = menu(&[1, 2, 3, 5, 6, 7, 8]);
        // Up with no entry before goes to the end, Down to the start.
        m.step(-1);
        assert_eq!(m.hover, Some(6));
        m.step(1);
        assert_eq!(m.hover, Some(0));
        m.step(-1);
        assert_eq!(m.hover, Some(6));
        // The pointer leaving keeps the last entry for the keys.
        m.point(-1, -1);
        assert_eq!(m.hover, None);
        m.step(-1);
        assert_eq!(m.hover, Some(5));
        assert_eq!(m.value(3), 5);
    }

    #[test]
    fn quit_has_its_own_sound() {
        let m = menu(&[1, 8]);
        assert_eq!(m.pick_sound(0), SOUND_PICK);
        assert_eq!(m.pick_sound(1), SOUND_QUIT);
    }
}
