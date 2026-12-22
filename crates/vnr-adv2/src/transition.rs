//! Screen transitions (`sys 40`).
//!
//! `sys 40 (type, mode, speed)` shows the staged scene through one of the
//! engine's effects (`0x410b30`, table at `0x791398`). Every effect runs
//! a progress value up by a speed-dependent step once per `GrpWipeWait`
//! milliseconds (`OF_ADV2.INI`, 15 by default):
//!
//! | speed | 0 | 1 | 2 | 3 | 4 |
//! |---|---|---|---|---|---|
//! | step | 4 | 8 | 2 | 16 | 1 |
//!
//! Implemented effects:
//!
//! * **0**: cut (`0x40e090`).
//! * **1**: cross-fade, progress 0 → 256 (`0x40e110`, the DLL's `XFade`).
//!   Its modes 1–4 are variants only drawn with a fast CPU module; the
//!   cross-fade is what slower machines show.
//! * **3**: "morning light" rule wipe (`0x40eba0`). The rule is
//!   `ASABASE.ALPF` (200 × 150, one value per 4 × 4 pixels; mode flag
//!   `0x400` mirrors it, `0x800` inverts it) plus a window of
//!   `ASAFLASH.ALPA` that slides diagonally as progress grows from −256 to
//!   128. A pixel shows `clamp(progress + rule, 0, 128) / 128` of the new
//!   picture (the DLL's `AlpBlend4` tables).
//! * **4**: rule wipe with `OVERFLOW.ALPM`, a full-size rule of light rays
//!   (`0x40ef60`, the DLL's `AlpBlend`; same flags, range and formula).
//!   The publisher logo at start-up uses it.
//! * **2**: patterned rule wipe (`0x40e6a0`), the scene change most
//!   scripts use (through `pmail.obj`'s functions `usr 2`–`6`). The low
//!   byte of the mode picks one of 50 rules ([`PATTERNS`], 200 × 150 like
//!   the morning rule; a missing one, like `AP00200`, is all zeros), the high byte one
//!   option, compared for equality: `0x100` and `0x200` blend with the
//!   DLL's `AlpBlend4S` and `AlpBlend4SS` instead of `AlpBlend4`, `0x400`
//!   mirrors the rule, `0x800` inverts it. The three blends share one
//!   weight table and differ in softness *d* (128, 64, 32): a pixel shows
//!   `clamp(progress + rule, 0, d) / d` of the new picture while progress
//!   runs from −256 to *d*.
//! * **7**: pans down a tall picture, `EVetc01a.IMG` (`0x410840`). The DVD
//!   does not ship it, and the engine then returns without drawing, so
//!   the game handles type 7 as doing nothing.
//! * **9**: shown as the cross-fade; the original's start-up notices
//!   (the only place it is used) look and time like one.
//!
//! Types 5, 6 and 8 are never used.
//!
//! Build 201 (Pleasure Box) adds [`Effect::Mosaic`], the cross-fade's
//! mode 1 there (`0x415100`).

use std::sync::Arc;

use vnr_core::{Canvas, FPS};

/// Progress steps per wait period, by speed (`0x40e2e8`).
const STEPS: [u32; 5] = [4, 8, 2, 16, 1];

/// Default `GrpWipeWait`.
pub const DEFAULT_WAIT_MS: u32 = 15;

/// Size of the rule pictures; each value covers 4 × 4 screen pixels.
const RULE_W: usize = 200;
const RULE_H: usize = 150;
const FLASH_W: usize = 250;
const FLASH_H: usize = 200;
const SCREEN_W: usize = 800;
const SCREEN_H: usize = 600;

/// Progress step for a speed argument; unknown speeds use the default
/// (as the jump table does).
pub fn step(speed: i32) -> u32 {
    usize::try_from(speed)
        .ok()
        .and_then(|s| STEPS.get(s))
        .copied()
        .unwrap_or(STEPS[0])
}

