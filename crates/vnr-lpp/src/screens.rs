//! The engine's menu screens: the title menu (`title_menu`,
//! `TITLEPACK.PRGB`), the map (`map`, `PACKMAP.PRGB`) and the heart menu
//! (`heart_menu`, `PACKHART.PRGB`). Each draws `.PRGB` frames over the
//! staged scene and answers in `w1`. Positions and frames are from
//! `FORMATS.md` (`TitleMenu_Open` `0x402990`, `Map_Open` `0x404230`,
//! `HeartMenu_Open` `0x404580`).

use std::sync::Arc;

use vnr_core::{Canvas, Sprite};

use crate::vm::Vars;

pub const TITLE_PACK: &str = "TITLEPACK";
pub const MAP_PACK: &str = "PACKMAP";
pub const HEART_PACK: &str = "PACKHART";

/// Directions, in the order of [`Item::nav`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// One selectable item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// What lands in `w1`.
    pub value: i32,
    pub pos: (i32, i32),
    /// Hit box `(x, y, w, h)`.
    pub hit: (i32, i32, u32, u32),
    pub normal: usize,
    pub selected: usize,
    /// Frame when disabled; `None` hides the item.
    pub disabled: Option<usize>,
    pub enabled: bool,
    /// Item reached by each [`Dir`].
    pub nav: [Option<usize>; 4],
    /// A picture drawn while selected (`frame, x, y`).
    pub picture: Option<(usize, i32, i32)>,
}

/// What the player did this frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuInput {
    pub pointer: Option<(i32, i32)>,
    pub click: Option<(i32, i32)>,
    pub confirm: bool,
    pub dir: Option<Dir>,
    /// Wheel steps, positive up.
    pub wheel: i32,
}

/// A menu screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub pack: &'static str,
    pub items: Vec<Item>,
    /// Frames always drawn first (`frame, x, y`).
    pub statics: Vec<(usize, i32, i32)>,
    /// Items in wheel order.
    pub wheel: Vec<usize>,
    pub selected: Option<usize>,
}

fn contains((x, y, w, h): (i32, i32, u32, u32), (px, py): (i32, i32)) -> bool {
    px >= x && py >= y && px < x + w as i32 && py < y + h as i32
}

impl Menu {
    pub fn draw(&self, canvas: &mut Canvas, frames: &[Arc<Sprite>]) {
        let mut put = |frame: usize, (x, y): (i32, i32)| {
            if let Some(sprite) = frames.get(frame) {
                canvas.draw(sprite, x, y, 255);
            }
        };
        for &(frame, x, y) in &self.statics {
            put(frame, (x, y));
        }
        for (i, item) in self.items.iter().enumerate() {
            let frame = if !item.enabled {
                match item.disabled {
                    Some(f) => f,
                    None => continue,
                }
            } else if self.selected == Some(i) {
                item.selected
            } else {
                item.normal
            };
            put(frame, item.pos);
        }
        if let Some(item) = self.selected.and_then(|i| self.items.get(i))
            && let Some((frame, x, y)) = item.picture
        {
            put(frame, (x, y));
        }
    }

    fn at(&self, point: (i32, i32)) -> Option<usize> {
        (self.items.iter()).position(|item| item.enabled && contains(item.hit, point))
    }

    /// Handles a frame of input; returns the value picked.
    pub fn input(&mut self, input: &MenuInput) -> Option<i32> {
        if let Some(p) = input.pointer
            && let Some(i) = self.at(p)
        {
            self.selected = Some(i);
        }
        if let Some(dir) = input.dir {
            let next = match self.selected {
                Some(i) => self.items[i].nav[dir as usize],
                None => self.wheel.first().copied(),
            };
            if let Some(n) = next.filter(|&n| self.items[n].enabled) {
                self.selected = Some(n);
            }
        }
        if input.wheel != 0 && !self.wheel.is_empty() {
            let at = (self.selected)
                .and_then(|s| self.wheel.iter().position(|&w| w == s))
                .unwrap_or(0) as i32;
            let len = self.wheel.len() as i32;
            let next = (at - input.wheel.signum()).rem_euclid(len);
            self.selected = Some(self.wheel[next as usize]);
        }
        if let Some(p) = input.click {
            let i = self.at(p)?;
            self.selected = Some(i);
            return Some(self.items[i].value);
        }
        if input.confirm {
            let i = self.selected?;
            return self.items[i].enabled.then_some(self.items[i].value);
        }
        None
    }
}

/// Items in a column that wrap up and down over the enabled ones.
fn column(items: &mut [Item]) {
    let enabled: Vec<usize> = (0..items.len()).filter(|&i| items[i].enabled).collect();
    let n = enabled.len();
    for (k, &i) in enabled.iter().enumerate() {
        items[i].nav[Dir::Up as usize] = Some(enabled[(k + n - 1) % n]);
        items[i].nav[Dir::Down as usize] = Some(enabled[(k + 1) % n]);
    }
}

