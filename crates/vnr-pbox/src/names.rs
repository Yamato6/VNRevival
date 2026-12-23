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
//! letter reaches.

use serde::{Deserialize, Serialize};
use vnr_adv2::names::{CHAT_USERS, Names as PureMailNames};

/// The hero's default surname and given name (`$Y`, `$S`).
pub const HERO: (&str, &str) = ("古谷", "奨");

/// Chat user slots ([`CHAT_USERS`]) of the digits `0`–`6`.
const DIGIT_USERS: [usize; 7] = [7, 0, 1, 2, 9, 10, 11];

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
    fn field(&self, letter: char) -> Option<&str> {
        match letter {
            'Y' => Some(&self.surname),
            'S' => Some(&self.given),
            '0'..='6' => {
                let slot = DIGIT_USERS[letter as usize - '0' as usize];
                Some(CHAT_USERS[slot])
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

    /// Which of a line's two recordings to play (as in Pure Mail).
    pub fn pick_voice(&self, plain: Option<String>, named: Option<String>) -> Option<String> {
        self.pure_mail.pick_voice(plain, named)
    }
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
}
