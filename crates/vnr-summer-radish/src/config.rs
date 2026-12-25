//! `CONFIG.INI`, the defaults `Config.sdll` starts from: the hero's
//! names, and the text colour, voice and hair option of each character.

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

/// What `[Char]` says of a character. Their number is the colour set of
/// a message, their slot on the screen and the owner of a mouth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Character {
    pub name: String,
    pub color: Color,
    /// Height of their text in pixels.
    pub size: i32,
    pub voice: bool,
    /// Whether event pictures use the `_H` variant; `None` for a
    /// character without the option.
    pub hair: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub names: [String; NAMES],
    pub characters: Vec<Character>,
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

fn color(text: &str) -> Option<Color> {
    let n = u32::from_str_radix(text, 16).ok()?;
    let [_, r, g, b] = n.to_be_bytes();
    Some(Color::rgb(r, g, b))
}

impl Config {
    pub fn read(ini: &Profile) -> Self {
        let names = std::array::from_fn(|i| {
            (ini.get("Player", &format!("PlayerName{i:02}"))).map_or_else(String::new, decode)
        });
        let characters = (0..)
            .map_while(|i| {
                let key = |what: &str| format!("CHR{i:03}{what}");
                let option = |what: &str| {
                    let flag = ini.int("Char", &key(what), 0);
                    (flag & HAS_OPTION != 0).then_some(flag & 1 != 0)
                };
                Some(Character {
                    name: decode(ini.get("Char", &key("Name"))?),
                    color: (ini.get("Char", &key("FontColor")).and_then(color))
                        .unwrap_or(Color::WHITE),
                    size: ini.int("Char", &key("FontSize"), 28),
                    voice: option("VoiceFlag").unwrap_or(true),
                    hair: option("CgFlag"),
                })
            })
            .collect();
        Self { names, characters }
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
        for (i, name) in self.names.iter().enumerate() {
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
            CHR001Name = @夏日\nCHR001VoiceFlag = 32768\nCHR001CgFlag = 32769\n";
        let data: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let config = Config::read(&Profile::parse(&data));
        assert_eq!(config.names, ["間", "瞬", "", ""]);
        let [a, b] = &config.characters[..] else {
            panic!("{:?}", config.characters);
        };
        assert_eq!((a.name.as_str(), a.voice, a.hair), ("名前", true, None));
        assert_eq!(a.color, Color::rgb(0xf0, 0xa0, 0x10));
        assert_eq!((a.size, b.size), (24, 28));
        assert_eq!((b.name.as_str(), b.voice), ("夏日", false));
        let mut globals = Variables::new();
        config.set_globals(&mut globals);
        assert_eq!(globals["HAIR夏日"], Value::Int(0x1_0000));
        assert_eq!(globals["HAIR名前"], Value::Int(0));
        // The effect of a sung line does not change its colours.
        assert_eq!(config.character(0x8001).unwrap().name, "夏日");
    }
}
