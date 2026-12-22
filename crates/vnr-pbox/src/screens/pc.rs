//! The typing game's menus (`sys 96`, `PcMenu`, `0x42f0b0`) and the typing
//! lessons' boards (`sys 9f`, `PcSubmenu`, `0x42fe40`). Both load picture
//! set `set` (`LoadPcMenuImages`, `0x42f740`, into the table at
//! `0xd394a4`, 35 places a set; counts set by `0x42ef50`): its
//! backgrounds, then for each entry its look under the pointer, its look
//! at rest and a third picture.
//!
//! * Sets 0 and 6–10, the menus: background `pctitle2.crgb` (set 0) or
//!   `pctitle3.crgb`; entries `ti1sel1n`/`ti1sel0n`/`ti1sex0n` (set 0, four)
//!   or `ti2sel1c`/`ti2sel0c`/`ti2sex0c` with `c` 0–1, 9–a, b–d, 2–4, 5–8.
//! * Sets 1–5, the lessons: backgrounds `tut00` and `tut01` (set 1, eleven
//!   entries) or `tut05`–`tut08`; entries `tuselNN`/`tuselNNx`/`ptuselNN`
//!   with `NN` 00–10, 11–12, 13–15, 16–17, 18–19.
//!
//! `sys 96 first, set`: with both 0, the title comes first: `pctitle1.crgb`
//! through pattern wipe `0x215` (kind 2, speed 2), the line `pcclick0`
//! appearing every other 500 ms; any key or click goes on. The menu is the
//! background with each entry at rest, through a cross-fade (1, 0, 1). The
//! hit map is the pictures at rest (`0x423910`, the later winning); an
//! entry changing its look first puts back the rectangle of its third
//! picture from the bare background (`0x413a50`).
//!
//! `sys 9f current, set, page`: background `page` of the set (only set 1
//! has two), nothing drawn over it, through a cross-fade (1, 0, 1). The hit
//! map is the third pictures; an entry under the pointer is drawn with its
//! look under the pointer, and with its look at rest once the pointer
//! leaves. With `MouseMove` the pointer starts on entry `current` (the
//! first when 0).
//!
//! Both: entering an entry plays `SE048`; Up and Down go round from the
//! last entry under the pointer, with `SE048`; a click or Enter takes the
//! entry under the pointer with `SE046` (`SE047` for the first menu's
//! fourth entry, quit). Escape does nothing. The answer is the entry's
//! number from 1; the screen stays until the script draws.

use vnr_adv2::assets::Assets;
use vnr_core::Canvas;

use super::{Cue, FADE_IN, SCREEN, at, canvas_of, centre, crop, mark};
use crate::window::Piece;

/// Entering an entry, and the keys.
pub const SOUND_MOVE: &str = "SE048";
/// Picking an entry.
pub const SOUND_PICK: &str = "SE046";
/// Picking the first menu's quit.
pub const SOUND_QUIT: &str = "SE047";
/// The title comes in through pattern wipe `0x215`.
pub const TITLE_IN: (i32, i32, i32) = (2, 0x215, 2);
/// The title's line appears and goes every 500 ms.
const BLINK_MS: u64 = 500;
/// The first menu's quit.
const QUIT: usize = 4;

/// A picture set: backgrounds, the family of the entries' names and the
/// code of each entry.
type Set = (
    &'static [&'static str],
    &'static str,
    &'static [&'static str],
);

const SETS: [Set; 11] = [
    (&["pctitle2"], "ti1", &["0", "1", "2", "3"]),
    (
        &["tut00", "tut01"],
        "tu",
        &[
            "00", "01", "02", "03", "04", "05", "06", "07", "08", "09", "10",
        ],
    ),
    (&["tut05"], "tu", &["11", "12"]),
    (&["tut06"], "tu", &["13", "14", "15"]),
    (&["tut07"], "tu", &["16", "17"]),
    (&["tut08"], "tu", &["18", "19"]),
    (&["pctitle3"], "ti2", &["0", "1"]),
    (&["pctitle3"], "ti2", &["9", "a"]),
    (&["pctitle3"], "ti2", &["b", "c", "d"]),
    (&["pctitle3"], "ti2", &["2", "3", "4"]),
    (&["pctitle3"], "ti2", &["5", "6", "7", "8"]),
];

