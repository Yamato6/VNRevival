//! The message window and the choices (`Message.sdll`), laid out by
//! `MESSAGE.INI`. The text itself is a [`Message`] of `vnr-mainsystem`.
//!
//! `Margin` is the room over and under each line, not one around the
//! text: 28 pixels of text make the lines 32 apart (`Message_Show`
//! `0x10004030`). The text has no shadow, and the pictures of the window
//! are as opaque as they are drawn.

use std::sync::Arc;

use overflow_mainsystem::ini::Profile;
use vnr_core::settings::Settings as PlayerSettings;
use vnr_core::{Canvas, Color, Font, FontChoice, FontFamily, Outline, Sprite, TextStyle};
use vnr_mainsystem::message::{GLYPH, Look, Message, Pace, Pen, State, cut};

use crate::assets::Assets;
use crate::config::Face;

/// Ver1.1's speakers by row of `MESSNAME.TEXB`: what each name plate
/// says.
pub const SPEAKERS: [&str; 38] = [
    "瞬",
    "ちっちゃな女の子",
    "アナウンス",
    "モノローグ",
    "一同",
    "空",
    "止",
    "時",
    "若葉",
    "受付",
    "女の子",
    "女性",
    "神楽",
    "男",
    "男Ａ",
    "男Ｂ",
    "男Ｃ",
    "男Ｄ",
    "男Ｅ",
    "男Ｆ",
    "中年男",
    "番号案内",
    "舞",
    "母",
    "踊子",
    "藍",
    "理央",
    "理奈",
    "理奈＆理央",
    "ちっちゃい子",
    "ちっちゃい神楽",
    "止の妻",
    "初花",
    "女子校生",
    "夏日",
    "ＴＶ",
    "客",
    "宅配便",
];

/// Summer Radish 2's speakers by row of `MESFRAME/NAME.TEXB`, without the
/// spaces that centre short names on the plate. Row 0 is りでる: the hero
/// has no plate.
pub const SPEAKERS2: [&str; 52] = [
    "りでる",
    "お母さん",
    "さゆら",
    "空",
    "時",
    "初花おばさま",
    "男",
    "りん",
    "理香",
    "止",
    "妹",
    "妹たち",
    "ロボ",
    "客Ａ",
    "客Ｂ",
    "一同",
    "赤ちゃん",
    "客Ｃ",
    "客Ｄ",
    "客",
    "救急隊員",
    "行列客",
    "ジャイ子",
    "柊葉月",
    "宮前ゆずる",
    "御台場らんこ",
    "ことぶき司",
    "クレア＆フェルオルド",
    "ぽよん",
    "マリィ",
    "らん",
    "すず",
    "ミミ",
    "ティークちゃん",
    "ちえ",
    "しずこ",
    "はじめ",
    "ゆい",
    "バグ子＆姉",
    "杉山亜以",
    "女性",
    "業者Ａ",
    "業者Ｂ",
    "客ＡＢＣ",
    "ばぐ子",
    "姉さん",
    "クレア",
    "フェルオルド",
    "らんこ",
    "司",
    "ぱよん",
    "女の子",
];

