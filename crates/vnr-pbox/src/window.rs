//! The message windows of build 201, as `pleasure.exe` sets and draws them.
//!
//! * **Styles** (`SetMessageWindowStyle`, `0x4243d0`): each `ShowMessage`
//!   family (`sys 01`, `e8`, `ea`, `ec`–`ef`, `b4`–`b6`) picks one of ten.
//!   [`Geometry::of`] has their rectangles, margins, glyph sizes and line
//!   gaps. Styles 1 and 6 take their height from the glyphs of the style
//!   before them.
//! * **Pictures** (loaded by `0x41c7b0`, drawn by the screen refresh
//!   `0x411b20`): style 0 is `WAKUH` tinted by `MesWin_R/G/B` under `WAKU`
//!   and the button bar `BOT` (`BOTB` while auto mode is on, `BOTA1` and
//!   `BOTA2` under the pointer, `BOT.MSK` as hit map); style 1 is
//!   `qpmw01` tinted black (the quiz); style 2 `TP13` (the greeting);
//!   styles 3, 4 and 5 the speech bubbles `pctwl`, `pctwr` and `pctww`
//!   (the PC tutorial). Styles 6 to 9 draw no window: the after-story
//!   pictures carry their own.
//! * **Text** (`FUN_00425a30`, `FUN_00425560`): the markup and the line
//!   and page breaking are the ones of `OF_ADV3.EXE`, kinsoku tables
//!   included (`0x4669a8`, `0x4669f4`), so they come from
//!   [`vnr_adv3::text`]. The speaker's name, unless the speaker's style is
//!   1, takes the first line in style 0; the text starts one glyph further
//!   in, in the speaker's style (`0x1f` reads as 3), black ＭＳ Ｐゴシック
//!   in the bubbles of styles 3 and 4. A full page waits for a click and
//!   the next starts at the top.
//! * **Click-wait mark** (`FUN_00424e70`): only styles 0 (`CURSOR01`,
//!   `CURSOR02` in auto mode) and 1 (`CURSOR03`, `CURSOR04`), a frame
//!   every 10 turns of 17 ms, in the order 0 1 2 3 2 1 (0 1 2 3 in style 0
//!   in auto mode). Style 1 counts its next steps from 2 (3 in auto mode).
//!
//! VNRevival's text settings change the look through a [`Look`]: at their
//! defaults it is the original's; the text size and line spacing scale
//! the glyphs and the room between lines from there, the window opacity
//! makes the tinted fills lighter or more solid, and high contrast puts an
//! opaque black box under white text.

use std::sync::Arc;

use vnr_adv2::assets::Assets;
use vnr_adv2::character;
use vnr_adv2::ini::{CharStyle, Settings};
use vnr_adv3::text::{self, Frame, Glyph};
use vnr_core::settings::{MAX_LEVEL, Settings as PlayerSettings};
use vnr_core::ui::Surface;
use vnr_core::{Canvas, Color, Font, FontFamily, Outline, Sprite, TextStyle};

use crate::choice::{self, Choice};

/// The screen's height.
const SCREEN_HEIGHT: i32 = 600;
/// The original's turn of its wait loops.
pub const TURN_MS: u64 = 17;
/// The mark moves on every so many turns.
const MARK_TURNS: u64 = 10;
/// The frames of the mark, in turn.
const MARK_ORDER: [usize; 6] = [0, 1, 2, 3, 2, 1];
/// Frames of each mark animation.
const MARK_FRAMES: usize = 4;
/// Where style 1 draws its mark frames (`0x2f4`, `0x234`).
const STYLE1_MARK: (i32, i32) = (0x2f4, 0x234);
/// The style of the speaker's name.
const NAME_STYLE: usize = 0;
/// `BOT.MSK` values of the window's buttons.
const HIDE_CODE: u8 = 0xfd;
const AUTO_CODE: u8 = 0xfe;

/// Where a style puts the window and its text, in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Room kept free at the left (the name's left edge), right, top and
    /// bottom.
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
    /// Glyph size and room between lines.
    pub size: i32,
    pub gap: i32,
}

