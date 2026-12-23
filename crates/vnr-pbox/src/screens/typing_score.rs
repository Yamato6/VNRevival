//! The typing game's score sheets: a round's (`sys 9c`,
//! `TypingRoundScore` `0x40cfa0`) and the total (`sys 7d`,
//! `TypingTotalScore` `0x40cea0`).
//!
//! * **Round** ([`round`]): from the rounds kept since `sys 9b`
//!   (`Typing::results`). Each round's average is its time over its right
//!   keys (none counts as one). The rate score adds `1000 − average` for
//!   each word typed in at most a second and takes away the average (at
//!   most 1000) for each one lost, never going below 0. With `L` the
//!   level + 1 and the life `50 −` the damage taken (the script's third
//!   value), the total is `(rate + life·100)·L·10`, plus `L·10000` with no
//!   damage and `L·10000` with no key missed. The total is added to the
//!   scores. Lines: the two names, the time, the average per key, the life
//!   and rate scores, the bonuses, the total.
//! * **Total** ([`total`]): 総合スコア, the scores added up; the scores
//!   start again.
//! * **Drawing** ([`ScoreScreen`]): over the screen halved in brightness
//!   (`0x411e50`, mode 3: `0x4121b0`), each line ＭＳ Ｐゴシック 36 with a
//!   black copy 2 pixels down and right (`0x40d670`); white
//!   (240, 240, 232). Before halving the round sheet draws its line
//!   number *n* (the rounds counted) black at size 24, at (40, 40·*n*), a
//!   slip of the program that shows only when the sheet has a line *n*
//!   (it has 6 to 8). The sheet comes in with the cross-fade (1, 0, 1);
//!   any input turns the screen black with the same fade, and the script
//!   goes on. No line is wide enough to wrap.

use vnr_core::{Canvas, Color, Font, TextStyle};

use super::typing_round::Record;
use super::{Cue, FADE_IN};

/// The size of the lines and of the stray line.
pub const LINE_SIZE: f32 = 36.0;
pub const STRAY_SIZE: f32 = 24.0;
const LEFT: i32 = 40;
/// How far the black copy is.
const SHADOW: f32 = 2.0;
const WHITE: Color = Color::rgb(240, 240, 232);
/// The life at the start of a match.
const LIFE: i32 = 50;
/// The most a round's average counts, in ms.
const SECOND: i32 = 1000;
/// The total's line.
const TOTAL_AT: (i32, i32) = (LEFT, 500);

/// The left player by the script's first value (`$12388`).
const LEFT_NAMES: [&str; 3] = ["碧", "女王碧", "奴隷碧"];
/// The opponent by [`right_index`]; 0–2 point at a buffer no match
/// reaches (`0x69f518`).
const RIGHT_NAMES: [&str; 15] = [
    "",
    "",
    "",
    "碧",
    "美紀",
    "綾華",
    "藍",
    "衣里",
    "悠美",
    "りん",
    "女王碧",
    "奴隷碧",
    "まじかる☆りん",
    "マヨ",
    "進一",
];

/// The name table index of opponent `category`.
fn right_index(category: i32) -> i32 {
    if category == 0x19 {
        return 14;
    }
    let c = if category >= 0x1e {
        category - 0x14
    } else {
        category
    };
    match c {
        0x13 => 13,
        c if c >= 0xf => 0,
        c => c,
    }
}

fn name(table: &[&'static str], i: i32) -> &'static str {
    usize::try_from(i)
        .ok()
        .and_then(|i| table.get(i))
        .copied()
        .unwrap_or("")
}

/// A line of a sheet and where it goes (its top left).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub x: i32,
    pub y: i32,
}

/// What a sheet shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub lines: Vec<Line>,
    /// The line drawn small and black under the halving.
    pub stray: Option<Line>,
}

