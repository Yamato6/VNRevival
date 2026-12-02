//! Optional upscaling of the game's screen to the real size it is shown
//! at.
//!
//! Without it the game (Pure Mail: 800 × 600) is stretched twice with a
//! bilinear filter: into the 1280 × 720 interface and then to the window,
//! so on a large screen it looks soft. With it, the frontend shows the
//! game as its own picture, resized once straight to the size it takes
//! on the screen:
//!
//! - [`Upscale::Smooth`]: Lanczos-3 (from `fast_image_resize`).
//! - [`Upscale::Sharp`]: the same followed by a light pass of contrast
//!   adaptive sharpening, a port of AMD FidelityFX CAS (MIT), which
//!   sharpens edges without halos or grain in flat areas.
//!
//! Both are meant for drawn and painted pictures: no pixel art filters
//! (xBRZ and the like) that would bend lines and small text.
//!
//! [`Upscaler`] keeps its last result and only works again when the
//! game's screen, the target size or the filter change, which in a
//! visual novel is seldom.

use std::num::NonZeroUsize;
use std::ops::Range;
use std::thread;

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

use crate::gfx::Canvas;
use crate::settings::Upscale;

/// How strong the sharpening is, from 0 (least) to 1 (most). Kept low:
/// the aim is to take the blur of the resize away, not to add an effect.
const SHARPNESS: f32 = 0.4;

/// Reach of the Lanczos-3 kernel, in source pixels, when enlarging.
const LANCZOS_REACH: f64 = 3.0;

/// Resizes the game's screen and remembers the last result.
///
/// When only some rows of the game's screen change (text being typed in
/// the message window), only the rows of the result they reach are
/// worked out again.
pub struct Upscaler {
    resizer: Resizer,
    /// The source pixels of the last result.
    source: Vec<u8>,
    source_size: (u32, u32),
    size: (u32, u32),
    filter: Upscale,
    /// Lanczos result.
    resized: Vec<u8>,
    /// Sharpened result ([`Upscale::Sharp`] only).
    sharpened: Vec<u8>,
    /// Scratch space for a band of rows.
    band: Vec<u8>,
    tables: Box<Tables>,
}

impl Default for Upscaler {
    fn default() -> Self {
        Self::new()
    }
}

impl Upscaler {
    pub fn new() -> Self {
        Self {
            resizer: Resizer::new(),
            source: Vec::new(),
            source_size: (0, 0),
            size: (0, 0),
            filter: Upscale::Off,
            resized: Vec::new(),
            sharpened: Vec::new(),
            band: Vec::new(),
            tables: Tables::new(SHARPNESS),
        }
    }

    /// Brings the result up to date with `src` shown at `width` ×
    /// `height` with `filter`. Returns the rows of the result that
    /// changed, or `None` if nothing did. [`Upscale::Off`] resizes with
    /// a plain bilinear filter (the interface uses it to draw the game).
    pub fn update(
        &mut self,
        src: &Canvas,
        width: u32,
        height: u32,
        filter: Upscale,
    ) -> Option<Range<u32>> {
        let (width, height) = (width.max(1), height.max(1));
        let source_size = (src.width(), src.height());
        let whole = self.source_size != source_size
            || self.size != (width, height)
            || self.filter != filter
            || self.resized.is_empty();
        let rows = if whole {
            0..height
        } else {
            let changed = changed_rows(&self.source, src.rgba(), src.width() as usize * 4)?;
            reached_rows(changed, src.height(), height)
        };
        self.source.clear();
        self.source.extend_from_slice(src.rgba());
        self.source_size = source_size;
        self.size = (width, height);
        self.filter = filter;

        let len = width as usize * height as usize * 4;
        self.resized.resize(len, 0);
        if whole {
            resize(
                &mut self.resizer,
                src,
                &mut self.resized,
                width,
                height,
                filter,
            );
        } else {
            self.resize_rows(src, rows.clone());
        }
        if filter != Upscale::Sharp {
            return Some(rows);
        }
        // Sharpening reaches one row further each way.
        let rows = rows.start.saturating_sub(1)..(rows.end + 1).min(height);
        self.sharpened.resize(len, 0);
        sharpen_rows(
            &self.resized,
            &mut self.sharpened,
            width as usize,
            height as usize,
            rows.start as usize..rows.end as usize,
            &self.tables,
        );
        Some(rows)
    }

    /// The result: `R, G, B, A` rows of [`Upscaler::size`].
    pub fn pixels(&self) -> &[u8] {
        if self.filter == Upscale::Sharp {
            &self.sharpened
        } else {
            &self.resized
        }
    }

