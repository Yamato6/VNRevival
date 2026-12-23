//! The typing game's screens around its rounds.
//!
//! * **Pictures** (`0x40a1b0`, loaded at start into the table `0x93bcbc`):
//!   [`PICTURES`], by index.
//! * **Gauge** (`sys 93`, `DrawTypingGauge` `0x40b820`): value 0–51 draws
//!   picture 43 + value (0 and 51 are the empty `pclife`, 1–50
//!   `pclife00`–`pclife49`) straight on the screen, not into the scene
//!   being built, at (24, 18), with flag 1 at (727, 18), with flag 2 at
//!   both. The script draws 51, waits 60 ms, then the new value.
//! * **VS** (`sys 94`, `TypingVersus` `0x40b450`): the two players'
//!   pictures `1p<left>` and `2p<right>` slide in from the sides over the
//!   screen as it is, 16 pixels every 60 ms for 25 steps; then both stand
//!   still for a second, the left name `1n<left>` comes for a second, the
//!   right name `2n<right>` for a second more. Input waits. `sys 95` draws
//!   the same four pictures into the scene being built
//!   ([`crate::stage::Scene::versus`]). Pictures the packs lack are not
//!   drawn.
//! * **Continue** (`sys 78`, `TypingContinue` `0x40fb30`): over the screen
//!   darkened to a quarter (`0x4120e0`), `cont`, `no00`, `yes00`, the count
//!   `count9` and, unless the continues are free (10), `rest` and the
//!   number left `res0n`, at once. Each second the count goes down to
//!   `count1`; a second later the answer is 2 (no). YES (1) and NO (2) are
//!   hit by the drawn pixels of `yes00x` and `no00x`; under the pointer
//!   they light (`yes10`, `no10`). Redrawing the buttons first puts back
//!   the darkened screen in the rectangles of `yes00b` and `no00b`, the
//!   count in that of `countb`. Up and Right go to the entry before, Down
//!   and Left to the one after, round, the pointer moving to its centre;
//!   Enter picks the entry under the pointer; Escape does nothing; no
//!   sounds. With `MouseMove` the pointer starts on YES. The answer is 1
//!   yes, 2 no; the screen then shows what it showed before.
//! * **Options** (`sys 9a`): [`super::typing_options`].

use vnr_adv2::assets::Assets;
use vnr_core::Canvas;

use super::typing_options::{self, Options};
use super::{Cue, FADE_IN, SCREEN, at, centre, mark};
use crate::game::MinigameOptions;
use crate::window::Piece;

/// The typing game's pictures (`0x40a1b0`), by their index in the table;
/// all `.char` but 97 and 98 (`.crgb`).
pub const PICTURES: [&str; 155] = [
    "pcwin00a", "pcwin00", "pctime", "pctime00", "pctime01", "pctime02", "pctime03", "pctime04",
    "pctime05", "pctime06", "pctime07", "pctime08", "pctime09", "pctime10", "pctime11", "pctime12",
    "pctime13", "pctime14", "pctime15", "pctime16", "pctime17", "pctime18", "pctime19", "pctime20",
    "pctime21", "pctime22", "pctime23", "pctime24", "pctime25", "pctime26", "pctime27", "pctime28",
    "pctime29", "pctime30", "pctime31", "pctime32", "pctime33", "pctime34", "pctime35", "pctime36",
    "pctime37", "pctime38", "pctime39", "pclife", "pclife00", "pclife01", "pclife02", "pclife03",
    "pclife04", "pclife05", "pclife06", "pclife07", "pclife08", "pclife09", "pclife10", "pclife11",
    "pclife12", "pclife13", "pclife14", "pclife15", "pclife16", "pclife17", "pclife18", "pclife19",
    "pclife20", "pclife21", "pclife22", "pclife23", "pclife24", "pclife25", "pclife26", "pclife27",
    "pclife28", "pclife29", "pclife30", "pclife31", "pclife32", "pclife33", "pclife34", "pclife35",
    "pclife36", "pclife37", "pclife38", "pclife39", "pclife40", "pclife41", "pclife42", "pclife43",
    "pclife44", "pclife45", "pclife46", "pclife47", "pclife48", "pclife49", "pclife", "pcwin01a",
    "pcwin01", "pmt00", "pmt01", "pcpoint", "1w00", "1w01", "1w02", "2w00", "2w01", "2w02", "2w03",
    "2w04", "2w05", "2w06", "2w07", "2w08", "2w09", "2w10", "2w11", "type00", "type01", "cont",
    "gameover", "no00", "no10", "res00", "res01", "res02", "res03", "res04", "res05", "res06",
    "res07", "rest", "yes00", "yes10", "count1", "count2", "count3", "count4", "count5", "count6",
    "count7", "count8", "count9", "no00x", "no10x", "yes00x", "yes10x", "yes00b", "no00b",
    "countb", "resb", "1w00", "1w01", "1w02", "1w03", "stmy06", "stmy07",
];

