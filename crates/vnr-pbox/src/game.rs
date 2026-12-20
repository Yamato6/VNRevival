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
//! | `0a` | `0x431de0` | the logged text is dropped |
//! | `07`, `09` | `0x432530`, `0x432430` | [`Request::Choice`] (style 0, 1); 1-based answer into the variable |
//! | `10` | `0x432e50` | continue in another script |
//! | `11` | `0x430a90` | clear the game variables (ids below `0x4000`) |
//! | `1a` | `0x430ae0` | [`Request::Quit`] |
//! | `17` | `0x430a60` | [`Request::Names`] (the hero's name dialog) |
//! | `e1` | `0x4318f0` | [`Request::LoadScreen`] (posts command `0xbba`) |
//! | `f4` | `0x431300` | [`Request::DisplaySettings`] |
//! | `35` | `0x4342d0` | [`Request::Movie`] |
//! | `d3` | `0x431820` | [`Request::StaffRoll`] (heroine, music track) |
//! | `20`, `21`, `40`, `65`, `75`, `85` | `0x432c40`, `0x432cb0`, `0x433910`, `0x433bd0`, `0x434200`, `0x434180` | [`Request::Pause`]: a click, a time, a transition, the end of a sound, the music, a voice |
//! | `d5`, `7a`, `7b`, `7c`, `54`–`57`, `78`, `96`, `9a`, `9f`, `50`, `90`, `94`, `9c`, `7d` | see [`Screen`] | [`Request::Screen`]; the answer goes into the handler's variables |
//! | `51`, `52`, `53`, `58` | `0x4310a0`, `0x431070`, `0x431080`, `0x431090` | the quiz table ([`Quiz`]) |
//! | `91`, `92`, `97`, `9b`, `9e` | `0x431660`, `0x431640`, `0x431650`, `0x430f30`, `0x430f40` | the typing table ([`Typing`]) |
//! | `d8` | `0x431880` | history mode; 0 also clears the history |
//! | `1b` | `0x430bd0` | stop skipping |
//! | `9d` | `0x4314e0` | auto advance of the minigames (kept) |
//! | `15` | `0x432710` | note from the script, printed on stderr |
//! | `03`–`05`, `12`–`14`, `18`, `19`, `1c`, `30`–`34`, `36`, `41`, `42`, `45`, `60`, `63`, `64`, `70`, `73`, `74`, `79`, `80`, `83`, `89`, `93`, `95`, `98`, `a1`, `b1`, `c1` | | scene, sound and text state ([`Engine::present`]); nothing waits on them |
//!
//! The other registered numbers (`02`, `08`, `16`, `22`, `23`, `61`,
//! `62`, `84`, `88`, `99`, `a0`, `a2`–`a4`, `b0`, `b2`, `b3`, `c0`, `c2`,
//! `c3`, `d0`–`d2`, `d4`, `d6`, `d7`, `e0`, `e2`, `e9`, `eb`, `f0`–`f3`)
//! are never called by the game's scripts; a call is reported once on
//! stderr, as is a number outside the table.
//!
//! Engine variables (`0x5000`–`0x5FFF`) are `GetFlag` (`0x4171a0`) and
//! `SetFlag` (`0x417180`): 4096 flags, except that reading ids `0x00`–
//! `0x25` computes them from the engine's state ([`Engine::flag`]).

use std::collections::BTreeSet;
use std::path::Path;

use chrono::Timelike;
use vnr_adv2::assets::Assets;
use vnr_adv2::vm::{Control, Host, Kind, Machine, Status, Value};
use vnr_core::BackendError;

/// Scripts loaded for their functions, in the order `pleasure.exe` loads
/// them, then the script it starts.
pub const LIBRARIES: [&str; 2] = ["sub.obj", "pbox.obj"];
pub const START: &str = "start.obj";

