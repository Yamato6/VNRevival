//! How a word of the typing game looks (`0x40b8d0`): the pictures of the
//! round and its text, drawn from the model ([`TypingRound`]).
//!
//! * **Window** at (145, 475): `pcwin00a` (translucent) and `pcwin00` in a
//!   match, `pcwin01a` and `pcwin01` in a lesson. The program saves the
//!   strip under it at a match's first word and puts it back before each
//!   word; drawn over the scene each time, it looks the same.
//! * **Match**: the timer bar at (145, 435), `pctime` until the first step,
//!   then `pctime00` + step − 1; the input mode's label `type00`/`type01`
//!   at (552, 438), hidden while it blinks; the players `1w0<kind>` and
//!   `2w<n>` (by the opponent, [`opponent_picture`]); both gauges
//!   (`DrawTypingGauge`). On the first word `battle.anim` at (168, 228).
//! * **Lesson**: the board's squares ([`TypingRound::squares`]): a lit one
//!   is the bright board (`pmt01`) under `pcpoint`, 60×60; one put out is
//!   the screen as it was when the round began.
//! * **Word** (text slot 0, `0x40e090`): in the box (164, 486) 472×91,
//!   glyphs of 28 pixels, rows 10 apart, wrapped at the width (a row
//!   broken by the width spread across it), centred up and down, and
//!   across by the first row. White (`0x33`); the glyphs of the guide's
//!   groups whose kana are all typed red (`0x34`, `0x40d6d0`).
//! * **Guide** (`0x40d9c0`): one slot per group ([`TypingRound::groups`])
//!   over its glyphs, from the first's left to the last's right, 10 pixels
//!   above them and 11 high; glyphs of 10 pixels centred across. A guide
//!   with more key bytes than two per glyph under it widens by 5 pixels
//!   each side per byte more. A guide wider than its slot wraps like the
//!   word, rows 10 apart going down, all moved across by what centres the
//!   first ([`guide_rows`]). The first glyphs of the whole guide, as many
//!   as the keys that matched, are red.
//! * **Gag** ([`GagView`]): black, and the picture moved.

use std::sync::Arc;

use vnr_adv2::assets::Assets;
use vnr_core::{Canvas, Color, Font, Sprite, TextStyle};

use super::typing::{GAUGE_LEFT, GAUGE_MAX, GAUGE_RIGHT_X, PICTURES, gauge_picture};
use super::typing_round::{Gag, Group, SQUARE_SIZE, Square, TypingRound};
use crate::window::Piece;
use vnr_adv2::pc;

/// Places of the pictures.
const WINDOW: (i32, i32) = (145, 475);
const BAR: (i32, i32) = (145, 435);
const LABEL: (i32, i32) = (552, 438);
const BATTLE: (i32, i32) = (168, 228);
const BATTLE_SIZE: (u32, u32) = (483, 121);

/// Indices into [`PICTURES`].
const WINDOW_MATCH: [usize; 2] = [0, 1];
const WINDOW_LESSON: [usize; 2] = [95, 96];
const BAR_EMPTY: usize = 2;
/// `pctime00`; [`STEPS`](super::typing_round::STEPS) of them.
const BAR_FIRST: usize = 3;
const BARS: usize = 40;
const LABEL_FIRST: usize = 115;
const POINT: usize = 99;
/// `1w00` (the second copy, `0x93c164`) + the round's kind.
const LEFT_PLAYER: usize = 149;
/// `2w00` + [`opponent_picture`].
const RIGHT_PLAYER: usize = 103;
const GAG_CROSSES: usize = 153;
const GAG_FALLS: usize = 154;

/// The word's box, glyph size and the gap between rows.
const WORD_BOX: (i32, i32, i32, i32) = (164, 486, 472, 91);
pub const WORD_SIZE: f32 = 28.0;
const WORD_GAP: i32 = 10;
/// The guide: glyph size, how far above the word, its height and how
/// much it widens each side per key byte more.
pub const GUIDE_SIZE: f32 = 10.0;
const GUIDE_RISE: i32 = 10;
const GUIDE_HEIGHT: i32 = 11;
const GUIDE_WIDEN: i32 = 5;

