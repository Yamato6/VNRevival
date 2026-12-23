//! ぷれじゃ〜ボックス on the script machine.
//!
//! [`Game`] boots like `pleasure.exe` (`RegisterSysFunctions`,
//! `0x430260`): it loads `sub.obj` and `pbox.obj` for their shared
//! functions, then runs `start.obj`. The bytecode runs on `vnr-adv2`'s
//! [`Machine`]; [`Engine`] is the engine side, with the build's own table
//! of 125 functions.
//!
//! Each handler of `pleasure.exe` picks its arguments by kind (number,
//! variable, text), not by position; [`Args`] does the same. Wherever the
//! original stops for the player or for time, the engine stops with a
//! [`Request`]; the caller answers it with [`Game::answer`] (the screens
//! and choices) or simply resumes.
//!
//! | `sys` | Handler | Here |
//! |---|---|---|
//! | `01`, `e8`, `ea`, `ec`–`ef`, `b4`–`b6` | `0x431d40` … `0x431dd0`: `ShowMessage` in window style 0–9 | [`Request::Message`] with the logged text and its voice |
//! | `0a` | `0x431de0` | the logged text is dropped and the speaker number becomes 1 (no name); a `05` always comes before the next message |
//! | `07`, `09` | `0x432530`, `0x432430` | [`Request::Choice`] (style 0, 1); 1-based answer into the variable |
//! | `10` | `0x432e50` | continue in another script |
//! | `11` | `0x430a90` | clear the game variables (ids below `0x4000`); save mode 0 |
//! | `1a` | `0x430ae0` | [`Request::Quit`] |
//! | `17` | `0x430a60` | [`Request::Names`] (the hero's name dialog) |
//! | `e1` | `0x4318f0` | [`Request::LoadScreen`] (posts command `0xbba`) |
//! | `f4` | `0x431300` | [`Request::DisplaySettings`] |
//! | `35` | `0x4342d0` | [`Request::Movie`] |
//! | `d3` | `0x431820` | the music, then [`Request::StaffRoll`] ([`crate::roll`]); its pictures are seen in the gallery ([`extras::EVENTS`]) |
//! | `20`, `21`, `40`, `65`, `75`, `85` | `0x432c40`, `0x432cb0`, `0x433910`, `0x433bd0`, `0x434200`, `0x434180` | [`Request::Pause`]: a click, a time, a transition, the end of a sound, the music, a voice |
//! | `d5`, `7a`, `7b`, `7c`, `54`–`57`, `78`, `96`, `9a`, `9f`, `50`, `90`, `94`, `9c`, `7d` | see [`Screen`] | [`Request::Screen`]; the answer goes into the handler's variables |
//! | `51`, `52`, `53`, `58` | `0x4310a0`, `0x431070`, `0x431080`, `0x431090` | the quiz table ([`Quiz`]) |
//! | `91`, `92`, `97`, `9b`, `9e` | `0x431660`, `0x431640`, `0x431650`, `0x430f30`, `0x430f40` | the typing table ([`Typing`]) |
//! | `d8` | `0x431880` | save mode ([`Engine::history_mode`], [`crate::save`]); 0 also clears the history |
//! | `1b` | `0x430bd0` | stop skipping (until the next message read before) |
//! | `9d` | `0x4314e0` | auto mode: the messages' (`0x153d456`) and the rounds' (`0x156dc7a`, read by the typing and quiz rounds); kept for the typing round. Called once, with 0, before the start menu, which ends auto mode anyway |
//! | `15` | `0x432710` | note from the script, printed on stderr |
//! | `30`, `31`, `42`, `45`, `98`, `95` | `0x432f30`, `0x433280`, `0x433900`, `0x4339a0`, `0x431440`, `0x4313f0` | the staged [`Scene`]: background (`dummy` when missing), characters, cleared to black, plain colour, the typing board ([`stage::BOARD`]), the typing game's VS pictures |
//! | `93` | `0x431350` | the typing game's gauges, on the scene on screen ([`Scene::gauges`]) |
//! | `33`, `34`, `36` | `0x4334a0`, `0x433100`, `0x433080` | pop-ups ([`stage::POPUPS`]; kinds 0–18 wait with [`Pause::Popup`]), labels (the seventh number centres them or picks ＭＳ Ｐ明朝 bold, [`stage::Label`]), the PC clock |
//! | `40`, `41`, `79` | `0x433910`, `0x4338e0`, `0x430ee0` | the staged scene goes on screen, with a transition ([`Pause::Transition`]) or at once; `79` drives the oden-stall scene ([`stage::Sanm`]); an event picture shown is seen in the gallery ([`extras::event_shot`]) |
//! | `60`, `63`, `64`, `70`, `73`, `74`, `80`, `83`, `89` | `0x433a20` … `0x433d50` | [`Audio`] cues ([`Engine::take_audio`]); skipping stops the effect or voice instead |
//! | `03`, `04`, `05`, `12`, `18`, `19` | | window off, history line, speaker, date, clear the history, chapter |
//! | `1c` | `0x430af0` | opens the wallpaper the original installs in the gallery ([`extras::INSTALLED_WALLPAPER`], [`Engine::pictures`]); nothing is copied |
//! | `13`, `14` | `0x430a20`, `0x430a30` | take or drop the save point: a save here is taken only at a message or choice, which take one too ([`crate::save`]) |
//! | `32`, `a1`, `b1`, `c1` | `0x433420`, `b1` `0x432a30`, `c1` `0x432bc0` | not kept: `32` places shortcut icons only in `pbox.obj`'s function 50, which no script calls; the others reset counters of logs this game never fills |
//!
//! The other registered numbers (`02`, `08`, `16`, `22`, `23`, `61`,
//! `62`, `84`, `88`, `99`, `a0`, `a2`–`a4`, `b0`, `b2`, `b3`, `c0`, `c2`,
//! `c3`, `d0`–`d2`, `d4`, `d6`, `d7`, `e0`, `e2`, `e9`, `eb`, `f0`–`f3`)
//! are never called by the game's scripts; a call is reported once on
//! stderr, as is a number outside the table.
//!
//! Messages, choices, labels and the history expand the names (`$S0`,
//! `$M0`…, see [`crate::names`]). The scripts name 114 voices that
//! `VOICE.DAT` does not hold; those lines play no voice, as in the
//! original. Any other file the scripts ask for and the packs lack is
//! kept in [`Engine::missing`].
//!
//! Engine variables (`0x5000`–`0x5FFF`) are `GetFlag` (`0x4171a0`) and
//! `SetFlag` (`0x417180`): 4096 flags, except that reading ids `0x00`–
//! `0x25` computes them from the engine's state ([`Engine::flag`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::Timelike;
use serde::{Deserialize, Serialize};
use vnr_adv2::assets::Assets;
use vnr_adv2::character::CharacterState;
use vnr_adv2::ini::Settings;
use vnr_adv2::system::{ChosenOptions, HeardTracks, ReadMessages, SystemData};
use vnr_adv2::vm::{Control, Host, Kind, Machine, Status, Value};
use vnr_core::BackendError;

use crate::extras::{self, SeenPictures};
use crate::names::Names;
use crate::screens::typing_round::Record;
use crate::screens::typing_tables::REMARKS;
use crate::screens::{typing, typing_score};
use crate::stage::{self, Audio, Label, Popup, Scene};
use crate::window;

/// Scripts loaded for their functions, in the order `pleasure.exe` loads
/// them, then the script it starts.
pub const LIBRARIES: [&str; 2] = ["sub.obj", "pbox.obj"];
pub const START: &str = "start.obj";

/// Game variables cleared by `sys 11` (`0x4038e0` clears `0x4000` words).
const GAME_VARIABLES_END: u16 = 0x4000;
/// Instructions run per [`Game::run`] call before giving up.
const STEP_BUDGET: usize = 1_000_000;
/// Most questions the quiz table holds (`AddQuizQuestion`).
const QUIZ_SIZE: usize = 1000;
/// Most words the typing table holds (`AddTypingWord`).
const TYPING_SIZE: usize = 700;
/// The typing round's pick lists hold this many (`0x40b0a0`, `0x40cd80`).
const PICK_SLOTS: usize = 100;
/// Typing rounds kept for the score sheets (`0x9a1d84`).
const TYPING_RECORDS: usize = 40;
/// Characters with a voice switch (`0x15696ce`); `sys 80` counts any
/// number outside 3–20 as the last one.
const VOICE_SWITCHES: usize = 0x16;
const OTHER_VOICES: usize = 0x15;

/// The arguments of an engine function, split by kind as the handlers of
/// `pleasure.exe` read them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Args {
    /// Numbers, sign-extended from 16 bits.
    pub numbers: Vec<i32>,
    /// Variable ids.
    pub variables: Vec<u16>,
    /// Texts.
    pub texts: Vec<String>,
    /// Numbers and variable ids together, in order, as raw 16-bit values
    /// (the rounds and option screens read them so).
    pub raw: Vec<u16>,
    /// The text values themselves, for the pool entries after them.
    pub text_values: Vec<Value>,
    /// Which texts a translation gave (they have no markup).
    pub translated: Vec<bool>,
}

impl Args {
    pub fn read(vm: &Machine, args: &[Value]) -> Self {
        let mut out = Self::default();
        for &value in args {
            match value.kind() {
                Kind::Number => {
                    out.numbers.push(i32::from(value.low() as i16));
                    out.raw.push(value.low());
                }
                Kind::Variable => {
                    out.variables.push(value.low());
                    out.raw.push(value.low());
                }
                Kind::Text => {
                    out.texts.push(vm.text(value).unwrap_or_default());
                    out.text_values.push(value);
                    out.translated.push(vm.translated(value));
                }
                Kind::Other(_) => {}
            }
        }
        out
    }

    pub fn number(&self, i: usize) -> i32 {
        self.numbers.get(i).copied().unwrap_or(0)
    }

    pub fn text(&self, i: usize) -> String {
        self.texts.get(i).cloned().unwrap_or_default()
    }

    /// Whether text `i` comes from a translation.
    pub fn translated(&self, i: usize) -> bool {
        self.translated.get(i).copied().unwrap_or(false)
    }

    fn raw(&self, i: usize) -> i32 {
        self.raw.get(i).map_or(0, |&v| i32::from(v))
    }

    /// The last variable, which the single-answer handlers write.
    fn variable(&self) -> Option<u16> {
        self.variables.last().copied()
    }

