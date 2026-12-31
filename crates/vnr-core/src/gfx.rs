//! Software compositing: a fixed-size RGBA framebuffer and sprites.
//!
//! Old visual novels draw at a fixed resolution (Pure Mail: 800 × 600)
//! with simple alpha blending, so the whole frame is composed on the CPU
//! and handed to the frontend as one texture. That keeps rendering
//! identical on every platform and makes screenshots in tests exact.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

/// An 8-bit RGBA colour (straight alpha).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// The same colour with its alpha multiplied by `opacity / 255`.
    pub fn with_opacity(self, opacity: u8) -> Self {
        Self {
            a: mul8(self.a, opacity),
            ..self
        }
    }
}

/// `a * b / 255`, rounded.
fn mul8(a: u8, b: u8) -> u8 {
    let x = u32::from(a) * u32::from(b) + 128;
    ((x + (x >> 8)) >> 8) as u8
}

/// Blends one channel: `src * alpha + dst * (255 - alpha)`, rounded.
fn blend8(dst: u8, src: u8, alpha: u8) -> u8 {
    let x = u32::from(src) * u32::from(alpha) + u32::from(dst) * u32::from(255 - alpha) + 128;
    ((x + (x >> 8)) >> 8) as u8
}

/// Puts `(r, g, b)` at `alpha` over the pixel `dp` (straight alpha). An
/// opaque pixel (the usual case) is a plain blend; a see-through one (a
/// hole for a layer under the canvas) gets the colour and alpha of the
/// two stacked, as the frontend will show them over that layer.
#[inline]
fn over(dp: &mut [u8], r: u8, g: u8, b: u8, alpha: u8) {
    match (dp[3], alpha) {
        (_, 0) => {}
        (255, a) => {
            dp[0] = blend8(dp[0], r, a);
            dp[1] = blend8(dp[1], g, a);
            dp[2] = blend8(dp[2], b, a);
        }
        (_, 255) => dp.copy_from_slice(&[r, g, b, 255]),
        (da, sa) => {
            let (sa, da) = (u32::from(sa), u32::from(da));
            // Alpha of the result and the weights of both colours, in
            // 1/65025.
            let src_w = sa * 255;
            let dst_w = da * (255 - sa);
            let total = src_w + dst_w;
            for (d, s) in dp[..3].iter_mut().zip([r, g, b]) {
                *d = ((u32::from(s) * src_w + u32::from(*d) * dst_w + total / 2) / total) as u8;
            }
            dp[3] = ((total + 127) / 255) as u8;
        }
    }
}

/// An image with straight alpha, drawn onto a [`Canvas`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes, `R, G, B, A`, rows top-down.
    pub pixels: Vec<u8>,
}

impl Sprite {
    /// From tightly packed `R, G, B` pixels (fully opaque).
    pub fn from_rgb(width: u32, height: u32, rgb: &[u8]) -> Self {
        assert_eq!(rgb.len(), width as usize * height as usize * 3);
        let pixels = rgb
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        Self {
            width,
            height,
            pixels,
        }
    }

    /// From tightly packed `R, G, B, A` pixels.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        assert_eq!(rgba.len(), width as usize * height as usize * 4);
        Self {
            width,
            height,
            pixels: rgba,
        }
    }

    /// Reads a PNG file (8-bit RGB, RGBA, grey or grey with alpha).
    pub fn load_png(path: &Path) -> std::io::Result<Self> {
        let decoder = png::Decoder::new(std::io::BufReader::new(File::open(path)?));
        let mut reader = decoder.read_info().map_err(std::io::Error::other)?;
        let mut data = vec![0; reader.output_buffer_size().unwrap_or(0)];
        let info = reader
            .next_frame(&mut data)
            .map_err(std::io::Error::other)?;
        if info.bit_depth != png::BitDepth::Eight {
            return Err(std::io::Error::other("only 8-bit PNG files are read"));
        }
        let data = &data[..info.buffer_size()];
        let pixels: Vec<u8> = match info.color_type {
            png::ColorType::Rgba => data.to_vec(),
            png::ColorType::Rgb => data
                .chunks_exact(3)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::GrayscaleAlpha => data
                .chunks_exact(2)
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            png::ColorType::Indexed => {
                return Err(std::io::Error::other("indexed PNG files are not read"));
            }
        };
        Ok(Self::from_rgba(info.width, info.height, pixels))
    }

    /// From an 8-bit mask: every pixel is `color`, with the mask as alpha.
    pub fn from_mask(width: u32, height: u32, mask: &[u8], color: Color) -> Self {
        assert_eq!(mask.len(), width as usize * height as usize);
        let pixels = mask
            .iter()
            .flat_map(|&a| [color.r, color.g, color.b, mul8(a, color.a)])
            .collect();
        Self {
            width,
            height,
            pixels,
        }
    }
}

