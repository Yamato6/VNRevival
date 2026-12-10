//! The map selection (`sys db`, `select_screen_with_time` at `0x401468`):
//! where to go next, with the time and where each heroine is.
//!
//! Pictures (`FUN_0040237c`, 47 of them): `mapbase.evd` under
//! everything; `map0001`–`map0010.chd`, each place lit, also its hit area;
//! the heroines' icons `map_meg/alc/asg/tme/htk` with `0` (under the
//! pointer) and `1`; `map_am`, `map_pm`; the day digits `map_d0`–`d9`
//! and the clock digits `map_t0`–`t9`; the affection marks
//! `map_h01`–`h04`. Each place also has a picture, `bg%02d%s.img`
//! (`FUN_00401156`), whose number and time-of-day letter are below.
//!
//! The screen fades in (effect 1, speed 1) and returns the place picked,
//! leaving the picture as it is on the stage.

use serde::{Deserialize, Serialize};
use vnr_core::{Canvas, Color};

use crate::assets::Assets;
use crate::window::covers;

/// Places on the map.
pub const PLACES: usize = 10;
/// The heroines, in the order of the screen's arguments.
const HEROINES: [&str; 5] = ["meg", "alc", "asg", "tme", "htk"];
/// The variable each heroine's affection is in (`$L302` …), by heroine.
pub const AFFECTION: [u16; 5] = [302, 305, 303, 304, 306];
/// The `bg%02d` picture of each place.
const PLACE_PICTURE: [u32; PLACES] = [8, 7, 4, 3, 9, 6, 10, 5, 2, 1];
/// Time-of-day letters: day, evening, night, and the darker night of
/// some places.
const LETTERS: [&str; 4] = ["b", "c", "e", "d"];
/// Where the place picture goes.
const PICTURE_AT: (i32, i32) = (0x1d0, 0x16c);

/// Everything the map shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapView {
    /// Where each heroine is (place 1–10, 0 nowhere).
    pub heroines: [i32; 5],
    /// Bit `n − 1` set: place `n` can be picked.
    pub places: u32,
    /// Minutes since the start of day 1.
    pub time: i32,
    /// Each heroine's affection (the variables of [`AFFECTION`]).
    pub affection: [i32; 5],
    /// The place under the pointer.
    pub hover: Option<usize>,
}

impl MapView {
    pub fn enabled(&self, place: usize) -> bool {
        (1..=PLACES).contains(&place) && self.places & (1 << (place - 1)) != 0
    }

    /// The heroine (0–4) shown at `place`: the last one there, as the
    /// screen overwrites them in order.
    fn heroine_at(&self, place: usize) -> Option<usize> {
        (0..5).rev().find(|&h| self.heroines[h] == place as i32)
    }

    /// The enabled place whose lit picture covers `(x, y)`.
    pub fn place_at(&self, assets: &mut Assets, x: i32, y: i32) -> Option<usize> {
        (1..=PLACES).filter(|&p| self.enabled(p)).find(|&p| {
            assets
                .picture(&format!("map{p:04}.chd"))
                .is_some_and(|s| covers(&s, x, y))
        })
    }

    /// The enabled place `step` places from the hovered one, wrapping
    /// (the arrow keys).
    pub fn step(&self, step: i32) -> Option<usize> {
        let enabled: Vec<usize> = (1..=PLACES).filter(|&p| self.enabled(p)).collect();
        if enabled.is_empty() {
            return None;
        }
        let n = enabled.len() as i32;
        let at = self
            .hover
            .and_then(|h| enabled.iter().position(|&p| p == h))
            .map_or(if step > 0 { 0 } else { n - 1 }, |i| {
                (i as i32 + step).rem_euclid(n)
            });
        Some(enabled[at as usize])
    }

