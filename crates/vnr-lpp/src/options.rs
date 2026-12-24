//! Options of Large PonPon itself, kept as `options.json` in the game's
//! data folder. They stand for the original's settings dialog and name
//! dialog:
//!
//! * the four names (`[NameData]`: family name, given name, and their
//!   readings), asked by `name_dialog` at a new game;
//! * ＰｏｎＰｏｎモード (`Config32`, the scripts' `u32`): CGs in their `_P`
//!   versions;
//! * アンダーヘアー (`Config48`–`54`) for each heroine;
//! * each character's voice (`Config56`–`63`, `voice_char` 2–9);
//! * the translation in use (see [`vnr_core::mods`]).

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use vnr_core::{GameOption, Language};

const FILE: &str = "options.json";

/// The name fields, in `[NameData]` order, as `(id, English, Spanish,
/// Japanese)`.
const NAMES: [(&str, &str, &str, &str); 4] = [
    ("family", "Family name", "Apellido", "姓"),
    ("given", "Given name", "Nombre", "名"),
    (
        "family_reading",
        "Family name (reading)",
        "Apellido (lectura)",
        "姓（よみ）",
    ),
    (
        "given_reading",
        "Given name (reading)",
        "Nombre (lectura)",
        "名（よみ）",
    ),
];

/// The name dialog takes up to six characters.
pub const NAME_CHARS: usize = 6;

/// The characters of `voice_char` 2–9 (`DEFINE.OBJ` subroutine 4); 9 is
/// the minor women (a clerk, a girl, the mysterious woman).
pub const CHARACTERS: [&str; 8] = [
    "るり香",
    "美咲",
    "ゆかり",
    "桃里",
    "かおり",
    "さつき",
    "キリシマ",
    "",
];

/// Heroines with a hair option (`Config48`–`54`).
pub const HAIR: usize = 7;

/// Global flags that add さつき and キリシマ (indices 5 and 6 of
/// [`CHARACTERS`]) to the dialog's lists (`Flags_Test`, `0x412930`): set by
/// `SATUKI2.OBJ` and `TAITYOU1.OBJ`.
pub const LATE_HEROINES: [(usize, usize); 2] = [(5, 4007), (6, 4008)];

/// The original's defaults (`MAINSYS.INI` as shipped).
const HAIR_DEFAULT: [bool; HAIR] = [true, false, true, true, false, false, true];

/// The game's options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameOptions {
    /// Names for new games; `None` uses the defaults.
    pub names: [Option<String>; 4],
    pub ponpon: bool,
    pub hair: [bool; HAIR],
    pub voices: [bool; 8],
    pub translation: Option<String>,
}

impl Default for GameOptions {
    fn default() -> Self {
        Self {
            names: Default::default(),
            ponpon: true,
            hair: HAIR_DEFAULT,
            voices: [true; 8],
            translation: None,
        }
    }
}

fn on_off(language: Language) -> Vec<(String, String)> {
    let (on, off) = match language {
        Language::English => ("On", "Off"),
        Language::Spanish => ("Sí", "No"),
        Language::Japanese => ("ON", "OFF"),
    };
    vec![("1".into(), on.into()), ("0".into(), off.into())]
}

fn flag(on: bool) -> String {
    if on { "1" } else { "0" }.into()
}

fn parse_flag(value: &str) -> Result<bool, String> {
    match value {
        "1" => Ok(true),
        "0" => Ok(false),
        _ => Err(format!("{value} is not 0 or 1")),
    }
}

impl GameOptions {
    pub fn load(dir: &Path) -> Self {
        fs::read(dir.join(FILE))
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default()
    }

    pub fn store(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        fs::write(dir.join(FILE), json)
    }

    /// The names, with `defaults` where none was given.
    pub fn names(&self, defaults: &[String; 4]) -> [String; 4] {
        std::array::from_fn(|i| self.names[i].clone().unwrap_or_else(|| defaults[i].clone()))
    }

    /// The `ConfigNN` values these options stand for, as `(slot, value)`.
    pub fn config(&self) -> Vec<(usize, u16)> {
        let mut config = vec![(32, u16::from(self.ponpon))];
        config.extend((self.hair.iter().enumerate()).map(|(i, &on)| (48 + i, u16::from(on))));
        config.extend((self.voices.iter().enumerate()).map(|(i, &on)| (56 + i, u16::from(on))));
        config
    }