impl Geometry {
    /// Style `style` (`0x4243d0`), after a style whose glyphs were
    /// `previous` (size, gap).
    pub fn of(style: u8, previous: (i32, i32)) -> Self {
        let (size, gap) = previous;
        let band = |height: i32, top: i32, bottom: i32| Self {
            x: 0,
            y: SCREEN_HEIGHT - height,
            width: 800,
            height,
            left: 0x38,
            right: 0x54,
            top,
            bottom,
            size: 0x1c,
            gap: 4,
        };
        let boxed = |(x, y, width, height): (i32, i32, i32, i32), size: i32, gap: i32| Self {
            x,
            y,
            width,
            height,
            left: 8,
            right: 8,
            top: 8,
            bottom: 8,
            size,
            gap,
        };
        match style {
            1 => band((gap + size) * 4 + 0x18, 0x14, 4),
            2 => boxed((0xf4, 0x188, 0x138, 199), 0x14, 6),
            3..=5 => boxed((0xde, 0x17d, 0x154, 0xa2), 0x14, 7),
            6 => band((gap + size) * 4 + 10, 5, 5),
            _ => band(0xa0, 0x10, 0x10),
        }
    }

    /// The glyphs of style 0, which the game starts with.
    pub const START: (i32, i32) = (0x1c, 4);

    pub fn rect(&self) -> (i32, i32, u32, u32) {
        (self.x, self.y, self.width as u32, self.height as u32)
    }
}

/// How VNRevival's settings show the text and the window. The defaults
/// give the original's look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Glyphs at this many times their original size.
    pub scale: f32,
    /// Line spacing step and its default.
    spacing: (u8, u8),
    text_size: u8,
    pub outline: Outline,
    pub high_contrast: bool,
    /// Window opacity level (0 to [`MAX_LEVEL`]).
    pub window: u8,
}

impl Look {
    pub fn new(player: &PlayerSettings) -> Self {
        let default = PlayerSettings::default();
        Self {
            scale: player.text_px() / default.text_px(),
            spacing: (player.line_spacing, default.line_spacing),
            text_size: player.text_size,
            outline: player.outline,
            high_contrast: player.high_contrast,
            window: player.window.min(MAX_LEVEL),
        }
    }

    /// A glyph of `size` pixels in the original, here.
    pub fn size(&self, size: i32) -> i32 {
        if self.scale == 1.0 {
            size
        } else {
            (size as f32 * self.scale).round() as i32
        }
    }

    /// The room between lines of `geometry`: its own at the default line
    /// spacing, plus what VNRevival's spacing adds to a line (or takes).
    pub fn gap(&self, geometry: &Geometry) -> i32 {
        let size = self.size(geometry.size) as f32;
        let at = |spacing: u8| {
            PlayerSettings {
                line_spacing: spacing,
                text_size: self.text_size,
                ..PlayerSettings::default()
            }
            .line_height(size)
        };
        let more = at(self.spacing.0) - at(self.spacing.1);
        (geometry.gap + more as i32).max(0)
    }

    /// The alpha of a fill pixel of alpha `a`: as the picture has it at
    /// the default opacity, fading to nothing below it and to opaque
    /// above it.
    fn fill_alpha(&self, a: u8) -> u8 {
        let default = PlayerSettings::default().window.clamp(1, MAX_LEVEL - 1);
        let (a, level) = (u32::from(a), u32::from(self.window));
        let (default, max) = (u32::from(default), u32::from(MAX_LEVEL));
        let alpha = if level <= default {
            a * level / default
        } else {
            a + (255 - a) * (level - default) / (max - default)
        };
        alpha.min(255) as u8
    }

