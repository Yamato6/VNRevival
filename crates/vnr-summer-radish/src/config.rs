//! `CONFIG.INI`, the defaults `Config.sdll` starts from: the hero's
//! names, and the font, text colour, voice and hair option of each
//! character.

use overflow_mainsystem::ini::Profile;
use overflow_mainsystem::xml_save::Value;
use vnr_core::Color;

use crate::vm::Variables;

/// The hero's names, `PlayerName00` to `PlayerName03`: family and given
/// name, and how they are read.
pub const NAMES: usize = 4;
/// Set in a flag of a character that has the option at all.
const HAS_OPTION: i32 = 0x8000;
/// `HAIR<name>`: the suffix of the `_H` pictures.
const HAIR: i32 = 0x1_0000;

/// Set in a character's `FontFlag`: bold (weight 700, `0x1000a6c0` on of
/// `Message.sdll`).
const BOLD: i32 = 1;

/// The font of a character's lines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Face {
    /// ＭＳ Ｐ明朝; else ＭＳ Ｐゴシック.
    pub mincho: bool,
    pub bold: bool,
}

impl Face {
    /// Takes `CHRnnnFontName` and `CHRnnnFontFlag` of a section, if there.
    fn take(&mut self, ini: &Profile, section: &str, i: usize) {
        if let Some(name) = ini.get(section, &format!("CHR{i:03}FontName")) {
            self.mincho = name.contains("明朝");
        }
        let flag = i32::from(self.bold);
        self.bold = ini.int(section, &format!("CHR{i:03}FontFlag"), flag) & BOLD != 0;
    }
}

/// What `[Char]` says of a character. Their number is the colour set of
/// a message, their slot on the screen and the owner of a mouth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Character {
    pub name: String,
    pub color: Color,
    pub face: Face,
    /// Height of their text in pixels.
    pub size: i32,
    /// Whether their voice plays; `None` without the option.
    pub voice: Option<bool>,
    /// Whether event pictures use the `_H` variant; `None` for a
    /// character without the option.
    pub hair: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub names: [String; NAMES],
    /// Whether `[Player]` names the hero: Summer Radish 2 has no section
    /// and no `PlayerName0n` variable (nor `NameEntry.sdll`).
    pub player: bool,
    pub characters: Vec<Character>,
    /// `[System]` `ProfileName`, the original's own settings and the
    /// titles of its saves, in the game's folder (`SAVE/SMRADISH.INI`,
    /// `SAVE/SummerRadish2.INI`).
    pub profile: Option<String>,
}

