//! Screen transitions (`transition effect, speed`, `Cmd_Transition`
//! `0x409bd0`; stepped by `0x40b860`).
//!
//! The command turns *effect* into an internal code:
//!
//! | effect | code | effect |
//! |---|---|---|
//! | 0 | — | cut |
//! | 1 | 0 | crossfade |
//! | 2, 4/5, 8/9, 16/17, 20/21, 24/25, 28/29 | 4 (even) / 5 (odd) | `.ALPF` mask wipe |
//! | 7 | 100 | `SURI800.ALPM` threshold wipe |
//! | 0x40 / 0x41 / 0x42 / 0x43 | 0xC9 / 200 / 0xCB / 0xCA | from black / to black / from white / to white |
//!
//! With `Config17` = 0 (no smooth effects) the masks become code 99, a
//! 16-step 4 × 4 ordered dither (`0x410260`), and 0x40–0x43 become
//! 0xD3/0xD2/0xD5/0xD4, a 4-step 2 × 2 dither to or from a black or
//! white picture (`0x410340`).
//!
//! *speed* 0–4 means 0, 1, −1, 2, −2, plus `3 − Config04`, clamped to
//! −2…2 (`0x40c1b0`); the base duration is 1 000, 500, 250, 2 000 or
//! 4 000 ms for 0, 1, 2, −1, −2. The dithers take one step every 63, 126
//! or 251 ms instead (speeds 0 and 2, ±1, −2).

use std::sync::Arc;

use vnr_core::{Canvas, Color, FPS};

/// One value of an `.ALPF` covers 4 × 4 pixels.
const ALPF_W: usize = 200;
const ALPF_H: usize = 150;
const SCREEN_W: usize = 800;

/// The mask of each mask effect, by `effect >> 2` (`SIMA` for 2 only).
const MASKS: [(i32, &str); 7] = [
    (2, "SIMA200"),
    (4, "SURI200"),
    (8, "SURI200R"),
    (16, "HART200"),
    (20, "TAKO200"),
    (24, "STAR200"),
    (28, "MARU200"),
];

/// Cells of the 4 × 4 dither, step by step, as `(y % 4, x % 4)` from the
/// top (`0x410260`'s table works on bottom-up rows).
const DITHER4: [(usize, usize); 16] = [
    (3, 0),
    (1, 2),
    (3, 2),
    (1, 0),
    (2, 1),
    (0, 3),
    (2, 3),
    (0, 1),
    (3, 1),
    (1, 3),
    (3, 3),
    (1, 1),
    (2, 0),
    (0, 2),
    (2, 2),
    (0, 0),
];

/// Cells of the 2 × 2 dither (`0x410340`), as `(y % 2, x % 2)`.
const DITHER2: [(usize, usize); 4] = [(1, 0), (0, 1), (1, 1), (0, 0)];

/// What a transition does, before the masks are loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Code {
    /// Shows the new scene at once; then fills it with a colour, if any
    /// (effects 0x41 and 0x43 without a duration).
    Cut(Option<u32>),
    /// Code 0.
    Fade,
    /// Codes 4 (`hard` = false) and 5: an `.ALPF` wipe.
    Mask { name: &'static str, hard: bool },
    /// Code 100: `SURI800.ALPM`.
    Threshold,
    /// Codes 200–0xCB: the new scene darkened or lightened; `into`: from
    /// the scene to the colour, which then stays.
    Tint { white: bool, into: bool },
    /// Code 99.
    Dither,
    /// Codes 0xD2–0xD5.
    DitherTint { white: bool, into: bool },
}