    /// The last number, which the single-value handlers read.
    fn last_number(&self) -> i32 {
        self.numbers.last().copied().unwrap_or(0)
    }
}

/// A message to show, with the hero's names in place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Window style (`SetMessageWindowStyle`, `0x4243d0`).
    pub style: u8,
    /// Speaker set by `sys 05` (style, name).
    pub speaker: (i32, String),
    pub text: String,
    /// The text and the speaker come from a translation: no markup.
    #[serde(default)]
    pub translated: bool,
    #[serde(default)]
    pub speaker_translated: bool,
    /// The voice file: of the two pool entries after the text, the plain
    /// one or the one saying the hero's default name ([`Names::pick_voice`]).
    /// `None` while skipping.
    pub voice: Option<String>,
}

/// A line of the history (`sys 04` and every message), as
/// `PushTraceRecord` (`0x4051a0`) keeps it: the name when the speaker is
/// not 1, then the text with its style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spoken {
    pub speaker: Option<String>,
    /// The text without its markup.
    pub text: String,
    pub voice: Option<String>,
    /// The text's style: the speaker's number (`0x1f` reads as 3), or the
    /// number `sys 04` is given.
    #[serde(default = "Spoken::default_style")]
    pub style: usize,
    /// The text with its markup, which the original's history lays out
    /// again (`0x405d70`); empty in older saves, which show [`Self::text`].
    #[serde(default)]
    pub source: String,
    /// The text comes from a translation.
    #[serde(default)]
    pub translated: bool,
}

impl Spoken {
    fn default_style() -> usize {
        1
    }
}

/// Why the script waits without asking anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// A click (`sys 20`).
    Click,
    /// Milliseconds (`sys 21`); input ends it.
    Time(u32),
    /// The staged scene's transition (`sys 40`: kind, mode, speed).
    Transition { kind: i32, mode: i32, speed: i32 },
    /// The end of the sound effect (`sys 65`).
    Sound,
    /// The end of the music (`sys 75`).
    Music,
    /// The end of the voice (`sys 85`).
    Voice,
    /// A pop-up playing once (`sys 33`, the last of the scene's).
    Popup,
}

/// One of the game's own screens; the answer goes into the variables of
/// [`Request::Screen`], in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    /// `d5` (`0x4323b0`, title of the side story, `0x43fee0`): 1 start,
    /// 2 load, 3 back. `how` 0 is the first showing.
    Title { how: i32 },
    /// `7b` (`StartMenu`, `0x42a730`): with `current` (the variable's
    /// value) 0, the eight entries of the start menu, one of them only
    /// with variable `0x1f`; otherwise the two entries after the greeting
    /// (`0x42aef0`). 0 when the game is closed.
    StartMenu { current: i32 },
    /// `7a` (`CategoryMenu`): `category × 100 + item`.
    CategoryMenu { current: i32 },
    /// `7c` (`ToggleMenu`): seven switches, as a bit mask.
    ToggleMenu { mask: i32 },
    /// `54` (`QuizTitleMenu`, `0x435360`): 1 start, 2 options, 3 exit.
    QuizTitle { fade: i32 },
    /// `55` (`QuizOpponentMenu`, `0x434e50`): 1–8, 10 exit; bit *n* of
    /// `mask` marks opponent *n* + 1 as beaten (not offered).
    QuizOpponents { fade: i32, mask: i32 },
    /// `56` (`QuizContinue`, `0x435e40`): 1 yes, 2 no (also after ten
    /// seconds). `QuizContinue` ignores the number it is passed.
    QuizContinue { fade: i32 },
    /// `57` (`QuizOptions`, `0x434390`); no answer: it sets
    /// [`MinigameOptions`]' quiz fields.
    QuizOptions { fade: i32 },
    /// `50` (`QuizRound`, `0x436310`): one question; 0 right, 1 wrong.
    QuizRound(Round),
    /// `90` (`TypingRound`): one word. The answer is the result, then
    /// the two gauges ([`TypingWord::gauges`] as the round leaves them).
    TypingRound(TypingWord),
    /// `78` (`TypingContinue`, `0x40fb30`): 1 yes, 2 no.
    TypingContinue { value: i32 },
    /// `9a` (`0x42e400`): the typing game's options; no answer.
    TypingOptions { value: i32 },
    /// `96` (`PcMenu`, `0x42f0b0`): the typing game's menus, picture
    /// set `set`; with `first` and `set` 0 its title comes first.
    /// 1-based pick.
    PcMenu { first: i32, set: i32 },
    /// `9f` (`PcSubmenu`, `0x42fe40`): the typing lessons' boards, picture
    /// set `set` on background `page`, the pointer on entry `current`.
    /// 1-based pick.
    PcSubmenu { current: i32, set: i32, page: i32 },
    /// `94` (`0x40b450`): the VS screen, animated, with its pictures
    /// ([`typing::versus_pictures`]); no answer.
    TypingVersus {
        left: i32,
        right: i32,
        pictures: [String; 4],
    },
    /// `9c` (`0x40cfa0`), a round's score sheet, or `7d` (`0x40cea0`),
    /// the total; no answer.
    Score(typing_score::Sheet),
}

/// What the engine waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Message(Message),
    /// The logged options and their pool entries (script id, index); the
    /// 1-based pick goes into `variable`, whose value is `current`.
    Choice {
        style: u8,
        options: Vec<String>,
        /// Which options come from a translation (no markup).
        translated: Vec<bool>,
        refs: Vec<(u16, u16)>,
        variable: Option<u16>,
        current: i32,
    },
    Pause(Pause),
    Screen {
        screen: Screen,
        variables: Vec<u16>,
    },
    Movie(String),
    /// The staff roll; `seen` before, the player may leave it.
    StaffRoll {
        seen: bool,
    },
    /// The hero's name dialog.
    Names,
    /// The load dialog.
    LoadScreen,
    /// Windows' display settings (`sys f4`), from the extras' wallpaper
    /// guide.
    DisplaySettings,
    /// The game closes its window.
    Quit,
    /// The script stopped (an error, or it ran off its end).
    Ended(String),
    /// A replayed scene went on to another script.
    SceneEnd,
}

/// The quiz's battle voices (`0x474000`, `0x436740`): category, kind
/// ([`Quiz::voice`]) and voice, in table order. Their texts are not shown.
const QUIZ_VOICES: [(i32, u8, &str); 108] = [
    (10, 0, "VG0320000"),
    (10, 1, "VG0320002"),
    (10, 1, "VG0320004"),
    (10, 1, "VG0320006"),
    (10, 1, "VG0320008"),
    (10, 1, "VG0320010"),
    (10, 2, "VG0320012"),
    (10, 2, "VG0320014"),
    (10, 2, "VG0320016"),
    (10, 3, "VG0320018"),
    (10, 3, "VG0320020"),
    (10, 3, "VG0320022"),
    (11, 0, "VK0320024"),
    (11, 1, "VK0320026"),
    (11, 1, "VK0320028"),
    (11, 1, "VK0320030"),
    (11, 1, "VK0320032"),
    (11, 1, "VK0320034"),
    (11, 2, "VK0320036"),
    (11, 2, "VK0320038"),
    (11, 2, "VK0320040"),
    (11, 3, "VK0320042"),
    (11, 3, "VK0320044"),
    (11, 3, "VK0320046"),
    (14, 0, "VH0320048"),
    (14, 1, "VH0320050"),
    (14, 1, "VH0320052"),
    (14, 1, "VH0320054"),
    (14, 1, "VH0320056"),
    (14, 1, "VH0320058"),
    (14, 2, "VH0320060"),
    (14, 2, "VH0320062"),
    (14, 2, "VH0320064"),
    (14, 3, "VH0320066"),
    (14, 3, "VH0320068"),
    (14, 3, "VH0320070"),
    (12, 0, "VJ0320072"),
    (12, 1, "VJ0320074"),
    (12, 1, "VJ0320076"),
    (12, 1, "VJ0320078"),
    (12, 1, "VJ0320080"),
    (12, 1, "VJ0320082"),
    (12, 2, "VJ0320084"),
    (12, 2, "VJ0320086"),
    (12, 2, "VJ0320088"),
    (12, 3, "VJ0320090"),
    (12, 3, "VJ0320092"),
    (12, 3, "VJ0320094"),
    (13, 0, "VI0320096"),
    (13, 1, "VI0320098"),
    (13, 1, "VI0320100"),
    (13, 1, "VI0320102"),
    (13, 1, "VI0320104"),
    (13, 1, "VI0320106"),
    (13, 2, "VI0320108"),
    (13, 2, "VI0320110"),
    (13, 2, "VI0320112"),
    (13, 3, "VI0320114"),
    (13, 3, "VI0320116"),
    (13, 3, "VI0320118"),
    (15, 0, "VM0320120"),
    (15, 1, "VM0320122"),
    (15, 1, "VM0320124"),
    (15, 1, "VM0320126"),
    (15, 1, "VM0320128"),
    (15, 1, "VM0320130"),
    (15, 2, "VM0320132"),
    (15, 2, "VM0320134"),
    (15, 2, "VM0320136"),
    (15, 3, "VM0320138"),
    (15, 3, "VM0320140"),
    (15, 3, "VM0320142"),
    (16, 0, "VL0320144"),
    (16, 1, "VL0320146"),
    (16, 1, "VL0320148"),
    (16, 1, "VL0320150"),
    (16, 1, "VL0320152"),
    (16, 1, "VL0320154"),
    (16, 2, "VL0320156"),
    (16, 2, "VL0320158"),
    (16, 2, "VL0320160"),
    (16, 3, "VL0320162"),
    (16, 3, "VL0320164"),
    (16, 3, "VL0320166"),
    (3, 0, "V30320192"),
    (3, 1, "V30320194"),
    (3, 1, "V30320196"),
    (3, 1, "V30320198"),
    (3, 1, "V30320200"),
    (3, 1, "V30320202"),
    (3, 2, "V30320204"),
    (3, 2, "V30320206"),
    (3, 2, "V30320208"),
    (3, 3, "V30320210"),
    (3, 3, "V30320212"),
    (3, 3, "V30320214"),
    (17, 0, "VO0320216"),
    (17, 1, "VO0320218"),
    (17, 1, "VO0320220"),
    (17, 1, "VO0320222"),
    (17, 1, "VO0320224"),
    (17, 1, "VO0320226"),
    (17, 2, "VO0320228"),
    (17, 2, "VO0320230"),
    (17, 2, "VO0320232"),
    (17, 3, "VO0320234"),
    (17, 3, "VO0320236"),
    (17, 3, "VO0320238"),
];