/// The text styles `0x33` and `0x34`.
const WHITE: Color = Color::rgb(240, 240, 232);
const RED: Color = Color::rgb(240, 0, 0);

/// The `2w` picture of opponent `category` (a stack table of `0x40b8d0`).
pub fn opponent_picture(category: i32) -> i32 {
    match category {
        3 => 0,
        0x1f => 1,
        0x1e => 2,
        4..=9 => category - 1,
        0x13 | 0x21 => 9,
        0x19 => 10,
        0x20 => 11,
        c => c,
    }
}

/// The picture at `PICTURES[base + n]`, if `n` reaches one.
fn picture(assets: &mut Assets, base: usize, n: i32) -> Option<Piece> {
    let i = base.checked_add_signed(isize::try_from(n).ok()?)?;
    Piece::load(assets, PICTURES.get(i)?, None)
}

fn draw_at(canvas: &mut Canvas, piece: Option<&Piece>, (dx, dy): (i32, i32)) {
    if let Some(p) = piece {
        canvas.draw(&p.sprite, p.x + dx, p.y + dy, 255);
    }
}

/// A glyph of the word laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    pub ch: char,
    pub x: f32,
    /// Its row's top.
    pub y: i32,
    pub width: f32,
}

/// A slot of the guide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideSlot {
    /// x, y, width, height.
    pub rect: (i32, i32, i32, i32),
    pub text: String,
}

/// The word's glyphs as text slot 0 lays them out, `advance` giving a
/// character's width at a size.
pub fn word_glyphs(shown: &[char], advance: &mut impl FnMut(char, f32) -> f32) -> Vec<Glyph> {
    let (bx, by, bw, bh) = WORD_BOX;
    let width = bw as f32;
    // Rows of (character, advance), and whether the width broke each.
    let mut rows: Vec<(Vec<(char, f32)>, bool)> = vec![(Vec::new(), false)];
    let mut used = 0.0;
    for &c in shown {
        let a = advance(c, WORD_SIZE);
        let row = &mut rows.last_mut().expect("a row").0;
        if !row.is_empty() && used + a > width {
            rows.last_mut().expect("a row").1 = true;
            rows.push((Vec::new(), false));
            used = 0.0;
        }
        rows.last_mut().expect("a row").0.push((c, a));
        used += a;
    }
    let row_width = |row: &[(char, f32)]| row.iter().map(|g| g.1).sum::<f32>();
    let first = &rows[0];
    let first_width = if first.1 {
        bw
    } else {
        row_width(&first.0).ceil() as i32
    };
    let across = (bw - first_width) / 2;
    let step = WORD_SIZE as i32 + WORD_GAP;
    let top = (bh - step * rows.len() as i32) / 2;
    let mut glyphs = Vec::new();
    for (r, (row, broken)) in rows.iter().enumerate() {
        let n = row.len() as f32;
        let left = if *broken {
            (width - row_width(row)).max(0.0)
        } else {
            0.0
        };
        let mut pen = (bx + across) as f32;
        for (k, &(ch, a)) in row.iter().enumerate() {
            glyphs.push(Glyph {
                ch,
                x: pen + (k as f32 * left / n).floor(),
                y: by + top + r as i32 * step,
                width: a,
            });
            pen += a;
        }
    }
    glyphs
}

/// The guide's slots over `glyphs` (`0x40d9c0`); a group over no glyph
/// has none.
pub fn guide_slots(round: &TypingRound, groups: &[Group], glyphs: &[Glyph]) -> Vec<GuideSlot> {
    let mut slots = Vec::new();
    for group in groups {
        let (Some(first), Some(last)) = (
            glyphs.get(group.glyphs.start),
            group.glyphs.end.checked_sub(1).and_then(|i| glyphs.get(i)),
        ) else {
            continue;
        };
        let (text, bytes) = round.guide_text(group);
        let mut x = first.x.floor() as i32;
        let mut w = (last.x + last.width).floor() as i32 - x;
        let room = 2 * group.glyphs.len() as i32;
        let more = bytes as i32 - room;
        if more > 0 {
            x -= GUIDE_WIDEN * more;
            w += 2 * GUIDE_WIDEN * more;
        }
        slots.push(GuideSlot {
            rect: (x, first.y - GUIDE_RISE, w, GUIDE_HEIGHT),
            text,
        });
    }
    slots
}