/// Rules of the patterned wipe (type 2), by the low byte of its mode
/// (`0x40e6a0`'s table); later values have none.
pub const PATTERNS: [&str; 50] = [
    "HART200.ALPF",
    "MARU200.ALPF",
    "SIMA200.ALPF",
    "STAR200.ALPF",
    "SURI200.ALPF",
    "SURI200R.ALPF",
    "TAKO200.ALPF",
    "PM00200.ALPF",
    "PM01200.ALPF",
    "PM02200.ALPF",
    "PM03200.ALPF",
    "PM04200.ALPF",
    "PM05200.ALPF",
    "PM06200.ALPF",
    "PM07200.ALPF",
    "PM08200.ALPF",
    "PM09200.ALPF",
    "PM10200.ALPF",
    "PM11200.ALPF",
    "PM12200.ALPF",
    "PM13200.ALPF",
    "PM14200.ALPF",
    "PM15200.ALPF",
    "PM16200.ALPF",
    "PM17200.ALPF",
    "PM18200.ALPF",
    "PM19200.ALPF",
    "PM20200.ALPF",
    "PM21200.ALPF",
    "PM22200.ALPF",
    "PM23200.ALPF",
    "PM24200.ALPF",
    "PM25200.ALPF",
    "PM26200.ALPF",
    "PM27200.ALPF",
    "PM28200.ALPF",
    "PM29200.ALPF",
    "PM30200.ALPF",
    "PM31200.ALPF",
    "PM32200.ALPF",
    "PM33200.ALPF",
    "PM34200.ALPF",
    "PM35200.ALPF",
    "PM36200.ALPF",
    "PM37200.ALPF",
    "PM38200.ALPF",
    "PM39200.ALPF",
    "PM40200.ALPF",
    "PM41200.ALPF",
    "AP00200.ALPF",
];

/// The rule file of a patterned wipe with this mode, if it names one.
pub fn pattern_file(mode: i32) -> Option<&'static str> {
    PATTERNS.get((mode & 0xff) as usize).copied()
}

/// Grey pictures the morning wipe is built from.
#[derive(Debug, Clone)]
pub struct MorningPictures {
    /// `ASABASE.ALPF`, 200 × 150, top-down.
    pub base: Vec<u8>,
    /// `ASAFLASH.ALPA`, 250 × 200, top-down.
    pub flash: Vec<u8>,
}

/// What a transition does.
#[derive(Debug, Clone)]
pub enum Effect {
    Cut,
    Fade,
    Morning {
        /// The rule before the flash is added (mirrored/inverted).
        rule: Vec<u8>,
        pictures: Arc<MorningPictures>,
    },
    /// A full-size rule (800 × 600), mirrored/inverted as asked.
    Rule(Vec<u8>),
    /// The patterned wipe: a 200 × 150 rule and its softness (the
    /// progress range over which one pixel changes: 128, 64 or 32).
    Pattern {
        rule: Vec<u8>,
        soft: i32,
    },
    /// Build 201's mosaic cross-fade: both pictures darken towards the
    /// middle, and the mix is drawn in square blocks that grow to 16
    /// pixels halfway and shrink again.
    Mosaic,
}

/// Applies the `sys 40` mode flags to a rule `width` values wide:
/// `0x400` mirrors it, `0x800` inverts it (`0x80 - value`).
fn apply_flags(rule: &mut [u8], width: usize, mode: i32) {
    if mode & 0x400 != 0 {
        for row in rule.chunks_exact_mut(width) {
            row.reverse();
        }
    }
    if mode & 0x800 != 0 {
        for v in rule {
            *v = 0x80u8.wrapping_sub(*v);
        }
    }
}

impl Effect {
    /// Progress at the start and the value it must exceed to finish.
    fn range(&self) -> (i32, i32) {
        match self {
            Effect::Cut => (0, 0),
            Effect::Fade | Effect::Mosaic => (0, 256),
            Effect::Morning { .. } | Effect::Rule(_) => (-256, 128),
            Effect::Pattern { soft, .. } => (-256, *soft),
        }
    }

    /// The patterned wipe for a `sys 40` mode, with the rule it names
    /// (`None`, or not 200 × 150: a blank rule, as the engine uses when
    /// it cannot load one).
    pub fn pattern(mode: i32, rule: Option<(u32, u32, Vec<u8>)>) -> Self {
        let mut rule = match rule {
            Some((w, h, rule))
                if (w as usize, h as usize) == (RULE_W, RULE_H)
                    && rule.len() == RULE_W * RULE_H =>
            {
                rule
            }
            _ => vec![0; RULE_W * RULE_H],
        };
        // One option at a time: the engine compares the whole high byte.
        let option = mode & 0xff00;
        let soft = match option {
            0x100 => 64,
            0x200 => 32,
            _ => 128,
        };
        if option == 0x400 || option == 0x800 {
            apply_flags(&mut rule, RULE_W, option);
        }
        Effect::Pattern { rule, soft }
    }

