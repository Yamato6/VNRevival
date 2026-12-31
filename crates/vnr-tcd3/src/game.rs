//! 果てしなく青い running on the script machine.
//!
//! [`Game`] runs the program from `INIT` as `AO_VO.exe` does (`Vm_Run`,
//! `0x416090`, and `Vm_Frame`, `0x416b50`): the machine runs the commands
//! that only change state, and stops on the others, which [`Engine`]
//! carries out and, for those that take time, waits for in a [`Mode`] (the
//! original's state at `0x520210`). Each command is checked against its
//! handler as `FORMATS.md` documents it.
//!
//! The message windows, their text and the choices are the original's
//! ([`crate::window`]) while the text fits them and high contrast is off;
//! otherwise the text goes into a box that fits it.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use topcat_tcd3::script::Record;
use topcat_tcd3::text::{self as tcd3_text, Applied, DialogueMessage, Role, Translation};
use vnr_core::mods::{self, ModEntry};
use vnr_core::saves::Slots;
use vnr_core::ui::Surface;
use vnr_core::{
    BackendError, Canvas, Clip, Color, FPS, Font, FontChoice, FontFamily, Frame, GalleryEntry,
    GameOption, HistoryEntry, InputEvent, Key, Language, MouseButton, Outline, ReplayScene,
    SaveData, Session, SessionEvent, Settings as PlayerSettings, Sprite, Start, TextStyle, Track,
};

use crate::assets::Assets;
use crate::cockpit::{self, Button};
use crate::config::{self, Config, Options};
use crate::extras::{self, Extras};
use crate::movie::{self, Movie};
use crate::omake::{self, Omake};
use crate::options::GameOptions;
use crate::rec::{self, Rec};
use crate::scene::{self, Content, DEFAULT_Z, FADE_STEPS, HEIGHT, OO_STEPS, Place, Scene, WIDTH};
use crate::screens::{self, Action, Title};
use crate::sl::{self, SaveLoad};
use crate::sound::{self, Playing, Sound, VOICE};
use crate::system::System;
use crate::text::{self, NARRATION, Page, Part, Wait};
use crate::vm::{Choice, Machine, Pc, Program, Step, Value};
use crate::window::{self, Look, Ui};

const SAVE_VERSION: u32 = 1;
const HISTORY_LIMIT: usize = 300;
/// Records the machine may run in one frame before it yields.
const STEPS_PER_FRAME: usize = 2000;

/// Opcodes and subcodes of the engine commands.
mod op {
    pub const GL: u16 = 1;
    pub const CL: u16 = 2;
    pub const CF: u16 = 3;
    pub const END: u16 = 5;
    pub const SOUND: u16 = 6;
    pub const SOUND_STOP: u16 = 7;
    pub const SC: u16 = 10;
    pub const WAIT: u16 = 14;
    pub const EFFECT: u16 = 16;
    pub const KEY: u16 = 17;
    pub const REQ: u16 = 20;
    pub const MODE: u16 = 21;
    pub const TITLE: u16 = 26;
}

/// The `END` numbers that go back to the title (`Cmd_END`, `0x412e20`)
/// without recording anything.
const TO_TITLE: [i32; 3] = [998, 999, 9999];

/// Where the seasons after the first start (`0x4593b0`); the first goes on
/// from the `REQ` of `INIT`.
const SEASON_LABELS: [&str; 7] = [
    "",
    "",
    "S2-R0-00-A",
    "S3-R0-00-A",
    "S4-R0-00-A",
    "S5-R0-00-A",
    "S7-R0-00-A",
];

/// The title's music (`Snd_Play` slot 8, looping).
const TITLE_MUSIC: &str = "BG_TITLE";
const TITLE_CHANNEL: usize = 8;

/// The opening movie in the scene list, and the channel of its sound.
pub const MOVIE_SCENE: &str = "OPENING";
const MOVIE_CHANNEL: usize = 8;

/// Set while a memory replays (`IF L(S55H) END 10` ends it).
const REPLAY_FLAG: &str = "S55H";

/// Which message window `MODE` picks (`Cmd_MODE`, `0x414020`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowMode {
    /// `NOR`: the side window, frame 1 (2 when written vertically).
    Normal,
    /// `EVENT`: the wide bottom window, frame 3.
    Event,
}

impl WindowMode {
    /// The frame shown, with the side window written vertically or not
    /// (setting 16).
    fn frame(self, vertical: bool) -> usize {
        match self {
            WindowMode::Normal if vertical => 2,
            WindowMode::Normal => 1,
            WindowMode::Event => 3,
        }
    }
}

/// A timed `EFFECT` (`Cmd_EFFECT`, `0x413520`; `Vm_Frame` state `0xC`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Effect {
    /// `WF`: white over the screen.
    White,
    /// `BF`: black over the screen.
    Black,
    /// `QU ms, x, y`: the screen shakes by up to `x`, `y` pixels.
    Quake(i32, i32),
}

/// Where a shown message is, to save it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct MessageRef {
    script: usize,
    first: usize,
}

/// What the engine waits for.
enum Mode {
    Running,
    /// A message being typed or waiting for a click.
    Message {
        at: MessageRef,
        parts: Vec<Part>,
        part: usize,
        /// The page before this part was added (for saves).
        before: Page,
        /// Characters of the page shown.
        shown: usize,
    },
    Choice {
        choices: Vec<Choice>,
        hover: Option<usize>,
    },
    /// A `GL*`/`CL*`/`CF` fade (states 8–10).
    Transition,
    /// `WAIT`/`WAITM` (state `0x18`), until a frame.
    Wait {
        until: u64,
    },
    /// `KEY` (state `0xF`).
    Click,
    /// A sound started with `NW` (state `0x1A`).
    Sound {
        channel: usize,
    },
    /// A timed `EFFECT` (state `0xC`), until a frame.
    Effect {
        until: u64,
    },
    /// The title (state `0x11`).
    Title(Title),
    /// The opening movie; a click ends it.
    Movie,
    Ended(String),
}

/// A page of the history built again: the page, where each message starts
/// and its voice, and whether it is the bottom window's.
type RecPage = (Page, Vec<(usize, Option<String>)>, bool);

/// One message of the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    speaker: Option<String>,
    text: String,
    voice: Option<String>,
    /// The message, to build its page again for the history.
    #[serde(default)]
    at: Option<MessageRef>,
    /// It began a page of the window.
    #[serde(default)]
    new_page: bool,
    /// In the bottom window (`MODE "EVENT"`).
    #[serde(default)]
    event: bool,
}

/// The engine side: assets, what is on screen, and the commands.
pub struct Engine {
    assets: Assets,
    ui: Ui,
    speakers: BTreeSet<String>,
    /// Each script's messages by their first record, translated.
    messages: HashMap<usize, Arc<HashMap<usize, DialogueMessage>>>,
    /// The translation in use and its mod's id.
    translation: Option<(String, Translation)>,
    /// Each script's translated texts.
    applied: HashMap<usize, Arc<Applied>>,
    /// Translated speaker names, by the original's.
    names: HashMap<String, String>,
    font: Font,
    font_choice: Option<FontChoice>,
    sound: Sound,
    scene: Scene,
    mode: Mode,
    window_mode: WindowMode,
    /// The message window shows (a message opened it; `GLB`, `CF`,
    /// `MODE` and some effects close it, `0x41a130` mode 2).
    window_open: bool,
    page: Page,
    /// The next message starts a new page (the last one ended in a window
    /// that does not keep pages).
    clear_next: bool,
    /// `EFFECT "NE"`: the screen in negative.
    negative: bool,
    effect: Option<(Effect, u64)>,
    scene_name: String,
    history: VecDeque<Entry>,
    player: PlayerSettings,
    frame: u64,
    /// When the current wait started (for the wait icon and auto mode).
    waited_since: Option<u64>,
    reveal: f32,
    skipping: bool,
    hidden: bool,
    auto: bool,
    event: Option<SessionEvent>,
    scratch: Canvas,
    /// Messages shown since the start (for tests and statistics).
    messages_shown: usize,
    /// Pictures shown since the game last looked, for the CGs seen.
    shown: Vec<String>,
    /// The cockpit button under the pointer.
    cockpit_hover: Option<usize>,
    /// The jump asks for confirmation (`S_SJUMP`, state `0x1D`).
    jump_asked: bool,
    /// A jump runs to the next choice (次の選択までジャンプ).
    jumping: bool,
    movie: Option<Movie>,
    /// Whether the movie's sound and clock have started.
    movie_started: bool,
    /// The settings of the original's settings screen.
    options: Options,
    /// Ctrl is held (skipping that a choice does not end).
    ctrl: bool,
}

/// Steps of a transition code (`Arg_LookupCode` tables `0x459cd0`,
/// `0x459d18`, `0x459d70`): `NM` and `NC` cut, `OO` takes 16 steps, the
/// others 8 unless `speed` says otherwise. `ZI` and `WI` are shown as
/// fades.
fn transition(code: &str, speed: Option<i32>, skipping: bool) -> scene::Transition {
    let code = code.trim_end_matches('#');
    if skipping || matches!(code, "NM" | "NC") {
        return scene::Transition::Cut;
    }
    let default = if code == "OO" { OO_STEPS } else { FADE_STEPS };
    let steps = speed.filter(|&s| s > 0).map_or(default, |s| s as u32);
    scene::Transition::Fade(steps)
}

fn int(args: &[Value], i: usize) -> Option<i32> {
    args.get(i).and_then(Value::int)
}

fn string(args: &[Value], i: usize) -> Option<&str> {
    args.get(i).and_then(Value::str)
}

fn frames_for(ms: u64) -> u64 {
    (ms * u64::from(FPS)).div_ceil(1000)
}

impl Engine {
    /// Music, voice and effect volumes; a channel muted on the settings
    /// screen is silent.
    fn volumes(&self) -> [u16; 3] {
        let levels = [self.player.music, self.player.voice, self.player.sound];
        std::array::from_fn(|i| {
            if self.options.mute[i] {
                0
            } else {
                PlayerSettings::volume(levels[i])
            }
        })
    }

    /// The translated texts of `script` (none without a translation).
    fn applied_of(&mut self, program: &Program, script: usize) -> Arc<Applied> {
        let (translation, speakers) = (&self.translation, &program.speakers);
        self.applied
            .entry(script)
            .or_insert_with(|| {
                let applied = translation.as_ref().zip(program.codes.get(script)).map(
                    |((id, translation), code)| {
                        let (applied, _, issues) =
                            translation.apply(&code.name, &code.script, speakers);
                        mods::report(id, &issues);
                        applied
                    },
                );
                Arc::new(applied.unwrap_or_default())
            })
            .clone()
    }

    fn messages_of(
        &mut self,
        program: &Program,
        script: usize,
    ) -> Arc<HashMap<usize, DialogueMessage>> {
        if let Some(found) = self.messages.get(&script) {
            return found.clone();
        }
        let applied = self.applied_of(program, script);
        let found = program
            .codes
            .get(script)
            .map_or_else(Vec::new, |c| tcd3_text::messages(&c.script, &self.speakers));
        let found: HashMap<_, _> = found
            .into_iter()
            .map(|mut m| {
                if let Some((Role::Dialogue, lines)) = applied.texts.get(&m.offset) {
                    m.lines.clone_from(lines);
                }
                (m.first_record, m)
            })
            .collect();
        let found = Arc::new(found);
        self.messages.insert(script, found.clone());
        found
    }

    /// The name shown for `speaker`, translated.
    fn shown_name<'a>(&'a self, speaker: &'a str) -> &'a str {
        self.names.get(speaker).map_or(speaker, String::as_str)
    }

    /// Uses a translation (`(mod id, texts)`), or the original texts.
    fn set_translation(&mut self, program: &Program, translation: Option<(String, Translation)>) {
        if let Some((id, t)) = &translation {
            let names = program.codes.iter().map(|c| c.name.as_str());
            mods::report(id, &t.unknown_scripts(names));
        }
        self.translation = translation;
        self.applied.clear();
        self.messages.clear();
        self.names.clear();
        if self.translation.is_none() {
            return;
        }
        // The names are `SET_NAME` records, all in `INIT`.
        let Some(init) = program.script("INIT") else {
            return;
        };
        let applied = self.applied_of(program, init);
        for entry in tcd3_text::analyze(&program.codes[init].script, &program.speakers) {
            if let (Role::Speaker, Some((_, lines))) =
                (entry.role, applied.texts.get(&entry.offset))
            {
                self.names.insert(entry.text, text::plain(lines));
            }
        }
    }

    /// `choices` of the `SEL` in `script`, translated.
    fn translate_choices(&mut self, program: &Program, script: usize, choices: &mut [Choice]) {
        if self.translation.is_none() {
            return;
        }
        let applied = self.applied_of(program, script);
        for c in choices {
            if let Some((Role::Choice, lines)) = applied.texts.get(&c.offset) {
                c.text = text::plain(lines);
            }
        }
    }

    fn close_window(&mut self) {
        self.window_open = false;
        self.page.clear();
        self.clear_next = false;
    }

    /// The parts of message `at`, and its history entry.
    fn message_parts(&mut self, program: &Program, at: MessageRef) -> Option<(Vec<Part>, Entry)> {
        let messages = self.messages_of(program, at.script);
        let msg = messages.get(&at.first)?;
        let speaker = self.ui.speaker(&msg.speaker);
        let names_inside = self
            .ui
            .frame(self.window_mode.frame(self.options.vertical))
            .is_none_or(|f| f.names_inside);
        let narration = msg.speaker == NARRATION;
        let shown = self.shown_name(&msg.speaker).to_string();
        let name = (names_inside && !narration).then_some(shown.as_str());
        let mut parts = text::parts(&msg.lines, name, &speaker);
        // A message that ends with `@LF` waits for a page: the next one
        // starts on a new page (`Msg_Build` keeps the window's text only
        // after `END`).
        if msg.page_break
            && let Some(last) = parts.last_mut()
        {
            last.wait = Wait::Page;
        }
        let entry = Entry {
            speaker: (!narration).then_some(shown),
            text: text::plain(&msg.lines),
            voice: msg.voice.clone(),
            at: Some(at),
            new_page: false,
            event: false,
        };
        Some((parts, entry))
    }

    /// Shows message `at` (`Msg_Show`, `0x4103f0`).
    fn show_message(&mut self, program: &Program, at: MessageRef) {
        let Some((parts, mut entry)) = self.message_parts(program, at) else {
            let name = program
                .codes
                .get(at.script)
                .map_or("?", |c| c.name.as_str());
            eprintln!("{name}: no message at record {}", at.first);
            return;
        };
        let speaker = entry
            .speaker
            .clone()
            .unwrap_or_else(|| NARRATION.to_string());
        if let Some(voice) = &entry.voice
            && !self.skipping
        {
            self.sound.play(&mut self.assets, VOICE, voice, false, 100);
        }
        self.messages_shown += 1;
        entry.new_page = self.clear_next || !self.window_open || self.page.is_empty();

        entry.event = self.window_mode == WindowMode::Event;
        self.history.push_back(entry);
        while self.history.len() > HISTORY_LIMIT {
            self.history.pop_front();
        }
        if self.clear_next || !self.window_open {
            self.page.clear();
        }
        self.clear_next = false;
        self.window_open = true;
        self.page.begin(&speaker);
        self.start_part(at, parts, 0);
    }

    fn start_part(&mut self, at: MessageRef, parts: Vec<Part>, part: usize) {
        let before = self.page.clone();
        let shown = before.chars();
        self.page.push(parts[part].block.clone());
        self.reveal = 0.0;
        self.waited_since = None;
        self.mode = Mode::Message {
            at,
            parts,
            part,
            before,
            shown,
        };
    }

    /// Whether the current window keeps its page at the end of a message.
    fn keeps_page(&self) -> bool {
        self.ui
            .frame(self.window_mode.frame(self.options.vertical))
            .is_some_and(|f| f.style.keep)
    }

