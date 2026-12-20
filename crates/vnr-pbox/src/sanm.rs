//! The oden-stall scene's animation, as `UpdateSanmScene` (`0x402240`)
//! draws it: every 17 ms (one frame here) from the engine's wait loops.
//!
//! The scene has its own buffer, `bg0001.crgb` with opaque `.sanm`
//! patches pasted on it. Nine tracks (`LoadSanmScene`, `0x401950`) step
//! through their patches, each step lasting twice its time in ticks;
//! moving off a patch first puts back the background under it and under
//! the next one. A track that reaches its end switches itself off and
//! leaves its last patch in place. Track 8, the breath, starts by
//! itself one tick in 500 (the engine's `rand`, `0x413280`).
//!
//! Two panels follow the tracks: while one of a panel's switches is on,
//! the background under the panel is put back, then the panel's picture
//! and the switch's picture are drawn (the last switch on wins). When
//! they all go off, the panel is drawn once more without one.

use std::collections::HashMap;
use std::sync::Arc;

use vnr_adv2::assets::Assets;
use vnr_core::{Canvas, Sprite};

use crate::session::{HEIGHT, WIDTH};
use crate::stage::{SANM_BACKGROUND, Sanm};

/// A step of a track: its patch (none: nothing drawn), its time and the
/// step after it (none: the track ends).
#[derive(Debug, Clone, Copy)]
struct Step {
    patch: Option<&'static str>,
    time: u32,
    next: Option<usize>,
}

const fn step(patch: &'static str, time: u32, next: usize) -> Step {
    Step {
        patch: Some(patch),
        time,
        next: Some(next),
    }
}

const fn blank(time: u32, next: usize) -> Step {
    Step {
        patch: None,
        time,
        next: Some(next),
    }
}

const fn last(patch: Option<&'static str>, time: u32) -> Step {
    Step {
        patch,
        time,
        next: None,
    }
}

/// The tracks: 0 the dog, 1 the man at the counter, 2 and 3 the other
/// customer coming and going, 4 the woman, 5–7 the steam, 8 the breath.
const TRACKS: [&[Step]; 9] = [
    &[
        step("dog0001", 2, 1),
        step("dog0003", 2, 2),
        step("dog0005", 2, 0),
    ],
    &[
        blank(2, 1),
        step("kei0003", 2, 2),
        step("kei0005", 2, 3),
        step("kei0007", 2, 4),
        step("kei0009", 2, 5),
        step("kei0011", 6, 6),
        step("kei0009", 2, 7),
        step("kei0007", 2, 8),
        step("kei0005", 2, 9),
        step("kei0003", 2, 10),
        last(None, 2),
    ],
    &[
        blank(2, 1),
        step("sin0003", 2, 2),
        step("sin0005", 2, 3),
        last(Some("sin0007"), 2),
    ],
    &[
        step("sin0007", 2, 1),
        step("sin0005", 2, 2),
        step("sin0005", 2, 3),
        last(None, 2),
    ],
    &[
        blank(6, 1),
        step("mayo0007", 3, 2),
        step("mayo0010", 3, 3),
        step("mayo0013", 3, 4),
        step("mayo0016", 6, 5),
        step("mayo0022", 3, 6),
        step("mayo0025", 3, 7),
        step("mayo0028", 3, 0),
    ],
    &[
        step("smoc0001", 3, 1),
        step("smoc0004", 3, 2),
        step("smoc0007", 3, 3),
        step("smoc0010", 3, 4),
        step("smoc0013", 3, 5),
        step("smoc0016", 3, 0),
    ],
    &[
        step("smoa0001", 3, 1),
        step("smoa0004", 3, 2),
        step("smoa0007", 3, 3),
        step("smoa0010", 3, 4),
        step("smoa0013", 3, 5),
        step("smoa0016", 3, 0),
    ],
    &[
        step("smob0001", 3, 1),
        step("smob0004", 3, 2),
        step("smob0007", 3, 3),
        step("smob0010", 3, 4),
        step("smob0013", 3, 5),
        step("smob0016", 3, 0),
    ],
    &[
        blank(3, 1),
        step("bre0001", 3, 2),
        step("bre0004", 3, 3),
        step("bre0007", 3, 4),
        step("bre0010", 3, 5),
        step("bre0013", 3, 6),
        last(None, 3),
    ],
];

/// The breath track, redrawn every tick its step is not over, and
/// started by chance.
const BREATH: usize = 8;
const BREATH_CHANCE: u32 = 500;

