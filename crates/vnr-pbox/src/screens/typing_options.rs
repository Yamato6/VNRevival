//! The typing game's options (`sys 9a`, `TypingOptions`, `0x42e400`).
//!
//! * **Pictures** (`LoadTypingOptionImages`, `0x42ece0`, table
//!   `0xd39334`): [`PICTURES`], by index. `option1.crgb` is the screen at
//!   rest, `option0.crgb` the one with EXIT under the pointer.
//! * **Rows**: 1 (`0x153cb62`, variable `0x0f`, two values), 2
//!   (`0x153cb66`, variable `0x25`, five values), 3 (continues
//!   `0x153cb6a`, variable `0x10`: 0, 3, 5, 7 or 10 = free; the count reads
//!   back to the value at or below it) and 4 (EXIT).
//! * **Hit map** (`0x423910`): rows 1–3 by the shape of their lit
//!   headings `option1a`–`c` (ids 1–3), then the values and EXIT by
//!   `pcochk00`–`0c` (ids 4–16) over them.
//! * The screen comes in as `option1.crgb` alone, with pattern wipe
//!   `(2, 0x215, 2)` and 500 ms for value 0, else cross-fade `(1, 0, 1)`.
//!   A row's value is drawn only once the pointer has been over it.
//! * **Under the pointer**, rows 1–3 draw their lit heading `option1a`–`c`
//!   and lit value (`opchk00`–`0b`) straight on the screen; leaving draws
//!   the heading `option1d`–`f` and the value `opchk10`–`1b`. Entering
//!   EXIT cross-fades `(1, 0, 1)` to `option0.crgb` with the three lit
//!   values (no headings); leaving it to `option1.crgb` with the three
//!   values at rest.
//! * **Keys**: Up and Down (and the wheel) go round rows 1–4, moving the
//!   pointer onto the row's value (EXIT's centre). Left and Right turn the
//!   value of the row last under the pointer round, move the pointer onto
//!   it and draw the lit row again. A click or Enter on a value takes it;
//!   on EXIT the options are stored and the screen stays as it is. Escape
//!   does nothing; no sounds. With `MouseMove` the pointer starts on EXIT.

use vnr_adv2::assets::Assets;
use vnr_core::Canvas;

use super::{Cue, FADE_IN, SCREEN, at, canvas_of, mark};
use crate::game::MinigameOptions;
use crate::window::Piece;

/// The options' pictures (`0x42ece0`), by their index in the table;
/// all `.CHAR` but 0 and 1 (`.crgb`).
pub const PICTURES: [&str; 45] = [
    "option0", "option1", "option1a", "option1b", "option1c", "opchk00", "opchk01", "opchk02",
    "opchk03", "opchk04", "opchk05", "opchk06", "opchk07", "opchk08", "opchk09", "opchk0a",
    "opchk0b", "opchk10", "opchk11", "opchk12", "opchk13", "opchk14", "opchk15", "opchk16",
    "opchk17", "opchk18", "opchk19", "opchk1a", "opchk1b", "pcochk00", "pcochk01", "pcochk02",
    "pcochk03", "pcochk04", "pcochk05", "pcochk06", "pcochk07", "pcochk08", "pcochk09", "pcochk0a",
    "pcochk0b", "pcochk0c", "option1d", "option1e", "option1f",
];

/// The first showing.
pub const FIRST: (i32, i32, i32) = (2, 0x215, 2);
/// The wait after it (`0x43f770(500)`).
pub const FIRST_WAIT_MS: u64 = 500;