/// Game variables cleared by `sys 11` (`0x4038e0` clears `0x4000` words).
const GAME_VARIABLES_END: u16 = 0x4000;
/// Number of flags behind the engine variables.
const FLAGS: usize = 0x1000;
/// Instructions run per [`Game::run`] call before giving up.
const STEP_BUDGET: usize = 1_000_000;
/// Most questions the quiz table holds (`AddQuizQuestion`).
const QUIZ_SIZE: usize = 1000;
/// Most words the typing table holds (`AddTypingWord`).
const TYPING_SIZE: usize = 700;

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
                }
                Kind::Other(_) => {}
            }
        }
        out
    }

    fn number(&self, i: usize) -> i32 {
        self.numbers.get(i).copied().unwrap_or(0)
    }

    fn text(&self, i: usize) -> String {
        self.texts.get(i).cloned().unwrap_or_default()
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

/// A message to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Window style (`SetMessageWindowStyle`, `0x4243d0`).
    pub style: u8,
    /// Speaker set by `sys 05` (style, name).
    pub speaker: (i32, String),
    pub text: String,
    /// The voice file: the pool entry after the text.
    pub voice: Option<String>,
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
    /// `55` (`QuizOpponentMenu`, `0x434e50`): 1–9, 10 exit; bit *n* of
    /// `mask` greys out entry *n* + 1.
    QuizOpponents { fade: i32, mask: i32 },
    /// `56` (`QuizContinue`, `0x435e40`): 1 yes, 2 no.
    QuizContinue { fade: i32 },
    /// `57` (`QuizOptions`, `0x434390`); no answer.
    QuizOptions { fade: i32 },
    /// `50` (`QuizRound`, `0x436310`): one question; 1 right, 0 wrong.
    /// `values` are the seven numbers passed besides the variable.
    QuizRound { values: [i32; 7] },
    /// `90` (`TypingRound`): one word. The answer is the result, then
    /// the two values it updates (given here as they are).
    TypingRound {
        values: [i32; 4],
        gauges: (i32, i32),
    },
    /// `78` (`TypingContinue`, `0x40fb30`): 1 yes, 2 no.
    TypingContinue { value: i32 },
    /// `9a` (`0x42e400`): the typing game's options; no answer.
    TypingOptions { value: i32 },
    /// `96` (`PcMenu`, `0x42f0b0`): 1-based pick.
    PcMenu { value: i32, screen: i32 },
    /// `9f` (`PcSubmenu`, `0x42fe40`): 1-based pick.
    PcSubmenu { value: i32, screen: i32, extra: i32 },
    /// `94` (`0x40b450`): the VS screen, animated; no answer.
    TypingVersus { left: i32, right: i32 },
    /// `9c` (`0x40cfa0`): a round's score sheet; no answer.
    RoundScore { values: Vec<i32> },
    /// `7d` (`0x40cea0`): the total score; no answer.
    TotalScore { values: Vec<i32> },
}

/// What the engine waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Message(Message),
    /// The logged options; the 1-based pick goes into `variable`.
    Choice {
        style: u8,
        options: Vec<String>,
        variable: Option<u16>,
    },
    Pause(Pause),
    Screen {
        screen: Screen,
        variables: Vec<u16>,
    },
    Movie(String),
    StaffRoll {
        heroine: i32,
        track: i32,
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
}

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
#[derive(Debug, Default, Clone)]
pub struct Quiz {
    pub questions: Vec<Question>,
    /// Questions asked since `sys 58`.
    pub count: i32,
}

/// A word of the typing game (`sys 91`): kanji with `<漢字:かな>` ruby.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub category: i32,
    pub text: String,
    pub voice: String,
    pub used: bool,
}

/// The typing table and score list.
#[derive(Debug, Default, Clone)]
pub struct Typing {
    pub words: Vec<Word>,
    /// Totals added by the round score sheets (`sys 9c`).
    pub scores: Vec<i32>,
}

/// The minigames' options, kept in engine globals and read back as
/// engine variables.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MinigameOptions {
    /// `0x153cb5e`, variable `0x11`: monkey, human, new type.
    pub quiz_level: i32,
    /// `0x153cb5a`, variable `0x12`: continues.
    pub quiz_continues: i32,
    /// `0x153cb56`, variable `0x13`: PONPON mode.
    pub quiz_ponpon: i32,
    /// `0x153cb62`, `0x153cb66`, `0x153cb6a`: variables `0x0f`, `0x25`,
    /// `0x10`.
    pub typing: [i32; 3],
}

