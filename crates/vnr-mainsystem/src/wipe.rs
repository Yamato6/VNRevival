//! The transitions of `Fade` (`func_Fade`, `0x1001d450`), drawn from the
//! screen shown and the one that comes in.
//!
//! The three wipe modules all mix two pictures with a weight that runs
//! from 0 to 128 over the transition's time (`WipeBase.mod`):
//!
//! - `Wipe_Fade.mod`: the picture and a colour, `colour * k / 128 +
//!   picture * (128 - k) / 128` (`FUN_100010e0`); in or out.
//! - `Wipe_XFade.mod`: the old and the new picture, `new * 2k / 256 +
//!   old * (256 - 2k) / 256` (`FUN_100010f0`).
//! - `Wipe_AlphaFade.mod`: one byte of the mask (0..=128, see
//!   [`crate::assets::Assets::mask`]) per 4 × 4 block of the screen
//!   (`FUN_100011e0`); the new picture's weight is `ALPHA[(m + t) << s]`
//!   from `Wipe_ALPHA64.dll`'s table, 0 below index 0, `2 i` up to 128
//!   and 256 past it, with `t = progress - 128` held between -128 and
//!   `128 >> s`. `func_Fade` sets `s` to 2.
//!
//! `WipeBase.mod` (`0x100017c0`) hands each module the elapsed time over
//! the length, 0.0 to 1.0; the mask wipe's progress is that fraction
//! times `128 + (128 >> s)`, truncated (`Wipe_AlphaFade.mod` of Summer
//! Radish, `0x10001523`), so that the last pixels finish at the end.

use std::sync::Arc;

use vnr_core::{Canvas, Color};

use crate::stage::{HEIGHT, WIDTH};

/// A wipe mask: one value (0..=128) per 4 × 4 block, top-down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    pub width: u32,
    pub height: u32,
    pub values: Vec<u8>,
}

/// What mixes with what.
#[derive(Debug, Clone)]
pub enum Kind {
    /// The old picture into a colour.
    ToColor(Color),
    /// A colour into the new picture.
    FromColor(Color),
    Cross,
    /// Through a mask, with edge sharpness `s`.
    Mask(Arc<Mask>, u32),
}

/// A transition under way.
#[derive(Debug, Clone)]
pub struct Wipe {
    pub kind: Kind,
    pub old: Canvas,
    pub new: Canvas,
    /// Frame it started at, and its length in milliseconds.
    pub start: u64,
    pub ms: u64,
}

fn frames_to_ms(frames: u64) -> u64 {
    frames * 1000 / u64::from(vnr_core::FPS)
}

impl Wipe {
    pub fn new(kind: Kind, old: Canvas, new: Canvas, start: u64, ms: u32) -> Self {
        Self {
            kind,
            old,
            new,
            start,
            ms: u64::from(ms),
        }
    }

    fn elapsed_ms(&self, frame: u64) -> u64 {
        frames_to_ms(frame.saturating_sub(self.start))
    }

    pub fn done(&self, frame: u64) -> bool {
        self.elapsed_ms(frame) >= self.ms
    }

    /// The weight (0..=128) the plain wipes reach at `frame`.
    fn weight(&self, frame: u64) -> u32 {
        if self.ms == 0 {
            return 128;
        }
        (self.elapsed_ms(frame).min(self.ms) * 128 / self.ms) as u32
    }

    /// Draws the transition at `frame` on `out`.
    pub fn draw(&self, out: &mut Canvas, frame: u64) {
        let k = self.weight(frame);
        match &self.kind {
            Kind::ToColor(c) | Kind::FromColor(c) => {
                let (picture, k) = match self.kind {
                    Kind::ToColor(_) => (&self.old, k),
                    _ => (&self.new, 128 - k),
                };
                out.blend_from(picture, 255);
                let mut color = Canvas::new(WIDTH, HEIGHT);
                color.clear(*c);
                out.blend_from(&color, (k * 255 / 128) as u8);
            }
            Kind::Cross => out.mix(&self.old, &self.new, |_, _| (2 * k) as u16),
            Kind::Mask(mask, s) => {
                let s = *s;
                let top = 128 + (128 >> s);
                let progress = (self.elapsed_ms(frame).min(self.ms) * u64::from(top))
                    .checked_div(self.ms)
                    .map_or(top, |p| p as u32);
                let t = (progress as i32 - 128).clamp(-128, 128 >> s);
                out.mix(&self.old, &self.new, |x, y| {
                    let (mx, my) = ((x / 4).min(mask.width - 1), (y / 4).min(mask.height - 1));
                    let m = i32::from(mask.values[(my * mask.width + mx) as usize]);
                    mask_weight((m + t) << s)
                });
            }
        }
    }
}

/// `Wipe_ALPHA64`'s `GetAlpha` table at index `i`.
pub fn mask_weight(i: i32) -> u16 {
    (i.clamp(0, 128) * 2) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_alpha_table_ramps_over_128_steps() {
        assert_eq!(mask_weight(-5), 0);
        assert_eq!(mask_weight(0), 0);
        assert_eq!(mask_weight(64), 128);
        assert_eq!(mask_weight(128), 256);
        assert_eq!(mask_weight(1000), 256);
    }

    #[test]
    fn a_mask_wipe_ends_on_the_new_picture() {
        let mut old = Canvas::new(WIDTH, HEIGHT);
        old.clear(Color::BLACK);
        let mut new = Canvas::new(WIDTH, HEIGHT);
        new.clear(Color::WHITE);
        let mask = Arc::new(Mask {
            width: 200,
            height: 150,
            values: (0..200 * 150).map(|i| (i % 129) as u8).collect(),
        });
        let w = Wipe::new(Kind::Mask(mask, 2), old, new, 0, 500);
        let mut out = Canvas::new(WIDTH, HEIGHT);
        w.draw(&mut out, 0);
        assert_eq!(out.pixel(0, 0), Color::BLACK);
        w.draw(&mut out, 30);
        assert!(w.done(30));
        assert_eq!(out.pixel(799, 599), Color::WHITE);
        assert_eq!(out.pixel(0, 0), Color::WHITE);
    }
}
