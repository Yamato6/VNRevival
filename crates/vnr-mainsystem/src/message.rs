//! The message window of `scrth.dll` and one message in it.
//!
//! The pieces come from `SYSDAT/WIN.TEXB` (set up by `FUN_100071f0`):
//! the frame at (30, 429) with its four tabs (back log, skip, auto mode,
//! option) and a close button, the name plate's brush at (30, 392), and
//! the box at (752, 518) where the click-wait orbs turn. A speaker named
//! in the table at `0x10041788` has their name plate picture from
//! `NAME.TEXB` at (32, 406); any other name is written there
//! (`func_Putmes`, `0x100212e0`).
//!
//! The text is 28 pixels high, in lines 32 apart from (63, 454), 672
//! pixels wide, four lines at a time (`FUN_100212e0` waits after the
//! fourth, state 0x15e). Its colour is the speaker's `FONT_COLOR_ORG`.
//!
//! The orbs (`FUN_10006260`) step every 151 ms through frames 2, 3, 0, 1
//! of a group of four and back: the blue groups normally, the pink ones
//! in auto mode; the first of each pair at the end of the message, the
//! second before a page that follows.

use std::sync::Arc;

use vnr_core::settings::Settings as PlayerSettings;
use vnr_core::{Canvas, Color, Font, Outline, Sprite, TextStyle};

use crate::assets::Assets;

pub const FRAME: (i32, i32) = (30, 429);
pub const PLATE_BACK: (i32, i32) = (30, 392);
pub const PLATE: (i32, i32) = (32, 406);
pub const PLATE_SIZE: (u32, u32) = (126, 32);
pub const TEXT: (i32, i32) = (63, 454);
pub const TEXT_WIDTH: i32 = 672;
pub const GLYPH: i32 = 28;
pub const LINE: i32 = 32;
pub const LINES: i32 = 4;
/// The box of the orbs and where they turn.
pub const BOX: (i32, i32) = (0x2f0, 0x206);
pub const ORB: (i32, i32) = (0x2f4, 0x217);
pub const ORB_MS: u64 = 151;
const ORB_FRAMES: [usize; 4] = [2, 3, 0, 1];
/// The index into [`ORB_FRAMES`] at each step: it starts at 3 going down
/// and turns at each end, staying there one step.
const SWING: [usize; 8] = [2, 1, 0, 0, 1, 2, 3, 3];
/// The window's buttons (`DAT_10041ad8`) and where their lit pictures go
/// (`DAT_10041b28`).
pub const BUTTONS: [(i32, i32, i32, i32); 5] = [
    (321, 429, 95, 16),
    (426, 429, 95, 16),
    (531, 429, 95, 16),
    (636, 429, 95, 16),
    (750, 443, 25, 25),
];

/// The speakers with a name plate picture, by their place in
/// `NAME.TEXB` (8 to a row), from the table at `0x10041788`.
pub const PLATES: [&str; 80] = [
    "【かづき】",
    "【かづきの声】",
    "【エナ】",
    "【クラス一同】",
    "【リコ】",
    "【リコの声】",
    "【郁子】",
    "【郁子の声】",
    "【一年生女子Ａ】",
    "【一年生女子Ｂ】",
    "【学生たち】",
    "【看護婦】",
    "【久志】",
    "【謙吾】",
    "【謙吾の声】",
    "【秋帆】",
    "【秋帆と春瑠】",
    "【秋帆の声】",
    "【春瑠】",
    "【春瑠の声】",
    "【純一】",
    "【純一の声】",
    "【女の子】",
    "【女の子の声】",
    "【女の声】",
    "【女子学生】",
    "【女子学生Ａ】",
    "【女子学生Ｂ】",
    "【女子学生の声】",
    "【女性】",
    "【女性の声】",
    "【小春】",
    "【星夏】",
    "【星夏の声】",
    "【斉藤先生】",
    "【先生】",
    "【先生の声】",
    "【男Ａ】",
    "【男Ｂ】",
    "【男Ｃ】",
    "【男の声】",
    "【男子学生】",
    "【男子学生Ａ】",
    "【男子学生Ｂ】",
    "【電話の声】",
    "【冬乃】",
    "【冬乃の声】",
    "【美織】",
    "【美織の声】",
    "【父】",
    "【父の声】",
    "【麻由夏】",
    "【麻由夏の声】",
    "【人妻】",
    "【息子】",
    "【母】",
    "【妹】",
    "【兄】",
    "【おねいさん】",
    "【ニナ】",
    "【ニナの声】",
    "【受付】",
    "【女学生】",
    "【全員】",
    "【通信機】",
    "【兵士】",
    "【母の声】",
    "【妙な格好の女性】",
    "【きのみ】",
    "【子供の声】",
    "【エナの声】",
    "【ユマ】",
    "【ちひろ】",
    "【警備員】",
    "【看護婦】",
    "【アナウンス】",
    "【学生たち】",
    "【ニュースキャスター】",
    "【電話案内】",
    "【電話の相手】",
];

