//! The player's names and the `$` placeholders that show them.
//!
//! At a new game (`sys 17`) the original asks for the hero's surname and
//! given name, each with its reading, and a chat handle (dialog
//! `IDD_NAMEIN`; defaults at `0x443d90`). Texts refer to them, and to the
//! handles of the other chat users, as `$<letter><n>`: `n = 0` is the
//! whole name, `n = k` its k-th character (`0x41b200`).
//!
//! | Letter | Name | Default |
//! |---|---|---|
//! | `M` / `m` | surname / its reading | 緒方 / おがた |
//! | `N` / `n` | given name / its reading | 圭 / ケイ |
//! | `H`, `h` | chat handle | Ａ，Ｗ |
//! | `L`, `l` | EVE's cousin | 歩 |
//! | `A`–`E`, `a`–`e` | other chat users | 稲本店長, ￥２, ツカサ, 和泉, もっちー |
//!
//! Voices: a line can have two recordings, the second one saying the
//! hero's default name. The original plays it only while the readings
//! and the handle are the defaults (flag `0xf866ea`).
//!
//! A translation can give the names in its own language ([`NameDefaults`]): the
//! hero's default names, EVE's cousin and the chat handles.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Handles of the other chat users, in the engine's slot order
/// (`0x443da8`); placeholders `$A`–`$E` are slots 3–6 and 8.
pub const CHAT_USERS: [&str; 12] = [
    "ありす",
    "ＮＥＭ",
    "キツネ",
    "稲本店長",
    "￥２",
    "ツカサ",
    "和泉",
    "ＧＯＮ",
    "もっちー",
    "ぱとら",
    "風",
    "めたる",
];

/// What a chat user is called when the player takes their handle.
const DEFAULT_HANDLE: &str = "Ａ，Ｗ";

/// The names the texts use besides the player's own: the hero's default
/// names, EVE's cousin and the chat handles. The original's are
/// Japanese; a translation can give its own ([`NameDefaults::with`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameDefaults {
    pub surname: String,
    pub given: String,
    /// The hero's default chat handle.
    pub handle: String,
    /// EVE's cousin (`$L`).
    pub cousin: String,
    /// Handles of the chat users, in [`CHAT_USERS`] order.
    pub chat_users: Vec<String>,
}

impl Default for NameDefaults {
    fn default() -> Self {
        Self {
            surname: "緒方".into(),
            given: "圭".into(),
            handle: DEFAULT_HANDLE.into(),
            cousin: "歩".into(),
            chat_users: CHAT_USERS.iter().map(|&u| u.to_string()).collect(),
        }
    }
}

/// Names a translation gives; the ones left out keep the original's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModNames {
    pub surname: Option<String>,
    pub given: Option<String>,
    pub handle: Option<String>,
    pub cousin: Option<String>,
    /// Handles of the chat users, in the engine's slot order; missing or
    /// empty ones keep the original's.
    pub chat_users: Vec<String>,
}

impl NameDefaults {
    /// The original's names with those of a translation.
    pub fn with(names: &ModNames) -> Self {
        let mut defaults = Self::default();
        let fields = [
            (&mut defaults.surname, &names.surname),
            (&mut defaults.given, &names.given),
            (&mut defaults.handle, &names.handle),
            (&mut defaults.cousin, &names.cousin),
        ];
        for (field, name) in fields {
            if let Some(name) = name.as_ref().map(|n| n.trim()).filter(|n| !n.is_empty()) {
                *field = name.to_string();
            }
        }
        for (user, name) in defaults.chat_users.iter_mut().zip(&names.chat_users) {
            if !name.trim().is_empty() {
                *user = name.trim().to_string();
            }
        }
        defaults
    }
}

/// The hero's names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Names {
    pub surname: String,
    pub surname_reading: String,
    pub given: String,
    pub given_reading: String,
    pub handle: String,
    /// The defaults and the other names, from the translation in use
    /// (not saved).
    #[serde(skip)]
    defaults: Arc<NameDefaults>,
}

impl Default for Names {
    fn default() -> Self {
        Self::new(Arc::default())
    }
}

impl Names {
    /// The default names. The readings are always the
    /// original's: the voices say them.
    pub fn new(defaults: Arc<NameDefaults>) -> Self {
        Self {
            surname: defaults.surname.clone(),
            surname_reading: "おがた".into(),
            given: defaults.given.clone(),
            given_reading: "ケイ".into(),
            handle: defaults.handle.clone(),
            defaults,
        }
    }

    pub fn defaults(&self) -> &Arc<NameDefaults> {
        &self.defaults
    }

    /// Changes the other names. The hero's names follow if they were the
    /// defaults; names the player chose are kept.
    pub fn set_defaults(&mut self, defaults: Arc<NameDefaults>) {
        if self.is_default() {
            *self = Self::new(defaults);
        } else {
            self.defaults = defaults;
        }
    }

    /// The hero's names are the defaults.
    pub fn is_default(&self) -> bool {
        *self == Self::new(self.defaults.clone())
    }

    /// Whether voices may say the hero's name: the readings and the
    /// handle are the defaults (what `sys 17` compares). A translated
    /// default handle counts as the default.
    pub fn voiced(&self) -> bool {
        let original = Names::default();
        self.surname_reading == original.surname_reading
            && self.given_reading == original.given_reading
            && (self.handle == original.handle || self.handle == self.defaults.handle)
    }

