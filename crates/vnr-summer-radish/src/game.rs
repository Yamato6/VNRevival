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
//! A game starts from the original's title, or straight at the name
//! entry when the interface's menu asked for a new one: the script then
//! goes unseen through its logo and title.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_mainsystem::text::Translation;
use overflow_mainsystem::xml_save::{Record, Value, slots};
use overflow_mainsystem::xml_script::{BGM_FADE_MS, BYTE_PICTURES, PLAYER_NAME_BASE};
use serde::Deserialize;
use vnr_core::mods::{self, ModEntry};
use vnr_core::mpeg::Movie;
use vnr_core::ui::Surface;
use vnr_core::{
    BackendError, Canvas, Clip, Color, FPS, Frame, GalleryEntry, GameOption, HistoryEntry,
    InputEvent, Key, Language, Mixer, MouseButton, OriginalSave, ReplayScene, SaveData, Session,
    SessionEvent, Settings as PlayerSettings, Sprite, Start, Track as MusicTrack,
};
use vnr_mainsystem::game::{MOUTH_LEVEL, MOUTH_MS, MOUTH_PATTERN, MOUTH_WINDOW};
use vnr_mainsystem::message::{Input, Look, Message, Pace, Pen, State};
use vnr_mainsystem::stage::ScreenMouth;
use vnr_mainsystem::wipe::{Kind as WipeKind, Wipe};

use crate::Edition;
use crate::assets::{self, Assets, Kind, effect_path, picture_path, voice_path};
use crate::config::{Config, Face, NAMES};
use crate::extras::{self, Extras};
use crate::names;
use crate::options;
use crate::originals;
use crate::screens::{self, Cue, Screen};
use crate::stage::{self, Positions, Stage};
use crate::store::{self, Options, Store};
use crate::title::{self, Pick, Title};
use crate::vm::{Answer, Library, Line, Machine, Request, START, Said, Stop};
use crate::window::{self, Button, Fonts, Item, Shown, Window};

/// Mixer channels: music has two that take turns.
pub const CHANNEL_MUSIC: usize = 0;
pub const CHANNEL_SOUND: usize = 2;
pub const CHANNEL_VOICE: usize = 3;
pub const CHANNEL_MOVIE: usize = 4;
const CHANNELS: usize = 5;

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

/// What `Engine_Run` (`0x100036d0`) tells `START`: not 0 passes over the
/// warning, and a negative number over the logo; others pick its voice.
const FIRST_START: &str = "初回起動";
const LOGO: &str = "ロゴ表示";
/// Set by the endings: the logo the game starts again with.
const NEXT_LOGO: &str = "次回ロゴ";
/// Set by the endings: the title has its extras.
const CLEAR: &str = "$clear";
/// The script that plays the scene `RESULT` names.
const REPLAY: &str = "REPLAY";
const RESULT: &str = "RESULT";
/// Quit codes from here on leave the game, a scene too.
const QUIT_GAME: i32 = 0x80;
/// The quit code that starts the game again, at the end of the credits.
const QUIT_RESTART: i32 = 1;
/// Input does not end the movie before this (`0x10004fa0` of
/// `Graphic.sdll`, `0x10001820` of `Movie.mod`).
const MOVIE_HELD_MS: u64 = 1000;
/// The id of the opening movie in the interface's scene list, which has it
/// first, as for the other games; the original's replay mode does not.
pub const MOVIE_SCENE: &str = "OPENING";
/// The id of the extras' movie (`Edition::extra_movie`), last in the list.
pub const EXTRA_MOVIE_SCENE: &str = "SPMOVIE";

/// How often what is kept across games is written if it changed.
const STORE_FRAMES: u64 = 10 * FPS as u64;
const TRANSLATION_OPTION: &str = "translation";

/// Set in the colour set of a sung line: its voice moves no mouth.
const SUNG: i32 = 0x8000;

/// The mouths of who speaks: the speaker, and those `ADDVOICEANIMECHAR`
/// added for the line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Lip {
    characters: Vec<i32>,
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
    /// A map or the uniforms, [`Game::screen`].
    Screen,
    /// Until the wipe is over.
    Wipe,
    /// `SCROLLCG` moves the event picture from `from` to `to`, from frame
    /// `start` over `ms`.
    Scroll {
        from: (i32, i32),
        to: (i32, i32),
        start: u64,
        ms: u64,
    },
    /// `QUAKEX`/`QUAKEY` shakes the frame from frame `start`: `steps`
    /// offsets, each held `hold` frames ([`Game::quake_offset`]).
    Quake {
        vertical: bool,
        pixels: i32,
        steps: u64,
        hold: u64,
        start: u64,
    },
    /// The title menu, [`Game::menu`].
    Title,
    /// The CG, sound or replay mode, [`Game::extras`].
    Extras,
    /// The interface asks for the hero's names.
    Names,
    /// [`Game::movie`] plays.
    Movie,
    /// The game is over and the interface was told.
    Ended,
}

/// `names` of a `mod.json`: the hero's default names in the translation's
/// language.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct ModNames {
    surname: Option<String>,
    given: Option<String>,
}

type Mod = ModEntry<ModNames>;

/// What comes once the title has faded out.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Leave {
    Answer(String),
    Load,
    Exit,
}

/// The title menu while the script waits for it.
#[derive(Debug, Clone)]
struct Menu {
    title: Title,
    page: usize,
    leaving: Option<Leave>,
    /// Out of sight, behind the load screen.
    away: bool,
}

/// What comes once a screen of the extras has faded out.
#[derive(Debug, Clone, PartialEq, Eq)]
enum After {
    Close,
    Scene(String),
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
    /// The game's own values of the switches.
    shipped: Config,
    store: Store,
    options: Options,
    mods_dir: Option<PathBuf>,
    mods: Vec<Mod>,
    /// The names of the translation in use.
    mod_names: ModNames,
    positions: Positions,
    window: Window,
    fonts: Fonts,
    player: PlayerSettings,
    look: Look,
    mixer: Option<Mixer>,
    frame: u64,
    mode: Mode,
    event: Option<SessionEvent>,
    /// On the way from `START` to the first scene, without the title.
    booting: bool,
    /// The original's title is where the game starts and ends.
    original: bool,
    /// The original's start-up has been shown: from then on it goes
    /// straight to the title.
    started: bool,
    menu: Option<Menu>,
    screen: Option<Screen>,
    /// The result of the screen while it fades out.
    result: Option<i32>,
    /// The files of the extras, and the one of them on screen.
    files: extras::Files,
    extras: Option<Extras>,
    after: Option<After>,
    /// The replay mode while one of its scenes runs.
    scene_from: Option<Extras>,
    /// The shop's picture that `BYTEVIEW` shows over everything.
    byte_view: Option<Arc<Sprite>>,
    /// The movie, and the frame it started at.
    movie: Option<(Movie, Option<u64>)>,
    /// The movie was picked in the interface's scene list: its end goes
    /// back there.
    movie_scene: bool,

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
}

fn no_font(e: String) -> String {
    format!("no font for the game's text: {e}")
}

