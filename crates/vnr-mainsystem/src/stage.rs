//! The scene: a background or an event picture, the sprites over it, and
//! their tint.
//!
//! `scrth.dll` builds the screen twice (FORMATS.md, "Commands"): the
//! commands change the next screen (`0x10052ac0`) and `Fade` brings it in
//! over the current one (`0x10052abc`). [`Stage`] is what a screen shows;
//! the game keeps the one being built and the one shown.
//!
//! The bottom layer is the background (`Ldbg`, `+0x5710`) or, when there is
//! none, the event picture (`Ldev`, `+0x5768`): loading one drops the other
//! (`func_Ldbg`, `func_Ldev`), and both drop the sprites. Sprites are a
//! stack of up to 8 (`+0x5720`), each drawn over the ones before it (layer
//! `0x3e6 - i`).

use serde::{Deserialize, Serialize};
use vnr_core::{Canvas, Color, Sprite};

use crate::assets::{Assets, Mouth, Picture};

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 600;
/// Sprites at most (`+0x5724`, 8 slots).
pub const MAX_SPRITES: usize = 8;
/// A sprite's x for the left, centre and right places.
pub const LEFT: i32 = -200;
pub const CENTRE: i32 = 0;
pub const RIGHT: i32 = 200;

/// A picture and where it is moved to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// The member, `BGDATA/bg01a.BGD`.
    pub path: String,
    pub x: i32,
    pub y: i32,
}

/// The bottom layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Base {
    Background(Placed),
    Event(Placed),
}

/// A sprite of the stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Figure {
    /// The member, `CHRDATA/STmayuka01ab.CHR`.
    pub path: String,
    /// Added to the sprite's own position.
    pub x: i32,
    pub y: i32,
    /// `chr_set`'s character number (`+0x8e4`), for lip sync.
    pub character: i32,
}

/// What one screen shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage {
    pub base: Option<Base>,
    pub sprites: Vec<Figure>,
    /// `Ldbg`'s tint (`+0x12f0`): 1 evening, 2 night.
    pub tint: i32,
}

/// `sprite_apply_tint` (`FUN_100188c0`): the factors of each channel, in
/// 256ths.
pub fn tint_factors(tint: i32) -> Option<[u32; 3]> {
    match tint {
        // (1.0, 0.9, 0.9)
        1 => Some([256, 230, 230]),
        // (0.7, 0.7, 1.0)
        2 => Some([179, 179, 256]),
        _ => None,
    }
}

/// `sprite` with its colours multiplied by `tint`'s factors.
pub fn tinted(sprite: &Sprite, tint: i32) -> Option<Sprite> {
    let [r, g, b] = tint_factors(tint)?;
    let mut out = sprite.clone();
    for p in out.pixels.chunks_exact_mut(4) {
        p[0] = (u32::from(p[0]) * r / 256) as u8;
        p[1] = (u32::from(p[1]) * g / 256) as u8;
        p[2] = (u32::from(p[2]) * b / 256) as u8;
    }
    Some(out)
}

/// A mouth on the screen: where it is drawn, its frames, and whether
/// frame 0 is already in the picture under it (event pictures).
#[derive(Debug, Clone)]
pub struct ScreenMouth {
    pub character: i32,
    pub x: i32,
    pub y: i32,
    pub mouth: Mouth,
    pub closed_drawn: bool,
    pub tint: i32,
}

impl ScreenMouth {
    /// Draws frame `frame`.
    pub fn draw(&self, canvas: &mut Canvas, frame: usize) {
        if frame == 0 && self.closed_drawn {
            return;
        }
        let Some(f) = self.mouth.frames.get(frame) else {
            return;
        };
        match tinted(f, self.tint) {
            Some(t) => canvas.draw(&t, self.x, self.y, 255),
            None => canvas.draw(f, self.x, self.y, 255),
        }
    }
}

impl Stage {
    /// `Ccc`: no sprites.
    pub fn clear_sprites(&mut self) {
        self.sprites.clear();
    }

    /// Index of the sprite at `x`, if any.
    pub fn sprite_at(&self, x: i32) -> Option<usize> {
        self.sprites.iter().position(|f| f.x == x)
    }

    fn picture(assets: &mut Assets, path: &str) -> Option<Picture> {
        assets.picture(path)
    }

    /// Draws the screen.
    pub fn paint(&self, canvas: &mut Canvas, assets: &mut Assets) {
        canvas.clear(Color::BLACK);
        match &self.base {
            Some(Base::Background(p) | Base::Event(p)) => {
                if let Some(pic) = Self::picture(assets, &p.path) {
                    canvas.draw(&pic.sprite, pic.x + p.x, pic.y + p.y, 255);
                }
            }
            None => {}
        }
        for f in &self.sprites {
            let Some(pic) = Self::picture(assets, &f.path) else {
                continue;
            };
            let (x, y) = (pic.x + f.x, pic.y + f.y);
            match tinted(&pic.sprite, self.tint) {
                Some(t) => canvas.draw(&t, x, y, 255),
                None => canvas.draw(&pic.sprite, x, y, 255),
            }
        }
    }

    /// The mouths of the screen, for the speaker's lip sync.
    pub fn mouths(&self, assets: &mut Assets) -> Vec<ScreenMouth> {
        let mut out = Vec::new();
        if let Some(Base::Event(p)) = &self.base
            && let Some(pic) = Self::picture(assets, &p.path)
        {
            for m in pic.mouths {
                out.push(ScreenMouth {
                    character: m.character,
                    x: p.x + m.x,
                    y: p.y + m.y,
                    mouth: m,
                    closed_drawn: true,
                    tint: 0,
                });
            }
        }
        for f in &self.sprites {
            let Some(pic) = Self::picture(assets, &f.path) else {
                continue;
            };
            // `GObj_SubAnime` is attached to the sprite, which carries
            // the character it was loaded for (`+0x8e4`).
            for m in pic.mouths {
                out.push(ScreenMouth {
                    character: f.character,
                    x: pic.x + f.x + m.x,
                    y: pic.y + f.y + m.y,
                    mouth: m,
                    closed_drawn: false,
                    tint: self.tint,
                });
            }
        }
        out
    }
}