/// ＬＯＳＴ－Ｍ's speakers by row of `MESFRAME/NAME.TEXB`. Row 0 is the
/// hero's given name.
pub const LOST_M_SPEAKERS: [&str; 62] = [
    "周平",
    "モノローグ",
    "芽衣子",
    "芽衣子の声",
    "円",
    "円の声",
    "誰かの声",
    "操子",
    "操子の声",
    "美沙子",
    "美沙子の声",
    "メイ",
    "孝蔵",
    "孝蔵の声",
    "孝之",
    "おばさん",
    "かける",
    "じいちゃん",
    "ばあちゃん",
    "引越し業者",
    "引越し業者の声",
    "運転手",
    "駅員",
    "円の父親",
    "円の父親の声",
    "円の母親",
    "教師",
    "校長",
    "女子生徒",
    "女子生徒１",
    "女子生徒２",
    "女子生徒の声",
    "女子生徒達",
    "女子生徒達の声",
    "女性",
    "女生徒",
    "女生徒Ａ",
    "女生徒Ｂ",
    "生徒",
    "生徒Ａ",
    "生徒Ｂ",
    "生徒たち",
    "担任",
    "男子生徒",
    "男子生徒Ａ",
    "男子生徒Ｂ",
    "男子生徒の声",
    "通行人Ａ",
    "通行人Ｂ",
    "店員",
    "店員の声",
    "隣りのクラスの女子",
    "？？？",
    "若い男",
    "若い男の声",
    "声",
    "アナウンス",
    "女子生徒Ａ",
    "女子生徒Ｂ",
    "男達",
    "男Ａ",
    "ちっちゃい女の子",
];

/// How much wider the original's bold ＭＳ Ｐ明朝 is than the plain one, in
/// ems, measured in its screenshots.
const BOLD_SPACING: f32 = 0.02;

/// The fonts of the game: the player's, or ＭＳ Ｐゴシック and ＭＳ Ｐ明朝 when
/// they keep the game's own.
pub struct Fonts {
    pub main: Font,
    mincho: Option<Font>,
}

impl Fonts {
    pub fn load(choice: FontChoice) -> Result<Self, String> {
        let mut main = choice.load(FontFamily::Gothic)?;
        let mut mincho = (choice == FontChoice::Original)
            .then(|| choice.load(FontFamily::Mincho).ok())
            .flatten();
        for font in std::iter::once(&mut main).chain(&mut mincho) {
            font.set_bold_spacing(BOLD_SPACING);
        }
        Ok(Self { main, mincho })
    }

    /// The font for text in ＭＳ Ｐ明朝 (`true`) or ＭＳ Ｐゴシック.
    pub fn get(&mut self, mincho: bool) -> &mut Font {
        match &mut self.mincho {
            Some(font) if mincho => font,
            _ => &mut self.main,
        }
    }
}

/// The look of the original at the player's default settings: the window as
/// it is drawn, and lighter below the default opacity.
pub fn look(player: &PlayerSettings) -> Look {
    let default = u32::from(PlayerSettings::default().window_alpha()).max(1);
    let window = u32::from(player.window_alpha()) * 255 / default;
    Look {
        window: window.min(255) as u8,
        ..Look::new(player)
    }
}

/// The game has no shadow: the player's outline is the only edge.
fn style(look: &Look, color: Color) -> TextStyle {
    let mut style = look.style(color);
    if look.outline != Outline::Outline && !look.high_contrast {
        style.shadow = None;
    }
    style
}

/// A rectangle of the INI, `x,y,width,height`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Area {
    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn cut(self, sheet: &Sprite) -> Sprite {
        let n = |v: i32| v.max(0) as u32;
        let (x, y) = (n(self.x).min(sheet.width), n(self.y).min(sheet.height));
        cut(sheet, x, y, n(self.w), n(self.h))
    }

    fn right(self, by: i32) -> Self {
        Self {
            x: self.x + by * self.w,
            ..self
        }
    }
}

/// The numbers of `section` / `key`; the missing ones are 0.
fn numbers<const N: usize>(ini: &Profile, section: &str, key: &str) -> [i32; N] {
    let mut out = [0; N];
    let text = ini.get(section, key).unwrap_or("");
    for (o, n) in out.iter_mut().zip(text.split(',')) {
        *o = n.trim().parse().unwrap_or(0);
    }
    out
}

fn area(ini: &Profile, section: &str, key: &str) -> Area {
    let [x, y, w, h] = numbers(ini, section, key);
    Area { x, y, w, h }
}

