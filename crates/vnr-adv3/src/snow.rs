//! Falling snow over pictures: the opening (`sys dd`, `slideshow_screen`,
//! `0x43d327`) and the staff roll (`sys df`, `cg_grid_screen`,
//! `0x44295e`).
//!
//! The screen the script left (`usr 56` with picture 81, white) stays
//! under two groups of flakes: up to 20 falling two steps a tick and up to
//! 40 one step a tick (`FUN_0043d240`, `FUN_00442830`), one more of each
//! every period of 30 ticks. Each [`Plan`] shows its pictures in turn:
//! picture *p* owns `per_picture` periods; it fades in from the screen
//! when `fade_in` of them have passed, out when `fade_out` have. A fade is
//! the CPU module's `XFade` dissolve (`FUN_0040d919`, see
//! [`crate::wipe::DISSOLVE`]) with its level going up by `fade` a tick
//! from 0 to 256. Any key or click ends the snow.
//!
//! - The opening: 48 ms ticks, `logo00.evd` fading in after 10 periods
//!   over 64 ticks with voice `V0310000` once it is in, out after 15;
//!   20 periods in all.
//! - The staff roll: 52 ms ticks, `Credit00`-`14.evd` for 4 periods each,
//!   fading in at once and out after 3, over 26 ticks; 60 periods.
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
use crate::wipe;

/// The level of a fade done.
const FULL: u32 = 256;
/// Ticks per period.
const PERIOD: u32 = 30;
/// Steps per tick and most flakes, by group.
const SPEED: [usize; 2] = [2, 1];
const MOST: [usize; 2] = [20, 40];
/// The path of each of the ten draws.
const PATHS: [usize; 10] = [0, 1, 2, 0, 1, 2, 0, 1, 2, 0];

/// How one of the two screens goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub tick_ms: u64,
    pub pictures: &'static [&'static str],
    pub per_picture: u32,
    pub fade_in: u32,
    pub fade_out: u32,
    /// Level gained each tick of a fade, out of 256.
    pub fade: u32,
    /// Periods in all.
    pub end: u32,
    /// Said once the first picture is in.
    pub voice: Option<&'static str>,
}

/// `sys dd`.
pub const OPENING: Plan = Plan {
    tick_ms: 48,
    pictures: &["logo00.evd"],
    per_picture: 20,
    fade_in: 10,
    fade_out: 15,
    // `256 / 0x78`, twice a tick.
    fade: 4,
    end: 20,
    voice: Some("V0310000"),
};

/// `sys df`.
pub const STAFF_ROLL: Plan = Plan {
    tick_ms: 52,
    pictures: &[
        "Credit00.evd",
        "Credit01.evd",
        "Credit02.evd",
        "Credit03.evd",
        "Credit04.evd",
        "Credit05.evd",
        "Credit06.evd",
        "Credit07.evd",
        "Credit08.evd",
        "Credit09.evd",
        "Credit10.evd",
        "Credit11.evd",
        "Credit12.evd",
        "Credit13.evd",
        "Credit14.evd",
    ],
    per_picture: 4,
    fade_in: 0,
    fade_out: 3,
    // `256 / 0x32`, twice a tick.
    fade: 10,
    end: 60,
    voice: None,
};

/// What the snow is drawn with.
pub struct Art {
    /// Flake sprites, with where their corner is in the placed picture.
    flakes: [Option<(Placed, i32, i32)>; 2],
    paths: [Vec<i32>; 3],
    pictures: Vec<Canvas>,
}

