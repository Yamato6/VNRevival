//! The quiz's menus (クイズDEぽんぽん): its title (`sys 54`,
//! `QuizTitleMenu`, `0x435360`), the opponents (`sys 55`,
//! `QuizOpponentMenu`, `0x434e50`), the continue question (`sys 56`,
//! `QuizContinue`, `0x435e40`) and the options (`sys 57`, `QuizOptions`,
//! `0x434390`).
//!
//! * **Title** (pictures `0x435670`): `QTITL.crgb`, its three entries
//!   already drawn. The hit map is `QMEN1`–`QMEN3` (`0x423910`); entering
//!   an entry draws `QMENn` over the screen, leaving it draws `QMENnB`
//!   (nothing is put back first). The answer is 1 start, 2 options,
//!   3 exit.
//! * **Opponents** (pictures `0x435210`): `QIDO.crgb`; bit *n* of the mask
//!   marks opponent *n* + 1 (1–8) as beaten: `QI0nB` ("クリア") is drawn
//!   over the background and the entry leaves the hit map. The other
//!   entries hit by the shape of `QI0nB`, EXIT by `QI10A`. Under the
//!   pointer the screen is the background with `QI0nA` (or `QI10A`), a
//!   full picture with the opponent's portrait. Up and Down go round
//!   opponents 1–8 and EXIT, moving the pointer to (155, 36 + 59 (n − 1))
//!   or (155, 567) even onto a beaten one. The ninth opponent (`QI09A`,
//!   `QI09B`) is never offered here. The answer is 1–8, or 10 for EXIT.
//! * Both: the first showing (value 0) comes in through a pattern wipe,
//!   title `(2, 6, 0)`, opponents `(2, 0x200, 2)`, and waits 500 ms; later
//!   ones cross-fade `(1, 0, 1)`. Entering an entry and the keys play
//!   `SE025`; picking plays `SE023` (`SE024` for EXIT). Escape does
//!   nothing. With `MouseMove` the pointer starts on the first entry.
//! * **Continue** (pictures of the round, `LoadQuizImages` `0x435730`):
//!   over the screen as it is, darkened to a quarter (`0x4120e0`), with
//!   `QKON` and the count `QKON9` at once (no transition). Each second
//!   the count goes down to `QKON0`; a second later the answer is 2 (no).
//!   NO (226, 381, 70 × 36) and YES (476, 381, 105 × 36) hit by their
//!   rectangles; the buttons are `QYNA`, or `QYNB`/`QYNC` with YES/NO
//!   under the pointer. Up and Right go to the entry before, Down and Left
//!   to the one after, round. No sounds. With `MouseMove` the pointer
//!   starts on YES. The answer is 1 yes, 2 no; the screen then shows what
//!   it showed before.
//! * **Options** (pictures `0x434c20`): `qopb.crgb` with the selected
//!   value of each row (`qopl1`–`3` level, `qopc0`–`4` continues,
//!   `qopp1`/`qopp2` PONPON mode on/off); the unselected look is the `b`
//!   picture. The hit map is the ten values and `qope` (EXIT); the pointer
//!   over a row draws its heading (`qopl`, `qopc`, `qopp`, `qope`), leaving
//!   draws `qoplb`… back. Up and Down go round the four rows, moving the
//!   pointer to the row's value; Left and Right change the value of the
//!   row last under the pointer, round; a click or Enter on a value takes
//!   it; EXIT stores the options in the engine globals and leaves. No
//!   sounds. Comes in as the title does, with pattern wipe `(2, 0x215, 2)`;
//!   the pointer starts on EXIT.

use vnr_adv2::assets::Assets;
use vnr_core::Canvas;

use super::{Cue, FADE_IN, SCREEN, at, canvas_of, centre, mark};
use crate::game::MinigameOptions;
use crate::window::Piece;

