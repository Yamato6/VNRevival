//! Drawing helpers of the universal interface: one look for every game,
//! in one place. The look comes from the project's seal (蘇 in vermilion
//! on paper): dark ink panels with a double rule like the seal's, cream
//! text, and vermilion for focus and values, marked with the ▶ of a
//! visual novel's "click to go on" cursor.

use crate::gfx::{Canvas, Color, Sprite};
use crate::text::{Font, TextStyle};

/// Size of the interface, in interface pixels. The canvas it is drawn on
/// can be larger (see [`Surface`]).
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;

/// Colours of the interface.
pub mod theme {
    use crate::gfx::Color;

    /// Ink: the background, darker at the bottom.
    pub const BACKDROP: Color = Color::rgb(17, 19, 28);
    pub const BACKDROP_TOP: Color = Color::rgb(28, 31, 45);
    /// Over what is under a menu.
    pub const DIM: Color = Color::rgba(0, 0, 0, 150);
    pub const SHADOW: Color = Color::rgba(0, 0, 0, 40);
    pub const PANEL: Color = Color::rgb(24, 27, 40);
    /// Rules and separators: paper, see-through.
    pub const BORDER: Color = Color::rgba(243, 235, 221, 48);
    /// An item at rest, and with the focus.
    pub const ITEM: Color = Color::rgba(255, 248, 235, 12);
    pub const HOVER: Color = Color::rgba(255, 248, 235, 26);
    /// A chosen tab or choice: the seal's vermilion.
    pub const ACTIVE: Color = Color::rgba(205, 64, 44, 225);
    /// Paper.
    pub const TEXT: Color = Color::rgb(243, 235, 221);
    pub const MUTED: Color = Color::rgb(167, 159, 148);
    pub const DISABLED: Color = Color::rgb(94, 90, 87);
    /// Vermilion: focus, values, levels.
    pub const ACCENT: Color = Color::rgb(232, 92, 66);
    pub const ERROR: Color = Color::rgb(255, 150, 130);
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

    /// Fills `r` with its corners rounded by `radius` logical pixels.
    /// The corners are worked out at the real size, their edge pixels
    /// blended by how much of them the curve covers.
    pub fn fill_round(&mut self, r: Rect, radius: f32, color: Color) {
        self.fill_round_except(r, radius, color, None);
    }

    /// `radius` of a rounded `r` in real pixels, with `r` in real pixels.
    fn real_radius(&self, radius: f32, w: u32, h: u32) -> u32 {
        (radius * self.sy).round().clamp(0.0, (w.min(h) / 2) as f32) as u32
    }

    /// The band of [`Self::fill_round`]`(r, radius, ..)` that is filled
    /// edge to edge, in real pixels: an opaque colour there hides all
    /// that was under it.
    fn round_core(&self, r: Rect, radius: f32) -> Rect {
        let (x, y, w, h) = self.map(r.x, r.y, r.w, r.h);
        let rad = self.real_radius(radius, w, h);
        Rect::new(x, y + rad as i32, w, h.saturating_sub(2 * rad))
    }

