//! The message windows as `INIT` sets them up (`SET_PIC`, `SET_FONT`,
//! `SET_LINE`, `SET_STR`, `SET_TXT`, `SET_FRAME`, `SET_ANIT`, `SET_ANIM`,
//! `0x40f740`…`0x410220`) and the layout of their text
//! (`Msg_DrawStep`, `0x41bf70`).
//!
//! `INIT` runs these once, before the title; VNRevival reads them from the
//! script up front, so that a loaded game has them too. Frames 1–3 are the
//! message windows: `MODE "NOR"` shows frame 1 (or the vertical frame 2,
//! a setting), `MODE "EVENT"` frame 3; frames 4–6 belong to the backlog.
//! A frame is a picture (drawn at the window opacity the player chose)
//! and a text window over it, which lays characters out from an origin
//! with a fixed pitch and moves to the next line when the next one does
//! not fit. Small kana and closing punctuation only need half the pitch
//! to stay on the line (`0x419a70`, table `0x44d06c`).

use std::collections::HashMap;

use vnr_core::ui::Surface;
use vnr_core::{Color, Font, TextStyle};

use crate::text::{Page, Span, Speaker};
use crate::vm::{Machine, Pc, Program, Value};

/// Opcodes of the set-up commands.
mod op {
    pub const SET_PIC: u16 = 50;
    pub const SET_TXT: u16 = 51;
    pub const SET_FONT: u16 = 52;
    pub const SET_LINE: u16 = 53;
    pub const SET_STR: u16 = 54;
    pub const SET_ANIM: u16 = 55;
    pub const SET_ANIT: u16 = 56;
    pub const SET_NAME: u16 = 58;
    pub const SET_FRAME: u16 = 61;
}

/// The font size of the game's windows, which the player's text size
/// replaces (22 in `SET_FONT`).
pub const BASE_SIZE: f32 = 22.0;

/// Ruby: 10-pixel characters 9 pixels above the line (`Msg_DrawStep`
/// case `0x0F`), for a 22-pixel font.
const RUBY_SIZE: f32 = 10.0;
const RUBY_RISE: f32 = 9.0;
/// Emphasis dots: the font's `・` 16 pixels up (case `0x10`).
const DOT_RISE: f32 = 16.0;

/// Characters that may hang past the end of a line (half a pitch).
const HALF: &str = "、。，．・：；？！ー」』）］｝〕〉》】～…‥っゃゅょァィゥェォッャュョぁぃぅぇぉ";

/// `SET_PIC`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pic {
    pub file: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub alpha: u8,
}

/// `SET_FONT`.
#[derive(Debug, Clone, PartialEq)]
pub struct FontDef {
    pub shadow: i32,
    pub size: f32,
    pub color: [u8; 3],
    pub shadow_color: [u8; 3],
}

/// `SET_LINE`: directions (0 +x, 1 −x, 2 +y, 3 −y), pitches and origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineDef {
    pub chars: i32,
    pub lines: i32,
    /// Negative: absolute pixels; otherwise added to the font size.
    pub char_pitch: i32,
    pub line_pitch: i32,
    pub x: i32,
    pub y: i32,
}

impl LineDef {
    fn pitch(v: i32, size: f32) -> f32 {
        if v < 0 { -v as f32 } else { size + v as f32 }
    }

    pub fn vertical(&self) -> bool {
        self.chars >= 2
    }
}

/// `SET_STR`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleDef {
    pub font: usize,
    pub line: usize,
    /// `keep` = 0: the end of a message keeps the page (flag `0x20`).
    pub keep: bool,
    /// The wait icons: at the end of a message, at a page break.
    pub anims: [usize; 2],
}

/// `SET_TXT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextWin {
    pub style: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub name: String,
}

/// `SET_FRAME`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameDef {
    pub window: usize,
    pub picture: usize,
    pub name_window: usize,
}

/// A wait icon (`SET_ANIT` steps made into `SET_ANIM`): the game's are an
/// image shown for `on` ms, hidden for `off` ms (control step 3), then
/// again from the start (control step 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitIcon {
    pub file: String,
    pub on_ms: u32,
    pub off_ms: u32,
    pub x: i32,
    pub y: i32,
}