    /// The handle of chat user `slot`; a user whose handle the player
    /// took is called by the default handle instead.
    pub fn chat_user(&self, slot: usize) -> &str {
        let taken = |user: &str| user == self.handle;
        match (CHAT_USERS.get(slot), self.defaults.chat_users.get(slot)) {
            (Some(&original), Some(user)) if taken(original) || taken(user) => {
                &self.defaults.handle
            }
            (_, Some(user)) => user,
            _ => "",
        }
    }

    fn field(&self, letter: char) -> Option<&str> {
        Some(match letter {
            'M' => &self.surname,
            'm' => &self.surname_reading,
            'N' => &self.given,
            'n' => &self.given_reading,
            'H' | 'h' => &self.handle,
            'L' | 'l' => &self.defaults.cousin,
            'A' | 'a' => self.chat_user(3),
            'B' | 'b' => self.chat_user(4),
            'C' | 'c' => self.chat_user(5),
            'D' | 'd' => self.chat_user(6),
            'E' | 'e' => self.chat_user(8),
            _ => return None,
        })
    }

    /// Replaces the placeholders in `text` and turns the escaped line
    /// breaks (`\n`) into real ones.
    pub fn expand(&self, text: &str) -> String {
        let text = text.replace("\\n", "\n");
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            let tail = &rest[at + 1..];
            let mut chars = tail.chars();
            let letter = chars.next();
            let digits: String = chars.take_while(char::is_ascii_digit).collect();
            match (letter.and_then(|l| self.field(l)), digits.parse::<usize>()) {
                (Some(field), Ok(n)) => {
                    if n == 0 {
                        out.push_str(field);
                    } else if let Some(c) = field.chars().nth(n - 1) {
                        out.push(c);
                    }
                    rest = &tail[letter.map_or(0, char::len_utf8) + digits.len()..];
                }
                _ => {
                    out.push('$');
                    rest = tail;
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// Which of a line's two recordings to play.
    pub fn pick_voice(&self, plain: Option<String>, named: Option<String>) -> Option<String> {
        let named = named.filter(|v| !v.is_empty());
        let plain = plain.filter(|v| !v.is_empty());
        if self.voiced() {
            named.or(plain)
        } else {
            plain
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_names_and_characters() {
        let names = Names::default();
        assert_eq!(names.expand("【$N0】"), "【圭】");
        assert_eq!(names.expand("$M0$N0、$H0"), "緒方圭、Ａ，Ｗ");
        assert_eq!(names.expand("$M2"), "方");
        assert_eq!(names.expand("$M9"), "");
        assert_eq!(names.expand("$L0さん"), "歩さん");
        assert_eq!(names.expand("$A0：$C0"), "稲本店長：ツカサ");
        assert_eq!(names.expand("100$ and $Z0"), "100$ and $Z0");
        assert_eq!(names.expand("a\\nb"), "a\nb");
    }

    #[test]
    fn taking_a_users_handle_renames_them() {
        let names = Names {
            handle: "ツカサ".into(),
            ..Names::default()
        };
        assert_eq!(names.expand("$C0"), DEFAULT_HANDLE);
        assert!(!names.voiced());
    }

    #[test]
    fn named_voices_need_the_default_names() {
        let v = |s: &str| Some(s.to_string());
        let names = Names::default();
        assert_eq!(names.pick_voice(v("A"), v("B")), v("B"));
        assert_eq!(names.pick_voice(v("A"), v("")), v("A"));
        let custom = Names {
            given_reading: "ユウ".into(),
            ..Names::default()
        };
        assert_eq!(custom.pick_voice(v("A"), v("B")), v("A"));
        // The kanji alone does not change what is said.
        let kanji = Names {
            given: "優".into(),
            ..Names::default()
        };
        assert!(kanji.voiced());
    }

    fn spanish() -> Arc<NameDefaults> {
        Arc::new(NameDefaults::with(&ModNames {
            surname: Some("Ogata".into()),
            given: Some("Kei".into()),
            handle: Some("A,W".into()),
            cousin: Some("Ayumu".into()),
            chat_users: vec![
                String::new(),
                String::new(),
                String::new(),
                "Inamoto".into(),
            ],
        }))
    }

    #[test]
    fn a_translation_names_the_cast() {
        let names = Names::new(spanish());
        assert_eq!(names.expand("$M0 $N0, $H0"), "Ogata Kei, A,W");
        assert_eq!(names.expand("$L0 y $A0, $B0"), "Ayumu y Inamoto, ￥２");
        // The translated handle is the default one for the voices.
        assert!(names.voiced());
        // Taking a chat user's handle, in either language, renames them.
        let took = Names {
            handle: "Inamoto".into(),
            ..names.clone()
        };
        assert_eq!(took.expand("$A0"), "A,W");
        let took = Names {
            handle: "稲本店長".into(),
            ..names
        };
        assert_eq!(took.expand("$A0"), "A,W");
    }

    #[test]
    fn changing_the_cast_keeps_chosen_names() {
        let mut names = Names::default();
        names.set_defaults(spanish());
        assert_eq!(
            (names.surname.as_str(), names.given.as_str()),
            ("Ogata", "Kei")
        );
        names.set_defaults(Arc::default());
        assert_eq!(names, Names::default());
        let mut chosen = Names {
            given: "優".into(),
            ..Names::default()
        };
        chosen.set_defaults(spanish());
        assert_eq!(
            (chosen.surname.as_str(), chosen.given.as_str()),
            ("緒方", "優")
        );
        assert_eq!(chosen.expand("$L0"), "Ayumu");
    }
}
