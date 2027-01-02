//! The game's own screens (`SummerRadish.sdll`, `SummerRadish2.sdll`): the
//! maps of `MAPSELECT` and the uniforms of `UNISELECT`, each with its
//! picture, a click map and what is drawn over the place that is lit.
//!
//! The mouse lights the place under it once it has moved four pixels or
//! more; the keys go from place to place by the program's own tables
//! (Ver1.1: `Map_Run` `0x10001510`, `Uniform_Run` `0x100052c0`; Summer
//! Radish 2: `Map_Run` `0x10001980`, `Uniform_Open` `0x10003720`). A
//! uniform is then shown whole, and asked about after a click.

use std::sync::Arc;

use overflow_mainsystem::Cmap;
use overflow_mainsystem::xml_script::{MAPS, PlaceMap, SUMMER_RADISH2_MAPS};
use vnr_core::{Canvas, Key, Sprite};
use vnr_mainsystem::message::cut;

use crate::Edition;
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

/// `SummerRadish2.sdll` plays this after いいえ as 1.1 does, but its
/// `SOUND.cmp` does not hold it: nothing is heard.
const SAY_NO: &str = "systemmsg_0024";

/// A place of a map (tables of `0x100154b0`).
#[derive(Debug)]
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
type Spots = ([usize; 4], &'static [Spot]);

/// Ver1.1's maps.
const SPOTS: [Spots; 3] = [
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

/// Summer Radish 2's eleven places, the same on its four maps (table at
/// `0x10016070` for the keys): with nothing lit, up and left light the
/// last area and down and right the second; the code reads the row after
/// the lit one, so up and left stay, down and right go two on (9 to 0),
/// and from the last area no key moves.
const SPOTS2: &[Spot] = &[
    spot([0, 0, 231, 213], (208, 386), (322, 449), [0, 2, 0, 2]),
    spot([232, 0, 236, 197], (431, 350), (569, 398), [1, 3, 1, 3]),
    spot([469, 0, 247, 202], (299, 260), (422, 324), [2, 4, 2, 4]),
    spot([717, 0, 174, 127], (409, 197), (411, 194), [3, 5, 3, 5]),
    spot([0, 214, 169, 122], (581, 319), (662, 319), [4, 6, 4, 6]),
    spot([170, 214, 185, 134], (491, 146), (519, 140), [5, 7, 5, 7]),
    spot([356, 214, 157, 231], (642, 217), (703, 242), [6, 8, 6, 8]),
    spot([514, 214, 270, 210], (45, 0), (225, 64), [7, 9, 7, 9]),
    spot([0, 446, 235, 187], (65, 193), (134, 308), [8, 10, 8, 10]),
    spot([236, 446, 184, 134], (560, 95), (655, 144), [9, 0, 9, 0]),
    spot([421, 446, 303, 198], (319, 0), (416, 87), [10, 10, 10, 10]),
];
const SPOTS2_FROM_NONE: [usize; 4] = [10, 1, 10, 1];

/// How each game draws its maps.
struct MapLayout {
    maps: &'static [PlaceMap],
    spots: &'static [Spots],
    face_size: (u32, u32),
    /// The cell of `MAP/FACE.TEXB` for the value of `CHAR_<place>`.
    face: fn(i32) -> i32,
    /// The map whose first place shows nobody.
    faceless: Option<usize>,
    /// What opening each map plays.
    opening: fn(usize) -> Option<&'static str>,
    /// The day, the time and the lit place's name (Summer Radish 2).
    labels: bool,
}

/// Ver1.1 (`Map_Open` `0x10001f30`): cell `v` − 2 of 98 × 62, 14 being
/// cell 7; the night map shows nobody in the first place.
const MAPS1: MapLayout = MapLayout {
    maps: &MAPS,
    spots: &SPOTS,
    face_size: (98, 62),
    face: |v| match v {
        14 => 7,
        v => v - 2,
    },
    faceless: Some(1),
    opening: |_| None,
    labels: false,
};

/// Summer Radish 2: cell `v` − 1 of 90 × 90, from 10 on the last (the
/// unknown face); the morning map opens with its own sound.
const MAPS2: MapLayout = MapLayout {
    maps: &SUMMER_RADISH2_MAPS,
    spots: &[
        (SPOTS2_FROM_NONE, SPOTS2),
        (SPOTS2_FROM_NONE, SPOTS2),
        (SPOTS2_FROM_NONE, SPOTS2),
        (SPOTS2_FROM_NONE, SPOTS2),
    ],
    face_size: (90, 90),
    face: |v| if v > 9 { 5 } else { v - 1 },
    faceless: None,
    opening: |map| {
        Some(if map == 0 {
            "SE/SELMAP/018"
        } else {
            "SE/SELMAP/016"
        })
    },
    labels: true,
};

/// Summer Radish 2's day (`DATE` − 801, of 14) and time of day (the map),
/// from `MAP/TIME.TEXB`, and the lit place's name, from
/// `MAP/MAPNAME.TEXB`.
const DAY: ([u32; 4], (i32, i32)) = ([55, 0, 104, 32], (637, 37));
const DAYS: i32 = 14;
const FIRST_DATE: i32 = 801;
const TIME: ([u32; 4], (i32, i32)) = ([0, 0, 55, 32], (741, 37));
const NAME: ([u32; 4], (i32, i32)) = ([0, 0, 210, 75], (28, 494));

/// How each game draws its uniform screen.
#[derive(Debug)]
struct UniformLayout {
    /// Each uniform's lit picture is a cell of the sheet, in a row.
    cell: (u32, u32),
    at: [(i32, i32); 3],
    /// Each uniform whole.
    shown: [&'static str; 3],
    panel: ([u32; 4], (i32, i32)),
    /// はい and いいえ, lit.
    answers: [([u32; 4], (i32, i32)); 2],
    /// Where `KAKUNIN.CMAP` starts.
    answers_map_at: (i32, i32),
    /// The sound of opening, of each uniform, of the question, of はい, of
    /// leaving a uniform and of いいえ.
    say_choose: &'static str,
    say_uniform: [&'static str; 3],
    say_sure: &'static str,
    say_yes: &'static str,
    say_leave: &'static str,
    say_no: &'static str,
}

/// Ver1.1 (`0x10004ec0`): the uniforms stand in another order on the
/// screen than in the sheet (`0x100155ec`, `0x1001561c`): blue, white,
/// green.
const UNIFORMS1: UniformLayout = UniformLayout {
    cell: (362, 548),
    at: [(220, 52), (20, 52), (420, 52)],
    shown: [
        "UNIFORM/KAKUNIN_A.CGD",
        "UNIFORM/KAKUNIN_B.CGD",
        "UNIFORM/KAKUNIN_C.CGD",
    ],
    panel: ([0, 0, 386, 90], (208, 362)),
    answers: [
        ([0, 90, 100, 28], (288, 413)),
        ([100, 90, 100, 28], (414, 413)),
    ],
    answers_map_at: (288, 413),
    say_choose: "systemmsg_0000",
    say_uniform: ["systemmsg_0004", "systemmsg_0008", "systemmsg_0012"],
    say_sure: "systemmsg_0016",
    say_yes: "systemmsg_0020",
    say_leave: SAY_NO,
    say_no: SAY_NO,
};

/// Summer Radish 2 (`Uniform_Open` `0x10003720`): the first uniform in the
/// middle.
const UNIFORMS2: UniformLayout = UniformLayout {
    cell: (375, 600),
    at: [(208, 0), (0, 0), (425, 0)],
    shown: [
        "UNIFORM/deccru.CGD",
        "UNIFORM/declem.CGD",
        "UNIFORM/decsuk.CGD",
    ],
    panel: ([0, 0, 387, 92], (209, 363)),
    answers: [
        ([0, 92, 133, 30], (257, 410)),
        ([133, 92, 133, 30], (416, 410)),
    ],
    answers_map_at: (209, 363),
    say_choose: "SE/SELUNI/000",
    say_uniform: ["SE/SELUNI/004", "SE/SELUNI/002", "SE/SELUNI/006"],
    say_sure: "SE/SELUNI/008",
    say_yes: "SE/SELUNI/014",
    say_leave: "SE/SELUNI/010",
    say_no: SAY_NO,
};

/// Left and right of each uniform, and from none (Ver1.1 `0x10015650`,
/// `0x10015660`; Summer Radish 2 `0x100164a0`, `0x100164b0`: the same).
const UNIFORM_LEFT: [usize; 3] = [1, 2, 0];
const UNIFORM_RIGHT: [usize; 3] = [2, 0, 1];
const UNIFORM_FROM_NONE: (usize, usize) = (2, 1);
const YES: usize = 0;

fn map_layout(edition: Edition) -> &'static MapLayout {
    match edition {
        // ＬＯＳＴ－Ｍ has no map screen.
        Edition::Vacation | Edition::LostM => &MAPS1,
        Edition::Two => &MAPS2,
    }
}

fn uniform_layout(edition: Edition) -> &'static UniformLayout {
    match edition {
        // ＬＯＳＴ－Ｍ has no uniform screen.
        Edition::Vacation | Edition::LostM => &UNIFORMS1,
        Edition::Two => &UNIFORMS2,
    }
}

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
    /// The place number of each area of a map.
    places: &'static [u8],
    /// Where the keys go on a map.
    spots: Spots,
    /// Each place's name, under the lights.
    names: Vec<Piece>,
    /// Always there, under the lights: the day and the time.
    labels: Vec<Piece>,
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
    layout: &'static UniformLayout,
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

/// Cell `n` of a column of cells the size of `part`'s, if the sheet has it.
fn cell(sheet: &Sprite, n: i32, ([x, y, w, h], at): ([u32; 4], (i32, i32))) -> Option<Piece> {
    let top = y + h * u32::try_from(n).ok()?;
    (top + h <= sheet.height).then(|| piece(sheet, [x, top, w, h], at))
}

impl Screen {
    /// `Map_Open` (Ver1.1 `0x10001f30`, Summer Radish 2 `0x100034b0`), and
    /// what it plays. `var` reads a variable: `CHAR_<place>` for the faces,
    /// `DATE` for the day.
    pub fn map(
        edition: Edition,
        map: i32,
        assets: &mut Assets,
        var: impl Fn(&str) -> i32,
        pointer: (i32, i32),
    ) -> Result<(Self, Option<&'static str>), String> {
        let layout = map_layout(edition);
        let n = (usize::try_from(map).ok())
            .filter(|&n| n < layout.maps.len())
            .ok_or_else(|| format!("no map {map}"))?;
        let (data, spots) = (&layout.maps[n], layout.spots[n].1);
        let names = edition.places();
        let sheet = picture(assets, data.chips)?;
        let cells = picture(assets, "MAP/FACE.TEXB")?;
        let (w, h) = layout.face_size;
        // The face of the first place is over all the others.
        let faces = (spots.iter().zip(data.places).enumerate())
            .rev()
            .filter(|(area, _)| layout.faceless != Some(n) || *area != 0)
            .filter_map(|(_, (spot, &place))| {
                let v = var(&format!("CHAR_{}", names[usize::from(place)]));
                cell(&cells, (layout.face)(v), ([0, 0, w, h], spot.face))
            })
            .collect();
        let (mut labels, mut place_names) = (Vec::new(), Vec::new());
        if layout.labels {
            let time = picture(assets, "MAP/TIME.TEXB")?;
            let day = var("DATE") - FIRST_DATE;
            labels.extend(
                (0..DAYS)
                    .contains(&day)
                    .then(|| cell(&time, day, DAY))
                    .flatten(),
            );
            labels.extend(cell(&time, n as i32, TIME));
            let sheet = picture(assets, "MAP/MAPNAME.TEXB")?;
            place_names = (data.places.iter())
                .map(|&place| cell(&sheet, place.into(), NAME))
                .collect::<Option<_>>()
                .ok_or("MAP/MAPNAME.TEXB: too few names")?;
        }
        let mut screen = Self {
            view: View::Map(n),
            base: picture(assets, data.picture)?,
            areas: click_map(assets, data.click_map)?,
            places: data.places,
            spots: layout.spots[n],
            names: place_names,
            labels,
            lights: (spots.iter())
                .map(|s| piece(&sheet, s.chip, s.at))
                .collect(),
            faces,
            confirm: None,
            lit: None,
            pointer,
        };
        screen.lit = screen.at(pointer);
        Ok((screen, (layout.opening)(n)))
    }

    /// The uniform screen (Ver1.1 `0x10004ec0`, Summer Radish 2
    /// `0x10003720`), with the first one lit wherever the mouse is, and
    /// what it says.
    pub fn uniforms(
        edition: Edition,
        assets: &mut Assets,
        pointer: (i32, i32),
    ) -> Result<(Self, &'static str), String> {
        let layout = uniform_layout(edition);
        let sheet = picture(assets, "UNIFORM/UNICHOICE.TEXB")?;
        let answers = picture(assets, "UNIFORM/KAKUNIN.TEXB")?;
        let (w, h) = layout.cell;
        let confirm = Confirm {
            layout,
            pictures: (layout.shown.iter())
                .map(|name| picture(assets, name))
                .collect::<Result<_, _>>()?,
            areas: click_map(assets, "UNIFORM/KAKUNIN.CMAP")?,
            panel: piece(&answers, layout.panel.0, layout.panel.1),
            answers: (layout.answers.iter())
                .map(|&(part, at)| piece(&answers, part, at))
                .collect(),
            pointer,
        };
        let screen = Self {
            view: View::Uniforms,
            base: picture(assets, "UNIFORM/UNICHOICE.CGD")?,
            areas: click_map(assets, "UNIFORM/UNICHOICE.CMAP")?,
            places: &[],
            spots: ([0; 4], &[]),
            names: Vec::new(),
            labels: Vec::new(),
            lights: (layout.at.iter().zip(0..))
                .map(|(&at, i)| piece(&sheet, [i * w, 0, w, h], at))
                .collect(),
            faces: Vec::new(),
            confirm: Some(confirm),
            lit: Some(0),
            pointer,
        };
        Ok((screen, layout.say_choose))
    }

    /// The place at `point`.
    fn at(&self, (x, y): (i32, i32)) -> Option<usize> {
        let (area, count) = match (self.view, &self.confirm) {
            (View::Shown(_), _) => return None,
            (View::Sure(_), Some(c)) => {
                let (left, top) = c.layout.answers_map_at;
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
            View::Map(_) => {
                let (none, spots) = self.spots;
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
        match (self.view, &mut self.confirm) {
            (View::Map(_), _) => Some(Cue::Answer(None, self.places[lit].into())),
            (View::Uniforms, Some(c)) => {
                c.pointer = self.pointer;
                self.view = View::Shown(lit);
                self.lit = None;
                Some(Cue::Turn(c.layout.say_uniform[lit]))
            }
            (View::Sure(n), Some(c)) if lit == YES => {
                Some(Cue::Answer(Some(c.layout.say_yes), n as i32))
            }
            _ => self.back(),
        }
    }

    /// The right button or Escape: away from the uniform shown.
    pub fn cancel(&mut self) -> Option<Cue> {
        self.can_cancel().then(|| self.back())?
    }

    /// Whether a uniform is shown, which the right button leaves.
    pub fn can_cancel(&self) -> bool {
        matches!(self.view, View::Shown(_) | View::Sure(_))
    }

    fn ask(&mut self, point: (i32, i32)) -> Option<Cue> {
        let (View::Shown(n), Some(c)) = (self.view, &self.confirm) else {
            return None;
        };
        let line = c.layout.say_sure;
        self.view = View::Sure(n);
        self.pointer = point;
        self.lit = self.at(point);
        Some(Cue::Say(line))
    }

    /// Back to the uniforms as they were left.
    fn back(&mut self) -> Option<Cue> {
        let (View::Shown(n) | View::Sure(n), Some(c)) = (self.view, &self.confirm) else {
            return None;
        };
        let line = match self.view {
            View::Shown(_) => c.layout.say_leave,
            _ => c.layout.say_no,
        };
        self.view = View::Uniforms;
        self.lit = Some(n);
        self.pointer = c.pointer;
        Some(Cue::Turn(line))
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
            // Back to front: the lit place's name, the day and time, the
            // light and the faces.
            pieces.extend(self.lit.and_then(|lit| self.names.get(lit)));
            pieces.extend(self.labels.iter().rev());
            pieces.extend(self.lit.map(|lit| &self.lights[lit]));
            pieces.extend(&self.faces);
            &self.base
        };
        canvas.draw(base, 0, 0, 255);
        for (sprite, (x, y)) in pieces {
            canvas.draw_7bit(sprite, *x, *y);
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
                    View::Map(_) => self.places[lit].into(),
                    _ => lit as i32,
                };
                Some((n, ((i % width) as i32, (i / width) as i32)))
            })
            .collect()
    }
}
