//! The stage's HUD and the quiz screen, as `M-UNITY.sdll` builds them
//! (`FUN_10001f90`) and shows them (`Stage_DrawHud` `0x10003830`,
//! `FUN_10002a00`, `FUN_10002c90`, `Quiz_Ask` `0x10003c80`, `Quiz_Run`
//! `0x100040a0`).
//!
//! Layers, back to front (the smaller z is nearer): the `TOPBAR` and the
//! plates' frames (z 950), the plate under the pointer (920), digits and
//! text (900), the ○ or × of an answer (800).

use std::sync::Arc;

use overflow_mainsystem::Cmap;
use overflow_mainsystem::quiz::Question;
use vnr_core::{Canvas, Color, Font, Sprite, TextStyle};
use vnr_mainsystem::assets::{Assets, Picture};
use vnr_mainsystem::message::{Pen, cut};

use crate::quiz::Asked;

pub const TOPBAR: &str = "GRAPHIC/QUIZ/TOPBAR.CHR";
pub const TOPBAR_SHEET: &str = "GRAPHIC/QUIZ/TOPBAR.TEXB";
pub const CHIP_SHEET: &str = "GRAPHIC/QUIZ/CHIP.TEXB";
pub const QUESTION_FRAME: &str = "GRAPHIC/QUIZ/WAKU1.CHR";
pub const ANSWER_FRAME: &str = "GRAPHIC/QUIZ/WAKU2.CHR";
pub const CLICK_MAP: &str = "GRAPHIC/QUIZ/QUIZ.CMAP";
pub const RIGHT_MARK: &str = "GRAPHIC/QUIZ/MARU.CHR";
pub const WRONG_MARK: &str = "GRAPHIC/QUIZ/BATU.CHR";

/// Where `FUN_10001f90` moves the pictures (`FUN_1000b5b0` adds the
/// `CHR`'s own offset).
const QUESTION_FRAME_AT: (i32, i32) = (0x1c, 0x14c);
const ANSWER_FRAME_AT: (i32, i32) = (0x42, 0x1f5);
const RIGHT_MARK_AT: (i32, i32) = (0xb6, 0x6f);
const WRONG_MARK_AT: (i32, i32) = (0xdd, 0x98);

/// The stage clock: three `TOPBAR.TEXB` digits (32 x 44, digit `d` at
/// `32 d`) at x `0x160 + 32 i`, y 0x22.
const CLOCK_AT: (i32, i32) = (0x160, 0x22);
const CLOCK_DIGIT: (u32, u32) = (0x20, 0x2c);
/// The enemy's hit points, stars left to right; lives, hearts right to
/// left. At most five of each.
const STARS: (i32, i32, i32) = (0xf, 9, 0x28);
const STAR_CUT: (u32, u32, u32, u32) = (0x160, 0, 0x20, 0x1c);
const HEARTS: (i32, i32, i32) = (0x2ea, 8, -0x24);
const HEART_CUT: (u32, u32, u32, u32) = (0x140, 0, 0x20, 0x1f);
const CHIPS: usize = 5;

/// The question clock: two `CHIP.TEXB` digits (35 x 45, digit `d` at
/// `36 d`) at x `0x6b + 40 i`, y 0x19a.
const QUESTION_CLOCK_AT: (i32, i32, i32) = (0x6b, 0x19a, 0x28);
const QUESTION_DIGIT: (u32, u32, u32) = (0x24, 0x23, 0x2d);
/// The stage's number (`Stage_Begin`): `CHIP.TEXB` (`20 (n - 1)`, 0x2e),
/// 20 x 27, at (0x2bd, 0x1b9).
const STAGE_NUMBER_AT: (i32, i32) = (0x2bd, 0x1b9);
const STAGE_NUMBER_CUT: (u32, u32, u32) = (0x14, 0x2e, 0x1b);
const STAGE_NUMBERS: u32 = 4;
/// The plate under the pointer: `CHIP.TEXB` (0x84, 0x2e), 285 x 33, over
/// the plate's rectangle (`DAT_1001b050`).
const HIGHLIGHT_CUT: (u32, u32) = (0x84, 0x2e);
const PLATE: (i32, i32) = (0x11d, 0x21);
const PLATES: [(i32, i32); 4] = [(0x71, 0x200), (0x192, 0x200), (0x71, 0x225), (0x192, 0x225)];