impl Art {
    pub fn load(assets: &mut Assets, plan: &Plan) -> Arc<Self> {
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
        let pictures = plan
            .pictures
            .iter()
            .map(|name| {
                let mut c = Canvas::new(crate::stage::WIDTH, crate::stage::HEIGHT);
                c.clear(Color::BLACK);
                if let Some(p) = assets.picture(name) {
                    c.draw(&p.sprite, p.x, p.y, 255);
                }
                c
            })
            .collect();
        Arc::new(Self {
            flakes,
            paths,
            pictures,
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
    Picture,
    /// The screen to the picture (or back), at `level` out of 256.
    Fade {
        in_: bool,
        level: u32,
    },
}

/// The snow as it falls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snow {
    pub plan: Plan,
    groups: [Vec<Flake>; 2],
    counts: [usize; 2],
    tick: u32,
    periods: u32,
    /// The picture shown or fading.
    picture: Option<usize>,
    /// 0 before the picture is in, 1 while it is, 2 after.
    phase: u8,
    level: u32,
    base: Base,
    voiced: bool,
    /// Where the flakes are drawn this tick: kind, x, y.
    drawn: Vec<(usize, i32, i32)>,
    seed: u32,
    pub done: bool,
}

impl Snow {
    pub fn new(plan: Plan, seed: u32) -> Self {
        let mut snow = Self {
            plan,
            groups: [Vec::new(), Vec::new()],
            counts: [1, 1],
            tick: 0,
            periods: 0,
            picture: None,
            phase: 0,
            level: 0,
            base: Base::Screen,
            voiced: false,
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

    /// One tick. Returns the voice to start now, if any.
    pub fn step(&mut self, art: &Art) -> Option<&'static str> {
        let plan = self.plan;
        let mut voice = None;
        if self.done {
            return voice;
        }
        // A new picture starts from the screen.
        let picture = (self.periods / plan.per_picture) as usize;
        if picture < plan.pictures.len() && self.picture != Some(picture) {
            self.picture = Some(picture);
            self.phase = 0;
            self.level = 0;
        }
        let within = self.periods % plan.per_picture;
        let fading = (within >= plan.fade_in && self.phase == 0)
            || (within >= plan.fade_out && self.phase == 1);
        if fading {
            self.level = (self.level + plan.fade).min(FULL);
            self.base = Base::Fade {
                in_: self.phase == 0,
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
            if self.periods == plan.end {
                self.done = true;
                return voice;
            }
        }
        let within = self.periods % plan.per_picture;
        if !fading
            && (within < plan.fade_in || self.phase != 0)
            && (within < plan.fade_out || self.phase != 1)
        {
            self.base = if self.phase == 1 {
                Base::Picture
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
        if self.level >= FULL {
            if self.phase == 1 {
                self.phase = 2;
            } else if self.phase == 0 {
                self.phase = 1;
                self.level = 0;
                if !self.voiced {
                    self.voiced = true;
                    voice = plan.voice;
                }
            }
        }
        voice
    }

    pub fn draw(&self, canvas: &mut Canvas, screen: &Canvas, art: &Art) {
        let picture = self.picture.and_then(|p| art.pictures.get(p));
        match (self.base, picture) {
            (Base::Picture, Some(p)) => canvas.blend_from(p, 255),
            (Base::Fade { in_, level }, Some(p)) => {
                let (from, to) = if in_ { (screen, p) } else { (p, screen) };
                wipe::dissolve(from, to, level, canvas);
            }
            _ => canvas.blend_from(screen, 255),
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

    fn art(pictures: usize) -> Art {
        Art {
            flakes: [None, None],
            paths: [vec![400; 620], vec![400; 620], vec![400; 620]],
            pictures: (0..pictures).map(|_| Canvas::new(8, 8)).collect(),
        }
    }

    fn run(plan: Plan) -> (Snow, u32, Vec<u32>) {
        let art = art(plan.pictures.len());
        let mut snow = Snow::new(plan, 7);
        let mut voices = Vec::new();
        let mut ticks = 0;
        while !snow.done {
            if snow.step(&art).is_some() {
                voices.push(ticks);
            }
            ticks += 1;
        }
        (snow, ticks, voices)
    }

    #[test]
    fn the_opening_lasts_twenty_periods_and_speaks_once() {
        let (snow, ticks, voices) = run(OPENING);
        assert_eq!(ticks, 20 * PERIOD);
        // The fade to the logo starts with period 10 and its 64th tick
        // (counted from 0) brings the voice.
        assert_eq!(voices, vec![10 * PERIOD + 64 - 1]);
        assert_eq!(snow.phase, 2);
    }

    #[test]
    fn the_staff_roll_shows_every_picture() {
        let plan = STAFF_ROLL;
        let art = art(plan.pictures.len());
        let mut snow = Snow::new(plan, 3);
        let mut shown = Vec::new();
        let mut ticks = 0;
        while !snow.done {
            snow.step(&art);
            if snow.base == Base::Picture && shown.last() != snow.picture.as_ref() {
                shown.push(snow.picture.unwrap());
            }
            ticks += 1;
        }
        assert_eq!(ticks, 60 * PERIOD);
        assert_eq!(shown, (0..15).collect::<Vec<_>>());
    }

    #[test]
    fn flakes_grow_to_their_most() {
        let art = art(1);
        let mut snow = Snow::new(OPENING, 3);
        for _ in 0..PERIOD * 19 {
            snow.step(&art);
        }
        assert_eq!(snow.counts, [20, 20]);
        assert!(!snow.drawn.is_empty());
    }
}