/// The pictures of a word of the typing game.
#[derive(Clone)]
pub struct TypingView {
    window: [Option<Piece>; 2],
    /// `pctime`, then `pctime00`–`pctime39` (a match only).
    bars: Vec<Option<Piece>>,
    labels: [Option<Piece>; 2],
    players: [Option<Piece>; 2],
    /// The gauge pictures of the values the round can show.
    gauges: Vec<(i32, Option<Piece>)>,
    /// `battle.anim` on a match's first word.
    battle: Option<Arc<Vec<Sprite>>>,
    /// A lesson's bright board and its pointer.
    board: Option<Arc<Sprite>>,
    point: Option<Piece>,
}

impl TypingView {
    pub fn new(assets: &mut Assets, round: &TypingRound) -> Self {
        let word = round.word();
        let mut piece = |i: usize| Piece::load(assets, PICTURES[i], None);
        let mut view = TypingView {
            window: if round.is_a_match() {
                WINDOW_MATCH
            } else {
                WINDOW_LESSON
            }
            .map(&mut piece),
            bars: Vec::new(),
            labels: [None, None],
            players: [None, None],
            gauges: Vec::new(),
            battle: None,
            board: None,
            point: None,
        };
        if round.is_a_match() {
            view.bars = std::iter::once(BAR_EMPTY)
                .chain(BAR_FIRST..BAR_FIRST + BARS)
                .map(&mut piece)
                .collect();
            view.labels = [LABEL_FIRST, LABEL_FIRST + 1].map(&mut piece);
            view.players = [
                picture(assets, LEFT_PLAYER, word.kind),
                picture(assets, RIGHT_PLAYER, opponent_picture(word.category)),
            ];
            // MANIA moves the left gauge.
            let values: Vec<i32> = if word.level == 4 {
                (0..=GAUGE_MAX).collect()
            } else {
                vec![word.gauges.0, word.gauges.1]
            };
            for value in values {
                if view.gauges.iter().all(|g| g.0 != value) {
                    let name = gauge_picture(value).unwrap_or_default();
                    view.gauges.push((value, Piece::load(assets, name, None)));
                }
            }
            if round.first() {
                view.battle = assets.animation("battle", BATTLE_SIZE.0, BATTLE_SIZE.1);
            }
        } else {
            view.board = assets.picture("pmt01", &["crgb"]);
            view.point = Piece::load(assets, PICTURES[POINT], None);
        }
        view
    }

    /// The pictures, over the scene.
    pub fn draw(&self, canvas: &mut Canvas, round: &TypingRound) {
        self.draw_squares(canvas, round.squares());
        for piece in &self.window {
            draw_at(canvas, piece.as_ref(), WINDOW);
        }
        if !round.is_a_match() {
            return;
        }
        let bar = round.steps as usize;
        draw_at(canvas, self.bars.get(bar).and_then(Option::as_ref), BAR);
        if round.label_shown() {
            let mode = usize::from(round.word().mode != 0);
            draw_at(canvas, self.labels[mode].as_ref(), LABEL);
        }
        for piece in &self.players {
            draw_at(canvas, piece.as_ref(), (0, 0));
        }
        for (value, x) in [
            (round.gauges.0, GAUGE_LEFT.0),
            (round.gauges.1, GAUGE_RIGHT_X),
        ] {
            let piece = (self.gauges.iter())
                .find(|g| g.0 == value)
                .and_then(|g| g.1.as_ref());
            draw_at(canvas, piece, (x, GAUGE_LEFT.1));
        }
        if let (Some(n), Some(frames)) = (round.battle_frame(), &self.battle)
            && let Some(frame) = frames.get(n as usize)
        {
            canvas.draw(frame, BATTLE.0, BATTLE.1, 255);
        }
    }

