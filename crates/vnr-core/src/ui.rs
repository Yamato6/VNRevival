//! Drawing helpers of the universal interface: one look for every game
//! (dark panels with a blue border), in one place.

use crate::gfx::{Canvas, Color, Sprite};
use crate::text::{Font, TextStyle};

/// Size of the interface, in interface pixels. The canvas it is drawn on
/// can be larger (see [`Surface`]).
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;

/// Colours of the interface.
pub mod theme {
    use crate::gfx::Color;

    pub const BACKDROP: Color = Color::rgb(10, 14, 28);
    pub const DIM: Color = Color::rgba(0, 0, 0, 150);
    pub const PANEL: Color = Color::rgba(16, 24, 48, 235);
    pub const BORDER: Color = Color::rgb(70, 130, 220);
    pub const ITEM: Color = Color::rgba(255, 255, 255, 18);
    pub const HOVER: Color = Color::rgba(90, 160, 255, 90);
    pub const ACTIVE: Color = Color::rgba(90, 160, 255, 150);
    pub const TEXT: Color = Color::rgb(235, 240, 250);
    pub const MUTED: Color = Color::rgb(150, 165, 195);
    pub const DISABLED: Color = Color::rgb(90, 100, 125);
    pub const ACCENT: Color = Color::rgb(120, 190, 255);
    pub const ERROR: Color = Color::rgb(255, 140, 140);
}

/// Text sizes.
pub const TITLE_SIZE: f32 = 30.0;
pub const TEXT_SIZE: f32 = 20.0;
pub const SMALL_SIZE: f32 = 16.0;

/// A rectangle in interface pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w as i32 && y < self.y + self.h as i32
    }

    pub fn right(&self) -> i32 {
        self.x + self.w as i32
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h as i32
    }

    /// Shrunk by `d` on every side.
    pub fn inset(&self, d: i32) -> Self {
        Self::new(
            self.x + d,
            self.y + d,
            (self.w as i32 - 2 * d).max(0) as u32,
            (self.h as i32 - 2 * d).max(0) as u32,
        )
    }

    /// A rectangle of size `w × h` centred on the interface.
    pub fn centered(w: u32, h: u32) -> Self {
        Self::new(
            (WIDTH as i32 - w as i32) / 2,
            (HEIGHT as i32 - h as i32) / 2,
            w,
            h,
        )
    }
}

/// A canvas drawn on in logical pixels, whatever its real size: every
/// position and size is scaled (and moved by an origin) as it is drawn,
/// so things come out sharp at the real resolution.
///
/// [`Surface::new`] covers the interface ([`WIDTH`] × [`HEIGHT`]) over
/// the whole canvas; [`Surface::region`] gives a part of it its own
/// logical size (the game's screen inside the interface);
/// [`Surface::unscaled`] draws pixel for pixel.
pub struct Surface<'a> {
    canvas: &'a mut Canvas,
    /// Real position of logical `(0, 0)`.
    ox: f32,
    oy: f32,
    /// Real pixels per logical pixel, across and down (equal but for
    /// rounding of the sizes).
    sx: f32,
    sy: f32,
    /// What was drawn so far, in logical pixels.
    touched: Option<Rect>,
}

impl<'a> Surface<'a> {
    /// The interface over the whole canvas; the scale comes from the
    /// canvas's size.
    pub fn new(canvas: &'a mut Canvas) -> Self {
        let sx = canvas.width() as f32 / WIDTH as f32;
        let sy = canvas.height() as f32 / HEIGHT as f32;
        Self::with(canvas, 0.0, 0.0, sx, sy)
    }

    /// The canvas as it is: one logical pixel per real pixel.
    pub fn unscaled(canvas: &'a mut Canvas) -> Self {
        Self::with(canvas, 0.0, 0.0, 1.0, 1.0)
    }

    fn with(canvas: &'a mut Canvas, ox: f32, oy: f32, sx: f32, sy: f32) -> Self {
        Self {
            canvas,
            ox,
            oy,
            sx,
            sy,
            touched: None,
        }
    }