fn color(ini: &Profile, key: &str) -> Color {
    let n = (ini.get("Select", key)).and_then(|t| u32::from_str_radix(t, 16).ok());
    let [_, r, g, b] = n.unwrap_or(0xff_ffff).to_be_bytes();
    Color::rgb(r, g, b)
}

/// The buttons of the window (`Menu01Type` on).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Skip,
    Backlog,
    Auto,
    System,
    Close,
    QuickSave,
}

impl Button {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "SKIP" => Self::Skip,
            "BACKLOG" => Self::Backlog,
            "AUTO" => Self::Auto,
            "SYSTEM" => Self::System,
            "CLOSE" => Self::Close,
            "QUICKSAVE" => Self::QuickSave,
            _ => return None,
        })
    }
}

/// A button: its place, and its pictures (plain and under the pointer,
/// then the same while its mode is on).
#[derive(Debug, Clone)]
struct MenuButton {
    button: Button,
    place: Area,
    pictures: Vec<Sprite>,
}

/// The mark that waits for a click.
#[derive(Debug, Clone)]
struct Mark {
    frames: Vec<Sprite>,
    ms: u64,
    at: (i32, i32),
}

/// A plate of a choice, cut in left, middle and right.
type Plate = [Sprite; 3];

#[derive(Debug, Clone)]
pub struct Window {
    frame: Sprite,
    frame_at: (i32, i32),
    /// Where the text goes, from the top of the first line's glyphs.
    text: Area,
    name_base: Sprite,
    name_at: (i32, i32),
    names: Arc<Sprite>,
    name: Area,
    /// What each row of `names` says.
    pub speakers: &'static [&'static str],
    marks: Vec<Mark>,
    buttons: Vec<MenuButton>,
    /// Plain and lit, then the same for a choice taken before.
    plates: Vec<Plate>,
    plate_height: i32,
    /// `Left` and `Right` of `[Select]`: the room either side of a
    /// choice's middle that can be clicked.
    plate_ends: (i32, i32),
    /// Text colours in the order of `plates`.
    colors: [Color; 4],
}

/// One choice as it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub text: String,
    /// What the script gets.
    pub number: i32,
    pub seen: bool,
}

/// Room between two choices.
const CHOICE_GAP: i32 = 8;
/// Room on each side of a choice's text, inside the middle of its plate.
const CHOICE_MARGIN: i32 = 8;

/// What a window with a message shows besides the text.
#[derive(Debug, Clone, Copy)]
pub struct Shown<'a> {
    /// The row of the name picture, and what to write in its place.
    pub plate: i32,
    pub name: Option<&'a str>,
    /// Height and colour of a written name.
    pub name_look: (i32, Color),
    /// The font of the message.
    pub face: Face,
    pub pace: Pace,
    pub hover: Option<Button>,
    /// How long the mark has been there, if it is.
    pub mark: Option<u64>,
    pub can_save: bool,
}