/// A question of the quiz (`sys 51`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub category: i32,
    pub text: String,
    pub answers: [String; 4],
    /// 1-based.
    pub correct: i32,
    pub asked: bool,
}

/// The quiz table.
#[derive(Debug, Clone)]
pub struct Quiz {
    pub questions: Vec<Question>,
    /// Questions asked since `sys 58` (`0xe2b250`).
    pub count: i32,
    /// The engine's `rand` (`0x413280`), seeded with the time at start
    /// (`0x4132b0`).
    pub seed: u32,
    /// The last random step of the question pick (`0xe2b248`) and of the
    /// voice pick (`0xe2b24c`).
    question_step: i32,
    voice_step: i32,
    voices_used: [bool; QUIZ_VOICES.len()],
}

impl Default for Quiz {
    fn default() -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Self {
            questions: Vec::new(),
            count: 0,
            seed: now.map_or(1, |d| d.as_millis() as u32),
            question_step: 0,
            voice_step: 0,
            voices_used: [false; QUIZ_VOICES.len()],
        }
    }
}

impl Quiz {
    /// The engine's `rand`: 0 to 0x7fff.
    pub fn rand(&mut self) -> i32 {
        self.seed = self.seed.wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039);
        ((self.seed >> 16) & 0x7fff) as i32
    }

    /// One of `count` entries not yet `used`, as `QuizRound` and
    /// `0x436740` pick: a random step from the last one, then on to the
    /// next one free. `None` when all are used.
    fn pick_free(&mut self, step: &mut i32, used: &[bool]) -> Option<usize> {
        let count = used.len() as i32;
        let r = self.rand() % count;
        let first = (*step + r) % count;
        *step = r;
        (0..count)
            .map(|j| ((first + j) % count) as usize)
            .find(|&i| !used[i])
    }

    /// `QuizRound`: a question of `category` not asked yet, marked asked
    /// (all are asked again once none is left); `None` without one.
    pub fn pick(&mut self, category: i32) -> Option<usize> {
        let of: Vec<usize> = (self.questions.iter().enumerate())
            .filter(|(_, q)| q.category == category)
            .map(|(i, _)| i)
            .collect();
        if of.is_empty() {
            return None;
        }
        let mut step = self.question_step;
        let i = loop {
            let used: Vec<bool> = of.iter().map(|&i| self.questions[i].asked).collect();
            if let Some(i) = self.pick_free(&mut step, &used) {
                break of[i];
            }
            self.questions.iter_mut().for_each(|q| q.asked = false);
        };
        self.question_step = step;
        self.questions[i].asked = true;
        Some(i)
    }

    /// `0x436850`: puts the `correct` answer (1–4) and others in `count`
    /// slots. The answer of each slot (1–4), and the correct slot (1-based).
    pub fn shuffle(&mut self, count: usize, correct: usize) -> (Vec<usize>, usize) {
        let n = count as i32;
        let mut slots = vec![0usize; count];
        let mut used = [false; 4];
        let mut correct_slot = 0;
        for k in 0..count {
            let mut s = self.rand() % n;
            let answer = if k == 0 {
                correct_slot = s as usize + 1;
                correct
            } else {
                while slots[(s % n) as usize] != 0 {
                    s += 1;
                }
                s %= n;
                let mut a = self.rand() & 3;
                while used[(a & 3) as usize] {
                    a += 1;
                }
                (a & 3) as usize + 1
            };
            slots[s as usize] = answer;
            used[answer - 1] = true;
        }
        (slots, correct_slot)
    }

    /// `0x436740`: a battle voice of `category` of `kind` (0 the
    /// question, 1 half the time gone, 2 right, 3 wrong), marked used
    /// (all are free again once none is left).
    pub fn voice(&mut self, category: i32, kind: u8) -> Option<&'static str> {
        let of: Vec<usize> = (QUIZ_VOICES.iter().enumerate())
            .filter(|(_, v)| v.0 == category && v.1 == kind)
            .map(|(i, _)| i)
            .collect();
        if of.is_empty() {
            return None;
        }
        let mut step = self.voice_step;
        let i = loop {
            let used: Vec<bool> = of.iter().map(|&i| self.voices_used[i]).collect();
            if let Some(i) = self.pick_free(&mut step, &used) {
                break of[i];
            }
            self.voices_used = [false; QUIZ_VOICES.len()];
        };
        self.voice_step = step;
        self.voices_used[i] = true;
        Some(QUIZ_VOICES[i].2)
    }
}

/// A question of the quiz on screen (`sys 50`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    /// "問N．": the questions asked since `sys 58`.
    pub number: i32,
    pub category: i32,
    pub question: String,
    /// The answers in their slots.
    pub answers: Vec<String>,
    /// The correct slot (1-based).
    pub correct: usize,
    /// One step of the timer's lamps.
    pub tick_ms: u64,
    pub lives: i32,
    pub norma: i32,
    pub continues: i32,
    /// [`MinigameOptions::quiz_level`].
    pub level: i32,
    /// Whether the battle voices play: the voice switch of the opponent.
    pub voiced: bool,
}

/// The voice switch of a quiz category (`QuizRound`).
fn quiz_voice_switch(category: i32) -> usize {
    match category {
        0x1e | 0x1f => 3,
        0x20 => 9,
        3..=20 => category as usize,
        _ => VOICE_SWITCHES - 1,
    }
}

/// A word of the typing game (`sys 91`): kanji with `<漢字:かな>` ruby.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub category: i32,
    pub text: String,
    /// A translation gave the text: it is typed letter by letter
    /// ([`typing_round::Word::parse_translated`](crate::screens::typing_round::Word::parse_translated)).
    pub translated: bool,
    pub voice: String,
    pub used: bool,
}

/// The typing table and score list.
#[derive(Debug, Clone)]
pub struct Typing {
    pub words: Vec<Word>,
    /// Totals added by the round score sheets (`sys 9c`, `0x9b6148`);
    /// `sys 9e` and the total sheet (`7d`) clear them. The program keeps
    /// ten: an eleventh would overwrite their count (no script gets
    /// there).
    pub scores: Vec<i32>,
    /// The last random step of the word pick (`0x9a1d68`) and of the
    /// remark pick (`0x9a1d6c`).
    word_step: i32,
    remark_step: i32,
    /// The remarks said (`0x45bbf0`'s first words).
    remarks_used: [bool; REMARKS.len()],
    /// The rounds' records (`0x9a1d84`, 40 places), and the place of the
    /// next one (`0x9b6144`), which goes back to 0 after the last place
    /// and with `sys 9b`.
    pub records: Vec<Record>,
    next_record: usize,
}

impl Default for Typing {
    fn default() -> Self {
        Self {
            words: Vec::new(),
            scores: Vec::new(),
            word_step: 0,
            remark_step: 0,
            remarks_used: [false; REMARKS.len()],
            records: Vec::new(),
            next_record: 0,
        }
    }
}

/// The pick lists of `TypingRound` and `0x40cd80`: up to 100 places; the
/// 101st takes the first place and the count starts again from 1.
fn pick_slots(of: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut slots = Vec::new();
    let mut n = 0;
    for i in of {
        if n < slots.len() {
            slots[n] = i;
        } else {
            slots.push(i);
        }
        n = (n + 1) % PICK_SLOTS;
    }
    slots.truncate(n);
    slots
}

impl Typing {
    /// `TypingRound`: a word of `category` (0x21 takes those of 0x13) not
    /// used yet, marked used; `None` without one (or with a multiple of
    /// 100 of them).
    pub fn pick(&mut self, category: i32, quiz: &mut Quiz) -> Option<usize> {
        let category = if category == 0x21 { 0x13 } else { category };
        let slots = pick_slots(
            (self.words.iter().enumerate())
                .filter(|(_, w)| w.category == category)
                .map(|(i, _)| i),
        );
        if slots.is_empty() {
            return None;
        }
        // As the quiz picks; all used, every word is free again.
        let i = loop {
            let used: Vec<bool> = slots.iter().map(|&i| self.words[i].used).collect();
            if let Some(k) = quiz.pick_free(&mut self.word_step, &used) {
                break slots[k];
            }
            self.words.iter_mut().for_each(|w| w.used = false);
        };
        self.words[i].used = true;
        Some(i)
    }

    /// `0x40cd80`: the voice of a remark of the opponent `category` of
    /// `kind` (`typing_round::REMARK_*`) not said yet, marked said (all
    /// are free again once none is left). With none of that category and
    /// kind the program plays its voice buffer as it was (uninitialised,
    /// or the round's last remark); no category the scripts give a match
    /// lacks a kind, so `None` (no voice) never differs.
    pub fn remark(&mut self, category: i32, kind: u8, quiz: &mut Quiz) -> Option<&'static str> {
        let slots = pick_slots(
            (REMARKS.iter().enumerate())
                .filter(|(_, r)| r.0 == category && r.1 == kind)
                .map(|(i, _)| i),
        );
        if slots.is_empty() {
            return None;
        }
        let i = loop {
            let used: Vec<bool> = slots.iter().map(|&i| self.remarks_used[i]).collect();
            if let Some(k) = quiz.pick_free(&mut self.remark_step, &used) {
                break slots[k];
            }
            self.remarks_used = [false; REMARKS.len()];
        };
        self.remarks_used[i] = true;
        Some(REMARKS[i].2)
    }

    /// Keeps a round's record in the next of the 40 places.
    pub fn keep(&mut self, record: Record) {
        if self.next_record < self.records.len() {
            self.records[self.next_record] = record;
        } else {
            self.records.push(record);
        }
        self.next_record = (self.next_record + 1) % TYPING_RECORDS;
    }

    /// `sys 9b` (`ClearTypingResults`, `0x40ce80`): the next round goes
    /// into the first place.
    pub fn clear_results(&mut self) {
        self.next_record = 0;
    }

    /// The records the round score sheet reads: the places before the
    /// next one.
    pub fn results(&self) -> &[Record] {
        &self.records[..self.next_record]
    }
}

