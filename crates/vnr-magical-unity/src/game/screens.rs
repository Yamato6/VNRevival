//! The title and continue screens and the quit dialog, as `M-UNITY.sdll`
//! builds them (`Screen_Open` `0x100016a0`) and runs them
//! (`Screen_RunMenu` `0x10001bd0`, `FUN_10001f50`).
//!
//! Each screen is a `CGD` with two buttons cut from a `TEXB`; a button is
//! shown only while it is the one picked, and the `CMAP` tells which one
//! is under the pointer (its region less one).

use std::sync::Arc;

use overflow_mainsystem::Cmap;
use vnr_core::{Canvas, Color, Font, Sprite, TextStyle};
use vnr_mainsystem::assets::{Assets, Picture};
use vnr_mainsystem::message::cut;

/// `Sound_PlaySe` 031 on channel 0 when the pick moves, 032 on channel 1
/// when one is taken.
pub const SE_MOVE: u32 = 0x1f;
pub const SE_TAKE: u32 = 0x20;

/// A pointer move counts when it goes more than 3 pixels (the sum of both
/// axes) from where it last counted (`FUN_10006500`).
const POINTER_SLACK: i32 = 3;

/// The two menus of `Screen_Open`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// State 2: button 0 starts, button 1 asks to quit; up and down move.
    Title,
    /// State 3: button 0 continues, button 1 gives up; left and right move.
    Continue,
}

/// A button: where its cut of the `TEXB` is, and where it goes.
struct Button {
    cut: (u32, u32, u32, u32),
    at: (i32, i32),
}

const TITLE_BUTTONS: [Button; 2] = [
    Button {
        cut: (0, 0, 0x1fb, 0x5c),
        at: (0x94, 0x172),
    },
    Button {
        cut: (0, 0x5c, 0xbf, 0x4a),
        at: (0x133, 0x1d9),
    },
];
const CONTINUE_BUTTONS: [Button; 2] = [
    Button {
        cut: (0, 0, 0x83, 0x80),
        at: (0xc5, 0x17b),
    },
    Button {
        cut: (0x84, 0, 0x83, 0x80),
        at: (0x1f2, 0x17b),
    },
];

impl Kind {
    fn folder(self) -> &'static str {
        match self {
            Kind::Title => "TITLE",
            Kind::Continue => "CONTINUE",
        }
    }

    pub fn file(self, ext: &str) -> String {
        let folder = self.folder();
        format!("GRAPHIC/{folder}/{folder}.{ext}")
    }

    /// The music, looped.
    pub fn music(self) -> &'static str {
        match self {
            Kind::Title => "opening",
            Kind::Continue => "continue",
        }
    }

    fn buttons(self) -> &'static [Button; 2] {
        match self {
            Kind::Title => &TITLE_BUTTONS,
            Kind::Continue => &CONTINUE_BUTTONS,
        }
    }
}

/// The keys a menu reads (`FUN_10008950` … `FUN_10008a50`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKey {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Cancel,
}

/// What a frame of the menu did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Step {
    /// Sound effects, as (channel, number).
    pub sounds: Vec<(usize, u32)>,
    /// The button taken.
    pub taken: Option<usize>,
}

/// A menu on the screen.
pub struct Menu {
    pub kind: Kind,
    background: Option<Picture>,
    buttons: Vec<(Arc<Sprite>, (i32, i32))>,
    click_map: Option<Cmap>,
    /// The button picked (`param_1[10]`), `None` for none.
    picked: Option<usize>,
    /// Where the pointer last counted (`param_1[6]`, `[7]`).
    anchor: (i32, i32),
}

impl Menu {
    /// `Screen_Open` and the start of `FUN_100011e0`: the button under the
    /// pointer is picked.
    pub fn load(assets: &mut Assets, kind: Kind, pointer: (i32, i32)) -> Self {
        let sheet = assets.picture(&kind.file("TEXB"));
        let buttons = kind
            .buttons()
            .iter()
            .map(|b| {
                let (x, y, w, h) = b.cut;
                let sprite = match &sheet {
                    Some(sheet) => cut(&sheet.sprite, x, y, w, h),
                    None => Sprite::from_rgba(0, 0, Vec::new()),
                };
                (Arc::new(sprite), b.at)
            })
            .collect();
        let mut menu = Self {
            kind,
            background: assets.picture(&kind.file("CGD")),
            buttons,
            click_map: assets.click_map(&kind.file("CMAP")),
            picked: None,
            anchor: pointer,
        };
        menu.picked = menu.button_at(pointer);
        menu
    }

    /// The button at a point (`FUN_1000a1e0` less one).
    pub fn button_at(&self, (x, y): (i32, i32)) -> Option<usize> {
        let region = self.click_map.as_ref()?.region_at(x, y);
        usize::from(region)
            .checked_sub(1)
            .filter(|&b| b < self.buttons.len())
    }