    /// Carries out an engine command. Leaves `mode` as `Running` when the
    /// machine can go on.
    fn command(&mut self, vm: &mut Machine, program: &Program, record: &Record) {
        let args = match vm.args(record) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("script error: {e}");
                return;
            }
        };
        let skipping = self.skipping;
        // 画面エフェクト なし: every transition is a cut.
        let cut = skipping || self.options.no_effects;
        match (record.opcode, record.sub) {
            (op::GL, sub) => {
                // GLB file, tr, [speed] / GLX, GLG slot, file, tr, [speed],
                // [x], [y], [z].
                let (place, rest) = match sub {
                    0 => (Place::Background, 0),
                    1 => (Place::X(int(&args, 0).unwrap_or(1).clamp(1, 4) as u8), 1),
                    _ => (Place::G(int(&args, 0).unwrap_or(1).clamp(1, 32) as u8), 1),
                };
                let file = string(&args, rest).unwrap_or_default().to_string();
                let tr = transition(
                    string(&args, rest + 1).unwrap_or("NM"),
                    int(&args, rest + 2),
                    cut,
                );
                let (x, y) = (
                    int(&args, rest + 3).unwrap_or(0),
                    int(&args, rest + 4).unwrap_or(0),
                );
                let z = int(&args, rest + 5).unwrap_or(DEFAULT_Z);
                if place == Place::Background {
                    self.close_window();
                }
                self.shown.push(file.clone());
                self.scene.show(place, &file, x, y, z, tr);
                self.wait_scene();
            }
            (op::CL, sub) => {
                // CLB tr, [speed] / CLX, CLG [slot], tr, [speed].
                let (place, rest) = match sub {
                    0 => (Place::Background, 0),
                    1 => (Place::X(int(&args, 0).unwrap_or(1).clamp(1, 4) as u8), 1),
                    _ => (Place::G(int(&args, 0).unwrap_or(1).clamp(1, 32) as u8), 1),
                };
                let tr = transition(
                    string(&args, rest).unwrap_or("NM"),
                    int(&args, rest + 1),
                    cut,
                );
                self.scene.hide(place, tr);
                self.wait_scene();
            }
            (op::CF, _) => {
                // CF tr, [speed], [file].
                let code = string(&args, 0).unwrap_or("NM");
                let content = match string(&args, 2) {
                    Some(file) if !file.is_empty() => {
                        self.shown.push(file.to_string());
                        Content::Picture(file.to_string())
                    }
                    _ if code.trim_end_matches('#') == "WO" => Content::Fill(255),
                    _ => Content::Fill(0),
                };
                self.close_window();
                self.scene
                    .cover(content, transition(code, int(&args, 1), cut));
                self.wait_scene();
            }
            (op::END, 0) => {
                // 1, 2, 3 and 10 are the game's (see `Game::end`).
                let n = int(&args, 0).unwrap_or(0);
                if TO_TITLE.contains(&n) {
                    self.sound.stop_all(0);
                    self.mode = Mode::Ended("― END ―".into());
                    self.event = Some(SessionEvent::ToMenu);
                }
            }
            (op::SOUND, sub) => self.play_sound(sub, &args),
            (op::SOUND_STOP, sub) => {
                let (channel, ms) = match sub {
                    3 => (
                        sound::music_channel(string(&args, 0).unwrap_or("A"), false, |c| {
                            self.sound.busy(c)
                        }),
                        int(&args, 1),
                    ),
                    4 => (
                        int(&args, 0)
                            .filter(|n| (1..=7).contains(n))
                            .map(|n| n as usize),
                        int(&args, 1),
                    ),
                    5 => (Some(VOICE), int(&args, 1)),
                    _ => {
                        self.sound.stop_all(if skipping {
                            0
                        } else {
                            int(&args, 0).unwrap_or(0).max(0) as u32
                        });
                        return;
                    }
                };
                if let Some(channel) = channel {
                    let ms = if skipping {
                        0
                    } else {
                        ms.unwrap_or(0).max(0) as u32
                    };
                    self.sound.stop(channel, ms);
                }
            }
            (op::SC, _) => {
                if let Some(name) = int(&args, 0)
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(|n| program.label_names.get(n))
                {
                    self.scene_name.clone_from(name);
                }
            }
            (op::WAIT, sub) => {
                let n = int(&args, 0).unwrap_or(0).max(0) as u64;
                let ms = if sub == 0 { n * 1000 } else { n };
                if !skipping && ms > 0 {
                    self.mode = Mode::Wait {
                        until: self.frame + frames_for(ms),
                    };
                }
            }
            (op::EFFECT, _) => self.effect_command(&args),
            (op::KEY, _) => {
                if !skipping {
                    self.waited_since = None;
                    self.mode = Mode::Click;
                }
            }
            (op::MODE, _) => {
                self.close_window();
                self.window_mode = match string(&args, 0) {
                    Some("EVENT") => WindowMode::Event,
                    _ => WindowMode::Normal,
                };
            }
            // The title and its request are the game's (`Game::run`).
            (op::TITLE | op::REQ, _) => {}
            // Set-up commands (read up front, see `window`), and commands
            // without anything to show.
            _ => {}
        }
    }

    fn wait_scene(&mut self) {
        if self.scene.busy() {
            self.mode = Mode::Transition;
        }
    }

    /// `BGM`, `SE`, `TALK` (`Cmd_Sound`, `0x412f80`).
    fn play_sound(&mut self, sub: u16, args: &[Value]) {
        let name = string(args, 0).unwrap_or_default().to_string();
        let channel = match sub {
            0 => sound::music_channel(&name, true, |c| self.sound.busy(c)),
            1 => int(args, 0)
                .or_else(|| name.parse().ok())
                .filter(|n| (1..=7).contains(n))
                .map(|n| n as usize),
            _ => Some(VOICE),
        };
        let Some(channel) = channel else {
            eprintln!("sound slot {name} is not supported");
            return;
        };
        let file = string(args, 1).unwrap_or_default().to_string();
        let mode = string(args, 2).unwrap_or("NM");
        let volume = int(args, 5).unwrap_or(100).clamp(0, 100) as u8;
        if self.skipping && sub != 0 && mode != "LP" {
            return;
        }
        self.sound
            .play(&mut self.assets, channel, &file, mode == "LP", volume);
        if mode == "NW" && !self.skipping {
            self.mode = Mode::Sound { channel };
        }
    }

    fn effect_command(&mut self, args: &[Value]) {
        let code = string(args, 0).unwrap_or_default();
        let ms = int(args, 1).unwrap_or(0).max(0) as u64;
        let effect = match code {
            "WF" => Effect::White,
            "BF" => Effect::Black,
            "QU" => {
                self.close_window();
                Effect::Quake(int(args, 2).unwrap_or(16), int(args, 3).unwrap_or(16))
            }
            "NE" => {
                self.close_window();
                self.negative = !self.negative;
                return;
            }
            "END" => {
                self.negative = false;
                return;
            }
            other => {
                eprintln!("EFFECT {other} is not supported");
                return;
            }
        };
        if self.skipping || ms == 0 {
            return;
        }
        let until = self.frame + frames_for(ms);
        self.effect = Some((effect, until));
        self.mode = Mode::Effect { until };
    }
}

/// The saved state.
#[derive(Serialize, Deserialize)]
struct SaveFile {
    version: u32,
    machine: Machine,
    scene: Scene,
    sound: Vec<Option<Playing>>,
    window_mode: WindowMode,
    window_open: bool,
    page: Page,
    negative: bool,
    scene_name: String,
    history: Vec<Entry>,
    /// The message waiting, and which part of it; `None` at a choice.
    message: Option<(MessageRef, usize)>,
    /// The book and season played, and the time played in it.
    #[serde(default)]
    book: usize,
    #[serde(default)]
    season: usize,
    #[serde(default)]
    played_ms: u64,
}

/// The running game.
pub struct Game {
    title: String,
    root: PathBuf,
    program: Program,
    vm: Machine,
    e: Engine,
    entry: Option<String>,
    overlay: bool,
    data_dir: Option<PathBuf>,
    system: System,
    /// The season played (`0x52fbfc`), 1–6, 0 before one is chosen.
    season: usize,
    /// The frame the season started on, for the play time (`0x52fbd8`).
    season_from: Option<u64>,
    /// The season the title asked for, which the `REQ` after it starts.
    request: Option<usize>,
    /// VNRevival's menu started the game: the title opens on the season
    /// select, and leaving it goes back to the menu.
    universal: bool,
    /// The page the next `TITLE` opens on (the season select after a
    /// season ends, `0x52ffd4 = 0xBE`).
    title_page: Option<screens::Page>,
    extras: Extras,
    /// A memory of the extras is playing.
    replaying: bool,
    /// The original's extras (the title's 閲覧, 回想, 鑑賞), when open.
    omake: Option<Omake>,
    /// A memory picked there plays: the title opens again on this page of
    /// the memories when it ends (title state 1000).
    omake_return: Option<usize>,
    /// The original's settings screen, when open.
    config: Option<Config>,
    /// The original's history, when open.
    rec: Option<Rec>,
    /// The original's save or load screen, when open, and the game's
    /// picture behind it (for the thumbnail).
    sl: Option<SaveLoad>,
    sl_backdrop: Option<Canvas>,
    /// Settings changed there, for VNRevival to keep.
    changed_settings: Option<PlayerSettings>,
    /// VNRevival's own options for the game.
    game_options: GameOptions,
    /// The folder of the game's mods, and the mods in it.
    mods_dir: Option<PathBuf>,
    mods: Vec<Tcd3Mod>,
}

/// A translation mod (its `names` are not used: the names are texts of
/// the scripts).
type Tcd3Mod = ModEntry<serde::de::IgnoredAny>;

/// The id of the translation option.
const TRANSLATION_OPTION: &str = "translation";

impl Game {
    pub fn new(
        root: &Path,
        title: String,
        entry: Option<&str>,
        font: Option<PathBuf>,
    ) -> Result<Self, BackendError> {
        let mut assets = Assets::open(root)?;
        let program = assets.program()?;
        let ui = Ui::from_program(&program);
        let speakers = ui.names.iter().map(|n| n.speaker.name.clone()).collect();
        let (font, font_choice) = match &font {
            Some(path) => (Font::load(path, 0)?, None),
            None => {
                let choice = FontChoice::default();
                (choice.load(FontFamily::Gothic)?, Some(choice))
            }
        };
        let start = program.script("INIT").ok_or("there is no INIT script")?;
        let extras = Extras::read(&program);
        let e = Engine {
            assets,
            ui,
            speakers,
            messages: HashMap::new(),
            translation: None,
            applied: HashMap::new(),
            names: HashMap::new(),
            font,
            font_choice,
            sound: Sound::new(),
            scene: Scene::default(),
            mode: Mode::Running,
            window_mode: WindowMode::Normal,
            window_open: false,
            page: Page::default(),
            clear_next: false,
            negative: false,
            effect: None,
            scene_name: String::new(),
            history: VecDeque::new(),
            player: PlayerSettings::default(),
            frame: 0,
            waited_since: None,
            reveal: 0.0,
            skipping: false,
            hidden: false,
            auto: false,
            event: None,
            scratch: Canvas::new(WIDTH, HEIGHT),
            messages_shown: 0,
            shown: Vec::new(),
            cockpit_hover: None,
            jump_asked: false,
            jumping: false,
            movie: None,
            movie_started: false,
            options: Options::default(),
            ctrl: false,
        };
        Ok(Self {
            title,
            root: root.to_path_buf(),
            program,
            vm: Machine::new(Pc {
                script: start,
                record: 0,
            }),
            e,
            entry: entry.map(str::to_string),
            overlay: false,
            data_dir: None,
            system: System::default(),
            season: 0,
            season_from: None,
            request: None,
            universal: true,
            title_page: None,
            extras,
            replaying: false,
            omake: None,
            omake_return: None,
            config: None,
            rec: None,
            sl: None,
            sl_backdrop: None,
            changed_settings: None,
            game_options: GameOptions::default(),
            mods_dir: None,
            mods: Vec::new(),
        })
    }

    /// Where VNRevival keeps this game's data: `system.json` is read from
    /// it (or imported from the original's `SAVE\SYSTEM.DAT`).
    pub fn set_data_dir(&mut self, dir: Option<PathBuf>) {
        self.system = System::open(dir.as_deref(), &self.root, &self.program.label_names);
        self.game_options = dir.as_deref().map(GameOptions::load).unwrap_or_default();
        self.data_dir = dir;
        self.take_options();
        self.load_translation();
    }

    /// Sets the folder of the game's mods and uses the translation the
    /// options name.
    pub fn set_mods_dir(&mut self, dir: Option<PathBuf>) {
        self.mods = dir.as_deref().map(mods::list).unwrap_or_default();
        self.mods_dir = dir;
        self.load_translation();
    }

    fn load_translation(&mut self) {
        if self.mods_dir.is_none() {
            return;
        }
        let wanted = self.game_options.translation.clone();
        if let Err(e) = self.use_translation(wanted.as_deref()) {
            eprintln!("could not use the translation: {e}");
            self.use_translation(None).ok();
        }
    }

    /// Shows the texts of mod `id`, or the original ones. The message on
    /// screen keeps its text; the next ones are translated.
    fn use_translation(&mut self, id: Option<&str>) -> Result<(), String> {
        let loaded = match id {
            Some(id) => {
                let dir = self.mods_dir.as_deref().ok_or("there is no mods folder")?;
                if !self.mods.iter().any(|m| m.id == id) {
                    return Err(format!("there is no mod {id} in {}", dir.display()));
                }
                let (translation, issues) = Translation::load_dir(&mods::text_dir(&dir.join(id)))
                    .map_err(|e| e.to_string())?;
                mods::report(id, &issues);
                Some((id.to_string(), translation))
            }
            None => None,
        };
        self.e.set_translation(&self.program, loaded);
        Ok(())
    }

    fn translation_option(&self, language: Language) -> GameOption {
        let (label, original) = match language {
            Language::English => ("Translation", "Original (Japanese)"),
            Language::Spanish => ("Traducción", "Original (japonés)"),
            Language::Japanese => ("翻訳", "オリジナル（日本語）"),
        };
        let mut choices = vec![(String::new(), original.to_string())];
        choices.extend(self.mods.iter().map(|m| (m.id.clone(), m.label())));
        let value = (self.game_options.translation.as_ref())
            .filter(|id| choices.iter().any(|(c, _)| c == *id))
            .cloned()
            .unwrap_or_default();
        let hint = self.mods_dir.as_ref().map(|d| {
            let folder = d.display();
            match language {
                Language::English => format!("Translations are installed in {folder}"),
                Language::Spanish => format!("Las traducciones se instalan en {folder}"),
                Language::Japanese => format!("翻訳は {folder} に入れます"),
            }
        });
        GameOption {
            id: TRANSLATION_OPTION.into(),
            label: label.into(),
            value,
            default: String::new(),
            max_chars: 0,
            hint,
            choices,
        }
    }

    /// A fresh machine at `INIT`, its variables defined by running
    /// `INIT_WORK` up to its `END 0`.
    fn fresh_machine(&self) -> Result<Machine, String> {
        let start = self
            .program
            .script("INIT")
            .ok_or("there is no INIT script")?;
        let mut vm = Machine::new(Pc {
            script: start,
            record: 0,
        });
        // Run the definitions only: up to the `END 0` after `CALL *OMAKE`.
        for _ in 0..10_000 {
            match vm.step(&self.program) {
                Step::Command(pc) => {
                    if self.program.record(pc).is_some_and(|r| r.opcode == op::END) {
                        return Ok(vm);
                    }
                }
                other => return Err(format!("INIT_WORK stopped: {other:?}")),
            }
        }
        Err("INIT_WORK does not end".into())
    }

    fn reset_engine(&mut self) {
        let e = &mut self.e;
        e.sound.stop_all(0);
        e.scene = Scene::default();
        e.mode = Mode::Running;
        e.window_mode = WindowMode::Normal;
        e.close_window();
        e.negative = false;
        e.effect = None;
        e.history.clear();
        e.scene_name.clear();
    }

    fn boot(&mut self, label: Option<&str>) -> Result<(), String> {
        self.reset_engine();
        self.vm = match label {
            Some(name) => {
                let mut vm = self.fresh_machine()?;
                vm.pc = self
                    .program
                    .label(name)
                    .ok_or_else(|| format!("there is no label {name}"))?;
                vm
            }
            None => {
                let start = self
                    .program
                    .script("INIT")
                    .ok_or("there is no INIT script")?;
                Machine::new(Pc {
                    script: start,
                    record: 0,
                })
            }
        };
        self.system.data.lend(&mut self.vm);
        self.season = 0;
        self.season_from = None;
        self.request = None;
        Ok(())
    }

