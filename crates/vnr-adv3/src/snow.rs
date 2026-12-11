//! The opening's falling snow (`sys dd`, `slideshow_screen`, `0x43d327`).
//!
//! The screen the script left (`usr 56` with picture 81) stays under two
//! groups of flakes: up to 20 falling two steps a tick and up to 40 one
//! step a tick (`FUN_0043d240`), one more of each every 30 ticks. A tick
//! is 48 ms. After 10 of those 30-tick periods the screen fades to
//! `logo00.evd` over 60 ticks and voice `V0310000` says the title; after
//! 15 it fades back, and after 20 the snow stops. Any key or click ends it.
//!
//! A flake (`FUN_0043d013`) is `snow09.chd` or `snow11.chd` at random,
//! with a random x in -400..400 and a random path: one of
//! `sline01`-`03.snw` (u32 at 8 = steps, then from 12 an i32 x offset per
//! step). Step `t` draws it at x + offset, y = t - 14 (`snow09`) or
//! t - 15 (`snow11`), its sprite's corner there (`FUN_0043d155`). Past
//! the last step a new flake starts at the top.

use std::sync::Arc;

use vnr_core::{Canvas, Color};

use crate::assets::{Assets, Placed};

/// Milliseconds per tick (the loop waits `0x30`).
pub const TICK_MS: u64 = 48;
/// Ticks per period, and periods to the logo, back, and the end.
const PERIOD: u32 = 30;
const TO_LOGO: u32 = 10;
const BACK: u32 = 15;
const END: u32 = 20;
/// Ticks of each fade (`range / 0x78` twice a tick).
const FADE: u32 = 60;
/// Steps per tick and most flakes, by group.
const SPEED: [usize; 2] = [2, 1];
const MOST: [usize; 2] = [20, 40];
/// The path of each of the ten draws.
const PATHS: [usize; 10] = [0, 1, 2, 0, 1, 2, 0, 1, 2, 0];
pub const VOICE: &str = "V0310000";

/// What the snow is drawn with.
pub struct Art {
    /// Flake sprites, with where their corner is in the placed picture.
    flakes: [Option<(Placed, i32, i32)>; 2],
    paths: [Vec<i32>; 3],
    logo: Canvas,
}