    /// The board's squares in order; those put out show the screen as it
    /// is under them before any is drawn.
    fn draw_squares(&self, canvas: &mut Canvas, squares: &[Square]) {
        let size = SQUARE_SIZE as u32;
        let under: Vec<Option<Vec<u8>>> = (squares.iter())
            .map(|s| (!s.lit).then(|| region(canvas, s.at, size)))
            .collect();
        for (square, under) in squares.iter().zip(under) {
            let (x, y) = square.at;
            let pixels = match under {
                Some(pixels) => pixels,
                None => {
                    let mut lit = Canvas::new(size, size);
                    if let Some(board) = &self.board {
                        lit.draw(board, -x, -y, 255);
                    }
                    if let Some(p) = &self.point {
                        lit.draw(&p.sprite, p.x, p.y, 255);
                    }
                    lit.rgba().to_vec()
                }
            };
            canvas.copy_rgba(x, y, size, size, &pixels);
        }
    }

    /// The word and its guide.
    pub fn draw_text(&self, canvas: &mut Canvas, font: &mut Font, round: &TypingRound) {
        let glyphs = word_glyphs(&round.text.shown, &mut |c, size| {
            font.measure(c.encode_utf8(&mut [0; 4]), size)
        });
        let groups = round.groups();
        let red = round.red_glyphs(&groups);
        let mut buf = [0u8; 4];
        for (i, g) in glyphs.iter().enumerate() {
            let color = if i < red { RED } else { WHITE };
            let style = TextStyle::plain(WORD_SIZE, color);
            font.draw_line(canvas, g.x, g.y as f32, g.ch.encode_utf8(&mut buf), style);
        }
        let mut right = round.matcher.right as usize;
        for slot in guide_slots(round, &groups, &glyphs) {
            for (x, y, row, justify) in guide_rows(font, &slot) {
                let n = row.chars().count() as f32;
                let left = justify.map_or(0.0, |w| (w - font.measure(&row, GUIDE_SIZE)).max(0.0));
                let mut pen = x as f32;
                for (k, c) in row.chars().enumerate() {
                    let color = if right > 0 { RED } else { WHITE };
                    right = right.saturating_sub(1);
                    let style = TextStyle::plain(GUIDE_SIZE, color);
                    let shift = (k as f32 * left / n).floor();
                    let c = c.encode_utf8(&mut buf);
                    pen = font.draw_line(canvas, pen + shift, y as f32, c, style) - shift;
                }
            }
        }
    }
}

/// A guide slot's rows as text slot `0x40e090` lays them out with flag 1:
/// wrapped at the slot's width (`0x40e260` → `0x425560`, rows broken by
/// the width justified), a glyph's height apart, every row moved across
/// by what centres the first. Each row is (x, y, text, justified width).
pub fn guide_rows(font: &mut Font, slot: &GuideSlot) -> Vec<(i32, i32, String, Option<f32>)> {
    let (x, y, w, _) = slot.rect;
    let rows = pc::justified_rows(font, &slot.text, GUIDE_SIZE, w as f32);
    let first = match rows.first() {
        Some((_, true)) => w,
        Some((row, false)) => font.measure(row, GUIDE_SIZE).ceil() as i32,
        None => return Vec::new(),
    };
    let across = (w - first) / 2;
    (rows.into_iter().enumerate())
        .map(|(k, (row, justify))| {
            let top = y + k as i32 * GUIDE_SIZE as i32;
            (x + across, top, row, justify.then_some(w as f32))
        })
        .collect()
}

/// The `w` × `w` pixels of `canvas` at `(x, y)` (black off the canvas).
fn region(canvas: &Canvas, (x, y): (i32, i32), w: u32) -> Vec<u8> {
    let mut out = vec![0u8; w as usize * w as usize * 4];
    let (cw, ch) = (canvas.width() as i32, canvas.height() as i32);
    let rgba = canvas.rgba();
    for row in 0..w as i32 {
        for col in 0..w as i32 {
            let (sx, sy) = (x + col, y + row);
            if (0..cw).contains(&sx) && (0..ch).contains(&sy) {
                let s = (sy * cw + sx) as usize * 4;
                let d = (row * w as i32 + col) as usize * 4;
                out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
            }
        }
    }
    out
}

/// The gag's picture.
#[derive(Clone)]
pub struct GagView {
    picture: Option<Piece>,
}

impl GagView {
    pub fn new(assets: &mut Assets, gag: &Gag) -> Self {
        let i = if gag.falls { GAG_FALLS } else { GAG_CROSSES };
        GagView {
            picture: Piece::load(assets, PICTURES[i], None),
        }
    }