/// A button of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    History,
    Skip,
    Auto,
    Options,
    Hide,
}

const BUTTON_ORDER: [Button; 5] = [
    Button::History,
    Button::Skip,
    Button::Auto,
    Button::Options,
    Button::Hide,
];

/// The button at `(x, y)`.
pub fn button_at(x: i32, y: i32) -> Option<Button> {
    BUTTONS
        .iter()
        .position(|&(bx, by, w, h)| x >= bx && x <= bx + w && y >= by && y <= by + h)
        .map(|i| BUTTON_ORDER[i])
}

/// Mode of the window (`+0x5700`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pace {
    #[default]
    Normal,
    Skip,
    Auto,
}

/// A piece of `sheet`.
pub fn cut(sheet: &Sprite, x: u32, y: u32, w: u32, h: u32) -> Sprite {
    let w = w.min(sheet.width.saturating_sub(x));
    let h = h.min(sheet.height.saturating_sub(y));
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let start = ((row * sheet.width + x) * 4) as usize;
        pixels.extend_from_slice(&sheet.pixels[start..start + (w * 4) as usize]);
    }
    Sprite::from_rgba(w, h, pixels)
}

/// The pictures of the window.
#[derive(Debug, Clone)]
pub struct Art {
    frame: Sprite,
    plate_back: Sprite,
    /// The box without and with room for the orbs.
    boxes: [Sprite; 2],
    orbs: Vec<Sprite>,
    lit: Vec<Sprite>,
    /// The close button and its lit picture.
    close: [Sprite; 2],
    /// The choice plates: left end, middle and right end of each style.
    slices: Vec<Sprite>,
    names: Option<Arc<Sprite>>,
}

impl Art {
    pub fn load(assets: &mut Assets) -> Option<Self> {
        let win = assets.picture("SYSDAT/WIN.TEXB")?.sprite;
        let names = assets.picture("SYSDAT/NAME.TEXB").map(|p| p.sprite);
        Some(Self {
            frame: cut(&win, 0, 0, 732, 156),
            plate_back: cut(&win, 572, 156, 157, 59),
            boxes: [cut(&win, 0, 156, 46, 66), cut(&win, 46, 156, 46, 66)],
            orbs: (0..16)
                .map(|i| cut(&win, 0x5c + 0x1e * i, 0x9c, 30, 37))
                .collect(),
            lit: (0..4)
                .map(|i| cut(&win, 92 + 105 * i, 193, 105, 16))
                .collect(),
            close: [cut(&win, 537, 193, 25, 25), cut(&win, 512, 193, 25, 25)],
            slices: (0..12).map(|i| cut(&win, 16 * i, 222, 16, 40)).collect(),
            names,
        })
    }

