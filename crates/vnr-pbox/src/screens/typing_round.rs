//! A word of the typing game (`sys 90`): the round `0x40b8d0` that
//! [`TypingRound`](crate::game::TypingWord) (`0x40b0a0`) opens once it has
//! picked the word. This is the round's model; the session draws it.
//!
//! - **Keys.** The program reads virtual-key codes from its key queue
//!   (`0x4201a0`), with Shift as `0x100`, and turns them into characters
//!   through a JIS-layout table (`0x40ebf0`, [`key_char`]). The shell
//!   reports keys by position ([`vk_of_usage`], D18). The queue also takes
//!   the left (`1`) and middle (`4`) buttons and the wheel (`0x100` up,
//!   `0x101` down), which type nothing: in a round they are misses.
//!   Shift, Ctrl, Caps Lock and the kana key are not queued. Escape gives
//!   up at once (answer 2). The queue is emptied after the blink and the
//!   battle, before the opening remark (`0x43f700` at `0x40c3bd`), so keys
//!   typed during them are lost; a key during the remark or `SE044` cuts
//!   the wait (the voice goes on) and is typed.
//! - **Text.** [`strip`] drops punctuation by level, then [`Word::parse`]
//!   splits the text into segments: `<漢字:かな>` shows the kanji and is
//!   typed as the reading; any other double-byte character is its own
//!   segment, typed as itself; single-byte characters are dropped.
//!   A word a translation gives is split by [`Word::parse_translated`]
//!   instead and typed letter by letter, with the letters lesson's table
//!   added to the round's ([`with_letters`]); not in the original.
//! - **Tables.** [`table`]: romaji or kana input, or a lesson's table
//!   ([`super::typing_tables`]). Each round starts with the table's own
//!   order as the preference list (MRU, `0x93c1b0`).
//! - **Matching** ([`Matcher`]): at each kana, the candidates are the
//!   entries whose kana starts the rest of the reading (katakana read as
//!   hiragana, [`same_kana`]), in preference order. A key goes through the
//!   live candidates in order: a match keeps the candidate (and when it
//!   was its last key, the kana is typed with it and the scan stops); a
//!   mismatch drops it, and when the "ん" rule holds and keys were typed
//!   for this kana already, the kana is typed as ん with "n" and the key
//!   counts again for the next kana. No candidate left: a miss (the live
//!   set stays). Otherwise every live candidate moves to the front of the
//!   preference list, the first last, and the guide is planned again. The
//!   ん rule: romaji input, the candidate's kana is ん, and the reading's
//!   next character is not な–の.
//! - **Guide** ([`Matcher::plan`]): the reading cut into the entries the
//!   preference list fits first (the "n" entry first after ん by "n"); the
//!   kana already typed keep theirs.
//! - **Timer** (matches only, [`tick_ms`]): counted from the start of
//!   the opening remark; 40 steps; at step 20 the
//!   opponent's remark of kind 1, at 30 `SE045`; after the 40th the time
//!   is up: the remark of kind 2 and answer 1.
//! - **Misses**: `SE044` (the round waits for it; a key cuts the wait);
//!   in MANIA the left gauge goes up by one, and at 50 the round is lost.
//! - **Auto mode** (`sys 9d`): every 200 ms the first candidate's next key
//!   is typed.
//! - **Record** ([`Record`]): what the score sheets (`sys 9c`, `7d`) read.

use super::Cue;
use std::sync::LazyLock;

use super::typing_tables::{KANA, LETTERS, ROMAJI};
use crate::game::TypingWord;

/// An entry of a conversion table: the keys (characters of
/// [`key_char`]) and the kana they type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub keys: &'static [u8],
    pub kana: &'static str,
}

/// The entry before each table (index −1, `0x455e30`): ん by "n".
pub const N: Entry = Entry {
    keys: b"n",
    kana: "ん",
};

/// Shift held, added to a key code.
pub const SHIFT: u16 = 0x100;
/// Gives the round up.
pub const ESCAPE: u16 = 0x1b;
/// The buttons and the wheel as the key queue has them.
pub const LEFT_BUTTON: u16 = 1;
pub const MIDDLE_BUTTON: u16 = 4;
pub const WHEEL_UP: u16 = 0x100;
pub const WHEEL_DOWN: u16 = 0x101;

/// Steps of the timer; the remark and the sound on the way.
pub const STEPS: u32 = 40;
const HALF_STEP: u32 = 20;
const HURRY_STEP: u32 = 30;
pub const SOUND_MISS: &str = "SE044";
pub const SOUND_HURRY: &str = "SE045";
/// The opponent's remarks (`0x45bbf0`): at the start, half way, at the
/// time-out.
pub const REMARK_START: u8 = 0;
pub const REMARK_HALF: u8 = 1;
pub const REMARK_TIME_UP: u8 = 2;
/// Auto mode's typing pace.
const AUTO_MS: u64 = 200;
/// The mode label's blinks when the input mode is flipped, and their
/// pace.
const BLINKS: u32 = 5;
const BLINK_MS: u64 = 34;
/// A match's first word: the music (`PlayBgm(47, loop)`), then
/// `battle.anim`, a frame every 66 ms (`0x408eb0`, not cut by input).
pub const BATTLE_MUSIC: i32 = 47;
pub const BATTLE_FRAMES: u32 = 43;
const BATTLE_MS: u64 = 66;

/// `0x40e5b0`: the lessons board's square (1–48) of a key character;
/// `0xff` none.
#[rustfmt::skip]
const SQUARES: [u8; 256] = [
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x24, 0x23, 0x2d, 0x0b, 0x2e, 0x2f,
    0x0a, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x24, 0x23, 0x2d, 0x0b, 0x2e, 0x2f,
    0x18, 0x1a, 0x2a, 0x28, 0x1c, 0x10, 0x1d, 0x1e, 0x1f, 0x15, 0x20, 0x21, 0x22, 0x2c, 0x2b, 0x16,
    0x17, 0x0e, 0x11, 0x1b, 0x12, 0x14, 0x29, 0x0f, 0x27, 0x13, 0x26, 0x19, 0x0d, 0x25, 0x0c, 0x30,
    0x0c, 0x1a, 0x2a, 0x28, 0x1c, 0x10, 0x1d, 0x1e, 0x1f, 0x15, 0x20, 0x21, 0x22, 0x2c, 0x2b, 0x16,
    0x17, 0x0e, 0x11, 0x1b, 0x12, 0x14, 0x29, 0x0f, 0x27, 0x13, 0x26, 0x19, 0x0d, 0x25, 0x22, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0x2e, 0x19, 0x25, 0x2d, 0x2f, 0x0a, 0x03, 0x10, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x26,
    0x0d, 0x03, 0x10, 0x04, 0x05, 0x06, 0x12, 0x1e, 0x1f, 0x24, 0x2a, 0x27, 0x1c, 0x11, 0x17, 0x28,
    0x0e, 0x1a, 0x26, 0x0f, 0x1b, 0x14, 0x15, 0x01, 0x2d, 0x21, 0x1d, 0x29, 0x02, 0x0c, 0x0b, 0x20,
    0x2b, 0x25, 0x2f, 0x2c, 0x07, 0x08, 0x09, 0x16, 0x18, 0x2e, 0x23, 0x30, 0x0a, 0x13, 0x18, 0x19,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
];

/// `0x460f10`: each square's top left (`0x40ac20`); 60×60 each.
#[rustfmt::skip]
const SQUARE_AT: [(i32, i32); 48] = [
    (13, 31), (71, 33), (129, 33), (188, 30), (248, 32), (306, 31), (363, 31), (424, 32),
    (482, 32), (541, 32), (604, 31), (665, 34), (722, 33), (39, 91), (97, 92), (153, 91),
    (212, 91), (271, 90), (333, 92), (387, 90), (448, 93), (505, 90), (565, 91), (629, 91),
    (686, 92), (56, 151), (114, 151), (174, 151), (230, 148), (291, 150), (349, 150), (406, 150),
    (465, 150), (524, 150), (583, 149), (644, 151), (700, 151), (74, 210), (131, 210), (189, 208),
    (249, 210), (307, 209), (366, 210), (422, 209), (482, 210), (539, 211), (601, 210), (665, 208),
];
pub const SQUARE_SIZE: i32 = 60;

/// `DrawMapSquare` (`0x40aad0`) for key character `key`: its square's
/// place, and whether it has one: for a key without a square, lit or put
/// out, the board is put back at (0, 0).
fn square(key: u8) -> ((i32, i32), bool) {
    let n = SQUARES[usize::from(key)];
    match (usize::from(n).checked_sub(1)).and_then(|i| SQUARE_AT.get(i)) {
        Some(&at) => (at, true),
        None => ((0, 0), false),
    }
}