/// Entering an entry, and the keys.
pub const SOUND_MOVE: &str = "SE025";
/// Picking an entry.
pub const SOUND_PICK: &str = "SE023";
/// Picking EXIT.
pub const SOUND_EXIT: &str = "SE024";
/// The wait after a first showing (`0x43f770(500)`).
pub const FIRST_WAIT_MS: u64 = 500;
/// The title's first showing.
pub const TITLE_FIRST: (i32, i32, i32) = (2, 6, 0);
/// The opponents' first showing.
pub const OPPONENTS_FIRST: (i32, i32, i32) = (2, 0x200, 2);
/// The options' first showing.
pub const OPTIONS_FIRST: (i32, i32, i32) = (2, 0x215, 2);

/// The title's exit.
const TITLE_EXIT: usize = 3;
/// The opponents offered, and EXIT's hit id and answer.
const OPPONENTS: usize = 8;
const OPPONENT_EXIT: usize = 9;
const OPPONENT_EXIT_VALUE: i32 = 10;
/// Where the keys put the pointer for opponent `n` (1–9).
fn opponent_pointer(n: usize) -> (i32, i32) {
    let y = if n == OPPONENT_EXIT {
        0x43 + 7 + 8 * 0x3a
    } else {
        7 + 0x3b * (n as i32 - 1)
    };
    (10 + 0x91, y + 0x1d)
}

/// The continue question's count: one picture a second.
const COUNT_MS: u64 = 1000;
/// Its last picture; a second later the answer is no.
const COUNT_LAST: usize = 9;
/// Its buttons (x, y, w, h): YES (1) and NO (2).
const CONTINUE_RECTS: [(i32, i32, i32, i32); 2] =
    [(0x1dc, 0x17d, 0x69, 0x24), (0xe2, 0x17d, 0x46, 0x24)];
/// Where the pointer starts: YES.
const CONTINUE_START: (i32, i32) = (0x210, 399);

/// The options' rows 1–3 (level, continues, PONPON mode) and 4 (EXIT):
/// the index of their first value picture, the hit id of their first
/// value, and their number of values.
const ROW_PICTURE: [usize; 4] = [0, 1, 4, 9];
const ROW_FIRST: [usize; 5] = [0, 5, 8, 13, 15];
const ROW_COUNT: [usize; 5] = [0, 3, 5, 2, 0];
const EXIT_ROW: usize = 4;
/// The options' value pictures, in table order (`0xd3a1fc` from 1).
const VALUES: [&str; 10] = [
    "qopl1", "qopl2", "qopl3", "qopc0", "qopc1", "qopc2", "qopc3", "qopc4", "qopp1", "qopp2",
];
/// The rows' headings under the pointer (`b` at rest).
const HEADINGS: [&str; 4] = ["qopl", "qopc", "qopp", "qope"];
/// Where the pointer goes for hit id 5–15.
const OPTION_POINTER: [(i32, i32); 11] = [
    (158, 218),
    (400, 218),
    (644, 218),
    (176, 382),
    (280, 382),
    (384, 382),
    (486, 382),
    (606, 382),
    (324, 498),
    (472, 498),
    (402, 558),
];
/// The continues each value stands for (10 = free).
const CONTINUES: [i32; 5] = [0, 2, 5, 9, 10];
/// What EXIT answers (`sys 57` takes no variable).
const OPTIONS_DONE: i32 = 4;

/// The row of hit id `id`.
fn row_of(id: usize) -> usize {
    match id {
        5..=7 => 1,
        8..=12 => 2,
        13..=14 => 3,
        15 => EXIT_ROW,
        _ => 0,
    }
}

/// The continues' value shown for the engine's count (`0x434473`).
fn continues_index(count: i32) -> usize {
    match count {
        i32::MIN..=1 => 0,
        2..=4 => 1,
        5..=8 => 2,
        9 => 3,
        _ => 4,
    }
}

/// The next entry from `last` (1-based) of `count`, Up (`-1`) or Down,
/// round the ends.
fn round(last: usize, count: usize, direction: i32) -> usize {
    if direction < 0 {
        if last <= 1 { count } else { last - 1 }
    } else if last == 0 || last >= count {
        1
    } else {
        last + 1
    }
}