    /// The text style of a glyph in `style`.
    pub fn text_style(&self, size: i32, style: &CharStyle) -> TextStyle {
        let contrast = self.high_contrast;
        TextStyle {
            size: size as f32,
            color: if contrast { Color::WHITE } else { style.color },
            shadow: match self.outline {
                _ if contrast => Some(Color::BLACK),
                Outline::Off => None,
                Outline::Shadow => style.shadow.then_some(Color::BLACK),
                Outline::Outline => Some(Color::BLACK),
            },
            outline: self.outline == Outline::Outline,
            shadow_offset: (1, 1),
            bold: style.bold,
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Self::new(&PlayerSettings::default())
    }
}

/// The font of `family`: ＭＳ Ｐ明朝 when there is one, else the main font.
pub fn font_for<'a>(
    font: &'a mut Font,
    mincho: &'a mut Option<Font>,
    family: FontFamily,
) -> &'a mut Font {
    match mincho {
        Some(m) if family == FontFamily::Mincho => m,
        _ => font,
    }
}

/// The style the text of a message is drawn in: the speaker's (`0x1f`
/// reads as 3), black ＭＳ Ｐゴシック without shadow in the bubbles of
/// window styles 3 and 4 (font slot `0x32`).
pub fn text_style(settings: &Settings, window: u8, speaker: usize) -> CharStyle {
    if matches!(window, 3 | 4) {
        return CharStyle {
            family: FontFamily::Gothic,
            bold: false,
            shadow: false,
            color: Color::BLACK,
        };
    }
    settings.char_style(if speaker == 0x1f { 3 } else { speaker })
}

/// One glyph placed on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub x: i32,
    pub y: i32,
    pub size: i32,
    pub style: CharStyle,
}

/// Where a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The pause before the text (frames left).
    Pause(u64),
    /// Glyphs appearing.
    Typing,
    /// The page is all shown and waits.
    Waiting,
}

/// A message in its window.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// The text with its markup, the name, the speaker's style and the
    /// window style.
    pub text: String,
    pub speaker: Option<String>,
    /// The text and the name come from a translation: they have no
    /// markup ([`text::parse_plain`]).
    pub translated: bool,
    pub speaker_translated: bool,
    pub speaker_style: usize,
    pub window: u8,
    pub geometry: Geometry,
    name: Vec<Cell>,
    pages: Vec<Vec<Cell>>,
    pub page: usize,
    pub shown: usize,
    pub state: State,
    /// The look it was laid out for.
    look: Option<Look>,
}

impl Message {
    pub fn new(
        (text, translated): (String, bool),
        (speaker, speaker_translated): (Option<String>, bool),
        speaker_style: usize,
        window: u8,
        geometry: Geometry,
        pause: u64,
    ) -> Self {
        Self {
            text,
            speaker,
            translated,
            speaker_translated,
            speaker_style,
            window,
            geometry,
            name: Vec::new(),
            pages: Vec::new(),
            page: 0,
            shown: 0,
            state: if pause > 0 {
                State::Pause(pause)
            } else {
                State::Typing
            },
            look: None,
        }
    }

    /// Lays the text out for `look`, unless it already is; a page shown
    /// whole stays whole.
    pub fn lay_out(
        &mut self,
        settings: &Settings,
        look: &Look,
        font: &mut Font,
        mincho: &mut Option<Font>,
    ) {
        if self.look.as_ref() == Some(look) {
            return;
        }
        let whole = !self.pages.is_empty() && self.shown >= self.page_len();
        let g = &self.geometry;
        let size = look.size(g.size);
        let frame = Frame {
            left: g.left,
            top: g.top,
            page_top: g.top,
            right_room: g.right,
            bottom_room: g.bottom,
            gap: look.gap(g),
            width: g.width,
            height: g.height,
        };
        let mut top = frame.top;
        self.name.clear();
        if let Some(name) = self.speaker.as_ref().filter(|_| self.speaker_style != 1) {
            let style = settings.char_style(NAME_STYLE);
            let name = (name.as_str(), self.speaker_translated);
            let (pages, end) = cells(name, &style, frame, size, g, font, mincho);
            self.name = pages.into_iter().next().unwrap_or_default();
            top = end;
        }
        let style = text_style(settings, self.window, self.speaker_style);
        let frame = Frame {
            left: g.left + size,
            top,
            ..frame
        };
        let text = (self.text.as_str(), self.translated);
        let (pages, _) = cells(text, &style, frame, size, g, font, mincho);
        self.pages = pages;
        self.look = Some(*look);
        self.page = self.page.min(self.pages.len().saturating_sub(1));
        let total = self.page_len();
        self.shown = if whole { total } else { self.shown.min(total) };
    }