    /// Marks the source line of the record at `pc` read (`Vm_NextRecord`
    /// marks every record it reads); returns whether it was new.
    fn mark_read(&mut self, pc: Pc) -> bool {
        let base = self.program.line_base.get(pc.script).copied().unwrap_or(0) as usize;
        match self.program.record(pc) {
            Some(r) => self.system.read([base + usize::from(r.line)]),
            None => false,
        }
    }

    /// Plays the opening movie.
    fn play_movie(&mut self) -> Result<(), String> {
        let movie = Movie::open(&self.root, movie::FILE)?;
        self.e.sound.stop_all(0);
        self.e.movie = Some(movie);
        self.e.movie_started = false;
        self.e.mode = Mode::Movie;
        Ok(())
    }

    /// One frame of the movie: starts it, shows the picture for its time,
    /// and ends it when it is over or `stop`.
    fn movie_frame(&mut self, now: u64, stop: bool) {
        let e = &mut self.e;
        let volume = e.volumes()[0];
        let Some(movie) = e.movie.as_mut() else {
            e.mode = Mode::Running;
            return;
        };
        let mixer = e.sound.mixer.clone();
        if !e.movie_started {
            movie.start(mixer.as_ref(), MOVIE_CHANNEL, volume, now);
            e.movie_started = true;
        }
        let playing = movie.advance(mixer.as_ref(), MOVIE_CHANNEL, now);
        if playing && !stop {
            return;
        }
        if let Some(mixer) = &mixer {
            mixer.stop(MOVIE_CHANNEL);
        }
        e.movie = None;
        if self.replaying {
            e.mode = Mode::Ended(String::new());
            e.event = Some(SessionEvent::ToMenu);
        } else {
            // The start-up goes on to the title.
            e.mode = Mode::Running;
        }
    }

    /// Ends a scene jump.
    fn end_jump(&mut self) {
        if self.e.jumping {
            self.e.jumping = false;
            self.e.skipping = false;
        }
    }