/// The title menu: mode 0 start/load/extras, mode 1 CG/music/H/back
/// (`f90`–`f96` enable them); `first` is the first selection (`w1`).
pub fn title(mode: i32, vars: &Vars, first: i32) -> Menu {
    let (base, x, ys, w, h, frame0): (usize, i32, &[i32], u32, u32, usize) = if mode == 0 {
        (90, 287, &[353, 398, 444], 219, 40, 0)
    } else {
        (93, 260, &[341, 388, 433, 478], 227, 39, 9)
    };
    let mut items: Vec<Item> = (ys.iter().enumerate())
        .map(|(k, &y)| Item {
            value: k as i32,
            pos: (x, y),
            hit: (x, y, w, h),
            selected: frame0 + 3 * k,
            normal: frame0 + 3 * k + 1,
            disabled: Some(frame0 + 3 * k + 2),
            enabled: vars.flag(base + k),
            nav: [None; 4],
            picture: None,
        })
        .collect();
    column(&mut items);
    let wheel: Vec<usize> = (0..items.len()).filter(|&i| items[i].enabled).collect();
    let selected = usize::try_from(first)
        .ok()
        .filter(|&i| items.get(i).is_some_and(|it| it.enabled))
        .or_else(|| wheel.first().copied());
    Menu {
        pack: TITLE_PACK,
        items,
        statics: Vec::new(),
        wheel,
        selected,
    }
}

/// Places of the map: `(w1, x, y, frame, [up, down, left, right])`
/// (`0x4212a8`, `0x4212d4`).
const PLACES: [(i32, i32, i32, usize, [i32; 4]); 11] = [
    (0, 573, 88, 50, [0, 1, 10, 0]),
    (1, 573, 182, 48, [0, 1, 10, 1]),
    (10, 424, 135, 52, [10, 10, 20, 0]),
    (20, 273, 88, 66, [20, 22, 21, 10]),
    (21, 106, 88, 54, [21, 25, 21, 20]),
    (22, 273, 182, 58, [20, 23, 25, 10]),
    (23, 273, 275, 56, [22, 26, 24, 10]),
    (24, 106, 275, 46, [25, 30, 24, 23]),
    (25, 106, 182, 62, [21, 24, 25, 22]),
    (26, 273, 368, 60, [23, 26, 30, 10]),
    (30, 71, 391, 68, [24, 30, 30, 26]),
];
/// The selected place's picture, by place in table order (+ time of day).
const PICTURES: [usize; 10] = [0x5c, 0x60, 0x7d, 0x74, 0x75, 0x79, 0x68, 0x6c, 0x70, 0x64];
const WHEEL: [i32; 11] = [0, 1, 10, 20, 22, 23, 26, 21, 25, 24, 30];
const PLACE_SIZE: (u32, u32) = (113, 67);

/// Stamina gauge (1–10) for `w130`.
pub fn gauge(stamina: i32) -> i32 {
    ((stamina + 5) * 10 / 100).clamp(1, 10)
}

/// Whether the map closes once its gauge is shown (`w1` = −1): the
/// stamina is too low (`0x402ff0` state 400).
pub fn too_tired(gauge: i32) -> bool {
    gauge < 3
}

/// Where the stamina gauge is among the map's `statics`.
const MAP_GAUGE: usize = 3;

/// Shows `gauge` on the map; returns whether it changed.
pub fn set_gauge(menu: &mut Menu, gauge: i32) -> bool {
    let frame = (gauge.clamp(1, 10) - 1) as usize;
    match menu.statics.get_mut(MAP_GAUGE) {
        Some(s) if s.0 != frame => {
            s.0 = frame;
            true
        }
        _ => false,
    }
}

/// The map showing stamina gauge `gauge`; `w16` is the current place.
pub fn map(vars: &Vars, gauge: i32) -> Menu {
    let day = vars.word(128);
    let time = match day {
        ..22 => 0,
        22..32 => 1,
        32..=35 => 2,
        _ => 3,
    };
    let index = |value: i32| PLACES.iter().position(|p| p.0 == value);
    let items = (PLACES.iter().enumerate())
        .map(|(k, &(value, x, y, frame, nav))| {
            let mut frame = if value == 24 && vars.flag(126) {
                64
            } else {
                frame
            };
            if value != 30 && vars.flag(value as usize) {
                frame += 24;
            }
            let picture = if value == 30 {
                if vars.flag(199) { 0x85 } else { 0x81 + time }
            } else if value == 20 {
                PICTURES[k]
            } else {
                PICTURES[k] + time
            };
            Item {
                value,
                pos: (x, y),
                hit: (x, y, PLACE_SIZE.0, PLACE_SIZE.1),
                normal: frame,
                selected: frame + 1,
                disabled: None,
                enabled: true,
                nav: nav.map(index),
                picture: Some((picture, 505, 289)),
            }
        })
        .collect();
    let gauge = gauge.clamp(1, 10) as usize;
    Menu {
        pack: MAP_PACK,
        items,
        statics: vec![
            (10 + (day / 2).max(0) as usize, 612, 497),
            (34 + (day & 1) as usize, 691, 497),
            (36 + vars.word(131).max(0) as usize, 510, 498),
            (gauge - 1, 60, 483),
        ],
        wheel: WHEEL.iter().filter_map(|&v| index(v)).collect(),
        selected: index(vars.word(16)).or(Some(0)),
    }
}