    /// The name's glyphs (on the first page) and the page's.
    pub fn cells(&self) -> Vec<Cell> {
        let name = if self.page == 0 { &self.name[..] } else { &[] };
        let page = self.pages.get(self.page).map_or(&[][..], |p| &p[..]);
        name.iter().chain(page).cloned().collect()
    }

    /// Glyphs on the page shown.
    pub fn page_len(&self) -> usize {
        self.pages.get(self.page).map_or(0, Vec::len)
    }

    pub fn last_page(&self) -> bool {
        self.page + 1 >= self.pages.len()
    }

    /// The whole message is shown and waits for the click that ends it.
    pub fn at_end(&self) -> bool {
        self.state == State::Waiting && self.last_page()
    }

    /// Moves to the next page.
    pub fn next_page(&mut self) {
        self.page += 1;
        self.shown = 0;
        self.state = State::Typing;
    }

    /// Draws the name (first page only) and the glyphs shown.
    pub fn draw_text(
        &self,
        surface: &mut Surface,
        look: &Look,
        font: &mut Font,
        mincho: &mut Option<Font>,
    ) {
        let name = if self.page == 0 { &self.name[..] } else { &[] };
        let page = self
            .pages
            .get(self.page)
            .map_or(&[][..], |p| &p[..self.shown.min(p.len())]);
        let mut buf = [0u8; 4];
        for cell in name.iter().chain(page) {
            let font = font_for(font, mincho, cell.style.family);
            let s = cell.ch.encode_utf8(&mut buf);
            let style = look.text_style(cell.size, &cell.style);
            surface.text(font, cell.x as f32, cell.y as f32, s, style);
        }
    }
}

/// Splits a text into glyphs: with its markup, or as a translation gives
/// it (`translated`), every character drawn and words kept whole
/// ([`text::layout_words`] lays those out).
fn glyphs(text: &str, translated: bool, size: i32) -> Vec<Glyph> {
    if translated {
        text::parse_plain(text, size, 0)
    } else {
        text::parse(text, size, 0)
    }
}

/// Lays `text` out in `frame` (window pixels) at glyph size `size`, as
/// screen cells, page by page, with the top of the line after the last;
/// a `translated` text has no markup.
pub(crate) fn cells(
    (text, translated): (&str, bool),
    style: &CharStyle,
    frame: Frame,
    size: i32,
    g: &Geometry,
    font: &mut Font,
    mincho: &mut Option<Font>,
) -> (Vec<Vec<Cell>>, i32) {
    let glyphs = glyphs(text, translated, size);
    let font = font_for(font, mincho, style.family);
    let mut buf = [0u8; 4];
    let sizes: Vec<(i32, i32)> = glyphs
        .iter()
        .map(|g| {
            let w = font.measure(g.ch.encode_utf8(&mut buf), g.size as f32);
            (w.round() as i32, g.size)
        })
        .collect();
    let layout = if translated {
        text::layout_words(&glyphs, frame, &sizes)
    } else {
        text::layout(&glyphs, frame, &sizes)
    };
    let pages = (layout.pages.iter())
        .map(|page| {
            (page.iter())
                .filter(|p| !glyphs[p.index].newline)
                .map(|p| Cell {
                    ch: glyphs[p.index].ch,
                    x: g.x + p.x,
                    y: g.y + p.y,
                    size: glyphs[p.index].size,
                    style: *style,
                })
                .collect()
        })
        .collect();
    (pages, layout.end)
}

/// The text of a message without its markup (for the history); a
/// `translated` one has none, only its line breaks.
pub fn plain(text: &str, translated: bool) -> String {
    glyphs(text, translated, 0).iter().map(|g| g.ch).collect()
}