/// The board's square at `at`: lit (the board picture with `pcpoint`
/// over it) or put back as the board was when the round began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Square {
    pub at: (i32, i32),
    pub lit: bool,
}

/// Part of the guide (`0x40d9c0`): kana of the plan typed together over
/// the glyphs of the word they read, the shortest run of whole segments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Places in the plan.
    pub kana: std::ops::Range<usize>,
    /// Glyphs of [`Word::shown`] under it.
    pub glyphs: std::ops::Range<usize>,
}
/// The MANIA gauge's end.
pub const MANIA_LIMIT: i32 = 50;

/// The answers.
pub const TYPED: i32 = 0;
pub const LOST: i32 = 1;
pub const GAVE_UP: i32 = 2;

/// The JIS virtual key at a USB HID usage (the keys of a Japanese 106/109
/// keyboard as Windows names them); `None` for keys the key queue does
/// not take (modifiers, Caps Lock, the kana and 半角/全角 keys) or that
/// the program never sees.
pub fn vk_of_usage(code: u16) -> Option<u16> {
    Some(match code {
        0x04..=0x1d => 0x41 + (code - 0x04),
        0x1e..=0x26 => 0x31 + (code - 0x1e),
        0x27 => 0x30,
        0x28 | 0x58 => 0x0d,
        0x29 => 0x1b,
        0x2a => 0x08,
        0x2b => 0x09,
        0x2c => 0x20,
        0x2d => 0xbd,        // - =
        0x2e => 0xde,        // ^ ~
        0x2f => 0xc0,        // @ `
        0x30 => 0xdb,        // [ {
        0x31 | 0x32 => 0xdd, // ] }
        0x33 => 0xbb,        // ; +
        0x34 => 0xba,        // : *
        0x36 => 0xbc,
        0x37 => 0xbe,
        0x38 => 0xbf,
        0x3a..=0x45 => 0x70 + (code - 0x3a), // F1–F12
        0x48 => 0x13,
        0x49 => 0x2d,
        0x4a => 0x24,
        0x4b => 0x21,
        0x4c => 0x2e,
        0x4d => 0x23,
        0x4e => 0x22,
        0x4f => 0x27,
        0x50 => 0x25,
        0x51 => 0x28,
        0x52 => 0x26,
        0x54 => 0x6f,
        0x55 => 0x6a,
        0x56 => 0x6d,
        0x57 => 0x6b,
        0x59..=0x61 => 0x61 + (code - 0x59),
        0x62 => 0x60,
        0x63 => 0x6e,
        0x67 => 0x92, // keypad =
        0x85 => 0x6c, // keypad ,
        0x87 => 0xe2, // ろ \ _
        0x89 => 0xdc, // ￥ |
        0x8a => 0x1c, // 変換
        0x8b => 0x1d, // 無変換
        _ => return None,
    })
}

/// `0x40ebf0`: the character of a key code (virtual key, `+ 0x100` with
/// Shift); 0 for none. On the JIS layout, but as the program has it:
/// Shift+`@` is `~` and Shift+`^` is `` ` ``; the ろ key and `VK_OEM_8`
/// give `0xdb` (ろ in the kana table), Shift+0 `0xa6` (を).
pub fn key_char(code: u16) -> u8 {
    let shift = code & SHIFT != 0;
    let vk = code & 0xff;
    let plain = |c: u8| c;
    match (vk, shift) {
        (0x30, false) => b'0',
        (0x30, true) => 0xa6,
        (0x31..=0x39, false) => vk as u8,
        (0x31..=0x39, true) => b"!\"#$%&'()"[usize::from(vk - 0x31)],
        (0x41..=0x5a, false) => vk as u8 + 0x20,
        (0x41..=0x5a, true) => vk as u8,
        (0x60..=0x6f, _) => b"0123456789*+,-./"[usize::from(vk - 0x60)],
        (0x92, _) => b'=',
        (0xba, false) => b':',
        (0xba, true) => b'*',
        (0xbb, false) => b';',
        (0xbb, true) => b'+',
        (0xbc, false) => b',',
        (0xbc, true) => b'<',
        (0xbd, false) => b'-',
        (0xbd, true) => b'=',
        (0xbe, false) => b'.',
        (0xbe, true) => b'>',
        (0xbf, false) => b'/',
        (0xbf, true) => b'?',
        (0xc0, false) => b'@',
        (0xc0, true) => b'~',
        (0xdb, false) => b'[',
        (0xdb, true) => b'{',
        (0xdc, false) => b'\\',
        (0xdc, true) => b'|',
        (0xdd, false) => b']',
        (0xdd, true) => b'}',
        (0xde, false) => b'^',
        (0xde, true) => b'`',
        (0xdf | 0xe2, false) => plain(0xdb),
        (0xdf | 0xe2, true) => b'_',
        _ => 0,
    }
}

/// Shift-JIS `0x8140` on (`0x40f920` maps the characters of `0x461ec0` to
/// `0x8140` plus their place); `0x817f` is not a character.
const SJIS_8140: &str = "　、。，．・：；？！゛゜´｀¨＾￣＿ヽヾゝゞ〃仝々〆〇ー―‐／＼～∥｜…‥‘’“”（）〔〕［］｛｝〈〉《》「」『』【】＋－±×÷＝≠＜＞≦≧∞∴♂♀°′″℃￥＄￠￡％＃＆＊＠";
/// `0x461ec0`: the single-byte characters `0x40f920` widens that way.
const NARROW_8140: &[u8; 88] = b" \xa4\xa1,.\xa5:;?!\xde\xdf   ^ _         \xb0  / ~ |  `' \"()  []{}    \xa2\xa3    +-    = <>          \\$  %#&*@";

/// `0x40f920`: a key character as the guide shows it, full-width: digits
/// and letters, the symbols of `0x461ec0`; `None` for the rest (the
/// tables hold no other keys).
pub fn wide(key: u8) -> Option<char> {
    let shifted = |base: char, from: u8| char::from_u32(base as u32 + u32::from(key - from));
    match key {
        b'0'..=b'9' => shifted('０', b'0'),
        b'A'..=b'Z' => shifted('Ａ', b'A'),
        b'a'..=b'z' => shifted('ａ', b'a'),
        _ => {
            let i = NARROW_8140.iter().position(|&c| c == key)?;
            // The rows of Shift-JIS skip `0x7f`.
            let i = if i >= 0x3f { i - 1 } else { i };
            SJIS_8140.chars().nth(i)
        }
    }
}

/// `0x40e450` with `0x461e00`, `0x461d30` and `0x461d98`: a voiced kana as
/// its base and ゛ (or ゜); other characters as they are.
fn split_voiced(c: char, out: &mut String) {
    const VOICED: &str =
        "がぎぐげござじずぜぞだぢづでどばびぶべぼヴガギグゲゴザジズゼゾダヂヅデドバビブベボ";
    const SEMI: &str = "ぱぴぷぺぽパピプペポ";
    let (base, mark) = if let Some(i) = VOICED.chars().position(|v| v == c) {
        let bases =
            "かきくけこさしすせそたちつてとはひふへほウカキクケコサシスセソタチツテトハヒフヘホ";
        (bases.chars().nth(i), '゛')
    } else if let Some(i) = SEMI.chars().position(|v| v == c) {
        ("はひふへほハヒフヘホ".chars().nth(i), '゜')
    } else {
        out.push(c);
        return;
    };
    out.extend(base);
    out.push(mark);
}

/// `0x461c60` as `0x40d900` reads it: katakana as hiragana; ヴ stays,
/// and ヮ, ヰ, ヱ, ヵ and ヶ read as a full-width space.
fn hiragana(c: char) -> char {
    match c {
        'ヮ' | 'ヰ' | 'ヱ' | 'ヵ' | 'ヶ' => '　',
        'ヴ' => c,
        'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

/// `0x40d900`: the same kana, katakana read as hiragana on both sides.
pub fn same_kana(a: char, b: char) -> bool {
    hiragana(a) == hiragana(b)
}

/// Whether `kana` starts `rest`.
fn fits(kana: &str, rest: &[char]) -> bool {
    let kana: Vec<char> = kana.chars().collect();
    kana.len() <= rest.len() && kana.iter().zip(rest).all(|(&a, &b)| same_kana(b, a))
}

/// `0x40fa30` with `0x461a04`: drops 、。・ (`、。・` at BABY and EASY and
/// in a round of kind 3, `・` at NORMAL); lessons keep everything.
pub fn strip(text: &str, level: i32, kind: i32, lesson: i32) -> String {
    let drop: &[char] = if lesson != 0 {
        &[]
    } else if level <= 1 || kind == 3 {
        &['、', '。', '・']
    } else if level == 2 {
        &['・']
    } else {
        &[]
    };
    text.chars().filter(|c| !drop.contains(c)).collect()
}

/// Whether Shift-JIS holds `c` in one byte (ASCII, half-width katakana).
fn single_byte(c: char) -> bool {
    (c as u32) < 0x80 || ('\u{ff61}'..='\u{ff9f}').contains(&c)
}

/// A part of the word (`0x93d790`, 0x88 bytes each): a character typed as
/// itself, or kanji typed as their reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Its characters in [`Word::reading`].
    pub reading: std::ops::Range<usize>,
    /// Its characters in [`Word::shown`].
    pub shown: std::ops::Range<usize>,
}

/// The word of a round, split for typing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// What the round shows.
    pub shown: Vec<char>,
    /// What is typed.
    pub reading: Vec<char>,
    pub segments: Vec<Segment>,
}

