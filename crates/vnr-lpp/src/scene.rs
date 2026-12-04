//! The layers the drawing commands stage, and how `redraw` composes them
//! (`Cmd_Redraw`, `0x40a9c0`).
//!
//! * `fill`, `load_cg` and `load_bg` choose the picture under everything
//!   and hide the characters and every `.CANM` (`0x40a590`, `0x409fb0`,
//!   `0x40a2c0` set the layer flags to that one picture).
//! * `load_char slot, name` shows a character in slot 0 or 1 (`@` hides
//!   it) at the slot's `layer_pos`, and drops the slot's `.CANM`.
//! * `load_canm layer, name`: layer 0 goes with the CG, layer `n + 1` with
//!   character slot `n` (moved by its position).
//!
//! `redraw` draws the base picture and the characters. It shows no
//! `.CANM` frame: the base pictures already show frame 0. Instead it
//! blends every frame of every track against what lies under it at that
//! moment, in place (`0x411450`), and `canm_frame` then copies one of
//! these patches onto a picture (`0x4115d0`).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vnr_core::{Canvas, Color, Sprite};

use crate::assets::Assets;

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 600;

/// The picture under everything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Base {
    /// Nothing loaded yet: black.
    #[default]
    None,
    /// `fill`, `0xRRGGBB`.
    Fill(u32),
    /// `load_cg`, a `.CRGB`.
    Cg(String),
    /// `load_bg`, a `.BGD`.
    Bg(String),
}

/// What the drawing commands have staged; kept in saves.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layers {
    pub base: Base,
    /// The `.CHAR` shown in each slot.
    pub chars: [Option<String>; 2],
    /// `layer_pos` of each slot.
    pub pos: [(i32, i32); 2],
    /// The `.CANM` of the CG (0) and of each slot (1, 2).
    pub canm: [Option<String>; 3],
    /// `canm_frame` calls drawn into the composed scene since `redraw`
    /// (`layer, kind, frame`), so that a save shows them again.
    pub drawn: Vec<(usize, u8, usize)>,
}

impl Layers {
    fn set_base(&mut self, base: Base) {
        self.base = base;
        self.chars = [None, None];
        self.canm = [None, None, None];
    }

    /// Clears every layer, so that `redraw` keeps what is on the screen
    /// (`HeartMenu_Open` `0x404580` mode 4).
    pub fn clear(&mut self) {
        self.set_base(Base::None);
    }

    pub fn fill(&mut self, rgb: u32) {
        self.set_base(Base::Fill(rgb & 0xFF_FFFF));
    }

    pub fn load_cg(&mut self, name: &str) {
        self.set_base(Base::Cg(name.to_string()));
    }

    pub fn load_bg(&mut self, name: &str) {
        self.set_base(Base::Bg(name.to_string()));
    }

    pub fn load_char(&mut self, slot: usize, name: &str) {
        if slot > 1 {
            return;
        }
        self.chars[slot] = (!name.starts_with('@')).then(|| name.to_string());
        self.canm[slot + 1] = None;
    }

    pub fn load_canm(&mut self, layer: usize, name: &str) {
        if let Some(canm) = self.canm.get_mut(layer) {
            *canm = Some(name.to_string());
        }
    }

    pub fn layer_pos(&mut self, slot: usize, x: i32, y: i32) {
        if let Some(pos) = self.pos.get_mut(slot) {
            *pos = (x, y);
        }
    }

    /// The name of the base picture, if it is one.
    pub fn picture(&self) -> Option<&str> {
        match &self.base {
            Base::Cg(n) | Base::Bg(n) => Some(n),
            _ => None,
        }
    }
}

/// One `.CANM` track blended against the scene, ready to be copied.
#[derive(Debug, Clone)]
pub struct Patch {
    pub layer: usize,
    pub kind: u8,
    pub character: u8,
    pub x: i32,
    pub y: i32,
    pub frames: Vec<Arc<Sprite>>,
}

/// A composed scene: the picture and the patches of its `.CANM` tracks.
#[derive(Debug, Clone)]
pub struct Composed {
    pub canvas: Canvas,
    pub patches: Vec<Patch>,
}

impl Composed {
    pub fn black() -> Self {
        Self {
            canvas: Canvas::new(WIDTH, HEIGHT),
            patches: Vec::new(),
        }
    }

    /// Copies frame `frame` of the tracks of `layer` with `kind` onto
    /// `canvas` (`0x4115d0`).
    pub fn draw_frames(&self, canvas: &mut Canvas, layer: usize, kind: u8, frame: usize) {
        draw_frames(&self.patches, canvas, layer, kind, frame);
    }

    /// Copies frame `frame` of the mouths that move with character
    /// `character`'s voice; returns whether there was any.
    pub fn draw_mouths(&self, canvas: &mut Canvas, character: u8, frame: usize) -> bool {
        draw_mouths(&self.patches, canvas, character, frame)
    }
}