    /// A full-size rule wipe with the mode flags of `sys 40`; `None`
    /// unless `rule` is 800 × 600.
    pub fn rule(mode: i32, mut rule: Vec<u8>, width: u32, height: u32) -> Option<Self> {
        let size = (width as usize, height as usize);
        if size != (SCREEN_W, SCREEN_H) || rule.len() != SCREEN_W * SCREEN_H {
            return None;
        }
        apply_flags(&mut rule, SCREEN_W, mode);
        Some(Effect::Rule(rule))
    }

    /// The morning effect with the mode flags of `sys 40`.
    pub fn morning(mode: i32, pictures: Arc<MorningPictures>) -> Self {
        let mut rule = pictures.base.clone();
        apply_flags(&mut rule, RULE_W, mode);
        Effect::Morning { rule, pictures }
    }
}

/// A transition in progress from `old` to whatever is shown now.
#[derive(Debug, Clone)]
pub struct Transition {
    effect: Effect,
    old: Canvas,
    start_frame: u64,
    step: u32,
    wait_ms: u32,
}

impl Transition {
    pub fn new(effect: Effect, old: Canvas, start_frame: u64, step: u32, wait_ms: u32) -> Self {
        Self {
            effect,
            old,
            start_frame,
            step: step.max(1),
            wait_ms: wait_ms.max(1),
        }
    }

    /// Progress at `frame`.
    fn progress(&self, frame: u64) -> i32 {
        let ms = frame.saturating_sub(self.start_frame) * 1000 / FPS as u64;
        let (start, end) = self.effect.range();
        let gained = ms * u64::from(self.step) / u64::from(self.wait_ms);
        (i64::from(start) + gained.min(1 << 20) as i64).min(i64::from(end) + 1) as i32
    }

    pub fn effect(&self) -> &Effect {
        &self.effect
    }

    pub fn start_frame(&self) -> u64 {
        self.start_frame
    }

    /// Whether the transition has finished at `frame`.
    pub fn done(&self, frame: u64) -> bool {
        self.progress(frame) > self.effect.range().1
    }

    /// Frames from start to end.
    pub fn length(&self) -> u64 {
        let (start, end) = self.effect.range();
        let units = u64::from((end - start + 1).max(0) as u32);
        let ms = (units * u64::from(self.wait_ms)).div_ceil(u64::from(self.step));
        (ms * FPS as u64).div_ceil(1000)
    }

    /// Draws the transition state at `frame` into `out`, mixing the old
    /// picture with `new`.
    pub fn draw(&self, new: &Canvas, out: &mut Canvas, frame: u64) {
        let p = self.progress(frame);
        match &self.effect {
            Effect::Cut => out.blend_from(new, 255),
            Effect::Fade => {
                let k = p.clamp(0, 256) as u16;
                out.mix(&self.old, new, |_, _| k);
            }
            Effect::Morning { rule, pictures } => {
                let map = morning_map(rule, &pictures.flash, p);
                out.mix(&self.old, new, |x, y| {
                    let m = i32::from(small_rule_at(&map, x, y));
                    ((p + m).clamp(0, 128) * 2) as u16
                });
            }
            Effect::Pattern { rule, soft } => {
                let soft = (*soft).max(1);
                out.mix(&self.old, new, |x, y| {
                    let m = i32::from(small_rule_at(rule, x, y));
                    ((p + m).clamp(0, soft) * 256 / soft) as u16
                });
            }
            Effect::Rule(rule) => {
                out.mix(&self.old, new, |x, y| {
                    let m = i32::from(rule[y as usize * SCREEN_W + x as usize]);
                    ((p + m).clamp(0, 128) * 2) as u16
                });
            }
            Effect::Mosaic => mosaic(&self.old, new, out, p.clamp(0, 256)),
        }
    }
}

/// One step of the mosaic cross-fade at progress `p` (0–256,
/// `0x415100`). The new picture counts `(p − 64)·256/192` and the old one
/// `(192 − p)·256/192`, each nothing within 64 of its end; then every
/// block of `min(p, 256 − p)/8 + 1` pixels (1 to 16), from the top left,
/// takes the colour of its top-left pixel.
fn mosaic(old: &Canvas, new: &Canvas, out: &mut Canvas, p: i32) {
    let share = |q: i32| {
        if q <= 64 {
            0
        } else {
            ((q - 64) * 256 / 192) as u32
        }
    };
    let (keep, take) = (share(256 - p), share(p));
    let (w, h) = (out.width() as usize, out.height() as usize);
    let (a, b) = (old.rgba(), new.rgba());
    let pixels = out.rgba_mut();
    let block = ((p.min(256 - p) / 8 + 1).clamp(1, 16)) as usize;
    for by in (0..h).step_by(block) {
        for bx in (0..w).step_by(block) {
            let i = (by * w + bx) * 4;
            let mut colour = [0u8; 4];
            for c in 0..3 {
                let v = (u32::from(a[i + c]) * keep + u32::from(b[i + c]) * take) >> 8;
                colour[c] = v.min(255) as u8;
            }
            colour[3] = 255;
            for y in by..(by + block).min(h) {
                let row = y * w;
                for x in bx..(bx + block).min(w) {
                    pixels[(row + x) * 4..(row + x) * 4 + 4].copy_from_slice(&colour);
                }
            }
        }
    }
}