/// The code of `effect`, with `smooth` = `Config17` ≠ 0 and `instant`
/// when `Config04` = 0; `None` for effects that do nothing.
pub fn code(effect: i32, smooth: bool, instant: bool) -> Option<Code> {
    let tint = |white: bool, into: bool| {
        if instant {
            Code::Cut(into.then_some(if white { 0xFF_FFFF } else { 0 }))
        } else if smooth {
            Code::Tint { white, into }
        } else {
            Code::DitherTint { white, into }
        }
    };
    let code = match effect {
        0x40 => tint(false, false),
        0x41 => tint(false, true),
        0x42 => tint(true, false),
        0x43 => tint(true, true),
        _ if effect == 0 || instant => Code::Cut(None),
        // Without `Config17` every effect below 0x40 is the dither, and
        // the others do nothing (`Cmd_Transition` `0x409bd0`).
        _ if !smooth => {
            if effect < 0x40 {
                Code::Dither
            } else {
                return None;
            }
        }
        1 => Code::Fade,
        7 => Code::Threshold,
        _ => {
            let &(_, name) = MASKS
                .iter()
                .find(|&&(e, _)| e == effect || (e != 2 && e + 1 == effect))?;
            Code::Mask {
                name,
                hard: effect % 2 == 1,
            }
        }
    };
    Some(code)
}

/// The engine speed (−2…2) for a script `speed` and `Config04`.
pub fn speed(speed: i32, config04: i32) -> i32 {
    let base = match speed {
        1 => 1,
        2 => -1,
        3 => 2,
        4 => -2,
        _ => 0,
    };
    (base + 3 - config04).clamp(-2, 2)
}

/// Base duration in milliseconds of an engine speed.
pub fn duration(speed: i32) -> u32 {
    match speed {
        1 => 500,
        2 => 250,
        -1 => 2000,
        -2 => 4000,
        _ => 1000,
    }
}

/// Milliseconds per step of the dithers.
pub fn dither_step(speed: i32) -> u32 {
    match speed {
        1 | -1 => 126,
        -2 => 251,
        _ => 63,
    }
}

/// A transition ready to run, its masks loaded.
#[derive(Debug, Clone)]
pub enum Effect {
    Cut(Option<u32>),
    Fade,
    Mask { mask: Arc<Vec<u8>>, hard: bool },
    Threshold(Arc<Vec<u8>>),
    Tint { white: bool, into: bool },
    Dither,
    DitherTint { white: bool, into: bool },
}

impl Effect {
    /// Loads what `code` needs through `mask(name, ext)`; a missing mask
    /// gives a crossfade.
    pub fn load(code: Code, mut mask: impl FnMut(&str, &str) -> Option<Arc<Vec<u8>>>) -> Self {
        match code {
            Code::Cut(c) => Effect::Cut(c),
            Code::Fade => Effect::Fade,
            Code::Mask { name, hard } => match mask(name, "ALPF") {
                Some(mask) if mask.len() >= ALPF_W * ALPF_H => Effect::Mask { mask, hard },
                _ => Effect::Fade,
            },
            Code::Threshold => match mask("SURI800", "ALPM") {
                Some(mask) if mask.len() >= SCREEN_W * 600 => Effect::Threshold(mask),
                _ => Effect::Fade,
            },
            Code::Tint { white, into } => Effect::Tint { white, into },
            Code::Dither => Effect::Dither,
            Code::DitherTint { white, into } => Effect::DitherTint { white, into },
        }
    }
}

fn tint_colour(white: bool) -> Color {
    if white { Color::WHITE } else { Color::BLACK }
}

/// A transition in progress from `old` to a new scene.
#[derive(Debug, Clone)]
pub struct Transition {
    effect: Effect,
    old: Canvas,
    start_frame: u64,
    speed: i32,
}

impl Transition {
    /// `speed` is the engine speed (see [`speed`]).
    pub fn new(effect: Effect, old: Canvas, start_frame: u64, speed: i32) -> Self {
        let mut old = old;
        if let Effect::DitherTint { white, into: false } = effect {
            old.clear(tint_colour(white));
        }
        Self {
            effect,
            old,
            start_frame,
            speed,
        }
    }

    fn ms(&self, frame: u64) -> u64 {
        frame.saturating_sub(self.start_frame) * 1000 / u64::from(FPS)
    }

    /// Total length in milliseconds.
    pub fn length_ms(&self) -> u64 {
        let d = u64::from(duration(self.speed));
        match self.effect {
            Effect::Cut(_) => 0,
            Effect::Dither => 16 * u64::from(dither_step(self.speed)),
            Effect::DitherTint { .. } => 4 * u64::from(dither_step(self.speed)),
            // Code 4 reaches 128 at D; code 5 reaches 64 at D·320/320.
            _ => d,
        }
    }

