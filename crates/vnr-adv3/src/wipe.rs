//! Screen transitions (`sys 40`, `screen_transition_effect` at
//! `0x413c69`).
//!
//! The effects are ADV2's (`vnr_adv2::transition`): the same table, the
//! same progress steps by speed (4, 8, 2, 16, 1) every `GrpWipeWait`
//! milliseconds, the same blends of the CPU module. Snow Radish uses:
//!
//! * **0**: cut.
//! * **1**: the CPU module's `XFade` (`0x413e53`), which is no blend but
//!   an ordered dissolve: progress runs from 0 to 256 and every 16 of it
//!   one more pixel of each 4 × 4 block turns to the new picture, in the
//!   order of [`DISSOLVE`]. With an MMX module and the `GrpMix` option
//!   (`OF_ADV3.INI`, on by default; the engine's graphics level 3) modes
//!   1–5 use the module's `Effect` 5–8 instead, and the scripts use two:
//!   mode 1 (5 uses), [`Blend::Mosaic`], and mode 5 (once),
//!   [`Blend::Slide`]. Modes 2–4 (`Effect` 6, its middle 100 rows, 7) are
//!   unused and dissolve.
//! * **2**: patterned rule wipe with the `.ALPF` rules (`0x4150ce`), as
//!   ADV2's type 2.
//! * **11**: a sticker animation (`STKGR1a`–`8l`, `0x4142c4`), used once;
//!   shown as the dissolve.
//! * **12**: the "welcome" wipe (`0x414aeb`), with `welcome2.img` and
//!   `welcome3.img`, 2600 × 600 masks of lettering. The CPU module's
//!   `Effect` mode 9 subtracts an 800-pixel window of the mask from a
//!   picture, channel by channel, saturating at 0. Progress runs by 8 ×
//!   the step from 0 to (2600 − 800) × 2: first the old picture minus
//!   `welcome2` from column 1800 − progress (black lettering on the
//!   picture sliding until the white part blacks it out), then the new
//!   picture minus `welcome3` from column progress − 1800.

use std::sync::Arc;

use vnr_adv2::transition::{self, Effect, Transition};
use vnr_core::{Canvas, FPS};

pub use vnr_adv2::transition::DEFAULT_WAIT_MS;

const SCREEN_W: usize = 800;
const SCREEN_H: usize = 600;

/// When each pixel of a 4 × 4 block turns to the new picture, by row
/// and column on screen. `XFade` (CPU module, `0x10001de0`) copies the
/// pixels of one rank per 16 of progress, rank 0 at 16; its buffers are
/// bottom-up, so its first row is the block's last.
pub const DISSOLVE: [[u8; 4]; 4] = [[15, 7, 13, 5], [3, 11, 1, 9], [12, 4, 14, 6], [0, 8, 2, 10]];

/// Whether the pixel at `x`, `y` shows the new picture at `level`
/// (0–256) of `XFade`.
pub fn dissolved(x: u32, y: u32, level: u32) -> bool {
    u32::from(DISSOLVE[(y % 4) as usize][(x % 4) as usize]) < level / 16
}

/// `out` = `old` dissolved into `new` at `level` (0–256).
pub fn dissolve(old: &Canvas, new: &Canvas, level: u32, out: &mut Canvas) {
    let size = |c: &Canvas| (c.width(), c.height());
    if size(old) != size(out) || size(new) != size(out) {
        out.blend_from(if level >= 256 { new } else { old }, 255);
        return;
    }
    out.mix(
        old,
        new,
        |x, y| if dissolved(x, y, level) { 256 } else { 0 },
    );
}

/// How effect 1 mixes the pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    /// `XFade`.
    Dissolve,
    /// `Effect` mode 5 (`0x10001c60`): the pictures mixed by
    /// `old × wa + new × wb`, `wb` = (level − 64) × 256 / 192 past 64 and
    /// `wa` the same of 256 − level (so the middle dims to two thirds),
    /// then cut into squares of min(level, 256 − level) / 8 + 1 pixels
    /// (at most 16; none at 1), each the colour of its top-left pixel.
    Mosaic,
    /// `Effect` mode 8 (`0x10002350`): the new picture slides in from 256
    /// pixels to the left, black behind it, mixed by level over the old.
    Slide,
}