/// A save's comment as `SaveLoad_WriteTitle` (`0x100012f0`) keeps it:
/// cut to 32 UTF-16 units with a space before it, which the profile
/// drops.
fn comment_text(text: &str) -> String {
    let mut units = 0;
    (text.chars())
        .take_while(|c| {
            units += c.len_utf16();
            units <= 31
        })
        .collect()
}

fn frames(ms: u64) -> u64 {
    (ms * u64::from(FPS)).div_ceil(1000)
}

impl Game {
    pub fn new(root: &Path, title: String) -> Result<Self, BackendError> {
        let library = Arc::new(assets::library(root)?);
        let mut assets = Assets::open(root)?;
        let shipped = Config::read(&assets.profile("CONFIG")?);
        let mut config = shipped.clone();
        if let Some(path) = (shipped.profile.as_deref()).and_then(|p| vnr_core::resolve_ci(root, p))
            && let Ok(data) = std::fs::read(path)
            && let Ok(profile) = assets::read_profile(&data)
        {
            config.take_profile(&profile);
        }
        let positions = Positions::read(&assets.profile("GRAPHIC")?);
        let edition = Edition::of(root).unwrap_or(Edition::Vacation);
        let window = Window::load(&mut assets, edition.speakers())?;
        let files = extras::Files::load(&mut assets)?;
        let player = PlayerSettings::default();
        let mut shown_canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        shown_canvas.clear(Color::BLACK);
        let mut vm = Machine::new(library, edition);
        config.set_globals(&mut vm.globals.variables);
        Ok(Self {
            title,
            root: root.to_path_buf(),
            vm,
            assets,
            shipped,
            config,
            store: Store::default(),
            options: Options::default(),
            mods_dir: None,
            mods: Vec::new(),
            mod_names: ModNames::default(),
            positions,
            window,
            fonts: Fonts::load(player.game_font).map_err(no_font)?,
            look: window::look(&player),
            player,
            mixer: None,
            frame: 0,
            mode: Mode::Ended,
            event: None,
            booting: false,
            original: false,
            started: false,
            menu: None,
            screen: None,
            result: None,
            files,
            extras: None,
            after: None,
            scene_from: None,
            byte_view: None,
            movie: None,
            movie_scene: false,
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
        })
    }

    /// Where VNRevival keeps this game's saves, options and globals (the
    /// first time, those of the original's `SAVE`).
    pub fn set_saves_dir(&mut self, dir: Option<PathBuf>) {
        let Some(dir) = dir else { return };
        let (store, globals) = Store::open(dir, &self.root, self.vm.library());
        self.options = store.options();
        self.store = store;
        if let Some(globals) = globals {
            self.vm.globals = globals;
        }
        for (key, &on) in &self.options.settings {
            options::set(&mut self.config, key, on);
        }
        self.config.set_globals(&mut self.vm.globals.variables);
        self.load_translation();
    }

    pub fn set_mods_dir(&mut self, dir: Option<PathBuf>) {
        self.mods = dir.as_deref().map(mods::list).unwrap_or_default();
        self.mods_dir = dir;
        self.load_translation();
    }

    fn load_translation(&mut self) {
        // Without a mod the scripts are the original ones already.
        let Some(wanted) = (self.options.translation.clone()).filter(|_| self.mods_dir.is_some())
        else {
            return;
        };
        if let Err(e) = self.use_translation(Some(&wanted)) {
            eprintln!("could not use the translation: {e}");
        }
    }