/// A word of the typing game on screen (`sys 90`, `TypingRound`
/// `0x40b0a0` → `0x40b8d0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypingWord {
    /// The word: kanji as `<漢字:かな>`.
    pub text: String,
    /// The word comes from a translation ([`Word::translated`]).
    pub translated: bool,
    /// The word's voice, said first when [`Self::voiced`].
    pub voice: String,
    /// The script's first value (`$12388` in a match); 3 types without
    /// punctuation at a speed of 16, with no MANIA gauge.
    pub kind: i32,
    /// The opponent (`$12295`); 0x21 plays the gag when lost.
    pub category: i32,
    /// The script's third value (`$12296`), times the level's speed over
    /// 16 for the timer's step.
    pub speed: i32,
    /// The left and right gauges (`$12289`, `$12290` in a match).
    pub gauges: (i32, i32),
    /// 0 a match; lessons: 1 letters, 2 romaji, 3 kana.
    pub lesson: i32,
    /// Input mode: 0 romaji, 1 kana ([`MinigameOptions::typing`]),
    /// flipped for opponents 9 and 0x20 from NORMAL up.
    pub mode: i32,
    /// The mode was flipped: its label blinks (`0x9b6178`).
    pub flipped: bool,
    /// [`MinigameOptions::typing`]'s level, 0 BABY … 4 MANIA.
    pub level: i32,
    /// The voice switch of the opponent is on: the word and the remarks
    /// are said.
    pub voiced: bool,
}

/// The voice switch of a typing opponent (`TypingRound`).
fn typing_voice_switch(category: i32) -> usize {
    match category {
        0x21 => 0x13,
        c => quiz_voice_switch(c),
    }
}

/// The minigames' options, kept in engine globals and read back as
/// engine variables. The original reads them from its INI at start-up
/// (`QuizLV`, `QuizCont`, `PonPonMode`, `CahterMode`, `CahterLV`,
/// `CahterCont`, settings words `0x29c`–`0x2a1`, `0x41d4a0`) and writes
/// them back when it closes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinigameOptions {
    /// `0x153cb56`, variable `0x13`: 0 monkey, 1 human, 2 new type.
    pub quiz_level: i32,
    /// `0x153cb5a`, variable `0x12`: continues, 0, 2, 5, 9 or 10 (free).
    pub quiz_continues: i32,
    /// `0x153cb5e`, variable `0x11`: PONPON mode, 1 on.
    pub quiz_ponpon: i32,
    /// `0x153cb62`, `0x153cb66`, `0x153cb6a`: variables `0x0f`, `0x25`,
    /// `0x10`: input mode (0 romaji, 1 kana), level (0 BABY … 4 MANIA),
    /// continues (0, 3, 5, 7 or 10 = free).
    pub typing: [i32; 3],
}

/// The engine side of the machine.
pub struct Engine {
    pub(crate) assets: Assets,
    /// The 4096 flags behind the engine variables, kept across
    /// playthroughs (see [`crate::global`]).
    pub system: SystemData,
    /// Per-character switches of the settings (`0x015697be`, one word
    /// per character: the INI's `CharNN_Hr`), which pick picture
    /// variants.
    pub characters: [i32; 0x2e],
    pub options: MinigameOptions,
    /// The local hour, for variable `0x14`; `None` reads the clock.
    pub hour: Option<u32>,
    /// The input that cut the last transition short (variable `0x02`).
    pub transition_input: i32,
    /// The window fills the screen (`0x153d42a`, variable `0x15`): set
    /// by the window's creation (`0x421880`) and its mode switch
    /// (`0x412710`); the extras guide's wallpaper advice reads it.
    pub full_screen: bool,
    pub quiz: Quiz,
    pub typing: Typing,
    pub(crate) speaker: (i32, String),
    /// The speaker's name comes from a translation.
    pub(crate) speaker_translated: bool,
    /// The save mode (`0xe2b2f0`, `sys d8`; `sys 11` and `d5` set it to
    /// 0). Not 0: messages take no save point (`ShowMessage` `0x431e28`);
    /// 1: no saving or loading (`0x437c10`, `0x437c80`). The menus and
    /// minigames of `start.obj` set 1, the stories 0.
    pub history_mode: i32,
    /// The music track playing and whether it plays once (`sys 70`), for
    /// a save.
    pub music: Option<(i32, bool)>,
    /// The sound effect looping (`sys 60` with its loop flag), for a
    /// save.
    pub looped_sound: Option<String>,
    pub history: Vec<Spoken>,
    /// Whether the engine skips: the skip key is held and the message on
    /// screen was read before (see [`Engine::hold_skip`]).
    pub skipping: bool,
    /// The INI's `EffectAnime` (`0x153ca6e`): the pop-ups play.
    pub effect_anime: bool,
    /// The skip key (Ctrl) is held.
    skip_held: bool,
    /// The message on screen was read before (`0x153d45e`, set by
    /// `CheckReadMessage` `0x424d80`); the screens and `sys 1b` clear it.
    pub(crate) on_read: bool,
    /// Every message counts as read (the option `0x153c0fe`).
    pub skip_unread: bool,
    /// Messages read in any playthrough (the original's
    /// `SAVE/SAVERD99.SAV`, `AddReadRecord` `0x4061d0`).
    pub read: ReadMessages,
    /// Options picked at a `sys 07` choice in any playthrough (the
    /// original's `SAVE/SAVESW99.SAV`, `AddSwitchRecord` `0x404ff0`).
    pub chosen: ChosenOptions,
    /// Music tracks played in any playthrough, by their `sys 70`
    /// number: VNRevival's own record for its music room (D19).
    pub heard: HeardTracks,
    /// Gallery pictures seen in any playthrough: VNRevival's own record
    /// (D19).
    pub pictures: SeenPictures,
    /// A scene of the extras replays ([`crate::extras::SCENES`]): the
    /// next `sys 10` ends it, the flags are not written and nothing can be
    /// saved.
    pub replay: bool,
    /// Names of the scripts loaded, by id, for the read marks.
    pub(crate) script_names: BTreeMap<u16, String>,
    /// Auto mode of the rounds (`sys 9d`, `SetAutoAdvance` `0x40aa90`).
    pub auto_advance: i32,
    /// The hero's names (`$M0`, `$N0`…).
    pub names: Names,
    /// Voice switches of the settings, one per character (the INI's
    /// `CharNN_Voice`).
    pub voices: [bool; VOICE_SWITCHES],
    /// The scene being built and the one on screen.
    pub(crate) staged: Scene,
    pub(crate) shown: Scene,
    /// Sound cues not yet taken by the interface.
    audio: Vec<Audio>,
    /// Whether the message window is up (`sys 03` takes it down).
    pub window_visible: bool,
    /// The date (`sys 12`) and the chapter (`sys 19`).
    pub date: String,
    pub chapter: String,
    /// Files the scripts asked for that the packs do not hold.
    missing: BTreeSet<String>,
    pub(crate) request: Option<Request>,
    /// Variables the answer of the request goes into.
    pub(crate) pending: Vec<u16>,
    unknown: BTreeSet<u8>,
    /// Scripts started so far, by name, oldest first.
    pub visited: Vec<String>,
}

impl Engine {
    pub fn new(assets: Assets) -> Self {
        Self {
            assets,
            system: SystemData::default(),
            characters: [0; 0x2e],
            options: MinigameOptions::default(),
            hour: None,
            transition_input: 0,
            full_screen: false,
            quiz: Quiz::default(),
            typing: Typing::default(),
            speaker: (0, String::new()),
            speaker_translated: false,
            history_mode: 0,
            music: None,
            looped_sound: None,
            history: Vec::new(),
            skipping: false,
            effect_anime: true,
            skip_held: false,
            on_read: false,
            skip_unread: false,
            read: ReadMessages::default(),
            chosen: ChosenOptions::default(),
            heard: HeardTracks::default(),
            pictures: SeenPictures::default(),
            replay: false,
            script_names: BTreeMap::new(),
            auto_advance: 0,
            names: Names::default(),
            voices: [true; VOICE_SWITCHES],
            staged: Scene::default(),
            shown: Scene::default(),
            audio: Vec::new(),
            window_visible: false,
            date: String::new(),
            chapter: String::new(),
            missing: BTreeSet::new(),
            request: None,
            pending: Vec::new(),
            unknown: BTreeSet::new(),
            visited: Vec::new(),
        }
    }

    /// Engine variable `id` as `GetFlag` (`0x4171a0`) computes it.
    pub fn flag(&self, id: u16) -> i32 {
        let stored = |i: usize| self.system.flag(i);
        match id {
            // Which ending of the side story was seen.
            0x00 => {
                if stored(0x7bc) != 0 {
                    2
                } else if stored(0x79e) != 0 || stored(0x79f) != 0 {
                    1
                } else {
                    0
                }
            }
            0x01 => self.characters[3],
            0x02 => self.transition_input,
            // `0x0156ea0a + 4n`; no script reads them.
            0x03..=0x0c => 0,
            0x0d => self.characters[9],
            0x0e => self.characters[4],
            0x0f => self.options.typing[0],
            0x10 => self.options.typing[2],
            0x11 => self.options.quiz_ponpon,
            0x12 => self.options.quiz_continues,
            0x13 => self.options.quiz_level,
            0x14 => match self.hour.unwrap_or_else(|| chrono::Local::now().hour()) {
                5..=10 => 1,
                11..=17 => 2,
                18..=23 => 3,
                _ => 0,
            },
            0x15 => i32::from(self.full_screen),
            0x16..=0x19 => self.characters[usize::from(id) - 0x16 + 5],
            0x1a..=0x22 => self.characters[usize::from(id) - 0x1a + 10],
            0x23 => self.characters[20],
            0x25 => self.options.typing[1],
            _ => stored(usize::from(id)),
        }
    }

    /// The request the engine stopped at, if any.
    pub fn request(&self) -> Option<&Request> {
        self.request.as_ref()
    }

    /// Holds or releases the skip key. As in `pleasure.exe`, holding it
    /// skips only text read before (`ShowMessage` asks `0x424e50` with
    /// the read mark), so it stops at new text and goes on at the next
    /// message read before.
    pub fn hold_skip(&mut self, held: bool) {
        self.skip_held = held;
        self.update_skipping();
    }

    pub(crate) fn update_skipping(&mut self) {
        self.skipping = self.skip_held && (self.on_read || self.skip_unread);
    }

