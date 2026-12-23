//! A question of クイズDEぽんぽん (`sys 50`, `QuizRound` `0x436310`, its
//! screen `0x436850`).
//!
//! The engine picks the question and puts the answers in their slots
//! ([`Round`]); this screen asks it:
//!
//! - It draws its pictures at 0,0 (all 800×600 `.char` of the table at
//!   `0xdaa0ec`, `LoadQuizImages` `0x435730`): the bubble, the frame with
//!   the answer panel, the opponent's heading, lives, norma, continues and
//!   level, over the scene. The bubble is tinted by the message window's
//!   colour (`0x420af0` with `MesWin_R/G/B`), blue by default.
//! - The opponent's voice for the question plays first ([`Cue::Voice`]),
//!   and input waits for it (any input cuts the wait; the voice goes on).
//!   The timer runs from the start: every `tick_ms` one more lamp lights
//!   (`QT01`–`QT30`); half way the opponent speaks again; one step after
//!   the last lamp the time is up (wrong).
//! - The pointer over an answer (label and text) shows it in red. Up and
//!   Down change rows, Left and Right columns, from the last answer under
//!   the pointer (from none: Up and Left the last slot, Down and Right the
//!   first). Keys 1–4 pick that slot, empty or not; Enter or a click picks
//!   the answer under the pointer. Escape does nothing.
//! - Right: `SE021`, the opponent's voice and `QMAR` (a circle) at the
//!   right; wrong: `SE022`, the voice, `QBAT` (a cross) at the left, and a
//!   mark on each slot, `Qmas` on the correct one, `Qbas` on the others.
//!   The screen waits for the sound, then for the voice (input cuts each
//!   wait), takes the circle or cross away (the marks stay) and answers 0
//!   (right) or 1 (wrong).
//!
//! The text (`0x4376b0` into the glyph slots) is laid out by the session
//! from [`QuizRound::texts`].

use vnr_adv2::assets::Assets;
use vnr_core::{Canvas, Color};

use super::Cue;
use crate::game::Round;
use crate::window::Piece;

/// The pictures of `0xdaa0ec`, in table order.
const PICTURES: [&str; 86] = [
    "QFUK", "QWAK", "QJ01", "QJ02", "QJ03", "QJ04", "QJ05", "QJ06", "QJ07", "QJ08", "QJ09", "QJ10",
    "QL01", "QL02", "QL03", "QN01", "QN02", "QN03", "QN04", "QN05", "QN06", "QN07", "QT01", "QT02",
    "QT03", "QT04", "QT05", "QT06", "QT07", "QT08", "QT09", "QT10", "QT11", "QT12", "QT13", "QT14",
    "QT15", "QT16", "QT17", "QT18", "QT19", "QT20", "QT21", "QT22", "QT23", "QT24", "QT25", "QT26",
    "QT27", "QT28", "QT29", "QT30", "QT31", "QMAR", "QBAT", "QZ00", "QZ01", "QZ02", "QZ03", "QZ04",
    "QZ05", "QZ06", "QZ07", "QZ08", "QZ09", "QZ10", "QLEV1", "QLEV2", "QLEV3", "QKON", "QKON9",
    "QKON8", "QKON7", "QKON6", "QKON5", "QKON4", "QKON3", "QKON2", "QKON1", "QKON0", "QYNA",
    "QYNB", "QYNC", "QOVE", "QMAS", "QBAS",
];
const BUBBLE: usize = 0;
const FRAME: usize = 1;
/// `QL01` is lives + 11 (lives 0 would draw `QJ10`).
const LIVES: usize = 11;
const NORMA: usize = 14;
/// `QT01` (the first lamp) is 22 + 0.
const LAMPS: usize = 22;
const RIGHT: usize = 53;
const WRONG: usize = 54;
const CONTINUES: usize = 55;
const LEVEL: usize = 66;
const CORRECT_MARK: usize = 84;
const OTHER_MARK: usize = 85;

/// The opponent's heading by category (a stack table of `0x436850`, from
/// 0); others draw the bubble again.
const OPPONENT: [usize; 20] = [0, 0, 0, 10, 0, 0, 0, 0, 0, 0, 2, 5, 3, 6, 4, 7, 8, 11, 9, 0];

/// The timer's steps: lamps lit before the time is up, and the step on
/// which the opponent speaks again.
const STEPS: usize = 30;
const HALF: usize = 15;