    /// The button picked, for tests.
    #[cfg(test)]
    pub fn picked(&self) -> Option<usize> {
        self.picked
    }

    /// One pass of `Screen_RunMenu`: a click on the picked button or the
    /// confirm key takes it; else a pointer move picks the button under
    /// it (or none), else the keys move the pick round.
    pub fn input(&mut self, pointer: (i32, i32), click: bool, keys: &[MenuKey]) -> Step {
        let mut step = Step::default();
        let under = self.button_at(pointer);
        let confirm = keys.contains(&MenuKey::Confirm);
        if ((click && under == self.picked) || confirm)
            && let Some(b) = self.picked
        {
            step.sounds.push((1, SE_TAKE));
            step.taken = Some(b);
            return step;
        }
        let (ax, ay) = self.anchor;
        if (pointer.0 - ax).abs() + (pointer.1 - ay).abs() > POINTER_SLACK {
            self.anchor = pointer;
            if under != self.picked {
                if under.is_some() {
                    step.sounds.push((0, SE_MOVE));
                }
                self.picked = under;
            }
            return step;
        }
        let (back, on) = match self.kind {
            Kind::Title => (MenuKey::Up, MenuKey::Down),
            Kind::Continue => (MenuKey::Left, MenuKey::Right),
        };
        let last = self.buttons.len() - 1;
        if keys.contains(&back) {
            step.sounds.push((0, SE_MOVE));
            self.picked = match self.picked {
                Some(b) if b > 0 => Some(b - 1),
                // From none or the first: the last.
                _ => Some(last),
            };
        }
        if keys.contains(&on) {
            step.sounds.push((0, SE_MOVE));
            self.picked = match self.picked {
                Some(b) if b < last => Some(b + 1),
                // From none the first: -1 + 1.
                None => Some(0),
                Some(_) => Some(0),
            };
        }
        step
    }

    /// The `CGD`, and the picked button over it.
    pub fn draw(&self, canvas: &mut Canvas) {
        if let Some(bg) = &self.background {
            canvas.draw(&bg.sprite, bg.x, bg.y, 255);
        }
        if let Some((sprite, (x, y))) = self.picked.and_then(|b| self.buttons.get(b)) {
            canvas.draw(sprite, *x, *y, 255);
        }
    }
}

/// The quit dialog (resource 0x65): caption マジカル★ユニティー, the
/// question, 終了 (the default button) and キャンセル. Its template is
/// 143 x 49 dialog units in ＭＳ Ｐゴシック 10 pt, at the top left of the
/// game's screen (no `DS_CENTER`); drawn here in the classic Windows look
/// with 10 pt as 13 px and a dialog unit as 6/4 x 13/8 px.
pub struct QuitDialog {
    /// The button with the focus: 0 終了, 1 キャンセル.
    focus: usize,
    /// The button under a held left button.
    pressed: Option<usize>,
}

const CAPTION: &str = "マジカル★ユニティー";
const QUESTION: &str = "マジカル★ユニティーを終了しますか？";
const BUTTON_TEXT: [&str; 2] = ["終了", "キャンセル"];
const FONT_PX: f32 = 13.0;
/// The frame (`DS_MODALFRAME`) and the caption bar.
const BORDER: i32 = 3;
const CAPTION_H: i32 = 19;
/// The client area and the controls, from the template's dialog units.
const CLIENT: (i32, i32) = (dlu_x(143), dlu_y(49));
const QUESTION_AT: (i32, i32) = (dlu_x(6), dlu_y(6));
const BUTTONS_AT: [(i32, i32); 2] = [(dlu_x(18), dlu_y(30)), (dlu_x(78), dlu_y(30))];
const BUTTON_SIZE: (i32, i32) = (dlu_x(50), dlu_y(14));

const fn dlu_x(n: i32) -> i32 {
    n * 6 / 4
}

const fn dlu_y(n: i32) -> i32 {
    n * 13 / 8
}

const FACE: Color = Color::rgb(0xd4, 0xd0, 0xc8);
const LIGHT: Color = Color::rgb(0xff, 0xff, 0xff);
const SHADOW: Color = Color::rgb(0x80, 0x80, 0x80);
const DARK: Color = Color::rgb(0x40, 0x40, 0x40);
const CAPTION_BG: Color = Color::rgb(0x0a, 0x24, 0x6a);

/// What the dialog answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Quit,
    Cancel,
}

impl Default for QuitDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl QuitDialog {
    pub fn new() -> Self {
        Self {
            focus: 0,
            pressed: None,
        }
    }

    fn origin() -> (i32, i32) {
        (BORDER, BORDER + CAPTION_H)
    }