/// A picture cut to its visible part, with its place on the screen.
#[derive(Clone)]
pub(crate) struct Piece {
    pub(crate) sprite: Arc<Sprite>,
    pub(crate) x: i32,
    pub(crate) y: i32,
}

impl Piece {
    /// The visible part of a full-screen picture, moved by `(dx, dy)`
    /// (`None` if it is empty).
    pub(crate) fn cut(picture: &Sprite, (dx, dy): (i32, i32)) -> Option<Self> {
        let width = picture.width as usize;
        let mut bounds: Option<(usize, usize, usize, usize)> = None;
        for (i, pixel) in picture.pixels.chunks_exact(4).enumerate() {
            if pixel[3] != 0 {
                let (x, y) = (i % width, i / width);
                bounds = Some(match bounds {
                    None => (x, y, x, y),
                    Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
                });
            }
        }
        let (left, top, right, bottom) = bounds?;
        let mut pixels = Vec::with_capacity((right - left + 1) * (bottom - top + 1) * 4);
        for y in top..=bottom {
            pixels.extend_from_slice(
                &picture.pixels[(y * width + left) * 4..(y * width + right + 1) * 4],
            );
        }
        Some(Self {
            sprite: Arc::new(Sprite {
                width: (right - left + 1) as u32,
                height: (bottom - top + 1) as u32,
                pixels,
            }),
            x: left as i32 + dx,
            y: top as i32 + dy,
        })
    }

    pub(crate) fn load(assets: &mut Assets, name: &str, tint: Option<[i32; 3]>) -> Option<Self> {
        let picture = assets.picture(name, &["char"])?;
        match tint {
            Some(tint) => Self::cut(&character::tinted(&picture, tint), (0, 0)),
            None => Self::cut(&picture, (0, 0)),
        }
    }

    pub(crate) fn draw(&self, surface: &mut Surface) {
        self.draw_moved(surface, 0, 0);
    }

    /// Draws it on the game's 800×600 picture.
    pub(crate) fn draw_on(&self, canvas: &mut Canvas) {
        canvas.draw(&self.sprite, self.x, self.y, 255);
    }

    pub(crate) fn draw_moved(&self, surface: &mut Surface, dx: i32, dy: i32) {
        let s = &self.sprite;
        surface.blend_sprite_scaled(s, self.x + dx, self.y + dy, s.width, s.height);
    }

    /// The same with each alpha changed by `alpha`.
    fn with_alpha(&self, alpha: impl Fn(u8) -> u8) -> Self {
        let mut pixels = self.sprite.pixels.clone();
        for px in pixels.chunks_exact_mut(4) {
            px[3] = alpha(px[3]);
        }
        Self {
            sprite: Arc::new(Sprite {
                width: self.sprite.width,
                height: self.sprite.height,
                pixels,
            }),
            ..*self
        }
    }
}

/// A tinted fill (`WAKUH`, `qpmw01`), as the original has it and with the
/// player's opacity.
struct Fill {
    original: Piece,
    shown: Piece,
}

impl Fill {
    fn new(piece: Piece) -> Self {
        Self {
            shown: piece.clone(),
            original: piece,
        }
    }
}

/// The window's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// `BOTA1`: hides the window (command `0xdaf`).
    Hide,
    /// `BOTA2`: auto mode (command `0xdad`).
    Auto,
}

/// The pictures of the windows.
pub struct Skin {
    /// Style 0 and 1's tinted fills.
    fills: [Option<Fill>; 2],
    frame: Option<Piece>,
    bar: Option<Piece>,
    /// `BOTA1`, `BOTA2`.
    hover: [Option<Piece>; 2],
    auto_on: Option<Piece>,
    /// `BOT.MSK`: width, height and values, its rows bottom up
    /// (`FUN_00423810` reads row 599 − y).
    mask: Option<(u32, u32, Vec<u8>)>,
    /// Styles 2 to 5.
    art: [Option<Piece>; 4],
    /// Style 0's marks (`CURSOR01`, `CURSOR02`), style 1's (`CURSOR03`,
    /// `CURSOR04`).
    marks: [[Vec<Piece>; 2]; 2],
    /// The choices' pictures ([`crate::choice`]): `SEL`; `SELH` black, in
    /// the window's colour and green; `qpms01` black and blue.
    choice_frame: Option<Piece>,
    choice_fills: [Option<Fill>; 3],
    choice_tiles: [Option<Fill>; 2],
    /// The window's colour, under the slot lit under high contrast.
    window: Color,
    look: Option<Look>,
}