    /// Writes the flags, as the original does at the start of `sys 54`,
    /// `96` and `d5` (`0x431160`).
    fn store_system(&mut self) {
        if self.replay {
            return;
        }
        if let Err(e) = self.system.store() {
            eprintln!("could not save the system data: {e}");
        }
    }

    /// Records that script `id` runs under `name` (lowercase, with
    /// `.obj`).
    pub(crate) fn loaded(&mut self, id: u16, name: &str) {
        let mut name = name.to_ascii_lowercase();
        if !name.ends_with(".obj") {
            name.push_str(".obj");
        }
        self.script_names.insert(id, name);
    }

    fn ask(&mut self, request: Request, variables: Vec<u16>) -> Control {
        self.request = Some(request);
        self.pending = variables;
        Control::Yield
    }

    fn screen(&mut self, screen: Screen, variables: Vec<u16>) -> Control {
        // The screens clear the read mark (`StartMenu` `0x42a76b` and the
        // others), so skipping stops there.
        self.on_read = false;
        self.update_skipping();
        let request = Request::Screen {
            screen,
            variables: variables.clone(),
        };
        self.ask(request, variables)
    }

    fn report_unknown(&mut self, number: u8) {
        if self.unknown.insert(number) {
            let name = overflow_adv2::script::sys_name_201(number).unwrap_or("unnamed");
            eprintln!("note: sys {number:#04x} ({name}) is not used by this game's scripts");
        }
    }

    /// Numbers reported as unknown so far.
    pub fn unknown(&self) -> &BTreeSet<u8> {
        &self.unknown
    }

    fn message(&mut self, vm: &mut Machine, style: u8) -> Control {
        let logged = vm.take_log_values();
        let mut text = String::new();
        let mut translated = false;
        let mut voice = None;
        // The pool entry of the text, which `AddReadRecord` records.
        let key = logged
            .iter()
            .find(|v| vm.text(**v).is_some())
            .map(|v| (v.script(), v.low()));
        for value in logged {
            if let Some(t) = vm.text(value) {
                text.push_str(&t);
                translated |= vm.translated(value);
                let entry =
                    |offset: u16| vm.pool_text(value.script(), value.low().wrapping_add(offset));
                voice = self.names.pick_voice(entry(1), entry(2)).or(voice);
            }
        }
        let text = self.names.expand_in(&text, translated);
        if text.trim().is_empty() {
            return Control::Continue;
        }
        if let Some((script, index)) = key {
            let name = self
                .script_names
                .get(&script)
                .cloned()
                .unwrap_or_else(|| format!("{script:04x}"));
            self.on_read = !self.read.mark(&name, index);
            self.update_skipping();
        }
        // Skipping plays no voice.
        let voice = voice.filter(|v| !self.skipping && self.has_voice(v));
        let speaker_translated = self.speaker_translated;
        let speaker = (
            self.speaker.0,
            (self.names).expand_in(&self.speaker.1, speaker_translated),
        );
        // Speaker 1 has no name (`ShowMessage`, `0x431e00`).
        let named = speaker.0 != 1 && !speaker.1.is_empty();
        self.history.push(Spoken {
            speaker: named.then(|| window::plain(&speaker.1, speaker_translated)),
            // Without its markup (ruby, the tutorial's key calls).
            text: window::plain(&text, translated),
            voice: voice.clone(),
            style: if speaker.0 == 0x1f {
                3
            } else {
                speaker.0.max(0) as usize
            },
            source: text.clone(),
            translated,
        });
        self.window_visible = true;
        let message = Message {
            style,
            speaker,
            text,
            translated,
            speaker_translated,
            voice,
        };
        self.ask(Request::Message(message), Vec::new())
    }

    /// `sys 33`: a pop-up animation over the screen, and into the work
    /// buffer for what comes next. Kinds 0–18 play while the script
    /// waits; 19–21 play behind it.
    fn popup(&mut self, args: &Args) -> Control {
        let kind = usize::try_from(args.number(0)).ok();
        let Some(kind) = kind.filter(|&k| self.effect_anime && k < stage::POPUPS.len()) else {
            return Control::Continue;
        };
        let popup = Popup {
            kind,
            x: args.number(1),
            y: args.number(2),
        };
        if !self.require_graphic(&format!("{}.anim", popup.name())) {
            return Control::Continue;
        }
        self.staged.add_popup(popup);
        if !self.shown.add_popup(popup) || !popup.waits() {
            return Control::Continue;
        }
        self.ask(Request::Pause(Pause::Popup), Vec::new())
    }

    fn choice(&mut self, vm: &mut Machine, style: u8, args: &Args) -> Control {
        let mut options = Vec::new();
        let mut translated = Vec::new();
        let mut refs = Vec::new();
        for v in vm.take_log_values() {
            if let Some(text) = vm.text(v) {
                let t = vm.translated(v);
                options.push(self.names.expand_in(&text, t));
                translated.push(t);
                refs.push((v.script(), v.low()));
            }
        }
        let variable = args.variable();
        let request = Request::Choice {
            style,
            options,
            translated,
            refs,
            variable,
            current: variable.map_or(0, |v| vm.variable(self, v)),
        };
        self.ask(request, args.variable().into_iter().collect())
    }

    fn goto(&mut self, vm: &mut Machine, name: &str) -> Control {
        if self.replay {
            return self.ask(Request::SceneEnd, Vec::new());
        }
        match self.assets.script(name) {
            Ok(script) => {
                self.loaded(script.id, name);
                let mut name = name.to_ascii_lowercase();
                if !name.ends_with(".obj") {
                    name.push_str(".obj");
                }
                self.visited.push(name);
                vm.start(script);
                Control::Continue
            }
            Err(e) => self.ask(Request::Ended(e.to_string()), Vec::new()),
        }
    }

    /// The speaker of the messages (`sys 05`): style and name.
    pub fn speaker(&self) -> &(i32, String) {
        &self.speaker
    }

    /// The packs, for the interface to decode what the scene names.
    pub fn assets(&mut self) -> &mut Assets {
        &mut self.assets
    }

    /// The scene on screen.
    pub fn scene(&self) -> &Scene {
        &self.shown
    }

    /// The scene being built.
    pub fn staged(&self) -> &Scene {
        &self.staged
    }

    /// The sound cues given since the last call, oldest first.
    pub fn take_audio(&mut self) -> Vec<Audio> {
        std::mem::take(&mut self.audio)
    }

    /// Files the scripts asked for that are not in the packs, as
    /// `PACK/name`.
    pub fn missing(&self) -> &BTreeSet<String> {
        &self.missing
    }

    fn require(&mut self, found: bool, pack: &str, file: &str) -> bool {
        if !found && self.missing.insert(format!("{pack}/{file}")) {
            eprintln!("note: {pack} has no {file}");
        }
        found
    }

    fn require_graphic(&mut self, file: &str) -> bool {
        let found = self.assets.has_graphic(file);
        self.require(found, "GRAPHIC.DAT", file)
    }

    fn require_sound(&mut self, file: &str) -> bool {
        let found = self.assets.has_sound(file);
        self.require(found, "SOUND.DAT", file)
    }

    /// `PlayBgm` (`0x4067e0`): plays music track `track`.
    pub(crate) fn play_music(&mut self, track: i32, once: bool) {
        let Some(music) = Audio::music(track, once) else {
            self.require(false, "SOUND.DAT", &format!("music track {track}"));
            return;
        };
        if let Audio::Music { name, midi, .. } = &music {
            self.require_sound(&format!("{name}.ADPS"));
            if let Some(midi) = midi {
                self.require_sound(midi);
            }
        }
        if let Err(e) = self.heard.hear(track) {
            eprintln!("could not save the music heard: {e}");
        }
        self.cue(music);
    }

    /// Whether voice `name` was shipped. The scripts name 114 voices
    /// that `VOICE.DAT` does not hold; the original plays nothing for
    /// them, so they are not counted as missing.
    fn has_voice(&self, name: &str) -> bool {
        self.assets.has_voice(&format!("{name}.adp4"))
    }

    /// The background picture `0x408460` loads for `name`, or
    /// [`stage::MISSING_BACKGROUND`]. The engine first tries an `H`
    /// variant of names starting with a heroine's prefix (`HIRO`, `MIKA`…,
    /// `0x408260`) when her switch is on; no picture of this game has
    /// such a name.
    fn background(&mut self, name: &str) -> String {
        if self.require_graphic(&format!("{name}.crgb")) {
            name.to_string()
        } else {
            stage::MISSING_BACKGROUND.to_string()
        }
    }

    /// The staged scene goes on screen (`sys 40`, `41`, `79 0`).
    fn show_staged(&mut self) {
        self.shown = self.staged.clone();
        if let Some(background) = &self.shown.background {
            let layer = self.shown.characters.last().map(|c| c.name.as_str());
            if let Some(shot) = extras::event_shot(background, layer) {
                self.see_picture(shot.key());
            }
        }
    }

    /// Records a picture of the gallery as seen.
    fn see_picture(&mut self, name: &str) {
        if let Err(e) = self.pictures.see(name) {
            eprintln!("could not save the pictures seen: {e}");
        }
    }

    fn transition(&mut self, kind: i32, mode: i32, speed: i32) -> Control {
        self.show_staged();
        let pause = Pause::Transition { kind, mode, speed };
        self.ask(Request::Pause(pause), Vec::new())
    }

    pub(crate) fn cue(&mut self, audio: Audio) {
        match &audio {
            Audio::Music { track, once, .. } => self.music = Some((*track, *once)),
            Audio::StopMusic | Audio::FadeMusic(_) => self.music = None,
            Audio::Sound { name, looping } => {
                self.looped_sound = looping.then(|| name.clone());
            }
            Audio::StopSound | Audio::FadeSound(_) => self.looped_sound = None,
            _ => {}
        }
        self.audio.push(audio);
    }