impl WaitIcon {
    /// Whether it shows `ms` after the wait started.
    pub fn visible(&self, ms: u64) -> bool {
        let cycle = u64::from(self.on_ms + self.off_ms).max(1);
        ms % cycle < u64::from(self.on_ms)
    }
}

/// A speaker defined by `SET_NAME`, with the offset of its record in
/// `INIT` (for translated names).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub speaker: Speaker,
    pub offset: usize,
}

/// Everything `INIT` sets up.
#[derive(Debug, Clone, Default)]
pub struct Ui {
    pub pics: HashMap<usize, Pic>,
    pub fonts: HashMap<usize, FontDef>,
    pub lines: HashMap<usize, LineDef>,
    pub styles: HashMap<usize, StyleDef>,
    pub windows: HashMap<usize, TextWin>,
    pub frames: HashMap<usize, FrameDef>,
    pub icons: HashMap<usize, WaitIcon>,
    pub names: Vec<Name>,
}

fn int(args: &[Value], i: usize) -> i32 {
    args.get(i).and_then(Value::int).unwrap_or(0)
}

fn id(args: &[Value], i: usize) -> usize {
    usize::try_from(int(args, i)).unwrap_or(0)
}

fn string(args: &[Value], i: usize) -> String {
    args.get(i)
        .and_then(Value::str)
        .unwrap_or_default()
        .to_string()
}

/// A `SET_FONT` colour: `RRRGGGBBB` in decimal.
fn decimal_rgb(v: i32) -> [u8; 3] {
    let v = v.max(0);
    [
        (v / 1_000_000).min(255) as u8,
        (v / 1000 % 1000).min(255) as u8,
        (v % 1000).min(255) as u8,
    ]
}

fn byte(args: &[Value], i: usize, default: u8) -> u8 {
    args.get(i)
        .and_then(Value::int)
        .map_or(default, |v| v.clamp(0, 255) as u8)
}