impl Skin {
    pub fn load(assets: &mut Assets, settings: &Settings) -> Self {
        let window = settings.message_window();
        let tint = [window.r, window.g, window.b].map(i32::from);
        let mut piece = |name: &str| Piece::load(assets, name, None);
        let frame = piece("WAKU");
        let bar = piece("BOT");
        let hover = [piece("BOTA1"), piece("BOTA2")];
        let auto_on = piece("BOTB");
        let art = ["TP13", "pctwl", "pctwr", "pctww"].map(&mut piece);
        let mut marks = |names: [&str; 2], at: (i32, i32)| {
            names.map(|name| {
                (assets
                    .screen_frames(name, MARK_FRAMES)
                    .unwrap_or_default()
                    .iter())
                .filter_map(|f| Piece::cut(f, at))
                .collect::<Vec<_>>()
            })
        };
        let marks = [
            marks(["CURSOR01", "CURSOR02"], (0, 0)),
            marks(["CURSOR03", "CURSOR04"], STYLE1_MARK),
        ];
        let fills = [
            Piece::load(assets, "WAKUH", Some(tint)).map(Fill::new),
            Piece::load(assets, "qpmw01", Some([0, 0, 0])).map(Fill::new),
        ];
        let mask = assets.gray("BOT.MSK");
        let mut tinted =
            |name: &str, tint: [i32; 3]| Piece::load(assets, name, Some(tint)).map(Fill::new);
        let choice_fills = [[0, 0, 0], tint, [0, 150, 0]].map(|t| tinted("SELH", t));
        let choice_tiles = [[0, 0, 0], [0, 0, 150]].map(|t| tinted("qpms01", t));
        let choice_frame = Piece::load(assets, "SEL", None);
        Self {
            fills,
            frame,
            bar,
            hover,
            auto_on,
            mask,
            art,
            marks,
            choice_frame,
            choice_fills,
            choice_tiles,
            window,
            look: None,
        }
    }

    /// Makes the fills as `look` asks.
    fn set_look(&mut self, look: &Look) {
        if self.look.as_ref() == Some(look) {
            return;
        }
        let fills = (self.fills.iter_mut())
            .chain(&mut self.choice_fills)
            .chain(&mut self.choice_tiles);
        for fill in fills.flatten() {
            fill.shown = fill.original.with_alpha(|a| look.fill_alpha(a));
        }
        self.look = Some(*look);
    }

    /// Draws window style `style`: its pictures, with the hovered button
    /// lit and `BOTB` in auto mode; a black box under high contrast.
    pub fn draw(
        &mut self,
        surface: &mut Surface,
        geometry: &Geometry,
        style: u8,
        look: &Look,
        auto: bool,
        hover: Option<Button>,
    ) {
        self.set_look(look);
        if look.high_contrast {
            let (x, y, w, h) = geometry.rect();
            surface.fill_rect(x, y, w, h, Color::BLACK);
        }
        match style {
            0 => {
                if !look.high_contrast {
                    self.fills[0].iter().for_each(|f| f.shown.draw(surface));
                    self.frame.iter().for_each(|p| p.draw(surface));
                }
                self.bar.iter().for_each(|p| p.draw(surface));
                if auto {
                    self.auto_on.iter().for_each(|p| p.draw(surface));
                }
                let lit = match hover {
                    Some(Button::Hide) => &self.hover[0],
                    Some(Button::Auto) => &self.hover[1],
                    None => &None,
                };
                lit.iter().for_each(|p| p.draw(surface));
            }
            1 if !look.high_contrast => self.fills[1].iter().for_each(|f| f.shown.draw(surface)),
            2..=5 if !look.high_contrast => {
                self.art[usize::from(style) - 2]
                    .iter()
                    .for_each(|p| p.draw(surface));
            }
            _ => {}
        }
    }