    /// Takes the settings the original reads from its INI
    /// (`0x41d4a0`, applied by `0x41be60`): each character's voice switch
    /// and picture switch (`CharNN_Voice`, `CharNN_Hr`; slots `0x17`–`0x2d`
    /// take character 21's), and the minigames' options. Keys the INI
    /// does not hold keep their value.
    pub fn apply_settings(&mut self, settings: &Settings) {
        let int = |key: &str| settings.int(key).map(|v| v as i32);
        for k in 0..VOICE_SWITCHES {
            if let Some(v) = int(&format!("Char{k:02}_Voice")) {
                self.voices[k] = v != 0;
            }
            if let Some(v) = int(&format!("Char{k:02}_Hr")) {
                self.characters[k] = v;
            }
        }
        let last = self.characters[VOICE_SWITCHES - 1];
        self.characters[VOICE_SWITCHES + 1..].fill(last);
        let o = &mut self.options;
        let fields = [
            ("QuizLV", &mut o.quiz_level),
            ("QuizCont", &mut o.quiz_continues),
            ("PonPonMode", &mut o.quiz_ponpon),
        ];
        for (key, field) in fields {
            if let Some(v) = int(key) {
                *field = v;
            }
        }
        for (key, field) in ["CahterMode", "CahterLV", "CahterCont"]
            .into_iter()
            .zip(&mut o.typing)
        {
            if let Some(v) = int(key) {
                *field = v;
            }
        }
    }

    /// Whether the player may save or load (`0x437c80`): not in the
    /// menus and minigames (save mode 1).
    pub fn saves_allowed(&self) -> bool {
        self.history_mode != 1 && !self.replay
    }

    /// Scene, sound and text functions: they change what is seen or
    /// heard, and the script goes on at once.
    fn present(&mut self, number: u8, args: &Args) {
        match number {
            0x03 => self.window_visible = false,
            0x04 => {
                let voice = self
                    .names
                    .pick_voice(args.texts.get(1).cloned(), args.texts.get(2).cloned());
                // In the style of its last number (`Sys04`, `0x432770`).
                let translated = args.translated(0);
                let source = self.names.expand_in(&args.text(0), translated);
                self.history.push(Spoken {
                    speaker: None,
                    text: window::plain(&source, translated),
                    voice,
                    style: args.numbers.last().copied().unwrap_or(1).max(0) as usize,
                    source,
                    translated,
                });
            }
            0x05 => {
                self.speaker = (args.number(0), args.text(0));
                self.speaker_translated = args.translated(0);
            }
            0x12 => self.date = self.names.expand(&args.text(0)),
            0x19 => self.chapter = self.names.expand(&args.text(0)),
            0x15 => eprintln!("note from the script: {}", args.text(0)),
            0x18 => self.history.clear(),
            0x1c => self.see_picture(extras::INSTALLED_WALLPAPER),
            0x1b => {
                self.on_read = false;
                self.update_skipping();
            }
            0x30 => {
                let name = args.text(0);
                if name.is_empty() {
                    self.staged.clear_layers();
                } else {
                    let picture = self.background(&name);
                    self.staged.set_background(picture);
                }
            }
            0x31 => {
                let name = args.text(0);
                if !name.is_empty() {
                    self.require_graphic(&format!("{name}.char"));
                    let n = |i| args.number(i);
                    self.staged.show_character(CharacterState {
                        id: n(2),
                        name,
                        x: n(0),
                        y: n(1),
                        tint: [n(3), n(4), n(5)],
                    });
                }
            }
            0x34 => {
                let values = std::array::from_fn(|i| args.number(i));
                let text = self.names.expand(&args.text(0));
                self.staged.add_label(Label { text, values });
            }
            0x36 => self.staged.clock = Some(args.text(0)),
            0x42 => self.staged.clear(),
            0x45 => {
                let c = |i| args.number(i).clamp(0, 255) as u8;
                self.staged.set_fill([c(0), c(1), c(2)]);
            }
            // `MapSquare` (`0x40aaa0`): 0 copies the board built at start
            // (`0x40a1b0`) over the background; the layers stay. Other
            // values draw one 60 × 60 key of the typing game
            // (`0x40aad0`), which no script asks for.
            0x98 => match args.number(0) {
                0 => {
                    let (background, veil) = stage::BOARD;
                    let picture = self.background(background);
                    self.require_graphic(&format!("{veil}.char"));
                    self.staged.set_board(picture, veil.to_string());
                }
                n => eprintln!("sys 98 {n}: a key of the typing board, not drawn"),
            },
            // Sound: skipping stops the effect or voice instead
            // (`0x424e50`).
            0x60 => {
                let name = args.text(0);
                if self.skipping {
                    self.cue(Audio::StopSound);
                } else if self.require_sound(&format!("{name}.ADPS")) {
                    let looping = args.last_number() != 0;
                    self.cue(Audio::Sound { name, looping });
                }
            }
            0x63 => self.cue(Audio::StopSound),
            0x64 => self.cue(Audio::FadeSound(args.last_number())),
            0x70 => self.play_music(args.number(0), args.number(1) != 0),
            0x73 => self.cue(Audio::StopMusic),
            0x74 => self.cue(Audio::FadeMusic(args.last_number())),
            0x80 => {
                let who = usize::try_from(args.number(0))
                    .ok()
                    .filter(|w| (3..=20).contains(w))
                    .unwrap_or(OTHER_VOICES);
                if self.voices[who] {
                    let voice = self
                        .names
                        .pick_voice(args.texts.first().cloned(), args.texts.get(1).cloned());
                    if self.skipping {
                        self.cue(Audio::StopVoice);
                    } else if let Some(voice) = voice
                        && self.has_voice(&voice)
                    {
                        self.cue(Audio::Voice(voice));
                    }
                }
            }
            0x83 => self.cue(Audio::StopVoice),
            0x89 => {
                if let Some((who, name)) = stage::calendar_voice(args.number(0), args.number(1))
                    && self.voices.get(who).copied().unwrap_or(true)
                {
                    if self.skipping {
                        self.cue(Audio::StopSound);
                    } else if self.require_sound(&format!("{name}.ADPS")) {
                        self.cue(Audio::Sound {
                            name,
                            looping: false,
                        });
                    }
                }
            }
            _ => {}
        }
    }
}