/// An entry's pictures: under the pointer, at rest, the third.
fn names(family: &str, code: &str) -> [String; 3] {
    if family == "tu" {
        [
            format!("tusel{code}"),
            format!("tusel{code}x"),
            format!("ptusel{code}"),
        ]
    } else {
        [
            format!("{family}sel1{code}"),
            format!("{family}sel0{code}"),
            format!("{family}sex0{code}"),
        ]
    }
}

#[derive(Clone)]
struct Entry {
    hover: Option<Piece>,
    normal: Option<Piece>,
    /// What is put back before the entry changes its look.
    under: Option<Piece>,
    /// Where the pointer goes for it.
    centre: Option<(i32, i32)>,
}

/// The title before the first menu.
#[derive(Clone)]
struct Title {
    picture: Canvas,
    line: Option<Piece>,
    shown: bool,
    /// When the line next appears or goes.
    next: Option<u64>,
}

#[derive(Clone)]
pub struct PcMenu {
    /// `sys 9f`'s boards rather than `sys 96`'s menus.
    lesson: bool,
    set: usize,
    title: Option<Title>,
    /// The screen as it is.
    canvas: Canvas,
    entries: Vec<Entry>,
    /// Index + 1 of the entry at each pixel, 0 for none.
    map: Vec<u8>,
    /// The entry under the pointer.
    pub hover: Option<usize>,
    /// The last entry under the pointer (the keys move from it).
    last: Option<usize>,
    /// The entry the pointer starts on.
    start: usize,
    /// With `MouseMove`, the pointer goes to `start` once the title went.
    pointer_later: bool,
}

impl PcMenu {
    /// `sys 96 first, set`.
    pub fn menu(assets: &mut Assets, first: i32, set: i32) -> Self {
        let mut menu = Self::build(assets, false, set, 0, 0);
        if first == 0 && set == 0 {
            menu.title = Some(Title {
                picture: canvas_of(assets.picture("pctitle1", &["crgb"]).as_ref()),
                line: Piece::load(assets, "pcclick0", None),
                shown: false,
                next: None,
            });
        }
        menu
    }

    /// `sys 9f current, set, page`.
    pub fn lesson(assets: &mut Assets, current: i32, set: i32, page: i32) -> Self {
        Self::build(assets, true, set, page, current)
    }

    fn build(assets: &mut Assets, lesson: bool, set: i32, page: i32, current: i32) -> Self {
        let set = usize::try_from(set).unwrap_or(0).min(SETS.len() - 1);
        let (backgrounds, family, codes) = SETS[set];
        let background = usize::try_from(page)
            .ok()
            .and_then(|i| backgrounds.get(i))
            .unwrap_or(&backgrounds[0]);
        let bare = canvas_of(assets.picture(background, &["crgb"]).as_ref());
        let mut canvas = bare.clone();
        let mut map = vec![0u8; SCREEN.0 * SCREEN.1];
        let mut entries = Vec::new();
        for (i, code) in codes.iter().enumerate() {
            let [hover, normal, third] = names(family, code).map(|n| Piece::load(assets, &n, None));
            // The menus hit and point by the pictures at rest, the boards
            // by the third ones.
            let target = if lesson { &third } else { &normal };
            if let Some(piece) = target {
                mark(&mut map, piece, i as u8 + 1);
            }
            let under = (!lesson)
                .then_some(third.as_ref())
                .flatten()
                .map(|t| Piece {
                    sprite: std::sync::Arc::new(crop(
                        &bare,
                        t.x,
                        t.y,
                        t.sprite.width,
                        t.sprite.height,
                    )),
                    x: t.x,
                    y: t.y,
                });
            if !lesson && let Some(normal) = &normal {
                normal.draw_on(&mut canvas);
            }
            entries.push(Entry {
                centre: target.as_ref().map(centre),
                hover,
                normal,
                under,
            });
        }
        let start = usize::try_from(current - 1)
            .unwrap_or(0)
            .min(codes.len() - 1);
        Self {
            lesson,
            set,
            title: None,
            canvas,
            entries,
            map,
            hover: None,
            last: None,
            start,
            pointer_later: false,
        }
    }

