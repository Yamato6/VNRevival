//! The names the texts show through `$` placeholders, as build 201 has
//! them.
//!
//! `0x425a30` replaces `$<letter><n>` with name `<letter>` (`n = 0`) or
//! its `n`-th character. Its table has 22 names (`0x15698ae`, defaults
//! from `0x466dc8` set by `0x429f20`): Pure Mail's, and this game's hero
//! and more chat users.
//!
//! | Letter | Name | Default |
//! |---|---|---|
//! | `Y` | the hero's surname | 古谷 |
//! | `S` | the hero's given name | 奨 |
//! | `M`, `m`, `N`, `n`, `H`, `h`, `L`, `l`, `A`–`E`, `a`–`e` | as in Pure Mail ([`vnr_adv2::names`]) | 緒方, おがた, 圭, ケイ, Ａ，Ｗ, 歩, 稲本店長… |
//! | `1`, `2`, `3`, `0`, `4`, `5`, `6` | chat users | ありす, ＮＥＭ, キツネ, ＧＯＮ, ぱとら, 風, めたる |
//!
//! The table also holds the hero's readings (ふるや, ショウ), which no
//! letter reaches. The player never names anyone; a translation can give
//! all of these names in its own language ([`ModNames`]).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vnr_adv2::names::{ModNames as PureMailModNames, NameDefaults, Names as PureMailNames};

/// The hero's default surname and given name (`$Y`, `$S`).
pub const HERO: (&str, &str) = ("古谷", "奨");

/// Chat user slots ([`CHAT_USERS`]) of the digits `0`–`6`.
const DIGIT_USERS: [usize; 7] = [7, 0, 1, 2, 9, 10, 11];

/// Names a translation gives; the ones left out keep the original's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModNames {
    /// The hero's surname and given name (`$Y`, `$S`).
    pub surname: Option<String>,
    pub given: Option<String>,
    /// Pure Mail's names, and the chat users (the digits too).
    pub pure_mail: PureMailModNames,
}

/// The names of the texts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Names {
    pub surname: String,
    pub given: String,
    /// Pure Mail's names, which this game's texts use too.
    pub pure_mail: PureMailNames,
}

impl Default for Names {
    fn default() -> Self {
        Self {
            surname: HERO.0.to_string(),
            given: HERO.1.to_string(),
            pure_mail: PureMailNames::default(),
        }
    }
}

impl Names {
    /// The original's names with those of a translation.
    pub fn with(names: &ModNames) -> Self {
        let pick = |name: &Option<String>, default: &str| {
            (name.as_deref().map(str::trim))
                .filter(|n| !n.is_empty())
                .unwrap_or(default)
                .to_string()
        };
        Self {
            surname: pick(&names.surname, HERO.0),
            given: pick(&names.given, HERO.1),
            pure_mail: PureMailNames::new(Arc::new(NameDefaults::with(&names.pure_mail))),
        }
    }

    fn field(&self, letter: char) -> Option<&str> {
        match letter {
            'Y' => Some(&self.surname),
            'S' => Some(&self.given),
            '0'..='6' => {
                let slot = DIGIT_USERS[letter as usize - '0' as usize];
                Some(self.pure_mail.chat_user(slot))
            }
            _ => None,
        }
    }

    /// Replaces the placeholders in `text` and turns the escaped line
    /// breaks (`\n`) into real ones.
    pub fn expand(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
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
                // Pure Mail's letters, or no placeholder.
                _ => {
                    out.push('$');
                    rest = tail;
                }
            }
        }
        out.push_str(rest);
        self.pure_mail.expand(&out)
    }

    /// [`Self::expand`] for a text of the scripts: in one with markup
    /// (not `translated`), the names' single-byte characters, which the
    /// markup would eat, go in full-width.
    pub fn expand_in(&self, text: &str, translated: bool) -> String {
        if translated || !self.has_single_bytes() {
            return self.expand(text);
        }
        self.full_width().expand(text)
    }

    fn has_single_bytes(&self) -> bool {
        let pm = &self.pure_mail;
        let d = pm.defaults();
        [
            &self.surname,
            &self.given,
            &pm.surname,
            &pm.given,
            &pm.handle,
            &d.cousin,
        ]
        .into_iter()
        .chain(&d.chat_users)
        .any(|n| n.chars().any(|c| c.is_ascii()))
    }

    /// The names with their ASCII characters in full-width.
    fn full_width(&self) -> Self {
        let pm = &self.pure_mail;
        let d = pm.defaults();
        let defaults = NameDefaults {
            surname: full_width(&d.surname),
            given: full_width(&d.given),
            handle: full_width(&d.handle),
            cousin: full_width(&d.cousin),
            chat_users: d.chat_users.iter().map(|u| full_width(u)).collect(),
        };
        let mut pure_mail = PureMailNames::new(Arc::new(defaults));
        pure_mail.surname = full_width(&pm.surname);
        pure_mail.given = full_width(&pm.given);
        pure_mail.handle = full_width(&pm.handle);
        Self {
            surname: full_width(&self.surname),
            given: full_width(&self.given),
            pure_mail,
        }
    }

    /// Which of a line's two recordings to play (as in Pure Mail).
    pub fn pick_voice(&self, plain: Option<String>, named: Option<String>) -> Option<String> {
        self.pure_mail.pick_voice(plain, named)
    }
}

/// `text` with its ASCII characters in full-width (a space as `　`).
pub fn full_width(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            ' ' => '　',
            '!'..='~' => char::from_u32(c as u32 - 0x21 + 0xff01).unwrap_or(c),
            _ => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_the_build_201_names() {
        let names = Names::default();
        assert_eq!(names.expand("【$S0】"), "【奨】");
        assert_eq!(names.expand("$Y0$S0、$M0$N0"), "古谷奨、緒方圭");
        assert_eq!(
            names.expand("$Y2と$10と$00\\n$60"),
            "谷とありすとＧＯＮ\nめたる"
        );
        assert_eq!(names.expand("$A0 $L0 $Z0 $"), "稲本店長 歩 $Z0 $");
    }

    #[test]
    fn a_translation_names_everyone() {
        let names = Names::with(&ModNames {
            given: Some("Shō".into()),
            surname: Some(" ".into()),
            pure_mail: PureMailModNames {
                given: Some("Kei".into()),
                chat_users: vec!["Alice".into()],
                ..Default::default()
            },
        });
        assert_eq!(
            names.expand("$Y0$S0 $N0 $10 $20"),
            "古谷Shō Kei Alice ＮＥＭ"
        );
        assert_eq!(Names::with(&ModNames::default()), Names::default());
        // Into text with markup, in full-width.
        assert_eq!(names.expand_in("【$S0】$N0", false), "【Ｓｈō】Ｋｅｉ");
        assert_eq!(names.expand_in("[$S0]", true), "[Shō]");
        assert_eq!(Names::default().expand_in("$N0", false), "圭");
    }
}
