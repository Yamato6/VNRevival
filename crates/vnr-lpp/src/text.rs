//! Message text: the `text` arguments a page is built from (`0x4099b0`),
//! with names inserted and the layout codes read (`Text_Layout`,
//! `0x4069d0`).
//!
//! VNRevival lays the text out itself, so of the codes it keeps the
//! pauses (`{pause p}`, `p` × 100 ms after the previous character) and
//! the colour slot of the page (`{font p}`); sizes, speeds and font slots
//! are left to the player's settings.

use overflow_lpp::script::{Text, TextPart};

/// Longest name the engine inserts (`0x8c7bf0`, 16 characters).
const NAME_LIMIT: usize = 16;

/// A page being built, or shown.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Page {
    pub text: String,
    /// Pauses: after `chars` characters, wait `ms`.
    pub pauses: Vec<(usize, u32)>,
    /// The last `{font p}` (colour slot).
    pub colour: Option<i32>,
}

impl Page {
    /// Appends a `text` argument.
    pub fn push(&mut self, text: &Text, names: &[String]) {
        for part in &text.0 {
            match part {
                TextPart::Char(c) => self.text.push(*c),
                TextPart::Raw(_) => {}
                TextPart::Name(p) => self.text.push_str(&name(names, *p)),
                // Character `w` (from 0) of a name; stammering uses it.
                TextPart::NameChar(p, w) => {
                    if let Some(c) = name(names, *p).chars().nth(usize::from(*w)) {
                        self.text.push(c);
                    }
                }
                TextPart::Pause(p) if *p > 0 => {
                    let chars = self.text.chars().count();
                    self.pauses.push((chars, *p as u32 * 100));
                }
                TextPart::Font(p) => self.colour = Some(*p),
                _ => {}
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Milliseconds of pauses among the first `chars` characters.
    pub fn pause_before(&self, chars: usize) -> u32 {
        (self.pauses.iter())
            .filter(|(at, _)| *at <= chars)
            .map(|(_, ms)| ms)
            .sum()
    }
}

/// Name `p` of the name table (`{name p}`).
fn name(names: &[String], p: i32) -> String {
    usize::try_from(p)
        .ok()
        .and_then(|p| names.get(p))
        .map(|n| n.chars().take(NAME_LIMIT).collect())
        .unwrap_or_default()
}

/// A text as plain characters, names inserted.
pub fn plain(text: &Text, names: &[String]) -> String {
    let mut page = Page::default();
    page.push(text, names);
    page.text
}

/// A speaker plate as shown: `【…】` removed; `None` for narration
/// (`speaker " "`).
pub fn speaker(text: &Text, names: &[String]) -> Option<String> {
    let s = plain(text, names);
    let s = s.trim();
    let s = s
        .strip_prefix('【')
        .and_then(|s| s.strip_suffix('】'))
        .unwrap_or(s)
        .trim();
    (!s.is_empty()).then(|| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ["伊能", "歩", "いのう", "あゆむ"]
            .map(String::from)
            .to_vec()
    }

    #[test]
    fn builds_pages_with_names_and_pauses() {
        let text = Text::from_markup("{effect 2}{font 2}「{name 1}くん…{pause 5}ねえ」").unwrap();
        let mut page = Page::default();
        page.push(&text, &names());
        assert_eq!(page.text, "「歩くん…ねえ」");
        assert_eq!(page.pauses, vec![(5, 500)]);
        assert_eq!(page.colour, Some(2));
        assert_eq!(page.pause_before(4), 0);
        assert_eq!(page.pause_before(5), 500);
        let first = Text::from_markup("{namechar 3 1}").unwrap();
        assert_eq!(plain(&first, &names()), "ゆ");
    }

    #[test]
    fn speakers_lose_their_brackets() {
        let hero = Text::from_markup("【{name 1}】").unwrap();
        assert_eq!(speaker(&hero, &names()).as_deref(), Some("歩"));
        let none = Text::from_markup(" ").unwrap();
        assert_eq!(speaker(&none, &names()), None);
    }
}
