//! The pictures on screen and their fades (`Gfx_ShowLayer`, `0x4115f0`;
//! `Cmd_CL`, `0x412550`; `Cmd_CF`, `0x412750`).
//!
//! * `GLB` shows a background, `GLX`/`GLG` a picture in a slot (1–4 and
//!   1–32) at `x, y` with a depth `z` (20–90, default 50). Showing the
//!   same file at the same place again does nothing.
//! * `FA` fades: the new picture's alpha goes from 0 to 255 in `speed`
//!   steps (default 8), one step per frame of the 16 ms main loop
//!   (`App_MainLoop`, `0x436be0`; the fade is sprite effect `0xC`,
//!   `Fx_Create` `0x422880` / `Fx_Step` `0x423840`). A picture it
//!   replaces fades out the same way.
//! * `CF` covers everything with black (`WO`: white, or a picture) fading
//!   in at depth 99; once covered, every picture is dropped and the cover
//!   stays as the background.
//! * While skipping every transition is a cut.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vnr_core::{Canvas, Color, Sprite};

use crate::assets::Assets;

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 600;

/// Default steps of `FA` (`Cmd_GL`, `Cmd_CL`, `Cmd_CF`) and of `OO`.
pub const FADE_STEPS: u32 = 8;
pub const OO_STEPS: u32 = 16;

/// Depth of the `CF` cover (`Cmd_CF` passes 99).
const COVER_Z: i32 = 99;
/// Default depth of a slot picture.
pub const DEFAULT_Z: i32 = 50;

/// Which layer a picture is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Place {
    /// `GLB`/`CLB`.
    Background,
    /// `GLX`/`CLX` slot 1–4.
    X(u8),
    /// `GLG`/`CLG` slot 1–32.
    G(u8),
    /// The `CF` cover.
    Cover,
}

/// What a layer shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    Picture(String),
    Fill(u8),
}

/// A fade in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fade {
    pub from: u8,
    pub to: u8,
    pub step: u32,
    pub steps: u32,
}

impl Fade {
    pub fn new(from: u8, to: u8, steps: u32) -> Self {
        Self {
            from,
            to,
            step: 0,
            steps: steps.max(1),
        }
    }

    fn alpha(&self) -> u8 {
        let (a, b) = (i64::from(self.from), i64::from(self.to));
        (a + (b - a) * i64::from(self.step) / i64::from(self.steps)) as u8
    }

    fn done(&self) -> bool {
        self.step >= self.steps
    }
}

/// One picture on screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub place: Place,
    pub content: Content,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub alpha: u8,
    pub fade: Option<Fade>,
    /// Dropped once its fade ends (a picture fading out).
    pub leaving: bool,
}

/// How a picture comes or goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    Cut,
    /// `FA` (and the codes VNRevival shows the same way), in steps.
    Fade(u32),
}

/// The pictures on screen; kept in saves.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    pub layers: Vec<Layer>,
}

impl Scene {
    fn index(&self, place: Place) -> Option<usize> {
        self.layers
            .iter()
            .position(|l| l.place == place && !l.leaving)
    }

    /// The file shown in a place.
    pub fn file(&self, place: Place) -> Option<&str> {
        let layer = &self.layers[self.index(place)?];
        match &layer.content {
            Content::Picture(name) => Some(name),
            Content::Fill(_) => None,
        }
    }

    /// `GL*`: shows `file` in `place`.
    pub fn show(&mut self, place: Place, file: &str, x: i32, y: i32, z: i32, tr: Transition) {
        if let Some(i) = self.index(place) {
            let old = &self.layers[i];
            if old.content == Content::Picture(file.to_string()) && old.x == x && old.y == y {
                return;
            }
            self.leave(i, tr);
        }
        let z = if place == Place::Background {
            i32::MIN
        } else {
            z
        };
        let (alpha, fade) = match tr {
            Transition::Cut => (255, None),
            Transition::Fade(steps) => (0, Some(Fade::new(0, 255, steps))),
        };
        self.layers.push(Layer {
            place,
            content: Content::Picture(file.to_string()),
            x,
            y,
            z,
            alpha,
            fade,
            leaving: false,
        });
        if place == Place::Background {
            // A new background goes under the pictures that stay; the
            // cover of an earlier CF is replaced by it.
            if let Some(c) = self.index(Place::Cover) {
                self.leave(c, tr);
            }
        }
    }

    /// `CL*`: removes what `place` shows.
    pub fn hide(&mut self, place: Place, tr: Transition) {
        if let Some(i) = self.index(place) {
            self.leave(i, tr);
        }
    }

    fn leave(&mut self, i: usize, tr: Transition) {
        match tr {
            Transition::Cut => {
                self.layers.remove(i);
            }
            Transition::Fade(steps) => {
                let layer = &mut self.layers[i];
                layer.leaving = true;
                layer.fade = Some(Fade::new(layer.alpha, 0, steps));
            }
        }
    }

