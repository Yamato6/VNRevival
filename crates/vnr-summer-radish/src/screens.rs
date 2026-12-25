//! The game's own screens (`SummerRadish.sdll`): the maps of `MAPSELECT`
//! and the uniforms of `UNISELECT`, each with its picture, a click map and
//! what is drawn over the place that is lit.
//!
//! The mouse lights the place under it once it has moved four pixels or
//! more; the keys go from place to place by the program's own tables
//! (`Map_Run` `0x10001510`, `Uniform_Run` `0x100052c0`). A uniform is then
//! shown whole, and asked about after a click.

use std::sync::Arc;

use overflow_mainsystem::Cmap;
use overflow_mainsystem::xml_script::MAPS;
use vnr_core::{Canvas, Key, Sprite};
use vnr_mainsystem::message::cut;

use crate::assets::Assets;

/// Screens come out of black and go back to it in this time, and a uniform
/// and the choice cross-fade in it (`0x10003e10`, `0x10003f50`,
/// `0x10004220`).
pub const FADE_MS: u32 = 1000;
/// How long `BYTEVIEW` shows its picture, and where (`0x10001080`).
pub const BYTE_VIEW_MS: u64 = 2000;
pub const BYTE_VIEW_AT: (i32, i32) = (216, 161);
/// The place of the first of `BYTE_PICTURES`.
pub const BYTE_VIEW_FIRST: i32 = 10;
/// The mouse has moved from this many pixels on.
const MOVED: i32 = 4;

/// What the uniform screen says, of `SOUND.cmp`.
const SAY_CHOOSE: &str = "systemmsg_0000";
const SAY_UNIFORM: [&str; 3] = ["systemmsg_0004", "systemmsg_0008", "systemmsg_0012"];
const SAY_SURE: &str = "systemmsg_0016";
const SAY_YES: &str = "systemmsg_0020";
const SAY_NO: &str = "systemmsg_0024";

/// A place of a map (tables of `0x100154b0`).
struct Spot {
    /// The lit picture, in the map's sheet: left, top, width, height.
    chip: [u32; 4],
    /// Where it goes.
    at: (i32, i32),
    /// Where the face of who is there goes.
    face: (i32, i32),
    /// The places up, down, left and right of this one.
    keys: [usize; 4],
}

const fn spot(chip: [u32; 4], at: (i32, i32), face: (i32, i32), keys: [usize; 4]) -> Spot {
    Spot {
        chip,
        at,
        face,
        keys,
    }
}

/// The places of each map by area, and where the keys go from none.
const SPOTS: [([usize; 4], &[Spot]); 3] = [
    (
        [0, 0, 0, 0],
        &[
            spot([0, 0, 172, 116], (75, 103), (94, 83), [2, 3, 0, 3]),
            spot([172, 0, 182, 146], (190, 129), (197, 212), [3, 4, 3, 4]),
            spot([354, 0, 204, 125], (200, 36), (279, 15), [2, 3, 0, 3]),
            spot([558, 0, 306, 162], (146, 82), (333, 72), [2, 1, 0, 4]),
            spot([0, 162, 318, 246], (257, 59), (392, 182), [3, 4, 1, 4]),
        ],
    ),
    (
        [2, 2, 2, 2],
        &[
            spot([0, 0, 172, 116], (75, 103), (94, 83), [2, 2, 2, 2]),
            spot([172, 0, 182, 146], (190, 129), (197, 212), [3, 4, 3, 4]),
            spot([354, 0, 204, 125], (200, 36), (279, 15), [2, 3, 2, 3]),
            spot([558, 0, 306, 162], (146, 82), (333, 72), [2, 1, 3, 4]),
            spot([0, 162, 318, 246], (257, 59), (392, 182), [3, 8, 1, 4]),
            spot([318, 162, 206, 104], (343, 398), (423, 369), [8, 7, 8, 9]),
            spot([524, 162, 226, 136], (385, 280), (445, 262), [2, 2, 2, 2]),
            spot([750, 162, 250, 148], (391, 413), (485, 410), [5, 7, 5, 9]),
            spot([0, 408, 250, 148], (225, 330), (297, 330), [4, 5, 8, 5]),
            spot([250, 408, 226, 136], (515, 345), (579, 330), [4, 7, 5, 9]),
        ],
    ),
    (
        [0, 0, 0, 0],
        &[
            spot([0, 0, 150, 106], (221, 345), (244, 320), [2, 4, 0, 1]),
            spot([150, 0, 330, 264], (365, 165), (494, 225), [3, 4, 0, 1]),
            spot([0, 106, 78, 100], (219, 171), (213, 145), [3, 0, 2, 1]),
            spot([0, 264, 432, 96], (251, 75), (424, 41), [3, 1, 2, 3]),
            spot([0, 360, 484, 104], (223, 458), (422, 435), [1, 4, 4, 4]),
        ],
    ),
];