/// The answer slots' boxes (x, y), 1–4.
const SLOTS: [(i32, i32); 4] = [(0x91, 0x1d5), (400, 0x1d5), (0x91, 0x211), (400, 0x211)];
/// An answer's hit rectangle (label and text), from its box.
const HIT: (i32, i32, i32, i32) = (0x13, 5, 0xd9, 0x37);
/// Where the keys put the pointer, from the box (`0x427830`).
const POINTER: (i32, i32) = (0x1c, 0x1e);

/// The question's number and text: x, y, width, height.
const NUMBER_BOX: (i32, i32, i32, i32) = (0x5d, 0x122, 0x266, 0x86);
/// The text starts this far right of the box, after the number.
const QUESTION_LEFT: i32 = 0x65;
/// The gap between a label and its text (the text's width loses it).
pub const LABEL_GAP: i32 = 8;
/// An answer's text starts this far right of its box, after the label.
const ANSWER_LEFT: i32 = 0x1b;
/// Glyph size and the gap between lines.
pub const TEXT_SIZE: i32 = 0x1c;
pub const LINE_GAP: i32 = 4;
/// Rows a block keeps (`0x437900`).
pub const MAX_ROWS: usize = 20;

/// The battle voices: the question, half the time gone, right, wrong.
pub const VOICE_QUESTION: u8 = 0;
pub const VOICE_HALF: u8 = 1;
pub const VOICE_RIGHT: u8 = 2;
pub const VOICE_WRONG: u8 = 3;
/// Right and wrong.
pub const SOUND_RIGHT: &str = "SE021";
pub const SOUND_WRONG: &str = "SE022";

/// The text styles of `0x41be60`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// `0x30`: ＭＳ Ｐ明朝 bold, (240, 240, 232).
    Label,
    /// `0x33`: (240, 240, 232).
    Plain,
    /// `0x34`: red (240, 0, 0).
    Lit,
}

/// One block of text and where `0x4376b0` lays it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBox {
    pub text: String,
    /// x, y, width and height; a label's neighbour starts after the
    /// label's widest line ([`TextBox::after`]).
    pub rect: (i32, i32, i32, i32),
    /// Its label: the text moves right by the label's width and loses it
    /// plus [`LABEL_GAP`] from its width.
    pub after: Option<usize>,
    /// Centred up and down in its box.
    pub centre_y: bool,
    /// Drawn on another block's first row: the original draws the
    /// number's glyphs at the question's (`0x436850` takes block 5's x
    /// with block 0's y), so the number sits on the question's line.
    pub row_of: Option<usize>,
    /// ＭＳ Ｐ明朝 bold (the labels); else ＭＳ Ｐゴシック.
    pub mincho: bool,
    pub ink: Ink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The opponent's question voice plays.
    Opening,
    Asking,
    /// The right or wrong sound plays, then the voice.
    Sound,
    Voice,
    Done,
}

/// `sys 50`.
#[derive(Clone)]
pub struct QuizRound {
    round: Round,
    pictures: Vec<Option<Piece>>,
    phase: Phase,
    /// Lamps lit.
    lamps: usize,
    next_step: Option<u64>,
    /// The slot under the pointer, and the last one there (0 none).
    hover: usize,
    last: usize,
    /// The slot picked (0 none: the time ran out or the slot was empty).
    picked: usize,
    right: bool,
    /// Whether the sound and the voice play, as the session last said.
    sound_on: bool,
    voice_on: bool,
    /// Whether the wait started this tick (the audio has not begun yet).
    fresh: bool,
}

impl QuizRound {
    /// `window` is the message window's colour, which tints the bubble.
    pub fn new(assets: &mut Assets, round: Round, window: Color) -> Self {
        let tint = [window.r, window.g, window.b].map(i32::from);
        let pictures = (PICTURES.iter().enumerate())
            .map(|(i, name)| Piece::load(assets, name, (i == BUBBLE).then_some(tint)))
            .collect();
        Self {
            round,
            pictures,
            phase: Phase::Opening,
            lamps: 0,
            next_step: None,
            hover: 0,
            last: 0,
            picked: 0,
            right: false,
            sound_on: false,
            voice_on: false,
            fresh: true,
        }
    }

    pub fn round(&self) -> &Round {
        &self.round
    }

    fn count(&self) -> usize {
        self.round.answers.len()
    }