    /// Draws the slots of `choice`: under high contrast, black boxes and
    /// the lit one in the window's colour.
    pub fn draw_choice(&mut self, surface: &mut Surface, choice: &Choice, look: &Look) {
        self.set_look(look);
        for i in 0..choice.options.len() {
            let (x, y, w, h) = choice.slot(i);
            let lit = choice.hover == Some(i);
            if look.high_contrast {
                let color = if lit { self.window } else { Color::BLACK };
                surface.fill_rect(x, y, w as u32, h as u32, color);
                continue;
            }
            if choice.style == 0 {
                let fill = match (lit, choice.shows_chosen(i)) {
                    (false, _) => 0,
                    (true, false) => 1,
                    (true, true) => 2,
                };
                let dy = y - choice::ART_TOP;
                if let Some(fill) = &self.choice_fills[fill] {
                    fill.shown.draw_moved(surface, 0, dy);
                }
                if let Some(frame) = &self.choice_frame {
                    frame.draw_moved(surface, 0, dy);
                }
            } else if let Some(tile) = &self.choice_tiles[usize::from(lit)] {
                for k in 0..w / choice::TILE {
                    tile.shown
                        .draw_moved(surface, x + k * choice::TILE, y + choice::TILE_TOP);
                }
            }
        }
    }

    /// The button of style 0's bar at `(x, y)`, from `BOT.MSK`.
    pub fn button_at(&self, x: i32, y: i32) -> Option<Button> {
        let (width, height, values) = self.mask.as_ref()?;
        if x < 0 || y < 0 || x >= *width as i32 || y >= *height as i32 {
            return None;
        }
        let row = (*height as i32 - 1 - y) as usize;
        match *values.get(row * *width as usize + x as usize)? {
            HIDE_CODE => Some(Button::Hide),
            AUTO_CODE => Some(Button::Auto),
            _ => None,
        }
    }

    /// Draws the click-wait mark of window style `style`, `ms`
    /// milliseconds into the wait.
    pub fn draw_mark(&self, surface: &mut Surface, style: u8, auto: bool, ms: u64) {
        let Some(index) = mark_frame(style, auto, ms / TURN_MS) else {
            return;
        };
        let frames = &self.marks[usize::from(style)][usize::from(auto)];
        if let Some(frame) = frames.get(index) {
            frame.draw(surface);
        }
    }
}

