//! The after-story's switches (`sys 7c`, `ToggleMenu`, `0x401110`;
//! pictures loaded by `0x4016d0` into the table at `0x485944`).
//!
//! `base02.crgb` with eight entries hit by the drawn pixels of
//! `basel00`–`basel07` (`0x423910`): seven switches and the end. They
//! always start off. Entering an entry draws `basel0n` with `SE005`;
//! leaving it draws `basel1n` (on) or `basel2n` (off). A click (or Enter)
//! on a switch turns it on with `SE003` (drawing `basel1n`) or off with
//! `SE004` (drawing `basel0n`). Up and Down go round the entries with
//! `SE005`; Left and Right only swap the last entry with its pair (1–2,
//! 3–4, 5–6, 7–8), with `SE005`. The end, with `SE003`, answers the
//! switches as a bit mask (bit *n* for switch *n* + 1) after the curtain
//! scene: cross-fades (1, 0, 0) to `base01`, then with `SE060` to
//! `base03`, `base04` and `base01`, the curtains `ka_l` and `ka_r` drawn
//! over `base00` sliding 4 pixels apart every 60 ms for 30 steps, and a
//! cross-fade to black.

use std::sync::Arc;

use vnr_adv2::assets::Assets;
use vnr_core::{Canvas, Color, Sprite};

use super::{Cue, QUICK_FADE, SCREEN, at, canvas_of, centre, mark};
use crate::window::Piece;

/// Entries; the last is the end.
const ENTRIES: usize = 8;
/// The end, as an entry index.
pub const DONE: usize = ENTRIES - 1;
/// Table indices: the pictures of entry `i` under the pointer, on, off.
const HOVER: usize = 7;
const ON: usize = 15;
const OFF: usize = 22;

pub const SOUND_MOVE: &str = "SE005";
pub const SOUND_ON: &str = "SE003";
pub const SOUND_OFF: &str = "SE004";
/// Between the second and third cross-fades of the curtain scene.
pub const SOUND_CURTAIN: &str = "SE060";
/// The curtains' steps: every so many ms, so many pixels, so many times.
const CURTAIN_MS: u64 = 60;
const CURTAIN_STEP: i32 = 4;
const CURTAIN_STEPS: u64 = 30;

/// The pictures in the order of the table (`0x4016d0`).
fn names() -> Vec<String> {
    let mut names: Vec<String> = (0..=4).map(|n| format!("base{n:02}")).collect();
    names.extend(["ka_l", "ka_r"].map(String::from));
    for (row, count) in [(0, 8), (1, 7), (2, 8)] {
        names.extend((0..count).map(|n| format!("basel{row}{n}")));
    }
    names
}

/// The steps after the end was picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// The next of the four cross-fades (0 to 3).
    Fade(u8),
    /// The curtains slide apart, from this time (set by the first step).
    Curtains(Option<u64>),
    /// `base00` alone, then the fade to black.
    Open,
    Black,
    /// The fade to black ran: the answer.
    Done,
}

#[derive(Clone)]
pub struct SwitchMenu {
    /// The backgrounds `base00`–`base04` and the curtains.
    full: Vec<Option<Arc<Sprite>>>,
    /// The entries' pictures by table index (from [`HOVER`]).
    pieces: Vec<Option<Piece>>,
    canvas: Canvas,
    /// Entry index + 1 at each pixel.
    map: Vec<u8>,
    on: [bool; ENTRIES],
    /// The entry under the pointer.
    pub hover: Option<usize>,
    /// The last entry under the pointer (the keys move from it).
    last: Option<usize>,
    ending: Option<Ending>,
    /// The step of the curtains on the screen.
    curtain: u64,
}

impl SwitchMenu {
    pub fn new(assets: &mut Assets) -> Self {
        let names = names();
        let full: Vec<_> = (names[..HOVER].iter())
            .map(|name| {
                let extension = if name.starts_with("ka_") {
                    "char"
                } else {
                    "crgb"
                };
                assets.picture(name, &[extension])
            })
            .collect();
        let mut pieces = vec![None; HOVER];
        for name in &names[HOVER..] {
            let picture = assets.picture(name, &["char"]);
            pieces.push(picture.and_then(|p| Piece::cut(&p, (0, 0))));
        }
        let mut map = vec![0u8; SCREEN.0 * SCREEN.1];
        for i in 0..ENTRIES {
            if let Some(piece) = &pieces[HOVER + i] {
                mark(&mut map, piece, i as u8 + 1);
            }
        }
        Self {
            canvas: canvas_of(full[2].as_ref()),
            full,
            pieces,
            map,
            on: [false; ENTRIES],
            hover: None,
            last: None,
            ending: None,
            curtain: 0,
        }
    }

    /// Whether the curtain scene runs.
    pub fn busy(&self) -> bool {
        self.ending.is_some()
    }

    /// The centre of entry `i`.
    pub fn centre(&self, i: usize) -> Option<(i32, i32)> {
        self.pieces.get(HOVER + i)?.as_ref().map(centre)
    }

    /// The switches as the script gets them.
    pub fn mask(&self) -> i32 {
        (self.on.iter().enumerate()).fold(0, |mask, (i, &on)| mask | (i32::from(on) << i))
    }