    /// Black, and the picture moved.
    pub fn draw(&self, canvas: &mut Canvas, gag: &Gag) {
        canvas.clear(Color::BLACK);
        let at = if gag.falls {
            (0, gag.offset)
        } else {
            (gag.offset, 0)
        };
        draw_at(canvas, self.picture.as_ref(), at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::TypingWord;
    use crate::screens::typing_round::{BATTLE_FRAMES, STEPS};

    fn word(text: &str) -> TypingWord {
        TypingWord {
            text: text.into(),
            translated: false,
            voice: String::new(),
            kind: 0,
            category: 3,
            speed: 100,
            gauges: (0, 0),
            lesson: 0,
            mode: 0,
            flipped: false,
            level: 2,
            voiced: true,
        }
    }

    #[test]
    fn the_word_is_centred_and_the_guide_sits_above_it() {
        let r = TypingRound::new(word("<漢字:かんじ>の"));
        // Every glyph 28 wide: three glyphs, 84 pixels.
        let glyphs = word_glyphs(&r.text.shown, &mut |_, size| size);
        let xs: Vec<f32> = glyphs.iter().map(|g| g.x).collect();
        assert_eq!(xs, [358.0, 386.0, 414.0]);
        // One row of 38 in 91: 26 down.
        assert!(glyphs.iter().all(|g| g.y == 486 + 26));
        let slots = guide_slots(&r, &r.groups(), &glyphs);
        // "kannzi" is 6 bytes over two glyphs (4): 5 pixels more each side
        // for each of the 2 bytes more.
        assert_eq!(slots[0].rect, (358 - 10, 502, 56 + 20, 11));
        assert_eq!(slots[0].text, "ｋａｎｎｚｉ");
        assert_eq!(slots[1].rect, (414, 502, 28, 11));
        assert_eq!(slots[1].text, "ｎｏ");
    }

    #[test]
    fn long_words_wrap_and_spread() {
        let shown: Vec<char> = "あ".repeat(20).chars().collect();
        let glyphs = word_glyphs(&shown, &mut |_, size| size);
        // 16 glyphs fill 448 of 472: the 24 left spread over the row.
        assert_eq!(
            glyphs[15].x,
            164.0 + 15.0 * 28.0 + (15.0 * 24.0 / 16.0_f32).floor()
        );
        assert_eq!(glyphs[16].x, 164.0);
        // Two rows of 38 in 91: 7 down.
        assert_eq!((glyphs[0].y, glyphs[16].y), (493, 531));
    }

    #[test]
    fn a_guide_wider_than_its_slot_wraps() {
        // CI machines may have no Japanese font.
        let Ok(mut font) = vnr_core::FontChoice::default().load(vnr_core::FontFamily::Gothic)
        else {
            return;
        };
        let text = "ｋｙｏｕ";
        let wide = font.measure(text, GUIDE_SIZE).ceil() as i32;
        let slot = |w: i32| GuideSlot {
            rect: (100, 50, w, 11),
            text: text.into(),
        };
        // It fits: one row, centred.
        let rows = guide_rows(&mut font, &slot(wide + 20));
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].0, rows[0].1), (110, 50));
        assert_eq!(rows[0].3, None);
        // Half as wide: rows going down, the first spread across the slot.
        let narrow = wide / 2 + 1;
        let rows = guide_rows(&mut font, &slot(narrow));
        assert!(rows.len() >= 2, "{rows:?}");
        assert_eq!(rows[0].0, 100);
        assert_eq!(rows[0].3, Some(narrow as f32));
        assert_eq!(rows[1].1, 50 + GUIDE_SIZE as i32);
        assert!(rows.iter().all(|r| r.0 == 100));
        let all: String = rows.iter().map(|r| r.2.as_str()).collect();
        assert_eq!(all, text);
        // A slot narrower than a glyph still takes one a row.
        assert_eq!(guide_rows(&mut font, &slot(-5)).len(), 4);
    }

    #[test]
    fn opponents_have_their_pictures() {
        let names: Vec<&str> = [3, 0x1f, 0x1e, 4, 9, 0x13, 0x21, 0x19, 0x20]
            .iter()
            .map(|&c| PICTURES[RIGHT_PLAYER + opponent_picture(c) as usize])
            .collect();
        assert_eq!(
            names,
            [
                "2w00", "2w01", "2w02", "2w03", "2w08", "2w09", "2w09", "2w10", "2w11"
            ]
        );
        assert_eq!(PICTURES[LEFT_PLAYER], "1w00");
        assert_eq!(PICTURES[BAR_FIRST + BARS - 1], "pctime39");
        assert_eq!(PICTURES[LABEL_FIRST + 1], "type01");
        assert_eq!(PICTURES[POINT], "pcpoint");
        assert_eq!(
            [PICTURES[GAG_CROSSES], PICTURES[GAG_FALLS]],
            ["stmy06", "stmy07"]
        );
        assert_eq!(BARS as u32, STEPS);
    }

    /// Needs `PBOX_GAME_DIR`; `VNR_SHOT_DIR` keeps the pictures.
    #[test]
    fn draws_a_match_and_a_lesson() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let mut assets = Assets::open(std::path::Path::new(&dir)).unwrap();
        let shoot = |canvas: &Canvas, name: &str| {
            if let Some(out) = std::env::var_os("VNR_SHOT_DIR") {
                let path = std::path::Path::new(&out).join(format!("pbox-typing-{name}.png"));
                canvas.save_png(&path).unwrap();
            }
        };
        let mut font = vnr_core::FontChoice::default()
            .load(vnr_core::FontFamily::Gothic)
            .unwrap();
        // A match's first word, half way through the battle, then typing.
        let mut w = word("<漢字:かんじ>のテスト");
        w.gauges = (0, 0);
        w.level = 4;
        let mut r = TypingRound::new(w);
        let view = TypingView::new(&mut assets, &r);
        assert!(view.window.iter().all(Option::is_some));
        assert!(view.bars.iter().all(Option::is_some));
        assert!(view.players.iter().all(Option::is_some));
        assert_eq!(view.gauges.len(), 52);
        let frames = view.battle.as_ref().expect("battle.anim");
        assert_eq!(frames.len() as u32, BATTLE_FRAMES);
        let mut now = 0;
        while r.battle_frame() != Some(20) {
            r.tick(now);
            now += 1;
        }
        let mut canvas = Canvas::new(800, 600);
        view.draw(&mut canvas, &r);
        view.draw_text(&mut canvas, &mut font, &r);
        shoot(&canvas, "battle");
        let lit = |c: vnr_core::Color| u32::from(c.r) + u32::from(c.g) + u32::from(c.b) > 30;
        assert!(
            (168..651).any(|x| lit(canvas.pixel(x, 228 + 60))),
            "the battle frame"
        );
        while r.battle_frame().is_some() {
            r.tick(now);
            now += 1;
        }
        r.tick(now);
        for k in [0x4b, 0x41, 0x4e, 0x4e, 0x4a, 0x49, 0x4e] {
            r.key(now, k);
        }
        r.steps = 25;
        canvas = Canvas::new(800, 600);
        view.draw(&mut canvas, &r);
        view.draw_text(&mut canvas, &mut font, &r);
        shoot(&canvas, "match");
        assert!(lit(canvas.pixel(300, 455)), "the timer bar");
        // A kana lesson with its board.
        let mut w = word("がっこう");
        w.lesson = 3;
        let mut r = TypingRound::new(w);
        let view = TypingView::new(&mut assets, &r);
        assert!(view.board.is_some() && view.point.is_some());
        r.tick(0);
        r.key(1, 0x54);
        canvas = Canvas::new(800, 600);
        canvas.clear(Color::BLACK);
        view.draw(&mut canvas, &r);
        view.draw_text(&mut canvas, &mut font, &r);
        shoot(&canvas, "lesson");
        let (x, y) = r.squares().iter().find(|s| s.lit).unwrap().at;
        assert!(
            lit(canvas.pixel(x as u32 + 30, y as u32 + 30)),
            "a lit square"
        );
        // The gag.
        let mut gag = Gag::new(true);
        let view = GagView::new(&mut assets, &gag);
        assert!(view.picture.is_some());
        gag.offset = 0;
        view.draw(&mut canvas, &gag);
        shoot(&canvas, "gag");
    }
}