    /// The part `real` (in real pixels) of the same canvas, drawn on as
    /// `width` × `height` logical pixels.
    pub fn region(&mut self, real: Rect, (width, height): (u32, u32)) -> Surface<'_> {
        let sx = real.w as f32 / width.max(1) as f32;
        let sy = real.h as f32 / height.max(1) as f32;
        Surface::with(self.canvas, real.x as f32, real.y as f32, sx, sy)
    }

    /// Real pixels per logical pixel (down).
    pub fn scale(&self) -> f32 {
        self.sy
    }

    /// What was drawn on this surface so far (fills and text), in real
    /// pixels; `None` if nothing.
    pub fn touched_real(&self) -> Option<Rect> {
        self.touched.map(|r| self.real(r))
    }

    fn touch(&mut self, r: Rect) {
        if r.w == 0 || r.h == 0 {
            return;
        }
        self.touched = Some(match self.touched {
            None => r,
            Some(t) => {
                let (x, y) = (t.x.min(r.x), t.y.min(r.y));
                let (right, bottom) = (t.right().max(r.right()), t.bottom().max(r.bottom()));
                Rect::new(x, y, (right - x) as u32, (bottom - y) as u32)
            }
        });
    }

    /// `(x, y, w, h)` in real pixels. Edges are rounded, not sizes, so
    /// rectangles side by side stay side by side; a rectangle never
    /// shrinks to nothing.
    fn map(&self, x: i32, y: i32, w: u32, h: u32) -> (i32, i32, u32, u32) {
        let edge = |v: i64, o: f32, s: f32| (o + v as f32 * s).round() as i32;
        let side = |from: i32, to: i32, size: u32| {
            if size == 0 {
                0
            } else {
                (to - from).max(1) as u32
            }
        };
        let x0 = edge(i64::from(x), self.ox, self.sx);
        let y0 = edge(i64::from(y), self.oy, self.sy);
        let x1 = edge(i64::from(x) + i64::from(w), self.ox, self.sx);
        let y1 = edge(i64::from(y) + i64::from(h), self.oy, self.sy);
        (x0, y0, side(x0, x1, w), side(y0, y1, h))
    }

    /// `r` in real pixels of the canvas.
    pub fn real(&self, r: Rect) -> Rect {
        let (x, y, w, h) = self.map(r.x, r.y, r.w, r.h);
        Rect::new(x, y, w, h)
    }

    /// Copies `pixels` (RGBA, `r.w` × `r.h`) to `r`, given in real
    /// pixels (see [`Surface::real`]).
    pub fn copy_real(&mut self, r: Rect, pixels: &[u8]) {
        self.canvas.copy_rgba(r.x, r.y, r.w, r.h, pixels);
    }

    /// Fills `r`, given in real pixels, blending by the colour's alpha.
    pub fn fill_real(&mut self, r: Rect, color: Color) {
        self.canvas.fill_rect(r.x, r.y, r.w, r.h, color);
    }

    pub fn clear(&mut self, color: Color) {
        self.canvas.clear(color);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: Color) {
        self.touch(Rect::new(x, y, w, h));
        let (x, y, w, h) = self.map(x, y, w, h);
        self.canvas.fill_rect(x, y, w, h, color);
    }

    pub fn set_alpha(&mut self, x: i32, y: i32, w: u32, h: u32, alpha: u8) {
        let (x, y, w, h) = self.map(x, y, w, h);
        self.canvas.set_alpha(x, y, w, h, alpha);
    }

    pub fn draw_scaled(&mut self, src: &Canvas, x: i32, y: i32, w: u32, h: u32) {
        let (x, y, w, h) = self.map(x, y, w, h);
        self.canvas.draw_scaled(src, x, y, w, h);
    }

    pub fn draw_sprite_scaled(&mut self, sprite: &Sprite, x: i32, y: i32, w: u32, h: u32) {
        let (x, y, w, h) = self.map(x, y, w, h);
        self.canvas.draw_sprite_scaled(sprite, x, y, w, h);
    }

    /// Like [`Self::draw_sprite_scaled`], blended by the sprite's alpha.
    pub fn blend_sprite_scaled(&mut self, sprite: &Sprite, x: i32, y: i32, w: u32, h: u32) {
        self.touch(Rect::new(x, y, w, h));
        let (x, y, w, h) = self.map(x, y, w, h);
        self.canvas.blend_sprite_scaled(sprite, x, y, w, h);
    }

    /// One line of text with its top-left corner at `(x, y)`, rasterised
    /// at its real size. Returns the pen position after it.
    pub fn text(&mut self, font: &mut Font, x: f32, y: f32, text: &str, style: TextStyle) -> f32 {
        let (sx, sy) = (self.sx, self.sy);
        let size = style.size;
        let style = TextStyle {
            size: size * sy,
            ..style
        };
        let step = sy.round().max(1.0) as i32;
        let real_x = self.ox + x * sx;
        let real_y = self.oy + y * sy;
        let end = (font.draw_line_with_step(self.canvas, real_x, real_y, text, style, step)
            - self.ox)
            / sx;
        // The line's box, with room for descenders and the shadow.
        self.touch(Rect::new(
            x.floor() as i32 - 2,
            y.floor() as i32 - 2,
            (end - x).ceil().max(0.0) as u32 + 6,
            (size * 1.5).ceil() as u32 + 4,
        ));
        end
    }
}