    pub fn button_rect(i: usize) -> (i32, i32, i32, i32) {
        let (ox, oy) = Self::origin();
        let (x, y) = BUTTONS_AT[i];
        (ox + x, oy + y, BUTTON_SIZE.0, BUTTON_SIZE.1)
    }

    /// The button at a point of the screen.
    pub fn button_at(&self, (px, py): (i32, i32)) -> Option<usize> {
        (0..2).find(|&i| {
            let (x, y, w, h) = Self::button_rect(i);
            px >= x && py >= y && px < x + w && py < y + h
        })
    }

    /// A Windows push button: it acts when the left button is let go over
    /// the button it went down on; Enter takes the focused one, Escape
    /// cancels, the arrows and Tab move the focus.
    pub fn input(
        &mut self,
        down: Option<(i32, i32)>,
        up: Option<(i32, i32)>,
        keys: &[MenuKey],
    ) -> Option<Answer> {
        let answer = |b: usize| if b == 0 { Answer::Quit } else { Answer::Cancel };
        if let Some(p) = down {
            self.pressed = self.button_at(p);
            if let Some(b) = self.pressed {
                self.focus = b;
            }
        }
        if let Some(p) = up {
            let pressed = self.pressed.take();
            if let Some(b) = pressed.filter(|&b| self.button_at(p) == Some(b)) {
                return Some(answer(b));
            }
        }
        for key in keys {
            match key {
                MenuKey::Confirm => return Some(answer(self.focus)),
                MenuKey::Cancel => return Some(Answer::Cancel),
                MenuKey::Left | MenuKey::Up | MenuKey::Right | MenuKey::Down => {
                    self.focus ^= 1;
                }
            }
        }
        None
    }

    pub fn draw(&self, canvas: &mut Canvas, font: &mut Font) {
        let (cw, ch) = CLIENT;
        let (w, h) = (cw + 2 * BORDER, ch + CAPTION_H + 2 * BORDER);
        raised(canvas, (0, 0, w, h));
        canvas.fill_rect(
            BORDER,
            BORDER,
            (w - 2 * BORDER) as u32,
            CAPTION_H as u32,
            CAPTION_BG,
        );
        let bold = TextStyle {
            bold: true,
            ..TextStyle::plain(FONT_PX, LIGHT)
        };
        font.draw_line(
            canvas,
            (BORDER + 3) as f32,
            (BORDER + 3) as f32,
            CAPTION,
            bold,
        );
        let (ox, oy) = Self::origin();
        let plain = TextStyle::plain(FONT_PX, Color::BLACK);
        let (qx, qy) = QUESTION_AT;
        font.draw_line(canvas, (ox + qx) as f32, (oy + qy) as f32, QUESTION, plain);
        for (i, text) in BUTTON_TEXT.iter().enumerate() {
            let rect = Self::button_rect(i);
            let (x, y, bw, bh) = rect;
            let down = self.pressed == Some(i);
            if down {
                canvas.fill_rect(x, y, bw as u32, bh as u32, DARK);
                canvas.fill_rect(x + 1, y + 1, (bw - 2) as u32, (bh - 2) as u32, SHADOW);
                canvas.fill_rect(x + 2, y + 2, (bw - 3) as u32, (bh - 3) as u32, FACE);
            } else {
                raised(canvas, rect);
            }
            // The focused button, the default one, has a black frame.
            if self.focus == i {
                frame(canvas, (x - 1, y - 1, bw + 2, bh + 2), Color::BLACK);
            }
            let tw = font.measure(text, FONT_PX);
            let shift = i32::from(down);
            let tx = x as f32 + (bw as f32 - tw) / 2.0 + shift as f32;
            let ty = y as f32 + (bh as f32 - FONT_PX) / 2.0 + shift as f32;
            font.draw_line(canvas, tx, ty, text, plain);
        }
    }
}

/// A rectangle with the classic raised edge.
fn raised(canvas: &mut Canvas, (x, y, w, h): (i32, i32, i32, i32)) {
    canvas.fill_rect(x, y, w as u32, h as u32, DARK);
    canvas.fill_rect(x, y, (w - 1) as u32, (h - 1) as u32, LIGHT);
    canvas.fill_rect(x + 1, y + 1, (w - 2) as u32, (h - 2) as u32, SHADOW);
    canvas.fill_rect(x + 1, y + 1, (w - 3) as u32, (h - 3) as u32, FACE);
}

fn frame(canvas: &mut Canvas, (x, y, w, h): (i32, i32, i32, i32), color: Color) {
    canvas.fill_rect(x, y, w as u32, 1, color);
    canvas.fill_rect(x, y + h - 1, w as u32, 1, color);
    canvas.fill_rect(x, y, 1, h as u32, color);
    canvas.fill_rect(x + w - 1, y, 1, h as u32, color);
}