impl Ui {
    /// Reads the set-up commands of every script (they are all in
    /// `INIT`), in order.
    pub fn from_program(program: &Program) -> Self {
        let mut ui = Ui::default();
        let vm = Machine::new(Pc {
            script: 0,
            record: 0,
        });
        // `SET_ANIT` steps waiting for their `SET_ANIM`.
        let mut steps: Vec<(i32, Vec<Value>)> = Vec::new();
        for code in &program.codes {
            for record in &code.script.records {
                if !matches!(record.opcode, 50..=58 | op::SET_FRAME) {
                    continue;
                }
                let Ok(a) = vm.args(record) else {
                    continue;
                };
                match record.opcode {
                    op::SET_PIC => {
                        let flags = int(&a, 1);
                        let (x, y) = if flags / 100 % 10 != 0 {
                            (0, 0)
                        } else {
                            (int(&a, 3), int(&a, 4))
                        };
                        ui.pics.insert(
                            id(&a, 0),
                            Pic {
                                file: string(&a, 2),
                                x,
                                y,
                                z: int(&a, 5),
                                alpha: byte(&a, 6, 255),
                            },
                        );
                    }
                    op::SET_FONT => {
                        let size = int(&a, 3);
                        ui.fonts.insert(
                            id(&a, 0),
                            FontDef {
                                shadow: int(&a, 2),
                                size: if (8..=64).contains(&size) {
                                    size as f32
                                } else {
                                    24.0
                                },
                                color: a.get(5).and_then(Value::int).map_or([255; 3], decimal_rgb),
                                shadow_color: a
                                    .get(6)
                                    .and_then(Value::int)
                                    .map_or([0; 3], decimal_rgb),
                            },
                        );
                    }
                    op::SET_LINE => {
                        ui.lines.insert(
                            id(&a, 0),
                            LineDef {
                                chars: int(&a, 1),
                                lines: int(&a, 2),
                                char_pitch: int(&a, 3),
                                line_pitch: int(&a, 4),
                                x: int(&a, 5),
                                y: int(&a, 6),
                            },
                        );
                    }
                    op::SET_STR => {
                        ui.styles.insert(
                            id(&a, 0),
                            StyleDef {
                                font: id(&a, 1),
                                line: id(&a, 2),
                                keep: int(&a, 5) == 0,
                                anims: [id(&a, 6), id(&a, 7)],
                            },
                        );
                    }
                    op::SET_TXT => {
                        ui.windows.insert(
                            id(&a, 0),
                            TextWin {
                                style: id(&a, 1),
                                x: int(&a, 2),
                                y: int(&a, 3),
                                w: int(&a, 4),
                                h: int(&a, 5),
                                name: string(&a, 7),
                            },
                        );
                    }
                    op::SET_FRAME => {
                        ui.frames.insert(
                            id(&a, 0),
                            FrameDef {
                                window: id(&a, 1),
                                picture: id(&a, 2),
                                name_window: id(&a, 3),
                            },
                        );
                    }
                    op::SET_ANIT => steps.push((int(&a, 0), a)),
                    op::SET_ANIM => {
                        let image = steps.iter().find(|(kind, _)| *kind == 0);
                        let off = steps
                            .iter()
                            .find(|(kind, s)| *kind == 1 && int(s, 1) == 3)
                            .map_or(0, |(_, s)| int(s, 2));
                        if let Some((_, s)) = image {
                            ui.icons.insert(
                                id(&a, 0),
                                WaitIcon {
                                    file: string(s, 4),
                                    on_ms: int(s, 1).max(0) as u32,
                                    off_ms: off.max(0) as u32,
                                    x: int(&a, 3),
                                    y: int(&a, 4),
                                },
                            );
                        }
                        steps.clear();
                    }
                    op::SET_NAME => {
                        let name = string(&a, 0);
                        if !name.is_empty() {
                            ui.names.push(Name {
                                speaker: Speaker {
                                    name,
                                    color: [byte(&a, 2, 255), byte(&a, 3, 255), byte(&a, 4, 255)],
                                    shadow: [byte(&a, 5, 0), byte(&a, 6, 0), byte(&a, 7, 0)],
                                },
                                offset: record.offset,
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
        ui
    }

    /// A speaker's colours; white on black for names `SET_NAME` lacks.
    pub fn speaker(&self, name: &str) -> Speaker {
        self.names
            .iter()
            .find(|n| n.speaker.name == name)
            .map(|n| n.speaker.clone())
            .unwrap_or_else(|| Speaker {
                name: name.to_string(),
                color: [255; 3],
                shadow: [0; 3],
            })
    }

    /// Frame `n` with its parts, if it is complete.
    pub fn frame(&self, n: usize) -> Option<Frame<'_>> {
        let def = self.frames.get(&n)?;
        let window = self.windows.get(&def.window)?;
        let style = self.styles.get(&window.style)?;
        Some(Frame {
            picture: self.pics.get(&def.picture),
            window,
            style,
            font: self.fonts.get(&style.font)?,
            line: self.lines.get(&style.line)?,
            names_inside: def.name_window == 0,
            icons: style.anims.map(|a| self.icons.get(&a)),
        })
    }
}

/// A message window, as drawn.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    pub picture: Option<&'a Pic>,
    pub window: &'a TextWin,
    pub style: &'a StyleDef,
    pub font: &'a FontDef,
    pub line: &'a LineDef,
    /// The speaker's name goes into the text (no name window).
    pub names_inside: bool,
    /// The wait icons: end of message, page break.
    pub icons: [Option<&'a WaitIcon>; 2],
}

impl Frame<'_> {
    /// The text area's origin on the screen.
    pub fn origin(&self) -> (f32, f32) {
        (
            (self.window.x + self.line.x) as f32,
            (self.window.y + self.line.y) as f32,
        )
    }

    /// Character and line pitch for text of `size` pixels: the window's,
    /// scaled with the size.
    pub fn pitches(&self, size: f32, line_height: f32) -> (f32, f32) {
        let base = self.font.size;
        let char_pitch = LineDef::pitch(self.line.char_pitch, base) * size / base;
        let line_pitch = LineDef::pitch(self.line.line_pitch, base) * size / base;
        (char_pitch, line_pitch.max(line_height))
    }

    /// The room for lines: across the lines, and along them.
    pub fn room(&self) -> (f32, f32) {
        if self.line.vertical() {
            (
                (self.window.w - self.window.w.min(self.line.x)) as f32,
                (self.window.h - self.line.y) as f32,
            )
        } else {
            (
                (self.window.h - self.line.y) as f32,
                (self.window.w - self.line.x) as f32,
            )
        }
    }
}

/// What a placed run draws.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Plain,
    Ruby(String),
    Dots,
}

/// A run of characters at its place: `x` along the line, `line` its
/// number.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub x: f32,
    pub line: usize,
    pub text: String,
    pub kind: Kind,
    pub color: [u8; 3],
    pub shadow: [u8; 3],
    pub size: f32,
    /// Index of its first character in the page, as typed.
    pub first: usize,
}

/// A page laid out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    pub items: Vec<Placed>,
    pub lines: usize,
}

/// Lays `page` out in lines `width` long, for text of `size` pixels
/// (the window's own size is [`BASE_SIZE`]). Each character takes its
/// width in `font`; a character that does not fit starts a new line,
/// unless it may hang (`HALF`) and half of it fits.
pub fn layout(font: &mut Font, page: &Page, size: f32, width: f32) -> Layout {
    let mut out = Layout {
        items: Vec::new(),
        lines: 1,
    };
    let mut x = 0.0f32;
    let mut line = 0usize;
    let mut at = 0usize;
    for block in &page.blocks {
        let mut cur = size;
        for span in &block.spans {
            let place = |text: String, kind: Kind, x: f32, line: usize, first: usize| Placed {
                x,
                line,
                text,
                kind,
                color: block.color,
                shadow: block.shadow,
                size: cur,
                first,
            };
            match span {
                Span::Break => {
                    line += 1;
                    x = 0.0;
                }
                Span::Size(s) => {
                    cur = s.map_or(size, |s| f32::from(s) * size / BASE_SIZE);
                }
                Span::Text(text) => {
                    let mut run = String::new();
                    let mut run_x = x;
                    let mut run_first = at;
                    for c in text.chars() {
                        let advance = font.measure(c.encode_utf8(&mut [0; 4]), cur);
                        let need = if HALF.contains(c) {
                            advance / 2.0
                        } else {
                            advance
                        };
                        if x > 0.0 && x + need > width {
                            if !run.is_empty() {
                                out.items.push(place(
                                    std::mem::take(&mut run),
                                    Kind::Plain,
                                    run_x,
                                    line,
                                    run_first,
                                ));
                            }
                            line += 1;
                            x = 0.0;
                        }
                        if run.is_empty() {
                            run_x = x;
                            run_first = at;
                        }
                        run.push(c);
                        x += advance;
                        at += 1;
                    }
                    if !run.is_empty() {
                        out.items
                            .push(place(run, Kind::Plain, run_x, line, run_first));
                    }
                }
                Span::Ruby { text, .. } | Span::Dots(text) if !text.is_empty() => {
                    let advance = font.measure(text, cur);
                    if x > 0.0 && x + advance > width {
                        line += 1;
                        x = 0.0;
                    }
                    let kind = match span {
                        Span::Ruby { reading, .. } => Kind::Ruby(reading.clone()),
                        _ => Kind::Dots,
                    };
                    out.items.push(place(text.clone(), kind, x, line, at));
                    x += advance;
                    at += text.chars().count();
                }
                Span::Ruby { .. } | Span::Dots(_) => {}
            }
        }
    }
    out.lines = line + 1;
    out
}

fn rgb(c: [u8; 3]) -> Color {
    Color::rgb(c[0], c[1], c[2])
}

/// How the text is drawn.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub size: f32,
    pub line_pitch: f32,
    /// Shadow (or outline) in the speaker's shadow colour.
    pub shadow: bool,
    pub outline: bool,
    /// White text, whatever the speaker (high contrast).
    pub plain: bool,
}

/// Draws the first `shown` characters of `layout` with the top-left of
/// line 0 at `origin`.
pub fn draw(
    surface: &mut Surface,
    font: &mut Font,
    layout: &Layout,
    origin: (f32, f32),
    shown: usize,
    look: Look,
) {
    let style = |p: &Placed, size: f32| TextStyle {
        size,
        color: if look.plain {
            Color::WHITE
        } else {
            rgb(p.color)
        },
        shadow: look.shadow.then(|| {
            if look.plain {
                Color::BLACK
            } else {
                rgb(p.shadow)
            }
        }),
        outline: look.outline,
        bold: false,
    };
    let scale = look.size / BASE_SIZE;
    for p in &layout.items {
        if p.first >= shown {
            break;
        }
        let count = (shown - p.first).min(p.text.chars().count());
        let text: String = p.text.chars().take(count).collect();
        let x = origin.0 + p.x;
        let top = origin.1 + p.line as f32 * look.line_pitch;
        // Larger text keeps its baseline with the line's.
        let y = top + font.ascent(look.size) - font.ascent(p.size);
        surface.text(font, x, y, &text, style(p, p.size));
        match &p.kind {
            Kind::Plain => {}
            Kind::Ruby(reading) => {
                let size = RUBY_SIZE * scale;
                let base = font.measure(&p.text, p.size);
                let chars: Vec<char> = reading.chars().collect();
                let n = chars.len() as f32;
                let advance = font.measure("あ", size);
                let total = advance * n;
                // Spread over the base, or centred over it when longer.
                let (start, step) = if total < base {
                    let gap = (base - total) / (n + 1.0);
                    (x + gap, advance + gap)
                } else {
                    (x + (base - total) / 2.0, advance)
                };
                let ry = top - RUBY_RISE * scale;
                for (i, c) in chars.iter().enumerate() {
                    let s = c.to_string();
                    surface.text(font, start + step * i as f32, ry, &s, style(p, size));
                }
            }
            Kind::Dots => {
                let mut dx = x;
                for c in text.chars() {
                    let w = font.measure(c.encode_utf8(&mut [0; 4]), p.size);
                    let dot = font.measure("・", p.size);
                    surface.text(
                        font,
                        dx + (w - dot) / 2.0,
                        y - DOT_RISE * scale,
                        "・",
                        style(p, p.size),
                    );
                    dx += w;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::Assets;
    use crate::assets::tests::game_dir;

    #[test]
    fn colours_are_decimal() {
        assert_eq!(decimal_rgb(255255255), [255, 255, 255]);
        assert_eq!(decimal_rgb(100100100), [100, 100, 100]);
    }

    #[test]
    fn icons_blink() {
        let icon = WaitIcon {
            file: String::new(),
            on_ms: 300,
            off_ms: 300,
            x: 0,
            y: 0,
        };
        assert!(icon.visible(0));
        assert!(!icon.visible(300));
        assert!(icon.visible(600));
    }

    #[test]
    fn reads_the_windows_of_init() {
        let Some(dir) = game_dir() else {
            return;
        };
        let mut assets = Assets::open(&dir).unwrap();
        let ui = Ui::from_program(&assets.program().unwrap());
        let nor = ui.frame(1).unwrap();
        assert_eq!(
            (nor.window.x, nor.window.y, nor.window.w, nor.window.h),
            (362, 46, 410, 416)
        );
        assert_eq!(nor.origin(), (372.0, 56.0));
        assert_eq!(nor.pitches(22.0, 0.0), (22.0, 30.0));
        assert!(nor.style.keep && nor.names_inside && !nor.line.vertical());
        assert_eq!(nor.picture.unwrap().file, "GD\\SYS\\COCKPIT_MES_BG");
        assert_eq!(nor.font.color, [255, 255, 255]);
        let icon = nor.icons[0].unwrap();
        assert_eq!(
            (icon.x, icon.y, icon.on_ms, icon.off_ms),
            (692, 536, 300, 300)
        );
        assert!(nor.icons[1].unwrap().file.ends_with("TR01"));
        let event = ui.frame(3).unwrap();
        assert!(!event.style.keep);
        assert_eq!(event.room(), (92.0, 654.0));
        assert!(ui.frame(2).unwrap().line.vertical());
        assert_eq!(ui.speaker("雨音").color, [255, 195, 255]);
        assert_eq!(ui.speaker("ＭＥＳ").shadow, [60, 60, 60]);
        assert_eq!(ui.names.len(), 93);
    }
}