impl Blend {
    /// The blend of a mode of effect 1.
    pub fn of_mode(mode: i32) -> Self {
        match mode {
            1 => Blend::Mosaic,
            5 => Blend::Slide,
            _ => Blend::Dissolve,
        }
    }

    /// `out` = `old` going to `new` at `level` (0–256).
    pub fn draw(self, old: &Canvas, new: &Canvas, level: u32, out: &mut Canvas) {
        let size = |c: &Canvas| (c.width(), c.height());
        if size(old) != size(out) || size(new) != size(out) || level == 0 || level >= 256 {
            out.blend_from(if level >= 256 { new } else { old }, 255);
            return;
        }
        match self {
            Blend::Dissolve => dissolve(old, new, level, out),
            Blend::Mosaic => mosaic(old, new, level, out),
            Blend::Slide => slide(old, new, level, out),
        }
    }
}

/// `Effect` mode 5.
fn mosaic(old: &Canvas, new: &Canvas, level: u32, out: &mut Canvas) {
    let weight = |l: u32| if l > 64 { (l - 64) * 256 / 192 } else { 0 };
    let (wa, wb) = (weight(256 - level), weight(level));
    let (a, b) = (old.rgba(), new.rgba());
    let w = out.width() as usize;
    let h = out.height() as usize;
    let o = out.rgba_mut();
    for i in (0..w * h * 4).step_by(4) {
        for c in 0..3 {
            let v = u32::from(a[i + c]) * wa + u32::from(b[i + c]) * wb;
            o[i + c] = (v.min(0xffff) >> 8) as u8;
        }
        o[i + 3] = 255;
    }
    let n = (level.min(256 - level) / 8 + 1).min(16) as usize;
    if n <= 1 {
        return;
    }
    for top in (0..h).step_by(n) {
        for left in (0..w).step_by(n) {
            let at = (top * w + left) * 4;
            let colour = [o[at], o[at + 1], o[at + 2]];
            for y in top..(top + n).min(h) {
                for x in left..(left + n).min(w) {
                    let i = (y * w + x) * 4;
                    o[i..i + 3].copy_from_slice(&colour);
                }
            }
        }
    }
}

/// `Effect` mode 8.
fn slide(old: &Canvas, new: &Canvas, level: u32, out: &mut Canvas) {
    let shift = (256 - level) as usize;
    let (a, b) = (old.rgba(), new.rgba());
    let w = out.width() as usize;
    let o = out.rgba_mut();
    for (i, px) in o.chunks_exact_mut(4).enumerate() {
        let x = i % w;
        for c in 0..3 {
            let moved = if x >= shift {
                b[(i - shift) * 4 + c]
            } else {
                0
            };
            let v = u32::from(a[i * 4 + c]) * (256 - level) + u32::from(moved) * level;
            px[c] = (v.min(0xffff) >> 8) as u8;
        }
        px[3] = 255;
    }
}

/// Progress step for a speed argument.
pub fn step(speed: i32) -> u32 {
    transition::step(speed)
}

/// A grey mask as tall as the screen.
#[derive(Debug, Clone)]
pub struct Mask {
    pub width: usize,
    /// One byte a pixel, top-down.
    pub gray: Vec<u8>,
}

impl Mask {
    /// The window offset this mask can take: its width less the screen's.
    fn travel(&self) -> i64 {
        self.width.saturating_sub(SCREEN_W) as i64
    }
}

/// A transition in progress.
#[derive(Debug, Clone)]
pub enum Wipe {
    Adv2(Transition),
    /// Effect 1, progress 0 → 256.
    Mix {
        blend: Blend,
        old: Canvas,
        start_frame: u64,
        step: u32,
        wait_ms: u32,
    },
    Welcome {
        old: Canvas,
        masks: Arc<[Mask; 2]>,
        start_frame: u64,
        /// Progress per wait period: 8 × the speed's step.
        step: u32,
        wait_ms: u32,
    },
}

impl Wipe {
    pub fn adv2(effect: Effect, old: Canvas, frame: u64, step: u32, wait_ms: u32) -> Self {
        Wipe::Adv2(Transition::new(effect, old, frame, step, wait_ms))
    }

    /// Effect 1 in mode 0: the dissolve.
    pub fn dissolve(old: Canvas, frame: u64, step: u32, wait_ms: u32) -> Self {
        Self::mix(Blend::Dissolve, old, frame, step, wait_ms)
    }