impl Word {
    /// The split of `0x40b8d0`: `<漢字:かな>` is one segment, any other
    /// double-byte character another; single-byte characters outside
    /// `<…>` (and inside, but for `:` and `>`) are dropped. A reading
    /// left empty makes no segment (its kanji are still shown).
    pub fn parse(text: &str) -> Word {
        let mut word = Word {
            shown: Vec::new(),
            reading: Vec::new(),
            segments: Vec::new(),
        };
        // Inside `<…>`, and past its `:`.
        let (mut inside, mut ruby) = (false, false);
        let (mut start, mut reading_start) = (0, 0);
        for c in text.chars() {
            if !single_byte(c) {
                if !inside {
                    let (r, s) = (word.reading.len(), word.shown.len());
                    word.shown.push(c);
                    word.reading.push(c);
                    word.segments.push(Segment {
                        reading: r..r + 1,
                        shown: s..s + 1,
                    });
                } else if ruby {
                    word.reading.push(c);
                } else {
                    word.shown.push(c);
                }
                continue;
            }
            match c {
                '<' => {
                    (inside, ruby) = (true, false);
                    start = word.shown.len();
                    reading_start = word.reading.len();
                }
                ':' => (inside, ruby) = (true, true),
                '>' => {
                    if inside && word.reading.len() > reading_start {
                        word.segments.push(Segment {
                            reading: reading_start..word.reading.len(),
                            shown: start..word.shown.len(),
                        });
                    }
                    (inside, ruby) = (false, false);
                }
                _ => {}
            }
        }
        word
    }

    /// The split of a word a translation gives, which has no markup but
    /// `<shown:かな>` (typed as its reading, as in [`Self::parse`]): every
    /// other character is its own segment, typed as the letters lesson
    /// types its key ([`letter`]: an accented letter as its base letter).
    /// Characters with no key are shown but not typed.
    pub fn parse_translated(text: &str) -> Word {
        let mut word = Word {
            shown: Vec::new(),
            reading: Vec::new(),
            segments: Vec::new(),
        };
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            let ruby = (c == '<')
                .then(|| rest[1..].split_once('>'))
                .flatten()
                .and_then(|(inner, after)| Some((inner.split_once(':')?, after)));
            if let Some(((shown, reading), after)) = ruby {
                let (r, s) = (word.reading.len(), word.shown.len());
                word.shown.extend(shown.chars());
                word.reading.extend(reading.chars());
                if !reading.is_empty() {
                    word.segments.push(Segment {
                        reading: r..word.reading.len(),
                        shown: s..word.shown.len(),
                    });
                }
                rest = after;
                continue;
            }
            let (r, s) = (word.reading.len(), word.shown.len());
            word.shown.push(c);
            if let Some(typed) = letter(c) {
                word.reading.push(typed);
                word.segments.push(Segment {
                    reading: r..r + 1,
                    shown: s..s + 1,
                });
            }
            rest = &rest[c.len_utf8()..];
        }
        word
    }
}

/// What the letters lesson types for character `c` of a translated word:
/// the entry of its key (`a` and `A` both give `Ａ`), an accented letter
/// as its base; a character a table types (kana, say) as itself.
pub fn letter(c: char) -> Option<char> {
    const ACCENTED: &str = "ÀÁÂÃÄÅàáâãäåÇçÈÉÊËèéêëÌÍÎÏìíîïÑñÒÓÔÕÖØòóôõöøÙÚÛÜùúûüÝýÿ";
    const BASE: &str = "AAAAAAaaaaaaCcEEEEeeeeIIIIiiiiNnOOOOOOooooooUUUUuuuuYyy";
    let base =
        (ACCENTED.chars().position(|a| a == c)).map_or(c, |i| BASE.chars().nth(i).unwrap_or(c));
    if !base.is_ascii() {
        let typed = (ROMAJI.iter().chain(&KANA).chain(&LETTERS)).any(|e| e.kana.starts_with(base));
        return typed.then_some(base);
    }
    let key = base.to_ascii_lowercase() as u8;
    (LETTERS.iter())
        .find(|e| e.keys == [key])
        .and_then(|e| e.kana.chars().next())
}

/// `base` with the letters lesson's entries after its own, for a
/// translated word: a reading's character picks its entries, so the two
/// tables never compete.
pub fn with_letters(base: &'static [Entry]) -> &'static [Entry] {
    static ROMAJI_LETTERS: LazyLock<Vec<Entry>> =
        LazyLock::new(|| [&ROMAJI[..], &LETTERS[..]].concat());
    static KANA_LETTERS: LazyLock<Vec<Entry>> =
        LazyLock::new(|| [&KANA[..], &LETTERS[..]].concat());
    if std::ptr::eq(base, &ROMAJI[..]) {
        &ROMAJI_LETTERS
    } else if std::ptr::eq(base, &KANA[..]) {
        &KANA_LETTERS
    } else {
        base
    }
}

/// The table of a round: by lesson (0 a match, 1 letters, 2 romaji, 3
/// kana) and input mode (0 romaji, 1 kana).
pub fn table(lesson: i32, mode: i32) -> &'static [Entry] {
    match lesson {
        0 if mode != 0 => &KANA,
        0 | 2 => &ROMAJI,
        1 => &LETTERS,
        3 => &KANA,
        // Any other lesson keeps the romaji table the round starts with.
        _ => &ROMAJI,
    }
}

/// The timer's step (`0x40b8d0`): a speed by level times `speed` (the
/// script's third value) over 16, in milliseconds. BABY uses 24 and,
/// unless the round is of kind 3, 500 for `speed`; EASY the word's guide
/// keys (at least 16); NORMAL 16; HARD and MANIA 12; a round of kind 3
/// always 16.
pub fn tick_ms(word: &TypingWord, guide_keys: u32) -> u64 {
    let mut speed = word.speed;
    let mut by_level = match word.level {
        0 => {
            if word.kind != 3 {
                speed = 500;
            }
            24
        }
        1 => guide_keys.max(16) as i32,
        2 => 16,
        3 | 4 => 12,
        _ => guide_keys.max(16) as i32,
    };
    if word.kind == 3 {
        by_level = 16;
    }
    u64::try_from(by_level.wrapping_mul(speed) / 16).unwrap_or(0)
}

/// A kana of the guide's plan: the entry that types it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Planned {
    /// [`N`].
    N,
    /// An entry of the round's table.
    Entry(usize),
}

/// What a key did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typed {
    /// No candidate takes it.
    Miss,
    /// Candidates are left that take it; the kana goes on.
    Hit,
    /// A kana is typed and more is left.
    Kana,
    /// The last kana is typed.
    Word,
}

/// The candidates of a kana and the keys that pick between them.
#[derive(Debug, Clone)]
pub struct Matcher {
    table: &'static [Entry],
    /// Whether the ん rule can apply (romaji input).
    romaji: bool,
    /// The preference list: table indices, best first.
    order: Vec<usize>,
    reading: Vec<char>,
    /// Characters of the reading typed.
    pos: usize,
    /// The kana's candidates (table indices) and whether each is live.
    candidates: Vec<(usize, bool)>,
    /// The ん rule holds for this kana.
    n_rule: bool,
    /// Keys typed for this kana.
    typed: usize,
    /// The guide's plan, where each of its kana starts in the reading,
    /// and the kana of it typed.
    plan: Vec<Planned>,
    starts: Vec<usize>,
    done: usize,
    /// Keys that matched, in the whole word.
    pub right: u32,
}

impl Matcher {
    /// A word to type with `table` (romaji input when `romaji`).
    pub fn new(table: &'static [Entry], romaji: bool, reading: Vec<char>) -> Self {
        let mut m = Matcher {
            table,
            romaji,
            order: (0..table.len()).collect(),
            reading,
            pos: 0,
            candidates: Vec::new(),
            n_rule: false,
            typed: 0,
            plan: Vec::new(),
            starts: Vec::new(),
            done: 0,
            right: 0,
        };
        m.replan(false);
        m.start_kana();
        m
    }