impl Art {
    pub fn load(assets: &mut Assets) -> Arc<Self> {
        let mut flake = |name: &str| {
            let p = assets.picture(name)?;
            let (x, y) = assets.origin(name)?;
            Some((p, x, y))
        };
        let flakes = [flake("snow09.CHD"), flake("snow11.CHD")];
        let mut path = |name: &str| {
            let data = assets.data(name).unwrap_or_default();
            let word = |at: usize| {
                data.get(at..at + 4)
                    .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            };
            let steps = word(8).unwrap_or(0).max(0) as usize;
            (0..steps).map_while(|i| word(12 + i * 4)).collect()
        };
        let paths = [
            path("sline01.SNW"),
            path("sline02.SNW"),
            path("sline03.SNW"),
        ];
        let mut logo = Canvas::new(crate::stage::WIDTH, crate::stage::HEIGHT);
        logo.clear(Color::BLACK);
        if let Some(p) = assets.picture("logo00.evd") {
            logo.draw(&p.sprite, p.x, p.y, 255);
        }
        Arc::new(Self {
            flakes,
            paths,
            logo,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Flake {
    alive: bool,
    /// 0 `snow09`, 1 `snow11`.
    kind: usize,
    x: i32,
    step: usize,
    path: usize,
}

/// What lies under the flakes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Base {
    Screen,
    Logo,
    /// The screen to the logo (or back), `level` of [`FADE`].
    Fade {
        to_logo: bool,
        level: u32,
    },
}

/// The snow as it falls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snow {
    groups: [Vec<Flake>; 2],
    counts: [usize; 2],
    tick: u32,
    periods: u32,
    /// 0 before the logo, 1 on it, 2 after.
    phase: u8,
    level: u32,
    base: Base,
    /// Where the flakes are drawn this tick: kind, x, y.
    drawn: Vec<(usize, i32, i32)>,
    seed: u32,
    pub done: bool,
}

impl Snow {
    pub fn new(seed: u32) -> Self {
        let mut snow = Self {
            groups: [Vec::new(), Vec::new()],
            counts: [1, 1],
            tick: 0,
            periods: 0,
            phase: 0,
            level: 0,
            base: Base::Screen,
            drawn: Vec::new(),
            seed: seed.max(1),
            done: false,
        };
        for g in 0..2 {
            for _ in 0..MOST[g] {
                let f = snow.flake();
                snow.groups[g].push(f);
            }
        }
        snow
    }

    fn random(&mut self) -> u32 {
        // xorshift32
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        x >> 1
    }

    fn flake(&mut self) -> Flake {
        let kind = (self.random() & 1) as usize;
        let path = PATHS[(self.random() % 10) as usize];
        let x = (self.random() % 800) as i32 - 400;
        Flake {
            alive: true,
            kind,
            x,
            step: 0,
            path,
        }
    }

    /// One tick. Returns whether the voice starts now.
    pub fn step(&mut self, art: &Art) -> bool {
        let mut voice = false;
        if self.done {
            return voice;
        }
        let fading = (self.periods >= TO_LOGO && self.phase == 0)
            || (self.periods >= BACK && self.phase == 1);
        if fading {
            self.level = (self.level + 1).min(FADE);
            self.base = Base::Fade {
                to_logo: self.phase == 0,
                level: self.level,
            };
        }
        self.tick += 1;
        if self.tick >= PERIOD {
            self.tick = 0;
            for g in 0..2 {
                self.counts[g] = (self.counts[g] + 1).min(MOST[g]);
            }
            self.periods += 1;
            if self.periods == END {
                self.done = true;
                return voice;
            }
        }
        if !fading
            && (self.periods < TO_LOGO || self.phase != 0)
            && (self.periods < BACK || self.phase != 1)
        {
            self.base = if self.phase == 1 {
                Base::Logo
            } else {
                Base::Screen
            };
        }
        self.drawn.clear();
        for g in 0..2 {
            for i in 0..self.counts[g] {
                let mut f = self.groups[g][i];
                let path = &art.paths[f.path];
                f.step += SPEED[g];
                if f.step >= path.len() {
                    f.alive = false;
                }
                if f.alive {
                    let (dx, dy) = if f.kind == 0 { (4, 14) } else { (5, 15) };
                    let x = f.x + path[f.step] - dx;
                    let y = f.step as i32 - dy;
                    if x < 800 && y < 600 {
                        self.drawn.push((f.kind, x, y));
                    }
                    self.groups[g][i] = f;
                } else {
                    self.groups[g][i] = self.flake();
                }
            }
        }
        if self.level >= FADE {
            if self.phase == 1 {
                self.phase = 2;
            } else if self.phase == 0 {
                self.phase = 1;
                self.level = 0;
                voice = true;
            }
        }
        voice
    }

    pub fn draw(&self, canvas: &mut Canvas, screen: &Canvas, art: &Art) {
        match self.base {
            Base::Screen => canvas.blend_from(screen, 255),
            Base::Logo => canvas.blend_from(&art.logo, 255),
            Base::Fade { to_logo, level } => {
                let (from, to) = if to_logo {
                    (screen, &art.logo)
                } else {
                    (&art.logo, screen)
                };
                canvas.blend_from(from, 255);
                canvas.blend_from(to, (level * 255 / FADE) as u8);
            }
        }
        for &(kind, x, y) in &self.drawn {
            if let Some((p, ox, oy)) = &art.flakes[kind] {
                canvas.draw(&p.sprite, x + p.x - ox, y + p.y - oy, 255);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art() -> Art {
        Art {
            flakes: [None, None],
            paths: [vec![400; 620], vec![400; 620], vec![400; 620]],
            logo: Canvas::new(8, 8),
        }
    }

    #[test]
    fn lasts_twenty_periods_and_speaks_once() {
        let art = art();
        let mut snow = Snow::new(7);
        let mut voices = Vec::new();
        let mut ticks = 0;
        while !snow.done {
            if snow.step(&art) {
                voices.push(ticks);
            }
            ticks += 1;
        }
        assert_eq!(ticks, END * PERIOD);
        // The fade to the logo starts with period 10 and its 60th tick
        // (counted from 0) brings the voice.
        assert_eq!(voices, vec![TO_LOGO * PERIOD + FADE - 1]);
        assert_eq!(snow.phase, 2);
    }

    #[test]
    fn flakes_grow_to_their_most() {
        let art = art();
        let mut snow = Snow::new(3);
        for _ in 0..PERIOD * 19 {
            snow.step(&art);
        }
        assert_eq!(snow.counts, [20, 20]);
        assert!(!snow.drawn.is_empty());
    }
}