    /// The cockpit of the window showing, if it shows.
    fn cockpit(&self) -> Option<&'static cockpit::Set> {
        let e = &self.e;
        let shows = e.window_open
            && !e.hidden
            && !e.player.high_contrast
            && matches!(e.mode, Mode::Message { .. } | Mode::Choice { .. });
        shows.then_some(match e.window_mode {
            WindowMode::Normal => &cockpit::SIDE,
            WindowMode::Event => &cockpit::BOTTOM,
        })
    }

    fn cockpit_state(&self) -> cockpit::State {
        let e = &self.e;
        cockpit::State {
            skipping: e.skipping,
            auto: e.auto,
            replaying: self.replaying,
            choice: matches!(e.mode, Mode::Choice { .. }),
            history: !e.history.is_empty(),
            scene_seen: self.system.data.scenes_done.contains(&e.scene_name),
        }
    }

    /// Reads the engine's settings from the settings block.
    fn take_options(&mut self) {
        let options = Options::read(&self.system.data.settings);
        self.e.options = options;
        self.e.sound.duck = options.duck;
        let volumes = self.e.volumes();
        self.e.sound.set_volumes(volumes);
    }

    /// Opens the original's settings screen (`Vm_Frame` state `0x14`).
    fn open_config(&mut self, title: bool) {
        self.e.skipping = false;
        self.e.cockpit_hover = None;
        self.config = Some(Config::new(
            title,
            &self.system.data.settings,
            &self.e.player,
        ));
    }

    /// The settings screen's frame.
    fn config_input(&mut self, frame: &Frame<'_>) {
        let mut input = config::Input::default();
        for event in frame.input {
            match *event {
                InputEvent::MouseMove { x, y } => input.pointer = Some((x, y)),
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    input.pointer = Some((x, y));
                    input.press = true;
                }
                InputEvent::MouseUp {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    input.pointer = Some((x, y));
                    input.release = true;
                }
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                }
                | InputEvent::KeyDown(Key::Escape | Key::Backspace) => input.back = true,
                InputEvent::Wheel(steps) => input.wheel += steps,
                _ => {}
            }
        }
        let Some(config) = self.config.as_mut() else {
            return;
        };
        for reply in config.input(input) {
            self.config_reply(reply, frame.number);
        }
    }

    fn config_reply(&mut self, reply: config::Reply, now: u64) {
        use config::Reply;
        match reply {
            Reply::Changed => {
                let Some(config) = &self.config else { return };
                let player = config.player.clone();
                let settings = &mut self.system.data.settings;
                settings[1..=22].copy_from_slice(&config.values[1..=22]);
                self.take_options();
                self.apply(&player);
                self.changed_settings = Some(player);
            }
            Reply::TestEffect => {
                let e = &mut self.e;
                e.sound
                    .play(&mut e.assets, 1, config::TEST_EFFECT, false, 100);
            }
            Reply::TestVoice => {
                let voices = config::TEST_VOICES;
                let voice = voices[(now as usize) % voices.len()];
                let e = &mut self.e;
                e.sound.play(&mut e.assets, VOICE, voice, false, 100);
            }
            Reply::Close => {
                self.config = None;
                self.system.save();
            }
            Reply::ToTitle => {
                self.config = None;
                self.system.save();
                self.e.sound.stop_all(0);
                if self.universal || self.replaying {
                    self.e.mode = Mode::Ended(String::new());
                    self.e.event = Some(SessionEvent::ToMenu);
                } else if let Err(e) = self.boot(None) {
                    self.e.mode = Mode::Ended(e);
                }
            }
            Reply::Quit => {
                self.config = None;
                self.system.save();
                self.e.event = Some(SessionEvent::Exit);
            }
        }
    }

    /// Opens the original's save or load screen (`Vm_Frame` state
    /// `0x15`): over the game, or over the title by the book.
    fn open_sl(&mut self, saving: bool, title: bool) {
        let book = self.system.data.book.min(crate::system::BOOKS - 1);
        let origin = if title {
            let (x, y) = screens::BOOK_AT[book];
            (x + sl::TITLE_OFFSET.0, y + sl::TITLE_OFFSET.1)
        } else {
            sl::GAME_AT
        };
        let mark = self.system.data.mark(book) as usize;
        let last = self.system.data.last_slots.get(book).copied().flatten();
        let e = &mut self.e;
        e.skipping = false;
        e.jumping = false;
        e.cockpit_hover = None;
        if e.auto {
            e.event = Some(SessionEvent::ToggleAuto);
        }
        self.sl_backdrop = None;
        self.sl = Some(SaveLoad::new(saving, book, origin, mark, last, !title));
        self.read_sl_page();
    }

    fn slots(&self) -> Option<Slots> {
        self.data_dir.clone().map(Slots::new)
    }

    /// The thumbnail of `slot`, beside its file.
    fn thumbnail_path(&self, slot: usize) -> Option<PathBuf> {
        let name = if slot == vnr_core::saves::QUICK {
            "quick.png".to_string()
        } else {
            format!("slot{:02}.png", slot + 1)
        };
        self.data_dir.as_ref().map(|d| d.join(name))
    }

    /// Reads the slots of the page shown.
    fn read_sl_page(&mut self) {
        let Some(sl) = &self.sl else { return };
        let (book, page) = (sl.book, sl.page);
        let mut slots = Vec::new();
        let mut thumbnails = Vec::new();
        for row in 0..=sl::QUICK_ROW {
            let index = sl::slot_index(book, page, row);
            let slot = self.slots().and_then(|s| {
                let summary = s.summary(index)?;
                let season = s
                    .read(index)
                    .ok()
                    .flatten()
                    .and_then(|d| d.payload.get("season").and_then(serde_json::Value::as_u64))
                    .unwrap_or(1) as usize;
                Some(sl::Slot::new(&summary.saved_at, season))
            });
            let thumbnail = slot
                .as_ref()
                .and_then(|_| self.thumbnail_path(index))
                .and_then(|p| Sprite::load_png(&p).ok())
                .map(Arc::new);
            slots.push(slot);
            thumbnails.push(thumbnail);
        }
        if let Some(sl) = self.sl.as_mut() {
            sl.set_slots(slots, thumbnails);
        }
    }

    /// The save or load screen's frame.
    fn sl_input(&mut self, frame: &Frame<'_>) {
        let mut input = sl::Input::default();
        for event in frame.input {
            match *event {
                InputEvent::MouseMove { x, y } => input.pointer = Some((x, y)),
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    input.pointer = Some((x, y));
                    input.click = true;
                }
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                }
                | InputEvent::KeyDown(Key::Escape | Key::Backspace) => input.back = true,
                InputEvent::Wheel(steps) if steps > 0 => input.turn = -1,
                InputEvent::Wheel(steps) if steps < 0 => input.turn = 1,
                InputEvent::KeyDown(Key::Left) => input.turn = -1,
                InputEvent::KeyDown(Key::Right) => input.turn = 1,
                _ => {}
            }
        }
        let Some(sl) = self.sl.as_mut() else { return };
        for reply in sl.input(input) {
            match reply {
                sl::Reply::Turned => self.read_sl_page(),
                sl::Reply::Save(row) => {
                    if let Err(e) = self.save_row(row) {
                        eprintln!("could not save: {e}");
                    }
                    self.read_sl_page();
                }
                sl::Reply::Load(row) => {
                    if let Err(e) = self.load_row(row) {
                        eprintln!("could not load: {e}");
                    }
                }
                sl::Reply::Close => {
                    self.sl = None;
                    self.sl_backdrop = None;
                }
            }
        }
    }

    /// Remembers the row last used in the book.
    fn keep_last_row(&mut self, book: usize, page: usize, row: usize) {
        let last = &mut self.system.data.last_slots;
        last.resize(crate::system::BOOKS, None);
        last[book] = Some(if row == sl::QUICK_ROW {
            100
        } else {
            page * 10 + row
        });
        self.system.save();
    }

    /// Saves to `row` of the page shown, with a thumbnail of the game.
    fn save_row(&mut self, row: usize) -> Result<(), String> {
        let Some(sl) = &self.sl else { return Ok(()) };
        let (book, page) = (sl.book, sl.page);
        let index = sl::slot_index(book, page, row);
        let slots = self.slots().ok_or("there is no save folder")?;
        let data = self.save()?;
        slots.write(index, &data).map_err(|e| e.to_string())?;
        if let (Some(backdrop), Some(path)) = (&self.sl_backdrop, self.thumbnail_path(index)) {
            let (w, h) = sl::THUMB_SIZE;
            let mut thumb = Canvas::new(w, h);
            thumb.draw_scaled(backdrop, 0, 0, w, h);
            thumb.save_png(&path).map_err(|e| e.to_string())?;
        }
        if let Some(sl) = self.sl.as_mut() {
            sl.last = Some(page * 10 + row);
        }
        self.keep_last_row(book, page, row);
        Ok(())
    }

    /// Loads `row` of the page shown, and closes the screen.
    fn load_row(&mut self, row: usize) -> Result<(), String> {
        let Some(sl) = self.sl.take() else {
            return Ok(());
        };
        self.sl_backdrop = None;
        let index = sl::slot_index(sl.book, sl.page, row);
        let data = self
            .slots()
            .ok_or("there is no save folder")?
            .read(index)
            .map_err(|e| e.to_string())?
            .ok_or("the slot is empty")?;
        self.keep_last_row(sl.book, sl.page, row);
        self.load(&data)
    }

    /// The history's pages: runs of entries, each from one that began a
    /// page of the window.
    fn rec_pages(&self) -> Vec<std::ops::Range<usize>> {
        let mut pages: Vec<std::ops::Range<usize>> = Vec::new();
        for (i, entry) in self.e.history.iter().enumerate() {
            match pages.last_mut() {
                Some(last) if !entry.new_page => last.end = i + 1,
                _ => pages.push(i..i + 1),
            }
        }
        pages
    }

    /// Page `n` of the history built again from its messages
    /// (`0x410dc0`), in the backlog's colours: the page, where each
    /// message starts and its voice, and whether it is the bottom window's.
    fn rec_page(&mut self, n: usize) -> Option<RecPage> {
        let range = self.rec_pages().get(n)?.clone();
        let event = self.e.history[range.start].event;
        let frame = rec::frame(event, self.e.options.vertical);
        let (color, shadow) = self.e.ui.frame(frame).map_or(([200; 3], [100; 3]), |f| {
            (f.font.color, f.font.shadow_color)
        });
        let mut page = Page::default();
        let mut starts = Vec::new();
        for i in range {
            let entry = self.e.history[i].clone();
            let speaker = entry
                .speaker
                .clone()
                .unwrap_or_else(|| NARRATION.to_string());
            let parts = entry
                .at
                .and_then(|at| self.e.message_parts(&self.program, at))
                .map(|(parts, _)| parts.into_iter().map(|p| p.block).collect::<Vec<_>>())
                .unwrap_or_else(|| {
                    vec![text::Block {
                        color,
                        shadow,
                        spans: vec![text::Span::Text(entry.text.clone())],
                    }]
                });
            page.begin(&speaker);
            starts.push((page.chars(), entry.voice.clone()));
            for mut block in parts {
                block.color = color;
                block.shadow = shadow;
                page.push(block);
            }
        }
        Some((page, starts, event))
    }

    /// The history's frame.
    fn rec_input(&mut self, frame: &Frame<'_>) {
        let mut input = rec::Input::default();
        for event in frame.input {
            match *event {
                InputEvent::MouseMove { x, y } => input.pointer = Some((x, y)),
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    input.pointer = Some((x, y));
                    input.click = true;
                }
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                }
                | InputEvent::KeyDown(Key::Escape | Key::Backspace) => input.back = true,
                InputEvent::Wheel(steps) if steps > 0 => input.step = -1,
                InputEvent::Wheel(steps) if steps < 0 => input.step = 1,
                InputEvent::KeyDown(Key::Up) => input.step = -1,
                InputEvent::KeyDown(Key::Down) => input.step = 1,
                _ => {}
            }
        }
        let Some(rec) = self.rec.as_mut() else { return };
        for reply in rec.input(input) {
            match reply {
                rec::Reply::Turned => self.e.sound.stop(VOICE, 50),
                rec::Reply::Voice(voice) => {
                    let e = &mut self.e;
                    e.sound.play(&mut e.assets, VOICE, &voice, false, 100);
                }
                rec::Reply::Close => {
                    self.e.sound.stop(VOICE, 50);
                    self.rec = None;
                }
            }
        }
    }

    /// The history's pictures, over the game without its window.
    fn draw_rec(&mut self, canvas: &mut Canvas) {
        let Some(rec) = &self.rec else { return };
        let event = self
            .rec_pages()
            .get(rec.page)
            .is_some_and(|r| self.e.history[r.start].event);
        let e = &mut self.e;
        let frame = rec::frame(event, e.options.vertical);
        if let Some(pic) = e.ui.frame(frame).and_then(|f| f.picture).cloned()
            && let Some(sprite) = e.assets.picture(&pic.file)
        {
            canvas.draw(&sprite, pic.x, pic.y, pic.alpha);
        }
        let mut put = |name: &str, (x, y): (i32, i32)| {
            if let Some(sprite) = e.assets.picture(name) {
                canvas.draw(&sprite, x, y, 255);
            }
        };
        put(rec::BAR.0, rec::BAR.1);
        if let Some(b) = rec.hover {
            let (name, (x, y, _, _)) = rec::BUTTONS[b];
            put(name, (x, y));
        }
        // The frame of the voiced message under the pointer.
        if let Some(&((x, y, w, h), _)) = rec.voice_hover.and_then(|v| rec.voices.get(v)) {
            let color = Color::rgba(255, 255, 255, 200);
            canvas.fill_rect(x, y, w, 3, color);
            canvas.fill_rect(x, y + h as i32 - 3, w, 3, color);
            canvas.fill_rect(x, y, 3, h, color);
            canvas.fill_rect(x + w as i32 - 3, y, 3, h, color);
        }
    }

    /// The history's page, and where its voiced messages are.
    fn draw_rec_text(&mut self, surface: &mut Surface) {
        let Some(n) = self.rec.as_ref().map(|r| r.page) else {
            return;
        };
        let Some((page, starts, event)) = self.rec_page(n) else {
            return;
        };
        let e = &mut self.e;
        let frame_no = rec::frame(event, e.options.vertical);
        let voice_width = if event {
            rec::VOICE_WIDTH_BOTTOM
        } else {
            rec::VOICE_WIDTH_SIDE
        };
        let Some(frame) = e.ui.frame(frame_no) else {
            return;
        };
        let vertical = frame.line.vertical();
        let size = e.player.text_px();
        let (_, line_pitch) = frame.pitches(size, e.player.line_height(size));
        let (_, along) = frame.room();
        let look = Look {
            size,
            line_pitch,
            shadow: e.player.outline != Outline::Off,
            outline: e.player.outline == Outline::Outline,
            plain: false,
            vertical,
        };
        let layout = window::layout(&mut e.font, &page, size, along, vertical);
        let origin = frame.origin();
        window::draw(surface, &mut e.font, &layout, origin, usize::MAX, look);
        // Each voiced message's lines.
        let mut voices = Vec::new();
        for (i, (start, voice)) in starts.iter().enumerate() {
            let Some(voice) = voice else { continue };
            let end = starts.get(i + 1).map_or(usize::MAX, |s| s.0);
            let lines = layout
                .items
                .iter()
                .filter(|p| p.first >= *start && p.first < end)
                .map(|p| p.line);
            let (Some(first), Some(last)) = (lines.clone().min(), lines.max()) else {
                continue;
            };
            let rect = if vertical {
                // The message's columns, 400 high (`0x410dc0`).
                let x = origin.0 - last as f32 * line_pitch;
                let w = (last - first) as f32 * line_pitch + size;
                (
                    x as i32 - 6,
                    origin.1 as i32 - 6,
                    w as u32 + 12,
                    voice_width + 6,
                )
            } else {
                let y = origin.1 + first as f32 * line_pitch;
                let h = (last - first + 1) as f32 * line_pitch;
                (
                    origin.0 as i32 - 6,
                    y as i32 - 6,
                    voice_width + 6,
                    h as u32 + 6,
                )
            };
            voices.push((rect, voice.clone()));
        }
        if let Some(rec) = self.rec.as_mut() {
            rec.voices = voices;
        }
    }

    /// What a cockpit button does (`0x4164e0`'s table at `0x416b20`).
    fn press(&mut self, button: Button) {
        let e = &mut self.e;
        match button {
            Button::Save => self.open_sl(true, false),
            Button::Load => self.open_sl(false, false),
            Button::QuickSave => e.event = Some(SessionEvent::QuickSave),
            Button::QuickLoad => e.event = Some(SessionEvent::QuickLoad),
            Button::System => self.open_config(false),
            Button::Jump => e.jump_asked = true,
            Button::Skip => e.skipping = !e.skipping,
            Button::Auto => e.event = Some(SessionEvent::ToggleAuto),
            Button::Log => e.event = Some(SessionEvent::OpenHistory),
            Button::Window => e.hidden = true,
        }
    }

    /// Marks the CGs among the pictures just shown (`CgSeen_Mark`).
    fn mark_shown(&mut self) {
        for file in std::mem::take(&mut self.e.shown) {
            if let Some(i) = self.extras.cg(&file)
                && extras::set_bit(&mut self.system.data.cg_seen, i)
            {
                self.system.save();
            }
        }
    }

    /// Keeps `Z` flags the scripts set (the memories' `FL Z61 = 1`).
    fn keep_flags(&mut self) {
        if self.vm.z_flags != self.system.data.z_flags {
            self.system.data.keep(&self.vm);
            self.system.save();
        }
    }

    /// `TITLE`: the title, on the page asked for.
    fn enter_title(&mut self) {
        let book = self.system.data.book;
        let title = match self.title_page.take() {
            _ if self.universal => Title::seasons(book, false),
            Some(screens::Page::Seasons) => Title::seasons(book, true),
            _ => Title::books(book),
        };
        let e = &mut self.e;
        e.close_window();
        e.skipping = false;
        e.sound
            .play(&mut e.assets, TITLE_CHANNEL, TITLE_MUSIC, true, 100);
        e.mode = Mode::Title(title);
        if let Some(page) = self.omake_return.take() {
            self.open_omake(1, page);
        }
    }

    /// Opens screen `screen` of the original's extras (0 CG, 1 memories,
    /// 2 music), the memories on `page` (`0x405ce0`).
    fn open_omake(&mut self, screen: usize, page: usize) {
        self.e.cockpit_hover = None;
        let omake = match screen {
            0 => {
                let seen = &self.system.data.cg_seen;
                let all = self.e.player.unlock_all;
                Omake::gallery(&self.extras.cgs, |i| all || extras::bit(seen, i))
            }
            1 => {
                let mut vm = Machine::new(Pc {
                    script: 0,
                    record: 0,
                });
                self.system.data.lend(&mut vm);
                let memories = (self.extras.memories.iter())
                    .map(|m| {
                        let open = self.e.player.unlock_all || vm.flag(m.flag);
                        (m.thumbnail.clone(), open)
                    })
                    .collect();
                Omake::memories(page, memories)
            }
            _ => {
                // The music room stops the title's music (state 200).
                self.e.sound.stop(TITLE_CHANNEL, 100);
                Omake::music(self.extras.songs.len())
            }
        };
        self.omake = Some(omake);
    }

    /// The original's extras' frame.
    fn omake_input(&mut self, frame: &Frame<'_>) {
        let mut input = omake::Input::default();
        for event in frame.input {
            match *event {
                InputEvent::MouseMove { x, y } => input.pointer = Some((x, y)),
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    input.pointer = Some((x, y));
                    input.click = true;
                }
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                }
                | InputEvent::KeyDown(Key::Escape | Key::Backspace) => input.back = true,
                InputEvent::KeyDown(Key::Enter | Key::Space) => input.confirm = true,
                InputEvent::KeyDown(Key::Up | Key::Left) => input.dir = -1,
                InputEvent::KeyDown(Key::Down | Key::Right) => input.dir = 1,
                _ => {}
            }
        }
        let now = frame.number;
        let Some(omake) = self.omake.as_mut() else {
            return;
        };
        if let Some(cue) = omake.input(input, now) {
            self.omake_cue(cue, now);
        }
        let busy = self.e.sound.busy(TITLE_CHANNEL);
        if let Some(cue) = self.omake.as_mut().and_then(|o| o.tick(now, busy)) {
            self.omake_cue(cue, now);
        }
    }

    fn omake_cue(&mut self, cue: omake::Cue, now: u64) {
        use omake::Cue;
        let Some(omake) = self.omake.as_mut() else {
            return;
        };
        let e = &mut self.e;
        match cue {
            Cue::Leave => {
                let music = omake.screen == omake::Screen::Music;
                self.omake = None;
                if music {
                    e.sound.stop(TITLE_CHANNEL, 50);
                    e.sound
                        .play(&mut e.assets, TITLE_CHANNEL, TITLE_MUSIC, true, 100);
                }
            }
            Cue::Show(n) => {
                // A picture that does not open is not shown (`Spd_Load`).
                if let Some(name) = self.extras.cgs.get(n)
                    && let Some(sprite) = e.assets.picture(name)
                {
                    omake.view(n, sprite.width, now);
                }
            }
            Cue::Replay(n) => {
                let page = omake.page;
                if let Err(err) = self.replay_memory(n) {
                    eprintln!("{err}");
                    return;
                }
                self.omake = None;
                self.omake_return = Some(page);
            }
            Cue::Play(n) => {
                if let Some(song) = self.extras.songs.get(n) {
                    let file = song.file.clone();
                    e.sound
                        .play(&mut e.assets, TITLE_CHANNEL, &file, false, 100);
                }
            }
            Cue::Pause(paused) => {
                if let Some(mixer) = &e.sound.mixer {
                    mixer.set_paused(TITLE_CHANNEL, paused);
                }
            }
            Cue::Stop => e.sound.stop(TITLE_CHANNEL, 50),
        }
    }

    /// Starts memory `n` of the extras from its label, with `S55H` set
    /// (`0x405ce0` state `0x96`); its `END 10` comes back to the title.
    fn replay_memory(&mut self, n: usize) -> Result<(), String> {
        let id = (self.extras.memories.get(n))
            .map(|m| m.script.clone())
            .ok_or_else(|| format!("there is no memory {n}"))?;
        let pc = self
            .extras
            .memory_start(&self.program, &id)
            .ok_or_else(|| format!("there is no memory {id}"))?;
        self.vm = self.fresh_machine()?;
        self.vm.pc = pc;
        self.system.data.lend(&mut self.vm);
        if let Some(flag) = crate::vm::flag_value(REPLAY_FLAG) {
            self.vm.set_flag(flag, true);
        }
        let e = &mut self.e;
        e.sound.stop(TITLE_CHANNEL, 50);
        e.scene = Scene::default();
        e.history.clear();
        e.mode = Mode::Running;
        Ok(())
    }

    /// `REQ` after the title: starts the season chosen (`Cmd_REQ`,
    /// `0x415830`, requests 1 and 3).
    fn request(&mut self) -> Result<(), String> {
        let season = self.request.take().unwrap_or(1);
        let book = self.system.data.book;
        if season > 1 {
            let label = SEASON_LABELS[season.min(6)];
            self.vm.pc = self
                .program
                .label(label)
                .ok_or_else(|| format!("there is no label {label}"))?;
        }
        self.system.data.start_season(&mut self.vm, book, season);
        self.season = season;
        self.season_from = Some(self.e.frame);
        // The side window, across or down (`0x41a130` mode 6).
        self.e.window_mode = WindowMode::Normal;
        Ok(())
    }

    /// `END` 1, 2, 3 and 10 (`Cmd_END`, `0x412e20`). Returns false for
    /// the other numbers.
    fn end(&mut self, n: i32) -> bool {
        match n {
            1..=3 => {
                // The season ends: keep what it decided, and start again
                // on the season select (3: on the books).
                let played = self.season_from.map_or(0, |from| {
                    (self.e.frame.saturating_sub(from)) * 1000 / u64::from(FPS)
                });
                let book = self.system.data.book;
                let season = self.season;
                self.system
                    .data
                    .end_season(&mut self.vm, book, season, n != 2, played);
                self.system.save();
                self.e.sound.stop_all(0);
                if n == 3 && self.universal {
                    self.e.mode = Mode::Ended("― END ―".into());
                    self.e.event = Some(SessionEvent::ToMenu);
                    return true;
                }
                self.title_page = Some(if n == 3 {
                    screens::Page::Books
                } else {
                    screens::Page::Seasons
                });
                if let Err(e) = self.boot(None) {
                    self.e.mode = Mode::Ended(e);
                }
                true
            }
            10 => {
                // The end of a memory (`IF L(S55H) END 10`): back to `INIT`
                // at the line the replay started from (`0x5302d0`, the
                // `TITLE`), which goes back to the extras.
                self.e.sound.stop_all(1500);
                self.e.close_window();
                self.e.history.clear();
                self.e.skipping = false;
                if let Some(flag) = crate::vm::flag_value(REPLAY_FLAG) {
                    self.vm.set_flag(flag, false);
                }
                self.system.data.keep(&self.vm);
                self.system.save();
                if self.replaying || self.universal {
                    self.e.mode = Mode::Ended("― END ―".into());
                    self.e.event = Some(SessionEvent::ToMenu);
                    return true;
                }
                match self.program.label("INITIALIZE") {
                    Some(pc) => {
                        self.vm.pc = pc;
                        self.vm.calls.clear();
                        self.vm.depth = 0;
                    }
                    None => self.e.mode = Mode::Ended("there is no INITIALIZE".into()),
                }
                true
            }
            _ => false,
        }
    }

    /// What the title's choice does.
    fn title_action(&mut self, action: Action) {
        match action {
            Action::Start { book, season } => {
                self.system.data.book = book;
                self.system.save();
                self.request = Some(season);
                let e = &mut self.e;
                e.sound.stop(TITLE_CHANNEL, 50);
                e.scene = Scene::default();
                e.history.clear();
                e.mode = Mode::Running;
            }
            Action::Load { book } => {
                self.system.data.book = book;
                self.open_sl(false, true);
            }
            Action::Reset { book } => {
                self.system.data.reset_book(book);
                self.system.data.lend(&mut self.vm);
                self.system.save();
            }
            Action::Extras(screen) => self.open_omake(screen, 0),
            // The original's settings screen (`CONF_*`) is not there yet:
            // VNRevival's own are in its menu.
            Action::Config => self.open_config(true),
            Action::Quit => {
                self.e.sound.stop_all(0);
                self.e.event = Some(SessionEvent::Exit);
            }
            Action::Menu => {
                self.e.sound.stop_all(0);
                self.e.event = Some(SessionEvent::ToMenu);
            }
        }
    }

    fn run(&mut self) {
        for _ in 0..STEPS_PER_FRAME {
            if !matches!(self.e.mode, Mode::Running) {
                return;
            }
            match self.vm.step(&self.program) {
                Step::Command(pc) => {
                    self.mark_read(pc);
                    let Some(record) = self.program.record(pc) else {
                        return;
                    };
                    let record = record.clone();
                    match (record.opcode, record.sub) {
                        (op::TITLE, _) => self.enter_title(),
                        (op::REQ, _) => {
                            if let Err(e) = self.request() {
                                self.e.mode = Mode::Ended(e);
                            }
                        }
                        (op::SC, _) => {
                            // The scene before is done (`Cmd_SC`).
                            let before = self.e.scene_name.clone();
                            self.e.command(&mut self.vm, &self.program, &record);
                            if before != self.e.scene_name && !before.is_empty() {
                                if !self.system.data.scenes_done.contains(&before) {
                                    self.system.data.scenes_done.push(before);
                                    self.system.save();
                                }
                                // A jump runs to the next choice through
                                // scenes seen before only.
                                if !self.system.data.scenes_done.contains(&self.e.scene_name) {
                                    self.end_jump();
                                }
                            }
                        }
                        (op::END, 0) => {
                            let n = self.vm.args(&record).ok().and_then(|a| int(&a, 0));
                            if !n.is_some_and(|n| self.end(n)) {
                                self.e.command(&mut self.vm, &self.program, &record);
                            }
                        }
                        _ => self.e.command(&mut self.vm, &self.program, &record),
                    }
                    self.mark_shown();
                }
                Step::Message { script, first, .. } => {
                    // Skipping stops at text not read yet, unless the
                    // player skips everything (`ReadFlag_MarkLine`). Only
                    // a message's first record is marked: `Msg_Build`
                    // reads the others past the mark.
                    let new = self.mark_read(Pc {
                        script,
                        record: first,
                    });
                    if new && self.e.skipping && !self.e.player.skip_unread {
                        self.e.skipping = false;
                    }
                    self.e
                        .show_message(&self.program, MessageRef { script, first });
                }
                Step::Select(mut choices) => {
                    self.e
                        .translate_choices(&self.program, self.vm.pc.script, &mut choices);
                    self.end_jump();
                    if self.e.skipping {
                        // Skipping stops at choices (`Cmd_SEL` clears it).
                        self.e.skipping = false;
                    }
                    self.e.window_open = true;
                    self.e.mode = Mode::Choice {
                        choices,
                        hover: None,
                    };
                }
                Step::Halt(reason) => {
                    eprintln!("script stopped: {reason}");
                    self.e.mode = Mode::Ended(reason);
                }
            }
        }
    }

    /// The rows of the choices: (x, y, w, h) on screen, columns in the
    /// vertical window. Each takes two lines (`0x4147e0`).
    fn choice_rows(&mut self, count: usize) -> Vec<(i32, i32, u32, u32)> {
        let e = &mut self.e;
        let Some(frame) = e.ui.frame(e.window_mode.frame(e.options.vertical)) else {
            return Vec::new();
        };
        let vertical = frame.line.vertical();
        let size = e.player.text_px();
        let (_, pitch) = frame.pitches(size, e.player.line_height(size));
        let (_, along) = frame.room();
        let (ox, oy) = frame.origin();
        let first = if e.page.is_empty() {
            0
        } else {
            let lines = window::layout(&mut e.font, &e.page, size, along, vertical).lines;
            // A blank line after the text in the side windows.
            lines + usize::from(e.window_mode == WindowMode::Normal)
        };
        (0..count)
            .map(|i| {
                let line = (first + 2 * i) as f32 * pitch;
                if vertical {
                    ((ox - line) as i32, oy as i32, pitch as u32, 416)
                } else {
                    (ox as i32, (oy + line) as i32, 416, pitch as u32)
                }
            })
            .collect()
    }

    fn input(&mut self, frame: &Frame<'_>) {
        if self.omake.is_some() {
            self.omake_input(frame);
            return;
        }
        if self.config.is_some() {
            self.config_input(frame);
            return;
        }
        if self.rec.is_some() {
            self.rec_input(frame);
            return;
        }
        if self.sl.is_some() {
            self.sl_input(frame);
            return;
        }
        let mut advance = false;
        let mut pointer = None;
        let mut click = None;
        let mut dir = 0i32;
        for event in frame.input {
            match *event {
                InputEvent::MouseMove { x, y } => pointer = Some((x, y)),
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    pointer = Some((x, y));
                    if self.e.hidden {
                        self.e.hidden = false;
                    } else {
                        advance = true;
                        click = Some((x, y));
                    }
                }
                InputEvent::MouseDown {
                    button: MouseButton::Right | MouseButton::Middle,
                    ..
                } => self.e.hidden = !self.e.hidden,
                InputEvent::KeyDown(Key::Enter | Key::Space) => advance = true,
                InputEvent::KeyDown(Key::Control) => {
                    self.e.skipping = true;
                    self.e.ctrl = true;
                }
                InputEvent::KeyUp(Key::Control) => {
                    self.e.skipping = false;
                    self.e.ctrl = false;
                }
                InputEvent::KeyDown(Key::Up) => dir = -1,
                InputEvent::KeyDown(Key::Down) => dir = 1,
                _ => {}
            }
        }
        let now = frame.number;
        if matches!(self.e.mode, Mode::Movie) {
            let skip = self.e.skipping;
            self.movie_frame(now, advance || skip);
            return;
        }
        if let Mode::Title(title) = &mut self.e.mode {
            title.unlocked = self.e.player.unlock_all;
            let back = frame.input.iter().any(|e| {
                matches!(
                    e,
                    InputEvent::MouseDown {
                        button: MouseButton::Right,
                        ..
                    } | InputEvent::KeyDown(Key::Escape)
                )
            });
            // A right click hid the window above: undo that.
            self.e.hidden = false;
            let input = screens::Input {
                pointer,
                click: click.is_some(),
                back,
                confirm: advance && click.is_none(),
                dir,
            };
            if let Some(action) = title.input(&self.system.data, input) {
                self.title_action(action);
            }
            return;
        }
        if self.e.jump_asked {
            // Left click jumps, the middle button or Backspace does not.
            let no = frame.input.iter().any(|e| {
                matches!(
                    e,
                    InputEvent::MouseDown {
                        button: MouseButton::Middle | MouseButton::Right,
                        ..
                    } | InputEvent::KeyDown(Key::Backspace)
                )
            });
            self.e.hidden = false;
            if no {
                self.e.jump_asked = false;
            } else if advance {
                self.e.jump_asked = false;
                self.e.jumping = true;
                self.e.skipping = true;
            }
            return;
        }
        if let Some(set) = self.cockpit() {
            if let Some(p) = pointer {
                self.e.cockpit_hover = set.at(p);
            }
            if let Some(i) = click.and_then(|p| set.at(p)) {
                advance = false;
                click = None;
                if cockpit::enabled(self.cockpit_state())[i] {
                    self.press(cockpit::BUTTONS[i]);
                    return;
                }
            }
        }
        let rows = match &self.e.mode {
            Mode::Choice { choices, .. } => {
                let n = choices.len();
                self.choice_rows(n)
            }
            _ => Vec::new(),
        };
        let e = &mut self.e;
        let skip = e.skipping;
        let cps = e.player.chars_per_second();
        let voice_busy = e.player.wait_voice && e.sound.busy(VOICE);
        let keeps = e.keeps_page();
        let mut next: Option<(MessageRef, Vec<Part>, usize)> = None;
        let mut chosen: Option<Choice> = None;
        match &mut e.mode {
            Mode::Message {
                at,
                parts,
                part,
                shown,
                ..
            } => {
                let total = e.page.chars();
                if *shown < total && !(advance || skip) {
                    match cps {
                        Some(cps) => {
                            e.reveal += cps / FPS as f32;
                            let n = e.reveal.floor();
                            e.reveal -= n;
                            *shown = (*shown + n as usize).min(total);
                        }
                        None => *shown = total,
                    }
                } else if *shown < total {
                    *shown = total;
                    if skip {
                        next = Some((*at, std::mem::take(parts), *part + 1));
                    }
                } else {
                    let since = *e.waited_since.get_or_insert(now);
                    let auto = e.auto && !voice_busy && now >= since + e.player.auto_wait(total);
                    if advance && e.auto && e.options.click_ends_auto {
                        // 自動送り中のクリックで自動送り解除.
                        e.event = Some(SessionEvent::ToggleAuto);
                    }
                    if advance || skip || auto {
                        next = Some((*at, std::mem::take(parts), *part + 1));
                    }
                }
            }
            Mode::Choice { choices, hover } => {
                if let Some((x, y)) = pointer {
                    *hover = rows.iter().position(|r| {
                        x >= r.0 && y >= r.1 && x < r.0 + r.2 as i32 && y < r.1 + r.3 as i32
                    });
                }
                if dir != 0 && !choices.is_empty() {
                    let at = hover.map_or(if dir > 0 { -1 } else { 0 }, |h| h as i32);
                    *hover = Some((at + dir).rem_euclid(choices.len() as i32) as usize);
                }
                let picked = match click {
                    Some(_) => *hover,
                    None if advance && pointer.is_none() => *hover,
                    None => None,
                };
                if let Some(i) = picked {
                    chosen = choices.get(i).cloned();
                }
            }
            Mode::Transition => {
                if skip || advance {
                    e.scene.finish();
                }
                if !e.scene.busy() {
                    e.mode = Mode::Running;
                }
            }
            Mode::Wait { until } => {
                if now >= *until || skip {
                    e.mode = Mode::Running;
                }
            }
            Mode::Click => {
                let since = *e.waited_since.get_or_insert(now);
                let auto = e.auto && now >= since + e.player.auto_wait(0);
                if advance || skip || auto {
                    e.mode = Mode::Running;
                }
            }
            Mode::Sound { channel } => {
                if !e.sound.busy(*channel) || skip {
                    e.mode = Mode::Running;
                }
            }
            Mode::Effect { until, .. } => {
                if now >= *until || skip {
                    e.effect = None;
                    e.mode = Mode::Running;
                }
            }
            Mode::Running | Mode::Title(_) | Mode::Movie | Mode::Ended(_) => {}
        }
        if let Some((at, parts, part)) = next {
            // Leaving a message by a click stops its voice unless the
            // settings say otherwise (`0x410630`, setting 18, shown as
            // VNRevival's `keep_voice`).
            let page_ends = part >= parts.len() || parts[part - 1].wait == Wait::Page;
            if page_ends && (skip || (advance && !e.player.keep_voice)) {
                e.sound.stop(VOICE, 0);
            }
            let ended = parts[part - 1].wait;
            if part < parts.len() {
                if ended == Wait::Page {
                    e.page.clear();
                }
                e.start_part(at, parts, part);
            } else {
                e.clear_next = ended == Wait::Page || !keeps;
                e.mode = Mode::Running;
            }
        }
        if let Some(choice) = chosen {
            self.vm.choose(&choice);
            let e = &mut self.e;
            // The window starts a new page after a choice (`0x41a130`
            // mode 4).
            e.page.clear();
            e.mode = Mode::Running;
            // Skipping and auto mode end after a choice unless the
            // settings keep them (`Vm_Frame` state `0xE`, settings 19, 20).
            if !e.options.skip_after_choice && !e.ctrl && !e.jumping {
                e.skipping = false;
            }
            if !e.options.auto_after_choice && e.auto {
                e.event = Some(SessionEvent::ToggleAuto);
            }
        }
    }

    fn draw(&mut self, canvas: &mut Canvas) {
        if let Some(sl) = self.sl.take() {
            // What is behind it, then the notebook.
            self.draw(canvas);
            if sl.in_game && self.sl_backdrop.is_none() {
                self.sl_backdrop = Some(canvas.clone());
            }
            sl.draw(canvas, &mut self.e.assets);
            self.sl = Some(sl);
            return;
        }
        let rec_open = self.rec.is_some();
        let e = &mut self.e;
        if let Some(omake) = &self.omake {
            omake.draw(canvas, &mut e.assets, &self.extras.cgs, e.frame);
            return;
        }
        if let Some(config) = &self.config {
            config.draw(canvas, &mut e.assets);
            return;
        }
        if let Mode::Title(title) = &e.mode {
            title.draw(canvas, &mut e.assets, &self.system.data);
            return;
        }
        if let Some(movie) = &e.movie {
            movie.draw(canvas);
            return;
        }
        let offset = match e.effect {
            Some((Effect::Quake(x, y), _)) => {
                // Eight positions in turn, one a frame (`Vm_Frame` state
                // `0xC` counts them in `0x4d9874`).
                const STEPS: [(i32, i32); 8] = [
                    (1, 1),
                    (-1, -1),
                    (1, -1),
                    (-1, 1),
                    (0, 1),
                    (0, -1),
                    (1, 0),
                    (-1, 0),
                ];
                let (dx, dy) = STEPS[(e.frame % 8) as usize];
                (dx * x / 2, dy * y / 2)
            }
            _ => (0, 0),
        };
        if offset == (0, 0) {
            e.scene.draw(canvas, &mut e.assets);
        } else {
            e.scene.draw(&mut e.scratch, &mut e.assets);
            canvas.clear(Color::BLACK);
            let sprite = Sprite::from_rgba(WIDTH, HEIGHT, e.scratch.rgba().to_vec());
            canvas.draw(&sprite, offset.0, offset.1, 255);
        }
        if e.negative {
            for p in canvas.rgba_mut().chunks_exact_mut(4) {
                for c in &mut p[..3] {
                    *c = 255 - *c;
                }
            }
        }
        match e.effect {
            Some((Effect::White, _)) => canvas.clear(Color::WHITE),
            Some((Effect::Black, _)) => canvas.clear(Color::BLACK),
            _ => {}
        }
        // The window's picture and its wait icon.
        if e.window_open && !e.hidden && !e.player.high_contrast && !rec_open {
            if let Some(frame) = e.ui.frame(e.window_mode.frame(e.options.vertical)) {
                if let Some(pic) = frame.picture
                    && let Some(sprite) = e.assets.picture(&pic.file)
                {
                    canvas.draw(&sprite, pic.x, pic.y, e.player.window_alpha());
                }
                let icon = match &e.mode {
                    Mode::Message {
                        parts, part, shown, ..
                    } if *shown >= e.page.chars() => {
                        let i = usize::from(parts[*part].wait == Wait::Page);
                        frame.icons[i]
                    }
                    _ => None,
                };
                if let Some(icon) = icon {
                    let since = e.waited_since.unwrap_or(e.frame);
                    let ms = (e.frame - since) * 1000 / u64::from(FPS);
                    if icon.visible(ms)
                        && let Some(sprite) = e.assets.picture(&icon.file)
                    {
                        canvas.draw(&sprite, icon.x, icon.y, 255);
                    }
                }
            }
        }
        if rec_open {
            self.draw_rec(canvas);
            return;
        }
        if let Some(set) = self.cockpit() {
            let state = self.cockpit_state();
            let pictures = set.pictures(cockpit::enabled(state), state, self.e.cockpit_hover);
            for (name, (x, y)) in pictures {
                if let Some(sprite) = self.e.assets.picture(&name) {
                    canvas.draw(&sprite, x, y, 255);
                }
            }
        }
        if self.e.jump_asked {
            let (name, (x, y)) = cockpit::JUMP_PICTURE;
            if let Some(sprite) = self.e.assets.picture(name) {
                canvas.draw(&sprite, x, y, 255);
            }
        }
    }

    fn draw_text(&mut self, surface: &mut Surface) {
        let rows = match &self.e.mode {
            Mode::Choice { choices, .. } => {
                let n = choices.len();
                self.choice_rows(n)
            }
            _ => Vec::new(),
        };
        let e = &mut self.e;
        if self.config.is_some() || self.omake.is_some() {
            return;
        }
        if self.rec.is_some() {
            self.draw_rec_text(surface);
            return;
        }
        if self.sl.is_some() {
            return;
        }
        if let Mode::Title(title) = &e.mode {
            title.draw_text(surface, &mut e.font, &self.system.data);
            return;
        }
        if matches!(e.mode, Mode::Movie) {
            return;
        }
        if let Mode::Ended(reason) = &e.mode {
            let style = TextStyle::plain(18.0, Color::WHITE);
            let reason = reason.clone();
            surface.text(&mut e.font, 20.0, HEIGHT as f32 - 40.0, &reason, style);
            return;
        }
        if !e.window_open || e.hidden {
            return;
        }
        let Some(frame) = e.ui.frame(e.window_mode.frame(e.options.vertical)) else {
            return;
        };
        let vertical = frame.line.vertical();
        let size = e.player.text_px();
        let (_, line_pitch) = frame.pitches(size, e.player.line_height(size));
        let (across, along) = frame.room();
        let look = Look {
            size,
            line_pitch,
            shadow: e.player.outline != Outline::Off,
            outline: e.player.outline == Outline::Outline,
            plain: e.player.high_contrast,
            vertical,
        };
        let shown = match &e.mode {
            Mode::Message { shown, .. } => *shown,
            _ => usize::MAX,
        };
        let layout = window::layout(&mut e.font, &e.page, size, along, vertical);
        let choices = match &e.mode {
            Mode::Choice { choices, hover } => Some((choices.clone(), *hover)),
            _ => None,
        };
        let extra = choices.as_ref().map_or(0, |(c, _)| {
            (2 * c.len()).saturating_sub(1)
                + usize::from(!e.page.is_empty() && e.window_mode == WindowMode::Normal)
        });
        let fits = (layout.lines + extra) as f32 * line_pitch <= across + 2.0;
        if fits && !e.player.high_contrast {
            window::draw(surface, &mut e.font, &layout, frame.origin(), shown, look);
            if let Some((choices, hover)) = choices {
                for (i, (c, r)) in choices.iter().zip(&rows).enumerate() {
                    // White, red under the pointer (`0x4147e0`).
                    let color = if hover == Some(i) {
                        Color::rgb(255, 0, 0)
                    } else {
                        Color::WHITE
                    };
                    let style = TextStyle {
                        size,
                        color,
                        shadow: look.shadow.then_some(Color::rgb(60, 60, 60)),
                        outline: look.outline,
                        shadow_offset: (1, 1),
                        bold: false,
                    };
                    if vertical {
                        surface.text_column(&mut e.font, r.0 as f32, r.1 as f32, &c.text, style);
                    } else {
                        surface.text(&mut e.font, r.0 as f32, r.1 as f32, &c.text, style);
                    }
                }
            }
            return;
        }
        // A box that fits: the last lines of the page, and the choices.
        let width = 720.0;
        let layout = window::layout(&mut e.font, &e.page, size, width, false);
        let line = e.player.line_height(size);
        let max_lines = ((190.0 - 24.0) / line).floor().max(1.0) as usize;
        let choice_lines = choices.as_ref().map_or(0, |(c, _)| c.len());
        let keep = max_lines.saturating_sub(choice_lines).max(1);
        let skip_lines = layout.lines.saturating_sub(keep);
        let used = (layout.lines - skip_lines).min(keep) + choice_lines;
        let height = (used as f32 * line + 24.0).ceil() as u32;
        let top = HEIGHT as i32 - 10 - height as i32;
        let alpha = if e.player.high_contrast {
            255
        } else {
            e.player.window_alpha()
        };
        surface.fill_rect(
            20,
            top,
            760,
            height,
            Color::rgba(0, 0, 0, 160).with_opacity(alpha),
        );
        let mut shifted = layout.clone();
        shifted.items.retain(|p| p.line >= skip_lines);
        for p in &mut shifted.items {
            p.line -= skip_lines;
        }
        let look = Look {
            line_pitch: line,
            vertical: false,
            ..look
        };
        window::draw(
            surface,
            &mut e.font,
            &shifted,
            (40.0, top as f32 + 12.0),
            shown,
            look,
        );
        if let Some((choices, hover)) = choices {
            let base = top as f32 + 12.0 + (used - choice_lines) as f32 * line;
            for (i, c) in choices.iter().enumerate() {
                let color = if hover == Some(i) {
                    Color::rgb(255, 96, 96)
                } else {
                    Color::WHITE
                };
                let style = TextStyle {
                    size,
                    color,
                    shadow: Some(Color::BLACK),
                    outline: false,
                    shadow_offset: (1, 1),
                    bold: false,
                };
                surface.text(&mut e.font, 40.0, base + i as f32 * line, &c.text, style);
            }
        }
    }

    fn save_state(&self) -> Result<(SaveFile, String), String> {
        let e = &self.e;
        let (message, page, excerpt) = match &e.mode {
            Mode::Message {
                at,
                part,
                before,
                parts,
                ..
            } => (Some((*at, *part)), before.clone(), text_of(&parts[*part])),
            Mode::Choice { choices, .. } => (
                None,
                e.page.clone(),
                choices
                    .iter()
                    .map(|c| c.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" / "),
            ),
            _ => return Err("the game can only be saved while it waits for you".into()),
        };
        Ok((
            SaveFile {
                version: SAVE_VERSION,
                machine: self.vm.clone(),
                scene: e.scene.clone(),
                sound: e.sound.playing.clone(),
                window_mode: e.window_mode,
                window_open: e.window_open,
                page,
                negative: e.negative,
                scene_name: e.scene_name.clone(),
                history: e.history.iter().cloned().collect(),
                message,
                book: self.system.data.book,
                season: self.season,
                played_ms: self.season_from.map_or(0, |from| {
                    e.frame.saturating_sub(from) * 1000 / u64::from(FPS)
                }),
            },
            excerpt,
        ))
    }

    fn restore(&mut self, save: SaveFile) -> Result<(), String> {
        self.reset_engine();
        self.vm = save.machine;
        // The `Z` flags and `SYS` are the system's, not the save's.
        self.system.data.lend(&mut self.vm);
        self.system.data.book = save.book.min(crate::system::BOOKS - 1);
        self.season = save.season;
        self.season_from = Some(self.e.frame.saturating_sub(frames_for(save.played_ms)));
        self.request = None;
        let e = &mut self.e;
        e.scene = save.scene;
        e.scene.finish();
        e.sound.restore(&mut e.assets, save.sound);
        e.window_mode = save.window_mode;
        e.window_open = save.window_open;
        e.page = save.page;
        e.negative = save.negative;
        e.scene_name = save.scene_name;
        e.history = save.history.into();
        match save.message {
            Some((at, part)) => {
                let (parts, _) = e
                    .message_parts(&self.program, at)
                    .ok_or("the saved message is not in the scripts")?;
                if part >= parts.len() {
                    return Err("the saved message has changed".into());
                }
                e.start_part(at, parts, part);
                if let Mode::Message { shown, .. } = &mut e.mode {
                    *shown = e.page.chars();
                }
            }
            // The machine stands on the `SEL`: running it shows the
            // choices again.
            None => e.mode = Mode::Running,
        }
        Ok(())
    }
}