    pub fn entry(&self, planned: Planned) -> Entry {
        match planned {
            Planned::N => N,
            Planned::Entry(i) => self.table[i],
        }
    }

    /// The guide's plan, each kana with its entry, from the start.
    pub fn plan(&self) -> &[Planned] {
        &self.plan
    }

    /// Where each kana of the plan starts in the reading. A plan made
    /// again counts from the kana kept, not from characters skipped
    /// before them (as `0x40d9c0` does).
    pub fn starts(&self) -> &[usize] {
        &self.starts
    }

    /// Kana of the plan typed.
    pub fn done(&self) -> usize {
        self.done
    }

    /// Characters of the reading typed.
    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn finished(&self) -> bool {
        self.pos >= self.reading.len()
    }

    /// Keys of the whole guide.
    pub fn guide_keys(&self) -> u32 {
        (self.plan.iter())
            .map(|&p| self.entry(p).keys.len() as u32)
            .sum()
    }

    /// The next key of the first live candidate: the lessons' lit
    /// square.
    pub fn next_key(&self) -> Option<u8> {
        let &(i, _) = self.candidates.iter().find(|c| c.1)?;
        self.table[i].keys.get(self.typed).copied()
    }

    /// Auto mode's key: the next key of the first candidate.
    pub fn auto_key(&self) -> Option<u8> {
        let &(i, _) = self.candidates.first()?;
        self.table[i].keys.get(self.typed).copied()
    }

    /// `0x40d9c0`: plans the guide again from the kana typed, with the
    /// preference list (the first kana by [`N`] when `n` and it fits).
    fn replan(&mut self, n: bool) {
        self.plan.truncate(self.done);
        self.starts.truncate(self.done);
        let mut at: usize = (self.plan.iter())
            .map(|&p| self.entry(p).kana.chars().count())
            .sum();
        let mut first = n;
        while at < self.reading.len() {
            let rest = &self.reading[at..];
            let pick = if std::mem::take(&mut first) && fits(N.kana, rest) {
                Some(Planned::N)
            } else {
                (self.order.iter())
                    .find(|&&i| fits(self.table[i].kana, rest))
                    .map(|&i| Planned::Entry(i))
            };
            match pick {
                Some(p) => {
                    self.starts.push(at);
                    at += self.entry(p).kana.chars().count();
                    self.plan.push(p);
                }
                // Nothing types this character: it is skipped.
                None => at += 1,
            }
        }
    }

    /// The candidates of the kana at the reading position.
    fn start_kana(&mut self) {
        let rest = &self.reading[self.pos.min(self.reading.len())..];
        self.candidates = (self.order.iter())
            .filter(|&&i| fits(self.table[i].kana, rest))
            .map(|&i| (i, true))
            .collect();
        // Only the last candidate sets the rule (`0x40c4fc`).
        self.n_rule = self.candidates.last().is_some_and(|&(i, _)| {
            self.romaji
                && self.table[i].kana == "ん"
                && !matches!(self.reading.get(self.pos + 1), Some('な'..='の'))
        });
        self.typed = 0;
    }

    /// `0x40e400`: `i` to the front of the preference list.
    fn prefer(&mut self, i: usize) {
        if let Some(at) = self.order.iter().position(|&o| o == i) {
            self.order.remove(at);
            self.order.insert(0, i);
        }
    }

    /// One key (a character of [`key_char`]).
    pub fn key(&mut self, key: u8) -> Typed {
        /// How the scan of the candidates ended.
        enum Found {
            /// The candidate at this place typed its kana.
            Entry(usize),
            /// ん by "n"; the key counts again.
            N,
        }
        loop {
            let mut done = None;
            let mut live = self.candidates.clone();
            for (k, &(i, alive)) in self.candidates.iter().enumerate() {
                if !alive {
                    continue;
                }
                let keys = self.table[i].keys;
                if keys.get(self.typed) == Some(&key) {
                    if self.typed + 1 == keys.len() {
                        done = Some(Found::Entry(k));
                        break;
                    }
                } else {
                    live[k].1 = false;
                    if self.n_rule && self.typed > 0 {
                        done = Some(Found::N);
                        break;
                    }
                }
            }
            match done {
                Some(Found::Entry(k)) => {
                    self.right += 1;
                    let i = self.candidates[k].0;
                    self.prefer(i);
                    return self.kana_typed(Planned::Entry(i), false);
                }
                Some(Found::N) => {
                    // The key counts again for the next kana.
                    if self.kana_typed(Planned::N, true) == Typed::Word {
                        return Typed::Word;
                    }
                }
                None if live.iter().any(|c| c.1) => {
                    self.right += 1;
                    self.candidates = live;
                    self.typed += 1;
                    let alive: Vec<usize> = (self.candidates.iter().rev())
                        .filter(|c| c.1)
                        .map(|c| c.0)
                        .collect();
                    for i in alive {
                        self.prefer(i);
                    }
                    self.replan(false);
                    return Typed::Hit;
                }
                None => return Typed::Miss,
            }
        }
    }

    fn kana_typed(&mut self, by: Planned, n: bool) -> Typed {
        self.replan(n);
        self.done += 1;
        self.pos += self.entry(by).kana.chars().count();
        if self.finished() {
            return Typed::Word;
        }
        self.start_kana();
        Typed::Kana
    }
}

/// What a round leaves for the score sheets (`0x9a1d84`, 40 kept).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Milliseconds the round took.
    pub ms: u64,
    /// Misses by key code (`+ 0x100` with Shift).
    pub key_misses: Vec<u32>,
    pub misses: u32,
    /// Timer steps left (40 less those gone).
    pub steps_left: i32,
    /// Keys that matched.
    pub right: u32,
    /// Keys of the guide at the start.
    pub guide_keys: u32,
    pub answer: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The mode label blinks (step `n` of `2 × BLINKS`).
    Blink(u32),
    /// `battle.anim` shows this frame.
    Battle(u32),
    /// The opponent's first remark plays.
    Opening,
    Typing,
    /// `SE044` plays after a miss.
    Missed,
    Done,
}

/// `sys 90`'s round.
#[derive(Debug, Clone)]
pub struct TypingRound {
    word: TypingWord,
    pub text: Word,
    pub matcher: Matcher,
    phase: Phase,
    /// The next blink or battle frame, auto key or timer step.
    next_blink: Option<u64>,
    next_auto: Option<u64>,
    next_step: Option<u64>,
    tick_ms: u64,
    /// Timer steps gone.
    pub steps: u32,
    pub gauges: (i32, i32),
    /// Whether the MANIA gauge counts the misses.
    mania: bool,
    pub misses: u32,
    key_misses: Vec<u32>,
    guide_keys: u32,
    started: Option<u64>,
    answer: Option<i32>,
    record: Option<Record>,
    /// Auto mode (`sys 9d`).
    pub auto: bool,
    /// The lessons board's squares drawn, in order, one per place.
    squares: Vec<Square>,
    sound_on: bool,
    voice_on: bool,
    /// Whether the wait started this tick (the audio has not begun yet).
    fresh: bool,
    /// When the opening remark began: the timer counts from there
    /// (`0x40c33e`), so a remark longer than a step brings the first step
    /// as soon as it ends.
    timer_from: Option<u64>,
}

impl TypingRound {
    pub fn new(word: TypingWord) -> Self {
        let stripped = strip(&word.text, word.level, word.kind, word.lesson);
        let (text, table) = if word.translated {
            let table = with_letters(table(word.lesson, word.mode));
            (Word::parse_translated(&stripped), table)
        } else {
            (Word::parse(&stripped), table(word.lesson, word.mode))
        };
        let romaji = word.mode == 0;
        let matcher = Matcher::new(table, romaji, text.reading.clone());
        let guide_keys = matcher.guide_keys();
        let tick_ms = tick_ms(&word, guide_keys);
        let first = word.lesson == 0 && word.gauges == (0, 0);
        let phase = match (first, word.flipped) {
            (true, true) => Phase::Blink(0),
            (true, false) => Phase::Battle(0),
            (false, _) => Phase::Opening,
        };
        TypingRound {
            mania: word.level == 4 && word.lesson == 0 && word.kind != 3,
            gauges: word.gauges,
            word,
            text,
            matcher,
            phase,
            next_blink: None,
            next_auto: None,
            next_step: None,
            tick_ms,
            steps: 0,
            misses: 0,
            key_misses: vec![0; 0x200],
            guide_keys,
            started: None,
            answer: None,
            record: None,
            auto: false,
            squares: Vec::new(),
            sound_on: false,
            voice_on: false,
            fresh: true,
            timer_from: None,
        }
    }