    /// The transition it comes in with.
    pub fn coming_in(&self) -> (i32, i32, i32) {
        if self.title.is_some() {
            TITLE_IN
        } else {
            FADE_IN
        }
    }

    /// Whether the title is up.
    pub fn at_title(&self) -> bool {
        self.title.is_some()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Where the pointer goes for entry `i`.
    pub fn centre(&self, i: usize) -> Option<(i32, i32)> {
        self.entries.get(i)?.centre
    }

    /// With `MouseMove`: the pointer on the starting entry, after the
    /// title if it is up.
    pub fn pointer_to_start(&mut self) -> Vec<Cue> {
        if self.title.is_some() {
            self.pointer_later = true;
            return Vec::new();
        }
        self.set_hover(Some(self.start))
    }

    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        if let Some(title) = &mut self.title {
            let next = *title.next.get_or_insert(now + BLINK_MS);
            if now < next {
                return Vec::new();
            }
            title.shown = !title.shown;
            title.next = Some(next + BLINK_MS);
            return vec![Cue::Redraw];
        }
        if std::mem::take(&mut self.pointer_later) {
            return self.set_hover(Some(self.start));
        }
        Vec::new()
    }

    /// Any key or click leaves the title for the menu.
    fn leave_title(&mut self) -> Option<Vec<Cue>> {
        self.title.take().map(|_| vec![Cue::Fade(FADE_IN)])
    }

    pub fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        if self.title.is_some() {
            return Vec::new();
        }
        self.set_hover(at(&self.map, x, y).map(|n| n - 1))
    }

    /// Up (`-1`) or Down (`1`).
    pub fn step(&mut self, direction: i32) -> Vec<Cue> {
        if let Some(cues) = self.leave_title() {
            return cues;
        }
        let count = self.entries.len();
        if direction == 0 || count == 0 {
            return Vec::new();
        }
        let next = match (self.last, direction < 0) {
            (None | Some(0), true) => count - 1,
            (Some(i), true) => i - 1,
            (Some(i), false) if i + 1 < count => i + 1,
            _ => 0,
        };
        // The keys sound even when the pointer stays on its entry.
        let mut cues = self.set_hover(Some(next));
        if !cues.contains(&Cue::Sound(SOUND_MOVE)) {
            cues.push(Cue::Sound(SOUND_MOVE));
        }
        cues
    }

    /// Left, Right or Escape: only the title takes them.
    pub fn other_key(&mut self) -> Vec<Cue> {
        self.leave_title().unwrap_or_default()
    }

    /// A click at `at`, or Enter (`None`) on the entry under the pointer.
    pub fn pick(&mut self, at_: Option<(i32, i32)>) -> Vec<Cue> {
        if let Some(cues) = self.leave_title() {
            return cues;
        }
        let picked = match at_ {
            Some((x, y)) => at(&self.map, x, y).map(|n| n - 1),
            None => self.hover,
        };
        let Some(i) = picked else {
            return Vec::new();
        };
        let quit = !self.lesson && self.set == 0 && i + 1 == QUIT;
        let sound = if quit { SOUND_QUIT } else { SOUND_PICK };
        vec![Cue::Sound(sound), Cue::Answer(i as i32 + 1)]
    }

    /// The pointer is on `hover`: the entry left goes back to rest, the
    /// one entered changes its look (`0x42f0b0`'s loop).
    fn set_hover(&mut self, hover: Option<usize>) -> Vec<Cue> {
        if hover == self.hover {
            return Vec::new();
        }
        if let Some(old) = self.hover {
            let entry = &self.entries[old];
            for piece in [&entry.under, &entry.normal].into_iter().flatten() {
                piece.draw_on(&mut self.canvas);
            }
        }
        self.hover = hover;
        let mut cues = vec![Cue::Redraw];
        if let Some(i) = hover {
            self.last = Some(i);
            let entry = &self.entries[i];
            for piece in [&entry.under, &entry.hover].into_iter().flatten() {
                piece.draw_on(&mut self.canvas);
            }
            cues.push(Cue::Sound(SOUND_MOVE));
        }
        cues
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        match &self.title {
            Some(title) => {
                let p = &title.picture;
                canvas.copy_rgba(0, 0, p.width(), p.height(), p.rgba());
                if title.shown
                    && let Some(line) = &title.line
                {
                    line.draw_on(canvas);
                }
            }
            None => {
                let c = &self.canvas;
                canvas.copy_rgba(0, 0, c.width(), c.height(), c.rgba());
            }
        }
    }
}