    /// The sound and voice channels play (`0x439910`, `0x440340`).
    pub fn hear(&mut self, sound: bool, voice: bool) {
        self.sound_on = sound;
        self.voice_on = voice;
    }

    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        let fresh = std::mem::replace(&mut self.fresh, false);
        match self.phase {
            Phase::Opening if fresh => {
                // The timer's clock starts before the voice's wait.
                self.next_step = Some(now + self.round.tick_ms);
                vec![Cue::Voice(VOICE_QUESTION)]
            }
            Phase::Opening if !self.voice_on => {
                self.phase = Phase::Asking;
                Vec::new()
            }
            Phase::Asking => self.step_timer(now),
            Phase::Sound if !fresh && !self.sound_on => {
                self.phase = Phase::Voice;
                Vec::new()
            }
            Phase::Voice if !self.voice_on => self.finish(),
            _ => Vec::new(),
        }
    }

    fn step_timer(&mut self, now: u64) -> Vec<Cue> {
        let next = *self.next_step.get_or_insert(now + self.round.tick_ms);
        if now < next {
            return Vec::new();
        }
        if self.lamps == STEPS {
            return self.choose(0);
        }
        let mut cues = Vec::new();
        if self.lamps == HALF {
            cues.push(Cue::Voice(VOICE_HALF));
        }
        self.lamps += 1;
        self.next_step = Some(now + self.round.tick_ms);
        cues.push(Cue::Redraw);
        cues
    }

    /// The answer `slot` (0 none): the result's sound, voice and mark.
    fn choose(&mut self, slot: usize) -> Vec<Cue> {
        self.picked = slot;
        self.right = slot != 0 && slot == self.round.correct;
        self.phase = Phase::Sound;
        self.fresh = true;
        let (sound, voice) = if self.right {
            (SOUND_RIGHT, VOICE_RIGHT)
        } else {
            (SOUND_WRONG, VOICE_WRONG)
        };
        vec![Cue::Sound(sound), Cue::Voice(voice), Cue::Redraw]
    }

    fn finish(&mut self) -> Vec<Cue> {
        self.phase = Phase::Done;
        vec![Cue::Redraw, Cue::Answer(i32::from(!self.right))]
    }

    /// Input cuts the waits for the voices and the result's sound.
    fn cut_wait(&mut self) -> Vec<Cue> {
        match self.phase {
            Phase::Opening if !self.fresh => self.phase = Phase::Asking,
            Phase::Sound if !self.fresh => self.phase = Phase::Voice,
            Phase::Voice => return self.finish(),
            _ => {}
        }
        Vec::new()
    }

    /// The slot whose hit rectangle holds `(x, y)` (0 none).
    fn at(&self, x: i32, y: i32) -> usize {
        let (dx, dy, w, h) = HIT;
        (SLOTS[..self.count()].iter())
            .position(|&(sx, sy)| {
                (sx + dx..sx + dx + w).contains(&x) && (sy + dy..sy + dy + h).contains(&y)
            })
            .map_or(0, |i| i + 1)
    }

    pub fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        if self.phase != Phase::Asking {
            return Vec::new();
        }
        self.set_hover(self.at(x, y))
    }

    fn set_hover(&mut self, slot: usize) -> Vec<Cue> {
        if slot == self.hover {
            return Vec::new();
        }
        self.hover = slot;
        if slot != 0 {
            self.last = slot;
        }
        vec![Cue::Redraw]
    }

    /// Up (`-1`, the wheel up) or Down (`1`): the other row.
    pub fn step(&mut self, direction: i32) -> Vec<Cue> {
        if self.phase != Phase::Asking {
            return self.cut_wait();
        }
        let n = self.count();
        let to = match self.last {
            1 => 3,
            2 => n,
            3 => 1,
            4 => 2,
            _ if direction < 0 => n,
            _ => 1,
        };
        self.move_to(to)
    }

    /// Left (`-1`) or Right (`1`): the other column.
    pub fn side(&mut self, direction: i32) -> Vec<Cue> {
        if self.phase != Phase::Asking {
            return self.cut_wait();
        }
        let n = self.count();
        let to = match self.last {
            1 => 2,
            2 => 1,
            3 => n,
            4 => 3,
            _ if direction < 0 => n,
            _ => 1,
        };
        self.move_to(to)
    }

    /// The pointer moves to slot `to` (if it has a box there).
    fn move_to(&mut self, to: usize) -> Vec<Cue> {
        match self.pointer_at(to) {
            Some((x, y)) => self.point(x, y),
            None => Vec::new(),
        }
    }

    /// Where the keys put the pointer for slot `slot`.
    pub fn pointer_at(&self, slot: usize) -> Option<(i32, i32)> {
        let (x, y) = *SLOTS[..self.count()].get(slot.checked_sub(1)?)?;
        Some((x + POINTER.0, y + POINTER.1))
    }

    /// Keys 1–4: that slot, whatever is there.
    pub fn number(&mut self, slot: usize) -> Vec<Cue> {
        if self.phase != Phase::Asking {
            return self.cut_wait();
        }
        let slot = if slot <= self.count() { slot } else { 0 };
        self.hover = slot;
        self.choose(slot)
    }

    /// A click at `at`, or Enter (`None`): the answer under the pointer.
    pub fn pick(&mut self, at: Option<(i32, i32)>) -> Vec<Cue> {
        if self.phase != Phase::Asking {
            return self.cut_wait();
        }
        if let Some((x, y)) = at {
            self.point(x, y);
        }
        match self.hover {
            0 => Vec::new(),
            slot => self.choose(slot),
        }
    }

    pub fn cancel(&mut self) -> Vec<Cue> {
        self.cut_wait()
    }

    /// Whether the question waits for an answer (the opening voice is
    /// over).
    pub fn asking(&self) -> bool {
        self.phase == Phase::Asking
    }

    /// Whether the answer is in (the screen waits for its sound and
    /// voice, or is done).
    pub fn answered(&self) -> bool {
        matches!(self.phase, Phase::Sound | Phase::Voice | Phase::Done)
    }

    /// The pictures, over the scene.
    pub fn draw(&self, canvas: &mut Canvas) {
        let r = &self.round;
        let opponent = usize::try_from(r.category)
            .ok()
            .and_then(|c| OPPONENT.get(c).copied())
            .unwrap_or(BUBBLE);
        let at = |base: usize, n: i32| usize::try_from(n).ok().map(|n| base + n);
        let layers = [
            Some(BUBBLE),
            Some(FRAME),
            Some(opponent),
            at(LIVES, r.lives),
            at(NORMA, r.norma),
            at(CONTINUES, r.continues),
            at(LEVEL, r.level),
            self.lamps.checked_sub(1).map(|t| LAMPS + t),
        ];
        for i in layers.into_iter().flatten() {
            if let Some(Some(piece)) = self.pictures.get(i) {
                piece.draw_on(canvas);
            }
        }
        if !self.answered() || self.right {
            if matches!(self.phase, Phase::Sound | Phase::Voice) {
                self.draw_picture(canvas, RIGHT, (0, 0));
            }
            return;
        }
        for (slot, &(x, y)) in SLOTS[..self.count()].iter().enumerate() {
            let mark = if slot + 1 == r.correct {
                CORRECT_MARK
            } else {
                OTHER_MARK
            };
            self.draw_picture(canvas, mark, (x, y));
        }
        if self.phase != Phase::Done {
            self.draw_picture(canvas, WRONG, (0, 0));
        }
    }

    fn draw_picture(&self, canvas: &mut Canvas, i: usize, (dx, dy): (i32, i32)) {
        if let Some(Some(piece)) = self.pictures.get(i) {
            canvas.draw(&piece.sprite, piece.x + dx, piece.y + dy, 255);
        }
    }

    /// The text blocks in the order `0x436850` lays them out: the
    /// question's number (0), the question (1), then each slot's label
    /// and answer.
    pub fn texts(&self) -> Vec<TextBox> {
        let r = &self.round;
        let digit = |n: i32| char::from_u32(0xff10 + n.clamp(0, 9) as u32).unwrap_or('０');
        let (x, y, w, h) = NUMBER_BOX;
        let mut texts = vec![
            TextBox {
                text: format!("問{}．", digit(r.number)),
                rect: (x, y, w, h),
                after: None,
                centre_y: false,
                row_of: Some(1),
                mincho: false,
                ink: Ink::Plain,
            },
            TextBox {
                text: r.question.clone(),
                rect: (QUESTION_LEFT, y, w, h),
                after: Some(0),
                centre_y: true,
                row_of: None,
                mincho: false,
                ink: Ink::Plain,
            },
        ];
        // Before the pointer moved, the labels keep their own style; the
        // first change of hover gives every slot plain or lit text.
        let lit = |slot: usize| {
            let shown = if self.picked != 0 {
                self.picked
            } else {
                self.hover
            };
            if shown == slot { Ink::Lit } else { Ink::Plain }
        };
        let touched = self.last != 0 || self.picked != 0;
        let (dx, dy, w, h) = HIT;
        for (i, (answer, &(sx, sy))) in r.answers.iter().zip(&SLOTS).enumerate() {
            let slot = i + 1;
            let label = texts.len();
            texts.push(TextBox {
                text: format!("{}．", digit(slot as i32)),
                rect: (sx + dx, sy + dy, w, h),
                after: None,
                centre_y: true,
                row_of: None,
                mincho: true,
                ink: if touched { lit(slot) } else { Ink::Label },
            });
            texts.push(TextBox {
                text: answer.clone(),
                rect: (sx + ANSWER_LEFT, sy + dy, w, h),
                after: Some(label),
                centre_y: true,
                row_of: None,
                mincho: false,
                ink: lit(slot),
            });
        }
        texts
    }
}