/// The night map shows nobody in the first place (`Map_Open`).
const NIGHT: usize = 1;
const FACE_SIZE: (u32, u32) = (98, 62);
const FACES: i32 = 8;

/// The uniforms stand in another order on the screen than in the sheet
/// (`0x100155ec`, `0x1001561c`): blue, white, green.
const UNIFORM_SIZE: (u32, u32) = (362, 548);
const UNIFORMS_AT: [(i32, i32); 3] = [(220, 52), (20, 52), (420, 52)];
/// Left and right of each uniform, and from none (`0x10015650`,
/// `0x10015660`).
const UNIFORM_LEFT: [usize; 3] = [1, 2, 0];
const UNIFORM_RIGHT: [usize; 3] = [2, 0, 1];
const UNIFORM_FROM_NONE: (usize, usize) = (2, 1);

const PANEL: [u32; 4] = [0, 0, 386, 90];
const PANEL_AT: (i32, i32) = (208, 362);
/// はい and いいえ, lit.
const ANSWERS: [[u32; 4]; 2] = [[0, 90, 100, 28], [100, 90, 100, 28]];
const ANSWERS_AT: [(i32, i32); 2] = [(288, 413), (414, 413)];
const YES: usize = 0;
/// Where `KAKUNIN.CMAP` starts.
const ANSWERS_MAP_AT: (i32, i32) = (288, 413);