    /// The letter of the place picture for `place` at this time
    /// (`FUN_00401156`).
    fn letter(&self, place: usize) -> &'static str {
        let day = self.time / 1440;
        let hour = (self.time / 60).rem_euclid(24);
        let clock = hour * 100 + self.time.rem_euclid(60);
        let mut letter = match hour {
            5..=14 => 0,
            15..=17 => 1,
            _ => 2,
        };
        if place == PLACES && letter == 2 {
            letter = 3;
        }
        let dark = |from: i32| (from..0x1af).contains(&clock);
        if (day == 1 && place == 2 && dark(0x82))
            || (day == 1 && place == 5 && dark(0x14a))
            || (day == 2 && (place == 2 || place == 5) && dark(0x82))
        {
            letter = 3;
        }
        LETTERS[letter]
    }

    pub fn paint(&self, canvas: &mut Canvas, assets: &mut Assets) {
        canvas.clear(Color::BLACK);
        put(canvas, assets, "mapbase.evd", 0, 0);
        // The clock: day, AM/PM, 12-hour time.
        let day = (self.time / 1440).clamp(0, 8);
        let hour = (self.time / 60).rem_euclid(24);
        let minute = self.time.rem_euclid(60);
        put(
            canvas,
            assets,
            if hour < 12 {
                "map_am.chd"
            } else {
                "map_pm.chd"
            },
            0,
            0,
        );
        put(
            canvas,
            assets,
            &format!("map_d{}.chd", day + 1),
            0x1c6,
            0x136,
        );
        let h12 = hour % 12;
        if h12 == 0 {
            put(canvas, assets, "map_t1.chd", 0x27b, 0x137);
            put(canvas, assets, "map_t2.chd", 0x292, 0x137);
        } else {
            if h12 >= 10 {
                put(
                    canvas,
                    assets,
                    &format!("map_t{}.chd", h12 / 10),
                    0x27b,
                    0x137,
                );
            }
            put(
                canvas,
                assets,
                &format!("map_t{}.chd", h12 % 10),
                0x292,
                0x137,
            );
        }
        put(
            canvas,
            assets,
            &format!("map_t{}.chd", minute / 10),
            0x2c3,
            0x137,
        );
        put(
            canvas,
            assets,
            &format!("map_t{}.chd", minute % 10),
            0x2da,
            0x137,
        );
        // The heroines where they are, and the place under the pointer.
        for place in (1..=PLACES).filter(|&p| self.enabled(p)) {
            let lit = self.hover == Some(place);
            let name = format!("map{place:04}.chd");
            if lit {
                put(canvas, assets, &name, 0, 0);
            }
            let Some(h) = self.heroine_at(place) else {
                continue;
            };
            let Some((x, y)) = assets.origin(&name) else {
                continue;
            };
            let icon = format!("map_{}{}.chd", HEROINES[h], if lit { 0 } else { 1 });
            if let Some(p) = assets.picture(&icon) {
                canvas.draw(&p.sprite, p.x + x - 0x33, p.y + y - 6, 255);
            }
            let level = self.affection[h].clamp(0, 0x13) / 4;
            if lit
                && level > 0
                && let Some(p) = assets.picture(&format!("map_h{level:02}.chd"))
            {
                canvas.draw(&p.sprite, p.x + x + 0x38, p.y + y + 0x45, 255);
            }
        }
        if let Some(place) = self.hover {
            let name = format!(
                "bg{:02}{}.img",
                PLACE_PICTURE[place - 1],
                self.letter(place)
            );
            if let Some(p) = assets.picture(&name) {
                canvas.draw(&p.sprite, PICTURE_AT.0 + p.x, PICTURE_AT.1 + p.y, 255);
            }
        }
    }
}

/// Draws picture `name` moved by `(dx, dy)`.
fn put(canvas: &mut Canvas, assets: &mut Assets, name: &str, dx: i32, dy: i32) {
    if let Some(p) = assets.picture(name) {
        canvas.draw(&p.sprite, p.x + dx, p.y + dy, 255);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> MapView {
        MapView {
            heroines: [3, 0, 3, 0, 0],
            places: 0b1000000101,
            time: 1440 + 9 * 60,
            affection: [0; 5],
            hover: None,
        }
    }

    #[test]
    fn steps_through_the_enabled_places() {
        let mut v = view();
        assert_eq!(v.step(1), Some(1));
        v.hover = Some(1);
        assert_eq!(v.step(1), Some(3));
        v.hover = Some(10);
        assert_eq!(v.step(1), Some(1));
        assert_eq!(v.step(-1), Some(3));
    }

    #[test]
    fn later_heroines_win_a_place() {
        assert_eq!(view().heroine_at(3), Some(2));
        assert_eq!(view().heroine_at(1), None);
    }

    #[test]
    fn letters_follow_the_hour() {
        let mut v = view();
        assert_eq!(v.letter(1), "b");
        v.time = 1440 + 16 * 60;
        assert_eq!(v.letter(1), "c");
        v.time = 20 * 60;
        assert_eq!(v.letter(1), "e");
        assert_eq!(v.letter(10), "d");
        // Day 2 (index 1), 3 a.m. at place 2.
        v.time = 1440 + 3 * 60;
        assert_eq!(v.letter(2), "d");
    }
}