fn text_of(part: &Part) -> String {
    part.block
        .spans
        .iter()
        .map(|s| match s {
            text::Span::Text(t) | text::Span::Ruby { text: t, .. } | text::Span::Dots(t) => {
                t.as_str()
            }
            text::Span::Break => " ",
            text::Span::Size(_) => "",
        })
        .collect()
}

impl Session for Game {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn resolution(&self) -> (u32, u32) {
        (WIDTH, HEIGHT)
    }

    fn start(&mut self, start: Start) -> Result<(), String> {
        if let Some(entry) = self.entry.clone() {
            return self.boot(Some(&entry));
        }
        self.universal = !matches!(start, Start::OriginalTitle);
        self.replaying = false;
        match start {
            Start::NewGame => self.boot(None),
            Start::OriginalTitle => {
                self.boot(None)?;
                // The first start plays the opening movie (setting 0).
                if self.system.data.settings[0] == 0 {
                    self.system.data.settings[0] = 1;
                    self.system.save();
                    if let Err(e) = self.play_movie() {
                        eprintln!("{e}");
                    }
                }
                Ok(())
            }
            Start::Scene(id) if id == MOVIE_SCENE => {
                self.boot(None)?;
                self.replaying = true;
                self.play_movie()
            }
            Start::Scene(id) => {
                // A memory: its scene from its label, with `S55H` set
                // (`0x405ce0` state `0x96`).
                let pc = self
                    .extras
                    .memory_start(&self.program, &id)
                    .ok_or_else(|| format!("there is no memory {id}"))?;
                self.boot(None)?;
                self.vm = self.fresh_machine()?;
                self.vm.pc = pc;
                self.system.data.lend(&mut self.vm);
                if let Some(flag) = crate::vm::flag_value(REPLAY_FLAG) {
                    self.vm.set_flag(flag, true);
                }
                self.replaying = true;
                Ok(())
            }
        }
    }

    fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent {
        self.e.frame = frame.number;
        if self.e.sound.mixer.is_none() {
            self.e.sound.mixer = Some(frame.mixer.clone());
            let volumes = self.e.volumes();
            self.e.sound.set_volumes(volumes);
        }
        self.input(frame);
        // The settings, history, save and load screens hold the game.
        if self.config.is_none() && self.rec.is_none() && self.sl.is_none() {
            self.run();
            self.keep_flags();
            self.e.scene.step();
            if self.e.skipping {
                self.e.scene.finish();
            }
        }
        self.e.sound.tidy();
        self.draw(frame.canvas);
        if !self.overlay {
            let mut surface = Surface::unscaled(frame.canvas);
            self.draw_text(&mut surface);
        }
        self.e.event.take().unwrap_or(SessionEvent::Continue)
    }

    fn can_save(&self) -> bool {
        matches!(self.e.mode, Mode::Message { .. } | Mode::Choice { .. })
    }

    fn save(&self) -> Result<SaveData, String> {
        let (save, excerpt) = self.save_state()?;
        Ok(SaveData {
            payload: serde_json::to_value(save).map_err(|e| e.to_string())?,
            chapter: self.e.scene_name.clone(),
            excerpt,
        })
    }

    fn load(&mut self, data: &SaveData) -> Result<(), String> {
        let save: SaveFile = serde_json::from_value(data.payload.clone())
            .map_err(|e| format!("this save cannot be read: {e}"))?;
        if save.version != SAVE_VERSION {
            return Err(format!(
                "save format {} is not supported (expected {SAVE_VERSION})",
                save.version
            ));
        }
        self.restore(save)
    }

    fn history(&self) -> Vec<HistoryEntry> {
        self.e
            .history
            .iter()
            .map(|h| HistoryEntry {
                speaker: h.speaker.clone(),
                text: h.text.clone(),
                voice: h.voice.clone(),
            })
            .collect()
    }

    fn play_voice(&mut self, voice: &str) {
        let e = &mut self.e;
        e.sound.play(&mut e.assets, VOICE, voice, false, 100);
    }

    fn apply(&mut self, settings: &PlayerSettings) {
        self.e.player = settings.clone();
        let volumes = self.e.volumes();
        self.e.sound.set_volumes(volumes);
        if self.e.font_choice.is_some_and(|c| c != settings.game_font) {
            match settings.game_font.load(FontFamily::Gothic) {
                Ok(font) => {
                    self.e.font = font;
                    self.e.font_choice = Some(settings.game_font);
                }
                Err(e) => eprintln!("{e}"),
            }
        }
    }

    fn silence(&mut self) {
        self.e.sound.stop_all(0);
    }

    fn set_auto(&mut self, auto: bool) {
        self.e.auto = auto;
    }

    fn set_overlay(&mut self, on: bool) {
        self.overlay = on;
    }

    fn draw_overlay(&mut self, surface: &mut Surface) {
        if self.overlay {
            self.draw_text(surface);
        }
    }

    fn gallery(&mut self) -> Vec<GalleryEntry> {
        let seen = &self.system.data.cg_seen;
        (0..self.extras.cgs.len())
            .map(|i| GalleryEntry {
                variants: vec![extras::bit(seen, i)],
            })
            .collect()
    }