/// How an item looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Normal,
    Hover,
    /// Selected (a tab, a choice).
    Active,
    Disabled,
}

impl State {
    pub fn of(hover: bool, enabled: bool) -> Self {
        match (enabled, hover) {
            (false, _) => State::Disabled,
            (true, true) => State::Hover,
            (true, false) => State::Normal,
        }
    }
}

pub fn style(size: f32, color: Color) -> TextStyle {
    TextStyle {
        size,
        color,
        shadow: Some(Color::rgba(0, 0, 0, 160)),
        outline: false,
        bold: false,
    }
}

/// A one-pixel frame inside `r`.
pub fn frame(canvas: &mut Surface, r: Rect, color: Color) {
    canvas.fill_rect(r.x, r.y, r.w, 1, color);
    canvas.fill_rect(r.x, r.bottom() - 1, r.w, 1, color);
    canvas.fill_rect(r.x, r.y, 1, r.h, color);
    canvas.fill_rect(r.right() - 1, r.y, 1, r.h, color);
}

/// A panel with a border.
pub fn panel(canvas: &mut Surface, r: Rect) {
    canvas.fill_rect(r.x, r.y, r.w, r.h, theme::PANEL);
    frame(canvas, r, theme::BORDER);
}

/// Text with its top-left corner at `(x, y)`.
pub fn label(
    canvas: &mut Surface,
    font: &mut Font,
    x: i32,
    y: i32,
    text: &str,
    size: f32,
    color: Color,
) {
    canvas.text(font, x as f32, y as f32, text, style(size, color));
}

/// Text centred in `r`.
pub fn label_centered(
    canvas: &mut Surface,
    font: &mut Font,
    r: Rect,
    text: &str,
    size: f32,
    color: Color,
) {
    let w = font.measure(text, size);
    let x = r.x as f32 + (r.w as f32 - w) / 2.0;
    let y = r.y as f32 + (r.h as f32 - size * 1.2) / 2.0;
    canvas.text(font, x, y, text, style(size, color));
}

/// Text cut with `…` to fit `width`.
pub fn fit(font: &mut Font, text: &str, size: f32, width: f32) -> String {
    if font.measure(text, size) <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let limit = width - font.measure("…", size);
    let mut used = 0.0;
    for c in text.chars() {
        let w = font.measure(c.encode_utf8(&mut [0; 4]), size);
        if used + w > limit {
            break;
        }
        used += w;
        out.push(c);
    }
    out.push('…');
    out
}

/// The background of an item in `state`.
pub fn item(canvas: &mut Surface, r: Rect, state: State) {
    let back = match state {
        State::Normal | State::Disabled => theme::ITEM,
        State::Hover => theme::HOVER,
        State::Active => theme::ACTIVE,
    };
    canvas.fill_rect(r.x, r.y, r.w, r.h, back);
    if matches!(state, State::Hover | State::Active) {
        frame(canvas, r, theme::BORDER);
    }
}

