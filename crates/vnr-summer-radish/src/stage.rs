//! The scene (`Graphic.sdll`): a background or an event picture, and the
//! characters over it.
//!
//! The `LOAD` functions change the next screen and `WIPE` brings it in
//! ([`Stage`] is what one screen holds). A character has a slot, which is
//! also their number, and stands at one of the three positions of
//! `GRAPHIC.INI`.
//!
//! A new background or event picture takes the characters away
//! (`FUN_10004d50`). The picture of `LOADADDCHAR`, a mouth for a sprite
//! drawn without one, shows over whatever its slot holds until the slot is
//! erased (`FUN_10003070` builds the screen).

use overflow_mainsystem::ini::Profile;
use overflow_mainsystem::xml_script::POSITION_UNLESS_ALONE;
use vnr_core::{Canvas, Color};
use vnr_mainsystem::stage::ScreenMouth;

use crate::assets::Assets;

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 600;

/// The bottom layer, by member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Base {
    Background(String),
    Event(String),
}

/// A character on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Figure {
    pub slot: i32,
    /// The member, `GRAPHIC/ST_MAI1b.CHR`.
    pub path: String,
    /// `LOADCHAR`'s argument.
    pub position: i32,
    /// Where they stand, an index into [`Positions`].
    pub place: usize,
}

/// What one screen shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stage {
    pub base: Option<Base>,
    /// Where the bottom layer's top left is (`LOADBACK`'s `x`, `y`), moved
    /// by `SCROLLCG`.
    pub at: (i32, i32),
    pub figures: Vec<Figure>,
    /// Pictures of `LOADADDCHAR` by slot.
    pub added: Vec<(i32, String)>,
    /// Characters came or went since they were last laid out.
    moved: bool,
}

/// `[Charactor]` of `GRAPHIC.INI`: how far each position is moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Positions(pub Vec<i32>);

impl Positions {
    pub fn read(ini: &Profile) -> Self {
        let max = ini.int("Charactor", "PositionMax", 3).max(1) as usize;
        let mut list: Vec<i32> = (ini.get("Charactor", "Position").unwrap_or(""))
            .split(',')
            .filter_map(|n| n.trim().parse().ok())
            .take(max)
            .collect();
        if list.is_empty() {
            list = vec![0, -200, 200];
        }
        Self(list)
    }

    fn x(&self, place: usize) -> i32 {
        self.0.get(place).copied().unwrap_or(0)
    }
}

impl Stage {
    pub fn load_back(&mut self, path: String, at: (i32, i32)) {
        self.base = Some(Base::Background(path));
        self.at = at;
        self.clear_characters();
    }

    pub fn load_event(&mut self, path: String, at: (i32, i32)) {
        self.base = Some(Base::Event(path));
        self.at = at;
        self.clear_characters();
    }

    /// `Graphic_MoveEvent` (`0x100012e0`): only an event picture moves.
    pub fn move_event(&mut self, at: (i32, i32)) -> bool {
        let event = matches!(self.base, Some(Base::Event(_)));
        if event {
            self.at = at;
        }
        event
    }

    fn clear_characters(&mut self) {
        self.figures.clear();
        self.added.clear();
    }

    /// `Graphic_LoadChar` (`0x10004b00`): the character of `slot`, in
    /// place of the one there.
    pub fn load_char(&mut self, slot: i32, path: String, position: i32) {
        self.moved = true;
        match self.figures.iter_mut().find(|f| f.slot == slot) {
            Some(f) => {
                f.path = path;
                f.position = position;
            }
            None => self.figures.push(Figure {
                slot,
                path,
                position,
                place: 0,
            }),
        }
    }

    /// `Graphic_LoadAddChar` (`0x10004c40`).
    pub fn load_added(&mut self, slot: i32, path: String) {
        match self.added.iter_mut().find(|(s, _)| *s == slot) {
            Some((_, old)) => *old = path,
            None => self.added.push((slot, path)),
        }
    }

    /// `Graphic_EraseChar` (`0x10003fd0`).
    pub fn erase_char(&mut self, slot: i32) {
        self.moved = true;
        self.figures.retain(|f| f.slot != slot);
        self.added.retain(|(s, _)| *s != slot);
    }