#[derive(Clone)]
struct TitleEntry {
    hover: Option<Piece>,
    rest: Option<Piece>,
    centre: Option<(i32, i32)>,
}

/// `sys 54`.
#[derive(Clone)]
pub struct Title {
    canvas: Canvas,
    map: Vec<u8>,
    entries: Vec<TitleEntry>,
    hover: usize,
    last: usize,
}

impl Title {
    fn new(assets: &mut Assets) -> Self {
        let canvas = canvas_of(assets.picture("QTITL", &["crgb"]).as_ref());
        let mut map = vec![0u8; SCREEN.0 * SCREEN.1];
        let entries = (1..=3)
            .map(|n| {
                let hover = Piece::load(assets, &format!("QMEN{n}"), None);
                if let Some(piece) = &hover {
                    mark(&mut map, piece, n as u8);
                }
                TitleEntry {
                    centre: hover.as_ref().map(centre),
                    hover,
                    rest: Piece::load(assets, &format!("QMEN{n}B"), None),
                }
            })
            .collect();
        Self {
            canvas,
            map,
            entries,
            hover: 0,
            last: 0,
        }
    }

    /// Where the pointer goes for entry `i` (from 0).
    pub fn centre(&self, i: usize) -> Option<(i32, i32)> {
        self.entries.get(i)?.centre
    }

    fn set_hover(&mut self, id: usize) -> Vec<Cue> {
        if id == self.hover {
            return Vec::new();
        }
        if let Some(rest) = self
            .hover
            .checked_sub(1)
            .and_then(|i| self.entries[i].rest.as_ref())
        {
            rest.draw_on(&mut self.canvas);
        }
        self.hover = id;
        let mut cues = vec![Cue::Redraw];
        if id > 0 {
            self.last = id;
            if let Some(hover) = &self.entries[id - 1].hover {
                hover.draw_on(&mut self.canvas);
            }
            cues.push(Cue::Sound(SOUND_MOVE));
        }
        cues
    }

    fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        self.set_hover(at(&self.map, x, y).unwrap_or(0))
    }

    fn step(&mut self, direction: i32) -> Vec<Cue> {
        let next = round(self.last, self.entries.len(), direction);
        self.last = next;
        let mut cues = match self.entries[next - 1].centre {
            Some((x, y)) => self.point(x, y),
            None => Vec::new(),
        };
        if !cues.contains(&Cue::Sound(SOUND_MOVE)) {
            cues.push(Cue::Sound(SOUND_MOVE));
        }
        cues
    }

    fn pick(&mut self, id: usize) -> Vec<Cue> {
        if id == 0 {
            return Vec::new();
        }
        let sound = if id == TITLE_EXIT {
            SOUND_EXIT
        } else {
            SOUND_PICK
        };
        vec![Cue::Sound(sound), Cue::Answer(id as i32)]
    }
}

/// `sys 55`.
#[derive(Clone)]
pub struct Opponents {
    base: Canvas,
    map: Vec<u8>,
    /// Under the pointer, for hit ids 1–9.
    looks: Vec<Option<Piece>>,
    hover: usize,
    last: usize,
}

impl Opponents {
    fn new(assets: &mut Assets, mask: i32) -> Self {
        let mut base = canvas_of(assets.picture("QIDO", &["crgb"]).as_ref());
        let mut map = vec![0u8; SCREEN.0 * SCREEN.1];
        for n in 1..=OPPONENTS {
            let Some(mark_piece) = Piece::load(assets, &format!("QI{n:02}B"), None) else {
                continue;
            };
            if mask & (1 << (n - 1)) != 0 {
                mark_piece.draw_on(&mut base);
            } else {
                mark(&mut map, &mark_piece, n as u8);
            }
        }
        let exit = Piece::load(assets, "QI10A", None);
        if let Some(exit) = &exit {
            mark(&mut map, exit, OPPONENT_EXIT as u8);
        }
        let mut looks: Vec<_> = (1..=OPPONENTS)
            .map(|n| Piece::load(assets, &format!("QI{n:02}A"), None))
            .collect();
        looks.push(exit);
        Self {
            base,
            map,
            looks,
            hover: 0,
            last: 0,
        }
    }

    fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        let id = at(&self.map, x, y).unwrap_or(0);
        if id == self.hover {
            return Vec::new();
        }
        self.hover = id;
        let mut cues = vec![Cue::Redraw];
        if id > 0 {
            self.last = id;
            cues.push(Cue::Sound(SOUND_MOVE));
        }
        cues
    }

    fn step(&mut self, direction: i32) -> Vec<Cue> {
        let next = round(self.last, OPPONENT_EXIT, direction);
        self.last = next;
        let (x, y) = opponent_pointer(next);
        let mut cues = self.point(x, y);
        if !cues.contains(&Cue::Sound(SOUND_MOVE)) {
            cues.push(Cue::Sound(SOUND_MOVE));
        }
        cues
    }

    fn pick(&mut self, id: usize) -> Vec<Cue> {
        match id {
            0 => Vec::new(),
            OPPONENT_EXIT => vec![Cue::Sound(SOUND_EXIT), Cue::Answer(OPPONENT_EXIT_VALUE)],
            n => vec![Cue::Sound(SOUND_PICK), Cue::Answer(n as i32)],
        }
    }

    fn draw(&self, canvas: &mut Canvas) {
        let b = &self.base;
        canvas.copy_rgba(0, 0, b.width(), b.height(), b.rgba());
        if let Some(look) = self
            .hover
            .checked_sub(1)
            .and_then(|i| self.looks[i].as_ref())
        {
            look.draw_on(canvas);
        }
    }
}

/// `sys 56`.
#[derive(Clone)]
pub struct Continue {
    window: Option<Piece>,
    /// `QKON9` down to `QKON0`.
    counts: Vec<Option<Piece>>,
    /// `QYNA`, `QYNB` (YES), `QYNC` (NO).
    buttons: Vec<Option<Piece>>,
    /// The count's picture shown.
    pub count: usize,
    next: Option<u64>,
    hover: usize,
    last: usize,
}

impl Continue {
    fn new(assets: &mut Assets) -> Self {
        let mut piece = |name: &str| Piece::load(assets, name, None);
        Self {
            window: piece("QKON"),
            counts: (0..=9).rev().map(|n| piece(&format!("QKON{n}"))).collect(),
            buttons: ["QYNA", "QYNB", "QYNC"].map(&mut piece).into(),
            count: 0,
            next: None,
            hover: 0,
            last: 0,
        }
    }

    fn at(x: i32, y: i32) -> usize {
        (CONTINUE_RECTS.iter())
            .position(|&(rx, ry, w, h)| (rx..rx + w).contains(&x) && (ry..ry + h).contains(&y))
            .map_or(0, |i| i + 1)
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
        let id = Self::at(x, y);
        if id == self.hover {
            return Vec::new();
        }
        self.hover = id;
        if id > 0 {
            self.last = id;
        }
        vec![Cue::Redraw]
    }

    /// Up and Right (`-1`), Down and Left (`1`).
    fn step(&mut self, direction: i32) -> Vec<Cue> {
        let next = round(self.last, CONTINUE_RECTS.len(), direction);
        self.last = next;
        let (x, y, w, h) = CONTINUE_RECTS[next - 1];
        self.point(x + w / 2, y + h / 2)
    }

    fn draw(&self, canvas: &mut Canvas) {
        for value in canvas.rgba_mut().chunks_exact_mut(4) {
            for c in &mut value[..3] {
                *c >>= 2;
            }
        }
        let count = self.counts.get(self.count).and_then(Option::as_ref);
        let button = self.buttons.get(self.hover).and_then(Option::as_ref);
        for piece in [self.window.as_ref(), count, button].into_iter().flatten() {
            piece.draw_on(canvas);
        }
    }
}