    /// Fills `(x, y, w, h)`, in real pixels, but for what is in `hole`.
    fn fill_except(&mut self, x: i32, y: i32, w: u32, h: u32, color: Color, hole: Option<Rect>) {
        let (right, bottom) = (x + w as i32, y + h as i32);
        let cut = hole.and_then(|o| {
            let (x0, y0) = (o.x.max(x), o.y.max(y));
            let (x1, y1) = (o.right().min(right), o.bottom().min(bottom));
            (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
        });
        let Some((x0, y0, x1, y1)) = cut else {
            self.canvas.fill_rect(x, y, w, h, color);
            return;
        };
        let span = |a: i32, b: i32| (b - a) as u32;
        self.canvas.fill_rect(x, y, w, span(y, y0), color);
        self.canvas.fill_rect(x, y1, w, span(y1, bottom), color);
        self.canvas
            .fill_rect(x, y0, span(x, x0), span(y0, y1), color);
        self.canvas
            .fill_rect(x1, y0, span(x1, right), span(y0, y1), color);
    }

    /// [`Self::fill_round`] but for what is in `hole` (real pixels): a
    /// part that something opaque covers next.
    fn fill_round_except(&mut self, r: Rect, radius: f32, color: Color, hole: Option<Rect>) {
        self.touch(r);
        let (x, y, w, h) = self.map(r.x, r.y, r.w, r.h);
        let rad = self.real_radius(radius, w, h);
        if rad == 0 {
            self.fill_except(x, y, w, h, color, hole);
            return;
        }
        // The middle band, then the rows of the corners.
        self.fill_except(x, y + rad as i32, w, h - 2 * rad, color, hole);
        let rf = rad as f32;
        for j in 0..rad {
            // Distance down from the corners' centre to this row's middle.
            let dy = rf - (j as f32 + 0.5);
            let rows = [y + j as i32, y + (h - 1 - j) as i32];
            // Pixels left of the straight part, from the edge in.
            let mut solid = 0;
            for i in 0..rad {
                let dx = rf - (i as f32 + 0.5);
                let cover = (rf - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
                if cover >= 1.0 {
                    solid = rad - i;
                    break;
                }
                if cover <= 0.0 {
                    continue;
                }
                let c = color.with_opacity((cover * 255.0).round() as u8);
                for &row in &rows {
                    self.canvas.fill_rect(x + i as i32, row, 1, 1, c);
                    self.canvas.fill_rect(x + (w - 1 - i) as i32, row, 1, 1, c);
                }
            }
            let inner = w - 2 * (rad - solid);
            for &row in &rows {
                self.fill_except(x + (rad - solid) as i32, row, inner, 1, color, hole);
            }
        }
    }

    /// Fills `r` with colours going from `top` to `bottom`, row by real
    /// row.
    pub fn gradient(&mut self, r: Rect, top: Color, bottom: Color) {
        self.touch(r);
        let (x, y, w, h) = self.map(r.x, r.y, r.w, r.h);
        let mix =
            |a: u8, b: u8, t: f32| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        for j in 0..h {
            let t = j as f32 / (h.max(2) - 1) as f32;
            let c = Color::rgba(
                mix(top.r, bottom.r, t),
                mix(top.g, bottom.g, t),
                mix(top.b, bottom.b, t),
                mix(top.a, bottom.a, t),
            );
            self.canvas.fill_rect(x, y + j as i32, w, 1, c);
        }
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

    /// One column of text, top to bottom, in a cell `style.size` wide with
    /// its top-left corner at `(x, y)`. Returns the pen position under it.
    pub fn text_column(
        &mut self,
        font: &mut Font,
        x: f32,
        y: f32,
        text: &str,
        style: TextStyle,
    ) -> f32 {
        let (sx, sy) = (self.sx, self.sy);
        let size = style.size;
        let style = TextStyle {
            size: size * sx,
            ..style
        };
        let step = sx.round().max(1.0) as i32;
        let real_x = self.ox + x * sx;
        let real_y = self.oy + y * sy;
        let end = (font.draw_column_with_step(self.canvas, real_x, real_y, text, style, step)
            - self.oy)
            / sy;
        // The column's box, with room for turned glyphs and the shadow.
        self.touch(Rect::new(
            x.floor() as i32 - 4,
            y.floor() as i32 - 2,
            (size * 1.5).ceil() as u32 + 6,
            (end - y).ceil().max(0.0) as u32 + 6,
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
        shadow_offset: (1, 1),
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

/// A dashed one-pixel frame inside `r`: an empty place.
pub fn dashed(canvas: &mut Surface, r: Rect, color: Color) {
    let (dash, gap) = (8, 6);
    let mut x = r.x + ITEM_RADIUS as i32;
    while x < r.right() - ITEM_RADIUS as i32 {
        let w = dash.min(r.right() - ITEM_RADIUS as i32 - x) as u32;
        canvas.fill_rect(x, r.y, w, 1, color);
        canvas.fill_rect(x, r.bottom() - 1, w, 1, color);
        x += dash + gap;
    }
    let mut y = r.y + ITEM_RADIUS as i32;
    while y < r.bottom() - ITEM_RADIUS as i32 {
        let h = dash.min(r.bottom() - ITEM_RADIUS as i32 - y) as u32;
        canvas.fill_rect(r.x, y, 1, h, color);
        canvas.fill_rect(r.right() - 1, y, 1, h, color);
        y += dash + gap;
    }
}

/// Corner radius of panels, and of items in them.
pub const PANEL_RADIUS: f32 = 12.0;
pub const ITEM_RADIUS: f32 = 6.0;

/// The background of the interface: ink, lighter at the top.
pub fn backdrop(canvas: &mut Surface) {
    canvas.gradient(
        Rect::new(0, 0, WIDTH, HEIGHT),
        theme::BACKDROP_TOP,
        theme::BACKDROP,
    );
}

/// A soft shadow under `r`, a little lower than it.
pub fn shadow(canvas: &mut Surface, r: Rect, radius: f32) {
    shadow_except(canvas, r, radius, None);
}

/// [`shadow`] but for what is in `hole` (real pixels), which something
/// opaque covers next.
fn shadow_except(canvas: &mut Surface, r: Rect, radius: f32, hole: Option<Rect>) {
    for d in 1..=4 {
        let s = Rect::new(r.x - d, r.y - d + 4, r.w + 2 * d as u32, r.h + 2 * d as u32);
        canvas.fill_round_except(s, radius + d as f32, theme::SHADOW, hole);
    }
}

/// A rounded one-pixel line along the edge of `r`, over `inside`
/// (opaque): the outline is filled, then the inside again. The first
/// two fills leave out what the last one covers.
fn rule(canvas: &mut Surface, r: Rect, radius: f32, color: Color, inside: Color) {
    let (inner, inner_radius) = (r.inset(1), (radius - 1.0).max(0.0));
    let hole = (inside.a == 255).then(|| canvas.round_core(inner, inner_radius));
    canvas.fill_round_except(r, radius, inside, hole);
    canvas.fill_round_except(r, radius, color, hole);
    canvas.fill_round(inner, inner_radius, inside);
}

/// A panel: opaque ink with the seal's double rule, over a shadow.
pub fn panel(canvas: &mut Surface, r: Rect) {
    // Under the panel's opaque middle the shadow is never seen.
    let hole = canvas.round_core(r.inset(1), PANEL_RADIUS - 1.0);
    shadow_except(canvas, r, PANEL_RADIUS, Some(hole));
    rule(canvas, r, PANEL_RADIUS, theme::BORDER, theme::PANEL);
    rule(
        canvas,
        r.inset(4),
        PANEL_RADIUS - 4.0,
        Color::rgba(243, 235, 221, 22),
        theme::PANEL,
    );
}

/// A small seal: a vermilion square with a paper rule inside, and
/// `text` (one character, or none) in it.
pub fn seal(canvas: &mut Surface, font: &mut Font, r: Rect, text: &str, size: f32) {
    let radius = r.w.min(r.h) as f32 / 8.0;
    canvas.fill_round(r, radius, theme::ACCENT);
    if r.w >= 24 {
        let inner = r.inset((r.w / 14).max(2) as i32);
        rule(
            canvas,
            inner,
            (radius - 2.0).max(1.0),
            theme::TEXT,
            theme::ACCENT,
        );
        let core = inner.inset(1);
        canvas.fill_round(core, (radius - 3.0).max(1.0), theme::ACCENT);
    }
    if !text.is_empty() {
        label_centered(canvas, font, r, text, size, theme::TEXT);
    }
}

/// The ▶ of the focus, with its point at `(x, y)` centred down.
pub fn pointer(canvas: &mut Surface, font: &mut Font, x: i32, cy: i32, size: f32) {
    let w = font.measure("▶", size);
    let y = cy as f32 - size * 0.62;
    canvas.text(
        font,
        x as f32 - w,
        y,
        "▶",
        TextStyle {
            shadow: None,
            ..style(size, theme::ACCENT)
        },
    );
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

/// The background of an item in `state`: with the focus, lighter and
/// marked by a vermilion bar at its left; chosen, vermilion.
pub fn item(canvas: &mut Surface, r: Rect, state: State) {
    let back = match state {
        State::Normal => theme::ITEM,
        State::Disabled => theme::ITEM.with_opacity(128),
        State::Hover => theme::HOVER,
        State::Active => theme::ACTIVE,
    };
    canvas.fill_round(r, ITEM_RADIUS, back);
    if state == State::Hover {
        let h = r.h.saturating_sub(16).max(r.h / 2);
        let bar = Rect::new(r.x, r.y + (r.h - h) as i32 / 2, 3, h);
        canvas.fill_round(bar, 1.5, theme::ACCENT);
    }
}

/// A button: an item with its text centred, and the ▶ of the focus.
pub fn button(canvas: &mut Surface, font: &mut Font, r: Rect, text: &str, state: State) {
    item(canvas, r, state);
    let color = if state == State::Disabled {
        theme::DISABLED
    } else {
        theme::TEXT
    };
    label_centered(canvas, font, r, text, TEXT_SIZE, color);
    // Only where it does not crowd the text.
    if state == State::Hover && font.measure(text, TEXT_SIZE) + 70.0 < r.w as f32 {
        pointer(canvas, font, r.x + 30, r.y + r.h as i32 / 2, 13.0);
    }
}

/// A button for the main action of a screen: vermilion.
pub fn primary_button(canvas: &mut Surface, font: &mut Font, r: Rect, text: &str, hover: bool) {
    let back = if hover { theme::ACCENT } else { theme::ACTIVE };
    canvas.fill_round(r, ITEM_RADIUS, back);
    label_centered(canvas, font, r, text, TEXT_SIZE, theme::TEXT);
}

/// A level from 0 to `max` as a slider across `r`: a track, filled in
/// vermilion up to a paper knob, with a tick at each step.
pub fn level_bar(canvas: &mut Surface, r: Rect, level: u8, max: u8) {
    let max = max.max(1);
    let cy = r.y + r.h as i32 / 2;
    let track = Rect::new(r.x, cy - 3, r.w, 6);
    canvas.fill_round(track, 3.0, theme::HOVER);
    let filled = (r.w as f32 * f32::from(level.min(max)) / f32::from(max)).round() as u32;
    for i in 1..max {
        let x = r.x + (r.w as f32 * f32::from(i) / f32::from(max)).round() as i32;
        canvas.fill_rect(x, cy + 7, 1, 4, theme::BORDER);
    }
    if filled > 0 {
        canvas.fill_round(Rect::new(r.x, cy - 3, filled, 6), 3.0, theme::ACCENT);
    }
    let knob = Rect::new(r.x + filled as i32 - 8, cy - 8, 16, 16);
    canvas.fill_round(knob.inset(-1), 9.0, Color::rgba(0, 0, 0, 90));
    canvas.fill_round(knob, 8.0, theme::TEXT);
}

/// The level a click at `x` on a bar drawn in `r` asks for.
pub fn level_at(r: Rect, max: u8, x: i32) -> u8 {
    let f = (x - r.x) as f32 / r.w.max(1) as f32;
    ((f * f32::from(max)).ceil().clamp(0.0, f32::from(max))) as u8
}

/// The title of a screen, at the top of `panel`, after a small seal.
pub fn heading(canvas: &mut Surface, font: &mut Font, panel: Rect, text: &str) {
    canvas.fill_round(
        Rect::new(panel.x + 28, panel.y + 31, 10, 10),
        2.0,
        theme::ACCENT,
    );
    label(
        canvas,
        font,
        panel.x + 50,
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
    fn rounded_rects_stay_inside_and_round_their_corners() {
        for (w, h) in [(WIDTH, HEIGHT), (1920, 1080)] {
            let mut canvas = Canvas::new(w, h);
            let mut surface = Surface::new(&mut canvas);
            let s = surface.scale();
            let r = Rect::new(10, 20, 100, 40);
            surface.fill_round(r, 8.0, Color::WHITE);
            let real = surface.real(r);
            let (x0, y0) = (real.x as u32, real.y as u32);
            let (x1, y1) = (real.right() as u32 - 1, real.bottom() as u32 - 1);
            // Corners left out, edges and middle filled.
            for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                assert_eq!(canvas.pixel(x, y), Color::BLACK, "{s}: ({x}, {y})");
            }
            let (mx, my) = ((x0 + x1) / 2, (y0 + y1) / 2);
            for (x, y) in [(mx, y0), (mx, y1), (x0, my), (x1, my), (mx, my)] {
                assert_eq!(canvas.pixel(x, y), Color::WHITE, "{s}: ({x}, {y})");
            }
            // Nothing outside.
            for x in 0..w {
                for y in [y0 - 1, y1 + 1] {
                    assert_eq!(canvas.pixel(x, y), Color::BLACK);
                }
            }
            for y in 0..h {
                for x in [x0 - 1, x1 + 1] {
                    assert_eq!(canvas.pixel(x, y), Color::BLACK);
                }
            }
        }
        // Too large a radius is the half of the shorter side; none is a
        // plain rectangle.
        let mut canvas = Canvas::new(20, 20);
        let mut surface = Surface::unscaled(&mut canvas);
        surface.fill_round(Rect::new(0, 0, 20, 10), 50.0, Color::WHITE);
        surface.fill_round(Rect::new(0, 12, 4, 4), 0.0, Color::WHITE);
        assert_eq!(canvas.pixel(10, 0), Color::WHITE);
        // A pill: its ends are round, their edge blended.
        assert!(canvas.pixel(0, 5).r > 200 && canvas.pixel(0, 5).r < 255);
        assert_eq!(canvas.pixel(0, 0), Color::BLACK);
        assert_eq!(canvas.pixel(0, 12), Color::WHITE);
    }

    #[test]
    fn slider_fills_up_to_the_level() {
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let mut surface = Surface::new(&mut canvas);
        let r = Rect::new(100, 100, 200, 26);
        level_bar(&mut surface, r, 5, 10);
        let y = 113;
        // Filled before the knob, track after it.
        assert_eq!(canvas.pixel(150, y), theme::ACCENT);
        assert_ne!(canvas.pixel(260, y), theme::ACCENT);
        assert_eq!(canvas.pixel(200, y), theme::TEXT);
        // A click at the knob asks for the level it shows.
        assert_eq!(level_at(r, 10, 200), 5);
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