/// The question's text object (`Stage + 8`): 430 x 100 at (188, 371); its
/// three lines at (8, 5 + 33 i), font 0 (ＭＳ ゴシック, 24 px, bold).
const QUESTION_AT: (i32, i32) = (0xbc, 0x173);
const QUESTION_SIZE: (u32, u32) = (0x1ae, 100);
const QUESTION_LINE: (i32, i32, i32) = (8, 5, 0x21);
/// An answer's text object: 285 x 33 at (0x76, 0x204), moved 0x120 right
/// for plates 1 and 3 and 0x25 down for plates 2 and 3; font 1
/// (ＭＳ Ｐゴシック, 24 px, bold), centred (`(285 - width) / 2`).
const ANSWER_AT: (i32, i32) = (0x76, 0x204);
const ANSWER_STEP: (i32, i32) = (0x120, 0x25);
const QUIZ_TEXT_SIZE: f32 = 24.0;

/// A pointer move counts when it goes more than 3 pixels (the sum of both
/// axes) from where it last counted (`FUN_10006500`).
const POINTER_SLACK: i32 = 3;

/// The pictures of the HUD and the quiz screen.
pub struct Pictures {
    topbar: Option<Picture>,
    clock_digits: Vec<Arc<Sprite>>,
    star: Arc<Sprite>,
    heart: Arc<Sprite>,
    question_frame: Option<Picture>,
    answer_frame: Option<Picture>,
    question_digits: Vec<Arc<Sprite>>,
    stage_numbers: Vec<Arc<Sprite>>,
    highlight: Arc<Sprite>,
    right_mark: Option<Picture>,
    wrong_mark: Option<Picture>,
    click_map: Option<Cmap>,
}

fn piece(sheet: &Option<Picture>, (x, y, w, h): (u32, u32, u32, u32)) -> Arc<Sprite> {
    Arc::new(match sheet {
        Some(sheet) => cut(&sheet.sprite, x, y, w, h),
        None => Sprite::from_rgba(0, 0, Vec::new()),
    })
}

fn draw_picture(canvas: &mut Canvas, picture: &Option<Picture>, (x, y): (i32, i32)) {
    if let Some(p) = picture {
        canvas.draw(&p.sprite, x + p.x, y + p.y, 255);
    }
}

impl Pictures {
    pub fn load(assets: &mut Assets) -> Self {
        let topbar_sheet = assets.picture(TOPBAR_SHEET);
        let chip_sheet = assets.picture(CHIP_SHEET);
        let (w, h) = CLOCK_DIGIT;
        let clock_digits = (0..10)
            .map(|d| piece(&topbar_sheet, (d * w, 0, w, h)))
            .collect();
        let (step, w, h) = QUESTION_DIGIT;
        let question_digits = (0..10)
            .map(|d| piece(&chip_sheet, (d * step, 0, w, h)))
            .collect();
        let (w, y, h) = STAGE_NUMBER_CUT;
        let stage_numbers = (0..STAGE_NUMBERS)
            .map(|n| piece(&chip_sheet, (n * w, y, w, h)))
            .collect();
        let (x, y) = HIGHLIGHT_CUT;
        let (w, h) = (PLATE.0 as u32, PLATE.1 as u32);
        Self {
            topbar: assets.picture(TOPBAR),
            clock_digits,
            star: piece(&topbar_sheet, STAR_CUT),
            heart: piece(&topbar_sheet, HEART_CUT),
            question_frame: assets.picture(QUESTION_FRAME),
            answer_frame: assets.picture(ANSWER_FRAME),
            question_digits,
            stage_numbers,
            highlight: piece(&chip_sheet, (x, y, w, h)),
            right_mark: assets.picture(RIGHT_MARK),
            wrong_mark: assets.picture(WRONG_MARK),
            click_map: assets.click_map(CLICK_MAP),
        }
    }

    /// The plate (0 … 3) at a point of the screen (`FUN_1000a1e0`: the
    /// click map's region less one).
    pub fn plate_at(&self, (x, y): (i32, i32)) -> Option<usize> {
        let region = self.click_map.as_ref()?.region_at(x, y);
        let plate = usize::from(region).checked_sub(1)?;
        (plate < PLATES.len()).then_some(plate)
    }
}

/// What the HUD shows (`Stage + 0x8c`, `0x74`, `0x6c`).
pub struct Hud {
    /// Seconds left on the stage clock; `None` when stopped (shown as 000).
    pub clock: Option<u32>,
    pub hit_points: u32,
    pub lives: u32,
}