impl Host for Engine {
    fn sys(&mut self, vm: &mut Machine, number: u8, values: &[Value]) -> Control {
        let args = Args::read(vm, values);
        let var = args.variable();
        let one = |v: Option<u16>| v.into_iter().collect::<Vec<_>>();
        match number {
            0x01 => return self.message(vm, 0),
            0xe8 => return self.message(vm, 1),
            0xea => return self.message(vm, 2),
            0xec..=0xef => return self.message(vm, number - 0xec + 3),
            0xb4..=0xb6 => return self.message(vm, number - 0xb4 + 7),
            0x0a => {
                vm.take_log_values();
                self.speaker.0 = 1;
            }
            0x07 => return self.choice(vm, 0, &args),
            0x09 => return self.choice(vm, 1, &args),
            0x10 => return self.goto(vm, &args.text(0)),
            0x11 => {
                vm.clear_variables(GAME_VARIABLES_END);
                self.history_mode = 0;
            }
            0x1a => return self.ask(Request::Quit, Vec::new()),
            0x17 => return self.ask(Request::Names, Vec::new()),
            0xe1 => return self.ask(Request::LoadScreen, Vec::new()),
            0xf4 => return self.ask(Request::DisplaySettings, Vec::new()),
            0x35 => return self.ask(Request::Movie(args.text(0)), Vec::new()),
            0xd3 => {
                self.play_music(args.number(1), false);
                for file in crate::roll::files() {
                    self.require_graphic(&file);
                }
                for n in 0..crate::roll::PAGES + 4 {
                    self.see_picture(&crate::roll::picture_file(n));
                }
                let seen = args.number(0) != 0;
                return self.ask(Request::StaffRoll { seen }, Vec::new());
            }
            0x20 => return self.ask(Request::Pause(Pause::Click), Vec::new()),
            0x33 => return self.popup(&args),
            0x21 => {
                let ms = args.last_number().max(0) as u32;
                if ms > 0 && !self.skipping {
                    return self.ask(Request::Pause(Pause::Time(ms)), Vec::new());
                }
            }
            0x40 => return self.transition(args.number(0), args.number(1), args.number(2)),
            // The work buffer is copied to the screen (`0x4338e0`).
            0x41 => self.show_staged(),
            0x79 => {
                let (command, value) = (args.number(0), args.number(1));
                let started = self.staged.sanm_command(command, value);
                // The switches are the engine's, not the work buffer's:
                // `UpdateSanmScene` reads them on its next tick.
                if command != 0 {
                    self.shown.sanm_command(command, value);
                }
                if let Some((kind, mode, speed)) = started {
                    self.require_graphic(&format!("{}.crgb", stage::SANM_BACKGROUND));
                    return self.transition(kind, mode, speed);
                }
            }
            0x65 => return self.ask(Request::Pause(Pause::Sound), Vec::new()),
            0x75 => return self.ask(Request::Pause(Pause::Music), Vec::new()),
            0x85 => return self.ask(Request::Pause(Pause::Voice), Vec::new()),

            // Screens that answer into one variable, reading its value or
            // the last number.
            0xd5 => {
                self.store_system();
                self.history_mode = 0;
                let how = args.last_number();
                return self.screen(Screen::Title { how }, one(var));
            }
            0x7a..=0x7c => {
                let current = var.map_or(0, |v| vm.variable(self, v));
                let screen = match number {
                    0x7a => Screen::CategoryMenu { current },
                    0x7b => Screen::StartMenu { current },
                    _ => Screen::ToggleMenu { mask: current },
                };
                return self.screen(screen, one(var));
            }
            0x54 => {
                self.store_system();
                let fade = args.last_number();
                return self.screen(Screen::QuizTitle { fade }, one(var));
            }
            0x55 => {
                let screen = Screen::QuizOpponents {
                    fade: args.number(0),
                    mask: i32::from(args.numbers.get(1).map_or(0, |&n| n as u16)),
                };
                return self.screen(screen, one(var));
            }
            0x56 => {
                let fade = args.number(0);
                return self.screen(Screen::QuizContinue { fade }, one(var));
            }
            0x57 => {
                let fade = args.raw(0);
                return self.screen(Screen::QuizOptions { fade }, Vec::new());
            }
            0x78 => {
                let value = args.number(0);
                return self.screen(Screen::TypingContinue { value }, one(var));
            }
            0x9a => {
                let value = args.raw(0);
                return self.screen(Screen::TypingOptions { value }, Vec::new());
            }
            0x96 => {
                self.store_system();
                let screen = Screen::PcMenu {
                    first: args.number(0),
                    set: args.number(1),
                };
                return self.screen(screen, one(var));
            }
            0x9f => {
                let screen = Screen::PcSubmenu {
                    current: args.number(0),
                    set: args.number(1),
                    page: args.number(2),
                };
                return self.screen(screen, one(var));
            }
            0x50 => {
                // Seven values around the result variable (the fourth).
                let r = |i| args.raw(i);
                let result: Vec<u16> = args.raw.get(3).copied().into_iter().collect();
                let category = r(1);
                self.quiz.count += 1;
                let Some(i) = self.quiz.pick(category) else {
                    // No question: right, with nothing shown.
                    for &v in &result {
                        vm.set_variable(self, v, 0);
                    }
                    return Control::Continue;
                };
                let count = r(0).clamp(1, 4) as usize;
                let question = &self.quiz.questions[i];
                let (text, answers) = (question.text.clone(), question.answers.clone());
                let correct = question.correct.clamp(1, 4) as usize;
                let (slots, correct) = self.quiz.shuffle(count, correct);
                let round = Round {
                    number: self.quiz.count,
                    category,
                    question: text,
                    answers: slots.iter().map(|&a| answers[a - 1].clone()).collect(),
                    correct,
                    tick_ms: r(2).max(1) as u64,
                    lives: r(5),
                    norma: r(6),
                    continues: r(7),
                    level: self.options.quiz_level,
                    voiced: self.voices[quiz_voice_switch(category)],
                };
                return self.screen(Screen::QuizRound(round), result);
            }
            0x90 => {
                let r = |i| args.raw(i);
                let (result, a, b) = (r(3) as u16, r(4) as u16, r(5) as u16);
                let category = r(1);
                let Some(i) = self.typing.pick(category, &mut self.quiz) else {
                    // No word (`0x43f910` reports it): 0 at once.
                    vm.set_variable(self, result, 0);
                    return Control::Continue;
                };
                let [input, level, _] = self.options.typing;
                let flipped = matches!(category, 9 | 0x20) && level > 1;
                let word = &self.typing.words[i];
                let word = TypingWord {
                    text: word.text.clone(),
                    translated: word.translated,
                    voice: word.voice.clone(),
                    kind: r(0),
                    category,
                    speed: r(2),
                    gauges: (vm.variable(self, a), vm.variable(self, b)),
                    lesson: r(6),
                    mode: if flipped {
                        i32::from(input == 0)
                    } else {
                        input
                    },
                    flipped,
                    level,
                    voiced: self.voices[typing_voice_switch(category)],
                };
                return self.screen(Screen::TypingRound(word), vec![result, a, b]);
            }
            0x94 => {
                let (left, right) = (args.number(0), args.number(1));
                let screen = Screen::TypingVersus {
                    left,
                    right,
                    pictures: typing::versus_pictures(left, right, self.characters[3] != 0),
                };
                return self.screen(screen, Vec::new());
            }
            0x9c | 0x7d => {
                let values: Vec<i32> = (0..args.raw.len()).map(|i| args.raw(i)).collect();
                // A first value of 3 shows nothing (`0x430e20`, `0x430e80`).
                if values.first() == Some(&3) {
                    return Control::Continue;
                }
                let sheet = if number == 0x9c {
                    let level = self.options.typing[1];
                    let (sheet, total) = typing_score::round(&values, self.typing.results(), level);
                    self.typing.scores.push(total);
                    sheet
                } else {
                    let sheet = typing_score::total(&self.typing.scores);
                    self.typing.scores.clear();
                    sheet
                };
                return self.screen(Screen::Score(sheet), Vec::new());
            }

            // The quiz table.
            0x51 => {
                if self.quiz.questions.len() < QUIZ_SIZE {
                    let t = |i| args.text(i);
                    self.quiz.questions.push(Question {
                        category: args.number(0),
                        text: t(0),
                        answers: [t(1), t(2), t(3), t(4)],
                        correct: args.number(1),
                        asked: false,
                    });
                }
            }
            0x53 => self.quiz.questions.clear(),
            0x52 => self.quiz.questions.iter_mut().for_each(|q| q.asked = false),
            0x58 => self.quiz.count = 0,

            // The typing table.
            0x91 => {
                if self.typing.words.len() < TYPING_SIZE {
                    self.typing.words.push(Word {
                        category: args.number(0),
                        text: args.text(0),
                        translated: args.translated(0),
                        voice: args.text(1),
                        used: false,
                    });
                }
            }
            0x97 => self.typing.words.clear(),
            0x92 => self.typing.words.iter_mut().for_each(|w| w.used = false),
            0x9e => self.typing.scores.clear(),
            0x9b => self.typing.clear_results(),

            0xd8 => {
                self.history_mode = args.numbers.last().copied().unwrap_or(values.len() as i32);
                if self.history_mode == 0 {
                    self.history.clear();
                }
            }
            0x9d => self.auto_advance = args.number(0),
            // Drawn on the screen (`DrawTypingGauge` `0x40b820`); a value
            // out of 0–51 draws nothing.
            0x93 => {
                let (flags, value) = (args.number(0), args.number(1));
                if typing::gauge_picture(value).is_some() {
                    for x in typing::gauge_places(flags) {
                        self.shown.add_gauge(x, value);
                    }
                }
            }
            // `TypingVersus(1, …)`: the VS pictures into the work buffer.
            0x95 => {
                let (left, right) = (args.number(0), args.number(1));
                let switch = self.characters[3] != 0;
                self.staged.versus = Some(typing::versus_pictures(left, right, switch));
            }

            0x03..=0x05
            | 0x12..=0x15
            | 0x18
            | 0x19
            | 0x1b
            | 0x1c
            | 0x30..=0x32
            | 0x34
            | 0x36
            | 0x42
            | 0x45
            | 0x60
            | 0x63
            | 0x64
            | 0x70
            | 0x73
            | 0x74
            | 0x80
            | 0x83
            | 0x89
            | 0x98
            | 0xa1
            | 0xb1
            | 0xc1 => self.present(number, &args),

            other => self.report_unknown(other),
        }
        Control::Continue
    }

    fn engine_variable(&mut self, id: u16) -> i32 {
        self.flag(id)
    }

    fn set_engine_variable(&mut self, id: u16, value: i32) {
        self.system.set_flag(usize::from(id), value);
    }
}

/// The script machine with the engine.
pub struct Game {
    pub vm: Machine,
    pub engine: Engine,
}

impl Game {
    /// Loads the libraries and starts `start.obj`, as `pleasure.exe`
    /// does.
    pub fn new(root: &Path) -> Result<Self, BackendError> {
        Self::with_assets(Assets::open(root)?)
    }

    /// Starts over from `start.obj` with the same packs, so the
    /// translation in use and the pictures read stay.
    pub fn restart(&mut self, root: &Path) -> Result<(), BackendError> {
        let assets = std::mem::replace(&mut self.engine.assets, Assets::open(root)?);
        *self = Self::with_assets(assets)?;
        Ok(())
    }

    fn with_assets(mut assets: Assets) -> Result<Self, BackendError> {
        let mut vm = Machine::new();
        let mut loaded = Vec::new();
        for name in LIBRARIES {
            let script = assets.script(name)?;
            loaded.push((script.id, name));
            vm.load_library(script);
        }
        let start = assets.script(START)?;
        loaded.push((start.id, START));
        vm.start(start);
        let mut engine = Engine::new(assets);
        for (id, name) in loaded {
            engine.loaded(id, name);
        }
        engine.visited.push(START.to_string());
        Ok(Self { vm, engine })
    }

    /// Runs script `name` (with or without `.obj`) instead of the one
    /// running, as `sys 10` does.
    pub fn goto(&mut self, name: &str) -> Result<(), BackendError> {
        let script = self.engine.assets.script(name)?;
        self.engine.loaded(script.id, name);
        let mut name = name.to_ascii_lowercase();
        if !name.ends_with(".obj") {
            name.push_str(".obj");
        }
        self.engine.visited.push(name);
        self.vm.start(script);
        Ok(())
    }

    /// Runs until the engine waits for something.
    pub fn run(&mut self) -> &Request {
        self.engine.request = None;
        let status = self.vm.run(&mut self.engine, STEP_BUDGET);
        let ended = match status {
            Status::Yielded => None,
            Status::Halted => Some("the script ended".to_string()),
            Status::Running => Some("the script runs without stopping".to_string()),
            Status::Error(e) => Some(e),
        };
        if let Some(reason) = ended {
            self.engine.request = Some(Request::Ended(reason));
        }
        self.engine
            .request
            .as_ref()
            .expect("a yield always leaves a request")
    }