/// `Config_DecodeString` (`0x10003cf0`): UTF-8 bytes in hexadecimal, or
/// the text itself after a `@`.
fn decode(text: &str) -> String {
    if let Some(plain) = text.strip_prefix('@') {
        return plain.to_string();
    }
    let digits: Vec<u8> = (text.chars())
        .map_while(|c| c.to_digit(16).map(|d| d as u8))
        .collect();
    let bytes: Vec<u8> = digits.chunks_exact(2).map(|d| d[0] << 4 | d[1]).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A flag of a character: on or off, or without the option.
fn switch(flag: i32) -> Option<bool> {
    (flag & HAS_OPTION != 0).then_some(flag & 1 != 0)
}

fn color(text: &str) -> Option<Color> {
    let n = u32::from_str_radix(text, 16).ok()?;
    let [_, r, g, b] = n.to_be_bytes();
    Some(Color::rgb(r, g, b))
}

impl Config {
    pub fn read(ini: &Profile) -> Self {
        let key = |i: usize| format!("PlayerName{i:02}");
        let names =
            std::array::from_fn(|i| ini.get("Player", &key(i)).map_or_else(String::new, decode));
        let player = (0..NAMES).any(|i| ini.get("Player", &key(i)).is_some());
        let characters = (0..)
            .map_while(|i| {
                let key = |what: &str| format!("CHR{i:03}{what}");
                let name = decode(ini.get("Char", &key("Name"))?);
                let mut face = Face::default();
                face.take(ini, "Char", i);
                Some(Character {
                    name,
                    face,
                    color: (ini.get("Char", &key("FontColor")).and_then(color))
                        .unwrap_or(Color::WHITE),
                    size: ini.int("Char", &key("FontSize"), 28),
                    voice: switch(ini.int("Char", &key("VoiceFlag"), 0)),
                    hair: switch(ini.int("Char", &key("CgFlag"), 0)),
                })
            })
            .collect();
        Self {
            names,
            player,
            characters,
            profile: (ini.get("System", "ProfileName"))
                .filter(|p| !p.is_empty())
                .map(|p| p.replace('\\', "/")),
        }
    }

    /// Takes the switches and fonts of the original's own profile
    /// ([`profile`](Self::profile) `[CharConfig]`), which override those of
    /// `CONFIG.INI`.
    pub fn take_profile(&mut self, ini: &Profile) {
        for (i, c) in self.characters.iter_mut().enumerate() {
            c.face.take(ini, "CharConfig", i);
            for (switch, what) in [(&mut c.voice, "VoiceFlag"), (&mut c.hair, "CgFlag")] {
                let flag = ini.int("CharConfig", &format!("CHR{i:03}{what}"), 0);
                *switch = switch.map(|own| self::switch(flag).unwrap_or(own));
            }
        }
    }

    /// The character whose colour set a message uses; its high bits are
    /// an effect.
    pub fn character(&self, style: i32) -> Option<&Character> {
        self.characters.get((style & 0xfff) as usize)
    }

    /// How a written name plate looks: `名前`, the first character of the
    /// list, stands for it.
    pub fn name_look(&self) -> (i32, Color) {
        (self.characters.first()).map_or((28, Color::WHITE), |c| (c.size, c.color))
    }

    /// The globals `Config_Load` (`0x10006900`) sets.
    pub fn set_globals(&self, globals: &mut Variables) {
        for (i, name) in self.names.iter().enumerate().filter(|_| self.player) {
            globals.insert(format!("PlayerName{i:02}"), Value::Str(name.clone()));
        }
        for c in &self.characters {
            let value = if c.hair == Some(true) { HAIR } else { 0 };
            globals.insert(format!("HAIR{}", c.name), Value::Int(value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_and_names_are_read() {
        let text = "[Player]\nPlayerName00 = E99693\nPlayerName01 = E79EAC\n\
            [Char]\nCHR000Name = E5908DE5898D\nCHR000CgFlag = 0\nCHR000FontColor = 00F0A010\nCHR000FontSize = 24\n\
            CHR001Name = @夏日\nCHR001VoiceFlag = 32768\nCHR001CgFlag = 32769\n\
            CHR000FontName = ＭＳ Ｐゴシック\nCHR000FontFlag = 32768\n\
            CHR001FontName = ＭＳ Ｐ明朝\nCHR001FontFlag = 32769\n";
        let data: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let config = Config::read(&Profile::parse(&data));
        assert_eq!(config.names, ["間", "瞬", "", ""]);
        let [a, b] = &config.characters[..] else {
            panic!("{:?}", config.characters);
        };
        assert_eq!((a.name.as_str(), a.voice, a.hair), ("名前", None, None));
        assert_eq!(a.color, Color::rgb(0xf0, 0xa0, 0x10));
        assert_eq!((a.size, b.size), (24, 28));
        assert_eq!((b.name.as_str(), b.voice), ("夏日", Some(false)));
        assert_eq!(a.face, Face::default());
        let heroine = Face {
            mincho: true,
            bold: true,
        };
        assert_eq!(b.face, heroine);
        let mut globals = Variables::new();
        config.set_globals(&mut globals);
        assert_eq!(globals["HAIR夏日"], Value::Int(0x1_0000));
        assert_eq!(globals["HAIR名前"], Value::Int(0));
        let text =
            "[CharConfig]\nCHR000CgFlag=32769\nCHR001VoiceFlag=32769\nCHR001FontFlag=32768\n";
        let data: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut taken = config.clone();
        taken.take_profile(&Profile::parse(&data));
        let [a, b] = &taken.characters[..] else {
            panic!("{:?}", taken.characters);
        };
        assert_eq!((a.hair, b.voice, b.hair), (None, Some(true), Some(true)));
        assert!(b.face.mincho && !b.face.bold);
        assert!(config.player && config.profile.is_none());
        // Summer Radish 2: no names, and its own profile.
        let text =
            "[System]\nProfileName = SAVE\\SummerRadish2.INI\n[Char]\nCHR000Name = @りでる\n";
        let data: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let two = Config::read(&Profile::parse(&data));
        assert_eq!(two.profile.as_deref(), Some("SAVE/SummerRadish2.INI"));
        let mut globals = Variables::new();
        two.set_globals(&mut globals);
        assert!(!two.player && !globals.contains_key("PlayerName00"));
        // The effect of a sung line does not change its colours.
        assert_eq!(config.character(0x8001).unwrap().name, "夏日");
    }
}