    pub fn word(&self) -> &TypingWord {
        &self.word
    }

    /// A match (not a lesson): the timer, remarks and gauges.
    fn is_match(&self) -> bool {
        self.word.lesson == 0
    }

    /// The first word of a match: the window comes in and the mode label
    /// may blink.
    pub fn first(&self) -> bool {
        self.is_match() && self.word.gauges == (0, 0)
    }

    /// Whether the mode label shows (it blinks while the round starts).
    pub fn label_shown(&self) -> bool {
        !matches!(self.phase, Phase::Blink(n) if n % 2 == 0)
    }

    /// The frame of `battle.anim` shown, while it plays.
    pub fn battle_frame(&self) -> Option<u32> {
        match self.phase {
            Phase::Battle(n) => Some(n),
            _ => None,
        }
    }

    /// A match (not a lesson).
    pub fn is_a_match(&self) -> bool {
        self.is_match()
    }

    /// The lessons board's squares lit or put back, in the order to draw
    /// them.
    pub fn squares(&self) -> &[Square] {
        &self.squares
    }

    /// `DrawMapSquare` for key character `key`.
    fn light(&mut self, key: u8, lit: bool) {
        let (at, has) = square(key);
        let square = Square {
            at,
            lit: lit && has,
        };
        self.squares.retain(|s| s.at != at);
        self.squares.push(square);
    }

    /// The segment that holds character `at` of the reading.
    fn segment_at(&self, at: usize) -> Option<usize> {
        (self.text.segments.iter()).position(|s| s.reading.contains(&at))
    }

    /// `0x40d9c0` (and `0x40d6d0`): the plan's kana gathered until they
    /// read the same as the segments from the first one's on; a group
    /// lies over the glyphs from the last group's end to its last
    /// segment's end. Kana that never read the same make no group.
    pub fn groups(&self) -> Vec<Group> {
        let m = &self.matcher;
        let segments = &self.text.segments;
        let mut groups = Vec::new();
        let (mut kana, mut read) = (Vec::<char>::new(), Vec::<char>::new());
        let mut last: Option<usize> = None;
        let (mut from_kana, mut from_glyph) = (0, 0);
        for (k, (&planned, &start)) in m.plan().iter().zip(m.starts()).enumerate() {
            kana.extend(m.entry(planned).kana.chars());
            if let Some(s) = self.segment_at(start).filter(|&s| last != Some(s)) {
                let mut j = s;
                read.extend(&self.text.reading[segments[j].reading.clone()]);
                while read.len() < kana.len() && j + 1 < segments.len() {
                    j += 1;
                    read.extend(&self.text.reading[segments[j].reading.clone()]);
                }
                last = Some(j);
            }
            let same =
                kana.len() <= read.len() && kana.iter().zip(&read).all(|(&a, &b)| same_kana(a, b));
            if !same || kana.len() != read.len() {
                continue;
            }
            let Some(s) = last else { continue };
            let end = segments[s].shown.end.max(from_glyph);
            groups.push(Group {
                kana: from_kana..k + 1,
                glyphs: from_glyph..end,
            });
            (from_kana, from_glyph) = (k + 1, end);
            kana.clear();
            read.clear();
        }
        groups
    }

    /// Glyphs of the word drawn red (`0x34`, `0x40d6d0`): those of the
    /// groups whose kana are all typed.
    pub fn red_glyphs(&self, groups: &[Group]) -> usize {
        (groups.iter())
            .filter(|g| g.kana.end <= self.matcher.done())
            .map(|g| g.glyphs.end)
            .max()
            .unwrap_or(0)
    }

    /// The guide's text over `group`: the keys as full-width characters
    /// (`0x40e010`), or with kana input the kana with ゛ and ゜ apart
    /// (`0x40e450`); and how many bytes its keys take.
    pub fn guide_text(&self, group: &Group) -> (String, usize) {
        let m = &self.matcher;
        let entries = m.plan()[group.kana.clone()].iter().map(|&p| m.entry(p));
        let kana_input = matches!((self.word.lesson, self.word.mode), (0, 1) | (3, _));
        let mut text = String::new();
        let mut bytes = 0;
        for e in entries {
            bytes += e.keys.len();
            if kana_input {
                e.kana.chars().for_each(|c| split_voiced(c, &mut text));
            } else {
                text.extend(e.keys.iter().filter_map(|&k| wide(k)));
            }
        }
        (text, bytes)
    }

    /// The timer's step.
    pub fn tick_ms(&self) -> u64 {
        self.tick_ms
    }

    pub fn answer(&self) -> Option<i32> {
        self.answer
    }

    /// The round's record, once it is over.
    pub fn record(&self) -> Option<&Record> {
        self.record.as_ref()
    }

    pub fn typing(&self) -> bool {
        matches!(self.phase, Phase::Typing | Phase::Missed)
    }

    /// The sound and voice channels play.
    pub fn hear(&mut self, sound: bool, voice: bool) {
        self.sound_on = sound;
        self.voice_on = voice;
    }

    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        let fresh = std::mem::replace(&mut self.fresh, false);
        match self.phase {
            // Five times: the label hidden for 34 ms, then shown.
            Phase::Blink(n) => {
                let Some(next) = self.next_blink else {
                    self.next_blink = Some(now + BLINK_MS);
                    return vec![Cue::Redraw];
                };
                if now < next {
                    return Vec::new();
                }
                self.next_blink = Some(now + BLINK_MS);
                if n + 1 == 2 * BLINKS {
                    self.phase = Phase::Battle(0);
                    self.next_blink = None;
                    return self.tick(now);
                }
                self.phase = Phase::Blink(n + 1);
                vec![Cue::Redraw]
            }
            Phase::Battle(n) => {
                let Some(next) = self.next_blink else {
                    self.next_blink = Some(now + BATTLE_MS);
                    return vec![Cue::Music(BATTLE_MUSIC), Cue::Redraw];
                };
                if now < next {
                    return Vec::new();
                }
                self.next_blink = Some(now + BATTLE_MS);
                if n + 1 == BATTLE_FRAMES {
                    self.phase = Phase::Opening;
                    self.fresh = true;
                    // The last frame is empty: the screen is as before.
                    return vec![Cue::Redraw];
                }
                self.phase = Phase::Battle(n + 1);
                vec![Cue::Redraw]
            }
            Phase::Opening if fresh && self.is_match() => {
                self.timer_from = Some(now);
                vec![Cue::Voice(REMARK_START)]
            }
            Phase::Opening if !self.is_match() || !self.voice_on => self.begin(now),
            Phase::Typing => self.step(now),
            Phase::Missed if !fresh && !self.sound_on => {
                self.phase = Phase::Typing;
                self.step(now)
            }
            _ => Vec::new(),
        }
    }

    fn begin(&mut self, now: u64) -> Vec<Cue> {
        self.phase = Phase::Typing;
        self.started = Some(now);
        self.next_step = Some(self.timer_from.unwrap_or(now) + self.tick_ms);
        self.next_auto = Some(now + AUTO_MS);
        // A lesson lights the first key once (`0x40c54f`).
        if !self.is_match()
            && let Some(key) = self.matcher.auto_key()
        {
            self.light(key, true);
        }
        if self.matcher.finished() {
            return self.finish(now, TYPED);
        }
        vec![Cue::Redraw]
    }

    /// Auto mode's key and the timer.
    fn step(&mut self, now: u64) -> Vec<Cue> {
        let mut cues = Vec::new();
        if self.auto && self.next_auto.is_some_and(|t| now >= t) {
            self.next_auto = Some(now + AUTO_MS);
            if let Some(key) = self.matcher.auto_key() {
                cues.extend(self.typed(now, key, None));
                if self.phase == Phase::Done {
                    return cues;
                }
            }
        }
        if !self.is_match() || self.next_step.is_some_and(|t| now < t) {
            return cues;
        }
        self.next_step = Some(now + self.tick_ms);
        if self.steps == STEPS {
            cues.push(Cue::Voice(REMARK_TIME_UP));
            cues.extend(self.finish(now, LOST));
            return cues;
        }
        if self.steps == HALF_STEP {
            cues.push(Cue::Voice(REMARK_HALF));
        } else if self.steps == HURRY_STEP {
            cues.push(Cue::Sound(SOUND_HURRY));
        }
        self.steps += 1;
        cues.push(Cue::Redraw);
        cues
    }

    /// A key code from the key queue (virtual key, `+ SHIFT`; the buttons
    /// and the wheel as [`LEFT_BUTTON`] and the rest).
    pub fn key(&mut self, now: u64, code: u16) -> Vec<Cue> {
        match self.phase {
            Phase::Blink(_) | Phase::Battle(_) | Phase::Done => return Vec::new(),
            // A key cuts the waits and counts.
            Phase::Opening => {
                let mut cues = self.begin(now);
                if self.phase == Phase::Done {
                    return cues;
                }
                cues.extend(self.key(now, code));
                return cues;
            }
            Phase::Missed => self.phase = Phase::Typing,
            Phase::Typing => {}
        }
        if code & 0xff == ESCAPE {
            return self.finish(now, GAVE_UP);
        }
        self.typed(now, key_char(code), Some(code))
    }

    fn typed(&mut self, now: u64, key: u8, code: Option<u16>) -> Vec<Cue> {
        match self.matcher.key(key) {
            Typed::Word => self.finish(now, TYPED),
            Typed::Hit => {
                // The key's square goes out and the first candidate's
                // next lights; a kana typed changes neither.
                if !self.is_match() {
                    self.light(key, false);
                    if let Some(next) = self.matcher.next_key() {
                        self.light(next, true);
                    }
                }
                vec![Cue::Redraw]
            }
            Typed::Kana => vec![Cue::Redraw],
            Typed::Miss => {
                let mut cues = vec![Cue::Sound(SOUND_MISS)];
                if self.mania {
                    self.gauges.0 += 1;
                    cues.push(Cue::Redraw);
                    if self.gauges.0 >= MANIA_LIMIT {
                        cues.extend(self.finish(now, LOST));
                        return cues;
                    }
                }
                self.misses += 1;
                if let Some(code) = code {
                    let n = &mut self.key_misses[usize::from(code) & 0x1ff];
                    *n = n.saturating_add(1);
                }
                self.phase = Phase::Missed;
                self.fresh = true;
                cues
            }
        }
    }

    /// The window was closed: the round is lost.
    pub fn close(&mut self, now: u64) -> Vec<Cue> {
        self.finish(now, LOST)
    }

    fn finish(&mut self, now: u64, answer: i32) -> Vec<Cue> {
        self.phase = Phase::Done;
        self.answer = Some(answer);
        self.record = Some(Record {
            ms: now.saturating_sub(self.started.unwrap_or(now)),
            key_misses: self.key_misses.clone(),
            misses: self.misses,
            steps_left: STEPS as i32 - self.steps as i32,
            right: self.matcher.right,
            guide_keys: self.guide_keys,
            answer,
        });
        vec![Cue::Redraw, Cue::Answer(answer)]
    }
}