impl std::fmt::Debug for PcMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (f.debug_struct("PcMenu"))
            .field("lesson", &self.lesson)
            .field("set", &self.set)
            .field("title", &self.title.is_some())
            .field("entries", &self.entries.len())
            .field("hover", &self.hover)
            .finish()
    }
}

impl PartialEq for PcMenu {
    fn eq(&self, other: &Self) -> bool {
        (
            self.lesson,
            self.set,
            self.title.is_some(),
            self.hover,
            self.entries.len(),
        ) == (
            other.lesson,
            other.set,
            other.title.is_some(),
            other.hover,
            other.entries.len(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare(lesson: bool, set: usize, count: usize) -> PcMenu {
        let entry = Entry {
            hover: None,
            normal: None,
            under: None,
            centre: None,
        };
        PcMenu {
            lesson,
            set,
            title: None,
            canvas: Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32),
            entries: vec![entry; count],
            map: vec![0; SCREEN.0 * SCREEN.1],
            hover: None,
            last: None,
            start: 0,
            pointer_later: false,
        }
    }

    #[test]
    fn the_sets_have_the_engines_counts() {
        // `0x42ef50`: entries per set, pictures per set.
        let entries = [4, 11, 2, 3, 2, 2, 2, 2, 3, 3, 4];
        let pictures = [15, 35, 7, 10, 7, 7, 7, 7, 10, 10, 13];
        for (set, (b, _, codes)) in SETS.iter().enumerate() {
            assert_eq!(codes.len(), entries[set], "set {set}");
            // Set 0 also holds the title's two pictures.
            let title = if set == 0 { 2 } else { 0 };
            assert_eq!(
                b.len() + 3 * codes.len() + title,
                pictures[set],
                "set {set}"
            );
        }
        assert_eq!(
            names("ti2", "a"),
            ["ti2sel1a", "ti2sel0a", "ti2sex0a"].map(String::from)
        );
        assert_eq!(
            names("tu", "05"),
            ["tusel05", "tusel05x", "ptusel05"].map(String::from)
        );
    }

    #[test]
    fn the_keys_go_round_and_quit_sounds_its_own() {
        let mut m = bare(false, 0, 4);
        m.step(-1);
        assert_eq!(m.hover, Some(3));
        let cues = m.pick(None);
        assert_eq!(cues, [Cue::Sound(SOUND_QUIT), Cue::Answer(4)]);
        m.step(1);
        assert_eq!(m.hover, Some(0));
        assert_eq!(m.pick(None), [Cue::Sound(SOUND_PICK), Cue::Answer(1)]);
        // The lessons' fourth entry is no quit.
        let mut lesson = bare(true, 1, 11);
        lesson.step(1);
        lesson.step(1);
        lesson.step(1);
        lesson.step(1);
        assert_eq!(lesson.pick(None), [Cue::Sound(SOUND_PICK), Cue::Answer(4)]);
    }

    #[test]
    fn the_title_blinks_until_a_key() {
        let mut m = bare(false, 0, 4);
        m.title = Some(Title {
            picture: Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32),
            line: None,
            shown: false,
            next: None,
        });
        assert!(m.pointer_to_start().is_empty());
        assert_eq!(m.coming_in(), TITLE_IN);
        assert!(m.tick(1000).is_empty());
        assert_eq!(m.tick(1500), [Cue::Redraw]);
        assert!(m.title.as_ref().unwrap().shown);
        assert_eq!(m.tick(2000), [Cue::Redraw]);
        assert!(!m.title.as_ref().unwrap().shown);
        // The pointer does nothing; a click goes on, picking nothing.
        assert!(m.point(10, 10).is_empty());
        assert_eq!(m.pick(Some((10, 10))), [Cue::Fade(FADE_IN)]);
        assert!(!m.at_title());
        // Then the pointer goes to the first entry, which sounds.
        assert_eq!(m.tick(2100), [Cue::Redraw, Cue::Sound(SOUND_MOVE)]);
        assert_eq!(m.hover, Some(0));
    }
}