    /// Effect 1.
    pub fn mix(blend: Blend, old: Canvas, frame: u64, step: u32, wait_ms: u32) -> Self {
        Wipe::Mix {
            blend,
            old,
            start_frame: frame,
            step: step.max(1),
            wait_ms: wait_ms.max(1),
        }
    }

    pub fn welcome(
        masks: Arc<[Mask; 2]>,
        old: Canvas,
        frame: u64,
        step: u32,
        wait_ms: u32,
    ) -> Self {
        Wipe::Welcome {
            old,
            masks,
            start_frame: frame,
            step: step.max(1) * 8,
            wait_ms: wait_ms.max(1),
        }
    }

    fn progress(start_frame: u64, step: u32, wait_ms: u32, frame: u64) -> i64 {
        let ms = frame.saturating_sub(start_frame) * 1000 / FPS as u64;
        (ms * u64::from(step) / u64::from(wait_ms)).min(1 << 30) as i64
    }

    pub fn done(&self, frame: u64) -> bool {
        match self {
            Wipe::Adv2(t) => t.done(frame),
            Wipe::Mix {
                start_frame,
                step,
                wait_ms,
                ..
            } => Self::progress(*start_frame, *step, *wait_ms, frame) > 256,
            Wipe::Welcome {
                masks,
                start_frame,
                step,
                wait_ms,
                ..
            } => {
                let p = Self::progress(*start_frame, *step, *wait_ms, frame);
                p > masks[0].travel() + masks[1].travel()
            }
        }
    }

    /// Draws the state at `frame` into `out`, going from the old picture
    /// to `new`.
    pub fn draw(&self, new: &Canvas, out: &mut Canvas, frame: u64) {
        match self {
            Wipe::Adv2(t) => t.draw(new, out, frame),
            Wipe::Mix {
                blend,
                old,
                start_frame,
                step,
                wait_ms,
            } => {
                let p = Self::progress(*start_frame, *step, *wait_ms, frame);
                blend.draw(old, new, p.clamp(0, 256) as u32, out);
            }
            Wipe::Welcome {
                old,
                masks,
                start_frame,
                step,
                wait_ms,
            } => {
                let p = Self::progress(*start_frame, *step, *wait_ms, frame);
                let first = masks[0].travel();
                if p < first {
                    subtract(old, &masks[0], (first - p).clamp(0, first), out);
                } else {
                    let second = masks[1].travel();
                    subtract(new, &masks[1], (p - first).clamp(0, second), out);
                }
            }
        }
    }
}