impl std::fmt::Debug for QuizRound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuizRound")
            .field("round", &self.round)
            .field("phase", &self.phase)
            .field("lamps", &self.lamps)
            .field("hover", &self.hover)
            .field("picked", &self.picked)
            .finish()
    }
}

impl PartialEq for QuizRound {
    fn eq(&self, other: &Self) -> bool {
        self.round == other.round
            && self.phase == other.phase
            && self.lamps == other.lamps
            && self.hover == other.hover
            && self.picked == other.picked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(count: usize, correct: usize) -> QuizRound {
        let round = Round {
            number: 1,
            category: 10,
            question: "Q".into(),
            answers: (1..=count).map(|i| format!("A{i}")).collect(),
            correct,
            tick_ms: 800,
            lives: 3,
            norma: 3,
            continues: 0,
            level: 0,
            voiced: true,
        };
        QuizRound {
            round,
            pictures: Vec::new(),
            phase: Phase::Opening,
            lamps: 0,
            next_step: None,
            hover: 0,
            last: 0,
            picked: 0,
            right: false,
            sound_on: false,
            voice_on: false,
            fresh: true,
        }
    }

    /// Past the question's voice, at time `now`.
    fn asking(r: &mut QuizRound, now: u64) {
        assert_eq!(r.tick(now), vec![Cue::Voice(VOICE_QUESTION)]);
        r.hear(false, true);
        assert!(r.tick(now + 10).is_empty());
        r.hear(false, false);
        r.tick(now + 20);
        assert_eq!(r.phase, Phase::Asking);
    }

    fn answer(cues: &[Cue]) -> Option<i32> {
        cues.iter().find_map(|c| match c {
            Cue::Answer(v) => Some(*v),
            _ => None,
        })
    }

    #[test]
    fn the_timer_lights_a_lamp_a_step_and_runs_out() {
        let mut r = round(4, 2);
        asking(&mut r, 0);
        let mut voices = Vec::new();
        let mut now = 0;
        while r.phase == Phase::Asking {
            now += 800;
            for cue in r.tick(now) {
                if let Cue::Voice(kind) = cue {
                    voices.push((r.lamps, kind));
                }
            }
        }
        // Thirty lamps, then the time is up on the next step.
        assert_eq!(now, 31 * 800);
        assert_eq!(r.lamps, STEPS);
        assert_eq!(voices, vec![(HALF + 1, VOICE_HALF), (STEPS, VOICE_WRONG)]);
        assert!(!r.right);
        assert_eq!(r.picked, 0);
    }

    #[test]
    fn keys_go_between_rows_and_columns() {
        let mut r = round(4, 1);
        asking(&mut r, 0);
        // From none: Down and Right the first slot, Up and Left the last.
        r.step(1);
        assert_eq!(r.hover, 1);
        r.step(1);
        assert_eq!(r.hover, 3);
        r.side(1);
        assert_eq!(r.hover, 4);
        r.step(-1);
        assert_eq!(r.hover, 2);
        r.side(-1);
        assert_eq!(r.hover, 1);
        let mut r = round(3, 1);
        asking(&mut r, 0);
        r.step(-1);
        assert_eq!(r.hover, 3);
        r.side(1);
        assert_eq!(r.hover, 3, "slot 3's column partner is the last slot");
        r.point(0, 0);
        assert_eq!(r.hover, 0);
        r.step(1);
        assert_eq!(r.hover, 1, "from the last slot under the pointer");
    }

    #[test]
    fn the_pointer_lights_its_answer() {
        let mut r = round(4, 1);
        asking(&mut r, 0);
        let (x, y) = r.pointer_at(2).unwrap();
        assert_eq!(r.point(x, y), vec![Cue::Redraw]);
        let inks: Vec<Ink> = r.texts().iter().map(|t| t.ink).collect();
        use Ink::*;
        assert_eq!(
            inks,
            [
                Plain, Plain, Plain, Plain, Lit, Lit, Plain, Plain, Plain, Plain
            ]
        );
        // Before any hover, the labels keep their style.
        let r = round(2, 1);
        let inks: Vec<Ink> = r.texts().iter().map(|t| t.ink).collect();
        assert_eq!(inks, [Plain, Plain, Label, Plain, Label, Plain]);
        assert_eq!(r.texts()[0].text, "問１．");
        assert_eq!(r.texts()[4].text, "２．");
    }

    #[test]
    fn a_right_answer_waits_for_its_sound_and_voice() {
        let mut r = round(4, 3);
        asking(&mut r, 0);
        let (x, y) = r.pointer_at(3).unwrap();
        let cues = r.pick(Some((x, y)));
        assert_eq!(
            cues,
            vec![
                Cue::Sound(SOUND_RIGHT),
                Cue::Voice(VOICE_RIGHT),
                Cue::Redraw
            ]
        );
        // The sound starts with the cue: the first tick does not end it.
        r.hear(false, false);
        assert!(r.tick(100).is_empty());
        r.hear(true, true);
        assert!(r.tick(200).is_empty());
        r.hear(false, true);
        r.tick(300);
        assert_eq!(r.phase, Phase::Voice);
        // Input cuts the voice's wait.
        assert_eq!(answer(&r.pick(None)), Some(0));
    }

    #[test]
    fn number_keys_pick_slots_even_empty_ones() {
        let mut r = round(3, 1);
        asking(&mut r, 0);
        let cues = r.number(4);
        assert!(cues.contains(&Cue::Sound(SOUND_WRONG)));
        assert_eq!(r.picked, 0);
        let mut r = round(3, 2);
        asking(&mut r, 0);
        r.number(2);
        assert!(r.right);
        r.tick(10);
        r.hear(false, false);
        r.tick(20);
        assert_eq!(answer(&r.tick(30)), Some(0));
        assert_eq!(r.phase, Phase::Done);
    }

    /// The pictures of a wrong answer with half the lamps lit (needs
    /// `PBOX_GAME_DIR`; `VNR_SHOT_DIR` keeps `pbox-quiz-round-pictures`).
    #[test]
    fn draws_its_pictures() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let mut assets = Assets::open(std::path::Path::new(&dir)).unwrap();
        let mut r = QuizRound::new(&mut assets, round(4, 2).round, Color::rgb(0, 0, 150));
        assert!(
            r.pictures.iter().all(Option::is_some),
            "a picture is missing"
        );
        r.lamps = HALF;
        let mut canvas = Canvas::new(800, 600);
        r.draw(&mut canvas);
        let dark = |c: vnr_core::Color| u32::from(c.r) + u32::from(c.g) + u32::from(c.b) < 30;
        // No cross yet; the bubble is there.
        assert!(dark(canvas.pixel(100, 150)));
        assert!(!dark(canvas.pixel(400, 350)));
        r.phase = Phase::Voice;
        r.picked = 1;
        canvas = Canvas::new(800, 600);
        r.draw(&mut canvas);
        assert!(!dark(canvas.pixel(140, 190)), "the cross");
        if let Some(out) = std::env::var_os("VNR_SHOT_DIR") {
            let path = std::path::Path::new(&out).join("pbox-quiz-round-pictures.png");
            canvas.save_png(&path).unwrap();
        }
    }

    #[test]
    fn enter_needs_an_answer_under_the_pointer() {
        let mut r = round(4, 1);
        asking(&mut r, 0);
        assert!(r.pick(None).is_empty());
        assert!(r.pick(Some((0, 0))).is_empty());
        assert!(r.cancel().is_empty());
        assert_eq!(r.phase, Phase::Asking);
    }
}