    /// A choice plate of `style` (0 plain, 1 lit, 2 picked before, 3
    /// both) at `(x, y)` around `glyphs` glyphs (`FUN_10006da0`).
    pub fn draw_plate(&self, canvas: &mut Canvas, x: i32, y: i32, style: usize, glyphs: i32) {
        let Some(s) = self.slices.get(3 * style..3 * style + 3) else {
            return;
        };
        let middle = (glyphs * 0x20).max(0) as u32;
        canvas.draw(&s[0], x, y, 255);
        canvas.draw_sprite_scaled(&s[1], x + 0x10, y, middle, 0x28);
        canvas.draw(&s[2], x + 0x10 + middle as i32, y, 255);
    }

    /// The name plate picture of `speaker`, if it has one.
    fn plate(&self, speaker: &str) -> Option<Sprite> {
        let i = PLATES.iter().position(|p| *p == speaker)? as u32;
        let sheet = self.names.as_ref()?;
        let (w, h) = PLATE_SIZE;
        Some(cut(sheet, (i % 8) * w, (i / 8) * h, w, h))
    }
}

/// Where text goes: into the game's screen, or, for the overlay
/// ([`vnr_core::Session::draw_overlay`]), kept to be written later at the
/// window's resolution, in the same place and order.
#[derive(Debug, Clone, Default)]
pub struct Pen {
    kept: Option<Vec<Written>>,
}

/// One line kept for the overlay.
#[derive(Debug, Clone)]
pub struct Written {
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub style: TextStyle,
}

impl Pen {
    /// A pen that writes into the screen (`false`) or keeps the lines
    /// for the overlay (`true`).
    pub fn new(overlay: bool) -> Self {
        Self {
            kept: overlay.then(Vec::new),
        }
    }

    /// Writes one line with its top-left corner at `(x, y)`, or keeps it.
    pub fn line(
        &mut self,
        canvas: &mut Canvas,
        font: &mut Font,
        x: f32,
        y: f32,
        text: &str,
        style: TextStyle,
    ) {
        match &mut self.kept {
            Some(kept) => kept.push(Written {
                x,
                y,
                text: text.to_string(),
                style,
            }),
            None => {
                font.draw_line(canvas, x, y, text, style);
            }
        }
    }

    /// The lines kept for the overlay.
    pub fn kept(&self) -> &[Written] {
        self.kept.as_deref().unwrap_or_default()
    }
}

/// How VNRevival's settings show the text: the original's at their
/// defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub size: f32,
    pub line: i32,
    pub lines: usize,
    pub outline: Outline,
    pub high_contrast: bool,
    pub window: u8,
}

impl Look {
    pub fn new(player: &PlayerSettings) -> Self {
        let default = PlayerSettings::default();
        let size = (GLYPH as f32 * player.text_px() / default.text_px()).round();
        let more = player.line_height(size) - default.line_height(size);
        let line = (size as i32 + (LINE - GLYPH) + more as i32).max(size as i32);
        let lines = ((LINE * LINES) / line).max(1) as usize;
        Self {
            size,
            line,
            lines,
            outline: player.outline,
            high_contrast: player.high_contrast,
            window: player.window_alpha(),
        }
    }

    pub fn style(&self, color: Color) -> TextStyle {
        let color = if self.high_contrast {
            Color::WHITE
        } else {
            color
        };
        TextStyle {
            size: self.size,
            color,
            shadow: (self.outline != Outline::Off || self.high_contrast)
                .then_some(Color::rgb(0, 0, 0)),
            outline: self.outline == Outline::Outline,
            shadow_offset: (1, 1),
            bold: false,
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Self::new(&PlayerSettings::default())
    }
}

/// Where a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Typing,
    /// A full page waits (state 0x15e).
    Page,
    /// The end waits (state 300).
    End,
    Done,
}

/// What the player does this frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Input {
    pub advance: bool,
    pub skip: bool,
    pub auto: bool,
}

/// A message on screen.
#[derive(Debug, Clone)]
pub struct Message {
    pub speaker: String,
    pub character: i32,
    pub text: String,
    pub voice: Option<String>,
    color: Color,
    plate: Option<Sprite>,
    lines: Vec<String>,
    page: usize,
    shown: usize,
    reveal: f32,
    pub state: State,
    pub elapsed: u64,
    per_page: usize,
    /// Pixels a line can take.
    width: i32,
}

