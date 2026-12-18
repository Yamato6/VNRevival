//! `GAME.INI`, the player's settings of the original (`[INTEGER]` keys,
//! read by `FUN_10007c40` into `CScrTh+0xdb4` on).
//!
//! VNRevival keeps its own settings for what both have (text speed, auto
//! mode, volumes); the rest is read from here once, with the original's
//! defaults (`FUN_100086c0` writes them when the file is missing).

use std::collections::HashMap;
use std::path::Path;

use vnr_core::Color;

/// Characters with a setting of their own (`VOICE_ON00`..`19`,
/// `FONT_COLOR_ORG00`..`19`).
pub const CHARACTERS: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ini {
    values: HashMap<String, i32>,
}

/// The defaults of the shipped `GAME.INI` (the same as the tables at
/// `0x10041ed0` on), for keys the file lacks.
const DEFAULTS: &[(&str, i32)] = &[
    ("MESSPEED", 20),
    ("MESNRJMP", 0),
    ("MESAUTOTIME", 900),
    ("MESAUTOSND", 1),
    ("CGWIPESPD", 500),
    ("CGWIPESKIP", 0),
    ("CGWINDOW", 1),
    ("CGHAIR", 1),
    ("MANPU", 1),
    ("VOICE_BGMH", 1),
    ("VOICE", 1),
    ("VOICEVOL", 100),
    ("SE", 1),
    ("SEVOL", 100),
    ("BGM", 1),
    ("BGMVOL", 100),
];

/// `FONT_COLOR_ORGnn` of the shipped file: each character's text colour.
const TEXT_COLORS: [(u8, u8, u8); CHARACTERS] = [
    (232, 255, 212),
    (255, 245, 128),
    (75, 212, 255),
    (240, 158, 138),
    (255, 132, 105),
    (250, 170, 200),
    (240, 186, 175),
    (255, 200, 90),
    (210, 155, 255),
    (220, 160, 255),
    (185, 207, 255),
    (244, 195, 180),
    (30, 235, 175),
    (128, 225, 225),
    (245, 155, 140),
    (230, 200, 175),
    (240, 126, 15),
    (255, 110, 170),
    (255, 255, 255),
    (255, 255, 255),
];

impl Default for Ini {
    fn default() -> Self {
        Self::parse("")
    }
}

impl Ini {
    pub fn load(root: &Path) -> Self {
        let text = vnr_core::find_ci(root, "GAME.INI")
            .and_then(|p| std::fs::read(p).ok())
            .map(|d| encoding_rs::SHIFT_JIS.decode(&d).0.into_owned())
            .unwrap_or_default();
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Self {
        let mut values: HashMap<String, i32> =
            DEFAULTS.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        let mut in_section = false;
        for line in text.lines() {
            let line = line.trim();
            if let Some(section) = line.strip_prefix('[') {
                in_section = section
                    .trim_end_matches(']')
                    .eq_ignore_ascii_case("INTEGER");
                continue;
            }
            if !in_section {
                continue;
            }
            if let Some((k, v)) = line.split_once('=')
                && let Ok(v) = v.trim().parse()
            {
                values.insert(k.trim().to_ascii_uppercase(), v);
            }
        }
        Self { values }
    }

    /// Puts a value in place of the file's.
    pub fn set(&mut self, key: &str, value: i32) {
        self.values.insert(key.to_ascii_uppercase(), value);
    }

    pub fn get(&self, key: &str) -> Option<i32> {
        self.values.get(&key.to_ascii_uppercase()).copied()
    }

    fn or(&self, key: &str, default: i32) -> i32 {
        self.get(key).unwrap_or(default)
    }

    /// `CGWIPESPD`: the length of a `Fade` without one of its own (ms).
    pub fn wipe_ms(&self) -> u32 {
        self.or("CGWIPESPD", 500).max(0) as u32
    }

    /// `CGWIPESKIP`: transitions are instant while skipping.
    pub fn wipe_skip(&self) -> bool {
        self.or("CGWIPESKIP", 0) == 1
    }

    /// `CGHAIR`: event pictures in their `_h` variant.
    pub fn hair(&self) -> bool {
        self.or("CGHAIR", 1) == 1
    }

    /// `MANPU`: the manga symbols.
    pub fn manpu(&self) -> bool {
        self.or("MANPU", 1) == 1
    }

    /// `VOICE_BGMH`: music lowered while a voice plays.
    pub fn duck_music(&self) -> bool {
        self.or("VOICE_BGMH", 1) == 1
    }

    /// `VOICE_ONnn`: whether character `n`'s voice plays (characters past
    /// 19 use 19, as `func_Putmes` does).
    pub fn voice_on(&self, character: i32) -> bool {
        let n = character.clamp(0, CHARACTERS as i32 - 1);
        self.or(&format!("VOICE_ON{n:02}"), 1) == 1
    }

    /// `FONT_COLOR_ORGnn`: the text colour of character `n`.
    pub fn text_color(&self, character: i32) -> Color {
        let n = character.clamp(0, CHARACTERS as i32 - 1) as usize;
        let (r, g, b) = TEXT_COLORS[n];
        let c = |s: &str, d: u8| {
            self.get(&format!("FONT_COLOR_ORG{n:02}{s}"))
                .map_or(d, |v| v.clamp(0, 255) as u8)
        };
        Color::rgb(c("R", r), c("G", g), c("B", b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_integers_of_its_section() {
        let ini = Ini::parse("[OTHER]\nCGWIPESPD=1\n[INTEGER]\nCGWIPESPD=250\nVOICE_ON03=0\n");
        assert_eq!(ini.wipe_ms(), 250);
        assert!(!ini.voice_on(3));
        assert!(ini.voice_on(4));
        assert_eq!(ini.text_color(1), Color::rgb(255, 245, 128));
        assert_eq!(Ini::default().wipe_ms(), 500);
    }
}