/// The backgrounds: EXIT under the pointer, and at rest.
const BACK_EXIT: usize = 0;
const BACK: usize = 1;
/// Row `r`'s lit heading is `PICTURES[LIT_HEADING + r]`, at rest
/// `PICTURES[HEADING + r]`.
const LIT_HEADING: usize = 1;
const HEADING: usize = 41;
/// Row `r`'s first value picture, lit and at rest.
const LIT_VALUE: [usize; 4] = [0, 5, 7, 12];
const VALUE: [usize; 4] = [0, 17, 19, 24];
/// The hit map of the values and EXIT (ids 4–16).
const VALUE_HIT: usize = 29;
/// Each row's number of values, and the hit id of its first value.
const COUNT: [usize; 5] = [0, 2, 5, 5, 0];
const FIRST_ID: [usize; 5] = [0, 4, 6, 11, 16];
const EXIT_ROW: usize = 4;
const IDS: usize = 17;
/// The row of each hit id (`0x15c` in the frame).
const ROW_OF: [usize; IDS] = [0, 1, 2, 3, 1, 1, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 4];
/// The value each hit id stands for (`0x118`).
const VALUE_OF: [usize; IDS] = [0, 1, 2, 3, 0, 1, 0, 1, 2, 3, 4, 0, 1, 2, 3, 4, 0];
/// Where the keys put the pointer for each hit id (`0xd4`, `0x2c`).
const POINTER: [(i32, i32); IDS] = [
    (0, 0),
    (0, 109),
    (0, 217),
    (0, 320),
    (297, 154),
    (514, 154),
    (125, 260),
    (251, 260),
    (400, 260),
    (541, 260),
    (680, 260),
    (127, 364),
    (254, 364),
    (400, 364),
    (542, 364),
    (682, 364),
    (400, 460),
];
/// The continues each value of row 3 stands for (`0xc0`).
const CONTINUES: [i32; 5] = [0, 3, 5, 7, 10];
/// The value shown for the engine's continues 0–10 (`0x2c`).
const CONTINUES_VALUE: [usize; 11] = [0, 0, 0, 1, 1, 2, 2, 3, 3, 3, 4];
/// What EXIT answers (`sys 9a` takes no variable; the engine returns 0).
const DONE: i32 = 0;

/// The value of row 3 for the engine's `continues`.
fn continues_value(continues: i32) -> usize {
    CONTINUES_VALUE[usize::try_from(continues).unwrap_or(0).min(10)]
}

/// `sys 9a`.
#[derive(Clone)]
pub struct Options {
    canvas: Canvas,
    backs: [Canvas; 2],
    pieces: Vec<Option<Piece>>,
    map: Vec<u8>,
    /// The value of rows 1–3 (index 0 unused).
    pub values: [usize; 4],
    /// The hit id under the pointer.
    under: usize,
    /// The row under the pointer.
    pub hover: usize,
    /// The row last under the pointer.
    last: usize,
}

impl Options {
    pub fn new(assets: &mut Assets, options: &MinigameOptions) -> Self {
        let backs =
            [BACK_EXIT, BACK].map(|i| canvas_of(assets.picture(PICTURES[i], &["crgb"]).as_ref()));
        let pieces: Vec<_> = (PICTURES.iter().enumerate())
            .map(|(i, &name)| {
                (i > BACK)
                    .then(|| Piece::load(assets, name, None))
                    .flatten()
            })
            .collect();
        let mut map = vec![0u8; SCREEN.0 * SCREEN.1];
        for id in 1..IDS {
            let picture = if id < FIRST_ID[1] {
                LIT_HEADING + id
            } else {
                VALUE_HIT + id - FIRST_ID[1]
            };
            if let Some(piece) = &pieces[picture] {
                mark(&mut map, piece, id as u8);
            }
        }
        let value = |v: i32, count: usize| usize::try_from(v).unwrap_or(0).min(count - 1);
        let values = [
            0,
            value(options.typing[0], COUNT[1]),
            value(options.typing[1], COUNT[2]),
            continues_value(options.typing[2]),
        ];
        Self {
            canvas: backs[BACK].clone(),
            backs,
            pieces,
            map,
            values,
            under: 0,
            hover: 0,
            last: 0,
        }
    }

    /// The options as the engine keeps them (the quiz's kept as they were).
    pub fn result(&self, options: &MinigameOptions) -> MinigameOptions {
        MinigameOptions {
            typing: [
                self.values[1] as i32,
                self.values[2] as i32,
                CONTINUES[self.values[3]],
            ],
            ..*options
        }
    }

    fn draw_piece(&mut self, i: usize) {
        if let Some(piece) = &self.pieces[i] {
            piece.draw_on(&mut self.canvas);
        }
    }

    /// Row 1–3's heading and value, lit or at rest.
    fn draw_row(&mut self, row: usize, lit: bool) {
        let (heading, value) = if lit {
            (LIT_HEADING, LIT_VALUE[row])
        } else {
            (HEADING, VALUE[row])
        };
        self.draw_piece(heading + row);
        self.draw_piece(value + self.values[row]);
    }