/// The gauge's first picture: value `v` draws `PICTURES[GAUGE + v]`.
const GAUGE: usize = 43;
/// Its highest value (the empty frame again).
pub const GAUGE_MAX: i32 = 51;
/// Where the left gauge is drawn; the right one is at [`GAUGE_RIGHT_X`].
pub const GAUGE_LEFT: (i32, i32) = (0x18, 0x12);
pub const GAUGE_RIGHT_X: i32 = 0x18 + 0x2bf;

/// The picture of gauge value `value`, if it draws one.
pub fn gauge_picture(value: i32) -> Option<&'static str> {
    let value = usize::try_from(value)
        .ok()
        .filter(|&v| v <= GAUGE_MAX as usize)?;
    Some(PICTURES[GAUGE + value])
}

/// The x of each gauge `flags` draws (flag 2 both, else flag 1 the right).
pub fn gauge_places(flags: i32) -> Vec<i32> {
    if flags & 2 != 0 {
        vec![GAUGE_LEFT.0, GAUGE_RIGHT_X]
    } else if flags & 1 != 0 {
        vec![GAUGE_RIGHT_X]
    } else {
        vec![GAUGE_LEFT.0]
    }
}

/// The VS pictures of players `left` and `right`: their pictures, then
/// their names. A side of 2 has another picture when the character
/// switch 3 (`0x15697ca`) is on.
pub fn versus_pictures(left: i32, right: i32, switch: bool) -> [String; 4] {
    let alt = |n: i32| if n == 2 && switch { "h" } else { "" };
    [
        format!("1p{left:02}{}", alt(left)),
        format!("2p{right:02}{}", alt(right)),
        format!("1n{left:02}"),
        format!("2n{right:02}"),
    ]
}

/// Loads the four VS pictures (`None` for those the packs lack).
pub(crate) fn load_versus(assets: &mut Assets, names: &[String; 4]) -> [Option<Piece>; 4] {
    names.clone().map(|name| Piece::load(assets, &name, None))
}

/// Draws `piece` moved by `dx`.
fn draw_moved(canvas: &mut Canvas, piece: &Piece, dx: i32) {
    canvas.draw(&piece.sprite, piece.x + dx, piece.y, 255);
}

/// How far the players slide each step, and how many steps.
const SLIDE: i32 = 16;
const SLIDE_STEPS: usize = 25;
/// A step of the slide, and each of the three still showings after it.
const SLIDE_MS: u64 = 60;
const STILL_MS: u64 = 1000;
/// Steps after the slide: both still, the left name, the right name.
const LAST_STEP: usize = SLIDE_STEPS + 2;

/// `sys 94`.
#[derive(Clone)]
pub struct Versus {
    pieces: [Option<Piece>; 4],
    /// Steps 0–24 slide; 25 both still, 26 the left name, 27 the right.
    pub step: usize,
    next: Option<u64>,
}

impl Versus {
    pub fn new(assets: &mut Assets, names: &[String; 4]) -> Self {
        Self {
            pieces: load_versus(assets, names),
            step: 0,
            next: None,
        }
    }

    fn tick(&mut self, now: u64) -> Vec<Cue> {
        let wait = |step: usize| {
            if step < SLIDE_STEPS {
                SLIDE_MS
            } else {
                STILL_MS
            }
        };
        let next = *self.next.get_or_insert(now + wait(self.step));
        if now < next {
            return Vec::new();
        }
        if self.step == LAST_STEP {
            return vec![Cue::Answer(0)];
        }
        self.step += 1;
        self.next = Some(next + wait(self.step));
        vec![Cue::Redraw]
    }