/// The frame being composed. Opaque, except where
/// [`Canvas::set_alpha`] leaves a hole for a layer the frontend shows
/// under it (the upscaled game); drawing over a hole fills it in as the
/// frontend will show it over that layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    width: u32,
    height: u32,
    /// `R, G, B, A` with `A = 255`, rows top-down.
    pixels: Vec<u8>,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: [0, 0, 0, 255].repeat(width as usize * height as usize),
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// The pixels as `R, G, B, A` bytes, rows top-down.
    pub fn rgba(&self) -> &[u8] {
        &self.pixels
    }

    /// The pixels, to change them directly (`R, G, B, A` with `A` kept
    /// at 255, rows top-down).
    pub fn rgba_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    /// Colour of one pixel.
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let p = &self.pixels[i..i + 4];
        Color::rgba(p[0], p[1], p[2], p[3])
    }

    pub fn clear(&mut self, color: Color) {
        for px in self.pixels.chunks_exact_mut(4) {
            px.copy_from_slice(&[color.r, color.g, color.b, 255]);
        }
    }

    /// Clips a rectangle at `(x, y)` to the canvas. Returns the visible
    /// part as `(dst_x, dst_y, src_x, src_y, width, height)`.
    fn clip(
        &self,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
    ) -> Option<(usize, usize, usize, usize, usize, usize)> {
        let x0 = i64::from(x).max(0);
        let y0 = i64::from(y).max(0);
        let x1 = (i64::from(x) + i64::from(w)).min(i64::from(self.width));
        let y1 = (i64::from(y) + i64::from(h)).min(i64::from(self.height));
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        Some((
            x0 as usize,
            y0 as usize,
            (x0 - i64::from(x)) as usize,
            (y0 - i64::from(y)) as usize,
            (x1 - x0) as usize,
            (y1 - y0) as usize,
        ))
    }

    /// Fills a rectangle, blending by the colour's alpha.
    pub fn fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: Color) {
        let Some((dx, dy, _, _, cw, ch)) = self.clip(x, y, w, h) else {
            return;
        };
        let stride = self.width as usize * 4;
        let rows = (dy..dy + ch).map(|row| row * stride + dx * 4);
        match color.a {
            0 => {}
            // Opaque: the colour replaces whatever was there, holes too.
            255 => {
                let px = [color.r, color.g, color.b, 255];
                for start in rows {
                    for dp in self.pixels[start..start + cw * 4].chunks_exact_mut(4) {
                        dp.copy_from_slice(&px);
                    }
                }
            }
            a => {
                // `blend8` with the colour's share worked out once.
                let keep = 255 - u32::from(a);
                let add = [color.r, color.g, color.b].map(|v| u32::from(v) * u32::from(a) + 128);
                for start in rows {
                    for dp in self.pixels[start..start + cw * 4].chunks_exact_mut(4) {
                        if dp[3] == 255 {
                            for (d, add) in dp[..3].iter_mut().zip(add) {
                                let x = u32::from(*d) * keep + add;
                                *d = ((x + (x >> 8)) >> 8) as u8;
                            }
                        } else {
                            over(dp, color.r, color.g, color.b, a);
                        }
                    }
                }
            }
        }
    }

    /// Copies `w` × `h` RGBA pixels (rows top-down) with their top-left
    /// corner at `(x, y)`, clipped, as they are (alpha included).
    pub fn copy_rgba(&mut self, x: i32, y: i32, w: u32, h: u32, pixels: &[u8]) {
        assert_eq!(pixels.len(), w as usize * h as usize * 4);
        let Some((dx, dy, sx, sy, cw, ch)) = self.clip(x, y, w, h) else {
            return;
        };
        let stride = self.width as usize * 4;
        let sstride = w as usize * 4;
        for row in 0..ch {
            let d = (dy + row) * stride + dx * 4;
            let s = (sy + row) * sstride + sx * 4;
            self.pixels[d..d + cw * 4].copy_from_slice(&pixels[s..s + cw * 4]);
        }
    }

    /// Sets the alpha of a rectangle, leaving its colour alone. Drawing
    /// keeps alpha as it is, and [`Canvas::clear`] makes it opaque again.
    pub fn set_alpha(&mut self, x: i32, y: i32, w: u32, h: u32, alpha: u8) {
        let Some((dx, dy, _, _, cw, ch)) = self.clip(x, y, w, h) else {
            return;
        };
        let stride = self.width as usize * 4;
        for row in dy..dy + ch {
            let start = row * stride + dx * 4;
            for px in self.pixels[start..start + cw * 4].chunks_exact_mut(4) {
                px[3] = alpha;
            }
        }
    }

    /// Draws a sprite with its top-left corner at `(x, y)`, its alpha
    /// further scaled by `opacity` (255 = as is).
    pub fn draw(&mut self, sprite: &Sprite, x: i32, y: i32, opacity: u8) {
        if opacity == 0 {
            return;
        }
        let Some((dx, dy, sx, sy, cw, ch)) = self.clip(x, y, sprite.width, sprite.height) else {
            return;
        };
        let dst_stride = self.width as usize * 4;
        let src_stride = sprite.width as usize * 4;
        for row in 0..ch {
            let d = (dy + row) * dst_stride + dx * 4;
            let s = (sy + row) * src_stride + sx * 4;
            let dst = &mut self.pixels[d..d + cw * 4];
            let src = &sprite.pixels[s..s + cw * 4];
            for (dp, sp) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                let alpha = if opacity == 255 {
                    sp[3]
                } else {
                    mul8(sp[3], opacity)
                };
                match alpha {
                    0 => {}
                    255 => dp.copy_from_slice(&[sp[0], sp[1], sp[2], 255]),
                    a => over(dp, sp[0], sp[1], sp[2], a),
                }
            }
        }
    }

    /// Draws `sprite` as blitters with 7-bit alpha do: the alpha becomes
    /// `a7 = a * 128 / 255` and each channel is `c * a7 / 128 + d * (128 -
    /// a7) / 128`, both terms truncated. Over a see-through pixel it is
    /// [`Canvas::draw`].
    pub fn draw_7bit(&mut self, sprite: &Sprite, x: i32, y: i32) {
        let Some((dx, dy, sx, sy, cw, ch)) = self.clip(x, y, sprite.width, sprite.height) else {
            return;
        };
        let dst_stride = self.width as usize * 4;
        let src_stride = sprite.width as usize * 4;
        for row in 0..ch {
            let d = (dy + row) * dst_stride + dx * 4;
            let s = (sy + row) * src_stride + sx * 4;
            let dst = &mut self.pixels[d..d + cw * 4];
            let src = &sprite.pixels[s..s + cw * 4];
            for (dp, sp) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                match (sp[3], dp[3]) {
                    (0, _) => {}
                    (a, 255) => {
                        let a7 = u32::from(a) * 128 / 255;
                        for c in 0..3 {
                            let (s, d) = (u32::from(sp[c]), u32::from(dp[c]));
                            dp[c] = (s * a7 / 128 + d * (128 - a7) / 128) as u8;
                        }
                    }
                    (a, _) => over(dp, sp[0], sp[1], sp[2], a),
                }
            }
        }
    }

    /// Draws an 8-bit coverage mask (`width * height` bytes) in `color`
    /// with its top-left corner at `(x, y)`. Used for text.
    pub fn draw_mask(
        &mut self,
        width: u32,
        height: u32,
        mask: &[u8],
        x: i32,
        y: i32,
        color: Color,
    ) {
        let Some((dx, dy, sx, sy, cw, ch)) = self.clip(x, y, width, height) else {
            return;
        };
        let stride = self.width as usize * 4;
        for row in 0..ch {
            let d = (dy + row) * stride + dx * 4;
            let s = (sy + row) * width as usize + sx;
            let dst = &mut self.pixels[d..d + cw * 4];
            for (dp, &coverage) in dst.chunks_exact_mut(4).zip(&mask[s..s + cw]) {
                over(dp, color.r, color.g, color.b, mul8(coverage, color.a));
            }
        }
    }

    /// Draws `other` (same size) over this canvas at `opacity`; used for
    /// cross-fades.
    pub fn blend_from(&mut self, other: &Canvas, opacity: u8) {
        assert_eq!((self.width, self.height), (other.width, other.height));
        if opacity == 255 {
            self.pixels.copy_from_slice(&other.pixels);
            return;
        }
        for (d, s) in self
            .pixels
            .chunks_exact_mut(4)
            .zip(other.pixels.chunks_exact(4))
        {
            d[0] = blend8(d[0], s[0], opacity);
            d[1] = blend8(d[1], s[1], opacity);
            d[2] = blend8(d[2], s[2], opacity);
        }
    }

    /// Sets every pixel to a mix of `old` and `new` (both the same size
    /// as this canvas): `weight(x, y)` is the share of `new`, 0 to 256.
    pub fn mix(&mut self, old: &Canvas, new: &Canvas, weight: impl Fn(u32, u32) -> u16) {
        assert_eq!((self.width, self.height), (old.width, old.height));
        assert_eq!((self.width, self.height), (new.width, new.height));
        let w = self.width as usize;
        for (i, ((d, a), b)) in self
            .pixels
            .chunks_exact_mut(4)
            .zip(old.pixels.chunks_exact(4))
            .zip(new.pixels.chunks_exact(4))
            .enumerate()
        {
            let k = u32::from(weight((i % w) as u32, (i / w) as u32).min(256));
            for c in 0..3 {
                d[c] = ((u32::from(a[c]) * (256 - k) + u32::from(b[c]) * k) >> 8) as u8;
            }
            d[3] = 255;
        }
    }

    /// Draws `src` stretched (bilinear) onto the rectangle `(x, y, w, h)`
    /// of this canvas, clipped to it.
    pub fn draw_scaled(&mut self, src: &Canvas, x: i32, y: i32, w: u32, h: u32) {
        self.scale_from(&src.pixels, src.width, src.height, x, y, w, h);
    }

    /// Draws `sprite` stretched (bilinear) onto `(x, y, w, h)`, ignoring
    /// its alpha (for opaque pictures such as gallery images).
    pub fn draw_sprite_scaled(&mut self, sprite: &Sprite, x: i32, y: i32, w: u32, h: u32) {
        self.scale_from(&sprite.pixels, sprite.width, sprite.height, x, y, w, h);
    }

    /// Draws `sprite` stretched (bilinear) onto `(x, y, w, h)`, blended
    /// by its alpha (for pictures with transparent parts, such as a
    /// window frame).
    pub fn blend_sprite_scaled(&mut self, sprite: &Sprite, x: i32, y: i32, w: u32, h: u32) {
        let (sw, sh) = (sprite.width, sprite.height);
        if sw == 0 || sh == 0 {
            return;
        }
        let Some((dx, dy, ox, oy, cw, ch)) = self.clip(x, y, w, h) else {
            return;
        };
        let map = |dst: usize, dst_len: u32, src_len: u32| -> (usize, usize, u32) {
            let pos = ((2 * dst as i64 + 1) * i64::from(src_len) * 256 / (2 * i64::from(dst_len))
                - 128)
                .clamp(0, (i64::from(src_len) - 1) * 256);
            let i = (pos >> 8) as usize;
            let next = (i + 1).min(src_len as usize - 1);
            (i, next, (pos & 255) as u32)
        };
        let cols: Vec<_> = (0..cw).map(|c| map(ox + c, w, sw)).collect();
        let stride = self.width as usize * 4;
        let sstride = sw as usize * 4;
        let pixels = &sprite.pixels;
        for r in 0..ch {
            let (y0, y1, fy) = map(oy + r, h, sh);
            let d = (dy + r) * stride + dx * 4;
            for (dp, &(x0, x1, fx)) in self.pixels[d..d + cw * 4].chunks_exact_mut(4).zip(&cols) {
                // Colours weighted by their alpha, so transparent pixels
                // do not darken the edges.
                let corners = [
                    (y0 * sstride + x0 * 4, (256 - fx) * (256 - fy)),
                    (y0 * sstride + x1 * 4, fx * (256 - fy)),
                    (y1 * sstride + x0 * 4, (256 - fx) * fy),
                    (y1 * sstride + x1 * 4, fx * fy),
                ];
                let mut sum = [0u64; 4];
                for (i, weight) in corners {
                    let a = u64::from(pixels[i + 3]) * u64::from(weight);
                    for c in 0..3 {
                        sum[c] += u64::from(pixels[i + c]) * a;
                    }
                    sum[3] += a;
                }
                if sum[3] == 0 {
                    continue;
                }
                let alpha = ((sum[3] + (1 << 15)) >> 16) as u8;
                let color = |c: usize| ((sum[c] + sum[3] / 2) / sum[3]) as u8;
                over(dp, color(0), color(1), color(2), alpha);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn scale_from(&mut self, pixels: &[u8], sw: u32, sh: u32, x: i32, y: i32, w: u32, h: u32) {
        if sw == 0 || sh == 0 {
            return;
        }
        let Some((dx, dy, ox, oy, cw, ch)) = self.clip(x, y, w, h) else {
            return;
        };
        // Source position of each destination column/row, in 1/256 pixels,
        // sampling at pixel centres.
        let map = |dst: usize, dst_len: u32, src_len: u32| -> (usize, usize, u32) {
            let pos = ((2 * dst as i64 + 1) * i64::from(src_len) * 256 / (2 * i64::from(dst_len))
                - 128)
                .clamp(0, (i64::from(src_len) - 1) * 256);
            let i = (pos >> 8) as usize;
            let next = (i + 1).min(src_len as usize - 1);
            (i, next, (pos & 255) as u32)
        };
        let cols: Vec<_> = (0..cw).map(|c| map(ox + c, w, sw)).collect();
        let stride = self.width as usize * 4;
        let sstride = sw as usize * 4;
        for r in 0..ch {
            let (y0, y1, fy) = map(oy + r, h, sh);
            let row0 = &pixels[y0 * sstride..(y0 + 1) * sstride];
            let row1 = &pixels[y1 * sstride..(y1 + 1) * sstride];
            let d = (dy + r) * stride + dx * 4;
            for (dp, &(x0, x1, fx)) in self.pixels[d..d + cw * 4].chunks_exact_mut(4).zip(&cols) {
                for c in 0..3 {
                    let top =
                        u32::from(row0[x0 * 4 + c]) * (256 - fx) + u32::from(row0[x1 * 4 + c]) * fx;
                    let bottom =
                        u32::from(row1[x0 * 4 + c]) * (256 - fx) + u32::from(row1[x1 * 4 + c]) * fx;
                    dp[c] = ((top * (256 - fy) + bottom * fy + (1 << 15)) >> 16) as u8;
                }
            }
        }
    }

    /// Writes the canvas as an RGB PNG.
    pub fn save_png(&self, path: &Path) -> std::io::Result<()> {
        let file = BufWriter::new(File::create(path)?);
        let mut encoder = png::Encoder::new(file, self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
        let rgb: Vec<u8> = self
            .pixels
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        writer
            .write_image_data(&rgb)
            .map_err(std::io::Error::other)?;
        writer.finish().map_err(std::io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Summer Radish 2's window fill (alpha 204) over a wall colour.
    #[test]
    fn seven_bit_alpha_truncates_each_term() {
        let mut canvas = Canvas::new(2, 1);
        canvas.clear(Color::rgb(114, 72, 74));
        let sprite = Sprite {
            width: 2,
            height: 1,
            pixels: vec![3, 7, 66, 204, 9, 9, 9, 255],
        };
        canvas.draw_7bit(&sprite, 0, 0);
        // a7 = 102: 3*102/128 + 114*26/128 = 2 + 23.
        assert_eq!(canvas.pixel(0, 0), Color::rgb(25, 19, 67));
        assert_eq!(canvas.pixel(1, 0), Color::rgb(9, 9, 9));
    }

    #[test]
    fn blended_sprites_keep_what_is_under_their_holes() {
        let mut c = Canvas::new(3, 1);
        c.clear(Color::rgb(0, 0, 100));
        // Opaque red, a hole, half-transparent white.
        let sprite = Sprite::from_rgba(3, 1, vec![255, 0, 0, 255, 9, 9, 9, 0, 255, 255, 255, 128]);
        c.blend_sprite_scaled(&sprite, 0, 0, 3, 1);
        assert_eq!(c.pixel(0, 0), Color::rgb(255, 0, 0));
        assert_eq!(c.pixel(1, 0), Color::rgb(0, 0, 100));
        assert_eq!(c.pixel(2, 0), Color::rgb(128, 128, 178));
        // Stretched, the edge next to the hole is red a quarter opaque,
        // not darkened by the hole's colour.
        let mut wide = Canvas::new(6, 1);
        wide.clear(Color::rgb(0, 0, 100));
        wide.blend_sprite_scaled(&sprite, 0, 0, 6, 1);
        assert_eq!(wide.pixel(2, 0), Color::rgb(64, 0, 75));
    }

    #[test]
    fn drawing_over_a_hole_fills_it_in() {
        let mut c = Canvas::new(4, 1);
        c.clear(Color::rgb(10, 20, 30));
        c.set_alpha(1, 0, 3, 1, 0);
        // Over opaque pixels: the usual blend, alpha untouched.
        c.fill_rect(0, 0, 1, 1, Color::rgba(250, 250, 250, 128));
        assert_eq!(c.pixel(0, 0), Color::rgba(130, 135, 140, 255));
        // Over a hole: the colour as is, at its own alpha.
        c.fill_rect(1, 0, 1, 1, Color::rgba(200, 100, 0, 150));
        assert_eq!(c.pixel(1, 0), Color::rgba(200, 100, 0, 150));
        // Twice over a hole: the two stacked.
        c.fill_rect(2, 0, 1, 1, Color::rgba(0, 0, 0, 128));
        c.fill_rect(2, 0, 1, 1, Color::rgba(255, 255, 255, 128));
        let p = c.pixel(2, 0);
        assert_eq!(p.a, 192);
        assert!((169..=171).contains(&p.r), "{p:?}");
        // Opaque over a hole: opaque.
        c.draw_mask(1, 1, &[255], 3, 0, Color::WHITE);
        assert_eq!(c.pixel(3, 0), Color::WHITE);
    }

    #[test]
    fn blending_math() {
        assert_eq!(mul8(255, 255), 255);
        assert_eq!(mul8(255, 0), 0);
        assert_eq!(mul8(128, 255), 128);
        assert_eq!(blend8(0, 255, 128), 128);
        assert_eq!(blend8(200, 100, 0), 200);
        assert_eq!(blend8(200, 100, 255), 100);
    }

    /// Filling a rectangle gives what blending each pixel would, over
    /// opaque pixels and over a hole alike.
    #[test]
    fn fills_blend_like_each_pixel() {
        for color in [
            Color::rgba(10, 200, 30, 0),
            Color::rgba(250, 120, 7, 77),
            Color::rgba(243, 235, 221, 254),
            Color::rgb(24, 27, 40),
        ] {
            let mut canvas = Canvas::new(8, 4);
            for (i, b) in canvas.rgba_mut().iter_mut().enumerate() {
                *b = (i * 37 % 256) as u8;
            }
            canvas.set_alpha(0, 0, 8, 2, 255);
            canvas.set_alpha(2, 2, 3, 1, 0);
            let mut expected = canvas.clone();
            for px in expected.rgba_mut().chunks_exact_mut(4).skip(1) {
                over(px, color.r, color.g, color.b, color.a);
            }
            expected.rgba_mut()[..4].copy_from_slice(&canvas.rgba()[..4]);
            canvas.fill_rect(1, 0, 7, 1, color);
            canvas.fill_rect(0, 1, 8, 3, color);
            assert_eq!(canvas, expected, "{color:?}");
        }
    }

    #[test]
    fn draws_clipped_sprites_with_alpha() {
        let mut canvas = Canvas::new(4, 2);
        canvas.clear(Color::rgb(0, 0, 100));
        let sprite = Sprite::from_rgba(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 128]);
        canvas.draw(&sprite, 3, 1, 255); // only the first pixel is visible
        assert_eq!(canvas.pixel(3, 1), Color::rgb(255, 0, 0));
        canvas.draw(&sprite, -1, 0, 255); // only the second pixel
        assert_eq!(canvas.pixel(0, 0), Color::rgb(0, 128, 50));
        canvas.draw(&sprite, 100, 100, 255); // off-canvas: no panic
        canvas.draw(&sprite, 0, 1, 0); // invisible
        assert_eq!(canvas.pixel(0, 1), Color::rgb(0, 0, 100));
    }

    #[test]
    fn fills_and_crossfades() {
        let mut a = Canvas::new(2, 2);
        a.fill_rect(1, 1, 5, 5, Color::rgba(255, 255, 255, 255));
        assert_eq!(a.pixel(1, 1), Color::WHITE);
        assert_eq!(a.pixel(0, 0), Color::BLACK);
        let mut b = Canvas::new(2, 2);
        b.clear(Color::WHITE);
        a.blend_from(&b, 128);
        assert_eq!(a.pixel(0, 0), Color::rgb(128, 128, 128));
        assert_eq!(a.pixel(1, 1), Color::WHITE);
    }

    #[test]
    fn scales_with_interpolation() {
        let mut src = Canvas::new(2, 1);
        src.fill_rect(1, 0, 1, 1, Color::WHITE);
        let mut dst = Canvas::new(6, 3);
        dst.clear(Color::rgb(0, 0, 255));
        dst.draw_scaled(&src, 1, 1, 4, 1);
        // Edges keep the source colours, the middle is a mix.
        assert_eq!(dst.pixel(1, 1), Color::BLACK);
        assert_eq!(dst.pixel(4, 1), Color::WHITE);
        let mid = dst.pixel(2, 1).r;
        assert!((40..=100).contains(&mid), "{mid}");
        // Outside the rectangle nothing changes.
        assert_eq!(dst.pixel(0, 1), Color::rgb(0, 0, 255));
        assert_eq!(dst.pixel(1, 0), Color::rgb(0, 0, 255));
        // Same size is an exact copy.
        let mut same = Canvas::new(2, 1);
        same.draw_scaled(&src, 0, 0, 2, 1);
        assert_eq!(same, src);
    }

    #[test]
    fn masks_become_coloured_sprites() {
        let s = Sprite::from_mask(2, 1, &[0, 255], Color::rgba(10, 20, 30, 128));
        assert_eq!(s.pixels, [10, 20, 30, 0, 10, 20, 30, 128]);
    }
}