    /// Size of the result.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Resizes again only `rows` of the result. A band a little larger
    /// is resized from the matching part of the source, so the rows kept
    /// are those whose kernels lie fully inside it: they come out as in
    /// a whole resize.
    fn resize_rows(&mut self, src: &Canvas, rows: Range<u32>) {
        let (sw, sh) = (src.width(), src.height());
        let (dw, dh) = self.size;
        let ratio = f64::from(dh) / f64::from(sh);
        let margin = (LANCZOS_REACH * ratio.max(1.0)).ceil() as u32 + 2;
        let first = rows.start.saturating_sub(margin);
        let last = (rows.end + margin).min(dh);
        let top = f64::from(first) / ratio;
        let tall = (f64::from(last - first) / ratio).min(f64::from(sh) - top);
        let options = ResizeOptions::new()
            .resize_alg(algorithm(self.filter))
            .use_alpha(false)
            .crop(0.0, top, f64::from(sw), tall);
        let stride = dw as usize * 4;
        self.band.resize((last - first) as usize * stride, 0);
        let from = ImageRef::new(sw, sh, src.rgba(), PixelType::U8x4);
        let to = Image::from_slice_u8(dw, last - first, &mut self.band, PixelType::U8x4);
        let done = match (from, to) {
            (Ok(from), Ok(mut to)) => self.resizer.resize(&from, &mut to, &options).is_ok(),
            _ => false,
        };
        if !done {
            resize(
                &mut self.resizer,
                src,
                &mut self.resized,
                dw,
                dh,
                self.filter,
            );
            return;
        }
        let skip = (rows.start - first) as usize * stride;
        let keep = (rows.end - rows.start) as usize * stride;
        self.resized[rows.start as usize * stride..][..keep]
            .copy_from_slice(&self.band[skip..skip + keep]);
    }
}

/// The first and past-the-last rows that differ between `old` and
/// `new`, or `None` if they are the same.
fn changed_rows(old: &[u8], new: &[u8], stride: usize) -> Option<Range<u32>> {
    if old.len() != new.len() {
        return Some(0..(new.len() / stride.max(1)) as u32);
    }
    let differs = |(a, b): (&[u8], &[u8])| a != b;
    let rows = || old.chunks_exact(stride).zip(new.chunks_exact(stride));
    let first = rows().position(differs)?;
    let last = rows().rposition(differs).unwrap_or(first);
    Some(first as u32..last as u32 + 1)
}

/// The rows of a `height`-row result that changed source rows `changed`
/// (of `src_height`) reach through the Lanczos kernel.
fn reached_rows(changed: Range<u32>, src_height: u32, height: u32) -> Range<u32> {
    let ratio = f64::from(height) / f64::from(src_height.max(1));
    let reach = LANCZOS_REACH * (1.0 / ratio).max(1.0);
    // Result row r samples the source around (r + 0.5) / ratio - 0.5.
    let from = (f64::from(changed.start) - reach + 0.5) * ratio - 0.5;
    let to = (f64::from(changed.end - 1) + reach + 0.5) * ratio - 0.5;
    let first = (from.floor() - 1.0).max(0.0) as u32;
    let last = ((to.ceil() + 2.0).max(0.0) as u32).min(height);
    first.min(last)..last
}

/// The resize of `filter`: bilinear when off, else Lanczos-3.
fn algorithm(filter: Upscale) -> ResizeAlg {
    ResizeAlg::Convolution(match filter {
        Upscale::Off => FilterType::Bilinear,
        Upscale::Smooth | Upscale::Sharp => FilterType::Lanczos3,
    })
}

/// Resize of `src` into `dst` (`width` × `height`, RGBA).
fn resize(
    resizer: &mut Resizer,
    src: &Canvas,
    dst: &mut [u8],
    width: u32,
    height: u32,
    filter: Upscale,
) {
    let options = ResizeOptions::new()
        .resize_alg(algorithm(filter))
        // The game's screen is opaque: no need to weigh by alpha.
        .use_alpha(false);
    let from = ImageRef::new(src.width(), src.height(), src.rgba(), PixelType::U8x4);
    let to = Image::from_slice_u8(width, height, dst, PixelType::U8x4);
    let done = match (from, to) {
        (Ok(from), Ok(mut to)) => resizer.resize(&from, &mut to, &options).is_ok(),
        _ => false,
    };
    if !done {
        // Sizes always match the buffers; should the resize still fail,
        // show black rather than garbage.
        dst.fill(0);
    }
}