    fn draw(&self, canvas: &mut Canvas) {
        let [left, right, left_name, right_name] = &self.pieces;
        let slide = if self.step < SLIDE_STEPS {
            SLIDE * (SLIDE_STEPS - self.step) as i32
        } else {
            0
        };
        if let Some(p) = left {
            draw_moved(canvas, p, -slide);
        }
        if let Some(p) = right {
            draw_moved(canvas, p, slide);
        }
        if self.step > SLIDE_STEPS
            && let Some(p) = left_name
        {
            p.draw_on(canvas);
        }
        if self.step > SLIDE_STEPS + 1
            && let Some(p) = right_name
        {
            p.draw_on(canvas);
        }
    }
}

/// Indices into [`PICTURES`] of the continue question.
const CONT: usize = 117;
const NO: [usize; 2] = [119, 120];
const RES: usize = 121;
const REST: usize = 129;
const YES: [usize; 2] = [130, 131];
/// `count1`; the count shown `n` seconds in is `COUNT1 + 8 - n`.
const COUNT1: usize = 132;
const NO_HIT: usize = 141;
const YES_HIT: usize = 143;
const YES_RECT: usize = 145;
const NO_RECT: usize = 146;
const COUNT_RECT: usize = 147;
/// The continues' count of free continues: no number shown.
pub const FREE_CONTINUES: i32 = 10;
/// The count's last step; a second later the answer is no.
const COUNT_LAST: usize = 8;
const COUNT_MS: u64 = 1000;

/// `sys 78`.
#[derive(Clone)]
pub struct Continue {
    window: Option<Piece>,
    /// `no00`/`no10` and `yes00`/`yes10`.
    no: [Option<Piece>; 2],
    yes: [Option<Piece>; 2],
    /// `count9` down to `count1`.
    counts: Vec<Option<Piece>>,
    /// `rest` and the number left, unless the continues are free.
    left: Vec<Option<Piece>>,
    /// Rectangles put back before the buttons and the count are drawn
    /// again (x, y, w, h).
    button_rects: Vec<(i32, i32, u32, u32)>,
    count_rect: Option<(i32, i32, u32, u32)>,
    map: Vec<u8>,
    /// Where the pointer goes for YES and NO.
    centres: [Option<(i32, i32)>; 2],
    /// Seconds counted.
    pub count: usize,
    next: Option<u64>,
    pub hover: usize,
    last: usize,
    /// Whether the buttons were drawn again since the screen came.
    buttons_drawn: bool,
}

/// The rectangle of `piece`.
fn rect(piece: &Piece) -> (i32, i32, u32, u32) {
    (piece.x, piece.y, piece.sprite.width, piece.sprite.height)
}

impl Continue {
    /// The question with `continues` left (`10`: free).
    pub fn new(assets: &mut Assets, continues: i32) -> Self {
        let mut piece = |i: usize| Piece::load(assets, PICTURES[i], None);
        let left = if continues == FREE_CONTINUES {
            Vec::new()
        } else {
            // The engine reads the table at `RES + continues`, whatever
            // that is (the options keep it 0–7).
            let res = usize::try_from(continues)
                .ok()
                .and_then(|c| RES.checked_add(c))
                .filter(|&i| i < PICTURES.len());
            vec![piece(REST), res.and_then(&mut piece)]
        };
        let mut map = vec![0; SCREEN.0 * SCREEN.1];
        let hits = [piece(YES_HIT), piece(NO_HIT)];
        for (id, hit) in hits.iter().enumerate() {
            if let Some(hit) = hit {
                mark(&mut map, hit, id as u8 + 1);
            }
        }
        let rects = [YES_RECT, NO_RECT, COUNT_RECT].map(|i| piece(i).as_ref().map(rect));
        Self {
            window: piece(CONT),
            no: NO.map(&mut piece),
            yes: YES.map(&mut piece),
            counts: (0..=COUNT_LAST).map(|n| piece(COUNT1 + 8 - n)).collect(),
            left,
            button_rects: rects[..2].iter().flatten().copied().collect(),
            count_rect: rects[2],
            map,
            centres: hits.map(|hit| hit.as_ref().map(centre)),
            count: 0,
            next: None,
            hover: 0,
            last: 0,
            buttons_drawn: false,
        }
    }