/// The heart menu: each heroine 0–4 whose flag `f90`–`f94` is set, with
/// her level (`w16`–`w20`), then a back entry (−1).
pub fn heart(vars: &Vars) -> Menu {
    let heroines: Vec<usize> = (0..5).filter(|&k| vars.flag(90 + k)).collect();
    let rows: &[i32] = match heroines.len() {
        5 => &[48, 128, 208, 288, 368],
        4 => &[65, 161, 257, 353],
        _ => &[92, 212, 332],
    };
    let mut items: Vec<Item> = Vec::new();
    let mut statics = Vec::new();
    for (row, &k) in heroines.iter().enumerate() {
        let y = rows[row.min(rows.len() - 1)];
        let level = vars.word(16 + k).clamp(0, 10) as usize;
        statics.push((level, 399, y + 30));
        items.push(Item {
            value: k as i32,
            pos: (335, y),
            hit: (335, y, 133, 62),
            normal: 11 + 2 * k,
            selected: 12 + 2 * k,
            disabled: None,
            enabled: true,
            nav: [None; 4],
            picture: None,
        });
    }
    // The back entry takes the next row, or the last one's.
    let back_y = rows[heroines.len().min(rows.len() - 1)];
    items.push(Item {
        value: -1,
        pos: (246, back_y),
        hit: (246, back_y, 61, 62),
        normal: 21,
        selected: 22,
        disabled: None,
        enabled: true,
        nav: [None; 4],
        picture: None,
    });
    let back = items.len() - 1;
    let n = heroines.len();
    for (i, item) in items.iter_mut().take(n).enumerate() {
        item.nav = [Some((i + n - 1) % n), Some((i + 1) % n), Some(back), None];
    }
    items[back].nav = [None, None, None, n.checked_sub(1)];
    Menu {
        pack: HEART_PACK,
        items,
        statics,
        wheel: (0..=back).collect(),
        selected: Some(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_skips_disabled_items() {
        let mut vars = Vars::default();
        vars.set_flag(90, true);
        vars.set_flag(92, true);
        let mut menu = title(0, &vars, 0);
        assert_eq!(menu.selected, Some(0));
        let down = MenuInput {
            dir: Some(Dir::Down),
            ..Default::default()
        };
        menu.input(&down);
        assert_eq!(menu.selected, Some(2));
        menu.input(&down);
        assert_eq!(menu.selected, Some(0));
        // A click on the disabled load button does nothing.
        let click = |x, y| MenuInput {
            click: Some((x, y)),
            ..Default::default()
        };
        assert_eq!(menu.input(&click(300, 400)), None);
        assert_eq!(menu.input(&click(300, 450)), Some(2));
    }

    #[test]
    fn map_moves_between_places() {
        let mut vars = Vars::default();
        vars.set_word(16, 20);
        vars.set_word(128, 24);
        vars.set_word(130, 60);
        vars.set_flag(22, true);
        let mut menu = map(&vars, gauge(60));
        assert_eq!(menu.statics[MAP_GAUGE].0, 5);
        assert!(set_gauge(&mut menu, 2));
        assert!(!set_gauge(&mut menu, 2));
        assert_eq!(menu.items[menu.selected.unwrap()].value, 20);
        let go = |dir| MenuInput {
            dir: Some(dir),
            ..Default::default()
        };
        menu.input(&go(Dir::Down));
        let place = &menu.items[menu.selected.unwrap()];
        assert_eq!(place.value, 22);
        // Visited: 24 frames on; afternoon picture.
        assert_eq!(place.normal, 58 + 24);
        assert_eq!(place.picture, Some((0x79 + 1, 505, 289)));
        assert_eq!(
            menu.input(&MenuInput {
                confirm: true,
                ..Default::default()
            }),
            Some(22)
        );
        assert_eq!(gauge(60), 6);
        assert!(too_tired(gauge(10)));
        assert!(!too_tired(gauge(25)));
    }

    #[test]
    fn heart_lists_the_heroines_met() {
        let mut vars = Vars::default();
        vars.set_flag(90, true);
        vars.set_flag(92, true);
        vars.set_word(18, 7);
        let mut menu = heart(&vars);
        assert_eq!(menu.items.len(), 3);
        assert_eq!(menu.items[1].value, 2);
        assert_eq!(menu.statics[1], (7, 399, 212 + 30));
        // The back entry is on the third row (`0x404580`).
        assert_eq!(menu.items[2].pos, (246, 332));
        let left = MenuInput {
            dir: Some(Dir::Left),
            ..Default::default()
        };
        menu.input(&left);
        assert_eq!(menu.items[menu.selected.unwrap()].value, -1);
    }
}