    /// `Graphic_LayoutChars` (`0x10001cc0`): gives every character a
    /// place out of `count`, in the order they were loaded. A place holds
    /// one character: one without a position of their own gives way to the
    /// next that wants it, and against one placed by number the newcomer
    /// keeps the place they had.
    pub fn lay_out(&mut self, count: usize) {
        if !std::mem::take(&mut self.moved) {
            return;
        }
        let people = self.figures.len();
        let alone = people == 1;
        let mut taken: Vec<Option<usize>> = vec![None; count];
        for i in 0..people {
            let f = &self.figures[i];
            let mut place = match f.position {
                _ if alone && (f.position < 0 || f.position & POSITION_UNLESS_ALONE != 0) => 0,
                p if p < 0 => f.place,
                p if p & POSITION_UNLESS_ALONE != 0 => (p & 0xffff) as usize,
                p => p as usize,
            };
            if place >= count {
                place = 0;
            }
            if let Some(there) = taken[place] {
                if self.figures[there].position >= 0 {
                    continue;
                }
                if let Some(free) = (0..count).find(|&p| p != place && taken[p].is_none()) {
                    taken[free] = Some(there);
                    self.figures[there].place = free;
                }
            }
            taken[place] = Some(i);
            self.figures[i].place = place;
        }
        // Of two, one without a position leaves the middle.
        if count > 2
            && people == 2
            && let Some(middle) = taken[0]
            && self.figures[middle].position < 0
            && let Some(side) = [1, 2].into_iter().find(|&p| taken[p].is_none())
        {
            self.figures[middle].place = side;
        }
    }

