//! The buttons under the message window (`0x414c20`, `SysButtons_Update`
//! `0x4107a0`, input `0x4164e0`): save, load, quick save, quick load,
//! system, scene jump, skip, auto, log and window, one set for the side
//! window (`COCKPIT_MES_*`) and one for the bottom window (`COCKPIT_EV_*`).
//!
//! Each button shows its `*_ON` picture under the pointer and its `*OFF`
//! picture when it cannot be used; `AON` and `SKON` mark auto and skip
//! while they run. Which buttons work depends on what the game is doing
//! (the table at `0x459880`).

/// A button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Save,
    Load,
    QuickSave,
    QuickLoad,
    System,
    /// Jump to the next choice, in a scene seen before (`S_SJUMP`).
    Jump,
    Skip,
    Auto,
    Log,
    Window,
}

pub const BUTTONS: [Button; 10] = [
    Button::Save,
    Button::Load,
    Button::QuickSave,
    Button::QuickLoad,
    Button::System,
    Button::Jump,
    Button::Skip,
    Button::Auto,
    Button::Log,
    Button::Window,
];

const NAMES: [&str; 10] = ["SA", "L", "QS", "QL", "SY", "J", "SK", "A", "R", "W"];

/// A hit box: x, y, width, height.
type Rect = (i32, i32, u32, u32);

/// One set of buttons.
pub struct Set {
    /// `MES` or `EV`.
    prefix: &'static str,
    pub base: (&'static str, (i32, i32)),
    rects: [Rect; 10],
}

/// The side window's buttons (`0x459790`).
pub const SIDE: Set = Set {
    prefix: "MES",
    base: ("GD\\SYS\\COCKPIT_MES", (0x15a, 0x206)),
    rects: [
        (345, 516, 54, 24),
        (415, 516, 54, 24),
        (484, 517, 72, 24),
        (572, 517, 72, 24),
        (658, 516, 64, 24),
        (345, 548, 152, 24),
        (515, 547, 54, 24),
        (586, 547, 64, 24),
        (668, 547, 40, 24),
        (729, 547, 24, 24),
    ],
};

/// The bottom window's buttons (`0x459b60`).
pub const BOTTOM: Set = Set {
    prefix: "EV",
    base: ("GD\\SYS\\COCKPIT_EVENT_MES", (0x25, 0x23a)),
    rects: [
        (35, 567, 54, 24),
        (95, 567, 54, 24),
        (155, 567, 72, 24),
        (232, 567, 72, 24),
        (308, 567, 64, 54),
        (384, 567, 168, 54),
        (563, 567, 48, 24),
        (621, 567, 64, 24),
        (693, 567, 40, 24),
        (743, 567, 24, 24),
    ],
};

/// The confirmation of a scene jump and where it goes.
pub const JUMP_PICTURE: (&str, (i32, i32)) = ("GD\\SYS\\S_SJUMP", (0xfc, 0x117));

/// What the game is doing, for which buttons work.
#[derive(Debug, Clone, Copy, Default)]
pub struct State {
    pub skipping: bool,
    pub auto: bool,
    pub replaying: bool,
    pub choice: bool,
    pub history: bool,
    /// The scene was finished before.
    pub scene_seen: bool,
}

/// Which buttons work (`SysButtons_Update` with `-1`).
pub fn enabled(s: State) -> [bool; 10] {
    let mut on = [true; 10];
    if s.skipping {
        return BUTTONS.map(|b| b == Button::Skip);
    }
    if s.auto {
        return BUTTONS.map(|b| b == Button::Auto);
    }
    if s.replaying {
        for b in [
            Button::Save,
            Button::Load,
            Button::QuickSave,
            Button::QuickLoad,
            Button::Jump,
        ] {
            on[b as usize] = false;
        }
    }
    if s.choice || !s.scene_seen {
        on[Button::Jump as usize] = false;
    }
    if !s.history {
        on[Button::Log as usize] = false;
    }
    on
}

fn contains((x, y, w, h): Rect, (px, py): (i32, i32)) -> bool {
    px >= x && py >= y && px < x + w as i32 && py < y + h as i32
}

impl Set {
    /// The button under `p`.
    pub fn at(&self, p: (i32, i32)) -> Option<usize> {
        self.rects.iter().position(|&r| contains(r, p))
    }

    /// The pictures to draw, in order: the base, `OFF` for buttons that do
    /// not work, `AON`/`SKON`, and `ON` under the pointer.
    pub fn pictures(
        &self,
        on: [bool; 10],
        s: State,
        hover: Option<usize>,
    ) -> Vec<(String, (i32, i32))> {
        let mut out = vec![(self.base.0.to_string(), self.base.1)];
        let at = |i: usize| (self.rects[i].0, self.rects[i].1);
        for (i, name) in NAMES.iter().enumerate() {
            if !on[i] {
                out.push((format!("GD\\SYS\\COCKPIT_{}_{name}OFF", self.prefix), at(i)));
            }
        }
        if s.auto {
            out.push((
                format!("GD\\SYS\\COCKPIT_{}_AON", self.prefix),
                at(Button::Auto as usize),
            ));
        }
        if s.skipping {
            out.push((
                format!("GD\\SYS\\COCKPIT_{}_SKON", self.prefix),
                at(Button::Skip as usize),
            ));
        }
        if let Some(i) = hover.filter(|&i| on[i]) {
            out.push((
                format!("GD\\SYS\\COCKPIT_{}_{}", self.prefix, NAMES[i]),
                at(i),
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipping_leaves_only_skip() {
        let s = State {
            skipping: true,
            history: true,
            scene_seen: true,
            ..State::default()
        };
        assert_eq!(enabled(s).iter().filter(|&&b| b).count(), 1);
        let s = State {
            history: true,
            ..State::default()
        };
        let on = enabled(s);
        assert!(
            !on[Button::Jump as usize] && on[Button::Log as usize] && on[Button::Save as usize]
        );
        assert_eq!(SIDE.at((350, 520)), Some(0));
        assert_eq!(BOTTOM.at((750, 570)), Some(9));
        let pics = SIDE.pictures(on, s, Some(0));
        assert_eq!(pics[0].0, "GD\\SYS\\COCKPIT_MES");
        assert!(pics.iter().any(|p| p.0 == "GD\\SYS\\COCKPIT_MES_JOFF"));
        assert_eq!(pics.last().unwrap().0, "GD\\SYS\\COCKPIT_MES_SA");
    }
}