/// Contrast adaptive sharpening (AMD FidelityFX CAS, no scaling) of
/// `src` into `dst`, both `width` × `height` RGBA. Alpha is copied.
///
/// For every pixel, the 3 × 3 neighbourhood gives a minimum and a
/// maximum; the closer they are to the ends of the range, the less it
/// sharpens, so strong edges do not overshoot. The pixel is then pushed
/// away from its four direct neighbours by that amount.
pub fn sharpen(src: &[u8], dst: &mut [u8], width: u32, height: u32, sharpness: f32) {
    let (w, h) = (width as usize, height as usize);
    sharpen_rows(src, dst, w, h, 0..h, &Tables::new(sharpness));
}

/// [`sharpen`] of `rows` only, split among the processor's threads.
fn sharpen_rows(src: &[u8], dst: &mut [u8], w: usize, h: usize, rows: Range<usize>, t: &Tables) {
    assert_eq!(src.len(), w * h * 4);
    assert_eq!(dst.len(), w * h * 4);
    if w == 0 || rows.is_empty() {
        return;
    }
    let stride = w * 4;
    // Small bands are not worth a thread each.
    let threads = thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .min(rows.len().div_ceil(16));
    let per = rows.len().div_ceil(threads);
    let dst = &mut dst[rows.start * stride..rows.end * stride];
    thread::scope(|scope| {
        for (band, out) in dst.chunks_mut(per * stride).enumerate() {
            let first = rows.start + band * per;
            scope.spawn(move || {
                for (r, out_row) in out.chunks_exact_mut(stride).enumerate() {
                    sharpen_row(src, out_row, w, h, first + r, t);
                }
            });
        }
    });
}

/// Steps of the ratio that decides how much a pixel is sharpened.
const STEPS: usize = 1024;

/// Lookup tables that spare [`cas`] a square root and three divisions
/// per pixel.
struct Tables {
    /// `65536 / mx` for the soft maximum `mx` (1 to 510).
    recip: [u32; 511],
    /// For the ratio `min(mn, 510 - mx) / mx` in [`STEPS`] steps, the
    /// weights of the four neighbours and of the centre, in 16.16 fixed
    /// point.
    weights: [(i32, i32); STEPS + 1],
}

impl Tables {
    fn new(sharpness: f32) -> Box<Self> {
        // CAS: peak = -1 / lerp(8, 5, sharpness).
        let peak = -1.0 / (8.0 + (5.0 - 8.0) * sharpness.clamp(0.0, 1.0));
        let mut t = Box::new(Self {
            recip: [0; 511],
            weights: [(0, 65536); STEPS + 1],
        });
        for (mx, r) in t.recip.iter_mut().enumerate().skip(1) {
            *r = ((65536 + mx / 2) / mx) as u32;
        }
        for (step, k) in t.weights.iter_mut().enumerate() {
            let amp = (step as f32 / STEPS as f32).sqrt();
            let wgt = amp * peak;
            let rcp = 1.0 / (1.0 + 4.0 * wgt);
            *k = (
                (wgt * rcp * 65536.0).round() as i32,
                (rcp * 65536.0).round() as i32,
            );
        }
        t
    }
}

/// One row of [`sharpen`]. As in CAS's fast path, how much to sharpen
/// is worked out once per pixel from green (the channel closest to
/// brightness) and applied to all three.
fn sharpen_row(src: &[u8], out: &mut [u8], w: usize, h: usize, y: usize, tables: &Tables) {
    let stride = w * 4;
    let up = &src[y.saturating_sub(1) * stride..][..stride];
    let mid = &src[y * stride..][..stride];
    let down = &src[(y + 1).min(h - 1) * stride..][..stride];
    // Columns of three pixels (up, mid, down), walked as a sliding
    // window; the edges repeat the outermost column.
    let px = |p: &[u8]| [p[0], p[1], p[2], p[3]];
    let mut columns = up
        .chunks_exact(4)
        .zip(mid.chunks_exact(4))
        .zip(down.chunks_exact(4))
        .map(|((u, m), d)| [px(u), px(m), px(d)]);
    let Some(first) = columns.next() else {
        return;
    };
    let (mut left, mut here) = (first, first);
    for out in out[..stride].chunks_exact_mut(4) {
        let right = columns.next().unwrap_or(here);
        cas(left, here, right, out, tables);
        left = here;
        here = right;
    }
}