/// `FUN_10002a00` and `Stage_DrawHud`: the `TOPBAR`, the stage clock, the
/// enemy's stars and the player's hearts (stages 1 to 4).
pub fn draw_hud(canvas: &mut Canvas, pictures: &Pictures, hud: &Hud) {
    draw_picture(canvas, &pictures.topbar, (0, 0));
    let mut value = hud.clock.unwrap_or(0) as usize;
    for i in 0..3 {
        // Hundreds, tens, units, as the original counts them out.
        let digit = (value / 100) % 10;
        value = (value % 100) * 10;
        if let Some(d) = pictures.clock_digits.get(digit) {
            let x = CLOCK_AT.0 + CLOCK_DIGIT.0 as i32 * i;
            canvas.draw(d, x, CLOCK_AT.1, 255);
        }
    }
    for i in 0..hud.hit_points.min(CHIPS as u32) as i32 {
        let (x, y, step) = STARS;
        canvas.draw(&pictures.star, x + step * i, y, 255);
    }
    for i in 0..hud.lives.min(CHIPS as u32) as i32 {
        let (x, y, step) = HEARTS;
        canvas.draw(&pictures.heart, x + step * i, y, 255);
    }
}

/// A key of the quiz (`Quiz_Run`): the four moves of the input module
/// (0 … 3) and its action 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuizKey {
    Up,
    Down,
    Left,
    Right,
    Confirm,
}

/// A question on the screen (`Quiz_Ask`, `Quiz_Run`).
pub struct QuizScreen {
    pub asked: Asked,
    /// `QUESTION0..2` as its three lines.
    question: [String; 3],
    /// What each plate shows (`ANSER<order[i]>`).
    answers: [String; 4],
    /// The stage's number, 1 … 4.
    stage: usize,
    /// The plate under the pointer or chosen by the keys (`Stage + 100`).
    pub hover: Option<usize>,
    /// Where the pointer last counted (`Stage + 0x58`).
    pointer: (i32, i32),
}

impl QuizScreen {
    /// `Quiz_Ask`: the question and its plates; the plate under the pointer
    /// is lit at once.
    pub fn new(
        asked: Asked,
        question: &Question,
        stage: usize,
        pointer: (i32, i32),
        pictures: &Pictures,
    ) -> Self {
        let answers = std::array::from_fn(|i| {
            let answer = usize::from(asked.order[i]);
            question.answers.get(answer).cloned().unwrap_or_default()
        });
        Self {
            asked,
            question: question.lines.clone(),
            answers,
            stage,
            hover: pictures.plate_at(pointer),
            pointer,
        }
    }

    /// One frame of `Quiz_Run`'s input: a click on the lit plate or the
    /// confirm key picks it; a pointer moved more than 3 pixels lights the
    /// plate under it; otherwise the first of the move keys moves the
    /// light (from none: up lights plate 2, down 0, left 1, right 0).
    /// Returns the plate picked.
    pub fn input(
        &mut self,
        pictures: &Pictures,
        pointer: (i32, i32),
        click: Option<(i32, i32)>,
        keys: &[QuizKey],
    ) -> Option<usize> {
        if let Some(at) = click {
            if let Some(plate) = pictures.plate_at(at)
                && self.hover == Some(plate)
            {
                return Some(plate);
            }
        } else if keys.contains(&QuizKey::Confirm)
            && let Some(plate) = self.hover
        {
            return Some(plate);
        }
        let moved = (pointer.0 - self.pointer.0).abs() + (pointer.1 - self.pointer.1).abs();
        if moved > POINTER_SLACK {
            self.pointer = pointer;
            self.hover = pictures.plate_at(pointer);
            return None;
        }
        let key = [QuizKey::Up, QuizKey::Down, QuizKey::Left, QuizKey::Right]
            .into_iter()
            .find(|k| keys.contains(k));
        if let Some(key) = key {
            self.hover = Some(match (key, self.hover) {
                (QuizKey::Up, None) => 2,
                (QuizKey::Left, None) => 1,
                (_, None) => 0,
                (QuizKey::Up | QuizKey::Down, Some(p)) => p ^ 2,
                (_, Some(p)) => p ^ 1,
            });
        }
        None
    }