/// `out` = `picture` − the mask's window from column `offset`
/// (`Effect` mode 9).
fn subtract(picture: &Canvas, mask: &Mask, offset: i64, out: &mut Canvas) {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    if (w, h) != (SCREEN_W, SCREEN_H) || mask.gray.len() < mask.width * SCREEN_H {
        out.blend_from(picture, 255);
        return;
    }
    let offset = offset as usize;
    let src = picture.rgba();
    let dst = out.rgba_mut();
    for y in 0..SCREEN_H {
        let row = &mask.gray[y * mask.width..(y + 1) * mask.width];
        for x in 0..SCREEN_W {
            let m = row.get(x + offset).copied().unwrap_or(255);
            let i = (y * SCREEN_W + x) * 4;
            for c in 0..3 {
                dst[i + c] = src[i + c].saturating_sub(m);
            }
            dst[i + 3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vnr_core::Color;

    #[test]
    fn the_dissolve_turns_one_pixel_a_block_every_sixteen() {
        let mut ranks: Vec<u8> = DISSOLVE.iter().flatten().copied().collect();
        ranks.sort();
        assert_eq!(ranks, (0..16).collect::<Vec<_>>());
        // The first pixel turns at 16, the bottom-left of each block.
        assert!(!dissolved(0, 3, 15));
        assert!(dissolved(0, 3, 16));
        assert!(dissolved(4, 7, 16));
        assert!(!dissolved(0, 0, 255));
        let count = |level| {
            (0..8)
                .flat_map(|y| (0..8).map(move |x| (x, y)))
                .filter(|&(x, y)| dissolved(x, y, level))
                .count()
        };
        assert_eq!(count(0), 0);
        assert_eq!(count(128), 8 * 4);
        assert_eq!(count(256), 64);
    }

    #[test]
    fn the_dissolve_ends_on_the_new_picture() {
        let mut old = Canvas::new(800, 600);
        old.clear(Color::rgb(200, 100, 50));
        let mut new = Canvas::new(800, 600);
        new.clear(Color::rgb(10, 20, 30));
        let wipe = Wipe::dissolve(old, 0, step(0), 15);
        let mut out = Canvas::new(800, 600);
        wipe.draw(&new, &mut out, 0);
        assert_eq!(out.pixel(0, 599), Color::rgb(200, 100, 50));
        // 16 of progress at 4 every 15 ms.
        let first = 60 * FPS as u64 / 1000 + 1;
        wipe.draw(&new, &mut out, first);
        assert_eq!(out.pixel(0, 599), Color::rgb(10, 20, 30));
        assert_eq!(out.pixel(1, 599), Color::rgb(200, 100, 50));
        let end = 970 * FPS as u64 / 1000 + 1;
        assert!(wipe.done(end));
        wipe.draw(&new, &mut out, end);
        assert_eq!(out.pixel(1, 599), Color::rgb(10, 20, 30));
    }

    fn put(canvas: &mut Canvas, x: usize, y: usize, rgb: [u8; 3]) {
        let i = (y * canvas.width() as usize + x) * 4;
        canvas.rgba_mut()[i..i + 3].copy_from_slice(&rgb);
    }

    #[test]
    fn the_mosaic_dims_and_squares_the_middle() {
        let mut old = Canvas::new(800, 600);
        old.clear(Color::rgb(240, 0, 0));
        let mut new = Canvas::new(800, 600);
        new.clear(Color::rgb(0, 0, 240));
        put(&mut new, 16, 16, [0, 240, 0]);
        let mut out = Canvas::new(800, 600);
        Blend::Mosaic.draw(&old, &new, 128, &mut out);
        // 85 / 256 of each; squares of 16 take their top-left pixel.
        assert_eq!(out.pixel(0, 0), Color::rgb(79, 0, 79));
        assert_eq!(out.pixel(31, 31), Color::rgb(79, 79, 0));
        assert_eq!(out.pixel(32, 31), Color::rgb(79, 0, 79));
        // Early on the old picture alone, dimmed, in squares of 5.
        Blend::Mosaic.draw(&old, &new, 32, &mut out);
        assert_eq!(out.pixel(0, 0), Color::rgb(199, 0, 0));
    }

    #[test]
    fn the_slide_comes_from_the_left() {
        let mut old = Canvas::new(800, 600);
        old.clear(Color::rgb(200, 200, 200));
        let mut new = Canvas::new(800, 600);
        new.clear(Color::rgb(0, 0, 0));
        put(&mut new, 0, 5, [255, 255, 255]);
        let mut out = Canvas::new(800, 600);
        Blend::Slide.draw(&old, &new, 192, &mut out);
        // The new picture's first column is 64 pixels in.
        assert_eq!(out.pixel(64, 5), Color::rgb(241, 241, 241));
        assert_eq!(out.pixel(63, 5), Color::rgb(50, 50, 50));
    }

    #[test]
    fn welcome_goes_through_black() {
        // Masks white on the left, black on the right.
        let mask = |width: usize| Mask {
            width,
            gray: (0..width * SCREEN_H)
                .map(|i| if i % width < width / 2 { 255 } else { 0 })
                .collect(),
        };
        let masks = Arc::new([mask(2600), mask(2600)]);
        let mut old = Canvas::new(800, 600);
        old.clear(Color::rgb(200, 100, 50));
        let mut new = Canvas::new(800, 600);
        new.clear(Color::rgb(10, 20, 30));
        let wipe = Wipe::welcome(masks, old, 0, 4, 15);
        let mut out = Canvas::new(800, 600);
        wipe.draw(&new, &mut out, 0);
        assert_eq!(out.pixel(0, 0), Color::rgb(200, 100, 50));
        // Halfway: the first mask's white part covers the screen.
        let half = (1800 * 15 / 32) * FPS as u64 / 1000;
        wipe.draw(&new, &mut out, half);
        assert_eq!(out.pixel(400, 300), Color::BLACK);
        assert!(!wipe.done(half));
        let end = (3600 * 15 / 32 + 30) * FPS as u64 / 1000;
        wipe.draw(&new, &mut out, end);
        assert_eq!(out.pixel(0, 0), Color::rgb(10, 20, 30));
        assert!(wipe.done(end));
    }
}
