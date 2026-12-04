//! Message text: the `text` arguments a page is built from (`0x4099b0`),
//! with names inserted and the layout codes read (`Text_Layout`,
//! `0x4069d0`).
//!
//! VNRevival lays the text out itself, so of the codes it keeps the
//! pauses (`{pause p}`, `p` × 100 ms after the previous character), each
//! character's colour (`{font p}`), its speed (`{offset p}`) and its size
//! (`{spacing p}`, relative to the player's text size); font slots are
//! left to the player's settings.

use overflow_lpp::script::{Text, TextPart};

/// Longest name the engine inserts (`0x8c7bf0`, 16 characters).
const NAME_LIMIT: usize = 16;

/// The colour slot the engine starts with (`0x407cd0`).
pub const DEFAULT_COLOUR: i32 = 7;

/// A page being built, or shown.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Page {
    pub text: String,
    /// Pauses: after `chars` characters, wait `ms`.
    pub pauses: Vec<(usize, u32)>,
    /// Each character's colour: a `[FontData]` slot, set by `{font p}`
    /// (`01xx`, glyph byte 7, drawn in `FontColorNN`).
    pub colours: Vec<u8>,
    /// Each character's speed, set by `{offset p}` (`03xx`, glyph `+0xc`):
    /// see [`delay_factor`].
    pub speeds: Vec<i8>,
    /// Each character's size code, set by `{spacing p}` (`02xx`, the GDI
    /// font height): see [`size_factor`].
    pub sizes: Vec<i8>,
    /// The speed and size while the page is built: every page starts at
    /// 0 (`Msg_ShowPage` `0x408000`).
    #[serde(skip)]
    speed: i32,
    #[serde(skip)]
    size: i32,
}

impl Page {
    /// Appends a `text` argument. `colour` is the engine's colour slot,
    /// which carries over from page to page (only `{font p}` changes it).
    pub fn push(&mut self, text: &Text, names: &[String], colour: &mut i32) {
        for part in &text.0 {
            match part {
                TextPart::Char(c) => self.push_char(*c, *colour),
                TextPart::Raw(_) => {}
                TextPart::Name(p) => {
                    for c in name(names, *p).chars() {
                        self.push_char(c, *colour);
                    }
                }
                // Character `w` (from 0) of a name; stammering uses it.
                TextPart::NameChar(p, w) => {
                    if let Some(c) = name(names, *p).chars().nth(usize::from(*w)) {
                        self.push_char(c, *colour);
                    }
                }
                TextPart::Pause(p) if *p > 0 => {
                    let chars = self.text.chars().count();
                    self.pauses.push((chars, *p as u32 * 100));
                }
                TextPart::Font(p) => *colour = *p,
                TextPart::Offset(p) => self.speed = *p,
                TextPart::Spacing(p) => self.size = *p,
                _ => {}
            }
        }
    }

    fn push_char(&mut self, c: char, colour: i32) {
        self.text.push(c);
        self.colours.push(colour.clamp(0, 255) as u8);
        self.speeds.push(self.speed.clamp(-128, 127) as i8);
        self.sizes.push(self.size.clamp(-128, 127) as i8);
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// The colour slot of character `i` (pages saved before colours were
    /// kept are drawn in the default one).
    pub fn colour(&self, i: usize) -> i32 {
        self.colours
            .get(i)
            .map_or(DEFAULT_COLOUR, |&c| i32::from(c))
    }

    /// The size of character `i`, as a multiple of the normal size.
    pub fn scale(&self, i: usize) -> f32 {
        size_factor(self.sizes.get(i).copied().unwrap_or(0))
    }

    /// How long character `i` takes to appear, in units of the normal
    /// character time.
    pub fn delay(&self, i: usize) -> f32 {
        delay_factor(self.speeds.get(i).copied().unwrap_or(0))
    }

    /// Milliseconds of pauses among the first `chars` characters.
    pub fn pause_before(&self, chars: usize) -> u32 {
        (self.pauses.iter())
            .filter(|(at, _)| *at <= chars)
            .map(|(_, ms)| ms)
            .sum()
    }
}

/// A character's time for speed `v` (`MsgWin_Update` state 200,
/// `0x404a10`): `(100 + 9v) / 100` slower above 0, `100 / (100 − 9v)`
/// faster below.
pub fn delay_factor(v: i8) -> f32 {
    let v = f32::from(v);
    if v >= 0.0 {
        (100.0 + 9.0 * v) / 100.0
    } else {
        100.0 / (100.0 - 9.0 * v)
    }
}

/// A character's size for size code `p`, as a multiple of the normal
/// 28-pixel font (`Text_Layout` `0x4069d0`): 28 · (50 + p) / 50 up to 50,
/// 28 · p / 25 above; 28 · (100 + p) / 100 down to −50, 700 / −p below.
pub fn size_factor(p: i8) -> f32 {
    let p = f32::from(p);
    if p > 50.0 {
        p / 25.0
    } else if p >= 0.0 {
        (50.0 + p) / 50.0
    } else if p >= -50.0 {
        (100.0 + p) / 100.0
    } else {
        25.0 / -p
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
    page.push(text, names, &mut DEFAULT_COLOUR.clone());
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
        let mut colour = DEFAULT_COLOUR;
        page.push(&text, &names(), &mut colour);
        assert_eq!(page.text, "「歩くん…ねえ」");
        assert_eq!(page.pauses, vec![(5, 500)]);
        assert_eq!(colour, 2);
        assert_eq!(page.colour(0), 2);
        assert_eq!(page.pause_before(4), 0);
        assert_eq!(page.pause_before(5), 500);
        let first = Text::from_markup("{namechar 3 1}").unwrap();
        assert_eq!(plain(&first, &names()), "ゆ");
    }

    #[test]
    fn keeps_each_characters_colour_and_speed() {
        let mut colour = DEFAULT_COLOUR;
        let mut page = Page::default();
        let first = Text::from_markup("あ{font 6}{offset 10}い").unwrap();
        page.push(&first, &names(), &mut colour);
        // The colour carries over to the next page; the speed does not.
        let mut next = Page::default();
        next.push(&Text::from_markup("う").unwrap(), &names(), &mut colour);
        assert_eq!((page.colour(0), page.colour(1), next.colour(0)), (7, 6, 6));
        assert_eq!(
            (page.delay(0), page.delay(1), next.delay(0)),
            (1.0, 1.9, 1.0)
        );
        assert_eq!(delay_factor(-10), 100.0 / 190.0);
    }

    #[test]
    fn sizes_last_until_the_end_of_the_page() {
        let mut colour = DEFAULT_COLOUR;
        let mut page = Page::default();
        let text = Text::from_markup("{spacing 15}ぷすっ{spacing 0}あ").unwrap();
        page.push(&text, &names(), &mut colour);
        assert_eq!((page.scale(0), page.scale(3)), (1.3, 1.0));
        assert_eq!(size_factor(50), 2.0);
        assert_eq!(size_factor(100), 4.0);
        assert_eq!(size_factor(-10), 0.9);
        assert_eq!(size_factor(-100), 0.25);
    }

    #[test]
    fn speakers_lose_their_brackets() {
        let hero = Text::from_markup("【{name 1}】").unwrap();
        assert_eq!(speaker(&hero, &names()).as_deref(), Some("歩"));
        let none = Text::from_markup(" ").unwrap();
        assert_eq!(speaker(&none, &names()), None);
    }
}