/// The gag after a word of opponent 0x21 is lost (`TypingRound`
/// `0x40b0a0`): on a black screen `stmy07` falls from 576 pixels up, or
/// `stmy06` crosses from 600 pixels left, 32 pixels every 40 ms until it
/// is off the screen; then the screen is as before. Input does not cut
/// it. Which one is the game's random number (even: falls).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gag {
    /// `stmy07` falls; else `stmy06` crosses.
    pub falls: bool,
    /// How far it is moved (down or right).
    pub offset: i32,
    next: Option<u64>,
}

const GAG_STEP: i32 = 32;
const GAG_MS: u64 = 40;

impl Gag {
    pub fn new(falls: bool) -> Self {
        Gag {
            falls,
            offset: if falls { -576 } else { -600 },
            next: None,
        }
    }

    /// Whether it is over.
    pub fn done(&self) -> bool {
        self.offset >= if self.falls { 600 } else { 800 }
    }

    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        let Some(next) = self.next else {
            self.next = Some(now + GAG_MS);
            return vec![Cue::Redraw];
        };
        if now < next || self.done() {
            return Vec::new();
        }
        self.next = Some(now + GAG_MS);
        self.offset += GAG_STEP;
        vec![Cue::Redraw]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str) -> TypingWord {
        TypingWord {
            text: text.into(),
            translated: false,
            voice: String::new(),
            kind: 0,
            category: 3,
            speed: 100,
            gauges: (1, 1),
            lesson: 0,
            mode: 0,
            flipped: false,
            level: 2,
            voiced: true,
        }
    }

    fn romaji(reading: &str) -> Matcher {
        Matcher::new(&ROMAJI, true, reading.chars().collect())
    }

    fn type_all(m: &mut Matcher, keys: &str) -> Vec<Typed> {
        keys.bytes().map(|k| m.key(k)).collect()
    }

    fn kana(m: &Matcher) -> Vec<&'static str> {
        m.plan().iter().map(|&p| m.entry(p).kana).collect()
    }

    fn guide(m: &Matcher) -> String {
        (m.plan().iter())
            .map(|&p| String::from_utf8_lossy(m.entry(p).keys).into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn tables_hold_the_program_entries() {
        assert_eq!((ROMAJI.len(), LETTERS.len(), KANA.len()), (589, 69, 88));
        assert_eq!(
            ROMAJI[43],
            Entry {
                keys: b"a",
                kana: "あ"
            }
        );
        assert_eq!(
            KANA[48],
            Entry {
                keys: b"\xdb",
                kana: "ろ"
            }
        );
        assert_eq!(
            KANA[58],
            Entry {
                keys: b"\xa6",
                kana: "を"
            }
        );
        assert_eq!(
            KANA[62],
            Entry {
                keys: b"t@",
                kana: "が"
            }
        );
        assert_eq!(
            LETTERS[68],
            Entry {
                keys: b"z",
                kana: "Ｚ"
            }
        );
        assert_eq!(table(0, 0).len(), 589);
        assert_eq!(table(0, 1).len(), 88);
        assert_eq!(table(1, 1).len(), 69);
        assert_eq!(table(3, 0).len(), 88);
    }

    #[test]
    fn keys_go_through_the_jis_table() {
        let vk = |usage| vk_of_usage(usage).unwrap();
        assert_eq!(key_char(vk(0x04)), b'a');
        assert_eq!(key_char(vk(0x04) | SHIFT), b'A');
        assert_eq!(key_char(vk(0x27)), b'0');
        assert_eq!(key_char(vk(0x27) | SHIFT), 0xa6);
        assert_eq!(key_char(vk(0x1f) | SHIFT), b'"');
        assert_eq!(key_char(vk(0x2f)), b'@');
        assert_eq!(key_char(vk(0x2f) | SHIFT), b'~');
        assert_eq!(key_char(vk(0x2e) | SHIFT), b'`');
        assert_eq!(key_char(vk(0x2d) | SHIFT), b'=');
        assert_eq!(key_char(vk(0x34) | SHIFT), b'*');
        assert_eq!(key_char(vk(0x87)), 0xdb);
        assert_eq!(key_char(vk(0x87) | SHIFT), b'_');
        assert_eq!(key_char(vk(0x89)), b'\\');
        assert_eq!(key_char(vk(0x55)), b'*');
        assert_eq!(key_char(vk(0x2c)), 0, "Space types nothing");
        assert_eq!(key_char(LEFT_BUTTON), 0);
        assert_eq!(key_char(WHEEL_DOWN), 0);
        assert_eq!(vk_of_usage(0xe1), None, "Shift is not queued");
        assert_eq!(vk_of_usage(0x39), None, "nor Caps Lock");
    }

    /// A translated word is typed letter by letter, its ruby in romaji,
    /// with the romaji table and the letters lesson's together.
    #[test]
    fn a_translated_word_types_its_letters() {
        let w = Word::parse_translated("Sí, <星:ほし>");
        let mut m = Matcher::new(with_letters(&ROMAJI), true, w.reading);
        assert_eq!(guide(&m), "s i ,   ho si");
        use Typed::{Hit, Kana, Word as Done};
        assert_eq!(
            type_all(&mut m, "si, hosi"),
            [Kana, Kana, Kana, Kana, Hit, Kana, Hit, Done]
        );
        let mut m = Matcher::new(with_letters(&ROMAJI), true, vec!['Ａ']);
        assert_eq!(m.key(b'b'), Typed::Miss);
        assert_eq!(m.key(b'a'), Done);
    }

    #[test]
    fn text_splits_into_segments() {
        let w = Word::parse("<漢字:かんじ>のテストA");
        assert_eq!(w.shown.iter().collect::<String>(), "漢字のテスト");
        assert_eq!(w.reading.iter().collect::<String>(), "かんじのテスト");
        let segments: Vec<_> = w
            .segments
            .iter()
            .map(|s| (s.reading.clone(), s.shown.clone()))
            .collect();
        assert_eq!(
            segments,
            [
                (0..3, 0..2),
                (3..4, 2..3),
                (4..5, 3..4),
                (5..6, 4..5),
                (6..7, 5..6)
            ]
        );
        let w = Word::parse_translated("¡Sí, <星:ほし>!");
        assert_eq!(w.shown.iter().collect::<String>(), "¡Sí, 星!");
        assert_eq!(w.reading.iter().collect::<String>(), "ＳＩ、　ほし！");
        assert_eq!(w.segments.len(), 6, "¡ is shown, not typed");
        assert_eq!(letter('ñ'), Some('Ｎ'));
        assert_eq!(letter('あ'), Some('あ'));
        assert_eq!(with_letters(table(0, 0)).len(), 589 + 69);
        assert_eq!(with_letters(table(1, 0)).len(), 69);
        assert_eq!(strip("あ、い。う・え", 0, 0, 0), "あいうえ");
        assert_eq!(strip("あ、い。う・え", 2, 0, 0), "あ、い。うえ");
        assert_eq!(strip("あ、い。う・え", 3, 3, 0), "あいうえ");
        assert_eq!(strip("あ、い。う・え", 4, 0, 0), "あ、い。う・え");
        assert_eq!(strip("あ、い", 0, 0, 1), "あ、い");
    }

    #[test]
    fn katakana_reads_as_hiragana() {
        assert!(same_kana('カ', 'か'));
        assert!(same_kana('ヴ', 'ヴ'));
        assert!(same_kana('ヵ', '　'));
        assert!(!same_kana('ヴ', 'う'));
        let mut m = romaji("テスト");
        assert_eq!(
            type_all(&mut m, "tesut"),
            [Typed::Hit, Typed::Kana, Typed::Hit, Typed::Kana, Typed::Hit]
        );
        assert_eq!(m.key(b'o'), Typed::Word);
    }

    #[test]
    fn any_spelling_of_a_kana_is_taken() {
        let mut m = romaji("しゃし");
        assert_eq!(guide(&m), "sya si");
        assert_eq!(type_all(&mut m, "sh"), [Typed::Hit, Typed::Hit]);
        // The live candidates moved first: the guide follows them.
        assert_eq!(guide(&m), "sha shi");
        assert_eq!(m.key(b'a'), Typed::Kana);
        assert_eq!(type_all(&mut m, "sh"), [Typed::Hit, Typed::Hit]);
        assert_eq!(m.key(b'i'), Typed::Word);
        assert_eq!(m.right, 6);
    }

    #[test]
    fn misses_keep_the_candidates() {
        let mut m = romaji("か");
        assert_eq!(m.key(b'x'), Typed::Miss);
        assert_eq!(m.key(b'k'), Typed::Hit);
        assert_eq!(m.key(b'i'), Typed::Miss);
        assert_eq!(m.key(b'a'), Typed::Word);
        assert_eq!(m.right, 2);
    }

    #[test]
    fn n_types_n_before_other_kana() {
        // "n" then a key no ん spelling takes: ん, and the key goes on.
        let mut m = romaji("かんじ");
        assert_eq!(guide(&m), "ka nn zi");
        assert_eq!(
            type_all(&mut m, "kanj"),
            [Typed::Hit, Typed::Kana, Typed::Hit, Typed::Hit]
        );
        assert_eq!(kana(&m), ["か", "ん", "じ"]);
        assert_eq!(guide(&m), "ka n ji");
        assert_eq!(m.key(b'i'), Typed::Word);
        // Before な–の the rule is off: "n" then "o" is a miss.
        let mut m = romaji("んの");
        assert_eq!(type_all(&mut m, "no"), [Typed::Hit, Typed::Miss]);
        assert_eq!(
            type_all(&mut m, "nno"),
            [Typed::Kana, Typed::Hit, Typed::Word]
        );
        // At the end ん needs two keys.
        let mut m = romaji("ん");
        assert_eq!(type_all(&mut m, "nn"), [Typed::Hit, Typed::Word]);
    }

    #[test]
    fn the_n_rule_stops_at_the_first_mismatch() {
        // "n'" would type ん, but "nn" comes first and drops on "'".
        let mut m = romaji("んや");
        assert_eq!(type_all(&mut m, "n'"), [Typed::Hit, Typed::Miss]);
        assert_eq!(m.position(), 1, "ん was typed by n");
    }

    #[test]
    fn small_tsu_doubles_the_consonant() {
        let mut m = romaji("きって");
        assert_eq!(guide(&m), "ki tte");
        assert_eq!(
            type_all(&mut m, "kitte"),
            [Typed::Hit, Typed::Kana, Typed::Hit, Typed::Hit, Typed::Word]
        );
        let mut m = romaji("きって");
        assert_eq!(
            type_all(&mut m, "kiltute"),
            [
                Typed::Hit,
                Typed::Kana,
                Typed::Hit,
                Typed::Hit,
                Typed::Kana,
                Typed::Hit,
                Typed::Word
            ]
        );
    }

    #[test]
    fn kana_input_takes_the_voiced_marks() {
        let mut m = Matcher::new(&KANA, false, "がろを".chars().collect());
        assert_eq!(m.key(b't'), Typed::Hit);
        assert_eq!(m.key(b'@'), Typed::Kana);
        assert_eq!(m.key(0xdb), Typed::Kana);
        assert_eq!(m.key(0xa6), Typed::Word);
    }

    #[test]
    fn untypable_characters_are_skipped_by_the_guide() {
        let m = romaji("漢あ");
        assert_eq!(kana(&m), ["あ"]);
        let mut m = romaji("漢");
        assert_eq!(m.key(b'a'), Typed::Miss);
    }

    #[test]
    fn auto_mode_types_the_first_candidate() {
        let mut m = romaji("ちゃん");
        let mut keys = Vec::new();
        while !m.finished() {
            let k = m.auto_key().unwrap();
            keys.push(k);
            m.key(k);
        }
        assert_eq!(String::from_utf8(keys).unwrap(), "cyann");
    }

    #[test]
    fn the_timer_goes_by_level() {
        let mut w = word("あ");
        assert_eq!(tick_ms(&w, 10), 100);
        w.level = 0;
        assert_eq!(tick_ms(&w, 10), 750);
        w.level = 1;
        assert_eq!(tick_ms(&w, 10), 100);
        assert_eq!(tick_ms(&w, 32), 200);
        w.level = 3;
        assert_eq!(tick_ms(&w, 10), 75);
        w.level = 0;
        w.kind = 3;
        assert_eq!(tick_ms(&w, 10), 100);
    }

    /// Ticks until the round answers, or `limit`.
    fn run(r: &mut TypingRound, from: u64, limit: u64) -> (u64, Vec<Cue>) {
        let mut cues = Vec::new();
        for now in from..limit {
            r.hear(false, false);
            cues.extend(r.tick(now));
            if r.answer().is_some() {
                return (now, cues);
            }
        }
        (limit, cues)
    }

    #[test]
    fn a_round_types_its_word() {
        let mut r = TypingRound::new(word("<漢:か>"));
        assert_eq!(r.tick(0), [Cue::Voice(REMARK_START)]);
        r.hear(false, true);
        assert!(r.tick(1).is_empty(), "waits for the remark");
        r.hear(false, false);
        r.tick(2);
        assert!(r.typing());
        assert_eq!(r.key(10, 0x4b), [Cue::Redraw]);
        assert_eq!(r.key(20, 0x41), [Cue::Redraw, Cue::Answer(TYPED)]);
        let record = r.record().unwrap();
        assert_eq!(
            (
                record.ms,
                record.right,
                record.guide_keys,
                record.steps_left
            ),
            (18, 2, 2, 40)
        );
    }

    #[test]
    fn the_time_runs_out() {
        let mut r = TypingRound::new(word("あ"));
        let (end, cues) = run(&mut r, 0, 10_000);
        // 40 steps of 100 ms from the remark, then one more.
        assert_eq!(end, 41 * 100);
        assert_eq!(r.answer(), Some(LOST));
        assert!(cues.contains(&Cue::Voice(REMARK_HALF)));
        assert!(cues.contains(&Cue::Sound(SOUND_HURRY)));
        assert!(cues.contains(&Cue::Voice(REMARK_TIME_UP)));
        assert_eq!(r.record().unwrap().steps_left, 0);
    }

    #[test]
    fn the_timer_counts_from_the_opening_remark() {
        let mut r = TypingRound::new(word("あ"));
        assert_eq!(r.tick(0), [Cue::Voice(REMARK_START)]);
        r.hear(false, true);
        assert!(r.tick(250).is_empty(), "waits for the remark");
        r.hear(false, false);
        r.tick(250);
        assert!(r.typing());
        // Steps of 100 ms counted from 0: the first comes at once.
        assert_eq!(r.tick(251), [Cue::Redraw]);
        assert_eq!(r.steps, 1);
        assert!(r.tick(350).is_empty());
        assert_eq!(r.tick(351), [Cue::Redraw]);
    }

    #[test]
    fn misses_are_counted_by_key() {
        let mut r = TypingRound::new(word("あ"));
        r.tick(0);
        r.tick(1);
        assert_eq!(r.key(5, 0x4b | SHIFT), [Cue::Sound(SOUND_MISS)]);
        r.hear(true, false);
        assert!(r.tick(6).is_empty());
        assert_eq!(r.key(7, LEFT_BUTTON), [Cue::Sound(SOUND_MISS)]);
        r.key(8, 0x41);
        let record = r.record().unwrap();
        assert_eq!(record.misses, 2);
        assert_eq!(record.key_misses[0x14b], 1);
        assert_eq!(record.key_misses[1], 1);
    }

    #[test]
    fn escape_gives_up() {
        let mut r = TypingRound::new(word("あ"));
        r.tick(0);
        // Escape cuts the opening remark and gives up.
        assert!(r.key(1, ESCAPE | SHIFT).contains(&Cue::Answer(GAVE_UP)));
    }

    #[test]
    fn mania_loses_at_fifty_misses() {
        let mut w = word("あ");
        w.level = 4;
        w.gauges = (48, 3);
        let mut r = TypingRound::new(w);
        r.tick(0);
        r.tick(1);
        r.key(2, 0x42);
        assert_eq!(r.gauges, (49, 3));
        let cues = r.key(3, 0x42);
        assert_eq!(r.gauges.0, 50);
        assert!(cues.contains(&Cue::Answer(LOST)));
    }

    #[test]
    fn a_flipped_first_word_blinks_its_label() {
        let mut w = word("あ");
        w.gauges = (0, 0);
        w.flipped = true;
        let mut r = TypingRound::new(w);
        assert!(r.first());
        assert!(!r.label_shown());
        let mut shown = Vec::new();
        let mut music = None;
        for now in 0..20 * BLINK_MS {
            let cues = r.tick(now);
            if cues.contains(&Cue::Music(BATTLE_MUSIC)) {
                music = Some(now);
                break;
            }
            if cues == [Cue::Redraw] {
                shown.push(r.label_shown());
            }
        }
        assert_eq!(shown, [false, true].repeat(5));
        // The music and the first battle frame right after the blinks.
        assert_eq!(music, Some(10 * BLINK_MS));
        assert_eq!(r.battle_frame(), Some(0));
    }

    #[test]
    fn a_first_word_shows_the_battle_before_the_remark() {
        let mut w = word("あ");
        w.gauges = (0, 0);
        let mut r = TypingRound::new(w);
        assert!(r.label_shown());
        assert_eq!(r.tick(0), [Cue::Music(BATTLE_MUSIC), Cue::Redraw]);
        let mut frames = vec![r.battle_frame()];
        let mut opening = None;
        for now in 1..10_000 {
            // Keys are dropped while it plays.
            if r.battle_frame().is_some() {
                assert!(r.key(now, 0x41).is_empty());
            }
            let cues = r.tick(now);
            if cues == [Cue::Voice(REMARK_START)] {
                opening = Some(now);
                break;
            }
            if cues == [Cue::Redraw] {
                frames.push(r.battle_frame());
            }
        }
        let shown: Vec<u32> = frames.iter().flatten().copied().collect();
        assert_eq!(shown, (0..BATTLE_FRAMES).collect::<Vec<_>>());
        assert_eq!(opening, Some(BATTLE_FRAMES as u64 * BATTLE_MS + 1));
        // Later words go straight to the remark.
        let mut r = TypingRound::new(word("あ"));
        assert_eq!(r.tick(0), [Cue::Voice(REMARK_START)]);
    }

    #[test]
    fn lessons_have_no_timer_or_remarks() {
        let mut w = word("あ");
        w.lesson = 2;
        let mut r = TypingRound::new(w);
        let (_, cues) = run(&mut r, 0, 10_000);
        assert!(cues.iter().all(|c| *c == Cue::Redraw), "{cues:?}");
        assert_eq!(r.answer(), None);
        assert_eq!(r.matcher.next_key(), Some(b'a'));
    }

    #[test]
    fn auto_mode_plays_the_round() {
        let mut r = TypingRound::new(word("<漢字:かんじ>"));
        r.auto = true;
        let (end, _) = run(&mut r, 0, 10_000);
        assert_eq!(r.answer(), Some(TYPED));
        // Six keys (ka nn zi), one every 200 ms from the start at 1.
        assert_eq!(end, 1 + 6 * 200);
    }

    #[test]
    fn lessons_light_the_next_key() {
        let mut w = word("かさ");
        w.lesson = 2;
        let mut r = TypingRound::new(w);
        r.tick(0);
        let lit = |r: &TypingRound| -> Vec<((i32, i32), bool)> {
            r.squares().iter().map(|s| (s.at, s.lit)).collect()
        };
        // k is square 0x21, a 0x1a, s 0x1b.
        let (k, a, s) = (SQUARE_AT[0x20], SQUARE_AT[0x19], SQUARE_AT[0x1a]);
        assert_eq!(lit(&r), [(k, true)]);
        r.key(1, 0x4b);
        assert_eq!(lit(&r), [(k, false), (a, true)]);
        // A kana typed changes nothing: a stays lit, s is not lit yet.
        r.key(2, 0x41);
        assert_eq!(lit(&r), [(k, false), (a, true)]);
        r.key(3, 0x53);
        assert_eq!(lit(&r), [(k, false), (s, false), (a, true)]);
        // A key without a square puts the board back at (0, 0).
        assert_eq!(square(b' '), ((0, 0), false));
        assert_eq!(square(b'0'), (SQUARE_AT[9], true));
    }

    #[test]
    fn the_guide_groups_kana_over_whole_segments() {
        let r = TypingRound::new(word("<漢字:かんじ>のテスト"));
        let groups = r.groups();
        let spans: Vec<_> = (groups.iter())
            .map(|g| (g.kana.clone(), g.glyphs.clone()))
            .collect();
        assert_eq!(
            spans,
            [
                (0..3, 0..2),
                (3..4, 2..3),
                (4..5, 3..4),
                (5..6, 4..5),
                (6..7, 5..6)
            ]
        );
        assert_eq!(r.guide_text(&groups[0]), ("ｋａｎｎｚｉ".into(), 6));
        assert_eq!(r.red_glyphs(&groups), 0);
        // A kana across two segments joins them.
        let r = TypingRound::new(word("<切:き>って"));
        let spans: Vec<_> = (r.groups().iter())
            .map(|g| (g.kana.clone(), g.glyphs.clone()))
            .collect();
        assert_eq!(spans, [(0..1, 0..1), (1..2, 1..3)]);
    }

    #[test]
    fn typed_segments_turn_red() {
        let mut r = TypingRound::new(word("<漢字:かんじ>の"));
        r.tick(0);
        r.tick(1);
        for (i, k) in [0x4b, 0x41, 0x4e, 0x4e, 0x4a].into_iter().enumerate() {
            r.key(2 + i as u64, k);
        }
        // かん typed, じ not: the kanji stay white.
        assert_eq!(r.red_glyphs(&r.groups()), 0);
        r.key(10, 0x49);
        assert_eq!(r.red_glyphs(&r.groups()), 2);
        assert_eq!(r.matcher.right, 6);
    }

    #[test]
    fn kana_input_shows_kana_with_their_marks() {
        let mut w = word("がぱ");
        w.mode = 1;
        let r = TypingRound::new(w);
        let groups = r.groups();
        let text: Vec<_> = groups.iter().map(|g| r.guide_text(g)).collect();
        assert_eq!(text, [("か゛".into(), 2), ("は゜".into(), 2)]);
        assert_eq!(wide(b'-'), Some('－'));
        assert_eq!(wide(b'@'), Some('＠'));
        assert_eq!(wide(b'='), Some('＝'));
        assert_eq!(wide(b'Z'), Some('Ｚ'));
        assert!(
            ROMAJI
                .iter()
                .chain(&LETTERS)
                .all(|e| e.keys.iter().all(|&k| wide(k).is_some()))
        );
    }

    #[test]
    fn the_gag_moves_off_the_screen() {
        for (falls, frames) in [(true, 37), (false, 44)] {
            let mut g = Gag::new(falls);
            let mut shown = 0;
            let mut now = 0;
            while !g.done() {
                if g.tick(now) == [Cue::Redraw] && !g.done() {
                    shown += 1;
                }
                now += 1;
            }
            assert_eq!(shown, frames);
            assert_eq!(now, frames as u64 * GAG_MS + 1);
        }
    }
}