    /// `CF`: covers everything with `content`; when covered, everything
    /// else is dropped.
    pub fn cover(&mut self, content: Content, tr: Transition) {
        self.layers.retain(|l| l.place != Place::Cover);
        let (alpha, fade) = match tr {
            Transition::Cut => (255, None),
            Transition::Fade(steps) => (0, Some(Fade::new(0, 255, steps))),
        };
        self.layers.push(Layer {
            place: Place::Cover,
            content,
            x: 0,
            y: 0,
            z: COVER_Z,
            alpha,
            fade,
            leaving: false,
        });
        if fade.is_none() {
            self.settle_cover();
        }
    }

    fn settle_cover(&mut self) {
        self.layers
            .retain(|l| l.place == Place::Cover && !l.leaving);
        for l in &mut self.layers {
            l.z = i32::MIN;
        }
    }

    /// Whether a fade is running (the script waits: states 8–10).
    pub fn busy(&self) -> bool {
        self.layers.iter().any(|l| l.fade.is_some())
    }

    /// Advances every fade one step.
    pub fn step(&mut self) {
        let mut covered = false;
        for l in &mut self.layers {
            if let Some(f) = &mut l.fade {
                f.step += 1;
                l.alpha = f.alpha();
                if f.done() {
                    l.fade = None;
                    covered |= l.place == Place::Cover && !l.leaving;
                }
            }
        }
        self.layers.retain(|l| !(l.leaving && l.fade.is_none()));
        if covered {
            self.settle_cover();
        }
    }

    /// Ends every fade at once (skipping).
    pub fn finish(&mut self) {
        while self.busy() {
            for l in &mut self.layers {
                if let Some(f) = &mut l.fade {
                    f.step = f.steps - 1;
                }
            }
            self.step();
        }
    }

    /// Draws the pictures, deepest first.
    pub fn draw(&self, canvas: &mut Canvas, assets: &mut Assets) {
        canvas.clear(Color::rgb(0, 0, 0));
        let mut order: Vec<&Layer> = self.layers.iter().collect();
        order.sort_by_key(|l| l.z);
        for l in order {
            if l.alpha == 0 {
                continue;
            }
            match &l.content {
                Content::Picture(name) => {
                    if let Some(sprite) = assets.picture(name) {
                        draw(canvas, &sprite, l.x, l.y, l.alpha);
                    }
                }
                Content::Fill(v) => {
                    if l.alpha == 255 {
                        canvas.clear(Color::rgb(*v, *v, *v));
                    } else {
                        fill_over(canvas, *v, l.alpha);
                    }
                }
            }
        }
    }
}

fn draw(canvas: &mut Canvas, sprite: &Arc<Sprite>, x: i32, y: i32, alpha: u8) {
    canvas.draw(sprite, x, y, alpha);
}

/// Fills the whole canvas with grey level `v` at `alpha`.
fn fill_over(canvas: &mut Canvas, v: u8, alpha: u8) {
    let a = u32::from(alpha);
    let add = u32::from(v) * a;
    for p in canvas.rgba_mut().chunks_exact_mut(4) {
        for c in &mut p[..3] {
            *c = ((u32::from(*c) * (255 - a) + add) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fade_takes_its_steps_and_replaces_the_old_picture() {
        let mut s = Scene::default();
        s.show(Place::G(1), "A", 0, 0, 50, Transition::Cut);
        s.show(Place::G(1), "B", 0, 0, 50, Transition::Fade(8));
        assert_eq!(s.layers.len(), 2);
        for _ in 0..7 {
            s.step();
            assert!(s.busy());
        }
        s.step();
        assert!(!s.busy());
        assert_eq!(s.layers.len(), 1);
        assert_eq!(s.file(Place::G(1)), Some("B"));
        assert_eq!(s.layers[0].alpha, 255);
    }

    #[test]
    fn showing_the_same_picture_again_does_nothing() {
        let mut s = Scene::default();
        s.show(Place::G(1), "A", 0, 0, 50, Transition::Cut);
        s.show(Place::G(1), "A", 0, 0, 50, Transition::Fade(8));
        assert!(!s.busy());
    }

    #[test]
    fn a_cover_drops_everything_once_it_is_opaque() {
        let mut s = Scene::default();
        s.show(Place::Background, "BG", 0, 0, 0, Transition::Cut);
        s.show(Place::G(2), "C", 0, 0, 50, Transition::Cut);
        s.cover(Content::Fill(0), Transition::Fade(8));
        s.finish();
        assert_eq!(s.layers.len(), 1);
        assert_eq!(s.layers[0].place, Place::Cover);
        s.show(Place::Background, "BG2", 0, 0, 0, Transition::Fade(8));
        s.finish();
        assert_eq!(s.layers.len(), 1);
        assert_eq!(s.file(Place::Background), Some("BG2"));
    }
}