    fn tick(&mut self, now: u64) -> Vec<Cue> {
        let next = *self.next.get_or_insert(now + COUNT_MS);
        if now < next {
            return Vec::new();
        }
        if self.count == COUNT_LAST {
            return vec![Cue::Answer(2)];
        }
        self.count += 1;
        self.next = Some(now + COUNT_MS);
        vec![Cue::Redraw]
    }

    fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        let id = at(&self.map, x, y).unwrap_or(0);
        if id == self.hover {
            return Vec::new();
        }
        self.hover = id;
        if id > 0 {
            self.last = id;
        }
        self.buttons_drawn = true;
        vec![Cue::Redraw]
    }

    /// Up and Right (`-1`), Down and Left (`1`).
    fn step(&mut self, direction: i32) -> Vec<Cue> {
        self.last = match (direction < 0, self.last) {
            (true, 0 | 1) => 2,
            (true, n) => n - 1,
            (false, 0 | 2) => 1,
            (false, n) => n + 1,
        };
        match self.centres[self.last - 1] {
            Some((x, y)) => self.point(x, y),
            None => Vec::new(),
        }
    }

    fn pick(&mut self, at_: Option<(i32, i32)>) -> Vec<Cue> {
        let id = at_.map_or(self.hover, |(x, y)| at(&self.map, x, y).unwrap_or(0));
        match id {
            1 | 2 => vec![Cue::Answer(id as i32)],
            _ => Vec::new(),
        }
    }

    fn draw(&self, canvas: &mut Canvas) {
        for value in canvas.rgba_mut().chunks_exact_mut(4) {
            for c in &mut value[..3] {
                *c >>= 2;
            }
        }
        let base = canvas.clone();
        let restore = |canvas: &mut Canvas, (x, y, w, h): (i32, i32, u32, u32)| {
            let (x, y) = (x.max(0), y.max(0));
            let w = w.min(SCREEN.0 as u32 - x as u32);
            let h = h.min(SCREEN.1 as u32 - y as u32);
            let stride = SCREEN.0 * 4;
            let rows: Vec<u8> = (0..h as usize)
                .flat_map(|row| {
                    let start = (y as usize + row) * stride + x as usize * 4;
                    base.rgba()[start..start + w as usize * 4].iter().copied()
                })
                .collect();
            canvas.copy_rgba(x, y, w, h, &rows);
        };
        let lit = |id: usize| usize::from(self.hover == id);
        let shown = [&self.window, &self.no[0], &self.yes[0], &self.counts[0]];
        for piece in shown.into_iter().chain(&self.left).flatten() {
            piece.draw_on(canvas);
        }
        if self.buttons_drawn {
            for &r in &self.button_rects {
                restore(canvas, r);
            }
            for piece in [&self.no[lit(2)], &self.yes[lit(1)]].into_iter().flatten() {
                piece.draw_on(canvas);
            }
        }
        if self.count > 0 {
            if let Some(r) = self.count_rect {
                restore(canvas, r);
            }
            if let Some(piece) = &self.counts[self.count] {
                piece.draw_on(canvas);
            }
        }
    }

    /// Where a click picks YES.
    pub fn yes(&self) -> Option<(i32, i32)> {
        self.centres[0]
    }
}

/// Which of the typing game's screens.
#[derive(Clone)]
pub enum TypingScreen {
    Versus(Versus),
    Continue(Continue),
    Options(Options),
}

impl TypingScreen {
    /// Whether what it drew stays on screen when it is done; the continue
    /// question puts back what was there.
    pub fn stays(&self) -> bool {
        !matches!(self, Self::Continue(_))
    }