    /// `FUN_10002c90` with the quiz on: the plates' frames, the lit plate,
    /// the question clock (seconds shown), the stage's number and the text.
    /// The question's font is the answers' when it has none of its own.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        pictures: &Pictures,
        seconds: u32,
        (question_font, answer_font): (Option<&mut Font>, &mut Font),
        (pen, overlay): (&mut Pen, bool),
    ) {
        draw_picture(canvas, &pictures.question_frame, QUESTION_FRAME_AT);
        draw_picture(canvas, &pictures.answer_frame, ANSWER_FRAME_AT);
        if let Some(plate) = self.hover
            && let Some(&(x, y)) = PLATES.get(plate)
        {
            canvas.draw(&pictures.highlight, x, y, 255);
        }
        let mut value = seconds as usize;
        for i in 0..2 {
            let digit = (value / 10) % 10;
            value = (value % 10) * 10;
            if let Some(d) = pictures.question_digits.get(digit) {
                let (x, y, step) = QUESTION_CLOCK_AT;
                canvas.draw(d, x + step * i, y, 255);
            }
        }
        if let Some(n) = (self.stage.checked_sub(1)).and_then(|i| pictures.stage_numbers.get(i)) {
            canvas.draw(n, STAGE_NUMBER_AT.0, STAGE_NUMBER_AT.1, 255);
        }
        let style = text_style();
        // The text object cuts what goes past its 430 x 100 (one line of
        // the game does, by 10 pixels); the overlay, whole characters.
        let (w, h) = QUESTION_SIZE;
        let (ox, oy) = QUESTION_AT;
        let mono = question_font.is_some();
        let font = question_font.unwrap_or(&mut *answer_font);
        if overlay {
            pen.set_mincho(mono);
            for (i, line) in self.question.iter().enumerate() {
                let (x, y, step) = QUESTION_LINE;
                let y = y + step * i as i32;
                let line = clip(font, line, style.size, (w as i32 - x) as f32);
                pen.line(canvas, font, (ox + x) as f32, (oy + y) as f32, &line, style);
            }
            pen.set_mincho(false);
        } else {
            let mut object = region(canvas, QUESTION_AT, QUESTION_SIZE);
            for (i, line) in self.question.iter().enumerate() {
                let (x, y, step) = QUESTION_LINE;
                let y = y + step * i as i32;
                font.draw_line(&mut object, x as f32, y as f32, line, style);
            }
            canvas.copy_rgba(ox, oy, w, h, object.rgba());
        }
        for (i, answer) in self.answers.iter().enumerate() {
            let (x, y) = answer_at(i);
            let width = answer_font.measure_bold(answer, style.size) as i32;
            let x = x + (PLATE.0 - width) / 2;
            pen.line(canvas, answer_font, x as f32, y as f32, answer, style);
        }
    }

    /// The text as drawn, for tests: the question's lines, then the plates'.
    pub fn text(&self) -> Vec<String> {
        self.question.iter().chain(&self.answers).cloned().collect()
    }
}

/// A copy of the `(w, h)` pixels of `canvas` at `at`.
fn region(canvas: &Canvas, (x, y): (i32, i32), (w, h): (u32, u32)) -> Canvas {
    let mut out = Canvas::new(w, h);
    let stride = canvas.width() as usize * 4;
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h as usize {
        let start = (y as usize + row) * stride + x as usize * 4;
        pixels.extend_from_slice(&canvas.rgba()[start..start + w as usize * 4]);
    }
    out.copy_rgba(0, 0, w, h, &pixels);
    out
}

/// The characters of `line` that end within `width`.
fn clip(font: &mut Font, line: &str, size: f32, width: f32) -> String {
    let mut shown = String::new();
    for c in line.chars() {
        shown.push(c);
        if font.measure_bold(&shown, size) > width {
            shown.pop();
            break;
        }
    }
    shown
}

/// Where plate `i`'s text object is.
fn answer_at(i: usize) -> (i32, i32) {
    let x = ANSWER_AT.0 + if i & 1 != 0 { ANSWER_STEP.0 } else { 0 };
    let y = ANSWER_AT.1 + if i & 2 != 0 { ANSWER_STEP.1 } else { 0 };
    (x, y)
}

/// Fonts 0 and 1 of `Game_Construct`: 24 px, weight 700, colour black.
pub fn text_style() -> TextStyle {
    TextStyle {
        bold: true,
        ..TextStyle::plain(QUIZ_TEXT_SIZE, Color::BLACK)
    }
}

/// How wide the question's lines and the answers may be.
#[cfg(test)]
pub const QUESTION_WIDTH: i32 = QUESTION_SIZE.0 as i32 - QUESTION_LINE.0;
#[cfg(test)]
pub const ANSWER_WIDTH: i32 = PLATE.0;

/// `Stage_Run` after an answer: MARU (right) or BATU (wrong or too late).
pub fn draw_mark(canvas: &mut Canvas, pictures: &Pictures, right: bool) {
    if right {
        draw_picture(canvas, &pictures.right_mark, RIGHT_MARK_AT);
    } else {
        draw_picture(canvas, &pictures.wrong_mark, WRONG_MARK_AT);
    }
}