    /// Each picture over the bottom layer with its slot and position,
    /// back to front: who was loaded first stands before the others, and
    /// the picture added to a slot before its character.
    fn layers<'a>(&'a self, positions: &Positions) -> Vec<(i32, &'a str, i32)> {
        let mut out = Vec::new();
        for f in self.figures.iter().rev() {
            let x = positions.x(f.place);
            out.push((f.slot, f.path.as_str(), x));
            let added = self.added.iter().find(|(s, _)| *s == f.slot);
            out.extend(added.map(|(_, path)| (f.slot, path.as_str(), x)));
        }
        out
    }

    /// Draws the screen.
    pub fn paint(&self, canvas: &mut Canvas, assets: &mut Assets, positions: &Positions) {
        canvas.clear(Color::BLACK);
        if let Some(Base::Background(path) | Base::Event(path)) = &self.base
            && let Some(p) = assets.picture(path)
        {
            canvas.draw(&p.sprite, p.x + self.at.0, p.y + self.at.1, 255);
        }
        for (_, path, x) in self.layers(positions) {
            if let Some(p) = assets.picture(path) {
                canvas.draw(&p.sprite, p.x + x, p.y, 255);
            }
        }
    }

    /// The mouths a sprite in front covers, for the tests.
    #[cfg(test)]
    pub fn covered_mouths(&self, assets: &mut Assets, positions: &Positions) -> Vec<String> {
        let layers = self.layers(positions);
        let mut out = Vec::new();
        for (i, (slot, path, x)) in layers.iter().enumerate() {
            let p = assets.picture(path).unwrap();
            for m in &p.mouths {
                let (w, h) = (m.frames[0].width as i32, m.frames[0].height as i32);
                let (mx, my) = (p.x + x + m.x, p.y + m.y);
                for (other, over, ox) in &layers[i + 1..] {
                    let q = assets.picture(over).unwrap();
                    let solid = |x: i32, y: i32| {
                        let (x, y) = (x - q.x - ox, y - q.y);
                        let (sw, sh) = (q.sprite.width as i32, q.sprite.height as i32);
                        (0..sw).contains(&x)
                            && (0..sh).contains(&y)
                            && q.sprite.pixels[((y * sw + x) * 4 + 3) as usize] > 0
                    };
                    let n = (my..my + h)
                        .flat_map(|y| (mx..mx + w).map(move |x| (x, y)))
                        .filter(|&(x, y)| solid(x, y))
                        .count();
                    if other != slot && n > 0 {
                        out.push(format!("{path} by {over}: {n} of {}", w * h));
                    }
                }
            }
        }
        out
    }

    /// The mouths of the screen and whose they are.
    pub fn mouths(&self, assets: &mut Assets, positions: &Positions) -> Vec<ScreenMouth> {
        let mut out = Vec::new();
        if let Some(Base::Event(path)) = &self.base
            && let Some(p) = assets.picture(path)
        {
            out.extend(p.mouths.into_iter().map(|m| ScreenMouth {
                character: m.character,
                x: p.x + self.at.0 + m.x,
                y: p.y + self.at.1 + m.y,
                mouth: m,
                closed_drawn: true,
                tint: 0,
            }));
        }
        for (_, path, x) in self.layers(positions) {
            let Some(p) = assets.picture(path) else {
                continue;
            };
            // A part moves with the voice of its own character
            // (`0x10001f20`), whom Ver1.1 always loads in the slot of the
            // same number; Summer Radish 2 does not.
            out.extend(p.mouths.into_iter().map(|m| ScreenMouth {
                character: m.character,
                x: p.x + x + m.x,
                y: p.y + m.y,
                mouth: m,
                closed_drawn: false,
                tint: 0,
            }));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(stage: &mut Stage) -> Vec<(i32, usize)> {
        stage.lay_out(3);
        (stage.figures.iter()).map(|f| (f.slot, f.place)).collect()
    }

    #[test]
    fn characters_are_laid_out_by_position() {
        let mut stage = Stage::default();
        stage.load_char(8, "a".into(), POSITION_UNLESS_ALONE | 1);
        assert_eq!(places(&mut stage), [(8, 0)]);
        stage.load_char(7, "b".into(), POSITION_UNLESS_ALONE | 2);
        assert_eq!(places(&mut stage), [(8, 1), (7, 2)]);
        stage.erase_char(8);
        assert_eq!(places(&mut stage), [(7, 0)]);

        // One without a position gives way to one placed by number.
        let mut stage = Stage::default();
        stage.load_char(3, "a".into(), -1);
        assert_eq!(places(&mut stage), [(3, 0)]);
        stage.load_char(5, "b".into(), 0);
        assert_eq!(places(&mut stage), [(3, 1), (5, 0)]);
        // Another picture in the slot starts from where the last one
        // stood, but without a number it leaves the middle to nobody.
        stage.load_char(5, "c".into(), -1);
        assert_eq!(places(&mut stage), [(3, 1), (5, 2)]);

        // Two that both came without one.
        let mut stage = Stage::default();
        stage.load_char(3, "a".into(), -1);
        stage.load_char(5, "b".into(), -1);
        assert_eq!(places(&mut stage), [(3, 1), (5, 2)]);
        // A place taken by number is not given up; a third fills in.
        let mut stage = Stage::default();
        stage.load_char(3, "a".into(), 1);
        stage.load_char(5, "b".into(), 1);
        assert_eq!(places(&mut stage), [(3, 1), (5, 0)]);
        stage.load_char(6, "c".into(), 9);
        assert_eq!(places(&mut stage), [(3, 1), (5, 0), (6, 0)]);
    }

    #[test]
    fn a_new_scene_starts_empty() {
        let mut stage = Stage::default();
        stage.load_event("GRAPHIC/EV_A.CGD".into(), (0, 0));
        stage.load_added(4, "GRAPHIC/ADDCHAR/ST_B2a.CHR".into());
        stage.load_char(4, "GRAPHIC/ST_B2A.CHR".into(), -1);
        let x = Positions(vec![5]);
        assert_eq!(stage.layers(&x).len(), 2);
        // The mouth stays with the slot, and the first to come is in front.
        stage.load_char(4, "GRAPHIC/ST_B1a.CHR".into(), -1);
        stage.load_char(7, "GRAPHIC/ST_C.CHR".into(), -1);
        assert_eq!(
            stage.layers(&x),
            [
                (7, "GRAPHIC/ST_C.CHR", 5),
                (4, "GRAPHIC/ST_B1a.CHR", 5),
                (4, "GRAPHIC/ADDCHAR/ST_B2a.CHR", 5)
            ]
        );
        stage.load_back("GRAPHIC/BG.BGD".into(), (3, 4));
        assert_eq!(stage.base, Some(Base::Background("GRAPHIC/BG.BGD".into())));
        assert!(stage.figures.is_empty() && stage.added.is_empty());
        // A background stays where it was put.
        assert!(!stage.move_event((-400, 0)));
        assert_eq!(stage.at, (3, 4));
        stage.load_event("GRAPHIC/EV10.CGD".into(), (0, 0));
        assert!(stage.move_event((-400, 0)));
        assert_eq!(stage.at, (-400, 0));
    }
}
