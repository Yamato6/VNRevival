//! The picture the scripts build (`DAT_00be7188`) before a transition
//! shows it.
//!
//! The original paints straight into that buffer: `sys 45` fills it,
//! `sys 30` draws an event picture over it (`event_image_show`,
//! `0x40b16c`) and `sys 31` a character sprite (`obj_anim_sprite_add`,
//! `0x40b972`). Here the stage keeps those steps in order, so a save
//! can rebuild it, and paints them the same way.
//!
//! Both pictures may come with an `.anm` of the same name whose tracks
//! are mouths: while the voice of text mode *id* plays, the track whose
//! id is *id* shows slot 1 + the mouth state (`FUN_0040bf41`, with the
//! state of `FUN_0042e435`, as ADV2's).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vnr_core::{Canvas, Color};

use crate::assets::{Assets, Overlay};
use crate::map::MapView;
use crate::title::TitleView;
use crate::window::tinted;

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 600;
/// Tint that leaves a sprite as it is.
pub const NO_TINT: [i32; 3] = [256, 256, 256];
/// Character sprites the animator looks at (`FUN_0040bf41` loops over 5).
const ANIMATED_SPRITES: usize = 5;

/// One painting step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    /// `sys 45`: the whole stage in one colour.
    Fill([u8; 3]),
    /// `sys 30`: event picture `name.evd`.
    Event(String),
    /// `sys 31`: sprite `name.chd` moved by `(x, y)`, on `layer`, with
    /// each channel scaled by `tint / 256` (above 256 adds the rest).
    Sprite {
        name: String,
        x: i32,
        y: i32,
        layer: i32,
        tint: [i32; 3],
    },
    /// `sys db`: the map selection, as it shows.
    Map(MapView),
    /// `sys d5`: the title menu, as it shows.
    Title(TitleView),
}

/// The steps since the stage was last cleared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage {
    pub ops: Vec<Op>,
}

impl Stage {
    pub fn fill(&mut self, rgb: [u8; 3]) {
        self.ops = vec![Op::Fill(rgb)];
    }

    /// An event picture: the sprites and their mouths are released
    /// (`FUN_0043552d`), the picture covers the screen.
    pub fn event(&mut self, name: &str) {
        let keep: Vec<Op> = self
            .ops
            .iter()
            .filter(|op| matches!(op, Op::Fill(_)))
            .cloned()
            .collect();
        self.ops = keep;
        self.ops.push(Op::Event(name.to_string()));
    }

    /// A sprite. One on the same layer stops animating (`FUN_0040b8c5`)
    /// but its pixels stay, as in the original's buffer.
    pub fn sprite(&mut self, name: &str, x: i32, y: i32, layer: i32, tint: [i32; 3]) {
        self.ops.push(Op::Sprite {
            name: name.to_string(),
            x,
            y,
            layer,
            tint,
        });
    }

    /// Paints the stage into `canvas`.
    pub fn paint(&self, canvas: &mut Canvas, assets: &mut Assets) {
        canvas.clear(Color::BLACK);
        for op in &self.ops {
            match op {
                Op::Fill([r, g, b]) => canvas.clear(Color::rgb(*r, *g, *b)),
                Op::Event(name) => {
                    if let Some(p) = assets.picture(&format!("{name}.evd")) {
                        canvas.draw(&p.sprite, p.x, p.y, 255);
                    }
                }
                Op::Sprite {
                    name, x, y, tint, ..
                } => {
                    if let Some(p) = assets.picture(&format!("{name}.chd")) {
                        let p = if *tint == NO_TINT {
                            p
                        } else {
                            tinted(&p, *tint)
                        };
                        canvas.draw(&p.sprite, p.x + x, p.y + y, 255);
                    }
                }
                Op::Map(view) => view.paint(canvas, assets),
                Op::Title(view) => view.paint(canvas, assets),
            }
        }
    }

    /// The mouths on this stage: the event picture's, then those of the
    /// sprites still animated (the last one on each layer, five at most).
    pub fn mouths(&self, assets: &mut Assets) -> Vec<Mouths> {
        let mut out = Vec::new();
        let mut layers = Vec::new();
        let mut sprites = Vec::new();
        for op in self.ops.iter().rev() {
            match op {
                Op::Event(name) if out.is_empty() => {
                    if let Some(overlay) = assets.overlay(&format!("{name}.anm")) {
                        out.push(Mouths {
                            overlay,
                            x: 0,
                            y: 0,
                            tint: NO_TINT,
                        });
                    }
                }
                Op::Sprite {
                    name,
                    x,
                    y,
                    layer,
                    tint,
                } if !layers.contains(layer) && sprites.len() < ANIMATED_SPRITES => {
                    layers.push(*layer);
                    if let Some(overlay) = assets.overlay(&format!("{name}.anm")) {
                        sprites.push(Mouths {
                            overlay: tinted_overlay(&overlay, *tint),
                            x: *x,
                            y: *y,
                            tint: *tint,
                        });
                    }
                }
                _ => {}
            }
        }
        out.extend(sprites.into_iter().rev());
        out
    }
}

/// The mouth tracks of one picture on the stage.
#[derive(Debug, Clone)]
pub struct Mouths {
    pub overlay: Arc<Overlay>,
    /// Where the picture was moved to (sprites).
    pub x: i32,
    pub y: i32,
    pub tint: [i32; 3],
}

impl Mouths {
    /// Draws, for every track of text mode `speaker`, the frame of mouth
    /// state `mouth` (0 closed to 2 open).
    pub fn draw(&self, canvas: &mut Canvas, speaker: i32, mouth: usize) {
        for track in &self.overlay.tracks {
            if i64::from(track.id) != i64::from(speaker) {
                continue;
            }
            if let Some(Some(p)) = track.frames.get(mouth.min(2)) {
                canvas.draw(&p.sprite, p.x + self.x, p.y + self.y, 255);
            }
        }
    }
}

fn tinted_overlay(overlay: &Arc<Overlay>, tint: [i32; 3]) -> Arc<Overlay> {
    if tint == NO_TINT {
        return overlay.clone();
    }
    let mut o = (**overlay).clone();
    for track in &mut o.tracks {
        for frame in track.frames.iter_mut().flatten() {
            *frame = tinted(frame, tint);
        }
    }
    Arc::new(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_drops_the_sprites() {
        let mut s = Stage::default();
        s.fill([255, 255, 255]);
        s.sprite("a", 0, 0, 0, NO_TINT);
        s.event("bg");
        assert_eq!(
            s.ops,
            vec![Op::Fill([255, 255, 255]), Op::Event("bg".into())]
        );
        s.fill([0, 0, 0]);
        assert_eq!(s.ops, vec![Op::Fill([0, 0, 0])]);
    }
}