    /// Uses the texts of a mod, or the original ones. What is on screen
    /// stays; an error changes nothing.
    fn use_translation(&mut self, id: Option<&str>) -> Result<(), String> {
        let pack = assets::script_packs(&self.root)?;
        let (library, names) = match id {
            Some(id) => {
                let dir = self.mods_dir.as_deref().ok_or("there is no mods folder")?;
                let found = (self.mods.iter().find(|m| m.id == id))
                    .ok_or_else(|| format!("there is no mod {id} in {}", dir.display()))?;
                let (translation, issues) = Translation::load_dir(&mods::text_dir(&dir.join(id)))
                    .map_err(|e| e.to_string())?;
                mods::report(id, &issues);
                let (library, issues) = Library::open_translated(&pack, &translation)?;
                mods::report(id, &issues);
                (library, found.info.names.clone())
            }
            None => (Library::open(&pack)?, ModNames::default()),
        };
        self.vm.set_library(Arc::new(library));
        self.mod_names = names;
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
        let value = (self.options.translation.as_ref())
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

    fn store_globals(&mut self) {
        let result = (self.store).store(&self.vm.globals, self.vm.library());
        if let Err(e) = result {
            eprintln!("could not save what the game keeps: {e}");
        }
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
        self.menu = None;
        self.screen = None;
        self.result = None;
        self.extras = None;
        self.after = None;
        self.scene_from = None;
        self.byte_view = None;
        self.movie = None;
        self.movie_scene = false;
        self.lip = None;
        self.message = None;
        self.window_shown = false;
        self.window_hidden = false;
        self.mark = None;
        self.music = None;
        self.skipping = false;
        self.end_wait = 0;
        self.event = None;
        self.mode = Mode::Running;
    }

    fn end(&mut self) {
        self.silence();
        self.music = None;
        self.mode = Mode::Ended;
        self.event = Some(SessionEvent::ToMenu);
    }

    /// Runs `START` as the original's engine does.
    fn boot(&mut self, first_start: i32, logo: i32) -> Result<(), String> {
        self.reset();
        for (name, value) in [(FIRST_START, first_start), (LOGO, logo)] {
            (self.vm.globals.variables).insert(name.into(), Value::Int(value));
        }
        self.vm.start(START)
    }

    /// The script ended with `code`.
    fn quit(&mut self, code: i32) {
        // `Engine_Run` writes the globals after each run.
        self.store_globals();
        if !self.original || code != QUIT_RESTART {
            return self.end();
        }
        let logo = self.vm.local_int(NEXT_LOGO);
        if let Err(e) = self.boot(-1, logo) {
            eprintln!("{e}");
            self.end();
        }
    }

    /// Runs a scene of the replay mode by itself, for the interface.
    fn start_scene(&mut self, id: &str) -> Result<(), String> {
        let edition = self.vm.edition();
        let movie = match id {
            MOVIE_SCENE => Some(edition.opening_movie()),
            EXTRA_MOVIE_SCENE => edition.extra_movie(),
            _ => None,
        };
        if let Some(movie) = movie {
            self.original = false;
            self.booting = false;
            self.reset();
            if !self.play_movie(movie) {
                return Err(format!("cannot play {movie}"));
            }
            self.movie_scene = true;
            return Ok(());
        }
        let scenes = extras::scenes(&self.files.replay, &self.vm);
        if !scenes.iter().any(|(script, _)| script == id) {
            return Err(format!("no scene {id}"));
        }
        self.original = false;
        self.booting = false;
        self.reset();
        self.vm.start(REPLAY)?;
        self.vm.set_local(RESULT, Value::Str(id.to_string()));
        Ok(())
    }

    /// Goes back to the last of the recorded steps of a game.
    pub fn go_to(&mut self, steps: Vec<Record>) -> Result<(), String> {
        self.vm.check(&steps)?;
        let last = steps.len() - 1;
        self.reset();
        self.booting = false;
        self.vm.set_history(steps);
        self.vm.replay_to(last)
    }

    /// Goes back to step `n` of the game under way.
    fn go_back_to(&mut self, n: usize) -> Result<(), String> {
        let steps = self.vm.history().get(..=n).ok_or("there is no such step")?;
        self.go_to(steps.to_vec())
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

    /// `SCROLLCG` (`0x10005fd0`): the event picture shown moves to `to`
    /// in a straight line over `ms`; whether the game waits for it. The
    /// replay and skipping put it there at once.
    fn scroll(&mut self, to: (i32, i32), ms: i32) -> bool {
        let from = self.shown.at;
        self.stage.move_event(to);
        if !self.shown.move_event(from) {
            return false;
        }
        let ms = u64::try_from(ms).unwrap_or(0);
        if self.vm.replaying() || self.skipping || ms == 0 {
            self.shown.move_event(to);
            self.repaint();
            return false;
        }
        self.mode = Mode::Scroll {
            from,
            to,
            start: self.frame,
            ms,
        };
        true
    }

    /// `WIPE` (`Graphic_StartWipe` `0x100035f0`). White and black take
    /// the old screen's place at once and only the new one fades in
    /// (`Wipe_Fade.mod` `0x10001310`, with the flag at `+0x30` set).
    /// Kinds `0x100` to `0x6ff` wipe through `ALPMASK/<low byte>.ALP`
    /// with edge sharpness `s` = high byte − 1 (`0x400` on: 3 000 ms and
    /// the high byte less 3); without the mask nothing moves.
    fn start_wipe(&mut self, kind: i32) {
        let old = self.shown_canvas.clone();
        self.show_stage();
        let new = self.shown_canvas.clone();
        let (kind, ms) = match kind {
            0 => return,
            1 => (WipeKind::Cross, 300),
            3 => (WipeKind::FromColor(Color::WHITE), 1000),
            4 => (WipeKind::FromColor(Color::BLACK), 1000),
            5 => (WipeKind::Cross, 3000),
            0x100..=0x6ff => {
                let (kind, ms) = if kind >= 0x400 {
                    (kind - 0x300, 3000)
                } else {
                    (kind, 1000)
                };
                let path = format!("GRAPHIC/ALPMASK/{:04}.ALP", kind & 0xff);
                let Some(mask) = self.assets.mask(&path) else {
                    return;
                };
                let s = (kind >> 8) as u32 - 1;
                (WipeKind::Mask(Arc::new(mask), s), ms)
            }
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

    /// A name of the translation's, if it has one.
    fn mod_name(&self, i: usize) -> Option<&str> {
        match i {
            0 => self.mod_names.surname.as_deref(),
            1 => self.mod_names.given.as_deref(),
            _ => None,
        }
        .filter(|name| !name.is_empty())
    }

    /// `name` as shown: the game's own name `i` is the translation's.
    fn shown_name(&self, i: usize, name: &str) -> String {
        (self.mod_name(i))
            .filter(|_| self.config.names.get(i).is_some_and(|own| own == name))
            .unwrap_or(name)
            .to_string()
    }

    /// Whether the hero's name is there: from the name entry on.
    fn has_names(&self) -> bool {
        self.vm.locals.contains_key("PlayerName00") && !self.vm.replaying()
    }

    /// The names of the game under way, or those a new one starts with.
    fn names_now(&self) -> [String; NAMES] {
        std::array::from_fn(|i| {
            if self.has_names() {
                return self.shown_name(i, &self.name(i));
            }
            let own = &self.config.names[i];
            let typed = names::typed(&self.vm.globals.variables, i).unwrap_or(own);
            self.shown_name(i, typed)
        })
    }

    /// Gives the hero of the game under way another name, in the steps
    /// recorded so far too: a save made now brings it back.
    fn rename(&mut self, i: usize, name: String) {
        (self.vm).rewrite_local(&format!("PlayerName{i:02}"), &Value::Str(name));
        let changed = (0..NAMES)
            .filter(|&i| self.name(i) != self.config.names[i])
            .fold(0, |c, i| c | if i < 2 { RENAMED } else { READ_OTHERWISE });
        (self.vm).rewrite_local("ChangePlayerName", &Value::Int(changed));
    }

    /// `ExpandPlayerNames` (`0x10003e20`).
    fn expand(&self, text: &str) -> String {
        self.expand_as(text, |n| self.name(n))
    }

    /// The same with other names than those of the game under way.
    fn expand_as(&self, text: &str, name: impl Fn(usize) -> String) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            match (c as u32).checked_sub(PLAYER_NAME_BASE as u32) {
                Some(n @ 0..8) => {
                    let n = n as usize;
                    out.push_str(&self.shown_name(n, &name(n)));
                }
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
            let typed = names::typed(&self.vm.globals.variables, i)
                .unwrap_or(&own)
                .to_string();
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

    /// Who says a line. The name plate says the default name of the hero.
    fn speaker(&self, line: &Line) -> Option<String> {
        match line.name_plate {
            0 if self.plate_written() => Some(self.shown_name(1, &self.name(1))),
            n => (usize::try_from(n).ok())
                .and_then(|n| self.window.speakers.get(n))
                .map(|s| s.to_string()),
        }
    }

    /// Whether the hero's plate is written: its picture has his default
    /// name in Japanese.
    fn plate_written(&self) -> bool {
        self.vm.edition().hero_plate() && (self.renamed(RENAMED) || self.mod_name(1).is_some())
    }

    /// The voice of a line, if its character has it on.
    fn voice(&self, line: &Line) -> Option<String> {
        let on = (self.config.character(line.style)).is_none_or(|c| c.voice != Some(false));
        (line.renamed_voice.clone())
            .filter(|v| !v.is_empty() && self.renamed(READ_OTHERWISE))
            .or_else(|| line.voice.clone())
            .filter(|_| on)
    }

    /// Colour and font of a line: those of its character.
    fn text_look(&self, line: &Line) -> (Color, Face) {
        (self.config.character(line.style))
            .map_or((Color::WHITE, Face::default()), |c| (c.color, c.face))
    }

    /// `Message_Show` (`0x10004030`).
    fn show_message(&mut self, line: Line) {
        let text = self.expand(&line.text);
        let character = line.style & 0xfff;
        let (color, face) = self.text_look(&line);
        let voice = self.voice(&line);
        self.lip = None;
        if let Some(voice) = &voice
            && !(self.skipping && self.may_skip(&line))
        {
            self.play_line_voice(voice);
            self.lip = (line.style & SUNG == 0).then(|| Lip {
                characters: [character]
                    .into_iter()
                    .chain(line.also_speaking.clone())
                    .collect(),
                frame: 0,
            });
        }
        let speaker = self.speaker(&line);
        let font = self.fonts.get(face.mincho);
        let mut message = Message::new(
            font,
            None,
            &self.look,
            speaker.as_deref().unwrap_or(""),
            character,
            &text,
            color,
            voice,
        );
        message.set_bold(font, &self.look, face.bold);
        message.set_width(font, &self.look, self.window.text_width());
        self.message = Some((message, line));
        self.window_shown = true;
        self.mark = None;
        self.end_wait = 0;
        self.mode = Mode::Message;
    }

    /// The history, with the step of each line. It is read from the
    /// recorded steps, so a loaded game has its own.
    fn told(&self) -> Vec<(usize, HistoryEntry)> {
        let said = self.vm.said();
        let first = said.len().saturating_sub(HISTORY_LIMIT);
        (said[first..].iter())
            .map(|(step, said)| {
                let entry = match said {
                    Said::Line(line) => HistoryEntry {
                        speaker: self.speaker(line),
                        text: self.expand(&line.text),
                        voice: self.voice(line),
                    },
                    Said::Choice(text) => HistoryEntry {
                        speaker: None,
                        text: format!("→ {}", self.expand(text)),
                        voice: None,
                    },
                };
                (*step, entry)
            })
            .collect()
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

    // --- the game's own screens

    /// `MAPSELECT` and `UNISELECT`: the screen comes out of black.
    fn open_screen(&mut self, map: Option<i32>) {
        let (vm, edition) = (&self.vm, self.vm.edition());
        let opened = match map {
            Some(map) => {
                let var = |name: &str| vm.local_int(name);
                Screen::map(edition, map, &mut self.assets, var, self.pointer)
            }
            None => (Screen::uniforms(edition, &mut self.assets, self.pointer))
                .map(|(s, line)| (s, Some(line))),
        };
        match opened {
            Ok((screen, line)) => {
                self.skipping = false;
                self.window_shown = false;
                self.screen = Some(screen);
                self.mode = Mode::Screen;
                self.say(line);
                let new = self.screen_canvas();
                self.fade_screen(WipeKind::FromColor(Color::BLACK), new.clone(), new);
            }
            Err(e) => {
                eprintln!("{e}");
                self.answer(Answer::Number(0));
            }
        }
    }

    /// A line of the uniform screen: an effect, not a voice, so the
    /// script's `WAITSE` waits for the last one.
    fn say(&mut self, line: Option<&str>) {
        if let Some(line) = line {
            let clip = self.assets.sound(&effect_path(line));
            self.play(CHANNEL_SOUND, clip);
        }
    }

    fn screen_canvas(&self) -> Canvas {
        let mut canvas = self.shown_canvas.clone();
        if let Some(screen) = &self.screen {
            screen.draw(&mut canvas);
        }
        canvas
    }

    fn fade_screen(&mut self, kind: WipeKind, old: Canvas, new: Canvas) {
        self.wipe = Some(Wipe::new(kind, old, new, self.frame, screens::FADE_MS));
    }

    fn screen_input(&mut self, frame: &Frame<'_>) {
        for event in frame.input {
            // A click or Enter ends a fade and does nothing else.
            let fading = self.wipe.is_some();
            let old = matches!(event, InputEvent::MouseDown { .. } | InputEvent::KeyDown(_))
                .then(|| self.screen_canvas());
            let Some(screen) = &mut self.screen else {
                return;
            };
            let cue = match event {
                InputEvent::MouseMove { x, y } => {
                    self.pointer = (*x, *y);
                    if !fading {
                        screen.point(self.pointer);
                    }
                    None
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    self.pointer = (*x, *y);
                    self.clicked |= fading;
                    (!fading).then(|| screen.click(self.pointer)).flatten()
                }
                InputEvent::KeyDown(Key::Enter | Key::Space) => {
                    self.clicked |= fading;
                    (!fading).then(|| screen.enter(self.pointer)).flatten()
                }
                _ if fading => None,
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                }
                | InputEvent::KeyDown(Key::Escape) => screen.cancel(),
                InputEvent::KeyDown(key) => {
                    screen.key(*key);
                    None
                }
                _ => None,
            };
            let (Some(cue), Some(old)) = (cue, old) else {
                continue;
            };
            match cue {
                Cue::Say(line) => self.say(Some(line)),
                Cue::Turn(line) => {
                    self.say(Some(line));
                    let new = self.screen_canvas();
                    self.fade_screen(WipeKind::Cross, old, new);
                }
                Cue::Answer(line, result) => {
                    self.say(line);
                    self.result = Some(result);
                    self.fade_screen(WipeKind::ToColor(Color::BLACK), old.clone(), old);
                }
            }
        }
    }

    fn tick_screen(&mut self) {
        let Some(wipe) = &self.wipe else { return };
        if !wipe.done(self.frame) && !self.clicked {
            return;
        }
        self.wipe = None;
        if let Some(result) = self.result.take() {
            self.screen = None;
            self.answer(Answer::Number(result));
        } else if let Some(screen) = &mut self.screen {
            // The mouse may have moved meanwhile.
            screen.point(self.pointer);
        }
    }

    /// `BYTEVIEW` (`ByteView_Show` `0x10001080`): the picture of a place
    /// of the shop, for a while or until input. Skipping passes over it as
    /// over any wait.
    fn show_byte_view(&mut self, place: i32) -> bool {
        let name = (usize::try_from(place - screens::BYTE_VIEW_FIRST).ok())
            .and_then(|n| BYTE_PICTURES.get(n));
        self.byte_view = name.and_then(|n| self.assets.sprite(&format!("GRAPHIC/{n}")));
        if self.byte_view.is_some() {
            self.mode = Mode::Wait {
                until: Some(self.frame + frames(screens::BYTE_VIEW_MS)),
                effect: false,
                held: false,
            };
        }
        self.byte_view.is_some()
    }

    // --- the title

    /// Whether there is a game to go on with, the original's too.
    fn has_saves(&self) -> bool {
        self.store.has_saves() || !originals::slots(&self.root).is_empty()
    }

    /// `EASYTITLE` (`Fn_EASYTITLE` `0x100010a0`).
    fn open_title(&mut self, ini: &str, page: i32) {
        let name = ini.rsplit('/').next().unwrap_or(ini);
        let name = name.split('.').next().unwrap_or(name);
        let (vm, saves) = (&self.vm, self.has_saves());
        let shown = |name: &str, flag: &str| match name {
            "START" | "CONFIG" | "EXIT" => true,
            "LOAD" => saves,
            _ => flag.is_empty() || vm.is_set(flag),
        };
        let title =
            (self.assets.profile(name)).and_then(|ini| Title::load(&ini, &mut self.assets, shown));
        match title {
            Ok(title) => {
                self.skipping = false;
                self.window_shown = false;
                self.menu = Some(Menu {
                    title,
                    page: usize::try_from(page).unwrap_or(0),
                    leaving: None,
                    away: false,
                });
                self.mode = Mode::Title;
                let old = self.shown_canvas.clone();
                self.turn_title(old);
            }
            Err(e) => {
                eprintln!("{e}");
                self.answer(Answer::Text("START".into()));
            }
        }
    }

    fn title_canvas(&mut self) -> Canvas {
        let mut canvas = self.shown_canvas.clone();
        if let Some(menu) = &self.menu {
            menu.title.draw(&mut canvas, &mut self.assets);
        }
        canvas
    }

    fn fade_title(&mut self, old: Canvas, new: Canvas) {
        self.wipe = Some(Wipe::new(
            WipeKind::Cross,
            old,
            new,
            self.frame,
            title::FADE_MS,
        ));
    }

    /// Brings the page of the menu in over `old`.
    fn turn_title(&mut self, old: Canvas) {
        let Some(menu) = &mut self.menu else { return };
        menu.away = false;
        menu.title.turn(menu.page, self.pointer);
        let new = self.title_canvas();
        self.fade_title(old, new);
    }

    /// `EasyTitle_Choose` (`0x10002420`).
    fn pick_title(&mut self, pick: Pick) {
        let old = self.title_canvas();
        let Some(menu) = &mut self.menu else { return };
        menu.leaving = Some(match pick {
            Pick::Page(page) => {
                menu.page = page;
                return self.turn_title(old);
            }
            Pick::Config => {
                self.event = Some(SessionEvent::OpenSettings);
                return;
            }
            Pick::Load => Leave::Load,
            Pick::Exit => Leave::Exit,
            Pick::Name(name) => Leave::Answer(name),
        });
        let new = self.shown_canvas.clone();
        self.fade_title(old, new);
    }

    fn title_input(&mut self, frame: &Frame<'_>) {
        for event in frame.input {
            // A click or Enter ends the fade and does nothing else.
            let fading = self.wipe.is_some();
            let Some(menu) = &mut self.menu else { return };
            let title = &mut menu.title;
            let mut pick = None;
            match event {
                InputEvent::MouseMove { x, y } => {
                    self.pointer = (*x, *y);
                    if !fading {
                        title.point(self.pointer);
                    }
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    self.pointer = (*x, *y);
                    if fading {
                        self.clicked = true;
                    } else {
                        pick = title.click(self.pointer);
                    }
                }
                InputEvent::KeyDown(Key::Enter | Key::Space) if fading => self.clicked = true,
                InputEvent::KeyDown(Key::Enter | Key::Space) => pick = title.enter(),
                InputEvent::KeyDown(Key::Up) if !fading => title.step(-1),
                InputEvent::KeyDown(Key::Down) if !fading => title.step(1),
                _ => {}
            }
            if let Some(pick) = pick.filter(|_| !menu.away) {
                return self.pick_title(pick);
            }
        }
    }

    fn tick_title(&mut self) {
        if let Some(wipe) = &self.wipe {
            if !wipe.done(self.frame) && !self.clicked {
                return;
            }
            self.wipe = None;
            // The mouse may have moved meanwhile.
            if let Some(menu) = &mut self.menu {
                menu.title.point(self.pointer);
            }
        }
        let Some(menu) = &mut self.menu else { return };
        match menu.leaving.take() {
            Some(Leave::Answer(name)) => {
                self.menu = None;
                self.answer(Answer::Text(name));
            }
            Some(Leave::Load) => {
                menu.away = true;
                self.event = Some(SessionEvent::OpenLoad);
            }
            Some(Leave::Exit) => {
                self.end();
                self.event = Some(SessionEvent::Exit);
            }
            None => {}
        }
    }

    // --- the extras

    /// `EASYCGMODE`, `EASYSOUNDMODE` and `EASYREPLAYMODE`: the screen fades
    /// in over the title's.
    fn open_extras(&mut self, opened: Result<Extras, String>) {
        match opened {
            Ok(extras) => {
                self.skipping = false;
                self.window_shown = false;
                if extras.is_sound() {
                    self.fade_music(0);
                }
                self.extras = Some(extras);
                self.mode = Mode::Extras;
                self.fade_extras(self.shown_canvas.clone());
            }
            Err(e) => {
                eprintln!("{e}");
                self.done();
            }
        }
    }

    fn extras_canvas(&self) -> Canvas {
        let mut canvas = self.shown_canvas.clone();
        if let Some(extras) = &self.extras {
            extras.draw(&mut canvas);
        }
        canvas
    }

    /// Fades from `old` to the screen of the extras as it is now.
    fn fade_extras(&mut self, old: Canvas) {
        let new = self.extras_canvas();
        self.wipe = Some(Wipe::new(
            WipeKind::Cross,
            old,
            new,
            self.frame,
            extras::FADE_MS,
        ));
    }

    fn extras_input(&mut self, frame: &Frame<'_>) {
        for event in frame.input {
            // A click or Enter ends a fade and does nothing else.
            let fading = self.wipe.is_some();
            let old = matches!(event, InputEvent::MouseDown { .. } | InputEvent::KeyDown(_))
                .then(|| self.extras_canvas());
            let Some(extras) = &mut self.extras else {
                return;
            };
            let cue = match event {
                InputEvent::MouseMove { x, y } => {
                    self.pointer = (*x, *y);
                    if !fading {
                        extras.point(self.pointer);
                    }
                    None
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    self.pointer = (*x, *y);
                    self.clicked |= fading;
                    (!fading)
                        .then(|| extras.click(&mut self.assets, self.pointer))
                        .flatten()
                }
                InputEvent::KeyDown(Key::Enter | Key::Space) => {
                    self.clicked |= fading;
                    (!fading).then(|| extras.enter(&mut self.assets)).flatten()
                }
                _ if fading => None,
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                }
                | InputEvent::KeyDown(Key::Escape) => extras.cancel(),
                InputEvent::KeyDown(key) => {
                    extras.key(*key);
                    None
                }
                _ => None,
            };
            let (Some(cue), Some(old)) = (cue, old) else {
                continue;
            };
            self.after = match cue {
                extras::Cue::Turn => {
                    self.fade_extras(old);
                    continue;
                }
                extras::Cue::Play(tune) => {
                    self.play_music(tune.name, tune.looping);
                    continue;
                }
                extras::Cue::Stop => {
                    self.stop_music();
                    continue;
                }
                extras::Cue::Scene(script) => {
                    self.fade_music(0);
                    Some(After::Scene(script))
                }
                extras::Cue::Close => {
                    if extras.is_sound() {
                        self.fade_music(0);
                    }
                    Some(After::Close)
                }
            };
            self.wipe = Some(Wipe::new(
                WipeKind::Cross,
                old,
                self.shown_canvas.clone(),
                self.frame,
                extras::FADE_MS,
            ));
        }
    }

    fn tick_extras(&mut self) {
        let playing = self.playing(CHANNEL_MUSIC + self.music_channel);
        let now = self.frame * 1000 / u64::from(FPS);
        let Some(extras) = &mut self.extras else {
            return;
        };
        if extras.tick(now, playing) {
            self.stop_music();
        }
        let Some(wipe) = &self.wipe else { return };
        if !wipe.done(self.frame) && !self.clicked {
            return;
        }
        self.wipe = None;
        match self.after.take() {
            Some(After::Close) => {
                self.extras = None;
                self.done();
            }
            Some(After::Scene(script)) => self.play_scene(script),
            None => {
                // The mouse may have moved meanwhile.
                if let Some(extras) = &mut self.extras {
                    extras.point(self.pointer);
                }
            }
        }
    }

    /// `ReplayMode_Click` (`0x10005dc0`): the scene runs over the replay
    /// mode, which comes back after it.
    fn play_scene(&mut self, script: String) {
        self.scene_from = self.extras.take();
        self.vm.set_local(RESULT, Value::Str(script));
        self.mode = Mode::Running;
        if let Err(e) = self.vm.run_nested(REPLAY) {
            eprintln!("{e}");
            self.scene_over(0);
        }
    }

    /// The scene ended with `code`.
    fn scene_over(&mut self, code: i32) {
        let extras = self.scene_from.take().filter(|_| code < QUIT_GAME);
        if extras.is_none() {
            return self.end();
        }
        self.reset();
        self.extras = extras;
        self.mode = Mode::Extras;
        let ini = &self.files.replay;
        let looping = (ini.get("TOTAL", "BGMLOOP")).is_some_and(|v| v.eq_ignore_ascii_case("TRUE"));
        let name = ini.get("TOTAL", "BGMNAME").unwrap_or_default().to_string();
        self.play_music(name, looping);
        self.fade_extras(self.shown_canvas.clone());
    }

    // --- the movie

    /// `PLAYMOVIE` (`Fn_PLAYMOVIE` `0x10006260`); `false` if there is
    /// nothing to show.
    fn play_movie(&mut self, name: &str) -> bool {
        self.stop_music();
        if name.is_empty() || self.skipping {
            return false;
        }
        match Movie::open(&self.root, name) {
            Ok(movie) => {
                self.window_shown = false;
                self.movie = Some((movie, None));
                self.mode = Mode::Movie;
                true
            }
            Err(e) => {
                eprintln!("{e}");
                false
            }
        }
    }

    fn tick_movie(&mut self) {
        let volume = self.channel_volume(CHANNEL_MOVIE);
        let mixer = self.mixer.as_ref();
        let over = match &mut self.movie {
            Some((movie, started)) => {
                let since = *started.get_or_insert_with(|| {
                    movie.start(mixer, CHANNEL_MOVIE, volume, self.frame);
                    self.frame
                });
                let held = self.frame < since + frames(MOVIE_HELD_MS);
                !movie.advance(mixer, CHANNEL_MOVIE, self.frame)
                    || self.skipping
                    || self.clicked && !held
            }
            None => true,
        };
        if over {
            self.stop(CHANNEL_MOVIE);
            self.movie = None;
            if std::mem::take(&mut self.movie_scene) {
                self.end();
            } else {
                self.done();
            }
        }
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
            match stop {
                Stop::Request(request) => self.serve(request),
                Stop::Budget => return,
                Stop::Error(e) => {
                    eprintln!("the script stopped: {e}");
                    self.end();
                }
                Stop::Quit(code) => self.quit(code),
                Stop::NestedEnd(code) => self.scene_over(code),
                Stop::Idle => self.end(),
            }
        }
    }

    /// Carries a request out, answering it now or once it is over.
    fn serve(&mut self, request: Request) {
        if self.booting && !matches!(request, Request::Uniform | Request::NameEntry) {
            // The way through the title shows and plays nothing; its music
            // is heard from the uniforms on.
            let answer = match request {
                Request::Title { .. } => Answer::Text("START".into()),
                Request::PlayBgm { name, looping } => {
                    self.music = Some(Track { name, looping });
                    Answer::Done
                }
                _ => Answer::Done,
            };
            return self.answer(answer);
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
                if std::mem::take(&mut self.booting) {
                    self.start_music();
                }
                return self.open_screen(None);
            }
            Request::Map(map) => return self.open_screen(Some(map)),
            Request::ByteView(place) => {
                if self.show_byte_view(place) {
                    return;
                }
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
            Request::Title { ini, page } => return self.open_title(&ini, page),
            Request::NameEntry if !self.vm.replaying() => {
                if !self.vm.edition().chooses_uniform() {
                    // `START` stopped the title's music: the first scene
                    // plays its own.
                    self.booting = false;
                    self.music = None;
                }
                self.mode = Mode::Names;
                self.event = Some(SessionEvent::AskOptions);
                return;
            }
            Request::Movie(name) => {
                if self.play_movie(&name) {
                    return;
                }
            }
            Request::MessageWindow(on) => self.window_shown = on && self.message.is_some(),
            Request::LoadBack { picture, x, y } => {
                let path = picture_path(Kind::Background, &picture);
                self.stage.load_back(path, (x, y));
            }
            Request::LoadEvent { picture, x, y } => {
                let path = picture_path(Kind::Event, &picture);
                self.stage.load_event(path, (x, y));
            }
            Request::ScrollCg { ms, x, y } => {
                if self.scroll((x, y), ms) {
                    return;
                }
            }
            // No script calls them: `kanjyou.XML` draws its own meter.
            Request::AffectionMeter(_) => {}
            Request::Quake {
                vertical,
                pixels,
                times,
                step_ms,
            } => {
                if !self.skipping {
                    // Each offset is drawn at least once, as the original
                    // repaints the screen for each.
                    self.mode = Mode::Quake {
                        vertical,
                        pixels,
                        steps: 4 * u64::try_from(times).unwrap_or(0),
                        hold: frames(u64::try_from(step_ms).unwrap_or(0)).max(1),
                        start: self.frame,
                    };
                    return;
                }
            }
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
            Request::CgMode(_) => {
                let ini = &self.files.cg;
                let opened = Extras::graphics(ini, &mut self.assets, &self.vm, self.pointer);
                return self.open_extras(opened);
            }
            Request::SoundMode(_) => {
                let ini = &self.files.sound;
                let opened = Extras::sound(ini, &mut self.assets, &self.vm, self.pointer);
                return self.open_extras(opened);
            }
            Request::ReplayMode(_) => {
                let ini = &self.files.replay;
                let opened = Extras::scenes(ini, &mut self.assets, &self.vm, self.pointer);
                return self.open_extras(opened);
            }
        }
        self.done();
    }

    // --- a frame

    fn input(&mut self, frame: &Frame<'_>) {
        self.clicked = false;
        match self.mode {
            Mode::Title => return self.title_input(frame),
            Mode::Screen => return self.screen_input(frame),
            Mode::Extras => return self.extras_input(frame),
            Mode::Movie => {
                for event in frame.input {
                    match event {
                        InputEvent::MouseDown { .. }
                        | InputEvent::KeyDown(Key::Enter | Key::Space) => self.clicked = true,
                        InputEvent::KeyDown(Key::Control) => self.skipping = true,
                        InputEvent::MouseMove { x, y } => self.pointer = (*x, *y),
                        _ => {}
                    }
                }
                return;
            }
            _ => {}
        }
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
                            .choice_at(&mut self.fonts.main, items, &self.look, at)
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
                *hover =
                    (self.window).choice_at(&mut self.fonts.main, items, &self.look, self.pointer);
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
                    self.byte_view = None;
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
            Mode::Scroll {
                from,
                to,
                start,
                ms,
            } => {
                // `Graphic_PollInput` (`0x100013a0`): a click ends it.
                let t = (self.frame.saturating_sub(start) * 1000 / u64::from(FPS)).min(ms);
                let over = t >= ms || click || self.skipping;
                let at = if over {
                    to
                } else {
                    let step =
                        |a: i32, b: i32| a + ((i64::from(b - a) * t as i64) / ms as i64) as i32;
                    (step(from.0, to.0), step(from.1, to.1))
                };
                if self.shown.at != at {
                    self.shown.move_event(at);
                    self.repaint();
                }
                if over {
                    self.done();
                }
            }
            Mode::Quake {
                steps, hold, start, ..
            } => {
                // A click ends it, back at (0, 0).
                let over = (self.frame.saturating_sub(start) / hold) >= steps;
                if over || click || self.skipping {
                    self.done();
                }
            }
            Mode::Title => self.tick_title(),
            Mode::Screen => self.tick_screen(),
            Mode::Extras => self.tick_extras(),
            Mode::Movie => self.tick_movie(),
            Mode::Running | Mode::Choice { .. } | Mode::Names | Mode::Ended => {}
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
            if skip || !self.player.keep_voice {
                self.stop(CHANNEL_VOICE);
            }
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

    /// Where the frame is drawn while it shakes (`Fn_QUAKEX` `0x100059d0`,
    /// `Fn_QUAKEY` `0x10005cd0`): through −pixels, 0, +pixels, 0 on x or
    /// y, one offset a step; the window moves with the scene.
    fn quake_offset(&self) -> (i32, i32) {
        let Mode::Quake {
            vertical,
            pixels,
            steps,
            hold,
            start,
        } = self.mode
        else {
            return (0, 0);
        };
        let step = self.frame.saturating_sub(start) / hold;
        let d = match step % 4 {
            _ if step >= steps => 0,
            0 => -pixels,
            2 => pixels,
            _ => 0,
        };
        if vertical { (0, d) } else { (d, 0) }
    }

    fn draw(&mut self, canvas: &mut Canvas) {
        self.pen = Pen::new(self.overlay);
        self.draw_scene(canvas);
        if let Some(sprite) = &self.byte_view {
            let (x, y) = screens::BYTE_VIEW_AT;
            canvas.draw(sprite, x, y, 255);
        }
        // The whole frame moves, window and all: `GraphicBase.mod` adds
        // the offset where it copies the finished frame to the screen
        // (`FUN_10001020`).
        let (x, y) = self.quake_offset();
        if (x, y) != (0, 0) {
            let frame = canvas.rgba().to_vec();
            canvas.clear(Color::BLACK);
            canvas.copy_rgba(x, y, canvas.width(), canvas.height(), &frame);
        }
    }

    fn draw_scene(&mut self, canvas: &mut Canvas) {
        if let Some((movie, _)) = &self.movie {
            return movie.draw(canvas);
        }
        if self.wipe.is_none()
            && let Some(menu) = self.menu.as_ref().filter(|m| !m.away)
        {
            return menu.title.draw(canvas, &mut self.assets);
        }
        if self.wipe.is_none()
            && let Some(screen) = &self.screen
        {
            return screen.draw(canvas);
        }
        if self.wipe.is_none()
            && let Some(extras) = &self.extras
        {
            return extras.draw(canvas);
        }
        if let Some(wipe) = &self.wipe {
            wipe.draw(canvas, self.frame);
        } else {
            canvas.blend_from(&self.shown_canvas, 255);
            for m in &self.mouths {
                let frame = (self.lip.as_ref())
                    .filter(|l| l.characters.contains(&m.character))
                    .map_or(0, |l| l.frame);
                m.draw(canvas, frame);
            }
        }
        if let Mode::Choice { items, hover } = &self.mode {
            (self.window).draw_choices(
                canvas,
                &mut self.fonts.main,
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
            let (_, face) = self.text_look(line);
            let written =
                (line.name_plate == 0 && self.plate_written()).then_some(message.speaker.as_str());
            self.window.draw(
                canvas,
                &mut self.fonts,
                &mut self.pen,
                message,
                &self.look,
                Shown {
                    plate: line.name_plate,
                    name: written,
                    name_look: self.config.name_look(),
                    face,
                    pace,
                    hover: self.hover,
                    mark: self.mark,
                    can_save,
                },
            );
        }
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        self.store_globals();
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
            return self.start_scene(&id);
        }
        self.original = start == Start::OriginalTitle;
        self.booting = !self.original;
        let first = self.original && !std::mem::replace(&mut self.started, self.original);
        let shown = if first { 0 } else { -1 };
        self.boot(shown, shown)
    }

    fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent {
        self.frame = frame.number;
        if frame.number.is_multiple_of(STORE_FRAMES) {
            self.store_globals();
        }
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

    /// The player is done with what the game asked the interface for.
    fn dismissed(&mut self) {
        match self.mode {
            Mode::Names => {
                self.default_names();
                self.done();
            }
            Mode::Title if self.menu.as_ref().is_some_and(|m| m.away) => {
                let old = self.shown_canvas.clone();
                self.turn_title(old);
            }
            _ => {}
        }
    }

    fn at_title(&self) -> bool {
        self.mode == Mode::Title
    }

    /// The right button leaves a picture of the CG mode and a uniform;
    /// anywhere else it opens the popup menu, here the pause menu.
    fn own_screen(&self) -> bool {
        self.extras.as_ref().is_some_and(Extras::viewing)
            || self.screen.as_ref().is_some_and(Screen::can_cancel)
    }

    fn in_scene(&self) -> bool {
        self.scene_from.is_some()
    }

    /// 回想メニューに戻る of the popup menu.
    fn leave_scene(&mut self) {
        if self.in_scene() && self.vm.leave_nested() {
            self.silence();
            self.scene_over(0);
        }
    }

    /// `Movie.mod` hides the pointer while it plays (`0x100014c0`).
    fn hides_pointer(&self) -> bool {
        self.movie.is_some()
    }

    fn freeze(&mut self, frozen: bool) {
        if let Some(mixer) = &self.mixer
            && self.movie.is_some()
        {
            mixer.set_paused(CHANNEL_MOVIE, frozen);
        }
    }

    fn options(&mut self, language: Language) -> Vec<GameOption> {
        if let Some(dir) = &self.mods_dir {
            self.mods = mods::list(dir);
        }
        let own = std::array::from_fn(|i| self.shown_name(i, &self.config.names[i]));
        // Without `[Player]` there are no names to ask for.
        let mut fields = Vec::new();
        if self.config.player {
            fields = names::fields(&self.names_now(), &own, language);
        }
        fields.push(self.translation_option(language));
        fields.extend(options::fields(&self.config, &self.shipped, language));
        fields
    }

    fn set_option(&mut self, id: &str, value: &str) -> Result<(), String> {
        if let Some(i) = names::index(id).filter(|_| self.config.player) {
            let own = &self.config.names[i];
            let shown = self.shown_name(i, own);
            // The translation's name stands for the game's own.
            let value = if value == shown { own } else { value };
            let name = names::set(&mut self.vm.globals.variables, i, &shown, value)?;
            // A game under way takes the new name too.
            if self.has_names() {
                self.rename(i, name);
            }
            self.store_globals();
            return Ok(());
        }
        if id == TRANSLATION_OPTION {
            let wanted = (!value.is_empty()).then_some(value);
            self.use_translation(wanted)?;
            self.options.translation = wanted.map(str::to_string);
        } else {
            let on = options::parse(value)?;
            if !options::set(&mut self.config, id, on) {
                return Err(format!("no option {id}"));
            }
            self.options.settings.insert(id.to_string(), on);
            self.config.set_globals(&mut self.vm.globals.variables);
        }
        if let Err(e) = self.store.store_options(&self.options) {
            eprintln!("could not save the game options: {e}");
        }
        Ok(())
    }

    fn set_overlay(&mut self, on: bool) {
        self.overlay = on;
    }

    fn draw_overlay(&mut self, surface: &mut Surface) {
        for w in self.pen.kept() {
            surface.text(self.fonts.get(w.mincho), w.x, w.y, &w.text, w.style);
        }
    }

    /// From `GAMESTART` on, but not in a scene of the replay mode.
    fn can_save(&self) -> bool {
        self.vm.in_game()
            && !self.in_scene()
            && matches!(
                self.mode,
                Mode::Message | Mode::Choice { .. } | Mode::Screen
            )
    }

    fn save(&self) -> Result<SaveData, String> {
        let (progress, excerpt) = if self.vm.edition().easy_save_load() {
            let comment = self.vm.comment_in(self.vm.history());
            (
                String::new(),
                comment.map_or_else(String::new, |c| comment_text(&self.expand(&c))),
            )
        } else {
            let progress = match self.vm.locals.get(slots::PROGRESS) {
                Some(Value::Str(text)) => text.clone(),
                _ => String::new(),
            };
            // The last line said: a game loaded at a choice shows no message.
            let excerpt = (self.told().pop())
                .map(|(_, said)| said.text)
                .unwrap_or_default();
            (progress, excerpt)
        };
        Ok(SaveData {
            payload: store::save(self.vm.history())?,
            chapter: progress,
            excerpt,
        })
    }

    fn load(&mut self, data: &SaveData) -> Result<(), String> {
        self.go_to(store::load(&data.payload)?)
    }

    fn original_saves(&self) -> Vec<OriginalSave> {
        let easy = self.vm.edition().easy_save_load();
        let last_line = |steps: &[Record], name: &dyn Fn(usize) -> Option<String>| {
            let name = |n| name(n).unwrap_or_else(|| self.name(n));
            if easy {
                let comment = self.vm.comment_in(steps)?;
                return Some(comment_text(&self.expand_as(&comment, name)));
            }
            (self.vm.said_in(steps).pop()).map(|(_, said)| match said {
                Said::Line(line) => self.expand_as(&line.text, name),
                Said::Choice(text) => format!("→ {}", self.expand_as(&text, name)),
            })
        };
        let profile = self.shipped.profile.as_deref();
        originals::list(&self.root, profile, !easy, last_line)
    }

    fn load_original(&mut self, id: u32) -> Result<(), String> {
        self.go_to(originals::read(&self.root, id)?)
    }

    fn history(&self) -> Vec<HistoryEntry> {
        self.told().into_iter().map(|(_, entry)| entry).collect()
    }

    /// ここから再開 of the original's history.
    fn can_resume(&self) -> bool {
        self.can_save()
    }

    fn resume_from(&mut self, index: usize) -> Result<(), String> {
        let step = self.told().get(index).map(|(step, _)| *step);
        self.go_back_to(step.ok_or("there is no such line")?)
    }

    /// 一つ前の選択肢に戻る of the original's popup menu.
    fn can_choose_again(&self) -> bool {
        self.can_save() && self.vm.previous_choice().is_some()
    }

    fn choose_again(&mut self) -> Result<(), String> {
        self.go_back_to(self.vm.previous_choice().ok_or("there was no choice")?)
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
            match Fonts::load(settings.game_font).map_err(no_font) {
                Ok(fonts) => self.fonts = fonts,
                Err(e) => eprintln!("{e}"),
            }
        }
        let face = (self.message.as_ref()).map(|(_, line)| self.text_look(line).1);
        if let (Some((message, _)), Some(face)) = (&mut self.message, face) {
            message.relayout(self.fonts.get(face.mincho), &self.look);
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

    fn gallery(&mut self) -> Vec<GalleryEntry> {
        (extras::graphics(&self.files.cg, &self.vm).iter())
            .map(|shots| GalleryEntry {
                variants: shots.iter().map(|s| s.seen).collect(),
            })
            .collect()
    }

    fn gallery_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        extras::thumbnail(&self.files.cg, &mut self.assets, index).map(Arc::new)
    }

    fn gallery_picture(&mut self, index: usize, variant: usize) -> Option<Arc<Sprite>> {
        let entries = extras::graphics(&self.files.cg, &self.vm);
        self.assets.sprite(&entries.get(index)?.get(variant)?.path)
    }

    /// The original's sound mode has every track once the title opens it.
    fn tracks(&mut self) -> Vec<MusicTrack> {
        let heard = self.vm.is_set(CLEAR);
        (extras::tunes(&self.files.sound, &self.vm).iter())
            .map(|t| MusicTrack {
                title: extras::tune_title(self.vm.edition(), &t.name).to_string(),
                heard,
            })
            .collect()
    }

    fn track(&mut self, index: usize) -> Option<Arc<Clip>> {
        let tunes = extras::tunes(&self.files.sound, &self.vm);
        let tune = tunes.get(index)?;
        self.assets.music(&tune.name, tune.looping)
    }

    fn scenes(&mut self) -> Vec<ReplayScene> {
        let movie = ReplayScene {
            id: MOVIE_SCENE.into(),
            title: String::new(),
            group: "オープニング".into(),
            unlocked: true,
        };
        let edition = self.vm.edition();
        let scenes =
            (extras::scenes(&self.files.replay, &self.vm).into_iter()).map(|(id, unlocked)| {
                let (group, title) = extras::scene_title(edition, &id);
                ReplayScene {
                    title: title.to_string(),
                    group: group.to_string(),
                    unlocked,
                    id,
                }
            });
        // Like the original's button, it waits for the end of the game.
        let extra = edition.extra_movie().map(|_| ReplayScene {
            id: EXTRA_MOVIE_SCENE.into(),
            title: String::new(),
            group: "スペシャルムービー".into(),
            unlocked: self.vm.is_set(CLEAR),
        });
        (std::iter::once(movie).chain(scenes).chain(extra)).collect()
    }

    /// The title's picture for the movie, an event picture of each scene.
    fn scene_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let Some(index) = index.checked_sub(1) else {
            return self.cover();
        };
        let scenes = extras::scenes(&self.files.replay, &self.vm);
        let Some((script, _)) = scenes.get(index) else {
            // The extras' movie.
            return (index == scenes.len() && self.vm.edition().extra_movie().is_some())
                .then(|| self.cover())?;
        };
        let path = extras::scene_picture(script, &self.files.cg, &self.vm)?;
        self.assets.sprite(&path)
    }
}

#[cfg(test)]
mod tests;