impl Window {
    pub fn load(assets: &mut Assets, speakers: &'static [&'static str]) -> Result<Self, String> {
        let ini = assets.profile("MESSAGE")?;
        let mut texture = |section: &str, key: &str| {
            let path = ini.get(section, key).unwrap_or("");
            (assets.sprite(path)).ok_or_else(|| format!("MESSAGE.INI: no picture {path}"))
        };
        let sheet = texture("Message", "Texture")?;
        let names = texture("Message", "NameTexture")?;
        let select = texture("Select", "Texture")?;
        let message = |key: &str| area(&ini, "Message", key);
        let point = |key: &str| {
            let [x, y] = numbers(&ini, "Message", key);
            (x, y)
        };
        let margin = ini.int("Message", "Margin", 0);
        let full = message("Area");
        let text = Area {
            y: full.y + margin,
            w: full.w - 2,
            ..full
        };
        let marks = (0..3)
            .map(|i| {
                let first = message(&format!("Button{i}Area"));
                let count = ini.int("Message", &format!("Button{i}Count"), 1).max(1);
                Mark {
                    frames: (0..count).map(|n| first.right(n).cut(&sheet)).collect(),
                    ms: ini.int("Message", &format!("Button{i}Time"), 200).max(1) as u64,
                    at: point(&format!("Button{i}Pos")),
                }
            })
            .collect();
        let buttons = (1..)
            .map_while(|i| {
                ini.get("Message", &format!("Menu{i:02}Type"))
                    .map(|t| (i, t))
            })
            .filter_map(|(i, kind)| {
                let button = Button::named(kind)?;
                let picture = message(&format!("Menu{i:02}Area"));
                let (x, y) = point(&format!("Menu{i:02}Pos"));
                // These have two more pictures: for a mode that is on, and
                // for when the game can be saved.
                let count = match button {
                    Button::Skip | Button::Auto | Button::QuickSave => 4,
                    _ => 2,
                };
                Some(MenuButton {
                    button,
                    place: Area { x, y, ..picture },
                    pictures: (0..count).map(|n| picture.right(n).cut(&sheet)).collect(),
                })
            })
            .collect();
        let size = |key: &str| ini.int("Select", key, 0);
        let plate_height = size("Height");
        let widths = [size("Left"), size("Center"), size("Right")];
        let whole: i32 = widths.iter().sum();
        let plates = (["First", "Second"].iter())
            .flat_map(|key| {
                let [x, y] = numbers(&ini, "Select", key);
                [(x, y), (x + whole, y)]
            })
            .map(|(x, y)| {
                let mut at = x;
                widths.map(|w| {
                    let piece = Area {
                        x: at,
                        y,
                        w,
                        h: plate_height,
                    };
                    at += w;
                    piece.cut(&select)
                })
            })
            // `Select_Run` sizes the right piece by `Left`'s width.
            .map(|[left, middle, right]| {
                let right = stretched(&right, left.width);
                [left, middle, right]
            })
            .collect();
        Ok(Self {
            frame: message("Window").cut(&sheet),
            frame_at: point("Draw"),
            text,
            name_base: message("NameBaseArea").cut(&sheet),
            name_at: point("NameBasePos"),
            names,
            name: message("NameArea"),
            speakers,
            marks,
            buttons,
            plates,
            plate_height,
            plate_ends: (widths[0], widths[2]),
            colors: ["FirstCOLOFF", "FirstCOLON", "SecondCOLOFF", "SecondCOLON"]
                .map(|key| color(&ini, key)),
        })
    }

    /// Pixels a line of text can take.
    pub fn text_width(&self) -> i32 {
        self.text.w
    }

    pub fn button_at(&self, x: i32, y: i32) -> Option<Button> {
        (self.buttons.iter())
            .find(|b| b.place.contains(x, y))
            .map(|b| b.button)
    }

    /// Draws the window with a message.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        fonts: &mut Fonts,
        pen: &mut Pen,
        message: &Message,
        look: &Look,
        shown: Shown<'_>,
    ) {
        let pace = shown.pace;
        let t = self.text;
        if look.high_contrast {
            canvas.fill_rect(t.x, t.y, t.w as u32, t.h as u32, Color::BLACK);
        }
        let (x, y) = self.frame_at;
        blit(canvas, &self.frame, x, y, look.window.max(1));
        for b in &self.buttons {
            // `FUN_10002d70`.
            let on = match b.button {
                Button::Skip => pace == Pace::Skip,
                Button::Auto => pace == Pace::Auto,
                Button::QuickSave => shown.can_save,
                _ => false,
            };
            let lit = shown.hover == Some(b.button);
            if let Some(p) = b.pictures.get(usize::from(lit) + 2 * usize::from(on)) {
                canvas.draw_7bit(p, b.place.x, b.place.y);
            }
        }
        if shown.plate >= 0 {
            self.draw_name(canvas, &mut fonts.main, pen, shown, look);
        }
        if message.state == State::Done {
            return;
        }
        let style = TextStyle {
            bold: shown.face.bold,
            ..style(look, message.color())
        };
        let font = fonts.get(shown.face.mincho);
        pen.set_mincho(shown.face.mincho);
        let drop = font.em_drop(look.size);
        for (i, line) in message.shown_lines().iter().enumerate() {
            let y = (t.y + i as i32 * look.line) as f32 - drop;
            pen.line(canvas, font, t.x as f32, y, line, style);
        }
        pen.set_mincho(false);
        if let Some(ms) = shown.mark {
            // `FUN_10002a90`.
            let mark = &self.marks[match pace {
                Pace::Normal => 0,
                Pace::Auto => 1,
                Pace::Skip => 2,
            }];
            let n = (ms / mark.ms) as usize % mark.frames.len();
            canvas.draw_7bit(&mark.frames[n], mark.at.0, mark.at.1);
        }
    }

    fn draw_name(
        &self,
        canvas: &mut Canvas,
        font: &mut Font,
        pen: &mut Pen,
        shown: Shown<'_>,
        look: &Look,
    ) {
        let (x, y) = self.name_at;
        let base = &self.name_base;
        blit(canvas, base, x, y, look.window.max(1));
        let (w, h) = (base.width as i32, base.height as i32);
        let row = Area {
            y: self.name.y + shown.plate * self.name.h,
            ..self.name
        };
        let written = shown.name.or_else(|| {
            let speaker = self.speakers.get(shown.plate as usize).copied();
            speaker.filter(|_| look.high_contrast)
        });
        match written {
            Some(name) => {
                let (size, color) = shown.name_look;
                let size = (size as f32 * look.size / GLYPH as f32).round();
                let size = size.min(self.name.h as f32 - 4.0);
                let size = fitted(font, name, size, w - 2 * CHOICE_MARGIN);
                let style = TextStyle {
                    size,
                    ..style(look, color)
                };
                let x = x as f32 + (w as f32 - font.measure(name, size)) / 2.0;
                let y = y as f32 + (h as f32 - size) / 2.0 - font.em_drop(size);
                pen.line(canvas, font, x, y, name, style);
            }
            None => {
                let picture = row.cut(&self.names);
                canvas.draw_7bit(&picture, x + (w - row.w) / 2, y + (h - row.h) / 2);
            }
        }
    }

    /// Where each choice can be clicked: one under the other around the
    /// middle of the screen, all as wide as the widest (`Select_Run`
    /// `0x10008bd0`). The middle of the plate is the widest text and
    /// `CHOICE_MARGIN` on each side, centred; `Left` and `Right` are
    /// outside it. Halves are taken as the original takes them, so an odd
    /// size puts the plates a pixel lower or more left.
    fn choice_places(&self, font: &mut Font, items: &[Item], look: &Look) -> Vec<Area> {
        let (left, right) = self.plate_ends;
        let widest = (items.iter())
            .map(|i| text_width(font, &i.text, look.size))
            .max()
            .unwrap_or(0);
        let middle = (widest + 2 * CHOICE_MARGIN).min(canvas_width() - left - right);
        let step = self.plate_height + CHOICE_GAP;
        let top = canvas_height() / 2 - step * items.len() as i32 / 2 + CHOICE_GAP / 2;
        (0..items.len() as i32)
            .map(|i| Area {
                x: (canvas_width() - middle) / 2 - left,
                y: top + i * step,
                w: left + middle + right,
                h: self.plate_height,
            })
            .collect()
    }

    pub fn choice_at(
        &self,
        font: &mut Font,
        items: &[Item],
        look: &Look,
        (x, y): (i32, i32),
    ) -> Option<usize> {
        (self.choice_places(font, items, look).iter()).position(|a| a.contains(x, y))
    }

    pub fn draw_choices(
        &self,
        canvas: &mut Canvas,
        font: &mut Font,
        pen: &mut Pen,
        items: &[Item],
        hover: Option<usize>,
        look: &Look,
    ) {
        let places = self.choice_places(font, items, look);
        for (i, (item, a)) in items.iter().zip(places).enumerate() {
            let which = usize::from(hover == Some(i)) + 2 * usize::from(item.seen);
            let [left, middle, right] = &self.plates[which];
            let (l, r) = self.plate_ends;
            let room = (a.w - l - r).max(0);
            canvas.draw_7bit(left, a.x, a.y);
            canvas.draw_7bit(&stretched(middle, room as u32), a.x + l, a.y);
            // The right piece, squeezed to `Left`'s width, starts where the
            // middle ends.
            canvas.draw_7bit(right, a.x + l + room, a.y);
            // A choice wider than the screen, in a translation, is smaller.
            let size = fitted(font, &item.text, look.size, room - CHOICE_MARGIN);
            // Each text is centred on the screen with its margins, and
            // centred in the plate's height, in whole pixels.
            let boxed = text_width(font, &item.text, size) + 2 * CHOICE_MARGIN;
            let x = ((canvas_width() - boxed) / 2 + CHOICE_MARGIN) as f32;
            let y = (a.y + (a.h - size.round() as i32) / 2) as f32 - font.em_drop(size);
            let style = TextStyle {
                size,
                ..style(look, self.colors[which])
            };
            pen.line(canvas, font, x, y, &item.text, style);
        }
    }
}