/// `sys 57`.
#[derive(Clone)]
pub struct Options {
    canvas: Canvas,
    map: Vec<u8>,
    /// The value pictures, selected and not.
    selected: Vec<Option<Piece>>,
    unselected: Vec<Option<Piece>>,
    /// The rows' headings under the pointer and at rest.
    headings: Vec<(Option<Piece>, Option<Piece>)>,
    /// The value of rows 1–3 (index 0 unused).
    pub values: [usize; 4],
    /// The hit id under the pointer.
    under: usize,
    hover: usize,
    last: usize,
}

impl Options {
    fn new(assets: &mut Assets, options: &MinigameOptions) -> Self {
        let mut canvas = canvas_of(assets.picture("qopb", &["crgb"]).as_ref());
        let mut piece = |name: &str| Piece::load(assets, name, None);
        let selected: Vec<_> = VALUES.iter().map(|&n| piece(n)).collect();
        let unselected: Vec<_> = VALUES.iter().map(|n| piece(&format!("{n}b"))).collect();
        let headings: Vec<_> = (HEADINGS.iter())
            .map(|&n| (piece(n), piece(&format!("{n}b"))))
            .collect();
        let mut map = vec![0u8; SCREEN.0 * SCREEN.1];
        for (i, value) in selected.iter().enumerate() {
            if let Some(value) = value {
                mark(&mut map, value, i as u8 + 5);
            }
        }
        if let Some(exit) = &headings[EXIT_ROW - 1].0 {
            mark(&mut map, exit, ROW_FIRST[EXIT_ROW] as u8);
        }
        let values = [
            0,
            usize::try_from(options.quiz_level).unwrap_or(0).min(2),
            continues_index(options.quiz_continues),
            usize::from(options.quiz_ponpon == 0),
        ];
        for row in 1..=3 {
            if let Some(value) = &selected[ROW_PICTURE[row] + values[row] - 1] {
                value.draw_on(&mut canvas);
            }
        }
        Self {
            canvas,
            map,
            selected,
            unselected,
            headings,
            values,
            under: 0,
            hover: 0,
            last: 0,
        }
    }

    /// The options as the engine keeps them.
    pub fn result(&self) -> MinigameOptions {
        MinigameOptions {
            quiz_level: self.values[1] as i32,
            quiz_continues: CONTINUES[self.values[2]],
            quiz_ponpon: i32::from(self.values[3] == 0),
            ..MinigameOptions::default()
        }
    }

    fn draw_value(&mut self, row: usize, selected: bool) {
        let i = ROW_PICTURE[row] + self.values[row] - 1;
        let pictures = if selected {
            &self.selected
        } else {
            &self.unselected
        };
        if let Some(piece) = &pictures[i] {
            piece.draw_on(&mut self.canvas);
        }
    }

    fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        self.under = at(&self.map, x, y).unwrap_or(0);
        let row = row_of(self.under);
        if row == self.hover {
            return Vec::new();
        }
        if let Some((_, rest)) = self.hover.checked_sub(1).map(|i| &self.headings[i])
            && let Some(rest) = rest
        {
            rest.draw_on(&mut self.canvas);
        }
        self.hover = row;
        if row > 0 {
            self.last = row;
            if let Some(look) = &self.headings[row - 1].0 {
                look.draw_on(&mut self.canvas);
            }
        }
        vec![Cue::Redraw]
    }

    /// The pointer to the value of `row`.
    fn pointer_to(&mut self, row: usize) -> Vec<Cue> {
        let id = ROW_FIRST[row] + if row < EXIT_ROW { self.values[row] } else { 0 };
        let (x, y) = OPTION_POINTER[id - 5];
        self.point(x, y)
    }

    fn step(&mut self, direction: i32) -> Vec<Cue> {
        self.last = round(self.last, EXIT_ROW, direction);
        self.pointer_to(self.last)
    }

    /// Left (`-1`) or Right (`1`): the value of the row last under the
    /// pointer, round.
    fn side(&mut self, direction: i32) -> Vec<Cue> {
        let row = self.last;
        let count = ROW_COUNT[row];
        if count == 0 {
            return Vec::new();
        }
        self.draw_value(row, false);
        let value = self.values[row];
        self.values[row] = if direction < 0 {
            value.checked_sub(1).unwrap_or(count - 1)
        } else if value + 1 == count {
            0
        } else {
            value + 1
        };
        let mut cues = self.pointer_to(row);
        self.draw_value(row, true);
        if !cues.contains(&Cue::Redraw) {
            cues.push(Cue::Redraw);
        }
        cues
    }

    fn pick(&mut self, id: usize) -> Vec<Cue> {
        match row_of(id) {
            0 => Vec::new(),
            EXIT_ROW => vec![Cue::Answer(OPTIONS_DONE)],
            row => {
                self.draw_value(row, false);
                self.values[row] = id - ROW_FIRST[row];
                self.draw_value(row, true);
                vec![Cue::Redraw]
            }
        }
    }
}