/// The engine side of the machine.
pub struct Engine {
    assets: Assets,
    flags: Vec<i32>,
    /// Per-character switches of the settings (`0x015697be`, one word
    /// per character), which pick picture variants.
    pub characters: [i32; 0x2e],
    pub options: MinigameOptions,
    /// The local hour, for variable `0x14`; `None` reads the clock.
    pub hour: Option<u32>,
    /// The input that cut the last transition short (variable `0x02`).
    pub transition_input: i32,
    /// Settings option read as variable `0x15` (`0x153d42a`).
    pub wallpaper_setup: i32,
    pub quiz: Quiz,
    pub typing: Typing,
    speaker: (i32, String),
    /// History recording mode (`sys d8`).
    pub history_mode: i32,
    pub skipping: bool,
    pub auto_advance: i32,
    request: Option<Request>,
    /// Variables the answer of the request goes into.
    pending: Vec<u16>,
    unknown: BTreeSet<u8>,
    /// Scripts started so far, by name, oldest first.
    pub visited: Vec<String>,
}

impl Engine {
    pub fn new(assets: Assets) -> Self {
        Self {
            assets,
            flags: vec![0; FLAGS],
            characters: [0; 0x2e],
            options: MinigameOptions::default(),
            hour: None,
            transition_input: 0,
            wallpaper_setup: 0,
            quiz: Quiz::default(),
            typing: Typing::default(),
            speaker: (0, String::new()),
            history_mode: 0,
            skipping: false,
            auto_advance: 0,
            request: None,
            pending: Vec::new(),
            unknown: BTreeSet::new(),
            visited: Vec::new(),
        }
    }