    fn gallery_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let name = self.extras.cgs.get(index)?;
        self.e.assets.picture(&format!("TH_{name}"))
    }

    fn gallery_picture(&mut self, index: usize, variant: usize) -> Option<Arc<Sprite>> {
        if variant > 0 {
            return None;
        }
        let name = self.extras.cgs.get(index)?.clone();
        self.e.assets.picture(&name)
    }

    fn tracks(&mut self) -> Vec<Track> {
        // The music room opens once a book has finished winter.
        let open = !self.system.data.before_winter();
        self.extras
            .songs
            .iter()
            .map(|s| {
                // The number is in full-width digits (`０１`).
                let number: String = (s.title.chars())
                    .map(|c| match c {
                        '０'..='９' => char::from(b'0' + (u32::from(c) - u32::from('０')) as u8),
                        c => c,
                    })
                    .collect();
                Track {
                    title: format!("{number} {}", s.file.trim_start_matches("BG_")),
                    heard: open,
                }
            })
            .collect()
    }

    fn track(&mut self, index: usize) -> Option<Arc<Clip>> {
        let file = self.extras.songs.get(index)?.file.clone();
        self.e.assets.sound(&file, false)
    }

    fn scenes(&mut self) -> Vec<ReplayScene> {
        let mut vm = Machine::new(Pc {
            script: 0,
            record: 0,
        });
        self.system.data.lend(&mut vm);
        // The opening movie first, as in Pure Mail.
        let movie = ReplayScene {
            id: MOVIE_SCENE.into(),
            title: String::new(),
            group: "オープニング".into(),
            unlocked: true,
        };
        let memories = self.extras.memories.iter().enumerate().map(|(i, m)| {
            let group = Extras::memory_group(i);
            let first = extras::MEMORY_PAGES
                .iter()
                .find(|p| p.0 == group)
                .map_or(0, |p| p.1);
            ReplayScene {
                id: m.script.clone(),
                title: format!("{:02}", i - first + 1),
                group: group.to_string(),
                unlocked: vm.flag(m.flag),
            }
        });
        std::iter::once(movie).chain(memories).collect()
    }

    fn scene_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let Some(index) = index.checked_sub(1) else {
            return self.e.assets.picture("GD\\SYS\\T_TCLOGO");
        };
        let name = self.extras.memories.get(index)?.thumbnail.clone();
        self.e.assets.picture(&name)
    }

    fn open_history(&mut self) -> bool {
        let e = &self.e;
        let at_text = matches!(e.mode, Mode::Message { .. } | Mode::Choice { .. });
        if !at_text || e.player.high_contrast || self.rec.is_some() {
            return false;
        }
        let pages = self.rec_pages().len();
        if pages == 0 {
            return false;
        }
        // Opening stops the voice, skipping and auto mode (`0x414e50`).
        let e = &mut self.e;
        e.sound.stop(VOICE, 50);
        e.skipping = false;
        e.jumping = false;
        if e.auto {
            e.event = Some(SessionEvent::ToggleAuto);
        }
        e.cockpit_hover = None;
        self.rec = Some(Rec::new(pages));
        true
    }

    fn at_title(&self) -> bool {
        matches!(self.e.mode, Mode::Title(_)) && !self.own_screen()
    }

    fn own_screen(&self) -> bool {
        self.config.is_some() || self.rec.is_some() || self.sl.is_some() || self.omake.is_some()
    }

    /// A memory picked in the original's extras is playing.
    fn in_scene(&self) -> bool {
        self.omake_return.is_some() && !matches!(self.e.mode, Mode::Title(_))
    }

    /// Ends that memory as its `END 10` would, back to the memories.
    fn leave_scene(&mut self) {
        if self.in_scene() {
            self.e.mode = Mode::Running;
            self.end(10);
        }
    }

    fn changed_settings(&mut self) -> Option<PlayerSettings> {
        self.changed_settings.take()
    }

    fn options(&mut self, language: Language) -> Vec<GameOption> {
        if let Some(dir) = &self.mods_dir {
            self.mods = mods::list(dir);
        }
        vec![self.translation_option(language)]
    }

    fn set_option(&mut self, id: &str, value: &str) -> Result<(), String> {
        if id != TRANSLATION_OPTION {
            return Err(format!("there is no option {id}"));
        }
        let wanted = (!value.is_empty()).then_some(value);
        if let Err(e) = self.use_translation(wanted) {
            self.load_translation();
            return Err(e);
        }
        self.game_options.translation = wanted.map(str::to_string);
        if let Some(dir) = &self.data_dir
            && let Err(e) = self.game_options.store(dir)
        {
            eprintln!("could not keep the options: {e}");
        }
        Ok(())
    }

    fn freeze(&mut self, frozen: bool) {
        if let Some(mixer) = &self.e.sound.mixer
            && self.e.movie.is_some()
        {
            mixer.set_paused(MOVIE_CHANNEL, frozen);
        }
        // The music room's track, unless it was paused there.
        if let Some(mixer) = &self.e.sound.mixer
            && self
                .omake
                .as_ref()
                .is_some_and(|o| o.playback == omake::Playback::Playing)
        {
            mixer.set_paused(TITLE_CHANNEL, frozen);
        }
    }

    fn cover(&mut self) -> Option<Arc<Sprite>> {
        self.e.assets.picture("GD\\SYS\\T_TCLOGO")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::tests::game_dir;
    use vnr_core::Mixer;

    fn open() -> Option<Game> {
        let dir = game_dir()?;
        Some(Game::new(&dir, crate::TITLE.into(), None, None).unwrap())
    }

    /// Runs frames with `input` on each, until `done` or `limit` frames.
    fn run_until(
        game: &mut Game,
        canvas: &mut Canvas,
        mixer: &Mixer,
        limit: u64,
        input: impl Fn(&Game) -> Vec<InputEvent>,
        done: impl Fn(&Game) -> bool,
    ) -> bool {
        for _ in 0..limit {
            if done(game) {
                return true;
            }
            let events = input(game);
            let number = game.e.frame + 1;
            let mut frame = Frame {
                number,
                input: &events,
                canvas,
                mixer,
            };
            game.update(&mut frame);
        }
        done(game)
    }

    fn click() -> Vec<InputEvent> {
        vec![InputEvent::MouseDown {
            button: MouseButton::Left,
            x: 400,
            y: 300,
        }]
    }

    /// Plays `seasons` of book 0 in turn with skip held, taking choices
    /// by `pick`, each up to its end (no drawing, for speed). Returns the
    /// choices made and where each season ended.
    fn skip_route(pick: usize, seasons: &[usize]) -> Option<(usize, Vec<String>)> {
        let mut game = open()?;
        let mixer = Mixer::new(sound::CHANNELS);
        game.e.sound.mixer = Some(mixer.clone());
        game.e.player.skip_unread = true;
        game.start(Start::NewGame).unwrap();
        let mut choices = 0;
        let mut ends = Vec::new();
        let mut next = seasons.iter();
        let mut last_scene = String::new();
        let mut last_chars = 0;
        for n in 1..2_000_000u64 {
            game.e.frame = n;
            // The side window's pages fit it, as the original's must (it
            // stops with an error otherwise): 13 lines of 17 characters.
            let chars = game.e.page.chars();
            if chars != last_chars && game.e.window_mode == WindowMode::Normal {
                let lines =
                    window::layout(&mut game.e.font, &game.e.page, 22.0, 400.0, false).lines;
                assert!(lines <= 13, "{lines} lines in {}", game.e.scene_name);
            }
            last_chars = chars;
            match &game.e.mode {
                Mode::Choice { choices: c, .. } => {
                    // Searches loop until the right place is picked: vary
                    // the pick along the route.
                    let r = (pick as u64 * 2_654_435_761 + choices as u64 * 40_503) >> 7;
                    let c = c[r as usize % c.len()].clone();
                    game.vm.choose(&c);
                    game.e.page.clear();
                    game.e.mode = Mode::Running;
                    choices += 1;
                }
                Mode::Title(_) => {
                    if game.season_from.is_some() || !ends.is_empty() || choices > 0 {
                        ends.push(last_scene.clone());
                    }
                    let Some(&season) = next.next() else {
                        eprintln!(
                            "pick {pick}: {choices} choices, {} messages, ends {ends:?}",
                            game.e.messages_shown
                        );
                        return Some((choices, ends));
                    };
                    game.title_action(Action::Start { book: 0, season });
                }
                // `END 3`, the end of winter, goes back to the menu.
                Mode::Ended(reason) if reason == "― END ―" && next.len() == 0 => {
                    ends.push(last_scene.clone());
                    eprintln!(
                        "pick {pick}: {choices} choices, {} messages, ends {ends:?}",
                        game.e.messages_shown
                    );
                    return Some((choices, ends));
                }
                Mode::Ended(reason) => {
                    panic!("pick {pick}: ended ({reason}) in {}", game.e.scene_name)
                }
                _ => {}
            }
            if !game.e.scene_name.is_empty() {
                last_scene.clone_from(&game.e.scene_name);
            }
            game.e.skipping = true;
            let frame_input = [InputEvent::KeyDown(Key::Control)];
            let mut canvas = Canvas::new(1, 1);
            let frame = Frame {
                number: n,
                input: &frame_input,
                canvas: &mut canvas,
                mixer: &mixer,
            };
            game.input(&frame);
            game.run();
            game.e.scene.finish();
        }
        panic!("no end at {:?} in {}", game.vm.pc, game.e.scene_name);
    }

    #[test]
    fn routes_reach_an_ending_while_skipping() {
        for pick in 0..3 {
            let Some((choices, ends)) = skip_route(pick, &[1, 2, 3, 4, 5]) else {
                return;
            };
            assert_eq!(ends.len(), 5, "pick {pick}: {ends:?}");
            assert!(choices > 3, "pick {pick}: {choices} choices");
        }
    }

    /// A route of `tests/data/routes.txt`.
    #[derive(Debug, Default)]
    struct Route {
        name: String,
        book: usize,
        seasons: Vec<usize>,
        choices: Vec<String>,
        heroines: Option<[u32; 5]>,
        mark: Option<u32>,
        extra: Option<u32>,
    }

    fn routes() -> Vec<Route> {
        let mut routes: Vec<Route> = Vec::new();
        for line in include_str!("../tests/data/routes.txt").lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            let numbers = || -> Vec<u32> {
                rest.split_whitespace()
                    .map(|n| n.parse().unwrap_or_else(|_| panic!("not a number: {line}")))
                    .collect()
            };
            if word == "route" {
                routes.push(Route {
                    name: rest.to_string(),
                    ..Route::default()
                });
                continue;
            }
            let route = routes.last_mut().expect("a line before the first route");
            match word {
                "book" => route.book = numbers()[0] as usize,
                "seasons" => route.seasons = numbers().iter().map(|&n| n as usize).collect(),
                "heroines" => route.heroines = Some(numbers().try_into().expect("five endings")),
                "mark" => route.mark = Some(numbers()[0]),
                "extra" => route.extra = Some(numbers()[0]),
                _ => route.choices.push(line.to_string()),
            }
        }
        routes
    }

    /// Plays `route` from the title with skip held, making its choices;
    /// returns the scene each season ended in.
    fn play_route(game: &mut Game, mixer: &Mixer, route: &Route) -> Vec<String> {
        let name = &route.name;
        let mut choices = route.choices.iter();
        let mut made = 0;
        let mut seasons = route.seasons.iter();
        let mut playing = false;
        let mut ends = Vec::new();
        let mut last_scene = String::new();
        for _ in 0..4_000_000u64 {
            game.e.frame += 1;
            match &game.e.mode {
                Mode::Choice {
                    choices: offered, ..
                } => {
                    let texts: Vec<&str> = offered
                        .iter()
                        .map(|c| c.text.trim_start_matches('▽'))
                        .collect();
                    let Some(wanted) = choices.next() else {
                        panic!(
                            "{name}: no choice left for {texts:?} in {}",
                            game.e.scene_name
                        );
                    };
                    let Some(i) = texts.iter().position(|t| t == wanted) else {
                        panic!(
                            "{name}: choice {made} {wanted:?} is not among {texts:?} in {}",
                            game.e.scene_name
                        );
                    };
                    let c = offered[i].clone();
                    game.vm.choose(&c);
                    game.e.page.clear();
                    game.e.mode = Mode::Running;
                    made += 1;
                }
                Mode::Title(_) => {
                    if playing {
                        ends.push(last_scene.clone());
                    }
                    let Some(&season) = seasons.next() else {
                        assert_eq!(
                            choices.next(),
                            None,
                            "{name}: choices left after {made}, ends {ends:?}"
                        );
                        return ends;
                    };
                    playing = true;
                    game.title_action(Action::Start {
                        book: route.book,
                        season,
                    });
                }
                Mode::Ended(reason) => {
                    panic!("{name}: ended ({reason}) in {}", game.e.scene_name)
                }
                _ => {}
            }
            if !game.e.scene_name.is_empty() {
                last_scene.clone_from(&game.e.scene_name);
            }
            game.e.skipping = true;
            let frame_input = [InputEvent::KeyDown(Key::Control)];
            let mut canvas = Canvas::new(1, 1);
            let frame = Frame {
                number: game.e.frame,
                input: &frame_input,
                canvas: &mut canvas,
                mixer,
            };
            game.input(&frame);
            game.run();
            game.e.scene.finish();
        }
        panic!(
            "{name}: no end at {:?} in {}",
            game.vm.pc, game.e.scene_name
        );
    }

    /// Plays every route of the walkthrough in turn on one game
    /// (`TCD3_ROUTE` names the last one to play).
    #[test]
    fn routes_of_the_walkthrough() {
        let Some(mut game) = open() else { return };
        let last = std::env::var("TCD3_ROUTE").ok();
        let mixer = Mixer::new(sound::CHANNELS);
        game.e.sound.mixer = Some(mixer.clone());
        game.e.player.skip_unread = true;
        game.start(Start::NewGame).unwrap();
        // The end of winter goes back to the books, not to the menu.
        game.universal = false;
        for route in routes() {
            let ends = play_route(&mut game, &mixer, &route);
            let data = &game.system.data;
            let book = route.book;
            let bits = data.heroines(book);
            let heroines: [u32; 5] = std::array::from_fn(|k| (bits >> (2 * k)) & 3);
            let extra = data.get(crate::system::setting::EX_SC, book);
            eprintln!(
                "== {}: ends {ends:?}, heroines {heroines:?}, mark {}, extra {extra}",
                route.name,
                data.mark(book)
            );
            let name = &route.name;
            assert_eq!(ends.len(), route.seasons.len(), "{name}: {ends:?}");
            if let Some(wanted) = route.heroines {
                assert_eq!(heroines, wanted, "{name}: the endings");
            }
            if let Some(wanted) = route.mark {
                assert_eq!(data.mark(book), wanted, "{name}: the bookmark");
            }
            if let Some(wanted) = route.extra {
                assert_eq!(extra, wanted, "{name}: the extra scenarios");
            }
            if last.as_deref() == Some(name.as_str()) {
                break;
            }
        }
    }

    /// Starts `season` of book 0 from the title.
    fn start_season(game: &mut Game, canvas: &mut Canvas, mixer: &Mixer, season: usize) {
        assert!(run_until(
            game,
            canvas,
            mixer,
            100,
            |_| vec![],
            |g| matches!(g.e.mode, Mode::Title(_))
        ));
        game.title_action(Action::Start { book: 0, season });
    }

    #[test]
    fn every_memory_replays_to_its_end() {
        let Some(mut game) = open() else { return };
        let mixer = Mixer::new(sound::CHANNELS);
        game.e.sound.mixer = Some(mixer.clone());
        game.e.player.skip_unread = true;
        let scenes = game.scenes();
        assert_eq!(scenes.len(), 28);
        for scene in scenes {
            game.start(Start::Scene(scene.id.clone())).unwrap();
            let mut ended = None;
            for n in 1..200_000u64 {
                game.e.frame = n;
                if let Mode::Choice { choices, .. } = &game.e.mode {
                    let c = choices[0].clone();
                    game.vm.choose(&c);
                    game.e.page.clear();
                    game.e.mode = Mode::Running;
                }
                if game.e.event.take() == Some(SessionEvent::ToMenu) {
                    ended = Some(game.e.scene_name.clone());
                    break;
                }
                assert!(
                    !matches!(game.e.mode, Mode::Title(_)),
                    "{}: the title",
                    scene.id
                );
                game.e.skipping = true;
                let frame_input = [InputEvent::KeyDown(Key::Control)];
                let mut canvas = Canvas::new(1, 1);
                let frame = Frame {
                    number: n,
                    input: &frame_input,
                    canvas: &mut canvas,
                    mixer: &mixer,
                };
                game.input(&frame);
                game.run();
                game.keep_flags();
                game.e.scene.finish();
            }
            assert!(ended.is_some(), "{} did not end", scene.id);
        }
        // The scenes showed CGs.
        assert!(game.gallery().iter().any(GalleryEntry::seen));
    }

    #[test]
    fn plays_the_opening_movie() {
        let Some(mut game) = open() else { return };
        let scenes = game.scenes();
        assert_eq!(scenes[0].id, MOVIE_SCENE);
        assert!(game.scene_thumbnail(0).is_some());
        game.start(Start::Scene(MOVIE_SCENE.into())).unwrap();
        let mixer = Mixer::new(sound::CHANNELS);
        let mut canvas = Canvas::new(800, 600);
        // One frame of sound per frame, as the audio device would take.
        let mut sound = vec![0i16; 2 * 44_100 / vnr_core::FPS as usize];
        let mut number = 0;
        let mut run = |game: &mut Game, canvas: &mut Canvas, frames: u64, input: &[InputEvent]| {
            let mut event = SessionEvent::Continue;
            for _ in 0..frames {
                number += 1;
                let mut frame = Frame {
                    number,
                    input,
                    canvas,
                    mixer: &mixer,
                };
                event = game.update(&mut frame);
                mixer.mix(&mut sound);
                if event != SessionEvent::Continue {
                    break;
                }
            }
            event
        };
        run(&mut game, &mut canvas, 1, &[]);
        assert!(matches!(game.e.mode, Mode::Movie));
        assert!(mixer.is_playing(MOVIE_CHANNEL));

        // 20 seconds in: a picture over the whole screen.
        run(&mut game, &mut canvas, 20 * 60, &[]);
        assert!(matches!(game.e.mode, Mode::Movie));
        if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
            canvas
                .save_png(&PathBuf::from(dir).join("tcd3_movie.png"))
                .unwrap();
        }
        let lit = (0..600)
            .step_by(20)
            .flat_map(|y| (0..800).step_by(20).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = canvas.pixel(x, y);
                p.r.max(p.g).max(p.b) > 40
            })
            .count();
        assert!(lit > 100, "{lit} lit samples");

        // Behind a menu the sound holds.
        let position = mixer.position(MOVIE_CHANNEL);
        game.freeze(true);
        mixer.mix(&mut [0i16; 1470]);
        assert_eq!(mixer.position(MOVIE_CHANNEL), position);
        game.freeze(false);

        // A click ends it and goes back to the menu.
        assert_eq!(
            run(&mut game, &mut canvas, 2, &click()),
            SessionEvent::ToMenu
        );
        assert!(!mixer.is_playing(MOVIE_CHANNEL));
    }

    #[test]
    fn the_settings_screen_changes_the_settings() {
        let Some(mut game) = open() else { return };
        let mixer = Mixer::new(sound::CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.system.data.settings[0] = 1;
        game.start(Start::OriginalTitle).unwrap();
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            100,
            |_| vec![],
            |g| matches!(g.e.mode, Mode::Title(_))
        ));
        let at = |x, y| {
            vec![
                InputEvent::MouseMove { x, y },
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                },
            ]
        };
        // 設定 on the title.
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| at(80, 490),
            |_| false,
        );
        assert!(game.config.as_ref().is_some_and(|c| c.title));
        assert!(game.own_screen());
        // 縦書き, and the music muted.
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| at(350, 160),
            |_| false,
        );
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| at(730, 365),
            |_| false,
        );
        assert_eq!(game.system.data.settings[16], 1);
        assert!(game.e.options.vertical);
        assert!(game.e.options.mute[0]);
        assert_eq!(game.e.volumes()[0], 0);
        // The voice slider, near its left end.
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| at(450 + 50, 505),
            |_| false,
        );
        let changed = game.changed_settings().expect("settings for VNRevival");
        assert_eq!(changed.voice, 2);
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| {
                vec![InputEvent::MouseUp {
                    button: MouseButton::Left,
                    x: 500,
                    y: 505,
                }]
            },
            |_| false,
        );
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| vec![InputEvent::MouseMove { x: 650, y: 160 }],
            |_| false,
        );
        if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
            canvas
                .save_png(&PathBuf::from(dir).join("tcd3_config.png"))
                .unwrap();
        }
        // 戻る: back to the title.
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| at(690, 555),
            |_| false,
        );
        assert!(game.config.is_none());
        assert!(matches!(game.e.mode, Mode::Title(_)));
    }

    #[test]
    fn the_title_shows_the_books_and_the_seasons() {
        let Some(mut game) = open() else { return };
        let mixer = Mixer::new(sound::CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        // The opening movie has played before.
        game.system.data.settings[0] = 1;
        game.start(Start::OriginalTitle).unwrap();
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            100,
            |_| vec![],
            |g| { matches!(g.e.mode, Mode::Title(_)) }
        ));
        let hover = |x, y| vec![InputEvent::MouseMove { x, y }];
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| hover(8 + 80, 71 + 60),
            |_| false,
        );
        assert!(
            game.e.sound.playing[TITLE_CHANNEL]
                .as_ref()
                .is_some_and(|p| p.file == TITLE_MUSIC)
        );
        let shot = |canvas: &Canvas, name: &str| {
            if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
                canvas.save_png(&PathBuf::from(dir).join(name)).unwrap();
            }
        };
        shot(&canvas, "tcd3_title.png");
        // 最初から of the first book: the season select.
        let press = |x, y| {
            vec![InputEvent::MouseDown {
                button: MouseButton::Left,
                x,
                y,
            }]
        };
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| press(8 + 80, 71 + 60),
            |_| false,
        );
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| hover(100, 100),
            |_| false,
        );
        let Mode::Title(title) = &game.e.mode else {
            panic!("left the title")
        };
        assert_eq!(title.page, screens::Page::Seasons);
        shot(&canvas, "tcd3_seasons.png");
        // The first season starts the prologue.
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| press(100, 100),
            |_| false,
        );
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            2000,
            |_| vec![],
            |g| { matches!(g.e.mode, Mode::Message { .. }) }
        ));
        assert_eq!(game.season, 1);
    }

    /// The title's 閲覧, 回想 and 鑑賞 open the original's own screens; a
    /// memory picked there comes back to its page when it ends.
    #[test]
    fn the_titles_extras_are_the_originals() {
        let Some(mut game) = open() else { return };
        let mixer = Mixer::new(sound::CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.system.data.settings[0] = 1;
        // GRP42 seen, and the first memory open.
        let grp42 = game.extras.cg("GRP42").unwrap();
        extras::set_bit(&mut game.system.data.cg_seen, grp42);
        let mut vm = game.fresh_machine().unwrap();
        game.system.data.lend(&mut vm);
        vm.set_flag(game.extras.memories[0].flag, true);
        game.system.data.keep(&vm);
        game.start(Start::OriginalTitle).unwrap();
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            100,
            |_| vec![],
            |g| matches!(g.e.mode, Mode::Title(_))
        ));
        let shot = |canvas: &Canvas, name: &str| {
            if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
                canvas.save_png(&PathBuf::from(dir).join(name)).unwrap();
            }
        };
        let press = |x, y| {
            vec![InputEvent::MouseDown {
                button: MouseButton::Left,
                x,
                y,
            }]
        };
        let step = |game: &mut Game, canvas: &mut Canvas, events: Vec<InputEvent>| {
            run_until(game, canvas, &mixer, 1, |_| events.clone(), |_| false);
        };
        // 閲覧: the gallery, on the page of GRP42.
        step(&mut game, &mut canvas, press(700, 20));
        assert!(
            game.omake
                .as_ref()
                .is_some_and(|o| o.screen == omake::Screen::Gallery)
        );
        assert!(!game.at_title() && game.own_screen());
        let page = extras::CG_PAGES
            .iter()
            .position(|p| (p.1..p.1 + p.2).contains(&grp42))
            .unwrap();
        let slot = grp42 - extras::CG_PAGES[page].1;
        step(&mut game, &mut canvas, press(45 + 57 * page as i32 + 5, 65));
        step(
            &mut game,
            &mut canvas,
            vec![InputEvent::MouseMove { x: 700, y: 20 }],
        );
        shot(&canvas, "tcd3_eturan.png");
        let (x, y) = (
            82 + 164 * (slot % 4) as i32 + 10,
            91 + 123 * (slot / 4) as i32 + 10,
        );
        step(&mut game, &mut canvas, press(x, y));
        assert_eq!(game.omake.as_ref().unwrap().view.map(|v| v.cg), Some(grp42));
        // It is wider than the screen: it scrolls.
        run_until(&mut game, &mut canvas, &mixer, 120, |_| vec![], |_| false);
        let now = game.e.frame;
        assert!(game.omake.as_ref().unwrap().view.unwrap().offset(now) > 0);
        shot(&canvas, "tcd3_eturan_view.png");
        step(&mut game, &mut canvas, press(10, 10));
        assert_eq!(game.omake.as_ref().unwrap().view, None);
        // Right: back to the title.
        step(
            &mut game,
            &mut canvas,
            vec![InputEvent::MouseDown {
                button: MouseButton::Right,
                x: 10,
                y: 10,
            }],
        );
        assert!(game.omake.is_none() && game.at_title());
        // 回想: the first memory plays, then its page comes back.
        step(&mut game, &mut canvas, press(700, 70));
        assert!(
            game.omake
                .as_ref()
                .is_some_and(|o| o.screen == omake::Screen::Memories)
        );
        shot(&canvas, "tcd3_kaisou.png");
        step(&mut game, &mut canvas, press(100, 100));
        assert!(game.omake.is_none() && game.in_scene());
        game.e.player.skip_unread = true;
        let back = run_until(
            &mut game,
            &mut canvas,
            &mixer,
            100_000,
            |g| {
                if let Mode::Choice { .. } = g.e.mode {
                    return press(400, 300);
                }
                vec![InputEvent::KeyDown(Key::Control)]
            },
            |g| g.omake.is_some(),
        );
        assert!(back, "the memory did not come back");
        let omake = game.omake.as_ref().unwrap();
        assert_eq!((omake.screen, omake.page), (omake::Screen::Memories, 0));
        assert!(!game.in_scene());
        // Left early from the pause menu: back to the same page.
        step(&mut game, &mut canvas, press(100, 100));
        run_until(&mut game, &mut canvas, &mixer, 60, |_| vec![], |_| false);
        assert!(game.in_scene());
        game.leave_scene();
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1000,
            |_| vec![],
            |g| g.omake.is_some()
        ));
        step(&mut game, &mut canvas, press(700, 30));
        // 鑑賞 (open once winter is finished): the first track plays.
        game.open_omake(2, 0);
        assert!(!game.e.sound.playing[TITLE_CHANNEL].is_some());
        step(&mut game, &mut canvas, press(520, 520));
        assert_eq!(
            game.e.sound.playing[TITLE_CHANNEL]
                .as_ref()
                .map(|p| p.file.as_str()),
            Some(game.extras.songs[0].file.as_str())
        );
        shot(&canvas, "tcd3_kansyou.png");
        step(&mut game, &mut canvas, press(700, 30));
        assert!(
            game.e.sound.playing[TITLE_CHANNEL]
                .as_ref()
                .is_some_and(|p| p.file == TITLE_MUSIC)
        );
    }

    /// The install's `SYSTEM.DAT` lists the scenes the original left; the
    /// prologue is scene 0 and comes in as its label.
    #[test]
    fn the_originals_scenes_come_in_as_labels() {
        let Some(mut game) = open() else { return };
        let original = vnr_core::resolve_ci(&game.root, "SAVE/SYSTEM.DAT")
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|d| topcat_tcd3::save::SystemData::parse(&d).ok());
        let Some(original) = original.filter(|s| !s.scenes_visited().is_empty()) else {
            eprintln!("no SYSTEM.DAT with scenes visited, skipping");
            return;
        };
        let dir = std::env::temp_dir().join(format!("vnr-tcd3-scenes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        game.set_data_dir(Some(dir.clone()));
        let done = &game.system.data.scenes_done;
        assert_eq!(done.len(), original.scenes_visited().len(), "{done:?}");
        assert!(done.iter().any(|s| s == "S0-R0-00-A"), "{done:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_notebook_saves_and_loads() {
        let Some(mut game) = open() else { return };
        let dir = std::env::temp_dir().join(format!("vnr-tcd3-sl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        game.set_data_dir(Some(dir.clone()));
        let mixer = Mixer::new(sound::CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::NewGame).unwrap();
        start_season(&mut game, &mut canvas, &mixer, 1);
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            20000,
            |g| { if g.e.frame % 2 == 0 { click() } else { vec![] } },
            |g| g.e.messages_shown >= 5 && matches!(g.e.mode, Mode::Message { .. })
        ));
        let at = |x, y| {
            vec![
                InputEvent::MouseMove { x, y },
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                },
            ]
        };
        let (ox, oy) = sl::GAME_AT;
        // Row 3 of the first page, confirmed.
        game.open_sl(true, false);
        assert!(game.own_screen());
        run_until(&mut game, &mut canvas, &mixer, 1, |_| vec![], |_| false);
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| at(ox + 310, oy + 30 + 32 + 4),
            |_| false,
        );
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| at(320, 320),
            |_| false,
        );
        assert!(dir.join("slot03.json").exists());
        assert!(dir.join("slot03.png").exists());
        assert_eq!(game.system.data.last_slots[0], Some(2));
        let shown = game.e.messages_shown;
        let text = game.e.history.back().unwrap().text.clone();
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| {
                vec![InputEvent::MouseMove {
                    x: ox + 310,
                    y: oy + 30 + 32 + 4,
                }]
            },
            |_| false,
        );
        if let Some(out) = std::env::var_os("VNR_SHOT_DIR") {
            canvas
                .save_png(&PathBuf::from(out).join("tcd3_save.png"))
                .unwrap();
        }
        // Out of the screen.
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| {
                vec![InputEvent::MouseDown {
                    button: MouseButton::Right,
                    x: 10,
                    y: 10,
                }]
            },
            |_| false,
        );
        assert!(game.sl.is_none());
        // On a few messages, then the load screen back to the save.
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            2000,
            |g| {
                if g.e.frame % 2 == 0 { click() } else { vec![] }
            },
            |g| g.e.messages_shown >= shown + 3 && matches!(g.e.mode, Mode::Message { .. }),
        );
        game.open_sl(false, false);
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| at(ox + 310, oy + 30 + 32 + 4),
            |_| false,
        );
        if let Some(out) = std::env::var_os("VNR_SHOT_DIR") {
            canvas
                .save_png(&PathBuf::from(out).join("tcd3_load.png"))
                .unwrap();
        }
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| at(320, 320),
            |_| false,
        );
        assert!(game.sl.is_none());
        assert_eq!(game.e.history.back().unwrap().text, text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_history_shows_the_pages_again() {
        let Some(mut game) = open() else { return };
        let mixer = Mixer::new(sound::CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::NewGame).unwrap();
        start_season(&mut game, &mut canvas, &mixer, 1);
        // Into the side window, a few pages on.
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            40000,
            |g| { if g.e.frame % 2 == 0 { click() } else { vec![] } },
            |g| g.rec_pages().len() >= 6
                && g.e.window_mode == WindowMode::Normal
                && matches!(g.e.mode, Mode::Message { .. })
        ));
        let pages = game.rec_pages();
        assert!(pages.iter().all(|r| !r.is_empty()));
        assert!(game.open_history());
        assert!(game.own_screen());
        assert_eq!(game.rec.as_ref().unwrap().page, pages.len() - 1);
        // The last page is the window's.
        let (page, starts, event) = game.rec_page(pages.len() - 1).unwrap();
        assert!(!event);
        assert_eq!(page.chars(), game.e.page.chars());
        assert_eq!(starts.len(), pages.last().unwrap().len());
        let wheel = |steps| vec![InputEvent::Wheel(steps)];
        run_until(&mut game, &mut canvas, &mixer, 1, |_| wheel(1), |_| false);
        assert_eq!(game.rec.as_ref().unwrap().page, pages.len() - 2);
        // The game holds meanwhile.
        let frame_mode = std::mem::discriminant(&game.e.mode);
        run_until(&mut game, &mut canvas, &mixer, 30, |_| vec![], |_| false);
        assert_eq!(std::mem::discriminant(&game.e.mode), frame_mode);
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| vec![InputEvent::MouseMove { x: 715, y: 250 }],
            |_| false,
        );
        if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
            let mut surface = Surface::unscaled(&mut canvas);
            game.draw_text(&mut surface);
            canvas
                .save_png(&PathBuf::from(dir).join("tcd3_history.png"))
                .unwrap();
        }
        // On past the last page closes it.
        run_until(&mut game, &mut canvas, &mixer, 1, |_| wheel(-1), |_| false);
        assert!(game.rec.is_some());
        run_until(&mut game, &mut canvas, &mixer, 1, |_| wheel(-1), |_| false);
        assert!(game.rec.is_none());
    }

    #[test]
    fn writes_the_side_window_vertically() {
        let Some(mut game) = open() else { return };
        let mixer = Mixer::new(sound::CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.e.options.vertical = true;
        game.start(Start::NewGame).unwrap();
        start_season(&mut game, &mut canvas, &mixer, 1);
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            20000,
            |g| { if g.e.frame % 2 == 0 { click() } else { vec![] } },
            |g| g.e.page.blocks.len() >= 2 && g.e.window_mode == WindowMode::Normal
        ));
        let frame = game.e.ui.frame(game.e.window_mode.frame(true)).unwrap();
        assert_eq!(frame.window.name, "NOR2");
        let shot = |canvas: &Canvas, name: &str| {
            if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
                canvas.save_png(&PathBuf::from(dir).join(name)).unwrap();
            }
        };
        shot(&canvas, "tcd3_vertical_window.png");
        // Columns of at most 17 characters, the names in them.
        let size = game.e.player.text_px();
        let (_, along) = frame.room();
        let layout = window::layout(&mut game.e.font, &game.e.page, size, along, true);
        assert!(layout.lines >= 2);
        let first = &layout.items[0];
        assert_eq!((first.text.as_str(), first.line), ("雨音", 0));
        // The history writes vertically too.
        assert!(game.open_history());
        run_until(&mut game, &mut canvas, &mixer, 2, |_| vec![], |_| false);
        shot(&canvas, "tcd3_vertical_rec.png");
        game.rec = None;
        // The first choice, in columns.
        game.e.player.skip_unread = true;
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            200_000,
            |g| {
                if g.e.frame % 2 == 0 && !matches!(g.e.mode, Mode::Choice { .. }) {
                    click()
                } else {
                    vec![]
                }
            },
            |g| matches!(g.e.mode, Mode::Choice { .. })
        ));
        run_until(&mut game, &mut canvas, &mixer, 2, |_| vec![], |_| false);
        // After the text and a blank column, two columns apart.
        let rows = game.choice_rows(2);
        assert_eq!(rows[0].1, 56);
        assert_eq!(rows[0].0 - rows[1].0, 60);
        let layout = window::layout(&mut game.e.font, &game.e.page, size, along, true);
        assert_eq!(rows[0].0, 745 - 30 * (layout.lines as i32 + 1));
        shot(&canvas, "tcd3_vertical_choice.png");
        // On an empty page they start in the first column.
        game.e.page.clear();
        assert_eq!(game.choice_rows(1)[0], (745, 56, 30, 416));
    }

    #[test]
    fn a_translation_changes_messages_names_and_choices() {
        let Some(mut game) = open() else { return };
        let mods = std::env::temp_dir().join(format!("vnr-tcd3-mods-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&mods);
        let text_dir = mods.join("en").join(mods::TEXT_DIR);
        std::fs::create_dir_all(&text_dir).unwrap();
        std::fs::write(
            mods.join("en").join(mods::INFO_FILE),
            r#"{"name": "English"}"#,
        )
        .unwrap();
        // A choice of some script, and the scripts with the texts below.
        let program = &game.program;
        let (choice_script, choice) = (program.codes.iter().enumerate())
            .find_map(|(i, c)| {
                tcd3_text::analyze(&c.script, &program.speakers)
                    .into_iter()
                    .find(|e| e.role == Role::Choice)
                    .map(|e| (i, e))
            })
            .unwrap();
        for (i, code) in program.codes.iter().enumerate() {
            let mut catalog = tcd3_text::export(&code.name, &code.script, &program.speakers, "en");
            let mut any = false;
            for m in &mut catalog.messages {
                m.string = match m.id.as_str() {
                    "雨音" => "Amane".into(),
                    "新しい年度、新しい年。" => "A new school year, a new year.".into(),
                    id if i == choice_script && id == choice.text => "Choice one".into(),
                    _ => continue,
                };
                any = true;
            }
            if any {
                let file = format!("{}.po", tcd3_text::script_key(&code.name));
                std::fs::write(text_dir.join(file), catalog.write()).unwrap();
            }
        }
        game.set_mods_dir(Some(mods.clone()));
        let option = &game.options(Language::English)[0];
        assert_eq!(option.value, "");
        assert!(
            option
                .choices
                .iter()
                .any(|(id, label)| id == "en" && label == "English")
        );
        game.set_option(TRANSLATION_OPTION, "en").unwrap();
        assert_eq!(game.e.shown_name("雨音"), "Amane");
        assert_eq!(game.e.shown_name("ＭＥＳ"), "ＭＥＳ");
        let mut choices = vec![Choice {
            text: choice.text.clone(),
            offset: choice.offset,
            to: Pc {
                script: choice_script,
                record: 0,
            },
        }];
        game.e
            .translate_choices(&game.program, choice_script, &mut choices);
        assert_eq!(choices[0].text, "Choice one");

        let mixer = Mixer::new(sound::CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::NewGame).unwrap();
        start_season(&mut game, &mut canvas, &mixer, 1);
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            2000,
            |_| vec![],
            |g| { matches!(g.e.mode, Mode::Message { .. }) }
        ));
        assert_eq!(
            game.e.history.back().unwrap().text,
            "A new school year, a new year."
        );
        // Back to the original; an unknown mod is refused.
        game.set_option(TRANSLATION_OPTION, "").unwrap();
        assert_eq!(game.e.shown_name("雨音"), "雨音");
        assert!(game.set_option(TRANSLATION_OPTION, "missing").is_err());
        let _ = std::fs::remove_dir_all(&mods);
    }

    #[test]
    fn plays_the_prologue() {
        let Some(mut game) = open() else { return };
        let mixer = Mixer::new(sound::CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::NewGame).unwrap();
        start_season(&mut game, &mut canvas, &mixer, 1);
        // The first message: narration in the event window.
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            2000,
            |_| vec![],
            |g| { matches!(g.e.mode, Mode::Message { .. }) }
        ));
        assert_eq!(game.e.window_mode, WindowMode::Event);
        assert_eq!(game.e.scene.file(Place::Background), Some("BGT_SIGYOU"));
        assert!(
            game.e.sound.playing[14]
                .as_ref()
                .is_some_and(|p| p.file == "BG_GAKKOU")
        );
        assert_eq!(
            game.e.history.back().unwrap().text,
            "新しい年度、新しい年。"
        );
        // Clicking on reaches the side window with the names in the text.
        assert!(run_until(
            &mut game,
            &mut canvas,
            &mixer,
            20000,
            |g| { if g.e.frame % 2 == 0 { click() } else { vec![] } },
            |g| g.e.page.blocks.len() >= 2 && g.e.window_mode == WindowMode::Normal
        ));
        let first = &game.e.page.blocks[0];
        assert_eq!(first.spans[0], text::Span::Text("雨音".into()));
        assert_eq!(first.color, [255, 195, 255]);
        if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
            canvas
                .save_png(&PathBuf::from(dir).join("tcd3_side_window.png"))
                .unwrap();
        }
        // The cockpit: save asks for the save screen, W hides the window.
        let press = |x, y| {
            vec![InputEvent::MouseDown {
                button: MouseButton::Left,
                x,
                y,
            }]
        };
        let shown = game.e.page.clone();
        let events = press(350, 520);
        let mut frame = Frame {
            number: game.e.frame + 1,
            input: &events,
            canvas: &mut canvas,
            mixer: &mixer,
        };
        game.update(&mut frame);
        assert!(game.sl.as_ref().is_some_and(|sl| sl.saving));
        assert_eq!(game.e.page, shown, "the click went through to the text");
        game.sl = None;
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| press(735, 550),
            |_| false,
        );
        assert!(game.e.hidden);
        run_until(
            &mut game,
            &mut canvas,
            &mixer,
            1,
            |_| press(100, 100),
            |_| false,
        );
        assert!(!game.e.hidden);
        // Saving and loading keeps the page.
        let save = game.save().unwrap();
        let page = game.e.page.clone();
        game.load(&save).unwrap();
        assert_eq!(game.e.page, page);
    }
}