/// Which of the quiz's menus.
#[derive(Clone)]
pub enum QuizMenu {
    Title(Title),
    Opponents(Opponents),
    Continue(Continue),
    Options(Options),
}

impl QuizMenu {
    /// `sys 54`.
    pub fn title(assets: &mut Assets) -> Self {
        Self::Title(Title::new(assets))
    }

    /// `sys 55`.
    pub fn opponents(assets: &mut Assets, mask: i32) -> Self {
        Self::Opponents(Opponents::new(assets, mask))
    }

    /// `sys 56`.
    pub fn continue_question(assets: &mut Assets) -> Self {
        Self::Continue(Continue::new(assets))
    }

    /// `sys 57`.
    pub fn options(assets: &mut Assets, options: &MinigameOptions) -> Self {
        Self::Options(Options::new(assets, options))
    }

    /// The transition it comes in with and the wait after it; `first` is
    /// the script's value 0.
    pub fn coming_in(&self, first: bool) -> (Option<(i32, i32, i32)>, u64) {
        let first_in = match self {
            Self::Title(_) => TITLE_FIRST,
            Self::Opponents(_) => OPPONENTS_FIRST,
            Self::Options(_) => OPTIONS_FIRST,
            Self::Continue(_) => return (None, 0),
        };
        if first {
            (Some(first_in), FIRST_WAIT_MS)
        } else {
            (Some(FADE_IN), 0)
        }
    }

    /// Whether the screen it leaves stays on screen when it is done; the
    /// continue question puts back what was there.
    pub fn stays(&self) -> bool {
        !matches!(self, Self::Continue(_))
    }