    pub fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        self.set_hover(at(&self.map, x, y).map(|n| n - 1))
    }

    fn set_hover(&mut self, hover: Option<usize>) -> Vec<Cue> {
        if hover == self.hover {
            return Vec::new();
        }
        if let Some(old) = self.hover {
            let face = if self.on[old] { ON } else { OFF };
            self.light(face + old);
        }
        self.hover = hover;
        let mut cues = vec![Cue::Redraw];
        if let Some(i) = hover {
            self.last = Some(i);
            self.light(HOVER + i);
            cues.push(Cue::Sound(SOUND_MOVE));
        }
        cues
    }

    /// Up or Down: round the entries.
    pub fn step(&mut self, direction: i32) -> Vec<Cue> {
        let next = match (self.last, direction < 0) {
            (None | Some(0), true) => DONE,
            (Some(i), true) => i - 1,
            (Some(DONE) | None, false) => 0,
            (Some(i), false) => i + 1,
        };
        let mut cues = vec![Cue::Sound(SOUND_MOVE)];
        cues.extend(self.set_hover(Some(next)));
        cues
    }

    /// Left or Right: the last entry becomes its pair; the pointer stays.
    pub fn side(&mut self) -> Vec<Cue> {
        self.last = Some(match self.last {
            None => 0,
            Some(i) => i ^ 1,
        });
        vec![Cue::Sound(SOUND_MOVE)]
    }

    pub fn pick(&mut self, at: Option<(i32, i32)>) -> Vec<Cue> {
        let picked = match at {
            Some((x, y)) => super::at(&self.map, x, y).map(|n| n - 1),
            None => self.hover,
        };
        match picked {
            Some(DONE) => {
                self.ending = Some(Ending::Fade(0));
                vec![Cue::Sound(SOUND_ON)]
            }
            Some(i) => {
                self.on[i] = !self.on[i];
                let (face, sound) = if self.on[i] {
                    (ON, SOUND_ON)
                } else {
                    (HOVER, SOUND_OFF)
                };
                self.light(face + i);
                vec![Cue::Sound(sound), Cue::Redraw]
            }
            None => Vec::new(),
        }
    }

    /// The curtain scene, a step at a time once no cross-fade runs.
    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        let Some(ending) = self.ending else {
            return Vec::new();
        };
        match ending {
            Ending::Fade(n) => {
                let picture = [1, 3, 4, 1][usize::from(n)];
                self.canvas = canvas_of(self.full[picture].as_ref());
                self.ending = Some(if n == 3 {
                    Ending::Curtains(None)
                } else {
                    Ending::Fade(n + 1)
                });
                let mut cues = Vec::new();
                if n == 1 {
                    cues.push(Cue::Sound(SOUND_CURTAIN));
                }
                cues.push(Cue::Fade(QUICK_FADE));
                cues
            }
            Ending::Curtains(start) => {
                let start = start.unwrap_or(now);
                let step = (now - start) / CURTAIN_MS;
                if step >= CURTAIN_STEPS {
                    self.ending = Some(Ending::Open);
                    return Vec::new();
                }
                self.ending = Some(Ending::Curtains(Some(start)));
                if start == now || step != self.curtain {
                    self.curtain = step;
                    self.draw_curtains(step as i32 * CURTAIN_STEP);
                    return vec![Cue::Redraw];
                }
                Vec::new()
            }
            Ending::Open => {
                self.canvas = canvas_of(self.full[0].as_ref());
                self.ending = Some(Ending::Black);
                vec![Cue::Redraw]
            }
            Ending::Black => {
                self.canvas.clear(Color::BLACK);
                self.ending = Some(Ending::Done);
                vec![Cue::Fade(QUICK_FADE)]
            }
            Ending::Done => vec![Cue::Answer(self.mask())],
        }
    }

    fn draw_curtains(&mut self, apart: i32) {
        self.canvas = canvas_of(self.full[0].as_ref());
        for (picture, x) in [(5, -apart), (6, apart)] {
            if let Some(curtain) = &self.full[picture] {
                self.canvas.draw(curtain, x, 0, 255);
            }
        }
    }

    /// Draws the entry picture at table index `i`.
    fn light(&mut self, i: usize) {
        if let Some(Some(piece)) = self.pieces.get(i) {
            piece.draw_on(&mut self.canvas);
        }
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        canvas.copy_rgba(
            0,
            0,
            self.canvas.width(),
            self.canvas.height(),
            self.canvas.rgba(),
        );
    }
}

impl std::fmt::Debug for SwitchMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (f.debug_struct("SwitchMenu"))
            .field("on", &self.on)
            .field("hover", &self.hover)
            .field("ending", &self.ending)
            .finish()
    }
}

impl PartialEq for SwitchMenu {
    fn eq(&self, other: &Self) -> bool {
        (self.on, self.hover, self.ending, self.curtain)
            == (other.on, other.hover, other.ending, other.curtain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_every_picture_in_place() {
        let names = names();
        assert_eq!(names.len(), 30);
        assert_eq!(names[HOVER], "basel00");
        assert_eq!(names[ON], "basel10");
        assert_eq!(names[OFF], "basel20");
        assert_eq!(names[OFF + DONE], "basel27");
    }
}
