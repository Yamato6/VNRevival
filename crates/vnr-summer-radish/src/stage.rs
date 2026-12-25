//! The scene (`Graphic.sdll`): a background or an event picture, and the
//! characters over it.
//!
//! The `LOAD` functions change the next screen and `WIPE` brings it in
//! ([`Stage`] is what one screen holds). A character has a slot, which is
//! also their number, and stands at one of the three positions of
//! `GRAPHIC.INI`.
//!
//! Two points follow the scripts and are not read from the program yet
//! (provisional): a new background or event picture takes the characters
//! away, since the scripts load the next scene over them without
//! `ERASECHAR`; and the picture of `LOADADDCHAR`, a mouth for a sprite
//! drawn without one, shows only on the sprite of its name.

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
    pub place: Option<usize>,
}

/// What one screen shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stage {
    pub base: Option<Base>,
    pub figures: Vec<Figure>,
    /// Pictures of `LOADADDCHAR` by slot.
    pub added: Vec<(i32, String)>,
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

    fn x(&self, place: Option<usize>) -> i32 {
        (self.0.get(place.unwrap_or(0)).copied()).unwrap_or(0)
    }
}

/// The file name of a member, for comparing.
fn file(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_uppercase()
}

impl Stage {
    pub fn load_back(&mut self, path: String) {
        self.base = Some(Base::Background(path));
        self.clear_characters();
    }

    pub fn load_event(&mut self, path: String) {
        self.base = Some(Base::Event(path));
        self.clear_characters();
    }

    fn clear_characters(&mut self) {
        self.figures.clear();
        self.added.clear();
    }

    /// `Graphic_LoadChar` (`0x10004b00`): the character of `slot`, in
    /// place of the one there.
    pub fn load_char(&mut self, slot: i32, path: String, position: i32) {
        match self.figures.iter_mut().find(|f| f.slot == slot) {
            Some(f) => {
                f.path = path;
                f.position = position;
            }
            None => self.figures.push(Figure {
                slot,
                path,
                position,
                place: None,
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
        self.figures.retain(|f| f.slot != slot);
        self.added.retain(|(s, _)| *s != slot);
    }

    /// `Graphic_LayoutChars` (`0x10001cc0`): gives every character a
    /// place out of `count`.
    pub fn lay_out(&mut self, count: usize) {
        let alone = self.figures.len() == 1;
        let mut taken = Vec::new();
        for f in &mut self.figures {
            if f.position < 0 {
                continue;
            }
            let unless_alone = f.position & POSITION_UNLESS_ALONE != 0;
            let place = if unless_alone && alone {
                0
            } else {
                (f.position & 0xffff) as usize
            };
            f.place = Some(place);
            taken.push(place);
        }
        for f in &mut self.figures {
            if f.position >= 0 {
                continue;
            }
            let kept = if alone { Some(0) } else { f.place };
            let place = kept
                .filter(|p| !taken.contains(p))
                .or_else(|| (0..count).find(|p| !taken.contains(p)))
                .unwrap_or(0);
            f.place = Some(place);
            taken.push(place);
        }
    }

    /// The picture added to a character, if it belongs to their sprite.
    fn added_to(&self, figure: &Figure) -> Option<&str> {
        let (_, path) = self.added.iter().find(|(s, _)| *s == figure.slot)?;
        (file(path) == file(&figure.path)).then_some(path)
    }

    /// Each picture over the bottom layer with its slot and position.
    fn layers<'a>(&'a self, positions: &Positions) -> Vec<(i32, &'a str, i32)> {
        let mut out = Vec::new();
        for f in &self.figures {
            let x = positions.x(f.place);
            out.push((f.slot, f.path.as_str(), x));
            out.extend(self.added_to(f).map(|path| (f.slot, path, x)));
        }
        out
    }

    /// Draws the screen.
    pub fn paint(&self, canvas: &mut Canvas, assets: &mut Assets, positions: &Positions) {
        canvas.clear(Color::BLACK);
        if let Some(Base::Background(path) | Base::Event(path)) = &self.base
            && let Some(p) = assets.picture(path)
        {
            canvas.draw(&p.sprite, p.x, p.y, 255);
        }
        for (_, path, x) in self.layers(positions) {
            if let Some(p) = assets.picture(path) {
                canvas.draw(&p.sprite, p.x + x, p.y, 255);
            }
        }
    }

    /// The mouths of the screen and whose they are.
    pub fn mouths(&self, assets: &mut Assets, positions: &Positions) -> Vec<ScreenMouth> {
        let mut out = Vec::new();
        if let Some(Base::Event(path)) = &self.base
            && let Some(p) = assets.picture(path)
        {
            out.extend(p.mouths.into_iter().map(|m| ScreenMouth {
                character: m.character,
                x: p.x + m.x,
                y: p.y + m.y,
                mouth: m,
                closed_drawn: true,
                tint: 0,
            }));
        }
        for (slot, path, x) in self.layers(positions) {
            let Some(p) = assets.picture(path) else {
                continue;
            };
            out.extend(p.mouths.into_iter().map(|m| ScreenMouth {
                character: slot,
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
        (stage.figures.iter())
            .map(|f| (f.slot, f.place.unwrap()))
            .collect()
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
        // Another picture in the slot stays where the last one stood.
        stage.load_char(5, "c".into(), -1);
        assert_eq!(places(&mut stage), [(3, 1), (5, 0)]);
    }

    #[test]
    fn a_new_scene_starts_empty() {
        let mut stage = Stage::default();
        stage.load_event("GRAPHIC/EV_A.CGD".into());
        stage.load_added(4, "GRAPHIC/ADDCHAR/ST_B2a.CHR".into());
        stage.load_char(4, "GRAPHIC/ST_B2A.CHR".into(), -1);
        let x = Positions(vec![5]);
        assert_eq!(stage.layers(&x).len(), 2);
        // The mouth goes with its own sprite only.
        stage.load_char(4, "GRAPHIC/ST_B1a.CHR".into(), -1);
        assert_eq!(stage.layers(&x), [(4, "GRAPHIC/ST_B1a.CHR", 5)]);
        stage.load_back("GRAPHIC/BG.BGD".into());
        assert_eq!(stage.base, Some(Base::Background("GRAPHIC/BG.BGD".into())));
        assert!(stage.figures.is_empty() && stage.added.is_empty());
    }
}