/// The mark frame of window style `style` after `turns` turns of the
/// wait, if one is shown (`FUN_00424e70`).
pub fn mark_frame(style: u8, auto: bool, turns: u64) -> Option<usize> {
    let (first, then) = match style {
        0 => (MARK_TURNS, MARK_TURNS),
        // The counter restarts from 2 (3 in auto mode).
        1 => (MARK_TURNS, MARK_TURNS - 2 - u64::from(auto)),
        _ => return None,
    };
    let steps = if turns < first {
        return None;
    } else {
        1 + (turns - first) / then
    };
    let n = (steps - 1) as usize;
    Some(if style == 0 && auto {
        n % MARK_FRAMES
    } else {
        MARK_ORDER[n % MARK_ORDER.len()]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_take_the_original_rectangles() {
        let start = Geometry::START;
        let zero = Geometry::of(0, start);
        assert_eq!(zero.rect(), (0, 440, 800, 160));
        assert_eq!(
            (zero.left, zero.right, zero.top, zero.bottom),
            (56, 84, 16, 16)
        );
        // The quiz: four lines of the glyphs before it.
        assert_eq!(Geometry::of(1, start).rect(), (0, 448, 800, 152));
        assert_eq!(Geometry::of(1, (0x14, 6)).rect(), (0, 472, 800, 128));
        assert_eq!(Geometry::of(2, start).rect(), (244, 392, 312, 199));
        assert_eq!(Geometry::of(4, start).rect(), (222, 381, 340, 162));
        assert_eq!(Geometry::of(6, start).rect(), (0, 462, 800, 138));
        assert_eq!(Geometry::of(9, start), zero);
    }

    #[test]
    fn the_default_settings_give_the_original_look() {
        let look = Look::default();
        let g = Geometry::of(2, Geometry::START);
        assert_eq!((look.size(g.size), look.gap(&g)), (20, 6));
        assert_eq!(look.fill_alpha(128), 128);
        let big = Look::new(&PlayerSettings {
            text_size: 4,
            line_spacing: 4,
            ..PlayerSettings::default()
        });
        assert!(big.size(28) > 28 && big.gap(&Geometry::of(0, Geometry::START)) > 4);
    }

    #[test]
    fn the_mark_turns_as_the_original() {
        let frames = |style, auto| -> Vec<Option<usize>> {
            (0..80)
                .step_by(1)
                .map(|t| mark_frame(style, auto, t))
                .collect()
        };
        let zero = frames(0, false);
        assert_eq!(zero[9], None);
        let steps: Vec<_> = (10..80).step_by(10).map(|t| zero[t].unwrap()).collect();
        assert_eq!(steps, [0, 1, 2, 3, 2, 1, 0]);
        let auto: Vec<_> = (10..60)
            .step_by(10)
            .map(|t| mark_frame(0, true, t).unwrap())
            .collect();
        assert_eq!(auto, [0, 1, 2, 3, 0]);
        // Style 1: then every 8 turns (7 in auto mode).
        assert_eq!(mark_frame(1, false, 17), Some(0));
        assert_eq!(mark_frame(1, false, 18), Some(1));
        assert_eq!(mark_frame(1, true, 17), Some(1));
        assert_eq!(mark_frame(4, false, 40), None);
    }

    #[test]
    fn long_text_is_paged_after_the_name() {
        let Ok(mut font) = vnr_core::FontChoice::default().load(FontFamily::Gothic) else {
            eprintln!("no font, skipping");
            return;
        };
        let settings = Settings::load(None);
        let g = Geometry::of(0, Geometry::START);
        let mut m = Message::new(
            ("あ".repeat(100), false),
            (Some("【奨】".into()), false),
            0,
            0,
            g,
            0,
        );
        m.lay_out(&settings, &Look::default(), &mut font, &mut None);
        assert!(m.pages.len() >= 2, "{} pages", m.pages.len());
        let cells = m.cells();
        // The name at the left margin, the text one glyph further in on
        // the next line.
        assert_eq!((cells[0].ch, cells[0].x, cells[0].y), ('【', 56, 440 + 16));
        let text = &m.pages[0][0];
        assert_eq!((text.x, text.y), (56 + 28, 440 + 16 + 28 + 4));
        // Four lines a page, the name's included.
        let rows: std::collections::BTreeSet<i32> = cells.iter().map(|c| c.y).collect();
        assert_eq!(rows.len(), 4);
        // The next page starts at the top, without the name.
        m.state = State::Waiting;
        m.next_page();
        assert_eq!(m.cells()[0].y, 440 + 16);
        // Speakers of style 1 have no name line.
        let mut m = Message::new(
            ("あ".into(), false),
            (Some("【奨】".into()), false),
            1,
            0,
            g,
            0,
        );
        m.lay_out(&settings, &Look::default(), &mut font, &mut None);
        assert_eq!(m.cells().len(), 1);
    }

    #[test]
    fn the_history_drops_the_markup() {
        assert_eq!(
            plain("<星:ほし>のワルオブラザーズ", false),
            "星のワルオブラザーズ"
        );
        assert_eq!(
            plain("『あ』ならＡx0,26のキー", false),
            "『あ』ならＡのキー"
        );
        assert_eq!(plain("あい\\nう", false), "あい\nう");
        assert_eq!(plain("<Sí>, x0\\ny", true), "<Sí>, x0\ny");
    }
}