/// The panels: their picture, the first of their switches and the
/// pictures those switches show (`.char`, drawn at 0, 0).
const PANELS: [(&str, i32, [&str; 13]); 2] = [
    (
        "bgk001",
        0x14,
        [
            "k_ase", "k_bikku", "k_bikku2", "k_hatena", "k_ikari", "k_ten", "k_midori", "k_miki",
            "k_ryouka", "k_ai", "k_eri", "k_yumi", "k_rinn",
        ],
    ),
    (
        "bgs001",
        0x28,
        [
            "s_ase", "s_bikku", "s_bikku2", "s_hatena", "s_ikari", "s_ten", "s_midori", "s_miki",
            "s_ryouka", "s_ai", "s_eri", "s_yumi", "s_rinn",
        ],
    ),
];

type Rect = (i32, i32, u32, u32);

#[derive(Debug, Clone, Copy, Default)]
struct Track {
    on: bool,
    /// The step shown; none before the first (`-1`).
    step: Option<usize>,
    /// Ticks left of the step.
    left: u32,
    /// The [`Sanm::writes`] already followed.
    writes: u32,
}

struct Panel {
    picture: Option<Arc<Sprite>>,
    /// What the panel covers (`0x423ad0`: where its picture is not clear).
    rect: Option<Rect>,
    switches: Vec<Option<Arc<Sprite>>>,
    first: i32,
    /// The switch drawn on the last tick.
    drawn: Option<usize>,
}

/// The scene's buffer and where its tracks are.
pub struct SanmPlayer {
    background: Arc<Sprite>,
    buffer: Canvas,
    patches: HashMap<&'static str, (Sprite, (i32, i32))>,
    tracks: [Track; TRACKS.len()],
    panels: Vec<Panel>,
    seed: u32,
}

impl SanmPlayer {
    /// The scene as it starts; `None` without its background.
    pub fn new(assets: &mut Assets) -> Option<Self> {
        let background = assets.picture(SANM_BACKGROUND, &["crgb"])?;
        let mut buffer = Canvas::new(WIDTH, HEIGHT);
        buffer.draw(&background, 0, 0, 255);
        let mut patches = HashMap::new();
        for step in TRACKS.iter().flat_map(|t| t.iter()) {
            if let Some(name) = step.patch
                && !patches.contains_key(name)
                && let Some(patch) = assets.placed_picture(&format!("{name}.sanm"))
            {
                patches.insert(name, patch);
            }
        }
        let panels = PANELS
            .iter()
            .map(|&(picture, first, switches)| {
                let picture = assets.picture(picture, &["char"]);
                Panel {
                    rect: picture.as_deref().and_then(opaque_rect),
                    picture,
                    switches: (switches.iter())
                        .map(|name| assets.picture(name, &["char"]))
                        .collect(),
                    first,
                    drawn: None,
                }
            })
            .collect();
        Some(Self {
            background,
            buffer,
            patches,
            tracks: Default::default(),
            panels,
            seed: 1,
        })
    }

    pub fn buffer(&self) -> &Canvas {
        &self.buffer
    }

    /// One tick of `UpdateSanmScene` with the switches in `sanm`. Whether
    /// the buffer changed.
    pub fn tick(&mut self, sanm: &Sanm) -> bool {
        for (t, track) in self.tracks.iter_mut().enumerate() {
            if sanm.writes[t] != track.writes {
                track.writes = sanm.writes[t];
                track.on = sanm.track(t as i32) != 0;
            }
        }
        if !self.tracks[BREATH].on && self.rand().is_multiple_of(BREATH_CHANCE) {
            self.tracks[BREATH].on = true;
        }
        let mut changed = false;
        for t in 0..TRACKS.len() {
            changed |= self.step(t, changed);
        }
        for p in 0..self.panels.len() {
            changed |= self.draw_panel(p, sanm, changed);
        }
        changed
    }

    /// Moves track `t` on; `dirty` when the buffer changed this tick.
    fn step(&mut self, t: usize, dirty: bool) -> bool {
        let track = self.tracks[t];
        if !track.on {
            return false;
        }
        let steps = TRACKS[t];
        let Some(at) = track.step else {
            let first = steps[0];
            self.tracks[t].step = Some(0);
            self.tracks[t].left = first.time * 2;
            return self.paste(first.patch);
        };
        let left = track.left.saturating_sub(1);
        self.tracks[t].left = left;
        if left > 0 {
            // The breath is drawn again over what came after it.
            return t == BREATH && dirty && self.paste(steps[at].patch);
        }
        let old = steps[at];
        let Some(next) = old.next else {
            self.tracks[t].step = None;
            self.tracks[t].on = false;
            return false;
        };
        let new = steps[next];
        self.tracks[t].step = Some(next);
        self.tracks[t].left = new.time * 2;
        let mut changed = false;
        if let Some(old_rect) = self.rect_of(old.patch) {
            let rect = match self.rect_of(new.patch) {
                Some(new_rect) => union(old_rect, new_rect),
                None => old_rect,
            };
            self.restore(rect);
            changed = true;
        }
        self.paste(new.patch) || changed
    }