impl Message {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        font: &mut Font,
        art: Option<&Art>,
        look: &Look,
        speaker: &str,
        character: i32,
        text: &str,
        color: Color,
        voice: Option<String>,
    ) -> Self {
        let mut m = Self {
            speaker: speaker.to_string(),
            character,
            text: text.to_string(),
            voice,
            color,
            plate: art.and_then(|a| a.plate(speaker)),
            lines: Vec::new(),
            page: 0,
            shown: 0,
            reveal: 0.0,
            state: State::Typing,
            elapsed: 0,
            per_page: LINES as usize,
            width: TEXT_WIDTH,
        };
        m.lay_out(font, look);
        m
    }

    fn lay_out(&mut self, font: &mut Font, look: &Look) {
        self.lines = font.wrap(&self.text, look.size, self.width as f32);
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.per_page = look.lines;
    }

    /// Lays the text out again for new settings, keeping the page.
    pub fn relayout(&mut self, font: &mut Font, look: &Look) {
        let first_line = self.page * self.per_page;
        let whole = self.shown >= self.page_len();
        self.lay_out(font, look);
        self.page = (first_line / self.per_page).min(self.pages() - 1);
        self.shown = if whole {
            self.page_len()
        } else {
            self.shown.min(self.page_len())
        };
        let last = self.page + 1 >= self.pages();
        match self.state {
            State::Page if last => self.state = State::End,
            State::End if !last => self.state = State::Page,
            _ => {}
        }
    }

    /// Lays the text out again in lines of `width` pixels, for a window of
    /// another size.
    pub fn set_width(&mut self, font: &mut Font, look: &Look, width: i32) {
        self.width = width;
        self.relayout(font, look);
    }

    /// The lines of the page as far as they are written.
    pub fn shown_lines(&self) -> Vec<String> {
        let mut left = self.shown;
        let mut out = Vec::new();
        for line in self.page_lines() {
            if left == 0 {
                break;
            }
            let n = line.chars().count().min(left);
            left -= n;
            out.push(line.chars().take(n).collect());
        }
        out
    }

    pub fn color(&self) -> Color {
        self.color
    }

    fn pages(&self) -> usize {
        self.lines.len().div_ceil(self.per_page).max(1)
    }

    fn page_lines(&self) -> &[String] {
        let start = (self.page * self.per_page).min(self.lines.len());
        let end = (start + self.per_page).min(self.lines.len());
        &self.lines[start..end]
    }

    fn page_len(&self) -> usize {
        self.page_lines().iter().map(|l| l.chars().count()).sum()
    }

    /// Characters in the whole message.
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn set(&mut self, state: State) {
        self.state = state;
        self.elapsed = 0;
    }

    /// Advances by `ms`; `cps` is the typing speed (`None`: at once).
    pub fn update(&mut self, input: Input, cps: Option<f32>, ms: u64) {
        self.elapsed += ms;
        match self.state {
            State::Typing => self.type_glyphs(input, cps, ms),
            State::Page | State::End => {
                if input.advance || input.skip || input.auto {
                    if self.state == State::Page {
                        self.page += 1;
                        self.shown = 0;
                        self.reveal = 0.0;
                        self.set(State::Typing);
                        self.type_glyphs(Input::default(), cps, 0);
                    } else {
                        self.set(State::Done);
                    }
                }
            }
            State::Done => {}
        }
    }

    fn type_glyphs(&mut self, input: Input, cps: Option<f32>, ms: u64) {
        let total = self.page_len();
        match cps {
            _ if input.skip || input.advance => self.shown = total,
            None => self.shown = total,
            Some(cps) => {
                self.reveal += cps * ms as f32 / 1000.0;
                let whole = self.reveal.floor();
                self.reveal -= whole;
                self.shown = (self.shown + whole as usize).min(total);
            }
        }
        if self.shown >= total {
            let last = self.page + 1 >= self.pages();
            self.set(if last { State::End } else { State::Page });
            if input.skip {
                self.update(input, cps, 0);
            }
        }
    }

    /// Draws the window with the text shown so far.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        font: &mut Font,
        pen: &mut Pen,
        art: &Art,
        look: &Look,
        pace: Pace,
        hover: Option<Button>,
    ) {
        draw_window(canvas, art, look, pace, hover);
        if !self.speaker.is_empty() {
            canvas.draw(&art.plate_back, PLATE_BACK.0, PLATE_BACK.1, look.window);
            match &self.plate {
                Some(p) if !look.high_contrast => canvas.draw(p, PLATE.0, PLATE.1, 255),
                _ => {
                    let name = self.speaker.trim_start_matches('【').trim_end_matches('】');
                    let size = look.size.min(PLATE_SIZE.1 as f32 - 4.0);
                    let style = TextStyle {
                        size,
                        ..look.style(Color::WHITE)
                    };
                    let w = font.measure(name, size);
                    let x = PLATE.0 as f32 + (PLATE_SIZE.0 as f32 - w).max(0.0) / 2.0;
                    let y = PLATE.1 as f32 + (PLATE_SIZE.1 as f32 - size) / 2.0;
                    pen.line(canvas, font, x, y, name, style);
                }
            }
        }
        if self.state == State::Done {
            return;
        }
        let style = look.style(self.color);
        for (i, text) in self.shown_lines().iter().enumerate() {
            let y = TEXT.1 + i as i32 * look.line;
            pen.line(canvas, font, TEXT.0 as f32, y as f32, text, style);
        }
        // The box: with the orbs while waiting, unless skipping.
        let waiting = matches!(self.state, State::Page | State::End);
        let boxed = pace != Pace::Skip;
        canvas.draw(&art.boxes[usize::from(boxed)], BOX.0, BOX.1, 255);
        if waiting && boxed {
            let at = SWING[(self.elapsed / ORB_MS) as usize % SWING.len()];
            // Sprites 0x13b0.. are the orbs in order: the pink groups
            // (auto mode) first, then the blue ones.
            let group = match (pace, self.state) {
                (Pace::Auto, State::End) => 0,
                (Pace::Auto, _) => 4,
                (_, State::End) => 8,
                _ => 12,
            };
            if let Some(o) = art.orbs.get(group + ORB_FRAMES[at]) {
                canvas.draw(o, ORB.0, ORB.1, 255);
            }
        }
    }

    /// The start of the text, for a save's slot.
    pub fn excerpt(&self) -> String {
        self.text.chars().take(40).collect()
    }
}