    /// The options as the interface shows them. As in the original's
    /// dialog, さつき and キリシマ are listed only once `is_set` says their
    /// [`LATE_HEROINES`] flag is set; hidden options keep their values.
    pub fn fields(
        &self,
        language: Language,
        defaults: &[String; 4],
        is_set: impl Fn(usize) -> bool,
    ) -> Vec<GameOption> {
        let listed = |i: usize| {
            (LATE_HEROINES.iter())
                .find(|(who, _)| *who == i)
                .is_none_or(|&(_, f)| is_set(f))
        };
        let pick = |en: &str, es: &str, ja: &str| -> String {
            match language {
                Language::English => en,
                Language::Spanish => es,
                Language::Japanese => ja,
            }
            .to_string()
        };
        let names = self.names(defaults);
        let mut fields: Vec<GameOption> = NAMES
            .iter()
            .enumerate()
            .map(|(i, &(id, en, es, ja))| GameOption {
                id: id.into(),
                label: pick(en, es, ja),
                value: names[i].clone(),
                default: defaults[i].clone(),
                max_chars: NAME_CHARS,
                hint: None,
                choices: Vec::new(),
            })
            .collect();
        let toggle = |id: String, label: String, on: bool, default: bool, hint| GameOption {
            id,
            label,
            value: flag(on),
            default: flag(default),
            max_chars: 0,
            hint,
            choices: on_off(language),
        };
        fields.push(toggle(
            "ponpon".into(),
            pick("PonPon mode", "Modo PonPon", "ＰｏｎＰｏｎモード"),
            self.ponpon,
            true,
            Some(pick(
                "Shows the PonPon versions of the event pictures.",
                "Muestra las versiones PonPon de las imágenes de eventos.",
                "イベントＣＧをＰｏｎＰｏｎ版で表示します。",
            )),
        ));
        for (i, &on) in self.hair.iter().enumerate().filter(|(i, _)| listed(*i)) {
            let who = CHARACTERS[i];
            fields.push(toggle(
                format!("hair{}", i + 2),
                pick(
                    &format!("Under hair: {who}"),
                    &format!("Vello: {who}"),
                    &format!("アンダーヘアー：{who}"),
                ),
                on,
                HAIR_DEFAULT[i],
                None,
            ));
        }
        for (i, &on) in self.voices.iter().enumerate().filter(|(i, _)| listed(*i)) {
            let who = match CHARACTERS[i] {
                "" => pick("other women", "otras mujeres", "その他の女性"),
                name => name.to_string(),
            };
            fields.push(toggle(
                format!("voice{}", i + 2),
                pick(
                    &format!("Voice: {who}"),
                    &format!("Voz: {who}"),
                    &format!("音声：{who}"),
                ),
                on,
                true,
                None,
            ));
        }
        fields
    }

    /// Changes option `id`.
    pub fn set(&mut self, id: &str, value: &str) -> Result<(), String> {
        if let Some(i) = NAMES.iter().position(|n| n.0 == id) {
            let value = value.trim();
            if value.is_empty() {
                return Err("it cannot be empty".into());
            }
            if value.chars().count() > NAME_CHARS {
                return Err(format!("at most {NAME_CHARS} characters"));
            }
            self.names[i] = Some(value.to_string());
            return Ok(());
        }
        let numbered = |prefix: &str| {
            id.strip_prefix(prefix)
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(2))
        };
        if id == "ponpon" {
            self.ponpon = parse_flag(value)?;
        } else if let Some(i) = numbered("hair").filter(|&i| i < HAIR) {
            self.hair[i] = parse_flag(value)?;
        } else if let Some(i) = numbered("voice").filter(|&i| i < 8) {
            self.voices[i] = parse_flag(value)?;
        } else {
            return Err(format!("unknown option {id}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> [String; 4] {
        ["伊能", "歩", "いのう", "あゆむ"].map(String::from)
    }

    #[test]
    fn fields_edit_names_and_switches() {
        let mut options = GameOptions::default();
        let fields = options.fields(Language::Spanish, &defaults(), |_| true);
        assert_eq!(fields.len(), 4 + 1 + HAIR + 8);
        assert_eq!(
            (fields[1].label.as_str(), fields[1].value.as_str()),
            ("Nombre", "歩")
        );
        options.set("given", " 優 ").unwrap();
        assert_eq!(options.names(&defaults())[1], "優");
        assert!(options.set("given", "").is_err());
        assert!(options.set("given", "あいうえおかき").is_err());
        options.set("voice3", "0").unwrap();
        options.set("hair2", "0").unwrap();
        options.set("ponpon", "0").unwrap();
        assert!(options.set("voice10", "0").is_err());
        assert!(options.set("hair9", "1").is_err());
        assert!(options.set("ponpon", "2").is_err());
        let config = options.config();
        assert!(config.contains(&(32, 0)));
        assert!(config.contains(&(48, 0)) && config.contains(&(50, 1)));
        assert!(config.contains(&(57, 0)) && config.contains(&(56, 1)));
    }

    #[test]
    fn late_heroines_wait_for_their_flags() {
        let options = GameOptions::default();
        let ids = |flag: &dyn Fn(usize) -> bool| -> Vec<String> {
            (options
                .fields(Language::Japanese, &defaults(), flag)
                .into_iter())
            .map(|f| f.id)
            .collect()
        };
        let none = ids(&|_| false);
        assert_eq!(none.len(), 4 + 1 + HAIR + 8 - 4);
        for id in ["hair7", "hair8", "voice7", "voice8"] {
            assert!(!none.iter().any(|f| f == id), "{id}");
        }
        assert!(none.iter().any(|f| f == "voice9"));
        let satsuki = ids(&|f| f == 4007);
        assert!(satsuki.iter().any(|f| f == "hair7") && satsuki.iter().any(|f| f == "voice7"));
        assert!(!satsuki.iter().any(|f| f == "hair8"));
    }

    #[test]
    fn round_trips() {
        let dir = std::env::temp_dir().join(format!("vnr-lpp-options-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(GameOptions::load(&dir), GameOptions::default());
        let mut options = GameOptions::default();
        options.set("family", "山田").unwrap();
        options.translation = Some("es".into());
        options.store(&dir).unwrap();
        assert_eq!(GameOptions::load(&dir), options);
        fs::remove_dir_all(dir).unwrap();
    }
}