/// CAS for one pixel: `left`, `here` and `right` are columns of the
/// 3 × 3 neighbourhood, top to bottom.
#[inline(always)]
fn cas(left: [[u8; 4]; 3], here: [[u8; 4]; 3], right: [[u8; 4]; 3], out: &mut [u8], t: &Tables) {
    // a b c
    // d e f
    // g h i
    let g = |p: [u8; 4]| u16::from(p[1]);
    let (b, d, e, f, h) = (g(here[0]), g(left[1]), g(here[1]), g(right[1]), g(here[2]));
    let (a, c, gg, i) = (g(left[0]), g(right[0]), g(left[2]), g(right[2]));
    // Soft minimum and maximum: the cross plus the whole square, 0 to
    // 510.
    let cross_min = b.min(d).min(e).min(f).min(h);
    let cross_max = b.max(d).max(e).max(f).max(h);
    let mn = cross_min + cross_min.min(a).min(c).min(gg).min(i);
    let mx = cross_max + cross_max.max(a).max(c).max(gg).max(i);
    // min(mn, 510 - mx) / mx, from 0 to 1, in STEPS steps.
    let q = u32::from(mn.min(510 - mx));
    let step = (q * t.recip[usize::from(mx)]) >> 6;
    let (ring_k, centre_k) = t.weights[(step as usize).min(STEPS)];
    for ch in 0..3 {
        let ring = i32::from(here[0][ch])
            + i32::from(left[1][ch])
            + i32::from(right[1][ch])
            + i32::from(here[2][ch]);
        let v = (ring * ring_k + i32::from(here[1][ch]) * centre_k + 32768) >> 16;
        out[ch] = v.clamp(0, 255) as u8;
    }
    out[3] = here[1][3];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Color;

    fn canvas(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Canvas {
        let mut c = Canvas::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let v = f(x, y);
                let i = (y * w + x) as usize * 4;
                c.rgba_mut()[i..i + 3].copy_from_slice(&[v, v, v]);
            }
        }
        c
    }

    #[test]
    fn flat_stays_flat_and_size_is_right() {
        let mut src = Canvas::new(80, 60);
        src.clear(Color::rgb(90, 140, 200));
        for filter in [Upscale::Off, Upscale::Smooth, Upscale::Sharp] {
            let mut up = Upscaler::new();
            assert!(up.update(&src, 192, 144, filter).is_some());
            assert_eq!(up.size(), (192, 144));
            assert_eq!(up.pixels().len(), 192 * 144 * 4);
            for p in up.pixels().chunks_exact(4) {
                assert_eq!(p, [90, 140, 200, 255], "{filter:?}");
            }
        }
    }

    #[test]
    fn only_works_again_when_something_changes() {
        let mut src = canvas(40, 30, |x, _| (x * 6) as u8);
        let mut up = Upscaler::new();
        assert!(up.update(&src, 100, 75, Upscale::Sharp).is_some());
        assert!(up.update(&src, 100, 75, Upscale::Sharp).is_none());
        assert!(up.update(&src, 120, 90, Upscale::Sharp).is_some());
        assert!(up.update(&src, 120, 90, Upscale::Smooth).is_some());
        src.rgba_mut()[0] ^= 1;
        assert!(up.update(&src, 120, 90, Upscale::Smooth).is_some());
        assert!(up.update(&src, 120, 90, Upscale::Smooth).is_none());
    }

    #[test]
    fn changing_a_band_matches_a_whole_upscale() {
        // A busy picture, then a "message window" band changed in it.
        let before = canvas(200, 150, |x, y| ((x * 7 + y * 13) ^ (x * y)) as u8);
        let mut after = before.clone();
        for y in 110..130 {
            for x in 20..180 {
                let i = (y * 200 + x) as usize * 4;
                after.rgba_mut()[i..i + 3].copy_from_slice(&[255, (x * 3) as u8, 10]);
            }
        }
        for (w, h) in [(480, 360), (517, 389), (150, 113)] {
            for filter in [Upscale::Off, Upscale::Smooth, Upscale::Sharp] {
                let mut up = Upscaler::new();
                up.update(&before, w, h, filter);
                let rows = up.update(&after, w, h, filter).unwrap();
                assert!(rows.start > 0 && rows.end < h, "{rows:?}");
                let mut whole = Upscaler::new();
                whole.update(&after, w, h, filter);
                let worst = up
                    .pixels()
                    .iter()
                    .zip(whole.pixels())
                    .map(|(&a, &b)| a.abs_diff(b))
                    .max()
                    .unwrap();
                // Lanczos rounds a band within 1 of the whole picture;
                // sharpening can stretch that to 3 (out of 255).
                let allowed = if filter == Upscale::Sharp { 3 } else { 1 };
                assert!(worst <= allowed, "{w}x{h} {filter:?}: off by {worst}");
            }
        }
    }

    #[test]
    fn sharpening_steepens_edges_within_range() {
        // A soft ramp from dark to light across the middle.
        let (w, h) = (32u32, 8u32);
        let src = canvas(w, h, |x, _| match x {
            0..14 => 60,
            14..18 => [70, 100, 140, 170][(x - 14) as usize],
            _ => 180,
        });
        let mut out = vec![0; src.rgba().len()];
        sharpen(src.rgba(), &mut out, w, h, SHARPNESS);
        let px = |buf: &[u8], x: u32| buf[((4 * w + x) * 4) as usize];
        // Flat areas are untouched; the ramp gets steeper and barely
        // leaves the range of the picture (no visible halos).
        assert_eq!(px(&out, 4), 60);
        assert_eq!(px(&out, 28), 180);
        assert!(px(&out, 14) < px(src.rgba(), 14));
        assert!(px(&out, 17) > px(src.rgba(), 17));
        for x in 0..w {
            assert!((54..=186).contains(&px(&out, x)), "x {x}: {}", px(&out, x));
        }
    }

    /// Writes `<name>-<mode>.png` for every PNG in `$VNR_UPSCALE_DIR`
    /// shown at 1920 × 1440: `off` as without upscaling (bilinear to the
    /// interface, then to the window), `smooth` and `sharp`. Run with
    /// `cargo test --release -p vnr-core upscale_compare -- --ignored`.
    #[test]
    #[ignore]
    fn upscale_compare() {
        use std::path::Path;
        let Some(dir) = std::env::var_os("VNR_UPSCALE_DIR") else {
            return;
        };
        let (w, h) = (1920, 1440);
        let out = Path::new(&dir).join("out");
        std::fs::create_dir_all(&out).unwrap();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "png") {
                continue;
            }
            let name = path.file_stem().unwrap().to_string_lossy().to_string();
            let sprite = crate::gfx::Sprite::load_png(&path).unwrap();
            let mut src = Canvas::new(sprite.width, sprite.height);
            src.draw(&sprite, 0, 0, 255);
            // Off: into the 720-pixel-high interface, then to the window.
            let mut ui = Canvas::new(sprite.width * 720 / sprite.height, 720);
            ui.draw_scaled(&src, 0, 0, ui.width(), 720);
            let mut off = Canvas::new(w, h);
            off.draw_scaled(&ui, 0, 0, w, h);
            off.save_png(&out.join(format!("{name}-off.png"))).unwrap();
            for filter in [Upscale::Smooth, Upscale::Sharp] {
                let mut up = Upscaler::new();
                up.update(&src, w, h, filter);
                let mut c = Canvas::new(w, h);
                c.rgba_mut().copy_from_slice(up.pixels());
                let mode = format!("{filter:?}").to_lowercase();
                c.save_png(&out.join(format!("{name}-{mode}.png"))).unwrap();
            }
        }
    }

    /// Times the filters at sizes a player might use, for a whole new
    /// picture and for a changed message window. Run with
    /// `cargo test --release -p vnr-core upscale_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn upscale_timing() {
        let src = canvas(800, 600, |x, y| ((x ^ y) & 0xff) as u8);
        for (w, h) in [(960, 720), (1440, 1080), (1920, 1440), (2880, 2160)] {
            for filter in [Upscale::Smooth, Upscale::Sharp] {
                let mut up = Upscaler::new();
                let start = std::time::Instant::now();
                const RUNS: u32 = 10;
                for i in 0..RUNS {
                    // A different size each run defeats the cache.
                    up.update(&src, w + i % 2, h, filter);
                }
                let whole = start.elapsed() / RUNS;
                let mut text = src.clone();
                let start = std::time::Instant::now();
                for i in 0..RUNS {
                    // A letter typed into the message window.
                    let at = ((470 * 800 + 100 + i * 20) * 4) as usize;
                    text.rgba_mut()[at] ^= 0xff;
                    up.update(&text, w + 1, h, filter);
                }
                let typed = start.elapsed() / RUNS;
                println!("{w}x{h} {filter:?}: whole {whole:?}, text {typed:?}");
            }
        }
    }
}