    /// The whole screen again: with EXIT lit or at rest.
    fn fill(&mut self, lit: bool) {
        self.canvas = self.backs[if lit { BACK_EXIT } else { BACK }].clone();
        let values = if lit { LIT_VALUE } else { VALUE };
        for row in 1..EXIT_ROW {
            self.draw_piece(values[row] + self.values[row]);
        }
    }

    /// Draws row `row` lit or not; whether it cross-fades (EXIT).
    fn light(&mut self, row: usize, lit: bool) -> bool {
        match row {
            1..=3 => {
                self.draw_row(row, lit);
                false
            }
            EXIT_ROW => {
                self.fill(lit);
                true
            }
            _ => false,
        }
    }

    pub fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        self.under = at(&self.map, x, y).unwrap_or(0);
        let row = ROW_OF[self.under];
        if row == self.hover {
            return Vec::new();
        }
        let mut fade = self.light(self.hover, false);
        self.hover = row;
        if row > 0 {
            self.last = row;
            fade |= self.light(row, true);
        }
        vec![if fade {
            Cue::Fade(FADE_IN)
        } else {
            Cue::Redraw
        }]
    }

    /// The pointer onto the value of `row` (EXIT's centre).
    fn pointer_to(&mut self, row: usize) -> Vec<Cue> {
        let value = if row < EXIT_ROW { self.values[row] } else { 0 };
        let (x, y) = POINTER[FIRST_ID[row] + value];
        self.point(x, y)
    }

    /// Up (`-1`) or Down (`1`), round rows 1–4.
    pub fn step(&mut self, direction: i32) -> Vec<Cue> {
        self.last = match (direction < 0, self.last) {
            (true, 0 | 1) => EXIT_ROW,
            (true, n) => n - 1,
            (false, 0 | EXIT_ROW) => 1,
            (false, n) => n + 1,
        };
        self.pointer_to(self.last)
    }

    /// Left (`-1`) or Right (`1`): the value of the row last under the
    /// pointer, round.
    pub fn side(&mut self, direction: i32) -> Vec<Cue> {
        let row = self.last;
        let count = COUNT[row];
        if count == 0 {
            return Vec::new();
        }
        let value = self.values[row];
        self.values[row] = if direction < 0 {
            value.checked_sub(1).unwrap_or(count - 1)
        } else if value + 1 == count {
            0
        } else {
            value + 1
        };
        let mut cues = self.pointer_to(row);
        self.draw_row(row, true);
        if cues.is_empty() {
            cues.push(Cue::Redraw);
        }
        cues
    }

    /// A click at `at`, or Enter (`None`) on what is under the pointer.
    pub fn pick(&mut self, at_: Option<(i32, i32)>) -> Vec<Cue> {
        let id = at_.map_or(self.under, |(x, y)| at(&self.map, x, y).unwrap_or(0));
        match ROW_OF[id] {
            EXIT_ROW => vec![Cue::Answer(DONE)],
            row @ 1..=3 if id >= FIRST_ID[1] => {
                self.values[row] = VALUE_OF[id];
                self.draw_row(row, true);
                vec![Cue::Redraw]
            }
            _ => Vec::new(),
        }
    }

    /// Where the pointer starts with `MouseMove`, and where a click
    /// leaves: EXIT.
    pub fn exit(&self) -> (i32, i32) {
        POINTER[FIRST_ID[EXIT_ROW]]
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        let c = &self.canvas;
        canvas.copy_rgba(0, 0, c.width(), c.height(), c.rgba());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Canvas {
        Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32)
    }

    /// Options without pictures; the hit map puts each id's pointer
    /// place on it.
    fn options(typing: [i32; 3]) -> Options {
        let mut map = vec![0; SCREEN.0 * SCREEN.1];
        for (id, &(x, y)) in POINTER.iter().enumerate().skip(1) {
            map[y as usize * SCREEN.0 + x as usize] = id as u8;
        }
        let engine = MinigameOptions {
            typing,
            ..MinigameOptions::default()
        };
        Options {
            canvas: blank(),
            backs: [blank(), blank()],
            pieces: vec![None; PICTURES.len()],
            map,
            values: [
                0,
                engine.typing[0] as usize,
                engine.typing[1] as usize,
                continues_value(engine.typing[2]),
            ],
            under: 0,
            hover: 0,
            last: 0,
        }
    }

    #[test]
    fn the_tables_match_the_loader() {
        assert_eq!(PICTURES[LIT_HEADING + 1], "option1a");
        assert_eq!(PICTURES[HEADING + 3], "option1f");
        assert_eq!(PICTURES[LIT_VALUE[3] + 4], "opchk0b");
        assert_eq!(PICTURES[VALUE[1]], "opchk10");
        assert_eq!(PICTURES[VALUE[3] + 4], "opchk1b");
        assert_eq!(PICTURES[VALUE_HIT + 12], "pcochk0c");
        for row in 1..EXIT_ROW {
            let ids = FIRST_ID[row]..FIRST_ID[row] + COUNT[row];
            assert!(ids.clone().all(|id| ROW_OF[id] == row), "row {row}");
            assert!(ids.enumerate().all(|(v, id)| VALUE_OF[id] == v));
        }
        assert_eq!(ROW_OF[FIRST_ID[EXIT_ROW]], EXIT_ROW);
    }

    #[test]
    fn the_continues_read_back_to_their_value() {
        let o = options([1, 4, 4]);
        assert_eq!(o.values, [0, 1, 4, 1]);
        let kept = MinigameOptions {
            quiz_level: 2,
            ..MinigameOptions::default()
        };
        let result = o.result(&kept);
        assert_eq!(result.typing, [1, 4, 3]);
        assert_eq!(result.quiz_level, 2);
        assert_eq!(options([0, 0, 10]).result(&kept).typing[2], 10);
        assert_eq!(continues_value(-1), 0);
        assert_eq!(continues_value(99), 4);
    }

    #[test]
    fn the_keys_go_round_the_rows_and_values() {
        let mut o = options([0, 2, 0]);
        // Nothing under the pointer yet: Left and Right do nothing.
        assert!(o.side(1).is_empty());
        // Up from nothing: EXIT, which cross-fades.
        assert_eq!(o.step(-1), [Cue::Fade(FADE_IN)]);
        assert_eq!(o.hover, EXIT_ROW);
        assert!(o.side(1).is_empty());
        // Down from EXIT: row 1, fading back.
        assert_eq!(o.step(1), [Cue::Fade(FADE_IN)]);
        assert_eq!((o.hover, o.under), (1, 4));
        o.side(-1);
        assert_eq!(o.values[1], 1);
        assert_eq!(o.under, 5);
        o.side(1);
        assert_eq!(o.values[1], 0);
        o.step(1);
        assert_eq!((o.hover, o.under), (2, 8));
        o.side(1);
        o.side(1);
        o.side(1);
        assert_eq!(o.values[2], 0);
        // A value is taken by a click; a heading does nothing.
        assert_eq!(o.pick(Some(POINTER[14])), [Cue::Redraw]);
        assert_eq!(o.values[3], 3);
        assert!(o.pick(Some(POINTER[2])).is_empty());
        assert!(o.pick(Some((799, 0))).is_empty());
        // EXIT answers; Enter goes by the pointer.
        let (x, y) = o.exit();
        o.point(x, y);
        assert_eq!(o.pick(None), [Cue::Answer(DONE)]);
    }

    /// The options' pictures (needs `PBOX_GAME_DIR`; `VNR_SHOT_DIR`
    /// keeps `pbox-typing-options` and `pbox-typing-options-exit`).
    #[test]
    fn draws_its_pictures() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let mut assets = Assets::open(std::path::Path::new(&dir)).unwrap();
        let mut o = Options::new(&mut assets, &MinigameOptions::default());
        let missing: Vec<_> = (o.pieces.iter().enumerate().skip(BACK + 1))
            .filter(|(_, p)| p.is_none())
            .map(|(i, _)| PICTURES[i])
            .collect();
        assert!(missing.is_empty(), "missing {missing:?}");
        // Every pointer place of the keys hits its own id.
        for (id, &(x, y)) in POINTER.iter().enumerate().skip(FIRST_ID[1]) {
            assert_eq!(at(&o.map, x, y), Some(id), "id {id} at ({x}, {y})");
        }
        let shots = std::env::var_os("VNR_SHOT_DIR").map(std::path::PathBuf::from);
        let save = |o: &Options, name: &str| {
            if let Some(out) = &shots {
                let mut canvas = blank();
                o.draw(&mut canvas);
                canvas.save_png(&out.join(format!("{name}.png"))).unwrap();
            }
        };
        o.step(1);
        o.side(1);
        o.step(1);
        o.step(1);
        o.side(-1);
        save(&o, "pbox-typing-options");
        o.step(1);
        save(&o, "pbox-typing-options-exit");
    }
}