/// The width of `text` in whole pixels, as the original measures it.
fn text_width(font: &mut Font, text: &str, size: f32) -> i32 {
    font.measure(text, size).floor() as i32
}

/// `sprite` made `width` wide by picking columns, as the original's
/// textures stretch (16.16 fixed-point steps from the left).
fn stretched(sprite: &Sprite, width: u32) -> Sprite {
    if sprite.width == 0 || width == sprite.width {
        return sprite.clone();
    }
    let step = (u64::from(sprite.width) << 16) / u64::from(width.max(1));
    let stride = sprite.width as usize * 4;
    let mut pixels = Vec::with_capacity(width as usize * sprite.height as usize * 4);
    for row in sprite.pixels.chunks_exact(stride) {
        for d in 0..u64::from(width) {
            let s = ((d * step) >> 16) as usize * 4;
            pixels.extend_from_slice(&row[s..s + 4]);
        }
    }
    Sprite {
        width,
        height: sprite.height,
        pixels,
    }
}

/// Draws a window piece at the player's opacity: as the original at the
/// default, lighter or darker otherwise.
fn blit(canvas: &mut Canvas, sprite: &Sprite, x: i32, y: i32, opacity: u8) {
    if opacity == 255 {
        canvas.draw_7bit(sprite, x, y);
    } else {
        canvas.draw(sprite, x, y, opacity);
    }
}

/// `size`, or the largest one at which `text` is no wider than `room`.
fn fitted(font: &mut Font, text: &str, size: f32, room: i32) -> f32 {
    let width = font.measure(text, size);
    if width <= room as f32 {
        size
    } else {
        (size * room as f32 / width).floor().max(1.0)
    }
}

fn canvas_width() -> i32 {
    crate::stage::WIDTH as i32
}

fn canvas_height() -> i32 {
    crate::stage::HEIGHT as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As in screenshots of the original.
    #[test]
    fn the_default_look_is_the_original() {
        let mut player = PlayerSettings::default();
        let usual = look(&player);
        assert_eq!((usual.size, usual.line, usual.window), (28.0, 32, 255));
        assert_eq!(style(&usual, Color::WHITE).shadow, None);
        player.outline = Outline::Outline;
        assert!(style(&look(&player), Color::WHITE).shadow.is_some());
        player.window /= 2;
        assert_eq!(look(&player).window, 126);
        player.window = 10;
        assert_eq!(look(&player).window, 255);
    }
}