    pub fn done(&self, frame: u64) -> bool {
        self.ms(frame) >= self.length_ms()
    }

    /// The colour the scene becomes once the transition ends (codes 200
    /// and 0xCA, 0xD2 and 0xD4, and their cuts).
    pub fn leaves(&self) -> Option<Color> {
        match self.effect {
            Effect::Cut(c) => c.map(crate::scene::rgb),
            Effect::Tint { white, into: true } | Effect::DitherTint { white, into: true } => {
                Some(tint_colour(white))
            }
            _ => None,
        }
    }

    /// Draws the state at `frame` into `out`, mixing the old picture with
    /// `new`.
    pub fn draw(&self, new: &Canvas, out: &mut Canvas, frame: u64) {
        let t = self.ms(frame).min(self.length_ms()) as i64;
        let d = i64::from(duration(self.speed));
        match &self.effect {
            Effect::Cut(_) => out.blend_from(new, 255),
            Effect::Fade => {
                let l = (128 * t / d).clamp(0, 128) as u16;
                out.mix(&self.old, new, |_, _| l * 2);
            }
            Effect::Mask { mask, hard } => {
                let (scale, top) = if *hard { (320, 64) } else { (384, 128) };
                let l = (scale * t / d - 256).min(top);
                out.mix(&self.old, new, |x, y| {
                    let m = i64::from(
                        mask[(y as usize / 4).min(ALPF_H - 1) * ALPF_W
                            + (x as usize / 4).min(ALPF_W - 1)],
                    );
                    let w = if *hard { 2 * (m + l) } else { m + l };
                    (w.clamp(0, 128) * 2) as u16
                });
            }
            Effect::Threshold(mask) => {
                let l = (128 * t / d).clamp(0, 128);
                out.mix(&self.old, new, |x, y| {
                    let m = i64::from(mask[y as usize * SCREEN_W + x as usize]);
                    if m >= 128 - l { 256 } else { 0 }
                });
            }
            Effect::Tint { white, into } => {
                let v = (255 * t / d).clamp(0, 255) as i32;
                let v = if *into { v } else { 255 - v };
                tint(new, out, if *white { v } else { -v });
            }
            Effect::Dither => {
                let steps = self.dither_steps(t, 16);
                dither(&self.old, new, out, 4, &DITHER4[..steps]);
            }
            Effect::DitherTint { white, into } => {
                let steps = self.dither_steps(t, 4);
                if *into {
                    let mut colour = Canvas::new(new.width(), new.height());
                    colour.clear(tint_colour(*white));
                    dither(&self.old, &colour, out, 2, &DITHER2[..steps]);
                } else {
                    dither(&self.old, new, out, 2, &DITHER2[..steps]);
                }
            }
        }
    }

    fn dither_steps(&self, t: i64, max: usize) -> usize {
        ((t / i64::from(dither_step(self.speed))) as usize).min(max)
    }
}

/// `new` plus `v` on every channel, saturating (`0x410ed0`).
fn tint(new: &Canvas, out: &mut Canvas, v: i32) {
    for (d, s) in out
        .rgba_mut()
        .chunks_exact_mut(4)
        .zip(new.rgba().chunks_exact(4))
    {
        for c in 0..3 {
            d[c] = (i32::from(s[c]) + v).clamp(0, 255) as u8;
        }
        d[3] = 255;
    }
}