/// The value of a 200 × 150 rule for screen pixel `(x, y)` (one value
/// per 4 × 4 pixels).
fn small_rule_at(rule: &[u8], x: u32, y: u32) -> u8 {
    rule[(y as usize / 4).min(RULE_H - 1) * RULE_W + (x as usize / 4).min(RULE_W - 1)]
}

/// The rule for progress `p`: `rule` plus the part of the flash picture
/// that has slid into view, saturating (`0x40ed90`).
fn morning_map(rule: &[u8], flash: &[u8], p: i32) -> Vec<u8> {
    let s = ((p + 256).max(0) / 8) as usize;
    let mut map = rule.to_vec();
    if flash.len() < FLASH_W * FLASH_H || rule.len() < RULE_W * RULE_H {
        return map;
    }
    for y in 0..RULE_H {
        // The engine works on bottom-up rows; in top-down terms the window
        // starts 50 - s rows down and 47 - s columns in.
        let Some(fy) = (y + 50).checked_sub(s) else {
            continue;
        };
        if fy >= FLASH_H {
            continue;
        }
        for x in 0..RULE_W {
            let Some(fx) = (x + 47).checked_sub(s) else {
                continue;
            };
            let v = &mut map[y * RULE_W + x];
            *v = v.saturating_add(flash[fy * FLASH_W + fx]);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use vnr_core::Color;

    fn canvas(color: Color) -> Canvas {
        let mut c = Canvas::new(800, 600);
        c.clear(color);
        c
    }

    #[test]
    fn steps_follow_the_engine_table() {
        assert_eq!(step(0), 4);
        assert_eq!(step(2), 2);
        assert_eq!(step(4), 1);
        assert_eq!(step(9), 4);
    }

    #[test]
    fn fade_takes_the_engine_time() {
        let t = Transition::new(Effect::Fade, canvas(Color::BLACK), 0, step(0), 15);
        // 257 units of progress, 4 per 15 ms: just under a second.
        assert_eq!(t.length(), 58);
        assert!(!t.done(57));
        assert!(t.done(58));
        let mut out = canvas(Color::BLACK);
        t.draw(&canvas(Color::WHITE), &mut out, 29);
        let mid = out.pixel(0, 0).r;
        assert!((120..=135).contains(&mid), "{mid}");
    }

    #[test]
    fn morning_wipe_starts_old_and_ends_new() {
        let pictures = Arc::new(MorningPictures {
            base: (0..RULE_W * RULE_H).map(|i| (i % 129) as u8).collect(),
            flash: vec![0; FLASH_W * FLASH_H],
        });
        let t = Transition::new(
            Effect::morning(0, pictures),
            canvas(Color::BLACK),
            0,
            step(3),
            15,
        );
        let new = canvas(Color::WHITE);
        let mut out = canvas(Color::BLACK);
        t.draw(&new, &mut out, 0);
        assert_eq!(out.pixel(400, 300).r, 0);
        t.draw(&new, &mut out, t.length());
        assert_eq!(out.pixel(400, 300).r, 255);
        assert!(t.done(t.length()));
    }

    #[test]
    fn full_rules_need_the_screen_size() {
        assert!(Effect::rule(0, vec![0; 10], 5, 2).is_none());
        let rule = Effect::rule(
            0x400,
            (0..800 * 600).map(|i| (i % 800 / 8) as u8).collect(),
            800,
            600,
        );
        let Some(Effect::Rule(rule)) = rule else {
            panic!("not a rule")
        };
        assert_eq!(rule[0], 99);
        let t = Transition::new(Effect::Rule(rule), canvas(Color::BLACK), 0, step(0), 15);
        let mut out = canvas(Color::BLACK);
        t.draw(&canvas(Color::WHITE), &mut out, t.length() / 2);
        // Bright rule values (left, after mirroring) change first.
        assert!(out.pixel(0, 0).r > out.pixel(799, 0).r);
    }

    #[test]
    fn patterns_follow_the_engine_table() {
        assert_eq!(pattern_file(0), Some("HART200.ALPF"));
        assert_eq!(pattern_file(0x200 | 21), Some("PM14200.ALPF"));
        assert_eq!(pattern_file(49), Some("AP00200.ALPF"));
        assert_eq!(pattern_file(50), None);
    }

    #[test]
    fn pattern_options_set_softness_and_flags() {
        let mut base = vec![0; RULE_W * RULE_H];
        base[0] = 100;
        let pattern = |mode| match Effect::pattern(mode, Some((200, 150, base.clone()))) {
            Effect::Pattern { rule, soft } => (rule, soft),
            _ => unreachable!(),
        };
        assert_eq!(pattern(0x200 | 5).1, 32);
        assert_eq!(pattern(0x100).1, 64);
        let (rule, soft) = pattern(0x400);
        assert_eq!((soft, rule[RULE_W - 1], rule[0]), (128, 100, 0));
        assert_eq!(pattern(0x800).0[1], 128);
        // Options are not combined: 0x500 is none of them.
        let (rule, soft) = pattern(0x500);
        assert_eq!((soft, rule[0]), (128, 100));
        let Effect::Pattern { rule, .. } = Effect::pattern(0, Some((5, 5, vec![1; 25]))) else {
            unreachable!()
        };
        assert!(rule.iter().all(|&v| v == 0));
    }

    #[test]
    fn pattern_wipe_changes_bright_values_first() {
        let rule: Vec<u8> = (0..RULE_W * RULE_H)
            .map(|i| if i % RULE_W < 100 { 128 } else { 0 })
            .collect();
        for mode in [0, 0x100, 0x200] {
            let effect = Effect::pattern(mode, Some((200, 150, rule.clone())));
            let t = Transition::new(effect, canvas(Color::BLACK), 0, step(0), 15);
            let new = canvas(Color::WHITE);
            let mut out = canvas(Color::BLACK);
            t.draw(&new, &mut out, 0);
            assert_eq!(out.pixel(0, 0).r, 0);
            t.draw(&new, &mut out, t.length() / 2);
            assert!(out.pixel(0, 0).r > out.pixel(799, 0).r);
            t.draw(&new, &mut out, t.length());
            assert_eq!((out.pixel(0, 0).r, out.pixel(799, 599).r), (255, 255));
            assert!(t.done(t.length()));
        }
        // Softer blends end sooner.
        let length = |mode| {
            let effect = Effect::pattern(mode, None);
            Transition::new(effect, canvas(Color::BLACK), 0, step(0), 15).length()
        };
        assert!(length(0) > length(0x100) && length(0x100) > length(0x200));
    }

    #[test]
    fn mosaic_darkens_in_blocks_and_ends_new() {
        let old = canvas(Color::WHITE);
        let mut new = canvas(Color::BLACK);
        new.fill_rect(0, 0, 1, 1, Color::WHITE);
        let t = Transition::new(Effect::Mosaic, old.clone(), 0, step(0), 15);
        assert_eq!(t.length(), 58);
        let mut out = canvas(Color::BLACK);
        // Start: the old picture alone, one-pixel blocks.
        t.draw(&new, &mut out, 0);
        assert_eq!(out.pixel(5, 5).r, 255);
        // Halfway: both count 85/256, blocks of 16 take their top left.
        mosaic(&old, &new, &mut out, 128);
        assert_eq!(out.pixel(0, 0).r, 169);
        assert_eq!(out.pixel(15, 15).r, 169);
        assert_eq!(out.pixel(16, 0).r, 84);
        // The end: the new picture.
        mosaic(&old, &new, &mut out, 256);
        assert_eq!((out.pixel(0, 0).r, out.pixel(1, 0).r), (255, 0));
    }

    #[test]
    fn morning_flags_mirror_and_invert() {
        let mut base = vec![0; RULE_W * RULE_H];
        base[0] = 100;
        let pictures = Arc::new(MorningPictures {
            base,
            flash: vec![],
        });
        let Effect::Morning { rule, .. } = Effect::morning(0x400 | 0x800, pictures) else {
            unreachable!()
        };
        assert_eq!(rule[RULE_W - 1], 28);
        assert_eq!(rule[0], 128);
    }
}
