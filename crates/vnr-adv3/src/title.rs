//! The title menu (`sys d5`, `menu4_select` at `0x4403de`).
//!
//! The menu has two looks and two lengths. Saves on disk add "Load"
//! (`FUN_00436729` looks at the 40 slots), and flag `0xcb`, set once the
//! game is finished, swaps the picture (`FUN_0044090c`):
//!
//! | look | saves | pictures                         | items            |
//! |------|-------|----------------------------------|------------------|
//! | 0    | no    | `T00b.EVD`, `T01b`, `T02b.IMG`   | Start, Exit      |
//! | 1    | yes   | `T00c.EVD`, `T01c`–`T03c.IMG`    | Start, Load, Exit|
//! | 2    | no    | `T00.EVD`, `T01`, `T02.IMG`      | Start, Exit      |
//! | 3    | yes   | `T00a.EVD`, `T01a`–`T03a.IMG`    | Start, Load, Exit|
//!
//! Each item is a 165 × 49 area at x 324 (`FUN_00425290`); the item under
//! the pointer is drawn lit there (`T0n?.IMG`). The menu returns 1 (start),
//! 2 (load) or 4 (exit), which `start.obj` acts on.

use serde::{Deserialize, Serialize};
use vnr_core::{Canvas, Color};

use crate::assets::Assets;

/// Left edge, width and height of every item.
const ITEM_X: i32 = 0x144;
const ITEM_WIDTH: i32 = 0xa5;
const ITEM_HEIGHT: i32 = 0x31;
/// Item tops with two and three items.
const ROWS_2: [i32; 2] = [0x170, 0x1b5];
const ROWS_3: [i32; 3] = [0x159, 0x19f, 0x1e4];
/// What each item returns.
const VALUES_2: [i32; 2] = [1, 4];
const VALUES_3: [i32; 3] = [1, 2, 4];
/// Picture suffix by look.
const SUFFIX: [&str; 4] = ["b", "c", "", "a"];

/// The title menu as it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleView {
    /// 0 to 3, see the module's table.
    pub look: usize,
    /// The item under the pointer.
    pub hover: Option<usize>,
}

impl TitleView {
    pub fn new(saves: bool, finished: bool) -> Self {
        Self {
            look: usize::from(saves) + 2 * usize::from(finished),
            hover: None,
        }
    }

    fn rows(&self) -> &'static [i32] {
        if self.look % 2 == 1 { &ROWS_3 } else { &ROWS_2 }
    }

    /// What item `i` returns.
    pub fn value(&self, i: usize) -> Option<i32> {
        let values: &[i32] = if self.look % 2 == 1 {
            &VALUES_3
        } else {
            &VALUES_2
        };
        values.get(i).copied()
    }

    /// The item whose area holds `(x, y)`.
    pub fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        if !(ITEM_X..ITEM_X + ITEM_WIDTH).contains(&x) {
            return None;
        }
        self.rows()
            .iter()
            .position(|&top| (top..top + ITEM_HEIGHT).contains(&y))
    }

    /// The item `step` items from the lit one, wrapping (the arrow keys;
    /// with none lit, up goes to the last and down to the first).
    pub fn step(&self, step: i32) -> usize {
        let n = self.rows().len() as i32;
        match self.hover {
            Some(h) => (h as i32 + step).rem_euclid(n) as usize,
            None if step > 0 => 0,
            None => n as usize - 1,
        }
    }

    pub fn paint(&self, canvas: &mut Canvas, assets: &mut Assets) {
        canvas.clear(Color::BLACK);
        let suffix = SUFFIX[self.look];
        if let Some(p) = assets.picture(&format!("T00{suffix}.EVD")) {
            canvas.draw(&p.sprite, p.x, p.y, 255);
        }
        let Some(h) = self.hover else { return };
        let Some(&top) = self.rows().get(h) else {
            return;
        };
        if let Some(p) = assets.picture(&format!("T0{}{suffix}.IMG", h + 1)) {
            canvas.draw(&p.sprite, ITEM_X + p.x, top + p.y, 255);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_add_load() {
        let none = TitleView::new(false, false);
        assert_eq!(
            (none.look, none.value(1), none.value(2)),
            (0, Some(4), None)
        );
        let saves = TitleView::new(true, true);
        assert_eq!(
            (saves.look, saves.value(1), saves.value(2)),
            (3, Some(2), Some(4))
        );
    }

    #[test]
    fn items_are_areas() {
        let v = TitleView::new(true, false);
        assert_eq!(v.item_at(ITEM_X, 0x159), Some(0));
        assert_eq!(v.item_at(ITEM_X + 10, 0x1e4 + 48), Some(2));
        assert_eq!(v.item_at(ITEM_X - 1, 0x159), None);
        assert_eq!(v.item_at(ITEM_X, 0x159 + 49), None);
    }

    #[test]
    fn arrows_wrap() {
        let mut v = TitleView::new(false, false);
        assert_eq!((v.step(1), v.step(-1)), (0, 1));
        v.hover = Some(1);
        assert_eq!(v.step(1), 0);
    }
}