/// The round sheet of `values` (the player, the opponent, the damage)
/// for `records` at `level` (0–4), and its total.
pub fn round(values: &[i32], records: &[Record], level: i32) -> (Sheet, i32) {
    let value = |i: usize| values.get(i).copied().unwrap_or(0);
    let l = level.wrapping_add(1);
    let life = LIFE.wrapping_sub(value(2));

    let mut ms = 0u32;
    let mut right = 0u32;
    let mut misses = 0u32;
    let mut rate = 0i32;
    for r in records {
        let taken = r.ms as u32;
        ms = ms.wrapping_add(taken);
        right = right.wrapping_add(r.right);
        misses = (r.key_misses.iter()).fold(misses, |n, &m| n.wrapping_add(m));
        let average = (taken / r.right.max(1)) as i32;
        rate = if r.answer == 0 {
            if average <= SECOND {
                rate.wrapping_add(SECOND - average)
            } else {
                rate
            }
        } else {
            rate.wrapping_sub(average.min(SECOND))
        };
    }
    let rate = rate.max(0);
    let per_key = (ms / right.max(1)) as i32;

    let life_score = life.wrapping_mul(l).wrapping_mul(1000);
    let rate_score = rate.wrapping_mul(l).wrapping_mul(10);
    let bonus = l.wrapping_mul(10000);
    let mut total = (rate.wrapping_add(life.wrapping_mul(100)))
        .wrapping_mul(l)
        .wrapping_mul(10);
    let mut texts = vec![
        format!(
            "{}　ＶＳ　{}",
            name(&LEFT_NAMES, value(0)),
            name(&RIGHT_NAMES, right_index(value(1)))
        ),
        format!("総入力時間:{}ミリ秒", ms as i32),
        format!("１キーの平均入力時間:{per_key}ミリ秒"),
        format!("ライフスコア：{life}×{}={life_score}", l.wrapping_mul(1000)),
        format!(
            "入力レートスコア：{rate}×{}＝{rate_score}",
            l.wrapping_mul(10)
        ),
    ];
    if life == LIFE {
        total = total.wrapping_add(bonus);
        texts.push(format!("ノーダメージボーナス：{bonus}"));
    }
    if misses == 0 {
        total = total.wrapping_add(bonus);
        texts.push(format!("ノーミスタイプボーナス：{bonus}"));
    }
    texts.push(format!("スコア：{total}"));

    let last = texts.len() as i32 - 1;
    let lines: Vec<Line> = (texts.iter().enumerate())
        .map(|(i, text)| {
            let i = i as i32;
            let y = match i {
                0 => 50,
                i if i == last => 50 * i + 200,
                i => 100 + 50 * i,
            };
            Line {
                text: text.clone(),
                x: LEFT,
                y,
            }
        })
        .collect();
    let n = records.len();
    let stray = texts.get(n).map(|text| Line {
        text: text.clone(),
        x: LEFT,
        y: 40 * n as i32,
    });
    (Sheet { lines, stray }, total)
}

/// The total sheet of `scores`.
pub fn total(scores: &[i32]) -> Sheet {
    let sum = scores.iter().fold(0i32, |s, &n| s.wrapping_add(n));
    Sheet {
        lines: vec![Line {
            text: format!("総合スコア：{sum}"),
            x: TOTAL_AT.0,
            y: TOTAL_AT.1,
        }],
        stray: None,
    }
}

/// A sheet on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreScreen {
    pub sheet: Sheet,
    /// Input came: the screen is black and fades so.
    leaving: bool,
}

impl ScoreScreen {
    pub fn new(sheet: Sheet) -> Self {
        Self {
            sheet,
            leaving: false,
        }
    }

    /// The cross-fade it comes in with.
    pub fn coming_in() -> (i32, i32, i32) {
        FADE_IN
    }

    /// Once the fade to black ran: done.
    pub fn tick(&mut self) -> Vec<Cue> {
        if self.leaving {
            vec![Cue::Answer(0)]
        } else {
            Vec::new()
        }
    }

    /// Any input.
    pub fn leave(&mut self) -> Vec<Cue> {
        if self.leaving {
            return Vec::new();
        }
        self.leaving = true;
        vec![Cue::Fade(FADE_IN)]
    }