    /// Answers the request: the values go into its variables, in order
    /// (extra values are ignored, missing ones leave the variable as it
    /// is).
    pub fn answer(&mut self, values: &[i32]) {
        let variables = std::mem::take(&mut self.engine.pending);
        for (&variable, &value) in variables.iter().zip(values) {
            self.vm.set_variable(&mut self.engine, variable, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Option<Game> {
        let dir = std::env::var_os("PBOX_GAME_DIR")?;
        Some(Game::new(Path::new(&dir)).unwrap())
    }

    #[test]
    fn arguments_are_split_by_kind() {
        let vm = Machine::new();
        let values = [
            Value::new(0, 0, 0xFFFF),
            Value::new(0, 1, 0x3065),
            Value::new(0, 0, 7),
        ];
        let args = Args::read(&vm, &values);
        assert_eq!(args.numbers, [-1, 7]);
        assert_eq!(args.variables, [0x3065]);
        assert_eq!(args.raw, [0xFFFF, 0x3065, 7]);
        assert_eq!(args.variable(), Some(0x3065));
        assert_eq!(args.last_number(), 7);
    }

    fn quiz(questions: &[(i32, i32)]) -> Quiz {
        let mut quiz = Quiz {
            seed: 7,
            ..Quiz::default()
        };
        for (i, &(category, correct)) in questions.iter().enumerate() {
            quiz.questions.push(Question {
                category,
                text: format!("q{i}"),
                answers: ["a", "b", "c", "d"].map(String::from),
                correct,
                asked: false,
            });
        }
        quiz
    }

    #[test]
    fn the_quiz_asks_each_question_once_round() {
        let mut quiz = quiz(&[(10, 1), (11, 1), (10, 2), (10, 3), (11, 4)]);
        let mut asked: Vec<usize> = (0..3).map(|_| quiz.pick(10).unwrap()).collect();
        asked.sort();
        assert_eq!(asked, [0, 2, 3]);
        // All asked: they are all free again.
        assert!(matches!(quiz.pick(10), Some(0 | 2 | 3)));
        assert_eq!(quiz.questions.iter().filter(|q| q.asked).count(), 1);
        assert_eq!(quiz.pick(12), None);
    }

    #[test]
    fn the_quiz_puts_the_answer_in_a_slot() {
        let mut quiz = quiz(&[]);
        for count in [3, 4] {
            for correct in 1..=4 {
                let (slots, slot) = quiz.shuffle(count, correct);
                assert_eq!(slots.len(), count);
                assert_eq!(slots[slot - 1], correct);
                let mut sorted = slots.clone();
                sorted.sort();
                sorted.dedup();
                assert_eq!(sorted.len(), count, "{slots:?}");
                assert!(slots.iter().all(|a| (1..=4).contains(a)));
            }
        }
    }

    #[test]
    fn the_quiz_voices_go_round_their_kind() {
        let mut quiz = quiz(&[]);
        assert_eq!(quiz.voice(10, 0), Some("VG0320000"));
        let mut half: Vec<&str> = (0..5).map(|_| quiz.voice(11, 1).unwrap()).collect();
        half.sort();
        half.dedup();
        assert_eq!(half.len(), 5);
        assert!(half.iter().all(|v| v.starts_with("VK")));
        assert!(quiz.voice(11, 1).is_some());
        assert_eq!(quiz.voice(4, 0), None);
        assert_eq!(quiz_voice_switch(0x20), 9);
        assert_eq!(quiz_voice_switch(2), VOICE_SWITCHES - 1);
    }

    fn word(category: i32, text: &str) -> Word {
        Word {
            category,
            text: text.into(),
            translated: false,
            voice: format!("V{text}"),
            used: false,
        }
    }

    #[test]
    fn typing_words_are_picked_once_round() {
        let mut quiz = quiz(&[]);
        let mut typing = Typing {
            words: vec![word(3, "a"), word(9, "b"), word(3, "c"), word(0x13, "d")],
            ..Typing::default()
        };
        let mut picked: Vec<usize> = (0..2).map(|_| typing.pick(3, &mut quiz).unwrap()).collect();
        picked.sort();
        assert_eq!(picked, [0, 2]);
        // All used: every word is free again.
        assert!(matches!(typing.pick(3, &mut quiz), Some(0 | 2)));
        assert_eq!(typing.words.iter().filter(|w| w.used).count(), 1);
        // 0x21 reads the words of 0x13.
        assert_eq!(typing.pick(0x21, &mut quiz), Some(3));
        assert_eq!(typing.pick(4, &mut quiz), None);
    }

    #[test]
    fn pick_lists_hold_a_hundred() {
        assert_eq!(pick_slots(0..99), (0..99).collect::<Vec<_>>());
        assert!(pick_slots(0..100).is_empty());
        assert_eq!(pick_slots(0..102), [100, 101]);
    }

    #[test]
    fn typing_remarks_go_round_their_kind() {
        let mut quiz = quiz(&[]);
        let mut typing = Typing::default();
        let mut said: Vec<&str> = (0..5)
            .map(|_| typing.remark(3, 0, &mut quiz).unwrap())
            .collect();
        said.sort();
        assert_eq!(
            said,
            [
                "V30560000",
                "V30560002",
                "V30560004",
                "V30560006",
                "V31560008"
            ]
        );
        assert!(typing.remark(3, 0, &mut quiz).is_some());
        assert_eq!(typing.remark(2, 0, &mut quiz), None);
    }

    #[test]
    fn typing_records_keep_the_last_forty() {
        let record = |answer| Record {
            ms: 0,
            key_misses: Vec::new(),
            misses: 0,
            steps_left: 0,
            right: 0,
            guide_keys: 0,
            answer,
        };
        let mut typing = Typing::default();
        for answer in 0..42 {
            typing.keep(record(answer));
        }
        assert_eq!(typing.records.len(), 40);
        assert_eq!(
            (typing.records[0].answer, typing.records[1].answer),
            (40, 41)
        );
        assert_eq!(typing.records[2].answer, 2);
        // The sheet reads the places before the next one.
        assert_eq!(typing.results().len(), 2);
        // `sys 9b`: the next round goes first, the rest stay.
        typing.clear_results();
        assert!(typing.results().is_empty());
        typing.keep(record(7));
        let answers: Vec<i32> = typing.results().iter().map(|r| r.answer).collect();
        assert_eq!((answers, typing.records.len()), (vec![7], 40));
    }

    #[test]
    fn a_typing_round_takes_its_word() {
        let Some(mut game) = game() else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let e = &mut game.engine;
        e.quiz.seed = 7;
        e.typing.words = vec![word(9, "<漢:かん>")];
        let mut vm = Machine::new();
        vm.set_variable(e, 0x3001, 4);
        vm.set_variable(e, 0x3002, 5);
        let (n, v) = (|x| Value::new(0, 0, x), |x| Value::new(0, 1, x));
        let values = [n(1), n(9), n(100), v(0x3000), v(0x3001), v(0x3002), n(0)];
        for (level, flipped) in [(1, false), (2, true)] {
            e.options.typing = [0, level, 0];
            e.voices[9] = false;
            e.sys(&mut vm, 0x90, &values);
            let Some(Request::Screen {
                screen: Screen::TypingRound(word),
                variables,
            }) = e.request().cloned()
            else {
                panic!("{:?}", e.request());
            };
            assert_eq!(variables, [0x3000, 0x3001, 0x3002]);
            assert_eq!(
                (word.text.as_str(), word.voice.as_str()),
                ("<漢:かん>", "V<漢:かん>")
            );
            assert_eq!(
                (word.kind, word.category, word.speed, word.lesson),
                (1, 9, 100, 0)
            );
            assert_eq!(word.gauges, (4, 5));
            assert_eq!(
                (word.level, word.flipped, word.mode),
                (level, flipped, i32::from(flipped))
            );
            assert!(!word.voiced);
            e.request = None;
            e.pending.clear();
        }
        // No word of the category: 0 at once.
        e.sys(
            &mut vm,
            0x90,
            &[n(1), n(4), n(100), v(0x3000), v(0x3001), v(0x3002), n(0)],
        );
        assert!(e.request().is_none());
        assert_eq!(vm.variable(e, 0x3000), 0);
    }

    #[test]
    fn engine_variables_follow_get_flag() {
        let Some(mut game) = game() else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let e = &mut game.engine;
        for (hour, part) in [(4, 0), (5, 1), (10, 1), (11, 2), (17, 2), (18, 3), (23, 3)] {
            e.hour = Some(hour);
            assert_eq!(e.flag(0x14), part, "hour {hour}");
        }
        assert_eq!(e.flag(0x00), 0);
        e.set_engine_variable(0x79e, 1);
        assert_eq!(e.flag(0x00), 1);
        e.set_engine_variable(0x7bc, 1);
        assert_eq!(e.flag(0x00), 2);
        // Ids with a computed value do not read the stored flag.
        e.set_engine_variable(0x11, 5);
        assert_eq!(e.flag(0x11), 0);
        e.options.quiz_ponpon = 1;
        assert_eq!(e.flag(0x11), 1);
        e.options.quiz_level = 2;
        assert_eq!(e.flag(0x13), 2);
        e.set_engine_variable(0x24, 1);
        assert_eq!(e.flag(0x24), 1);
    }

    /// The INI's character switches and minigame options reach the
    /// engine variables; slots past 0x16 take character 21's switch.
    #[test]
    fn settings_come_from_the_ini() {
        let Some(mut game) = game() else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let ini = "[OverflowADV2]\nChar00_Voice=0\nChar03_Hr=1\nChar04_Voice=1\n\
                   Char09_Hr=1\nChar21_Hr=1\nQuizLV=2\nQuizCont=5\nPonPonMode=1\n\
                   CahterMode=1\nCahterLV=4\nCahterCont=7\n";
        let e = &mut game.engine;
        e.apply_settings(&Settings::parse(ini));
        assert_eq!((e.voices[0], e.voices[4], e.voices[5]), (false, true, true));
        assert_eq!((e.flag(0x01), e.flag(0x0d), e.flag(0x0e)), (1, 1, 0));
        assert_eq!(
            (e.characters[0x16], e.characters[0x17], e.characters[0x2d]),
            (0, 1, 1)
        );
        assert_eq!((e.flag(0x13), e.flag(0x12), e.flag(0x11)), (2, 5, 1));
        assert_eq!((e.flag(0x0f), e.flag(0x25), e.flag(0x10)), (1, 4, 7));
    }

    /// A scene shown is recorded when it is an event picture of the
    /// gallery, as it is on screen: an `h` layer replaces the plain one.
    #[test]
    fn shown_event_pictures_are_seen() {
        let Some(mut game) = game() else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let e = &mut game.engine;
        let layer = |name: &str| CharacterState {
            id: 0,
            name: name.to_string(),
            x: 0,
            y: 0,
            tint: [256; 3],
        };
        e.staged.set_background("maya04_0".into());
        e.staged.show_character(layer("maya04_1"));
        e.staged.show_character(layer("maya04h_1"));
        e.show_staged();
        assert!(e.pictures.seen("maya04h_1"));
        assert!(!e.pictures.seen("maya04_1"));
        e.staged.set_background("midori".into());
        e.show_staged();
        assert!(e.pictures.seen("midori") && !e.pictures.seen("midorih"));
        e.staged.set_background("bgsc03_0".into());
        e.show_staged();
        assert!(!e.pictures.seen("bgsc03_0"));
    }

    #[test]
    fn boots_into_the_greeting() {
        let Some(mut game) = game() else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        game.engine.hour = Some(12);
        let mut messages = 0;
        loop {
            match game.run().clone() {
                Request::Message(m) => {
                    assert_eq!(m.style, 2);
                    assert!(m.voice.is_some_and(|v| v.starts_with('V')));
                    assert!(!m.text.contains('$'), "{}", m.text);
                    let scene = game.engine.scene();
                    assert!(scene.background.is_some() || scene.fill.is_some());
                    assert!(game.engine.window_visible);
                    messages += 1;
                }
                Request::Screen { screen, variables } => {
                    assert_eq!(screen, Screen::StartMenu { current: 1 });
                    assert_eq!(variables.len(), 1);
                    break;
                }
                Request::Pause(_) => {}
                other => panic!("{other:?}"),
            }
        }
        assert!(messages > 0);
    }
}