    /// The options chosen, once the options screen is done.
    pub fn options_result(&self) -> Option<MinigameOptions> {
        match self {
            Self::Options(o) => Some(o.result()),
            _ => None,
        }
    }

    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        match self {
            Self::Continue(c) => c.tick(now),
            _ => Vec::new(),
        }
    }

    pub fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        match self {
            Self::Title(t) => t.point(x, y),
            Self::Opponents(o) => o.point(x, y),
            Self::Continue(c) => c.point(x, y),
            Self::Options(o) => o.point(x, y),
        }
    }

    /// Up (`-1`) or Down (`1`).
    pub fn step(&mut self, direction: i32) -> Vec<Cue> {
        match self {
            Self::Title(t) => t.step(direction),
            Self::Opponents(o) => o.step(direction),
            Self::Continue(c) => c.step(direction),
            Self::Options(o) => o.step(direction),
        }
    }

    /// Left (`-1`) or Right (`1`).
    pub fn side(&mut self, direction: i32) -> Vec<Cue> {
        match self {
            Self::Continue(c) => c.step(-direction),
            Self::Options(o) => o.side(direction),
            _ => Vec::new(),
        }
    }

    /// A click at `at`, or Enter (`None`) on what is under the pointer.
    pub fn pick(&mut self, at_: Option<(i32, i32)>) -> Vec<Cue> {
        match self {
            Self::Title(t) => {
                let id = at_.map_or(t.hover, |(x, y)| at(&t.map, x, y).unwrap_or(0));
                t.pick(id)
            }
            Self::Opponents(o) => {
                let id = at_.map_or(o.hover, |(x, y)| at(&o.map, x, y).unwrap_or(0));
                o.pick(id)
            }
            Self::Continue(c) => {
                let id = at_.map_or(c.hover, |(x, y)| Continue::at(x, y));
                if id == 0 {
                    Vec::new()
                } else {
                    vec![Cue::Answer(id as i32)]
                }
            }
            Self::Options(o) => {
                let id = at_.map_or(o.under, |(x, y)| at(&o.map, x, y).unwrap_or(0));
                o.pick(id)
            }
        }
    }

    /// With `MouseMove`: the pointer on the first entry, YES, or EXIT.
    pub fn pointer_to_start(&mut self) -> Vec<Cue> {
        match self {
            Self::Title(t) => match t.entries[0].centre {
                Some((x, y)) => t.point(x, y),
                None => Vec::new(),
            },
            Self::Opponents(o) => {
                let (x, y) = opponent_pointer(1);
                o.point(x, y)
            }
            Self::Continue(c) => c.point(CONTINUE_START.0, CONTINUE_START.1),
            Self::Options(o) => {
                let (x, y) = OPTION_POINTER[ROW_FIRST[EXIT_ROW] - 5];
                o.point(x, y)
            }
        }
    }

    /// Where a click picks the first entry (YES, EXIT for the options).
    #[cfg(test)]
    pub fn onward(&self) -> Option<(i32, i32)> {
        match self {
            Self::Title(t) => t.entries[0].centre,
            Self::Opponents(_) => Some(opponent_pointer(1)),
            Self::Continue(_) => Some(CONTINUE_START),
            Self::Options(_) => Some(OPTION_POINTER[ROW_FIRST[EXIT_ROW] - 5]),
        }
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        match self {
            Self::Title(Title { canvas: c, .. }) | Self::Options(Options { canvas: c, .. }) => {
                canvas.copy_rgba(0, 0, c.width(), c.height(), c.rgba());
            }
            Self::Opponents(o) => o.draw(canvas),
            Self::Continue(c) => c.draw(canvas),
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Title(_) => "title",
            Self::Opponents(_) => "opponents",
            Self::Continue(_) => "continue",
            Self::Options(_) => "options",
        }
    }

    fn hover(&self) -> usize {
        match self {
            Self::Title(t) => t.hover,
            Self::Opponents(o) => o.hover,
            Self::Continue(c) => c.hover,
            Self::Options(o) => o.hover,
        }
    }
}

impl std::fmt::Debug for QuizMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (f.debug_struct("QuizMenu"))
            .field("screen", &self.name())
            .field("hover", &self.hover())
            .finish()
    }
}

impl PartialEq for QuizMenu {
    fn eq(&self, other: &Self) -> bool {
        (self.name(), self.hover()) == (other.name(), other.hover())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Canvas {
        Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32)
    }

    fn options(level: i32, continues: i32, ponpon: i32) -> Options {
        let engine = MinigameOptions {
            quiz_level: level,
            quiz_continues: continues,
            quiz_ponpon: ponpon,
            ..MinigameOptions::default()
        };
        let mut o = Options {
            canvas: blank(),
            map: vec![0; SCREEN.0 * SCREEN.1],
            selected: vec![None; VALUES.len()],
            unselected: vec![None; VALUES.len()],
            headings: vec![(None, None); HEADINGS.len()],
            values: [0; 4],
            under: 0,
            hover: 0,
            last: 0,
        };
        o.values = [
            0,
            engine.quiz_level as usize,
            continues_index(engine.quiz_continues),
            usize::from(engine.quiz_ponpon == 0),
        ];
        o
    }