    /// The transition it comes in with and the wait after it; `first` is
    /// the script's value 0. The VS and the continue come at once.
    pub fn coming_in(&self, first: bool) -> (Option<(i32, i32, i32)>, u64) {
        match self {
            Self::Options(_) if first => {
                (Some(typing_options::FIRST), typing_options::FIRST_WAIT_MS)
            }
            Self::Options(_) => (Some(FADE_IN), 0),
            _ => (None, 0),
        }
    }

    /// The options chosen, once the options screen is done.
    pub fn options_result(&self, options: &MinigameOptions) -> Option<MinigameOptions> {
        match self {
            Self::Options(o) => Some(o.result(options)),
            _ => None,
        }
    }

    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        match self {
            Self::Versus(v) => v.tick(now),
            Self::Continue(c) => c.tick(now),
            Self::Options(_) => Vec::new(),
        }
    }

    pub fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        match self {
            Self::Versus(_) => Vec::new(),
            Self::Continue(c) => c.point(x, y),
            Self::Options(o) => o.point(x, y),
        }
    }

    /// Up (`-1`) or Down (`1`).
    pub fn step(&mut self, direction: i32) -> Vec<Cue> {
        match self {
            Self::Versus(_) => Vec::new(),
            Self::Continue(c) => c.step(direction),
            Self::Options(o) => o.step(direction),
        }
    }

    /// Left (`-1`) or Right (`1`).
    pub fn side(&mut self, direction: i32) -> Vec<Cue> {
        match self {
            Self::Options(o) => o.side(direction),
            _ => self.step(-direction),
        }
    }

    /// A click at `at`, or Enter (`None`) on what is under the pointer.
    pub fn pick(&mut self, at: Option<(i32, i32)>) -> Vec<Cue> {
        match self {
            Self::Versus(_) => Vec::new(),
            Self::Continue(c) => c.pick(at),
            Self::Options(o) => o.pick(at),
        }
    }

    /// With `MouseMove`: the pointer on YES (EXIT for the options).
    pub fn pointer_to_start(&mut self) -> Vec<Cue> {
        match self {
            Self::Versus(_) => Vec::new(),
            Self::Continue(c) => match c.yes() {
                Some((x, y)) => c.point(x, y),
                None => Vec::new(),
            },
            Self::Options(o) => {
                let (x, y) = o.exit();
                o.point(x, y)
            }
        }
    }

    /// Where a click picks the first entry (YES, EXIT for the options).
    #[cfg(test)]
    pub fn onward(&self) -> Option<(i32, i32)> {
        match self {
            Self::Versus(_) => None,
            Self::Continue(c) => c.yes(),
            Self::Options(o) => Some(o.exit()),
        }
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        match self {
            Self::Versus(v) => v.draw(canvas),
            Self::Continue(c) => c.draw(canvas),
            Self::Options(o) => o.draw(canvas),
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Versus(_) => "versus",
            Self::Continue(_) => "continue",
            Self::Options(_) => "options",
        }
    }
}