    /// Over the screen in `canvas`.
    pub fn draw(&self, canvas: &mut Canvas, font: &mut Font) {
        if self.leaving {
            canvas.clear(Color::BLACK);
            return;
        }
        if let Some(line) = &self.sheet.stray {
            let style = TextStyle::plain(STRAY_SIZE, Color::BLACK);
            font.draw_line(canvas, line.x as f32, line.y as f32, &line.text, style);
        }
        for px in canvas.rgba_mut().chunks_exact_mut(4) {
            for c in &mut px[..3] {
                *c >>= 1;
            }
        }
        for line in &self.sheet.lines {
            let (x, y) = (line.x as f32, line.y as f32);
            let shadow = TextStyle::plain(LINE_SIZE, Color::BLACK);
            font.draw_line(canvas, x + SHADOW, y + SHADOW, &line.text, shadow);
            font.draw_line(canvas, x, y, &line.text, TextStyle::plain(LINE_SIZE, WHITE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(ms: u64, right: u32, answer: i32, missed: u32) -> Record {
        let mut key_misses = vec![0; 0x200];
        key_misses[0x41] = missed;
        Record {
            ms,
            key_misses,
            misses: missed,
            steps_left: 0,
            right,
            guide_keys: right,
            answer,
        }
    }

    fn texts(sheet: &Sheet) -> Vec<&str> {
        sheet.lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn a_round_sheet_adds_its_scores() {
        // Two words typed (300 and 1200 ms a key), one lost (500 ms a
        // key), at NORMAL (level 2), 10 damage, a key missed.
        let records = [
            record(3000, 10, 0, 0),
            record(12000, 10, 0, 1),
            record(2500, 5, 1, 0),
        ];
        let (sheet, total) = round(&[1, 0x20, 10], &records, 2);
        // Rate: 700 + 0 − 500 = 200; life 40.
        assert_eq!(total, (200 + 40 * 100) * 3 * 10);
        assert_eq!(
            texts(&sheet),
            [
                "女王碧　ＶＳ　まじかる☆りん",
                "総入力時間:17500ミリ秒",
                "１キーの平均入力時間:700ミリ秒",
                "ライフスコア：40×3000=120000",
                "入力レートスコア：200×30＝6000",
                "スコア：126000",
            ]
        );
        let ys: Vec<i32> = sheet.lines.iter().map(|l| l.y).collect();
        assert_eq!(ys, [50, 150, 200, 250, 300, 450]);
        // Three rounds: line 3 strays to (40, 120).
        let stray = sheet.stray.clone().unwrap();
        assert_eq!(
            (stray.text.as_str(), stray.x, stray.y),
            (texts(&sheet)[3], 40, 120)
        );
    }

    #[test]
    fn no_damage_and_no_miss_add_bonuses() {
        let (sheet, total) = round(&[0, 0x13, 0], &[record(1000, 10, 0, 0)], 4);
        assert_eq!(total, (900 + 5000) * 5 * 10 + 2 * 50000);
        let texts = texts(&sheet);
        assert_eq!(texts[0], "碧　ＶＳ　マヨ");
        assert_eq!(
            texts[5..],
            [
                "ノーダメージボーナス：50000",
                "ノーミスタイプボーナス：50000",
                "スコア：395000"
            ]
        );
        assert_eq!(sheet.lines[7].y, 550);
    }

    #[test]
    fn the_rate_score_stays_at_zero_or_more() {
        let (sheet, total) = round(&[0, 3, 50], &[record(9000, 3, 1, 2)], 0);
        assert_eq!(total, 0);
        assert_eq!(texts(&sheet)[4], "入力レートスコア：0×10＝0");
        // No rounds: the averages divide by one, nothing strays.
        let (sheet, _) = round(&[0, 0x19, 0], &[], 0);
        assert_eq!(texts(&sheet)[0], "碧　ＶＳ　進一");
        assert_eq!(sheet.stray.unwrap().y, 0);
        let (sheet, _) = round(&[2, 9, 0], &vec![record(10, 1, 0, 1); 9], 0);
        assert_eq!(texts(&sheet)[0], "奴隷碧　ＶＳ　りん");
        assert_eq!(sheet.stray, None);
    }

    #[test]
    fn opponents_name_by_category() {
        let names: Vec<&str> = [
            3, 4, 5, 6, 7, 8, 9, 0x13, 0x19, 0x1e, 0x1f, 0x20, 0x21, 0x10,
        ]
        .map(|c| name(&RIGHT_NAMES, right_index(c)))
        .to_vec();
        assert_eq!(
            names,
            [
                "碧",
                "美紀",
                "綾華",
                "藍",
                "衣里",
                "悠美",
                "りん",
                "マヨ",
                "進一",
                "女王碧",
                "奴隷碧",
                "まじかる☆りん",
                "マヨ",
                ""
            ]
        );
    }

    #[test]
    fn the_total_adds_the_scores() {
        assert_eq!(texts(&total(&[100, 250])), ["総合スコア：350"]);
        assert_eq!(total(&[]).lines[0].y, 500);
    }

    #[test]
    fn input_turns_it_black_then_it_is_done() {
        let mut s = ScoreScreen::new(total(&[1]));
        assert!(s.tick().is_empty());
        assert_eq!(s.leave(), [Cue::Fade(FADE_IN)]);
        assert!(s.leave().is_empty());
        assert_eq!(s.tick(), [Cue::Answer(0)]);
    }
}