/// The frame, its lit buttons and the close button.
pub fn draw_window(canvas: &mut Canvas, art: &Art, look: &Look, pace: Pace, hover: Option<Button>) {
    if look.high_contrast {
        canvas.fill_rect(FRAME.0 + 8, FRAME.1 + 16, 732 - 16, 156 - 20, Color::BLACK);
    }
    canvas.draw(&art.frame, FRAME.0, FRAME.1, look.window.max(1));
    for (i, b) in BUTTON_ORDER.iter().enumerate().take(4) {
        let lit = hover == Some(*b)
            || (*b == Button::Skip && pace == Pace::Skip)
            || (*b == Button::Auto && pace == Pace::Auto);
        if lit {
            canvas.draw(&art.lit[i], BUTTONS[i].0, BUTTONS[i].1, 255);
        }
    }
    let close = &art.close[usize::from(hover == Some(Button::Hide))];
    canvas.draw(close, BUTTONS[4].0, BUTTONS[4].1, 255);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_are_found() {
        assert_eq!(button_at(330, 435), Some(Button::History));
        assert_eq!(button_at(640, 440), Some(Button::Options));
        assert_eq!(button_at(760, 450), Some(Button::Hide));
        assert_eq!(button_at(100, 500), None);
    }

    #[test]
    fn the_default_look_is_the_original() {
        let look = Look::default();
        assert_eq!((look.size, look.line, look.lines), (28.0, 32, 4));
    }
}