/// `old` with the pixels in the given cells of every `n × n` block taken
/// from `new`.
fn dither(old: &Canvas, new: &Canvas, out: &mut Canvas, n: usize, cells: &[(usize, usize)]) {
    let mut on = [[false; 4]; 4];
    for &(y, x) in cells {
        on[y][x] = true;
    }
    let w = out.width() as usize;
    let (o, s) = (old.rgba(), new.rgba());
    for (i, d) in out.rgba_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % w, i / w);
        let src = if on[y % n][x % n] { s } else { o };
        d.copy_from_slice(&src[i * 4..i * 4 + 4]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(color: Color) -> Canvas {
        let mut c = Canvas::new(800, 600);
        c.clear(color);
        c
    }

    #[test]
    fn effects_map_to_codes() {
        assert_eq!(code(0, true, false), Some(Code::Cut(None)));
        assert_eq!(code(1, true, false), Some(Code::Fade));
        assert_eq!(
            code(21, true, false),
            Some(Code::Mask {
                name: "TAKO200",
                hard: true
            })
        );
        assert_eq!(
            code(2, true, false),
            Some(Code::Mask {
                name: "SIMA200",
                hard: false
            })
        );
        assert_eq!(code(3, true, false), None);
        assert_eq!(code(20, false, false), Some(Code::Dither));
        assert_eq!(code(1, false, false), Some(Code::Dither));
        assert_eq!(code(3, false, false), Some(Code::Dither));
        assert_eq!(code(0x44, false, false), None);
        assert_eq!(
            code(0x41, false, false),
            Some(Code::DitherTint {
                white: false,
                into: true
            })
        );
        assert_eq!(code(0x43, true, true), Some(Code::Cut(Some(0xFF_FFFF))));
        assert_eq!(code(1, true, true), Some(Code::Cut(None)));
    }

    #[test]
    fn speeds_follow_the_config() {
        assert_eq!(speed(0, 3), 0);
        assert_eq!(speed(4, 3), -2);
        assert_eq!(speed(3, 1), 2);
        assert_eq!(speed(2, 5), -2);
        assert_eq!(duration(speed(1, 3)), 500);
    }

    #[test]
    fn fades_run_from_old_to_new() {
        let t = Transition::new(Effect::Fade, canvas(Color::BLACK), 0, 0);
        let new = canvas(Color::WHITE);
        let mut out = canvas(Color::BLACK);
        t.draw(&new, &mut out, 30);
        let mid = out.pixel(0, 0).r;
        assert!((120..=135).contains(&mid), "{mid}");
        assert!(!t.done(59));
        assert!(t.done(60));
        t.draw(&new, &mut out, 60);
        assert_eq!(out.pixel(0, 0).r, 255);
    }

    #[test]
    fn masks_change_bright_values_first() {
        let mask: Vec<u8> = (0..ALPF_W * ALPF_H)
            .map(|i| if i % ALPF_W < 100 { 128 } else { 0 })
            .collect();
        for hard in [false, true] {
            let effect = Effect::Mask {
                mask: Arc::new(mask.clone()),
                hard,
            };
            let t = Transition::new(effect, canvas(Color::BLACK), 0, 0);
            let new = canvas(Color::WHITE);
            let mut out = canvas(Color::BLACK);
            t.draw(&new, &mut out, 0);
            assert_eq!(out.pixel(0, 0).r, 0);
            t.draw(&new, &mut out, 30);
            assert!(out.pixel(0, 0).r > out.pixel(799, 0).r);
            t.draw(&new, &mut out, 60);
            assert_eq!((out.pixel(0, 0).r, out.pixel(799, 599).r), (255, 255));
        }
    }

    #[test]
    fn tints_fade_through_colours() {
        let t = Transition::new(
            Effect::Tint {
                white: false,
                into: true,
            },
            canvas(Color::BLACK),
            0,
            0,
        );
        let new = canvas(Color::rgb(200, 200, 200));
        let mut out = canvas(Color::BLACK);
        t.draw(&new, &mut out, 0);
        assert_eq!(out.pixel(0, 0).r, 200);
        t.draw(&new, &mut out, 60);
        assert_eq!(out.pixel(0, 0).r, 0);
        assert_eq!(t.leaves(), Some(Color::BLACK));
    }

    #[test]
    fn dithers_reveal_every_cell() {
        let mut seen = [[false; 4]; 4];
        for &(y, x) in &DITHER4 {
            seen[y][x] = true;
        }
        assert!(seen.iter().flatten().all(|&s| s));
        let t = Transition::new(Effect::Dither, canvas(Color::BLACK), 0, 0);
        assert_eq!(t.length_ms(), 16 * 63);
        let new = canvas(Color::WHITE);
        let mut out = canvas(Color::BLACK);
        // One step (63 ms) in: only cell (3, 0) of each block.
        t.draw(&new, &mut out, 4);
        assert_eq!(out.pixel(0, 3).r, 255);
        assert_eq!(out.pixel(0, 0).r, 0);
        t.draw(&new, &mut out, 61);
        assert_eq!(out.pixel(1, 1).r, 255);
    }
}