    fn rect_of(&self, patch: Option<&str>) -> Option<Rect> {
        let (sprite, (x, y)) = self.patches.get(patch?)?;
        Some((*x, *y, sprite.width, sprite.height))
    }

    fn paste(&mut self, patch: Option<&str>) -> bool {
        match patch.and_then(|p| self.patches.get(p)) {
            Some((sprite, (x, y))) => {
                self.buffer.draw(sprite, *x, *y, 255);
                true
            }
            None => false,
        }
    }

    /// Puts the background back over `rect`.
    fn restore(&mut self, (x, y, w, h): Rect) {
        let bg = &self.background;
        let (x0, y0) = (x.max(0) as u32, y.max(0) as u32);
        let x1 = (x0 + w).min(bg.width);
        let y1 = (y0 + h).min(bg.height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let mut part = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
        for row in y0..y1 {
            let start = ((row * bg.width + x0) * 4) as usize;
            part.extend_from_slice(&bg.pixels[start..start + ((x1 - x0) * 4) as usize]);
        }
        self.buffer
            .copy_rgba(x0 as i32, y0 as i32, x1 - x0, y1 - y0, &part);
    }

    /// Draws panel `p` as its switches ask; `dirty` when the buffer
    /// changed this tick.
    fn draw_panel(&mut self, p: usize, sanm: &Sanm, dirty: bool) -> bool {
        let panel = &self.panels[p];
        let wanted = (0..panel.switches.len())
            .rev()
            .find(|&i| sanm.track(panel.first + i as i32) != 0);
        if wanted.is_none() && panel.drawn.is_none() {
            return false;
        }
        if wanted == panel.drawn && !dirty {
            return false;
        }
        let (rect, picture) = (panel.rect, panel.picture.clone());
        let switch = wanted.and_then(|i| panel.switches[i].clone());
        self.panels[p].drawn = wanted;
        if let Some(rect) = rect {
            self.restore(rect);
        }
        if let Some(picture) = picture {
            self.buffer.draw(&picture, 0, 0, 255);
        }
        if let Some(switch) = switch {
            self.buffer.draw(&switch, 0, 0, 255);
        }
        true
    }

    /// The engine's `rand` (`0x413280`).
    fn rand(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039);
        (self.seed >> 16) & 0x7fff
    }
}

/// Where `sprite` is not clear.
fn opaque_rect(sprite: &Sprite) -> Option<Rect> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (i, px) in sprite.pixels.chunks_exact(4).enumerate() {
        if px[3] != 0 {
            let (x, y) = (i as u32 % sprite.width, i as u32 / sprite.width);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    (x0 <= x1).then(|| (x0 as i32, y0 as i32, x1 - x0 + 1, y1 - y0 + 1))
}

fn union(a: Rect, b: Rect) -> Rect {
    let x0 = a.0.min(b.0);
    let y0 = a.1.min(b.1);
    let x1 = (a.0 + a.2 as i32).max(b.0 + b.2 as i32);
    let y1 = (a.1 + a.3 as i32).max(b.1 + b.3 as i32);
    (x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_point_inside_themselves() {
        for (t, steps) in TRACKS.iter().enumerate() {
            for (i, step) in steps.iter().enumerate() {
                assert!(
                    step.next.is_none_or(|n| n < steps.len()),
                    "track {t} step {i}"
                );
            }
        }
    }

    #[test]
    fn rects_join() {
        assert_eq!(union((10, 10, 5, 5), (0, 12, 4, 10)), (0, 10, 15, 12));
        let mut sprite = Sprite {
            width: 4,
            height: 3,
            pixels: vec![0; 48],
        };
        sprite.pixels[(4 + 1) * 4 + 3] = 255;
        sprite.pixels[(2 * 4 + 2) * 4 + 3] = 9;
        assert_eq!(opaque_rect(&sprite), Some((1, 1, 2, 2)));
    }
}
