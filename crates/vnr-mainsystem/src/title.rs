//! The logo and the title of `scrth.dll`.
//!
//! The logo (state 0x109) fades in `overflow.BGD` over a second, plays
//! `SYSDAT/0000.ogg` to its end once the game has been finished (system
//! bit 0), waits 3 s (a click ends the wait) and fades out (state 0x10a).
//!
//! The title (`FUN_10022350`) fades in `maintitle.BGD` over a second and
//! waits for a click or a key; then `title.BGD` comes in over half a
//! second with the menu of `SYSDAT/menu.TEXB`, its buttons from the table
//! at `0x10044ad0` (x, y, w, h, source x, source y; the lit picture at
//! source x 0, the plain one at 372). The menu reads はじめから,
//! つづきから (which cannot be picked without saves, `+0x12f8`), おぷしょん, おたのしみ
//! (only once the game was finished, `+0x12f4`, system bit 0) and
//! しゅうりょう, which moves up a row without おたのしみ. おたのしみ opens a
//! second menu: CG, sound and recollection modes and back.

use std::sync::Arc;

use vnr_core::{Canvas, Sprite};

use crate::assets::Assets;
use crate::message::cut;

pub const LOGO: &str = "BGDATA/overflow.BGD";
pub const LOGO_VOICE: &str = "SYSDAT/0000.ogg";
pub const COVER: &str = "BGDATA/maintitle.BGD";
pub const TITLE: &str = "BGDATA/title.BGD";
pub const MUSIC: &str = "M01";
pub const LOGO_WAIT_MS: u64 = 3000;
pub const FADE_MS: u32 = 1000;
pub const CROSS_MS: u32 = 500;
const LEFT: i32 = 214;
const TOP: i32 = 323;
const STEP: i32 = 45;
const WIDTH: i32 = 372;
const HEIGHT: i32 = 39;

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Start,
    Load,
    Options,
    Extras,
    Exit,
    Gallery,
    Music,
    Scenes,
    Back,
}

/// The rows of `menu.TEXB`, by item.
fn row(item: Item) -> i32 {
    match item {
        Item::Start => 0,
        Item::Load => 1,
        Item::Options => 2,
        Item::Extras => 3,
        Item::Exit => 4,
        Item::Gallery => 5,
        Item::Music => 6,
        Item::Scenes => 7,
        Item::Back => 8,
    }
}

/// A menu on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub items: Vec<Item>,
    /// Without saves つづきから cannot be picked.
    pub saves: bool,
    pub hover: Option<usize>,
}

impl Menu {
    /// The main menu.
    pub fn main(saves: bool, finished: bool) -> Self {
        let mut items = vec![Item::Start, Item::Load, Item::Options];
        if finished {
            items.push(Item::Extras);
        }
        items.push(Item::Exit);
        Self {
            items,
            saves,
            hover: None,
        }
    }

    /// The menu of おたのしみ.
    pub fn extras() -> Self {
        Self {
            items: vec![Item::Gallery, Item::Music, Item::Scenes, Item::Back],
            saves: true,
            hover: None,
        }
    }

    pub fn is_main(&self) -> bool {
        self.items.contains(&Item::Start)
    }

    fn can_pick(&self, i: usize) -> bool {
        self.saves || self.items[i] != Item::Load
    }

    /// The item under `(x, y)` that can be picked.
    pub fn at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.items.len()).find(|&i| {
            let top = TOP + STEP * i as i32;
            self.can_pick(i) && x > LEFT && x < LEFT + WIDTH && y > top && y < top + HEIGHT
        })
    }

    /// The next item that can be picked, `d` (±1) away; from nothing,
    /// the first or the last.
    pub fn step(&self, d: i32) -> Option<usize> {
        let n = self.items.len() as i32;
        let mut i = match self.hover {
            Some(h) => h as i32,
            None if d > 0 => -1,
            None => n,
        };
        for _ in 0..n {
            i = (i + d).rem_euclid(n);
            if self.can_pick(i as usize) {
                return Some(i as usize);
            }
        }
        None
    }

    pub fn draw(&self, canvas: &mut Canvas, art: &Art) {
        for (i, item) in self.items.iter().enumerate() {
            let lit = self.hover == Some(i);
            let sprite = &art.buttons[row(*item) as usize][usize::from(lit)];
            canvas.draw(sprite, LEFT, TOP + STEP * i as i32, 255);
        }
    }
}

/// The buttons of `menu.TEXB`: plain and lit, by row.
#[derive(Debug, Clone)]
pub struct Art {
    buttons: Vec<[Sprite; 2]>,
}

impl Art {
    pub fn load(assets: &mut Assets) -> Option<Arc<Self>> {
        let sheet = assets.picture("SYSDAT/menu.TEXB")?.sprite;
        let w = WIDTH as u32;
        let h = HEIGHT as u32;
        let buttons = (0..9)
            .map(|r| {
                let y = r * h;
                [cut(&sheet, w, y, w, h), cut(&sheet, 0, y, w, h)]
            })
            .collect();
        Some(Arc::new(Self { buttons }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_moves_up_without_extras() {
        let m = Menu::main(false, false);
        assert_eq!(m.items.len(), 4);
        assert_eq!(m.at(300, 323 + 3 * 45 + 10), Some(3));
        assert_eq!(m.items[3], Item::Exit);
        assert_eq!(m.at(300, 368 + 10), None, "no saves, no つづきから");
        let mut m = m;
        m.hover = Some(0);
        assert_eq!(m.step(1), Some(2));
        assert_eq!(Menu::main(true, true).items.len(), 5);
    }
}