/// A button: an item with its text centred.
pub fn button(canvas: &mut Surface, font: &mut Font, r: Rect, text: &str, state: State) {
    item(canvas, r, state);
    let color = if state == State::Disabled {
        theme::DISABLED
    } else {
        theme::TEXT
    };
    label_centered(canvas, font, r, text, TEXT_SIZE, color);
}

/// A level from 0 to `max` as a row of blocks in `r`.
pub fn level_bar(canvas: &mut Surface, r: Rect, level: u8, max: u8) {
    let n = i32::from(max.max(1));
    let gap = 4;
    let w = ((r.w as i32 - gap * (n - 1)) / n).max(1);
    for i in 0..n {
        let x = r.x + i * (w + gap);
        let color = if i < i32::from(level) {
            theme::ACCENT
        } else {
            theme::ITEM
        };
        canvas.fill_rect(x, r.y, w as u32, r.h, color);
    }
}

/// The level a click at `x` on a bar drawn in `r` asks for.
pub fn level_at(r: Rect, max: u8, x: i32) -> u8 {
    let f = (x - r.x) as f32 / r.w.max(1) as f32;
    ((f * f32::from(max)).ceil().clamp(0.0, f32::from(max))) as u8
}

/// The title of a screen, at the top of `panel`.
pub fn heading(canvas: &mut Surface, font: &mut Font, panel: Rect, text: &str) {
    label(
        canvas,
        font,
        panel.x + 28,
        panel.y + 18,
        text,
        TITLE_SIZE,
        theme::TEXT,
    );
    canvas.fill_rect(panel.x + 24, panel.y + 62, panel.w - 48, 1, theme::BORDER);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rects() {
        let r = Rect::new(10, 20, 30, 40);
        assert!(r.contains((10, 20)));
        assert!(r.contains((39, 59)));
        assert!(!r.contains((40, 20)));
        assert_eq!(r.inset(5), Rect::new(15, 25, 20, 30));
        assert_eq!(Rect::centered(100, 50), Rect::new(590, 335, 100, 50));
    }

    #[test]
    fn surface_scales_without_gaps() {
        // 1.5: odd edges fall between pixels.
        let mut canvas = Canvas::new(1920, 1080);
        let mut surface = Surface::new(&mut canvas);
        assert_eq!(surface.scale(), 1.5);
        surface.fill_rect(0, 0, 11, 4, Color::WHITE);
        surface.fill_rect(11, 0, 11, 4, Color::rgb(255, 0, 0));
        // A one-pixel line stays visible.
        surface.fill_rect(0, 5, 22, 1, Color::rgb(0, 0, 255));
        // Side by side, no gap and no overlap: 11 * 1.5 = 16.5.
        assert_eq!(canvas.pixel(16, 2), Color::WHITE);
        assert_eq!(canvas.pixel(17, 2), Color::rgb(255, 0, 0));
        assert_eq!(canvas.pixel(32, 2), Color::rgb(255, 0, 0));
        assert_eq!(canvas.pixel(33, 2), Color::BLACK);
        assert_eq!(canvas.pixel(0, 8), Color::rgb(0, 0, 255));

        // At scale 1 nothing changes.
        let mut plain = Canvas::new(WIDTH, HEIGHT);
        Surface::new(&mut plain).fill_rect(3, 4, 5, 6, Color::WHITE);
        let mut direct = Canvas::new(WIDTH, HEIGHT);
        direct.fill_rect(3, 4, 5, 6, Color::WHITE);
        assert_eq!(plain, direct);
    }

    #[test]
    fn level_from_click() {
        let r = Rect::new(100, 0, 100, 10);
        assert_eq!(level_at(r, 10, 100), 0);
        assert_eq!(level_at(r, 10, 105), 1);
        assert_eq!(level_at(r, 10, 199), 10);
        assert_eq!(level_at(r, 10, 300), 10);
        assert_eq!(level_at(r, 10, 0), 0);
    }
}
