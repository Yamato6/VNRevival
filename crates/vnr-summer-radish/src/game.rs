//! サマー・ラディッシュ・バケーション！！ running on the script machine.
//!
//! [`Machine`] stops at every function a module carries out; [`Game`]
//! does it and answers. What takes time in the original (a message, a
//! choice, a wait, a wipe) puts the game in a [`Mode`], and the answer
//! comes when it is over.
//!
//! While the machine goes back to a recorded step
//! ([`Machine::replaying`]) the requests only change the state; the scene
//! is drawn and the music started once it gets there.
//!
//! The game's own screens are not here yet: a new game goes past the
//! title and the name entry, uniforms and maps are plain choices, and the
//! movie and the shop's pictures are left out.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_mainsystem::xml_save::{Record, Value};
use overflow_mainsystem::xml_script::{BGM_FADE_MS, MAPS, PLACES, PLAYER_NAME_BASE};
use vnr_core::ui::Surface;
use vnr_core::{
    BackendError, Canvas, Clip, Color, FPS, Font, FontFamily, Frame, HistoryEntry, InputEvent, Key,
    Mixer, MouseButton, SaveData, Session, SessionEvent, Settings as PlayerSettings, Sprite, Start,
};
use vnr_mainsystem::game::{MOUTH_LEVEL, MOUTH_MS, MOUTH_PATTERN, MOUTH_WINDOW};
use vnr_mainsystem::message::{Input, Look, Message, Pace, Pen, State};
use vnr_mainsystem::stage::ScreenMouth;
use vnr_mainsystem::wipe::{Kind as WipeKind, Wipe};

use crate::assets::{self, Assets, Kind, effect_path, picture_path, voice_path};
use crate::config::{Config, NAMES};
use crate::stage::{self, Positions, Stage};
use crate::vm::{Answer, Line, Machine, Request, START, Stop};
use crate::window::{self, Button, Item, SPEAKERS, Shown, Window};

/// Mixer channels: music has two that take turns.
pub const CHANNEL_MUSIC: usize = 0;
pub const CHANNEL_SOUND: usize = 2;
pub const CHANNEL_VOICE: usize = 3;
const CHANNELS: usize = 4;

/// Steps of the script, and requests served, per frame at most.
const STEP_BUDGET: usize = 200_000;
const REQUEST_BUDGET: usize = 100_000;
const HISTORY_LIMIT: usize = 0x200;
/// `Bgm_Prepare` fades the track before out at this speed.
const CHANGE_SPEED: usize = 1;
/// `WAITTIME` and `WAITSE`: input does not end the wait.
const WAIT_HELD: i32 = 1;
/// `ChangePlayerName`: the hero's name differs from the default one, or
/// how it is read does.
const RENAMED: i32 = 1;
const READ_OTHERWISE: i32 = 2;

/// Set in the colour set of a sung line: its voice moves no mouth.
const SUNG: i32 = 0x8000;

/// The mouth of who speaks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Lip {
    character: i32,
    frame: usize,
}

/// Where the game is.
#[derive(Debug, Clone, PartialEq)]
enum Mode {
    /// The script runs.
    Running,
    Message,
    Choice {
        items: Vec<Item>,
        hover: Option<usize>,
    },
    /// Until this frame, the end of the effect or input.
    Wait {
        until: Option<u64>,
        effect: bool,
        held: bool,
    },
    /// Until the wipe is over.
    Wipe,
    /// The game is over and the interface was told.
    Ended,
}

/// One line of the history.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    speaker: Option<String>,
    text: String,
    voice: Option<String>,
}

/// The track that plays.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Track {
    name: String,
    looping: bool,
}

pub struct Game {
    title: String,
    root: PathBuf,
    vm: Machine,
    assets: Assets,
    config: Config,
    positions: Positions,
    window: Window,
    font: Font,
    player: PlayerSettings,
    look: Look,
    mixer: Option<Mixer>,
    frame: u64,
    mode: Mode,
    event: Option<SessionEvent>,
    /// On the way from `START` to the first scene, without the title.
    booting: bool,