impl std::fmt::Debug for TypingScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl PartialEq for TypingScreen {
    fn eq(&self, other: &Self) -> bool {
        self.name() == other.name()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_matches_the_loader() {
        assert_eq!(PICTURES[GAUGE], "pclife");
        assert_eq!(PICTURES[GAUGE + 1], "pclife00");
        assert_eq!(PICTURES[GAUGE + 50], "pclife49");
        assert_eq!(PICTURES[97], "pmt00");
        assert_eq!(PICTURES[CONT], "cont");
        assert_eq!(PICTURES[RES + 7], "res07");
        assert_eq!(PICTURES[COUNT1 + 8], "count9");
        assert_eq!(PICTURES[COUNT_RECT], "countb");
        assert_eq!(PICTURES[154], "stmy07");
    }

    #[test]
    fn the_gauge_draws_by_its_flags() {
        assert_eq!(gauge_picture(0), Some("pclife"));
        assert_eq!(gauge_picture(50), Some("pclife49"));
        assert_eq!(gauge_picture(51), Some("pclife"));
        assert_eq!(gauge_picture(52), None);
        assert_eq!(gauge_picture(-1), None);
        assert_eq!(gauge_places(4), vec![24]);
        assert_eq!(gauge_places(5), vec![727]);
        assert_eq!(gauge_places(2), vec![24, 727]);
    }

    #[test]
    fn the_versus_pictures_follow_the_switch() {
        assert_eq!(
            versus_pictures(2, 5, true),
            ["1p02h", "2p05", "1n02", "2n05"].map(String::from)
        );
        assert_eq!(versus_pictures(2, 2, false)[1], "2p02");
        assert_eq!(versus_pictures(1, 2, true)[1], "2p02h");
    }

    #[test]
    fn the_versus_slides_then_waits() {
        let mut v = Versus {
            pieces: [None, None, None, None],
            step: 0,
            next: None,
        };
        let mut now = 0;
        let mut cues = Vec::new();
        while !cues.contains(&Cue::Answer(0)) {
            cues = v.tick(now);
            now += 10;
        }
        // 25 steps of 60 ms, then three seconds.
        assert!((25 * 60 + 3000..25 * 60 + 3020).contains(&now), "{now}");
        assert_eq!(v.step, LAST_STEP);
    }

    fn question() -> Continue {
        Continue {
            window: None,
            no: [None, None],
            yes: [None, None],
            counts: vec![None; COUNT_LAST + 1],
            left: Vec::new(),
            button_rects: Vec::new(),
            count_rect: None,
            map: vec![0; SCREEN.0 * SCREEN.1],
            centres: [Some((10, 10)), Some((20, 20))],
            count: 0,
            next: None,
            hover: 0,
            last: 0,
            buttons_drawn: false,
        }
    }

    #[test]
    fn the_continue_counts_down_to_no() {
        let mut c = question();
        let mut now = 0;
        let mut answer = None;
        while answer.is_none() {
            answer = c
                .tick(now)
                .into_iter()
                .find(|cue| matches!(cue, Cue::Answer(_)));
            now += 100;
        }
        assert_eq!(answer, Some(Cue::Answer(2)));
        assert!((9000..9200).contains(&now), "{now}");
    }

    #[test]
    fn the_continue_keys_go_round() {
        let mut c = question();
        c.map[10 * SCREEN.0 + 10] = 1;
        c.map[20 * SCREEN.0 + 20] = 2;
        // Up from nothing: NO; again: YES; Down from YES: NO.
        c.step(-1);
        assert_eq!(c.hover, 2);
        c.step(-1);
        assert_eq!(c.hover, 1);
        c.step(1);
        assert_eq!(c.hover, 2);
        assert_eq!(c.pick(None), vec![Cue::Answer(2)]);
        assert!(c.pick(Some((0, 0))).is_empty());
    }

    /// The pictures of the VS and the continue question (needs
    /// `PBOX_GAME_DIR`; `VNR_SHOT_DIR` keeps `pbox-typing-versus` and
    /// `pbox-typing-continue`).
    #[test]
    fn draws_its_pictures() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let mut assets = Assets::open(std::path::Path::new(&dir)).unwrap();
        let mut v = Versus::new(&mut assets, &versus_pictures(0, 3, false));
        assert!(
            v.pieces.iter().all(Option::is_some),
            "a VS picture is missing"
        );
        v.step = LAST_STEP;
        let mut canvas = Canvas::new(800, 600);
        v.draw(&mut canvas);
        let shots = std::env::var_os("VNR_SHOT_DIR").map(std::path::PathBuf::from);
        if let Some(out) = &shots {
            canvas
                .save_png(&out.join("pbox-typing-versus.png"))
                .unwrap();
        }
        let mut c = Continue::new(&mut assets, 3);
        assert!(c.window.is_some() && c.counts.iter().all(Option::is_some));
        assert!(c.left.iter().all(Option::is_some) && c.left.len() == 2);
        let (x, y) = c.yes().expect("the YES hit picture");
        c.point(x, y);
        assert_eq!(c.hover, 1);
        c.count = 3;
        let mut canvas = Canvas::new(800, 600);
        canvas.clear(vnr_core::Color::rgb(200, 200, 200));
        c.draw(&mut canvas);
        if let Some(out) = &shots {
            canvas
                .save_png(&out.join("pbox-typing-continue.png"))
                .unwrap();
        }
        let free = Continue::new(&mut assets, FREE_CONTINUES);
        assert!(free.left.is_empty());
    }
}