    /// Engine variable `id` as `GetFlag` (`0x4171a0`) computes it.
    pub fn flag(&self, id: u16) -> i32 {
        let stored = |i: usize| self.flags.get(i).copied().unwrap_or(0);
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
            0x11 => self.options.quiz_level,
            0x12 => self.options.quiz_continues,
            0x13 => self.options.quiz_ponpon,
            0x14 => match self.hour.unwrap_or_else(|| chrono::Local::now().hour()) {
                5..=10 => 1,
                11..=17 => 2,
                18..=23 => 3,
                _ => 0,
            },
            0x15 => self.wallpaper_setup,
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

    fn ask(&mut self, request: Request, variables: Vec<u16>) -> Control {
        self.request = Some(request);
        self.pending = variables;
        Control::Yield
    }

    fn screen(&mut self, screen: Screen, variables: Vec<u16>) -> Control {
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
        let mut voice = None;
        for value in logged {
            if let Some(t) = vm.text(value) {
                text.push_str(&t);
                voice = vm
                    .pool_text(value.script(), value.low().wrapping_add(1))
                    .filter(|v| !v.is_empty())
                    .or(voice);
            }
        }
        if text.trim().is_empty() {
            return Control::Continue;
        }
        let message = Message {
            style,
            speaker: self.speaker.clone(),
            text,
            voice,
        };
        self.ask(Request::Message(message), Vec::new())
    }

    fn choice(&mut self, vm: &mut Machine, style: u8, args: &Args) -> Control {
        let options = vm.take_log();
        let request = Request::Choice {
            style,
            options,
            variable: args.variable(),
        };
        self.ask(request, args.variable().into_iter().collect())
    }

    fn goto(&mut self, vm: &mut Machine, name: &str) -> Control {
        match self.assets.script(name) {
            Ok(script) => {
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

    /// Scene, sound and text functions: they change what is seen or
    /// heard, and the script goes on at once.
    fn present(&mut self, number: u8, args: &Args) {
        match number {
            0x05 => self.speaker = (args.number(0), args.text(0)),
            0x15 => eprintln!("note from the script: {}", args.text(0)),
            0x1b => self.skipping = false,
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
            }
            0x07 => return self.choice(vm, 0, &args),
            0x09 => return self.choice(vm, 1, &args),
            0x10 => return self.goto(vm, &args.text(0)),
            0x11 => vm.clear_variables(GAME_VARIABLES_END),
            0x1a => return self.ask(Request::Quit, Vec::new()),
            0x17 => return self.ask(Request::Names, Vec::new()),
            0xe1 => return self.ask(Request::LoadScreen, Vec::new()),
            0xf4 => return self.ask(Request::DisplaySettings, Vec::new()),
            0x35 => return self.ask(Request::Movie(args.text(0)), Vec::new()),
            0xd3 => {
                let request = Request::StaffRoll {
                    heroine: args.number(0),
                    track: args.number(1),
                };
                return self.ask(request, Vec::new());
            }
            0x20 => return self.ask(Request::Pause(Pause::Click), Vec::new()),
            0x21 => {
                let ms = args.last_number().max(0) as u32;
                if ms > 0 && !self.skipping {
                    return self.ask(Request::Pause(Pause::Time(ms)), Vec::new());
                }
            }
            0x40 => {
                let pause = Pause::Transition {
                    kind: args.number(0),
                    mode: args.number(1),
                    speed: args.number(2),
                };
                return self.ask(Request::Pause(pause), Vec::new());
            }
            0x65 => return self.ask(Request::Pause(Pause::Sound), Vec::new()),
            0x75 => return self.ask(Request::Pause(Pause::Music), Vec::new()),
            0x85 => return self.ask(Request::Pause(Pause::Voice), Vec::new()),

            // Screens that answer into one variable, reading its value or
            // the last number.
            0xd5 => {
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
                let screen = Screen::PcMenu {
                    value: args.number(0),
                    screen: args.number(1),
                };
                return self.screen(screen, one(var));
            }
            0x9f => {
                let screen = Screen::PcSubmenu {
                    value: args.number(0),
                    screen: args.number(1),
                    extra: args.number(2),
                };
                return self.screen(screen, one(var));
            }
            0x50 => {
                // Seven values around the result variable (the fourth).
                let r = |i| args.raw(i);
                let values = [r(0), r(1), r(2), r(4), r(5), r(6), r(7)];
                self.quiz.count += 1;
                let result = args.raw.get(3).copied();
                return self.screen(Screen::QuizRound { values }, result.into_iter().collect());
            }
            0x90 => {
                let r = |i| args.raw(i);
                let (result, a, b) = (r(3) as u16, r(4) as u16, r(5) as u16);
                let gauges = (vm.variable(self, a), vm.variable(self, b));
                let screen = Screen::TypingRound {
                    values: [r(0), r(1), r(2), r(6)],
                    gauges,
                };
                return self.screen(screen, vec![result, a, b]);
            }
            0x94 => {
                let screen = Screen::TypingVersus {
                    left: args.number(0),
                    right: args.number(1),
                };
                return self.screen(screen, Vec::new());
            }
            0x9c | 0x7d => {
                let values: Vec<i32> = (0..args.raw.len()).map(|i| args.raw(i)).collect();
                // A first value of 3 shows nothing (`0x430e20`, `0x430e80`).
                if values.first() == Some(&3) {
                    return Control::Continue;
                }
                if number == 0x9c {
                    return self.screen(Screen::RoundScore { values }, Vec::new());
                }
                return self.screen(Screen::TotalScore { values }, Vec::new());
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
                        voice: args.text(1),
                        used: false,
                    });
                }
            }
            0x97 => self.typing.words.clear(),
            0x92 => self.typing.words.iter_mut().for_each(|w| w.used = false),
            0x9e => self.typing.scores.clear(),
            0x9b => {}

            0xd8 => self.history_mode = args.numbers.last().copied().unwrap_or(values.len() as i32),
            0x9d => self.auto_advance = args.last_number(),

            0x03..=0x05
            | 0x12..=0x15
            | 0x18
            | 0x19
            | 0x1b
            | 0x1c
            | 0x30..=0x34
            | 0x36
            | 0x41
            | 0x42
            | 0x45
            | 0x60
            | 0x63
            | 0x64
            | 0x70
            | 0x73
            | 0x74
            | 0x79
            | 0x80
            | 0x83
            | 0x89
            | 0x93
            | 0x95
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
        if let Some(flag) = self.flags.get_mut(usize::from(id)) {
            *flag = value;
        }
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
        let mut assets = Assets::open(root)?;
        let mut vm = Machine::new();
        for name in LIBRARIES {
            vm.load_library(assets.script(name)?);
        }
        vm.start(assets.script(START)?);
        let mut engine = Engine::new(assets);
        engine.visited.push(START.to_string());
        Ok(Self { vm, engine })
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
        e.options.quiz_level = 2;
        assert_eq!(e.flag(0x11), 2);
        e.set_engine_variable(0x24, 1);
        assert_eq!(e.flag(0x24), 1);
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