    #[test]
    fn the_options_keep_the_engines_values() {
        // Continues 0, 2, 5, 9, free; the engine's count reads back to the
        // value at or below it (`0x434473`).
        let o = options(2, 5, 1);
        assert_eq!(o.values, [0, 2, 2, 0]);
        assert_eq!(o.result().quiz_continues, 5);
        assert_eq!(o.result().quiz_ponpon, 1);
        assert_eq!(options(0, 3, 0).values, [0, 0, 1, 1]);
        assert_eq!(options(0, 10, 0).result().quiz_continues, 10);
        // The pointer table follows the rows.
        assert_eq!(OPTION_POINTER.len(), 11);
        assert_eq!(row_of(4), 0);
        assert_eq!(
            (row_of(7), row_of(12), row_of(14), row_of(15)),
            (1, 2, 3, 4)
        );
    }

    #[test]
    fn the_options_turn_round_with_left_and_right() {
        let mut o = options(0, 0, 0);
        // Nothing under the pointer yet: Left and Right do nothing.
        assert!(o.side(1).is_empty());
        o.step(1);
        assert_eq!(o.last, 1);
        o.side(-1);
        assert_eq!(o.values[1], 2);
        o.side(1);
        assert_eq!(o.values[1], 0);
        // Up from the first row goes to EXIT, which has no values.
        o.step(-1);
        assert_eq!(o.last, EXIT_ROW);
        assert!(o.side(1).is_empty());
        // Picking a value takes it; EXIT answers.
        assert_eq!(o.pick(10), [Cue::Redraw]);
        assert_eq!(o.values[2], 2);
        assert_eq!(o.pick(13), [Cue::Redraw]);
        assert_eq!(o.result().quiz_ponpon, 1);
        assert_eq!(o.pick(15), [Cue::Answer(OPTIONS_DONE)]);
    }

    #[test]
    fn the_opponents_skip_none_with_the_keys() {
        let mut o = Opponents {
            base: blank(),
            map: vec![0; SCREEN.0 * SCREEN.1],
            looks: vec![None; OPPONENT_EXIT],
            hover: 0,
            last: 0,
        };
        assert_eq!(opponent_pointer(1), (155, 36));
        assert_eq!(opponent_pointer(9), (155, 567));
        o.step(-1);
        assert_eq!(o.last, OPPONENT_EXIT);
        o.step(1);
        assert_eq!(o.last, 1);
        assert_eq!(
            o.pick(OPPONENT_EXIT),
            [Cue::Sound(SOUND_EXIT), Cue::Answer(10)]
        );
        assert_eq!(o.pick(3), [Cue::Sound(SOUND_PICK), Cue::Answer(3)]);
    }

    #[test]
    fn the_continue_question_counts_down_to_no() {
        let mut c = Continue {
            window: None,
            counts: vec![None; 10],
            buttons: vec![None; 3],
            count: 0,
            next: None,
            hover: 0,
            last: 0,
        };
        assert!(c.tick(0).is_empty());
        for second in 1..=9 {
            assert_eq!(c.tick(second * COUNT_MS), [Cue::Redraw]);
        }
        assert_eq!(c.count, COUNT_LAST);
        assert!(c.tick(10 * COUNT_MS - 1).is_empty());
        assert_eq!(c.tick(10 * COUNT_MS), [Cue::Answer(2)]);
        // Down goes to YES first, Up to NO; Right is Up.
        c.step(1);
        assert_eq!(c.hover, 1);
        c.step(1);
        assert_eq!(c.hover, 2);
        let mut menu = QuizMenu::Continue(c);
        menu.side(1);
        assert_eq!(menu.hover(), 1);
        assert_eq!(menu.pick(None), [Cue::Answer(1)]);
        assert_eq!(menu.pick(Some((230, 390))), [Cue::Answer(2)]);
        assert!(!menu.stays());
        assert_eq!(menu.coming_in(true), (None, 0));
    }

    #[test]
    fn the_continue_question_darkens_the_screen() {
        let c = Continue {
            window: None,
            counts: vec![None; 10],
            buttons: vec![None; 3],
            count: 0,
            next: None,
            hover: 0,
            last: 0,
        };
        let mut canvas = blank();
        canvas.clear(vnr_core::Color::rgb(200, 101, 3));
        c.draw(&mut canvas);
        assert_eq!(&canvas.rgba()[..4], &[50, 25, 0, 255]);
    }
}