/// What the player did, for the game to carry out. Each line is a sound
/// effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    /// The screen cross-fades to what it shows now.
    Turn(&'static str),
    /// It changed at once.
    Say(&'static str),
    /// It is over, with this result.
    Answer(Option<&'static str>, i32),
}

/// A picture and where it goes.
type Piece = (Sprite, (i32, i32));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Map(usize),
    Uniforms,
    /// One uniform, whole.
    Shown(usize),
    /// Whether it is the one.
    Sure(usize),
}

/// The screen being shown.
#[derive(Debug, Clone)]
pub struct Screen {
    view: View,
    base: Arc<Sprite>,
    areas: Cmap,
    /// The lit picture of each place.
    lights: Vec<Piece>,
    /// Always there, over the lights.
    faces: Vec<Piece>,
    confirm: Option<Confirm>,
    lit: Option<usize>,
    /// Where the mouse was when it last counted as moved.
    pointer: (i32, i32),
}

/// What the uniform screen asks with.
#[derive(Debug, Clone)]
struct Confirm {
    pictures: Vec<Arc<Sprite>>,
    areas: Cmap,
    panel: Piece,
    answers: Vec<Piece>,
    /// The mouse on the screen before.
    pointer: (i32, i32),
}

fn picture(assets: &mut Assets, name: &str) -> Result<Arc<Sprite>, String> {
    let path = format!("GRAPHIC/{name}");
    assets.sprite(&path).ok_or_else(|| format!("no {path}"))
}

fn click_map(assets: &mut Assets, name: &str) -> Result<Cmap, String> {
    let path = format!("GRAPHIC/{name}");
    assets.click_map(&path).ok_or_else(|| format!("no {path}"))
}

fn piece(sheet: &Sprite, [x, y, w, h]: [u32; 4], at: (i32, i32)) -> Piece {
    (cut(sheet, x, y, w, h), at)
}

impl Screen {
    /// `Map_Open` (`0x10001f30`). `who` is the variable `CHAR_<place>` of
    /// a place number.
    pub fn map(
        map: i32,
        assets: &mut Assets,
        who: impl Fn(u8) -> i32,
        pointer: (i32, i32),
    ) -> Result<Self, String> {
        let n = (usize::try_from(map).ok())
            .filter(|&n| n < MAPS.len())
            .ok_or_else(|| format!("no map {map}"))?;
        let (data, spots) = (&MAPS[n], SPOTS[n].1);
        let sheet = picture(assets, data.chips)?;
        let cells = picture(assets, "MAP/FACE.TEXB")?;
        // The face of the first place is over all the others.
        let faces = (spots.iter().zip(data.places).enumerate())
            .rev()
            .filter(|(area, _)| (n, *area) != (NIGHT, 0))
            .filter_map(|(_, (spot, &place))| {
                let cell = match who(place) {
                    14 => 7,
                    v => v - 2,
                };
                let (w, h) = FACE_SIZE;
                (0..FACES)
                    .contains(&cell)
                    .then(|| piece(&cells, [0, cell as u32 * h, w, h], spot.face))
            })
            .collect();
        let mut screen = Self {
            view: View::Map(n),
            base: picture(assets, data.picture)?,
            areas: click_map(assets, data.click_map)?,
            lights: (spots.iter())
                .map(|s| piece(&sheet, s.chip, s.at))
                .collect(),
            faces,
            confirm: None,
            lit: None,
            pointer,
        };
        screen.lit = screen.at(pointer);
        Ok(screen)
    }

    /// The uniform screen (`0x10004ec0`), with the first one lit wherever
    /// the mouse is, and what it says.
    pub fn uniforms(
        assets: &mut Assets,
        pointer: (i32, i32),
    ) -> Result<(Self, &'static str), String> {
        let sheet = picture(assets, "UNIFORM/UNICHOICE.TEXB")?;
        let answers = picture(assets, "UNIFORM/KAKUNIN.TEXB")?;
        let (w, h) = UNIFORM_SIZE;
        let confirm = Confirm {
            pictures: ["A", "B", "C"]
                .iter()
                .map(|c| picture(assets, &format!("UNIFORM/KAKUNIN_{c}.CGD")))
                .collect::<Result<_, _>>()?,
            areas: click_map(assets, "UNIFORM/KAKUNIN.CMAP")?,
            panel: piece(&answers, PANEL, PANEL_AT),
            answers: (ANSWERS.iter().zip(ANSWERS_AT))
                .map(|(&part, at)| piece(&answers, part, at))
                .collect(),
            pointer,
        };
        let screen = Self {
            view: View::Uniforms,
            base: picture(assets, "UNIFORM/UNICHOICE.CGD")?,
            areas: click_map(assets, "UNIFORM/UNICHOICE.CMAP")?,
            lights: (UNIFORMS_AT.iter().zip(0..))
                .map(|(&at, i)| piece(&sheet, [i * w, 0, w, h], at))
                .collect(),
            faces: Vec::new(),
            confirm: Some(confirm),
            lit: Some(0),
            pointer,
        };
        Ok((screen, SAY_CHOOSE))
    }

    /// The place at `point`.
    fn at(&self, (x, y): (i32, i32)) -> Option<usize> {
        let (area, count) = match (self.view, &self.confirm) {
            (View::Shown(_), _) => return None,
            (View::Sure(_), Some(c)) => {
                let (left, top) = ANSWERS_MAP_AT;
                (c.areas.region_at(x - left, y - top), c.answers.len())
            }
            _ => (self.areas.region_at(x, y), self.lights.len()),
        };
        usize::from(area).checked_sub(1).filter(|&a| a < count)
    }

    /// The mouse is at `point`.
    pub fn point(&mut self, point: (i32, i32)) {
        let (dx, dy) = (point.0 - self.pointer.0, point.1 - self.pointer.1);
        if dx.abs() >= MOVED || dy.abs() >= MOVED {
            self.pointer = point;
            self.lit = self.at(point);
        }
    }

    /// An arrow key.
    pub fn key(&mut self, key: Key) {
        let Some(side) = [Key::Up, Key::Down, Key::Left, Key::Right]
            .iter()
            .position(|&k| k == key)
        else {
            return;
        };
        let sideways = side >= 2;
        self.lit = match self.view {
            View::Map(n) => {
                let (none, spots) = SPOTS[n];
                Some(self.lit.map_or(none, |lit| spots[lit].keys)[side])
            }
            View::Uniforms if sideways => Some(match (self.lit, key == Key::Left) {
                (Some(lit), true) => UNIFORM_LEFT[lit],
                (Some(lit), false) => UNIFORM_RIGHT[lit],
                (None, true) => UNIFORM_FROM_NONE.0,
                (None, false) => UNIFORM_FROM_NONE.1,
            }),
            View::Sure(_) if sideways => Some(match self.lit {
                Some(lit) => 1 - lit,
                None if key == Key::Left => 1,
                None => 0,
            }),
            _ => self.lit,
        };
    }

    /// A click at `point`: it takes the lit place if it is there.
    pub fn click(&mut self, point: (i32, i32)) -> Option<Cue> {
        self.point(point);
        let there = self.lit == self.at(point);
        match self.view {
            View::Shown(_) => self.ask(point),
            // Off both answers is as good as いいえ.
            View::Sure(_) if there && self.lit.is_none() => self.back(),
            _ if there => self.enter(point),
            _ => None,
        }
    }

    /// Enter, with the mouse at `point`.
    pub fn enter(&mut self, point: (i32, i32)) -> Option<Cue> {
        if let View::Shown(_) = self.view {
            return self.ask(point);
        }
        let lit = self.lit?;
        match self.view {
            View::Map(n) => Some(Cue::Answer(None, MAPS[n].places[lit].into())),
            View::Uniforms => {
                if let Some(c) = &mut self.confirm {
                    c.pointer = self.pointer;
                }
                self.view = View::Shown(lit);
                self.lit = None;
                Some(Cue::Turn(SAY_UNIFORM[lit]))
            }
            View::Sure(n) if lit == YES => Some(Cue::Answer(Some(SAY_YES), n as i32)),
            _ => self.back(),
        }
    }

    /// The right button or Escape: away from the uniform shown.
    pub fn cancel(&mut self) -> Option<Cue> {
        matches!(self.view, View::Shown(_) | View::Sure(_)).then(|| self.back())?
    }

    fn ask(&mut self, point: (i32, i32)) -> Option<Cue> {
        let View::Shown(n) = self.view else {
            return None;
        };
        self.view = View::Sure(n);
        self.pointer = point;
        self.lit = self.at(point);
        Some(Cue::Say(SAY_SURE))
    }

    /// Back to the uniforms as they were left.
    fn back(&mut self) -> Option<Cue> {
        let (View::Shown(n) | View::Sure(n)) = self.view else {
            return None;
        };
        self.view = View::Uniforms;
        self.lit = Some(n);
        if let Some(c) = &self.confirm {
            self.pointer = c.pointer;
        }
        Some(Cue::Turn(SAY_NO))
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        let mut pieces: Vec<&Piece> = Vec::new();
        let base = if let (View::Shown(n) | View::Sure(n), Some(c)) = (self.view, &self.confirm) {
            if let View::Sure(_) = self.view {
                pieces.push(&c.panel);
                pieces.extend(self.lit.map(|lit| &c.answers[lit]));
            }
            &c.pictures[n]
        } else {
            pieces.extend(self.lit.map(|lit| &self.lights[lit]));
            pieces.extend(&self.faces);
            &self.base
        };
        canvas.draw(base, 0, 0, 255);
        for (sprite, (x, y)) in pieces {
            canvas.draw(sprite, *x, *y, 255);
        }
    }

    /// Whether this is a map.
    #[cfg(test)]
    pub fn is_map(&self) -> bool {
        matches!(self.view, View::Map(_))
    }

    #[cfg(test)]
    pub fn lit(&self) -> Option<usize> {
        self.lit
    }

    #[cfg(test)]
    pub fn faces(&self) -> usize {
        self.faces.len()
    }

    /// The box of the pixels of each area of the click map (left, top,
    /// right, bottom, inclusive) and of the picture that lights it.
    #[cfg(test)]
    pub fn boxes(&self) -> Vec<([i32; 4], [i32; 4])> {
        let width = self.areas.width as usize;
        let mut areas = vec![[i32::MAX, i32::MAX, -1, -1]; self.lights.len()];
        for (i, &id) in self.areas.ids.iter().enumerate() {
            let Some(b) = usize::from(id)
                .checked_sub(1)
                .and_then(|a| areas.get_mut(a))
            else {
                continue;
            };
            let (x, y) = ((i % width) as i32, (i / width) as i32);
            *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
        (areas.into_iter().zip(&self.lights))
            .map(|(area, (s, (x, y)))| {
                let end = (x + s.width as i32 - 1, y + s.height as i32 - 1);
                (area, [*x, *y, end.0, end.1])
            })
            .collect()
    }

    /// The results the mouse can get, with a point that gives each.
    #[cfg(test)]
    pub fn answers(&self) -> Vec<(i32, (i32, i32))> {
        let width = self.areas.width as usize;
        (0..self.lights.len())
            .filter_map(|lit| {
                let i = (self.areas.ids.iter()).position(|&id| usize::from(id) == lit + 1)?;
                let n = match self.view {
                    View::Map(n) => MAPS[n].places[lit].into(),
                    _ => lit as i32,
                };
                Some((n, ((i % width) as i32, (i / width) as i32)))
            })
            .collect()
    }
}