    /// The screen being built and the one shown.
    stage: Stage,
    shown: Stage,
    shown_canvas: Canvas,
    wipe: Option<Wipe>,
    mouths: Vec<ScreenMouth>,
    lip: Option<Lip>,
    /// The step of the pattern the mouths are at, which goes on from line
    /// to line, and when they moved last.
    mouth_step: usize,
    mouth_moved: Option<u64>,

    /// The message on screen and its line.
    message: Option<(Message, Line)>,
    window_shown: bool,
    /// Hidden by the player until a click.
    window_hidden: bool,
    /// Milliseconds the mark of the window has been there.
    mark: Option<u64>,
    hover: Option<Button>,
    pointer: (i32, i32),
    overlay: bool,
    pen: Pen,

    music: Option<Track>,
    music_channel: usize,

    skipping: bool,
    auto: bool,
    /// Frames the finished message has waited.
    end_wait: u64,
    clicked: bool,
    history: Vec<Entry>,
}

fn load_font(player: &PlayerSettings) -> Result<Font, BackendError> {
    Ok(player
        .game_font
        .load(FontFamily::Gothic)
        .map_err(|e| format!("no font for the game's text: {e}"))?)
}

fn frames(ms: u64) -> u64 {
    (ms * u64::from(FPS)).div_ceil(1000)
}