/// `0xRRGGBB` as a colour.
pub fn rgb(value: u32) -> Color {
    Color::rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

/// `redraw`: composes `layers`.
pub fn compose(layers: &Layers, assets: &mut Assets) -> Composed {
    compose_on(Canvas::new(WIDTH, HEIGHT), layers, assets)
}

/// Composes `layers` over `canvas`, which shows where no layer is drawn:
/// `redraw` does not clear the work buffer (`Cmd_Redraw` `0x40a9c0`).
pub fn compose_on(mut canvas: Canvas, layers: &Layers, assets: &mut Assets) -> Composed {
    let mut patches = Vec::new();
    match &layers.base {
        Base::None => {}
        Base::Fill(c) => canvas.clear(rgb(*c)),
        Base::Cg(name) | Base::Bg(name) => {
            let ext = if matches!(layers.base, Base::Cg(_)) {
                "CRGB"
            } else {
                "BGD"
            };
            if let Some(picture) = assets.picture(name, ext) {
                canvas.draw(&picture, 0, 0, 255);
            }
            if matches!(layers.base, Base::Cg(_)) {
                add_patches(&mut patches, &canvas, layers, 0, (0, 0), assets);
            }
        }
    }
    for slot in 0..2 {
        let Some(name) = &layers.chars[slot] else {
            continue;
        };
        let (x, y) = layers.pos[slot];
        if let Some(sprite) = assets.picture(name, "CHAR") {
            canvas.draw(&sprite, x, y, 255);
        }
        add_patches(&mut patches, &canvas, layers, slot + 1, (x, y), assets);
    }
    for &(layer, kind, frame) in &layers.drawn {
        draw_frames(&patches, &mut canvas, layer, kind, frame);
    }
    Composed { canvas, patches }
}

/// Copies frame `frame` of the tracks of `layer` with `kind` onto
/// `canvas` (`0x4115d0`).
pub fn draw_frames(patches: &[Patch], canvas: &mut Canvas, layer: usize, kind: u8, frame: usize) {
    for p in patches
        .iter()
        .filter(|p| p.layer == layer && p.kind == kind)
    {
        if let Some(sprite) = p.frames.get(frame) {
            canvas.draw(sprite, p.x, p.y, 255);
        }
    }
}

/// Copies frame `frame` of the mouths (kind 1) that move with character
/// `character`'s voice (`FUN_00411640`); returns whether there was any.
pub fn draw_mouths(patches: &[Patch], canvas: &mut Canvas, character: u8, frame: usize) -> bool {
    let mut any = false;
    for p in patches
        .iter()
        .filter(|p| p.kind == 1 && p.character == character)
    {
        let frame = frame.min(p.frames.len().saturating_sub(1));
        if let Some(sprite) = p.frames.get(frame) {
            canvas.draw(sprite, p.x, p.y, 255);
            any = true;
        }
    }
    any
}

/// Blends the frames of layer `layer`'s `.CANM` against `canvas` as it is
/// now (`0x411450`), as opaque patches.
fn add_patches(
    patches: &mut Vec<Patch>,
    canvas: &Canvas,
    layers: &Layers,
    layer: usize,
    (ox, oy): (i32, i32),
    assets: &mut Assets,
) {
    let Some(name) = &layers.canm[layer] else {
        return;
    };
    let Some(canm) = assets.canm(name) else {
        return;
    };
    for track in &canm.tracks {
        let (x, y) = (track.x + ox, track.y + oy);
        let frames = (track.frames.iter())
            .map(|frame| Arc::new(blend_on(canvas, frame, x, y)))
            .collect();
        patches.push(Patch {
            layer,
            kind: track.kind,
            character: track.character,
            x,
            y,
            frames,
        });
    }
}

/// `frame` drawn over the rectangle of `canvas` at `(x, y)`, opaque.
fn blend_on(canvas: &Canvas, frame: &Sprite, x: i32, y: i32) -> Sprite {
    let mut under = Canvas::new(frame.width, frame.height);
    let (cw, ch) = (canvas.width() as i32, canvas.height() as i32);
    let src = canvas.rgba();
    let dst = under.rgba_mut();
    for row in 0..frame.height as i32 {
        for col in 0..frame.width as i32 {
            let (sx, sy) = (x + col, y + row);
            if sx < 0 || sy < 0 || sx >= cw || sy >= ch {
                continue;
            }
            let s = ((sy * cw + sx) * 4) as usize;
            let d = ((row * frame.width as i32 + col) * 4) as usize;
            dst[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    under.draw(frame, 0, 0, 255);
    Sprite::from_rgba(frame.width, frame.height, under.rgba().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_pictures_hide_the_rest() {
        let mut l = Layers::default();
        l.load_bg("ROOM");
        l.load_char(0, "RURI");
        l.load_canm(1, "RURI");
        l.load_canm(0, "EV");
        assert_eq!(l.chars[0].as_deref(), Some("RURI"));
        l.load_char(0, "RURI_W");
        assert_eq!(l.canm[1], None);
        l.load_cg("EV");
        assert_eq!(l.chars, [None, None]);
        assert_eq!(l.canm, [None, None, None]);
        l.load_char(1, "@");
        assert_eq!(l.chars[1], None);
        assert_eq!(l.picture(), Some("EV"));
    }

    #[test]
    fn patches_are_blended_against_the_scene() {
        let mut canvas = Canvas::new(4, 4);
        canvas.clear(Color::rgb(0, 0, 200));
        let frame = Sprite::from_rgba(1, 1, vec![200, 0, 0, 128]);
        let patch = blend_on(&canvas, &frame, 2, 2);
        let p = &patch.pixels;
        assert_eq!(p[3], 255);
        assert!(p[0] > 90 && p[0] < 110 && p[2] > 90 && p[2] < 110, "{p:?}");
    }
}
