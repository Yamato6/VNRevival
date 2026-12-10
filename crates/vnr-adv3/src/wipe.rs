//! Screen transitions (`sys 40`, `screen_transition_effect` at
//! `0x413c69`).
//!
//! The effects are ADV2's (`vnr_adv2::transition`): the same table, the
//! same progress steps by speed (4, 8, 2, 16, 1) every `GrpWipeWait`
//! milliseconds, the same blends of the CPU module. Snow Radish uses:
//!
//! * **0**: cut.
//! * **1**: cross-fade (`0x413e53`); modes 1 and 5 pick patterned blends
//!   of the CPU module (`Effect` modes 5 and 8, 6 uses), shown as the
//!   plain cross-fade.
//! * **2**: patterned rule wipe with the `.ALPF` rules (`0x4150ce`), as
//!   ADV2's type 2.
//! * **11**: a sticker animation (`STKGR1a`–`8l`, `0x4142c4`), used once;
//!   shown as the cross-fade.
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

    fn welcome_progress(start_frame: u64, step: u32, wait_ms: u32, frame: u64) -> i64 {
        let ms = frame.saturating_sub(start_frame) * 1000 / FPS as u64;
        (ms * u64::from(step) / u64::from(wait_ms)).min(1 << 30) as i64
    }

    pub fn done(&self, frame: u64) -> bool {
        match self {
            Wipe::Adv2(t) => t.done(frame),
            Wipe::Welcome {
                masks,
                start_frame,
                step,
                wait_ms,
                ..
            } => {
                let p = Self::welcome_progress(*start_frame, *step, *wait_ms, frame);
                p > masks[0].travel() + masks[1].travel()
            }
        }
    }

    /// Draws the state at `frame` into `out`, going from the old picture
    /// to `new`.
    pub fn draw(&self, new: &Canvas, out: &mut Canvas, frame: u64) {
        match self {
            Wipe::Adv2(t) => t.draw(new, out, frame),
            Wipe::Welcome {
                old,
                masks,
                start_frame,
                step,
                wait_ms,
            } => {
                let p = Self::welcome_progress(*start_frame, *step, *wait_ms, frame);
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