impl Game {
    pub fn new(root: &Path, title: String) -> Result<Self, BackendError> {
        let library = Arc::new(assets::library(root)?);
        let mut assets = Assets::open(root)?;
        let config = Config::read(&assets.profile("CONFIG")?);
        let positions = Positions::read(&assets.profile("GRAPHIC")?);
        let window = Window::load(&mut assets)?;
        let player = PlayerSettings::default();
        let mut shown_canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        shown_canvas.clear(Color::BLACK);
        let mut vm = Machine::new(library);
        config.set_globals(&mut vm.globals.variables);
        Ok(Self {
            title,
            root: root.to_path_buf(),
            vm,
            assets,
            config,
            positions,
            window,
            font: load_font(&player)?,
            look: window::look(&player),
            player,
            mixer: None,
            frame: 0,
            mode: Mode::Ended,
            event: None,
            booting: false,
            stage: Stage::default(),
            shown: Stage::default(),
            shown_canvas,
            wipe: None,
            mouths: Vec::new(),
            lip: None,
            mouth_step: 0,
            mouth_moved: None,
            message: None,
            window_shown: false,
            window_hidden: false,
            mark: None,
            hover: None,
            pointer: (0, 0),
            overlay: false,
            pen: Pen::default(),
            music: None,
            music_channel: 0,
            skipping: false,
            auto: false,
            end_wait: 0,
            clicked: false,
            history: Vec::new(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The running script.
    pub fn script(&self) -> &str {
        self.vm.file()
    }

    /// Forgets the scene, the sound and the text.
    fn reset(&mut self) {
        self.silence();
        self.stage = Stage::default();
        self.shown = Stage::default();
        self.repaint();
        self.wipe = None;
        self.lip = None;
        self.message = None;
        self.window_shown = false;
        self.window_hidden = false;
        self.mark = None;
        self.music = None;
        self.skipping = false;
        self.end_wait = 0;
        self.history.clear();
        self.event = None;
        self.mode = Mode::Running;
    }

    fn end(&mut self) {
        self.silence();
        self.music = None;
        self.mode = Mode::Ended;
        self.event = Some(SessionEvent::ToMenu);
    }

    /// Goes back to the last of the recorded steps of a game.
    pub fn go_to(&mut self, steps: Vec<Record>) -> Result<(), String> {
        let last = (steps.len().checked_sub(1)).ok_or("the save has no steps")?;
        self.reset();
        self.booting = false;
        self.vm.set_history(steps);
        self.vm.replay_to(last)
    }

    // --- sound

    fn channel_volume(&self, channel: usize) -> u16 {
        PlayerSettings::volume(match channel {
            CHANNEL_SOUND => self.player.sound,
            CHANNEL_VOICE => self.player.voice,
            _ => self.player.music,
        })
    }

    fn apply_volumes(&self) {
        if let Some(mixer) = &self.mixer {
            for channel in 0..CHANNELS {
                mixer.set_volume(channel, self.channel_volume(channel));
            }
        }
    }

    fn play(&self, channel: usize, clip: Option<Arc<Clip>>) {
        let Some(mixer) = &self.mixer else { return };
        match clip {
            Some(clip) => mixer.play(channel, clip, self.channel_volume(channel)),
            None => mixer.stop(channel),
        }
    }

    fn stop(&self, channel: usize) {
        if let Some(mixer) = &self.mixer {
            mixer.stop(channel);
        }
    }

    fn playing(&self, channel: usize) -> bool {
        (self.mixer.as_ref()).is_some_and(|m| m.is_playing(channel))
    }

    /// Fades the playing track out over `BGM_FADE_MS[speed]`.
    fn fade_music(&mut self, speed: usize) {
        self.music = None;
        let ms = BGM_FADE_MS.get(speed).unwrap_or(&BGM_FADE_MS[0]);
        if let Some(mixer) = &self.mixer {
            let frames = *ms as usize * vnr_core::audio::SAMPLE_RATE as usize / 1000;
            mixer.fade_out(CHANNEL_MUSIC + self.music_channel, frames);
        }
    }

    fn stop_music(&mut self) {
        self.music = None;
        self.stop(CHANNEL_MUSIC);
        self.stop(CHANNEL_MUSIC + 1);
    }

    /// Starts the track of [`Game::music`] on the current channel.
    fn start_music(&mut self) {
        let Some(track) = self.music.clone() else {
            return;
        };
        // Without a mixer yet, the first frame starts it.
        if self.mixer.is_some() {
            let clip = self.assets.music(&track.name, track.looping);
            self.play(CHANNEL_MUSIC + self.music_channel, clip);
        }
    }

    /// `PLAYBGM` (`Bgm_Prepare` `0x10001f50`): the playing track goes on
    /// if it is this one, else it fades out while the new one starts on
    /// the other channel.
    fn play_music(&mut self, name: String, looping: bool) {
        let same = |t: &Track| t.name.to_uppercase() == name.to_uppercase();
        if self.music.as_ref().is_some_and(same) {
            return;
        }
        let start = !self.vm.replaying();
        if start {
            self.fade_music(CHANGE_SPEED);
            self.music_channel ^= 1;
        }
        self.music = (!name.is_empty()).then_some(Track { name, looping });
        if start {
            self.start_music();
        }
    }

    /// The voice of a line, if there is one and its character has it on.
    fn play_line_voice(&mut self, voice: &str) {
        // A name without a file is silent, and ends the voice before.
        let clip = self.assets.sound(&voice_path(voice));
        self.play(CHANNEL_VOICE, clip);
    }

    // --- pictures

    fn repaint(&mut self) {
        self.shown
            .paint(&mut self.shown_canvas, &mut self.assets, &self.positions);
        self.mouths = self.shown.mouths(&mut self.assets, &self.positions);
        self.mouth_step = 0;
    }

    /// Brings the screen being built in at once.
    fn show_stage(&mut self) {
        self.stage.lay_out(self.positions.0.len());
        self.shown = self.stage.clone();
        self.repaint();
    }

    /// `WIPE` (`Graphic_StartWipe` `0x100035f0`). White and black take
    /// the old screen's place at once and only the new one fades in
    /// (`Wipe_Fade.mod` `0x10001310`, with the flag at `+0x30` set).
    fn start_wipe(&mut self, kind: i32) {
        let old = self.shown_canvas.clone();
        self.show_stage();
        let new = self.shown_canvas.clone();
        let (kind, ms) = match kind {
            0 => return,
            1 => (WipeKind::Cross, 300),
            3 => (WipeKind::FromColor(Color::WHITE), 1000),
            4 => (WipeKind::FromColor(Color::BLACK), 1000),
            // The masks of 0x100 on are never used, nor in the packs.
            5 | 0x400..=0x6ff => (WipeKind::Cross, 3000),
            0x8000 => (WipeKind::Cross, 4000),
            _ => (WipeKind::Cross, 1000),
        };
        if self.skipping {
            return;
        }
        self.wipe = Some(Wipe::new(kind, old, new, self.frame, ms));
        self.mode = Mode::Wipe;
    }

    // --- text

    /// A name of the hero's: the game's, or the one across games.
    fn name(&self, i: usize) -> String {
        let key = format!("PlayerName{i:02}");
        let vm = &self.vm;
        match (vm.locals.get(&key)).or_else(|| vm.globals.variables.get(&key)) {
            Some(Value::Str(name)) => name.clone(),
            _ => String::new(),
        }
    }

    /// `ExpandPlayerNames` (`0x10003e20`).
    fn expand(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            match (c as u32).checked_sub(PLAYER_NAME_BASE as u32) {
                Some(n @ 0..8) => out.push_str(&self.name(n as usize)),
                _ => out.push(c),
            }
        }
        out
    }

    /// `SETDEFAULTNAME` (`Fn_SETDEFAULTNAME` `0x10001ca0`): the names
    /// typed last, or the game's own.
    fn default_names(&mut self) {
        let mut changed = 0;
        for i in 0..NAMES {
            let own = self.config.names[i].clone();
            let typed = match self.vm.globals.variables.get(&format!("ChangeName{i:02}")) {
                Some(Value::Str(name)) if !name.is_empty() => name.clone(),
                _ => own.clone(),
            };
            if typed != own {
                changed |= if i < 2 { RENAMED } else { READ_OTHERWISE };
            }
            (self.vm).set_local(&format!("PlayerName{i:02}"), Value::Str(typed));
        }
        self.vm.set_local("ChangePlayerName", Value::Int(changed));
    }

    fn renamed(&self, how: i32) -> bool {
        self.vm.local_int("ChangePlayerName") & how != 0
    }

    /// `Message_Show` (`0x10004030`).
    fn show_message(&mut self, line: Line) {
        let text = self.expand(&line.text);
        let character = line.style & 0xfff;
        let (color, on) = (self.config.character(line.style))
            .map_or((Color::WHITE, true), |c| (c.color, c.voice));
        let renamed =
            (line.renamed_voice.clone()).filter(|v| !v.is_empty() && self.renamed(READ_OTHERWISE));
        let voice = renamed.or_else(|| line.voice.clone()).filter(|_| on);
        self.lip = None;
        if let Some(voice) = &voice
            && !(self.skipping && self.may_skip(&line))
        {
            self.play_line_voice(voice);
            self.lip = (line.style & SUNG == 0).then_some(Lip {
                character,
                frame: 0,
            });
        }
        let speaker = match line.name_plate {
            0 if self.renamed(RENAMED) => Some(self.name(1)),
            n => (usize::try_from(n).ok())
                .and_then(|n| SPEAKERS.get(n))
                .map(|s| s.to_string()),
        };
        self.remember(Entry {
            speaker: speaker.clone(),
            text: text.clone(),
            voice: voice.clone(),
        });
        let mut message = Message::new(
            &mut self.font,
            None,
            &self.look,
            speaker.as_deref().unwrap_or(""),
            character,
            &text,
            color,
            voice,
        );
        message.set_width(&mut self.font, &self.look, self.window.text_width());
        self.message = Some((message, line));
        self.window_shown = true;
        self.mark = None;
        self.end_wait = 0;
        self.mode = Mode::Message;
    }

    fn remember(&mut self, entry: Entry) {
        self.history.push(entry);
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
    }

    /// Whether skipping passes a line.
    fn may_skip(&self, line: &Line) -> bool {
        self.player.skip_unread || line.seen
    }

    /// Asks for a choice; the window goes until the next message.
    fn ask(&mut self, items: Vec<Item>) {
        self.skipping = false;
        self.window_shown = false;
        self.mode = Mode::Choice { items, hover: None };
    }

    /// The places of a map the mouse can reach.
    fn map_items(&mut self, map: i32) -> Vec<Item> {
        let Some(map) = usize::try_from(map).ok().and_then(|m| MAPS.get(m)) else {
            return Vec::new();
        };
        let path = format!("GRAPHIC/{}", map.click_map);
        let areas = self.assets.click_map(&path).map(|m| m.ids);
        (map.places.iter().zip(1..))
            .filter(|(_, area)| areas.as_ref().is_none_or(|ids| ids.contains(area)))
            .map(|(&place, _)| Item {
                text: PLACES[usize::from(place)].to_string(),
                number: place.into(),
                seen: false,
            })
            .collect()
    }

    // --- the script

    fn answer(&mut self, answer: Answer) {
        self.mode = Mode::Running;
        if let Err(e) = self.vm.answer(answer) {
            eprintln!("{}: {e}", self.vm.file());
        }
    }

    fn done(&mut self) {
        self.answer(Answer::Done);
    }

    /// Runs the script until something takes time.
    fn run(&mut self) {
        for _ in 0..REQUEST_BUDGET {
            if self.mode != Mode::Running {
                return;
            }
            let replaying = self.vm.replaying();
            let stop = self.vm.run(STEP_BUDGET);
            if replaying && !self.vm.replaying() {
                self.show_stage();
                self.start_music();
            }
            if self.booting && self.vm.in_game() {
                self.booting = false;
            }
            match stop {
                Stop::Request(request) => self.serve(request),
                Stop::Budget => return,
                Stop::Error(e) => {
                    eprintln!("the script stopped: {e}");
                    self.end();
                }
                Stop::Quit(_) | Stop::NestedEnd(_) | Stop::Idle => self.end(),
            }
        }
    }

    /// Carries a request out, answering it now or once it is over.
    fn serve(&mut self, request: Request) {
        if self.booting && !matches!(request, Request::Uniform | Request::NameEntry) {
            // The way through the title shows and plays nothing.
            return self.answer(match request {
                Request::Title { .. } => Answer::Text("START".into()),
                _ => Answer::Done,
            });
        }
        match request {
            Request::Message(line) => return self.show_message(line),
            Request::Select(choices) => {
                let items = (choices.into_iter().zip(0..))
                    .filter(|(c, _)| c.enabled)
                    .map(|(c, number)| Item {
                        text: self.expand(&c.text),
                        number,
                        seen: c.seen,
                    })
                    .collect();
                return self.ask(items);
            }
            Request::Uniform => {
                let items = (["Ａ", "Ｂ", "Ｃ"].iter().zip(0..))
                    .map(|(name, number)| Item {
                        text: format!("制服{name}"),
                        number,
                        seen: false,
                    })
                    .collect();
                return self.ask(items);
            }
            Request::Map(map) => {
                let items = self.map_items(map);
                return self.ask(items);
            }
            Request::WaitTime { ms, flags } => {
                self.mode = Mode::Wait {
                    until: Some(self.frame + frames(ms.max(0) as u64)),
                    effect: false,
                    held: flags & WAIT_HELD != 0,
                };
                return;
            }
            Request::WaitSe { timeout, flags } => {
                self.mode = Mode::Wait {
                    until: (u64::try_from(timeout).ok()).map(|ms| self.frame + frames(ms)),
                    effect: true,
                    held: flags & WAIT_HELD != 0,
                };
                return;
            }
            Request::Wipe(kind) => {
                // The window stays over it.
                self.start_wipe(kind);
                if self.mode == Mode::Wipe {
                    return;
                }
            }
            Request::Title { .. } => {
                // The original's title is not there yet: the interface's.
                return self.end();
            }
            Request::MessageWindow(on) => self.window_shown = on && self.message.is_some(),
            Request::LoadBack(p) => self.stage.load_back(picture_path(Kind::Background, &p)),
            Request::LoadEvent(p) => self.stage.load_event(picture_path(Kind::Event, &p)),
            Request::LoadChar {
                picture,
                slot,
                position,
            } => {
                let path = picture_path(Kind::Character, &picture);
                self.stage.load_char(slot, path, position);
            }
            Request::LoadAddChar { picture, slot } => {
                let path = picture_path(Kind::Added, &picture);
                self.stage.load_added(slot, path);
            }
            Request::EraseChar(slot) => self.stage.erase_char(slot),
            Request::PlayBgm { name, looping } => self.play_music(name, looping),
            Request::FadeOutBgm { unless, speed } => {
                let kept = (self.music.as_ref())
                    .is_some_and(|t| t.name.to_uppercase() == unless.to_uppercase());
                if self.vm.replaying() && !kept {
                    self.stop_music();
                } else if !kept {
                    self.fade_music(usize::try_from(speed).unwrap_or(0));
                }
            }
            Request::StopBgm => self.stop_music(),
            Request::PlaySe(name) => {
                if !self.skipping {
                    let clip = self.assets.sound(&effect_path(&name));
                    self.play(CHANNEL_SOUND, clip);
                }
            }
            Request::StopSe => self.stop(CHANNEL_SOUND),
            Request::NameEntry | Request::DefaultName => self.default_names(),
            // Screens of the game's own that are not there yet.
            Request::Movie(_)
            | Request::ByteView(_)
            | Request::SoundMode(_)
            | Request::CgMode(_)
            | Request::ReplayMode(_) => {}
        }
        self.done();
    }

    // --- a frame

    fn input(&mut self, frame: &Frame<'_>) {
        self.clicked = false;
        let mut advance = false;
        let mut pick = None;
        let mut moved = None;
        let mut mouse_moved = false;
        let on_choice = matches!(self.mode, Mode::Choice { .. });
        for event in frame.input {
            match event {
                InputEvent::KeyDown(Key::Control) => self.skipping = !on_choice,
                InputEvent::KeyUp(Key::Control) => self.skipping = false,
                InputEvent::MouseMove { x, y } => {
                    self.pointer = (*x, *y);
                    mouse_moved = true;
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    self.pointer = (*x, *y);
                    if let Mode::Choice { items, .. } = &self.mode {
                        let at = (*x, *y);
                        pick = (self.window)
                            .choice_at(&mut self.font, items, &self.look, at)
                            .or(pick);
                        continue;
                    }
                    if self.window_hidden {
                        self.window_hidden = false;
                        continue;
                    }
                    let button = (self.window_shown && self.mode == Mode::Message)
                        .then(|| self.window.button_at(*x, *y))
                        .flatten();
                    match button {
                        Some(Button::Skip) => self.skipping = !self.skipping,
                        Some(Button::Backlog) => self.event = Some(SessionEvent::OpenHistory),
                        Some(Button::Auto) => self.event = Some(SessionEvent::ToggleAuto),
                        Some(Button::System) => self.event = Some(SessionEvent::OpenSettings),
                        Some(Button::Close) => self.window_hidden = true,
                        Some(Button::QuickSave) => self.event = Some(SessionEvent::QuickSave),
                        None => advance = true,
                    }
                }
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                } if self.mode == Mode::Message => self.window_hidden = !self.window_hidden,
                InputEvent::KeyDown(Key::Enter | Key::Space) => match &self.mode {
                    Mode::Choice { hover, .. } => pick = hover.or(pick),
                    _ if self.window_hidden => self.window_hidden = false,
                    _ => advance = true,
                },
                InputEvent::KeyDown(Key::Up) => moved = Some(-1),
                InputEvent::KeyDown(Key::Down) => moved = Some(1),
                InputEvent::Wheel(n) if *n > 0 && on_choice => moved = Some(-1),
                InputEvent::Wheel(n) if *n > 0 => self.event = Some(SessionEvent::OpenHistory),
                InputEvent::Wheel(n) if *n < 0 && on_choice => moved = Some(1),
                InputEvent::Wheel(n) if *n < 0 => advance = true,
                _ => {}
            }
        }
        self.hover = (self.mode == Mode::Message && self.window_shown)
            .then(|| self.window.button_at(self.pointer.0, self.pointer.1))
            .flatten();
        if let Mode::Choice { items, hover } = &mut self.mode {
            let n = items.len() as i32;
            if let Some(d) = moved.filter(|_| n > 0) {
                *hover = Some(match *hover {
                    Some(h) => (h as i32 + d).rem_euclid(n) as usize,
                    None if d > 0 => 0,
                    None => (n - 1) as usize,
                });
            } else if mouse_moved {
                *hover = (self.window).choice_at(&mut self.font, items, &self.look, self.pointer);
            }
        }
        self.clicked = advance && !self.window_hidden;
        if let Some(i) = pick {
            self.pick(i);
        }
    }

    /// The player took choice `i` of those on screen.
    fn pick(&mut self, i: usize) {
        let Mode::Choice { items, .. } = &self.mode else {
            return;
        };
        let Some(item) = items.get(i).cloned() else {
            return;
        };
        self.remember(Entry {
            speaker: None,
            text: format!("→ {}", item.text),
            voice: None,
        });
        self.answer(Answer::Number(item.number));
    }

    /// Moves what the game waits for on by one frame.
    fn tick(&mut self) {
        let click = self.clicked;
        match self.mode.clone() {
            Mode::Message => self.tick_message(),
            Mode::Wait {
                until,
                effect,
                held,
            } => {
                let over = until.is_some_and(|u| self.frame >= u)
                    || effect && !self.playing(CHANNEL_SOUND)
                    || !held && (click || self.skipping);
                if over {
                    if effect {
                        self.stop(CHANNEL_SOUND);
                    }
                    self.done();
                }
            }
            Mode::Wipe => {
                // A click ends it too (`Fn_WIPE` `0x10005110`).
                let over = (self.wipe.as_ref()).is_none_or(|w| w.done(self.frame));
                if over || click || self.skipping {
                    self.wipe = None;
                    self.done();
                }
            }
            Mode::Running | Mode::Choice { .. } | Mode::Ended => {}
        }
    }

    fn tick_message(&mut self) {
        if self.window_hidden {
            return;
        }
        let voice = self.playing(CHANNEL_VOICE);
        let Some((message, line)) = &mut self.message else {
            return self.done();
        };
        let skip = self.skipping && (self.player.skip_unread || line.seen);
        let waiting = matches!(message.state, State::Page | State::End);
        self.end_wait = if waiting { self.end_wait + 1 } else { 0 };
        let auto = self.auto
            && waiting
            && self.end_wait >= self.player.auto_wait(message.len())
            && !(self.player.wait_voice && voice);
        let input = Input {
            advance: self.clicked,
            skip,
            auto,
        };
        let ms = 1000 / u64::from(FPS);
        message.update(input, self.player.chars_per_second(), ms);
        // The mark waits for a click, or says that the text goes on alone.
        let marked = matches!(message.state, State::Page | State::End);
        self.mark =
            (marked || self.auto || self.skipping).then(|| self.mark.map_or(0, |shown| shown + ms));
        if message.state == State::Done {
            self.mark = None;
            self.stop(CHANNEL_VOICE);
            self.lip = None;
            self.done();
        }
    }

    /// Moves the mouths with the voice, with the pattern and the times of
    /// 妹でいこう！ (`FUN_10001f20` of `Graphic.sdll`, `DAT_10017040`).
    fn animate(&mut self) {
        let now = self.frame * 1000 / u64::from(FPS);
        let level = (self.mixer.as_ref()).and_then(|m| m.peak(CHANNEL_VOICE, MOUTH_WINDOW));
        let speaking = self.playing(CHANNEL_VOICE);
        let Some(lip) = &mut self.lip else { return };
        if (self.mouth_moved).is_none_or(|t| now < t || now >= t + MOUTH_MS) {
            self.mouth_moved = Some(now);
            lip.frame = match level {
                Some(l) if speaking && l > MOUTH_LEVEL => MOUTH_PATTERN[self.mouth_step],
                _ => 0,
            };
            self.mouth_step = (self.mouth_step + 1) % MOUTH_PATTERN.len();
        }
    }

    fn draw(&mut self, canvas: &mut Canvas) {
        self.pen = Pen::new(self.overlay);
        if let Some(wipe) = &self.wipe {
            wipe.draw(canvas, self.frame);
        } else {
            canvas.blend_from(&self.shown_canvas, 255);
            for m in &self.mouths {
                let frame = (self.lip.as_ref())
                    .filter(|l| l.character == m.character)
                    .map_or(0, |l| l.frame);
                m.draw(canvas, frame);
            }
        }
        if let Mode::Choice { items, hover } = &self.mode {
            (self.window).draw_choices(
                canvas,
                &mut self.font,
                &mut self.pen,
                items,
                *hover,
                &self.look,
            );
            return;
        }
        if !self.window_shown || self.window_hidden {
            return;
        }
        let pace = match (self.skipping, self.auto) {
            (true, _) => Pace::Skip,
            (_, true) => Pace::Auto,
            _ => Pace::Normal,
        };
        let can_save = self.can_save();
        if let Some((message, line)) = &self.message {
            // The hero's plate says his default name.
            let written =
                (line.name_plate == 0 && self.renamed(RENAMED)).then_some(message.speaker.as_str());
            self.window.draw(
                canvas,
                &mut self.font,
                &mut self.pen,
                message,
                &self.look,
                Shown {
                    plate: line.name_plate,
                    name: written,
                    name_look: self.config.name_look(),
                    pace,
                    hover: self.hover,
                    mark: self.mark,
                    can_save,
                },
            );
        }
    }
}

impl Session for Game {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn resolution(&self) -> (u32, u32) {
        (stage::WIDTH, stage::HEIGHT)
    }

    fn start(&mut self, start: Start) -> Result<(), String> {
        if let Start::Scene(id) = start {
            return Err(format!("no scene {id}"));
        }
        self.reset();
        self.booting = start == Start::NewGame;
        self.vm.start(START)
    }

    fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent {
        self.frame = frame.number;
        if self.mixer.is_none() {
            self.mixer = Some(frame.mixer.clone());
            self.apply_volumes();
            self.start_music();
        }
        self.input(frame);
        self.animate();
        self.tick();
        self.run();
        self.draw(frame.canvas);
        self.event.take().unwrap_or(SessionEvent::Continue)
    }

    fn set_overlay(&mut self, on: bool) {
        self.overlay = on;
    }

    fn draw_overlay(&mut self, surface: &mut Surface) {
        for w in self.pen.kept() {
            surface.text(&mut self.font, w.x, w.y, &w.text, w.style);
        }
    }

    fn can_save(&self) -> bool {
        false
    }

    fn save(&self) -> Result<SaveData, String> {
        Err("this game cannot be saved yet".into())
    }

    fn load(&mut self, _data: &SaveData) -> Result<(), String> {
        Err("this game cannot be saved yet".into())
    }

    fn history(&self) -> Vec<HistoryEntry> {
        (self.history.iter())
            .map(|e| HistoryEntry {
                speaker: e.speaker.clone(),
                text: e.text.clone(),
                voice: e.voice.clone(),
            })
            .collect()
    }

    fn play_voice(&mut self, voice: &str) {
        self.play_line_voice(voice);
    }

    fn apply(&mut self, settings: &PlayerSettings) {
        let font_changed = settings.game_font != self.player.game_font;
        self.player = settings.clone();
        self.look = window::look(settings);
        self.apply_volumes();
        if font_changed {
            match load_font(settings) {
                Ok(font) => self.font = font,
                Err(e) => eprintln!("{e}"),
            }
        }
        if let Some((message, _)) = &mut self.message {
            message.relayout(&mut self.font, &self.look);
        }
    }

    fn silence(&mut self) {
        if let Some(mixer) = &self.mixer {
            mixer.stop_all();
        }
    }

    fn cover(&mut self) -> Option<Arc<Sprite>> {
        self.assets.sprite("GRAPHIC/TITLE/TITLE.CGD")
    }

    fn set_auto(&mut self, auto: bool) {
        self.auto = auto;
    }
}

#[cfg(test)]
mod tests;
