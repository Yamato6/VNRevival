//! ぷれじゃ〜ボックス on screen: a [`Session`] that drives
//! [`Game`](crate::game::Game).
//!
//! The engine stops with a [`Request`]; this side shows it and answers.
//! It draws the [`Scene`](crate::stage::Scene) the engine keeps on
//! screen, plays its [`Audio`] cues and takes the player's input.
//!
//! What `pleasure.exe` does that is shown here:
//!
//! * **Drawing mode** (`0x156e7fa`, set by `0x41be60`): 3 when the CPU has
//!   MMX and the INI's `MmxCpuCode` and `GrpMix` are on, as they are by
//!   default. Transitions (`0x413c00`) draw their own effects only in
//!   mode 3; the others fade. This player always draws as mode 3.
//! * **Transitions** (`0x413c00`, table `0x9d5638`; Pure Mail's speeds
//!   and `GrpWipeWait` steps, which at 0 cut, as `Sys40` does): kind 0
//!   cuts; kinds 1, 9 and 10 run a per-step mix by mode (table
//!   `0x9d5a38`): 0 the cross-fade (`0x415050`), 1 the mosaic
//!   (`0x415100`); 10 is the oden-stall scene's, which keeps moving.
//!   Kind 2 is Pure Mail's patterned wipe (`0x414320`, same rules and
//!   options), kind 4 its wipe with `OVERFLOW.ALPM` (`0x414ac0`; it also
//!   loads `OVERFLOW2`/`3.ALPM` but never uses them). Nothing in the game
//!   uses kinds 3 (Pure Mail's morning wipe, `0x414780`), 5 (slides,
//!   `0x4159e0`), 6 (`0x415e60`), 8 (a slide, `0x415cf0`) or modes 2–4
//!   (`0x415360`, `0x415510`, `0x4156e0`); they cross-fade here. Kind 7
//!   pans over `HIRO17.DIB` for the gallery (`0x416000`).
//! * **Characters** (`0x408960`): a missing `.char` shows `dummy.char` and
//!   `dummy2.char` in turn.
//! * **Mouths** (`0x408d50`): Pure Mail's for characters. The background
//!   pictures with an `.anim` (the title screens, for one) have
//!   mouths too, one per speaker, as opaque patches over everything.
//! * **Music** (`PlayBgm`, `0x4067e0`): the `.ADPS` recording, or with the
//!   INI's `BgmType` at 1 the track's `.MIDD`, synthesized. The player can
//!   choose; the track playing starts over in its other version
//!   (`0x406710`).
//! * **Staff roll** (`sys d3`): see [`crate::roll`].
//! * **Skipping**: holding Ctrl skips only text read before
//!   (`CheckReadMessage`, `0x424d80`), unless the player's settings skip
//!   unread text too; the messages read are kept in `read.json`.
//! * **Labels** (`sys 34`, `0x43e5d0`): black text wrapped at its width;
//!   flags centre it and pick ＭＳ Ｐ明朝 in bold, as the PC episodes'
//!   narration cards do (when the player keeps the game's own fonts).
//! * **PC clock** (`sys 36`, `0x41b290`): Pure Mail's `MNUM` pictures.
//! * **Oden-stall scene** (`sys 79`): its own buffer, moved on every
//!   frame ([`crate::sanm`]).
//! * **Message windows**: the ten styles with their pictures, text paged
//!   as the original does and its click-wait mark ([`crate::window`]).
//! * **Choices**: their slots, pictures and records
//!   ([`crate::choice`]).
//! * **History** (`0x405260`): the original's, opened by the interface
//!   while a message or a choice waits ([`crate::history`]).
//!
//! * **Start menus** (`sys 7b`): the game's pictures, with its hit maps,
//!   keys and sounds ([`crate::screens`]).
//!
//! * **Minigames**: the quiz and the typing game, their menus, rounds
//!   VS screens and the typing game's score sheets
//!   ([`crate::screens`]); a typing word takes every key (D18).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use vnr_adv2::backlog::{Button as BarButton, Drag, PAGE};
use vnr_adv2::character::{
    self, Cast, Character, MOUTH_PERIOD, MOUTH_WINDOW, Mouth, NO_TINT, PictureMouth,
};
use vnr_adv2::cursor::Pointers;
use vnr_adv2::game::{DUCK_HOLD_FRAMES, fade_base, fade_frames};
use vnr_adv2::ini::Settings;
use vnr_adv2::movie::Movie;
use vnr_adv2::pc;
use vnr_adv2::system::{ChosenOptions, HeardTracks, ReadMessages, SystemData};
use vnr_adv2::transition::{self, Effect, Transition};
use vnr_core::midi::Song;
use vnr_core::saves::Slots;
use vnr_core::ui::Surface;
use vnr_core::{
    BackendError, Canvas, Color, Ducking, Font, FontChoice, FontFamily, Frame, GalleryEntry,
    GameOption, HistoryEntry, InputEvent, Key, Language, Mixer, MouseButton, Outline, Pointer,
    ReplayScene, SaveData, Session, SessionEvent, Settings as PlayerSettings, Sprite, Start,
    Stream, TextStyle, Track,
};

use crate::choice::Choice;
use crate::extras::{self, SeenPictures, Wallpaper};
use crate::game::{Game, Pause, Request, Screen};
use crate::global::{self, Original};
use crate::history::{self, Art};
use crate::mods::{self, ModEntry};
use crate::names::Names;
use crate::options::GameOptions;
use crate::roll::{self, Cue, Roll};
use crate::sanm::SanmPlayer;
use crate::save::SaveFile;
use crate::screens::pc::PcMenu;
use crate::screens::quiz::QuizMenu;
use crate::screens::quiz_round::{self, Ink, QuizRound};
use crate::screens::staff::StaffMenu;
use crate::screens::switches::SwitchMenu;
use crate::screens::typing::{self, TypingScreen};
use crate::screens::typing_options;
use crate::screens::typing_round::{self, TypingRound};
use crate::screens::typing_score::ScoreScreen;
use crate::screens::typing_word::WordScreen;
use crate::screens::{self, Kinds, OwnScreen, PictureMenu};
use crate::stage::{Audio, Label, Popup, PopupPlay, Scene, TRACK_MIDI, TRACKS};
use crate::window::{Button, Geometry, Look, Message, Piece, Skin, State};

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 600;

/// Mixer channels.
pub const CHANNEL_MUSIC: usize = 0;
pub const CHANNEL_SOUND: usize = 1;
pub const CHANNEL_VOICE: usize = 2;
pub const CHANNEL_MOVIE: usize = 3;
pub const CHANNELS: usize = 4;

/// Frames before a message's text starts to appear (the original's
/// 100 ms, as in Pure Mail).
const MESSAGE_PAUSE: u64 = 6;
/// Requests answered in one frame at most (the menus answered at once
/// could otherwise keep a frame busy).
const REQUESTS_PER_FRAME: usize = 64;
/// The game option that picks the translation.
const TRANSLATION_OPTION: &str = "translation";
/// Shown in place of a missing character (`0x408960`), in turn.
const MISSING_CHARACTERS: [&str; 2] = ["dummy", "dummy2"];
/// Most rows of a label (`0x43e890`).
const LABEL_ROWS: usize = 10;
/// Frames between two steps while the history is dragged away from the
/// grip.
const DRAG_REPEAT: u64 = 6;

/// What the game waits for.
#[derive(Debug, Clone, PartialEq)]
enum Mode {
    /// Running the script.
    Running,
    Message(Box<Message>),
    /// A choice (`sys 07`, `sys 09`).
    Choice(Box<Choice>),
    /// One of the game's own screens.
    Screen(Box<OwnScreen>),
    /// Until a frame number; input ends it.
    Wait(u64),
    /// A pop-up playing once, until a frame number; with `cut`, a click
    /// ends it.
    Popup {
        until: u64,
        cut: bool,
    },
    Click,
    Transition,
    /// Until a mixer channel is silent; input ends it.
    Channel(usize),
    Movie,
    /// The staff roll ([`Play::roll`]).
    Roll,
    /// The interface's load screen is open (`sys e1`); the game goes on
    /// once it is closed without loading.
    Paused,
    Ended(String),
}

/// The screen as the engine last showed it.
#[derive(Default)]
struct Shown {
    scene: Scene,
    background: Option<Arc<Sprite>>,
    /// The background's mouths, with the frame shown once they moved.
    mouths: Vec<(PictureMouth, Option<usize>)>,
    cast: Cast,
    /// The frames of each of the scene's pop-ups and the frame it
    /// started at.
    popups: Vec<(Option<Arc<Vec<Sprite>>>, u64)>,
    /// The PC clock's pictures (`MNUM*.IMG`, loaded by `0x41b1c0`), once
    /// a clock is up.
    clock_digits: Vec<Option<Arc<Sprite>>>,
    /// The oden-stall scene's own buffer, while it runs and after it
    /// stops, until the background changes.
    sanm: Option<SanmPlayer>,
    /// The typing game's VS pictures in the scene (`sys 95`).
    versus: [Option<Piece>; 4],
    /// The typing game's gauges on screen, with the x they are drawn at.
    gauges: Vec<(i32, Option<Piece>)>,
}

/// A running game.
pub struct Play {
    title: String,
    root: PathBuf,
    /// Script to start instead of `start.obj` (for testing).
    entry: Option<String>,
    /// While a scene of the extras replays, the flags as they were before
    /// it: put back when it ends, so a replay changes nothing.
    flags_before_replay: Option<SystemData>,
    game: Game,
    settings: Settings,
    font: Font,
    /// ＭＳ Ｐ明朝, for the labels that ask for it, when the player keeps
    /// the game's own fonts; otherwise [`Self::font`] draws them too.
    mincho: Option<Font>,
    font_choice: Option<FontChoice>,
    player: PlayerSettings,
    mixer: Option<Mixer>,
    frame: u64,
    mode: Mode,
    shown: Shown,
    canvas: Canvas,
    transition: Option<Transition>,
    /// `GrpWipeWait` (ms per transition step).
    wipe_wait: u32,
    options: GameOptions,
    /// The music last asked for: its recording, its MIDI version and
    /// whether it plays once.
    music: Option<(String, Option<String>, bool)>,
    /// The tracks of the music room, once looked up.
    music_room: Option<Vec<RoomTrack>>,
    /// The gallery's wallpapers, once looked up.
    wallpapers: Option<Vec<Wallpaper>>,
    roll: Option<Roll>,
    /// The folder of the game's own data.
    data_dir: Option<PathBuf>,
    /// The folder of the game's mods, and the mods in it.
    mods_dir: Option<PathBuf>,
    mods: Vec<ModEntry>,
    /// The names in the language of the translation in use.
    names: Names,
    movie: Option<Movie>,
    /// Which of [`MISSING_CHARACTERS`] comes next.
    next_dummy: usize,
    mouth_step: usize,
    /// Fraction of a character of text still to reveal.
    reveal: f32,
    hidden: bool,
    overlay: bool,
    auto: bool,
    message_done: Option<u64>,
    event: Option<SessionEvent>,
    /// The windows' pictures, once loaded.
    skin: Option<Skin>,
    /// The button of window style 0 under the pointer.
    window_hover: Option<Button>,
    /// Glyph size and line gap of the last window style (styles 1 and 6
    /// size their window from them).
    window_glyphs: (i32, i32),
    /// [`Self::window_glyphs`] before the message or choice waiting, for
    /// a save.
    glyphs_before: (i32, i32),
    /// The picture shows a menu picked from, not the scene: the next
    /// request draws the scene again.
    stale: bool,
    /// The staff room's page of each category, kept while the game runs
    /// (`0xe30a3c`).
    staff_pages: [i32; 8],
    /// The original's history screen, while it is open.
    history: Option<history::Screen>,
    /// Its bar, once looked up; `None` inside if a picture is missing.
    history_art: Option<Option<Art>>,
    /// The program's pointers for a history drag; `None` without them.
    pointers: Option<Pointers>,
}

/// One track of the music room.
#[derive(Debug, Clone)]
struct RoomTrack {
    /// Its entry in [`TRACKS`] (the number `sys 70` takes).
    entry: usize,
    name: &'static str,
    /// The pack holds its `.ADPS` recording.
    recording: bool,
    /// Its `.MIDD` version, when the pack holds one.
    midi: Option<String>,
}

impl Play {
    /// Opens the game; [`Session::start`] boots it. With `entry`, the game
    /// starts that script instead of `start.obj`.
    pub fn new(
        root: &Path,
        title: String,
        entry: Option<&str>,
        font: Option<PathBuf>,
    ) -> Result<Self, BackendError> {
        let settings = Settings::load(vnr_core::find_ci(root, "OF_ADV21.INI").as_deref());
        let wipe_wait = settings
            .int("GrpWipeWait")
            .map_or(transition::DEFAULT_WAIT_MS, |v| v.clamp(0, 1000) as u32);
        let effect_anime = settings.int("EffectAnime") != Some(0);
        let (font, font_choice) = match font {
            Some(path) => (Font::load(&path, 0)?, None),
            None => {
                let choice = FontChoice::default();
                (choice.load(FontFamily::Gothic)?, Some(choice))
            }
        };
        let mincho = font_choice.and_then(mincho_for);
        Ok(Self {
            title,
            root: root.to_path_buf(),
            entry: entry.map(str::to_string),
            flags_before_replay: None,
            game: {
                let mut game = Game::new(root)?;
                game.engine.effect_anime = effect_anime;
                game.engine.apply_settings(&settings);
                game
            },
            settings,
            font,
            mincho,
            font_choice,
            player: PlayerSettings::default(),
            mixer: None,
            frame: 0,
            mode: Mode::Running,
            shown: Shown::default(),
            canvas: Canvas::new(WIDTH, HEIGHT),
            transition: None,
            wipe_wait,
            options: GameOptions::default(),
            music: None,
            music_room: None,
            wallpapers: None,
            roll: None,
            data_dir: None,
            mods_dir: None,
            mods: Vec::new(),
            names: Names::default(),
            movie: None,
            next_dummy: 0,
            mouth_step: 0,
            reveal: 0.0,
            hidden: false,
            overlay: false,
            auto: false,
            message_done: None,
            event: None,
            skin: None,
            window_hover: None,
            window_glyphs: Geometry::START,
            glyphs_before: Geometry::START,
            stale: false,
            staff_pages: [0; 8],
            history: None,
            history_art: None,
            pointers: Pointers::find(root),
        })
    }

    /// Sets the folder of the game's own data: the flags kept across
    /// playthroughs (`system.sav`), the messages read (`read.json`) and
    /// the options picked at choices (`chosen.json`), each first imported
    /// from the original's `SAVE` folder (see [`global`]), the music
    /// heard (`music.json`), the gallery pictures seen (`pictures.json`)
    /// and its options (`options.json`).
    pub fn set_data_dir(&mut self, dir: Option<PathBuf>) {
        self.data_dir = dir;
        if let Some(dir) = &self.data_dir {
            let original = Original::new(&self.root);
            let engine = &mut self.game.engine;
            engine.system = global::open_flags(dir.join("system.sav"), &original);
            let read = dir.join("read.json");
            let fresh = !read.exists();
            engine.read = ReadMessages::open(read);
            if fresh
                && let Some(file) = original.read()
                && let Some(scripts) = vnr_core::resolve_ci(&self.root, "PACK/SCRIPT.DAT")
                && let Err(e) = global::import_read(&mut engine.read, &file, &scripts)
            {
                eprintln!("could not import the messages read: {e}");
            }
            engine.chosen =
                ChosenOptions::open(dir.join("chosen.json"), original.switches().as_deref());
            self.game.engine.heard = HeardTracks::open(dir.join("music.json"));
            self.game.engine.pictures = SeenPictures::open(dir.join("pictures.json"));
            self.options = GameOptions::load(dir);
            if let Some(minigames) = self.options.minigames {
                self.game.engine.options = minigames;
            }
        }
        self.load_translation();
    }

    /// Sets the folder of the game's mods, lists them, and uses the
    /// translation the options name.
    pub fn set_mods_dir(&mut self, dir: Option<PathBuf>) {
        self.mods = dir.as_deref().map(mods::list).unwrap_or_default();
        self.mods_dir = dir;
        self.load_translation();
    }

    /// Uses the translation the options name, or the original text if
    /// it cannot be read (the choice is kept for the next start).
    fn load_translation(&mut self) {
        if self.mods_dir.is_none() {
            return;
        }
        let wanted = self.options.translation.clone();
        if let Err(e) = self.use_translation(wanted.as_deref()) {
            eprintln!("could not use the translation: {e}");
            if let Err(e) = self.use_translation(None) {
                eprintln!("could not go back to the original text: {e}");
            }
        }
    }

    /// Shows the texts of mod `id`, or the original ones (`None`), from
    /// the next line on: the scripts running are translated again.
    fn use_translation(&mut self, id: Option<&str>) -> Result<(), String> {
        let loaded = match id {
            Some(id) => {
                let dir = self.mods_dir.as_deref().ok_or("there is no mods folder")?;
                if !self.mods.iter().any(|m| m.id == id) {
                    return Err(format!("there is no mod {id} in {}", dir.display()));
                }
                Some(mods::load(dir, id)?)
            }
            None => None,
        };
        self.names = loaded
            .as_ref()
            .map_or_else(Names::default, |m| Names::with(&m.entry.info.names));
        let Game { vm, engine } = &mut self.game;
        engine.names = self.names.clone();
        engine
            .assets
            .set_translation(loaded.map(|m| (m.entry.id, m.translation)))
            .map_err(|e| e.to_string())?;
        for (script_id, script) in vm.scripts_mut() {
            if let Some(name) = engine.script_names.get(&script_id) {
                engine.assets.translate(name, script);
            }
        }
        Ok(())
    }

    /// The option that picks the translation.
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
        let folder = self
            .mods_dir
            .as_ref()
            .map_or_else(String::new, |d| d.display().to_string());
        let hint = match language {
            Language::English => format!("Translations are installed in {folder}"),
            Language::Spanish => format!("Las traducciones se instalan en {folder}"),
            Language::Japanese => format!("翻訳は {folder} に入れます"),
        };
        GameOption {
            id: TRANSLATION_OPTION.into(),
            label: label.into(),
            value,
            default: String::new(),
            max_chars: 0,
            hint: self.mods_dir.is_some().then_some(hint),
            choices,
        }
    }

    /// Keeps the minigames' options their screens just set, as the
    /// original keeps them for its INI.
    fn keep_minigame_options(&mut self) {
        self.options.minigames = Some(self.game.engine.options);
        if let Some(dir) = &self.data_dir
            && let Err(e) = self.options.store(dir)
        {
            eprintln!("could not save the game options: {e}");
        }
    }

    /// The original's `BgmType`: music as MIDI.
    fn ini_midi(&self) -> bool {
        self.settings.int("BgmType") == Some(1)
    }

    fn midi_music(&self) -> bool {
        self.options.midi_music.unwrap_or(self.ini_midi())
    }

    /// The engine, for tests.
    pub fn game(&mut self) -> &mut Game {
        &mut self.game
    }

    fn boot(&mut self, script: Option<&str>) -> Result<(), String> {
        self.stop_all();
        self.end_replay();
        let engine = &mut self.game.engine;
        let mut system = std::mem::take(&mut engine.system);
        let read = std::mem::take(&mut engine.read);
        let chosen = std::mem::take(&mut engine.chosen);
        let heard = std::mem::take(&mut engine.heard);
        let pictures = std::mem::take(&mut engine.pictures);
        self.game.restart(&self.root).map_err(|e| e.to_string())?;
        global::start_up(&mut system);
        self.game.engine.system = system;
        self.game.engine.read = read;
        self.game.engine.chosen = chosen;
        self.game.engine.heard = heard;
        self.game.engine.pictures = pictures;
        self.game.engine.names = self.names.clone();
        self.game.engine.effect_anime = self.settings.int("EffectAnime") != Some(0);
        self.game.engine.apply_settings(&self.settings);
        if let Some(minigames) = self.options.minigames {
            self.game.engine.options = minigames;
        }
        self.game.engine.skip_unread = self.player.skip_unread;
        if let Some(script) = script {
            self.game.goto(script).map_err(|e| e.to_string())?;
        }
        self.mode = Mode::Running;
        self.shown = Shown::default();
        self.canvas.clear(Color::BLACK);
        self.transition = None;
        self.roll = None;
        self.music = None;
        self.window_glyphs = Geometry::START;
        Ok(())
    }

    fn channel_volume(&self, channel: usize) -> u16 {
        PlayerSettings::volume(match channel {
            CHANNEL_MUSIC | CHANNEL_MOVIE => self.player.music,
            CHANNEL_SOUND => self.player.sound,
            _ => self.player.voice,
        })
    }

    fn apply_volumes(&self) {
        if let Some(mixer) = &self.mixer {
            for channel in 0..CHANNELS {
                mixer.set_volume(channel, self.channel_volume(channel));
            }
        }
    }

    fn play(&self, channel: usize, clip: Option<Arc<vnr_core::Clip>>) {
        if let (Some(mixer), Some(clip)) = (&self.mixer, clip) {
            mixer.play(channel, clip, self.channel_volume(channel));
        }
    }

    fn stop(&self, channel: usize) {
        if let Some(mixer) = &self.mixer {
            mixer.stop(channel);
        }
    }

    fn stop_all(&self) {
        for channel in 0..CHANNELS {
            self.stop(channel);
        }
    }

    fn playing(&self, channel: usize) -> bool {
        self.mixer.as_ref().is_some_and(|m| m.is_playing(channel))
    }

    fn fade(&self, channel: usize, code: i32) {
        if let Some(mixer) = &self.mixer {
            let frames = if self.game.engine.skipping {
                0
            } else {
                fade_frames(code, fade_base(self.wipe_wait))
            };
            mixer.fade_out(channel, frames);
        }
    }

    fn fade_music(&mut self, code: i32) {
        self.music = None;
        self.fade(CHANNEL_MUSIC, code);
    }

    /// Plays the engine's sound cues.
    fn play_cues(&mut self) {
        for cue in self.game.engine.take_audio() {
            match cue {
                Audio::Music {
                    name, midi, once, ..
                } => {
                    self.play_music(&name, midi.as_deref(), once);
                    self.music = Some((name, midi, once));
                }
                Audio::StopMusic => self.stop(CHANNEL_MUSIC),
                Audio::FadeMusic(code) => self.fade_music(code),
                Audio::Sound { name, looping } => {
                    let clip = self.game.engine.assets().sound(&name).map(|clip| {
                        match (looping, clip.is_looping()) {
                            (true, false) => Arc::new((*clip).clone().looping_from(0)),
                            (false, true) => Arc::new((*clip).clone().without_loop()),
                            _ => clip,
                        }
                    });
                    self.play(CHANNEL_SOUND, clip);
                }
                Audio::StopSound => self.stop(CHANNEL_SOUND),
                Audio::FadeSound(code) => self.fade(CHANNEL_SOUND, code),
                Audio::Voice(name) => {
                    let clip = self.game.engine.assets().voice(&name);
                    self.play(CHANNEL_VOICE, clip);
                }
                Audio::StopVoice => self.stop(CHANNEL_VOICE),
            }
        }
    }

    /// `PlayBgm` (`0x4067e0`): the MIDI version when MIDI music is chosen
    /// and the track has one, the recording otherwise.
    fn play_music(&mut self, name: &str, midi: Option<&str>, once: bool) {
        let Some(mixer) = self.mixer.clone() else {
            return;
        };
        let midi = midi.filter(|_| self.midi_music());
        if let Some(stream) = midi.and_then(|file| self.midi_stream(file, !once)) {
            mixer.play_stream(CHANNEL_MUSIC, stream, self.channel_volume(CHANNEL_MUSIC));
            return;
        }
        let clip = self.game.engine.assets().sound(name);
        let clip = clip.map(|c| {
            if once {
                Arc::new((*c).clone().without_loop())
            } else {
                c
            }
        });
        self.play(CHANNEL_MUSIC, clip);
    }

    /// The MIDI version `file` of a track as a stream.
    fn midi_stream(&mut self, file: &str, looping: bool) -> Option<Box<dyn Stream>> {
        let data = self.game.engine.assets().sound_data(file)?;
        let song = Song::from_smf(&data)
            .map_err(|e| eprintln!("{file}: {e}"))
            .ok()?;
        vnr_core::midi::stream(Arc::new(song), looping)
    }

    /// The gallery's wallpapers.
    fn wallpapers(&mut self) -> &[Wallpaper] {
        let assets = self.game.engine.assets();
        let root = &self.root;
        self.wallpapers
            .get_or_insert_with(|| extras::wallpapers(root, assets))
    }

    /// The music room's tracks: the entries of [`TRACKS`] the sound pack
    /// holds a file of: 39 of the 55 (the original plays nothing for the
    /// others).
    fn music_room(&mut self) -> &[RoomTrack] {
        let assets = self.game.engine.assets();
        self.music_room.get_or_insert_with(|| {
            (TRACKS.iter().enumerate())
                .filter_map(|(entry, &(name, flags))| {
                    let recording = assets.has_sound(&format!("{name}.ADPS"));
                    let midi = (flags & TRACK_MIDI != 0)
                        .then(|| format!("{name}.MIDD"))
                        .filter(|file| assets.has_sound(file));
                    (recording || midi.is_some()).then_some(RoomTrack {
                        entry,
                        name,
                        recording,
                        midi,
                    })
                })
                .collect()
        })
    }

    /// A character with its picture, tint and mouth.
    fn character(&mut self, state: &vnr_adv2::character::CharacterState) -> Option<Character> {
        let assets = self.game.engine.assets();
        let sprite = match assets.picture(&state.name, &["char"]) {
            Some(sprite) => sprite,
            None => {
                let dummy = MISSING_CHARACTERS[self.next_dummy];
                self.next_dummy = (self.next_dummy + 1) % MISSING_CHARACTERS.len();
                assets.picture(dummy, &["char"])?
            }
        };
        let tinted = |sprite: &Sprite| character::tinted(sprite, state.tint);
        let mouth = assets.mouth(&state.name).map(|mouth| {
            if state.tint == NO_TINT {
                mouth
            } else {
                Arc::new(Mouth {
                    speaker: mouth.speaker,
                    frames: mouth.frames.iter().map(tinted).collect(),
                })
            }
        });
        let sprite = if state.tint == NO_TINT {
            sprite
        } else {
            Arc::new(tinted(&sprite))
        };
        Some(Character {
            id: state.id,
            name: state.name.clone(),
            x: state.x,
            y: state.y,
            tint: state.tint,
            sprite,
            mouth,
            mouth_frame: 0,
        })
    }

    /// Decodes the scene the engine shows, if it changed since the last
    /// call, and draws it. Whether it changed.
    fn sync_scene(&mut self) -> bool {
        let scene = self.game.engine.scene().clone();
        if scene == self.shown.scene && !std::mem::take(&mut self.stale) {
            return false;
        }
        if scene.background != self.shown.scene.background || scene.veil != self.shown.scene.veil {
            let assets = self.game.engine.assets();
            let picture =
                (scene.background.as_deref()).and_then(|name| assets.picture(name, &["crgb"]));
            let veil = (scene.veil.as_deref()).and_then(|name| assets.picture(name, &["char"]));
            self.shown.background = match (picture, veil) {
                (Some(picture), Some(veil)) => {
                    let mut canvas = Canvas::new(WIDTH, HEIGHT);
                    canvas.draw(&picture, 0, 0, 255);
                    canvas.draw(&veil, 0, 0, 255);
                    Some(Arc::new(Sprite::from_rgba(
                        WIDTH,
                        HEIGHT,
                        canvas.rgba().to_vec(),
                    )))
                }
                (picture, _) => picture,
            };
            let mouths = (scene.background.as_deref())
                .map(|name| self.game.engine.assets().picture_mouths(name));
            self.shown.mouths = (mouths.into_iter().flatten())
                .map(|mouth| (mouth, None))
                .collect();
        }
        if scene.characters != self.shown.scene.characters {
            let mut cast = Cast::default();
            for state in &scene.characters {
                if let Some(character) = self.character(state) {
                    cast.show(character);
                }
            }
            self.shown.cast = cast;
        }
        if scene.popups != self.shown.scene.popups {
            // Pop-ups already up go on; new ones start now.
            let old = &self.shown.scene.popups;
            let kept = (scene.popups.iter().zip(old))
                .take_while(|(a, b)| a == b)
                .count();
            self.shown.popups.truncate(kept);
            for popup in &scene.popups[kept..] {
                let info = popup.info();
                let frames =
                    (self.game.engine.assets()).animation(info.name, info.width, info.height);
                self.shown.popups.push((frames, self.frame));
            }
        }
        if scene.clock.is_some() && self.shown.clock_digits.is_empty() {
            let assets = self.game.engine.assets();
            self.shown.clock_digits = (pc::CLOCK_DIGITS.iter())
                .map(|name| assets.picture(name, &["img"]))
                .collect();
        }
        // Stopped, the scene's last picture stays until another
        // background or fill replaces it.
        if scene.sanm.is_none() {
            if scene.background != self.shown.scene.background || scene.fill.is_some() {
                self.shown.sanm = None;
            }
        } else if self.shown.scene.sanm.is_none() {
            // Started (again): `LoadSanmScene` resets every track.
            self.shown.sanm = SanmPlayer::new(self.game.engine.assets());
        }
        if scene.versus != self.shown.scene.versus {
            self.shown.versus = match &scene.versus {
                Some(names) => typing::load_versus(self.game.engine.assets(), names),
                None => Default::default(),
            };
        }
        if scene.gauges != self.shown.scene.gauges {
            let assets = self.game.engine.assets();
            self.shown.gauges = (scene.gauges.iter())
                .map(|&(x, value)| {
                    let name = typing::gauge_picture(value).unwrap_or_default();
                    (x, Piece::load(assets, name, None))
                })
                .collect();
        }
        self.shown.scene = scene;
        self.draw_scene();
        true
    }

    fn draw_scene(&mut self) {
        self.draw_scene_only();
        if let Mode::Screen(screen) = &self.mode {
            draw_own_screen(&mut self.canvas, &mut self.font, &mut self.mincho, screen);
        }
    }

    fn draw_scene_only(&mut self) {
        let [r, g, b] = self.shown.scene.fill.unwrap_or([0; 3]);
        self.canvas.clear(Color::rgb(r, g, b));
        if let Some(sanm) = &self.shown.sanm {
            self.canvas
                .copy_rgba(0, 0, WIDTH, HEIGHT, sanm.buffer().rgba());
        } else if let Some(background) = &self.shown.background {
            self.canvas.draw(background, 0, 0, 255);
        }
        self.shown.cast.draw(&mut self.canvas);
        for (mouth, frame) in &self.shown.mouths {
            if let Some(frame) = frame {
                let patch = &mouth.frames[*frame];
                self.canvas.draw(patch, mouth.x, mouth.y, 255);
            }
        }
        for label in &self.shown.scene.labels {
            let font = match &mut self.mincho {
                Some(mincho) if label.has(Label::MINCHO_BOLD) => mincho,
                _ => &mut self.font,
            };
            draw_label(&mut self.canvas, font, label);
        }
        if let Some(clock) = &self.shown.scene.clock {
            pc::draw_clock(&mut self.canvas, &self.shown.clock_digits, clock);
        }
        for piece in self.shown.versus.iter().flatten() {
            piece.draw_on(&mut self.canvas);
        }
        for (popup, (frames, start)) in self.shown.scene.popups.iter().zip(&self.shown.popups) {
            if let Some(frames) = frames {
                draw_popup(
                    &mut self.canvas,
                    popup,
                    frames,
                    self.frame.saturating_sub(*start),
                );
            }
        }
        // Drawn on the screen over all of it (`0x40b820`).
        for (x, piece) in &self.shown.gauges {
            if let Some(p) = piece {
                let y = p.y + typing::GAUGE_LEFT.1;
                self.canvas.draw(&p.sprite, p.x + x, y, 255);
            }
        }
    }

    /// Moves the oden-stall scene on a tick; whether it changed.
    fn sanm_moves(&mut self) -> bool {
        match (&mut self.shown.sanm, &self.shown.scene.sanm) {
            (Some(player), Some(sanm)) => player.tick(sanm),
            _ => false,
        }
    }

    /// Whether a pop-up still moves, so the scene is drawn again.
    fn popups_move(&self) -> bool {
        (self.shown.scene.popups.iter().zip(&self.shown.popups)).any(|(popup, (frames, start))| {
            frames.as_ref().is_some_and(|frames| {
                let elapsed = self.frame.saturating_sub(*start);
                popup_moves(popup, frames.len() as u64, elapsed)
            })
        })
    }

    /// Every [`MOUTH_PERIOD`] frames, moves the mouths of the characters
    /// and of the background whose speaker's voice plays.
    fn move_mouths(&mut self) {
        if !self.frame.is_multiple_of(MOUTH_PERIOD)
            || (self.shown.cast.is_empty() && self.shown.mouths.is_empty())
        {
            return;
        }
        let peak = (self.mixer.as_ref())
            .filter(|_| !self.game.engine.skipping)
            .and_then(|m| m.peak(CHANNEL_VOICE, MOUTH_WINDOW));
        let frame = character::mouth_frame(peak, &mut self.mouth_step);
        let speaker = self.game.engine.speaker().0.max(0) as usize;
        let mut moved = self.shown.cast.set_mouths(speaker, frame);
        for (mouth, shown) in &mut self.shown.mouths {
            // The others stay as they are.
            let wanted = Some(frame.min(mouth.frames.len() - 1));
            if mouth.speaker == speaker && *shown != wanted {
                *shown = wanted;
                moved = true;
            }
        }
        if moved {
            self.draw_scene();
        }
    }

    /// `sys 40`: the scene, already on the canvas, comes in through the
    /// effect of `kind`.
    fn start_transition(&mut self, old: Canvas, kind: i32, mode: i32, speed: i32) {
        let effect = match kind {
            0 => Effect::Cut,
            1 | 9 | 10 if mode == 1 => Effect::Mosaic,
            2 => {
                let rule = transition::pattern_file(mode)
                    .and_then(|file| self.game.engine.assets().gray(file));
                Effect::pattern(mode, rule)
            }
            4 => (self.game.engine.assets().gray("OVERFLOW.ALPM"))
                .and_then(|(w, h, rule)| Effect::rule(mode, rule, w, h))
                .unwrap_or(Effect::Fade),
            _ => Effect::Fade,
        };
        self.transition = match effect {
            Effect::Cut => None,
            _ if self.game.engine.skipping || self.wipe_wait == 0 => None,
            effect => Some(Transition::new(
                effect,
                old,
                self.frame,
                transition::step(speed),
                self.wipe_wait,
            )),
        };
    }

    /// Runs the staff roll up to this frame; `leave` asks to end it.
    fn tick_roll(&mut self, leave: bool) {
        let due = (self.roll.as_mut()).map_or(vec![Cue::End], |r| r.tick(self.frame, leave));
        for cue in due {
            match cue {
                Cue::Picture { n, slow } => {
                    let old = self.canvas.clone();
                    let name = roll::picture_file(n);
                    match self.game.engine.assets().picture(&name, &["crgb"]) {
                        Some(picture) => self.canvas.draw(&picture, 0, 0, 255),
                        None => self.canvas.clear(Color::BLACK),
                    }
                    self.transition = Some(Transition::new(
                        Effect::Fade,
                        old,
                        self.frame,
                        transition::step(if slow { 4 } else { 0 }),
                        self.wipe_wait,
                    ));
                }
                Cue::Page(n) => {
                    let page = self.game.engine.assets().gray(&roll::page_file(n));
                    if let (Some(roll), Some((608, _, rows))) = (&mut self.roll, page) {
                        roll.show_page(rows);
                    }
                }
                Cue::FadeMusic => self.fade_music(4),
                Cue::End => {
                    self.stop(CHANNEL_MUSIC);
                    self.transition = None;
                    self.roll = None;
                    self.mode = Mode::Running;
                }
            }
        }
    }

    /// Runs the script until it waits for something, and starts waiting.
    fn run(&mut self) {
        for _ in 0..REQUESTS_PER_FRAME {
            if self.mode != Mode::Running {
                return;
            }
            let old = self.canvas.clone();
            let request = self.game.run().clone();
            self.play_cues();
            self.sync_scene();
            self.mode = self.wait_for(request, old);
        }
    }

    /// What to wait for after `request`; menus answered at once leave the
    /// game running.
    fn wait_for(&mut self, request: Request, old: Canvas) -> Mode {
        let skipping = self.game.engine.skipping;
        match request {
            Request::Message(message) => {
                if let Some(voice) = &message.voice {
                    let clip = self.game.engine.assets().voice(voice);
                    self.play(CHANNEL_VOICE, clip);
                }
                self.message_done = None;
                let speaker = message.speaker.1;
                self.glyphs_before = self.window_glyphs;
                let geometry = Geometry::of(message.style, self.window_glyphs);
                self.window_glyphs = (geometry.size, geometry.gap);
                let mut m = Message::new(
                    (message.text, message.translated),
                    (
                        (!speaker.is_empty()).then_some(speaker),
                        message.speaker_translated,
                    ),
                    message.speaker.0.max(0) as usize,
                    message.style,
                    geometry,
                    if skipping { 0 } else { MESSAGE_PAUSE },
                );
                self.lay_out(&mut m);
                Mode::Message(Box::new(m))
            }
            Request::Choice {
                style,
                options,
                translated,
                refs,
                current,
                ..
            } => {
                // `SetMessageWindowStyle(style)` first.
                self.glyphs_before = self.window_glyphs;
                let geometry = Geometry::of(style, self.window_glyphs);
                self.window_glyphs = (geometry.size, geometry.gap);
                let chosen = (refs.iter())
                    .map(|&r| self.game.engine.chosen.contains(r))
                    .collect();
                // `MouseMove`: the pointer starts on the current answer.
                let start = (self.settings.int("MouseMove").is_some_and(|v| v != 0))
                    .then(|| usize::try_from(current - 1).ok())
                    .flatten();
                let options = (options, translated);
                let choice = Choice::new(style, options, refs, chosen, geometry, start);
                Mode::Choice(Box::new(choice))
            }
            Request::Pause(Pause::Click) => {
                self.message_done = None;
                Mode::Click
            }
            Request::Pause(Pause::Time(ms)) => {
                Mode::Wait(self.frame + u64::from(ms) * u64::from(vnr_core::FPS) / 1000)
            }
            Request::Pause(Pause::Popup) => {
                let last = self.shown.scene.popups.last().zip(self.shown.popups.last());
                match last {
                    Some((popup, (Some(frames), start))) => {
                        let ticks = popup_ticks(popup);
                        let cut = matches!(popup.info().play, PopupPlay::Once { cut: true, .. });
                        Mode::Popup {
                            until: start + ticks * frames.len() as u64,
                            cut,
                        }
                    }
                    _ => Mode::Running,
                }
            }
            Request::Pause(Pause::Transition { kind, mode, speed }) => {
                self.start_transition(old, kind, mode, speed);
                if self.transition.is_some() {
                    Mode::Transition
                } else {
                    Mode::Running
                }
            }
            Request::Pause(pause) => {
                let channel = match pause {
                    Pause::Sound => CHANNEL_SOUND,
                    Pause::Music => CHANNEL_MUSIC,
                    _ => CHANNEL_VOICE,
                };
                if self.playing(channel) && !skipping {
                    Mode::Channel(channel)
                } else {
                    Mode::Running
                }
            }
            Request::Screen {
                screen: Screen::StartMenu { current },
                ..
            } => self.open_start_menu(current, old),
            Request::Screen {
                screen: Screen::Title { how },
                ..
            } => {
                let saves = (self.data_dir.as_ref()).is_some_and(|dir| {
                    (Slots::new(dir.clone()).summaries().iter()).any(Option::is_some)
                });
                let menu = PictureMenu::side_title(self.game.engine.assets(), saves);
                let (kind, mode, speed) = if how == 0 {
                    screens::SIDE_TITLE_FIRST
                } else {
                    screens::FADE_IN
                };
                let screen = OwnScreen::side_title(menu, how == 0);
                self.open_screen(screen, old, Some((kind, mode, speed)))
            }
            Request::Screen {
                screen: Screen::CategoryMenu { current },
                ..
            } => {
                let menu = StaffMenu::new(self.game.engine.assets(), current, self.staff_pages);
                let screen = OwnScreen::new(Kinds::Staff(menu));
                self.open_screen(screen, old, Some(screens::FADE_IN))
            }
            Request::Screen {
                screen: Screen::ToggleMenu { .. },
                ..
            } => {
                let menu = SwitchMenu::new(self.game.engine.assets());
                let screen = OwnScreen::new(Kinds::Switches(menu));
                self.open_screen(screen, old, Some(screens::FADE_IN))
            }
            Request::Screen {
                screen: Screen::PcMenu { first, set },
                ..
            } => {
                let menu = PcMenu::menu(self.game.engine.assets(), first, set);
                let transition = menu.coming_in();
                self.open_screen(OwnScreen::new(Kinds::Pc(menu)), old, Some(transition))
            }
            Request::Screen {
                screen: Screen::PcSubmenu { current, set, page },
                ..
            } => {
                let menu = PcMenu::lesson(self.game.engine.assets(), current, set, page);
                let transition = menu.coming_in();
                self.open_screen(OwnScreen::new(Kinds::Pc(menu)), old, Some(transition))
            }
            Request::Screen {
                screen: Screen::QuizTitle { fade },
                ..
            } => {
                let menu = QuizMenu::title(self.game.engine.assets());
                self.open_quiz(menu, fade == 0, old)
            }
            Request::Screen {
                screen: Screen::QuizOpponents { fade, mask },
                ..
            } => {
                let menu = QuizMenu::opponents(self.game.engine.assets(), mask);
                self.open_quiz(menu, fade == 0, old)
            }
            Request::Screen {
                screen: Screen::QuizContinue { .. },
                ..
            } => {
                let menu = QuizMenu::continue_question(self.game.engine.assets());
                self.open_quiz(menu, false, old)
            }
            Request::Screen {
                screen: Screen::QuizOptions { fade },
                ..
            } => {
                let options = self.game.engine.options;
                let menu = QuizMenu::options(self.game.engine.assets(), &options);
                self.open_quiz(menu, fade == 0, old)
            }
            Request::Screen {
                screen: Screen::QuizRound(round),
                ..
            } => {
                // Drawn at once over the scene (`0x436850`), no transition.
                let window = self.settings.message_window();
                let round = QuizRound::new(self.game.engine.assets(), round, window);
                self.open_screen(OwnScreen::new(Kinds::Round(Box::new(round))), old, None)
            }
            Request::Screen {
                screen: Screen::TypingVersus { pictures, .. },
                ..
            } => {
                // Over the screen as it is (`0x40b450`), no transition.
                let versus = typing::Versus::new(self.game.engine.assets(), &pictures);
                let screen = OwnScreen::new(Kinds::Typing(TypingScreen::Versus(versus)));
                self.open_screen(screen, old, None)
            }
            Request::Screen {
                screen: Screen::TypingContinue { value },
                ..
            } => {
                let question = typing::Continue::new(self.game.engine.assets(), value);
                let screen = OwnScreen::new(Kinds::Typing(TypingScreen::Continue(question)));
                self.open_screen(screen, old, None)
            }
            Request::Screen {
                screen: Screen::TypingOptions { value },
                ..
            } => {
                let options = self.game.engine.options;
                let options = typing_options::Options::new(self.game.engine.assets(), &options);
                let screen = TypingScreen::Options(options);
                let (transition, hold) = screen.coming_in(value == 0);
                let screen = OwnScreen::held(Kinds::Typing(screen), hold);
                self.open_screen(screen, old, transition)
            }
            Request::Screen {
                screen: Screen::TypingRound(word),
                ..
            } => {
                // Over the screen as it is (`0x40b8d0`), no transition;
                // auto mode is the script's (`sys 9d`).
                let mut round = TypingRound::new(word);
                round.auto = self.game.engine.auto_advance != 0;
                let word = WordScreen::new(self.game.engine.assets(), round);
                self.open_screen(OwnScreen::new(Kinds::Word(Box::new(word))), old, None)
            }
            Request::Screen {
                screen: Screen::Score(sheet),
                ..
            } => {
                // Over the screen halved, with a cross-fade (`0x40cfa0`,
                // `0x40cea0`).
                let screen = OwnScreen::new(Kinds::Score(ScoreScreen::new(sheet)));
                self.open_screen(screen, old, Some(ScoreScreen::coming_in()))
            }
            Request::Movie(name) => self.play_movie(&name),
            Request::StaffRoll { seen } => {
                self.roll = Some(Roll::new(self.frame, seen));
                Mode::Roll
            }
            // `sys e1` (`0x4318f0`): the load dialog.
            Request::LoadScreen => {
                self.event = Some(SessionEvent::OpenLoad);
                Mode::Paused
            }
            Request::DisplaySettings => Mode::Running,
            Request::Names => Mode::Running,
            Request::Quit => {
                self.stop_all();
                self.event = Some(SessionEvent::Exit);
                Mode::Ended(String::new())
            }
            Request::Ended(reason) => {
                eprintln!("the game stopped: {reason}");
                Mode::Ended(reason)
            }
            Request::SceneEnd => {
                self.stop_all();
                self.end_replay();
                self.event = Some(SessionEvent::ToMenu);
                Mode::Paused
            }
        }
    }

    /// Replays scene `script` of the extras ([`extras::SCENES`]), with the
    /// flags as they are.
    fn start_scene(&mut self, script: &str) -> Result<(), String> {
        if extras::scene(script).is_none() {
            return Err(format!("{script} is not a scene of the extras"));
        }
        let flags = self.game.engine.system.clone();
        self.boot(Some(script))?;
        self.game.engine.replay = true;
        self.flags_before_replay = Some(flags);
        Ok(())
    }

    /// Puts back the flags a replayed scene may have changed.
    fn end_replay(&mut self) {
        if let Some(flags) = self.flags_before_replay.take() {
            self.game.engine.system = flags;
        }
        self.game.engine.replay = false;
    }

    /// `sys 7b` (`StartMenu`, `0x42a730`): the start menu, or with
    /// `current` not 0 the menu after the greeting (`0x42aef0`). Both end
    /// auto mode (`FUN_00424cb0`).
    fn open_start_menu(&mut self, current: i32, old: Canvas) -> Mode {
        let open = self.game.engine.flag(screens::AFTER_STORY_FLAG) != 0;
        let assets = self.game.engine.assets();
        let (menu, transition) = if current == 0 {
            let menu = PictureMenu::start_menu(assets, open);
            (menu, Some(screens::FADE_IN))
        } else {
            (PictureMenu::greeting(assets), None)
        };
        self.open_screen(OwnScreen::new(Kinds::Menu(menu)), old, transition)
    }

    /// Whether a word of the typing game is on screen.
    fn typing_round(&self) -> bool {
        matches!(&self.mode, Mode::Screen(s) if matches!(s.kind, Kinds::Word(_)))
    }

    /// One of the quiz's menus; `first` is its first showing.
    fn open_quiz(&mut self, menu: QuizMenu, first: bool, old: Canvas) -> Mode {
        let (transition, hold) = menu.coming_in(first);
        self.open_screen(OwnScreen::held(Kinds::Quiz(menu), hold), old, transition)
    }

    /// Shows one of the game's screens, coming in through `transition`.
    /// All end auto mode (`FUN_00424cb0`).
    fn open_screen(
        &mut self,
        mut screen: OwnScreen,
        old: Canvas,
        transition: Option<(i32, i32, i32)>,
    ) -> Mode {
        // `MouseMove` (`0x153ca4e`): the pointer starts on the first entry,
        // which sounds as the pointer entering it does.
        if self.settings.int("MouseMove").is_some_and(|v| v != 0) {
            for cue in screen.pointer_to_first() {
                if let screens::Cue::Sound(sound) = cue {
                    self.play_sound(sound);
                }
            }
        }
        if self.auto {
            self.event = Some(SessionEvent::ToggleAuto);
        }
        draw_own_screen(&mut self.canvas, &mut self.font, &mut self.mincho, &screen);
        if let Some((kind, mode, speed)) = transition {
            self.start_transition(old, kind, mode, speed);
        }
        Mode::Screen(Box::new(screen))
    }

    /// A screen's sound, played once: build 201's sounds are `.adps`,
    /// which load looping like music.
    fn play_sound(&mut self, name: &str) {
        let clip = (self.game.engine.assets().sound(name))
            .map(|clip| Arc::new((*clip).clone().without_loop()));
        self.play(CHANNEL_SOUND, clip);
    }

    /// `sys 35`: plays a movie and waits for it.
    fn play_movie(&mut self, name: &str) -> Mode {
        if self.game.engine.skipping {
            return Mode::Running;
        }
        let small = self.settings.int("MovieType") == Some(1);
        match Movie::open(&self.root, name, small) {
            Ok(mut movie) => {
                movie.set_clean(self.player.clean_movies);
                self.stop(CHANNEL_MUSIC);
                let volume = self.channel_volume(CHANNEL_MOVIE);
                movie.start(self.mixer.as_ref(), CHANNEL_MOVIE, volume, self.frame);
                self.movie = Some(movie);
                Mode::Movie
            }
            Err(e) => {
                eprintln!("{e}");
                Mode::Running
            }
        }
    }

    /// Characters to reveal this frame (everything when text is instant).
    fn reveal_step(&mut self) -> usize {
        match self.player.chars_per_second() {
            Some(cps) => {
                self.reveal += cps / vnr_core::FPS as f32;
                let n = self.reveal.floor();
                self.reveal -= n;
                n as usize
            }
            None => usize::MAX / 2,
        }
    }

    /// Whether window style 0 is up with its button bar.
    fn bar_shown(&self) -> bool {
        !self.hidden
            && self.game.engine.window_visible
            && matches!(&self.mode, Mode::Message(m) if m.window == 0)
    }

    /// The button of the bar at `(x, y)`, while it is up.
    fn window_button(&self, x: i32, y: i32) -> Option<Button> {
        let skin = self.skin.as_ref().filter(|_| self.bar_shown())?;
        skin.button_at(x, y)
    }

    /// Lays `message` out for the player's text settings.
    fn lay_out(&mut self, message: &mut Message) {
        let look = Look::new(&self.player);
        message.lay_out(&self.settings, &look, &mut self.font, &mut self.mincho);
    }

    fn input(&mut self, frame: &Frame<'_>) {
        if self.history.is_some() {
            self.history_input(frame.input, frame.number);
            return;
        }
        let mut advance = false;
        let mut pointer = None;
        let mut click = None;
        let mut moved: i32 = 0;
        let mut wheel: i32 = 0;
        let mut side: i32 = 0;
        let mut cancel = false;
        let mut number = None;
        // The typing game's key queue (`0x4202f0`).
        let typing = self.typing_round();
        let mut keys = Vec::new();
        for event in frame.input {
            if typing {
                keys.extend(queued_keys(event));
            }
            match *event {
                InputEvent::Wheel(steps) => wheel += steps,
                InputEvent::MouseMove { x, y } => pointer = Some((x, y)),
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    pointer = Some((x, y));
                    // The bar of window style 0 (`FUN_00424e70`): hide the
                    // window, or turn auto mode on or off (which the
                    // interface keeps).
                    match self.window_button(x, y) {
                        Some(Button::Hide) => self.hidden = true,
                        Some(Button::Auto) => self.event = Some(SessionEvent::ToggleAuto),
                        None => {
                            click = Some((x, y));
                            if self.hidden {
                                self.hidden = false;
                            } else {
                                advance = true;
                            }
                        }
                    }
                }
                InputEvent::MouseDown {
                    button: MouseButton::Middle,
                    ..
                } if !typing => self.hidden = !self.hidden,
                InputEvent::KeyDown(Key::Enter | Key::Space) => advance = true,
                InputEvent::KeyDown(Key::Control) => self.game.engine.hold_skip(true),
                InputEvent::KeyUp(Key::Control) => self.game.engine.hold_skip(false),
                InputEvent::KeyDown(Key::Up) => moved -= 1,
                InputEvent::KeyDown(Key::Down) => moved += 1,
                InputEvent::KeyDown(Key::Left) => side -= 1,
                InputEvent::KeyDown(Key::Right) => side += 1,
                InputEvent::KeyDown(Key::Escape) => cancel = true,
                // Keys 1–4 and the keypad's (the quiz's answers).
                InputEvent::KeyDown(Key::Char(c @ '1'..='4')) => {
                    number = c.to_digit(10).map(|n| n as usize);
                }
                _ => {}
            }
        }
        if !self.bar_shown() {
            self.window_hover = None;
        } else if let Some((x, y)) = pointer {
            self.window_hover = self.window_button(x, y);
        }
        let skip = self.game.engine.skipping;
        let step = self.reveal_step();
        let mut cut_popup = false;
        let mut roll = false;
        let voice_busy = self.player.wait_voice && self.playing(CHANNEL_VOICE);
        let mut answer = None;
        let look = Look::new(&self.player);
        match &mut self.mode {
            Mode::Message(m) => m.lay_out(&self.settings, &look, &mut self.font, &mut self.mincho),
            Mode::Choice(c) => c.lay_out(&self.settings, &look, &mut self.font, &mut self.mincho),
            _ => {}
        }
        let mut picked_choice = None;
        let mut sounds = Vec::new();
        let mut redraw = false;
        let mut cues = Vec::new();
        let entering = (self.transition.as_ref()).is_some_and(|t| !t.done(frame.number));
        let heard = (self.playing(CHANNEL_SOUND), self.playing(CHANNEL_VOICE));
        match &mut self.mode {
            Mode::Message(m) => {
                let total = m.page_len();
                match m.state {
                    State::Pause(n) if n > 0 && !(advance || skip) => m.state = State::Pause(n - 1),
                    State::Pause(_) | State::Typing => {
                        m.state = State::Typing;
                        m.shown = if advance || skip {
                            total
                        } else {
                            (m.shown + step).min(total)
                        };
                        if m.shown >= total {
                            m.state = State::Waiting;
                            self.message_done = None;
                            // Skipping does not stop at the waits.
                            if skip && m.last_page() {
                                self.mode = Mode::Running;
                            } else if skip {
                                m.next_page();
                            }
                        }
                    }
                    State::Waiting => {
                        // Auto mode moves on after a time that grows with
                        // the page (and, at the end, once the voice ended).
                        let last = m.last_page();
                        let done = *self.message_done.get_or_insert(frame.number);
                        let auto = self.auto
                            && !(last && voice_busy)
                            && frame.number >= done + self.player.auto_wait(total);
                        if advance || skip || auto {
                            if last {
                                self.mode = Mode::Running;
                            } else {
                                m.next_page();
                                self.message_done = None;
                            }
                        }
                    }
                }
            }
            Mode::Choice(c) => {
                if let Some((x, y)) = pointer {
                    c.point(x, y);
                }
                // The wheel up moves up, as Up does.
                c.step(moved - wheel);
                let picked = match click {
                    Some((x, y)) => c.at(x, y),
                    None if advance => c.hover,
                    None => None,
                };
                if let Some(i) = picked {
                    picked_choice = Some((c.style, c.refs.get(i).copied()));
                    answer = Some(vec![i as i32 + 1]);
                }
            }
            // Not while it comes in: the transition runs first.
            Mode::Screen(_) if entering => {}
            Mode::Screen(screen) => {
                screen.hear(heard.0, heard.1);
                cues = screen.tick(frame.number * 1000 / u64::from(vnr_core::FPS));
                for &key in &keys {
                    cues.extend(screen.key(key));
                }
                if !screen.busy() {
                    if let Some((x, y)) = pointer {
                        cues.extend(screen.point(x, y));
                    }
                    let steps = moved - wheel;
                    if steps != 0 {
                        cues.extend(screen.step(steps.signum()));
                    }
                    if side != 0 {
                        cues.extend(screen.side(side.signum()));
                    }
                    if cancel {
                        cues.extend(screen.cancel());
                    }
                    if let Some(n) = number {
                        cues.extend(screen.number(n));
                    }
                    if click.is_some() || advance {
                        cues.extend(screen.pick(click));
                    }
                }
            }
            Mode::Wait(until) => {
                if frame.number >= *until || advance || skip {
                    self.mode = Mode::Running;
                }
            }
            Mode::Popup { until, cut } => {
                if frame.number >= *until {
                    self.mode = Mode::Running;
                } else if advance && *cut {
                    cut_popup = true;
                }
            }
            Mode::Click => {
                let done = *self.message_done.get_or_insert(frame.number);
                let auto =
                    self.auto && !voice_busy && frame.number >= done + self.player.auto_wait(0);
                if advance || skip || auto {
                    self.mode = Mode::Running;
                }
            }
            Mode::Transition => {
                if skip {
                    self.transition = None;
                }
                if self
                    .transition
                    .as_ref()
                    .is_none_or(|t| t.done(frame.number))
                {
                    self.transition = None;
                    self.mode = Mode::Running;
                }
            }
            Mode::Channel(channel) => {
                let channel = *channel;
                if !self.playing(channel) || advance || skip {
                    self.mode = Mode::Running;
                }
            }
            Mode::Movie => {
                let playing = match self.movie.as_mut() {
                    Some(movie) => movie.advance(self.mixer.as_ref(), CHANNEL_MOVIE, frame.number),
                    None => false,
                };
                if !playing || advance || skip {
                    self.movie = None;
                    self.stop(CHANNEL_MOVIE);
                    self.mode = Mode::Running;
                }
            }
            Mode::Roll => roll = true,
            Mode::Running | Mode::Paused | Mode::Ended(_) => {}
        }
        if roll {
            self.tick_roll(advance);
        }
        if cut_popup {
            // The last frame, faded in (`0x408eb0`).
            let old = self.canvas.clone();
            if let Some((_, start)) = self.shown.popups.last_mut() {
                *start = 0;
            }
            self.draw_scene();
            self.start_transition(old, 1, 0, 0);
            self.mode = if self.transition.is_some() {
                Mode::Transition
            } else {
                Mode::Running
            };
        }
        if let Some((style, option)) = picked_choice {
            // `sys 07` records the option; picking ends auto mode.
            if style == 0
                && let Some(option) = option
                && let Err(e) = self.game.engine.chosen.choose(option)
            {
                eprintln!("could not save the options picked: {e}");
            }
            if self.auto {
                self.event = Some(SessionEvent::ToggleAuto);
            }
        }
        let mut fade = None;
        let mut voices = Vec::new();
        for cue in cues {
            match cue {
                screens::Cue::Sound(sound) => sounds.push(sound),
                screens::Cue::Redraw => redraw = true,
                screens::Cue::Fade(transition) => fade = Some(transition),
                screens::Cue::Answer(value) => answer = Some(vec![value]),
                screens::Cue::Voice(kind) => voices.push(kind),
                screens::Cue::WordVoice => {
                    if let Mode::Screen(screen) = &self.mode
                        && let Kinds::Word(w) = &screen.kind
                    {
                        let voice = w.round.word().voice.clone();
                        self.play_voice(&voice);
                    }
                }
                screens::Cue::Music(track) => {
                    self.game.engine.play_music(track, false);
                    self.play_cues();
                }
            }
        }
        sounds.dedup();
        for sound in sounds {
            self.play_sound(sound);
        }
        // The quiz's opponent: a voice is picked whether or not it plays.
        // The typing game's remarks are picked only when said
        // (`0x40cd80` is called under the voice switch).
        for kind in voices {
            let Mode::Screen(screen) = &self.mode else {
                continue;
            };
            let engine = &mut self.game.engine;
            let voice = match &screen.kind {
                Kinds::Round(r) => {
                    let (category, voiced) = (r.round().category, r.round().voiced);
                    engine.quiz.voice(category, kind).filter(|_| voiced)
                }
                Kinds::Word(w) if w.round.word().voiced => {
                    (engine.typing).remark(w.category(), kind, &mut engine.quiz)
                }
                _ => None,
            };
            if let Some(voice) = voice {
                self.play_voice(voice);
            }
        }
        // A word of opponent 0x21 lost: the gag first (`0x40b0a0`).
        if answer.is_some()
            && let Mode::Screen(screen) = &mut self.mode
            && let Kinds::Word(w) = &mut screen.kind
            && w.wants_gag()
        {
            let falls = self.game.engine.quiz.rand() & 1 == 0;
            w.gag(self.game.engine.assets(), falls);
            answer = None;
            redraw = true;
        }
        if let Some((kind, mode, speed)) = fade {
            let old = self.canvas.clone();
            self.draw_scene();
            self.start_transition(old, kind, mode, speed);
        } else if redraw {
            self.draw_scene();
        }
        if let Some(mut values) = answer {
            let mut stays = true;
            if let Mode::Screen(screen) = &self.mode {
                match &screen.kind {
                    Kinds::Staff(staff) => self.staff_pages = staff.pages,
                    // The result, then the gauges as the round left them;
                    // the round's record kept for the score sheets.
                    Kinds::Word(w) => {
                        let round = &w.round;
                        values = vec![values[0], round.gauges.0, round.gauges.1];
                        if let Some(record) = round.record() {
                            self.game.engine.typing.keep(record.clone());
                        }
                    }
                    Kinds::Typing(typing) => {
                        stays = typing.stays();
                        let options = &mut self.game.engine.options;
                        if let Some(chosen) = typing.options_result(options) {
                            *options = chosen;
                            self.keep_minigame_options();
                        }
                    }
                    Kinds::Quiz(quiz) => {
                        stays = quiz.stays();
                        if let Some(quiz) = quiz.options_result() {
                            let options = &mut self.game.engine.options;
                            options.quiz_level = quiz.quiz_level;
                            options.quiz_continues = quiz.quiz_continues;
                            options.quiz_ponpon = quiz.quiz_ponpon;
                            self.keep_minigame_options();
                        }
                    }
                    _ => {}
                }
            }
            self.game.answer(&values);
            self.game.engine.window_visible = false;
            self.mode = Mode::Running;
            if stays {
                // The screen stays until the script draws.
                self.stale = true;
            } else {
                // The continue questions put the screen back as it was.
                self.draw_scene();
            }
        }
    }

    /// The entries of the original's history on screen, as `(entry,
    /// top)`, laid out for the player's text settings.
    fn history_placed(&mut self) -> Vec<(usize, i32)> {
        let look = Look::new(&self.player);
        let Some(screen) = &mut self.history else {
            return Vec::new();
        };
        let history = &self.game.engine.history;
        screen.placed(
            history,
            &self.settings,
            &look,
            &mut self.font,
            &mut self.mincho,
        )
    }

    /// The button of the history's bar at `(x, y)`, if any.
    fn history_button(&self, x: i32, y: i32) -> Option<BarButton> {
        self.history_art.as_ref()?.as_ref()?.button(x, y)
    }

    /// Replays the voice of history entry `index`, if it has one
    /// (`0x440390`).
    fn replay_history_voice(&mut self, index: usize) {
        let voice = (self.game.engine.history.get(index)).and_then(|e| e.voice.clone());
        if let Some(voice) = voice {
            let clip = self.game.engine.assets().voice(&voice);
            self.play(CHANNEL_VOICE, clip);
        }
    }

    /// Input while the original's history is open (`0x405260`, Pure
    /// Mail's): the bar's buttons, the arrows and the wheel move through
    /// the entries, a click on an entry puts it in the middle or, if it
    /// already is, plays its voice again, and the middle button drags.
    /// One step forward at the last entry closes it, as do the right
    /// button, Escape, Backspace, Space and the bar's last button.
    fn history_input(&mut self, input: &[InputEvent], frame: u64) {
        let Some(mut screen) = self.history.take() else {
            return;
        };
        let len = self.game.engine.history.len();
        let mut open = true;
        for event in input {
            // Anything else ends a drag, and then does what it does.
            if screen.view.drag.is_some()
                && !matches!(
                    event,
                    InputEvent::MouseMove { .. }
                        | InputEvent::KeyUp(_)
                        | InputEvent::MouseUp { .. }
                )
            {
                screen.view.drag = None;
            }
            let steps = match *event {
                InputEvent::MouseMove { x, y } => {
                    screen.view.pointer = (x, y);
                    let hover = self.history_button(x, y);
                    if hover != screen.view.hover {
                        screen.view.hover = hover;
                        screen.view.dimmed = true;
                    }
                    None
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    screen.view.pointer = (x, y);
                    match self.history_button(x, y) {
                        Some(BarButton::PageBack) => Some(-(PAGE as i32)),
                        Some(BarButton::Back) => Some(-1),
                        Some(BarButton::Forward) => Some(1),
                        Some(BarButton::PageForward) => Some(PAGE as i32),
                        Some(BarButton::Close) => {
                            open = false;
                            None
                        }
                        None => {
                            self.history = Some(screen);
                            let placed = self.history_placed();
                            screen = self.history.take().expect("the history is open");
                            match screen.entry_at(&placed, x, y) {
                                Some(i) if i != screen.view.current => screen.view.centre(i),
                                _ => self.replay_history_voice(screen.view.current),
                            }
                            None
                        }
                    }
                }
                InputEvent::MouseDown {
                    button: MouseButton::Middle,
                    x,
                    y,
                } => {
                    screen.view.drag = Some(Drag {
                        x,
                        y,
                        moved: None,
                        next: frame,
                    });
                    None
                }
                InputEvent::MouseUp {
                    button: MouseButton::Middle,
                    ..
                } => {
                    screen.view.drag = None;
                    None
                }
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                }
                | InputEvent::KeyDown(Key::Escape | Key::Backspace | Key::Space) => {
                    open = false;
                    None
                }
                InputEvent::KeyDown(Key::Enter) => {
                    self.replay_history_voice(screen.view.current);
                    None
                }
                InputEvent::Wheel(n) if n > 0 => Some(-1),
                InputEvent::Wheel(n) if n < 0 => Some(1),
                InputEvent::KeyDown(Key::Up) => Some(-1),
                InputEvent::KeyDown(Key::Down) => Some(1),
                InputEvent::KeyDown(Key::PageUp) => Some(-(PAGE as i32)),
                InputEvent::KeyDown(Key::PageDown) => Some(PAGE as i32),
                InputEvent::KeyUp(Key::Control) => {
                    self.game.engine.hold_skip(false);
                    None
                }
                _ => None,
            };
            if let Some(steps) = steps
                && !screen.view.step(steps, len)
            {
                open = false;
            }
            if !open {
                return;
            }
        }
        // Away from the grip, the history moves on by itself.
        let view = &mut screen.view;
        if let Some(drag) = &mut view.drag {
            let steps = Drag::steps(view.pointer.1 - drag.y);
            if steps == 0 {
                if drag.moved.is_some() {
                    drag.moved = Some(0);
                }
            } else if frame >= drag.next {
                drag.moved = Some(steps);
                drag.next = frame + DRAG_REPEAT;
                if !view.step(steps, len) {
                    return;
                }
            }
        }
        self.history = Some(screen);
    }

    /// The original's history over the scene ([`history::Screen::draw`]).
    fn draw_history(&mut self, surface: &mut Surface) {
        let placed = self.history_placed();
        let look = Look::new(&self.player);
        let (Some(screen), Some(Some(art))) = (&self.history, &self.history_art) else {
            return;
        };
        screen.draw(
            surface,
            &placed,
            art,
            &look,
            &mut self.font,
            &mut self.mincho,
        );
    }

    /// The pictures of the message window and its click-wait mark, at
    /// the game's size (the interface scales them with the screen).
    fn draw_window(&mut self, canvas: &mut Surface) {
        if let Mode::Choice(c) = &self.mode {
            if !self.hidden {
                let look = Look::new(&self.player);
                let skin = (self.skin)
                    .get_or_insert_with(|| Skin::load(self.game.engine.assets(), &self.settings));
                skin.draw_choice(canvas, c, &look);
            }
            return;
        }
        let Mode::Message(m) = &self.mode else {
            return;
        };
        if self.hidden || !self.game.engine.window_visible {
            return;
        }
        let look = Look::new(&self.player);
        let skin = (self.skin)
            .get_or_insert_with(|| Skin::load(self.game.engine.assets(), &self.settings));
        skin.draw(
            canvas,
            &m.geometry,
            m.window,
            &look,
            self.auto,
            self.window_hover,
        );
        if m.state == State::Waiting
            && let Some(done) = self.message_done
        {
            let ms = self.frame.saturating_sub(done) * 1000 / u64::from(vnr_core::FPS);
            skin.draw_mark(canvas, m.window, self.auto, ms);
        }
    }

    /// The text of the message window and the choices.
    fn draw_text(&mut self, canvas: &mut Surface) {
        if self.hidden {
            return;
        }
        let size = self.player.text_px();
        let contrast = self.player.high_contrast;
        let outline = self.player.outline;
        let style = |color, shadow, bold| text_style(size, contrast, outline, color, shadow, bold);
        match &mut self.mode {
            Mode::Message(m) => {
                if !self.game.engine.window_visible {
                    return;
                }
                let look = Look::new(&self.player);
                m.lay_out(&self.settings, &look, &mut self.font, &mut self.mincho);
                m.draw_text(canvas, &look, &mut self.font, &mut self.mincho);
            }
            Mode::Choice(c) => {
                let look = Look::new(&self.player);
                c.lay_out(&self.settings, &look, &mut self.font, &mut self.mincho);
                c.draw_text(
                    canvas,
                    &self.settings,
                    &look,
                    &mut self.font,
                    &mut self.mincho,
                );
            }
            Mode::Ended(reason) if !reason.is_empty() => {
                let ts = style(Color::WHITE, true, false);
                canvas.text(&mut self.font, 20.0, 20.0, reason, ts);
            }
            _ => {}
        }
    }
}

/// What the typing game's key queue (`0x4202f0`) takes of `event`: a key
/// by its place, as its JIS virtual key (with [`typing_round::SHIFT`]),
/// the left and middle buttons, the wheel's steps.
fn queued_keys(event: &InputEvent) -> Vec<u16> {
    match *event {
        InputEvent::KeyPosition { code, shift } => (typing_round::vk_of_usage(code))
            .map(|vk| vk | if shift { typing_round::SHIFT } else { 0 })
            .into_iter()
            .collect(),
        InputEvent::MouseDown {
            button: MouseButton::Left,
            ..
        } => vec![typing_round::LEFT_BUTTON],
        InputEvent::MouseDown {
            button: MouseButton::Middle,
            ..
        } => vec![typing_round::MIDDLE_BUTTON],
        InputEvent::Wheel(steps) => {
            let code = if steps > 0 {
                typing_round::WHEEL_UP
            } else {
                typing_round::WHEEL_DOWN
            };
            vec![code; steps.unsigned_abs() as usize]
        }
        _ => Vec::new(),
    }
}

/// Frames of the screen per frame of `popup`: `ms` for those that play
/// once (`0x408eb0` times them), `ms / 17` turns of 17 ms for those
/// behind the script (`0x4093f0`).
fn popup_ticks(popup: &Popup) -> u64 {
    let info = popup.info();
    let ticks = match info.play {
        PopupPlay::Once { .. } => u64::from(info.ms) * u64::from(vnr_core::FPS) / 1000,
        PopupPlay::Behind => u64::from(info.ms / 17),
    };
    ticks.max(1)
}

/// Whether `popup`, with `count` frames, still changes `elapsed` frames
/// after it started.
fn popup_moves(popup: &Popup, count: u64, elapsed: u64) -> bool {
    match popup.info().play {
        PopupPlay::Once { .. } => elapsed <= popup_ticks(popup) * count,
        PopupPlay::Behind => count > 1,
    }
}

/// ＭＳ Ｐ明朝 when the player keeps the game's own fonts.
fn mincho_for(choice: FontChoice) -> Option<Font> {
    (choice == FontChoice::Original)
        .then(|| choice.load(FontFamily::Mincho).ok())
        .flatten()
}

/// Draws a `sys 34` label as `0x43e5d0` lays it out: rows wrapped at its
/// width, the last of each paragraph not justified, moved to the centre
/// as its flags ask.
fn draw_label(canvas: &mut Canvas, font: &mut Font, label: &Label) {
    let (x, y, w, h) = label.rect();
    let (size, gap) = label.size_gap();
    let rows = pc::justified_rows(font, &label.text, size, w as f32);
    let rows = &rows[..rows.len().min(LABEL_ROWS)];
    let left = if label.has(Label::CENTRE_X) {
        let widest = (rows.iter())
            .map(|(row, justify)| {
                if *justify {
                    w as f32
                } else {
                    font.measure(row, size)
                }
            })
            .fold(0.0, f32::max);
        ((w as f32 - widest) / 2.0).floor()
    } else {
        0.0
    };
    let top = if label.has(Label::CENTRE_Y) {
        ((h as f32 - (size + gap) * rows.len() as f32) / 2.0).floor()
    } else {
        0.0
    };
    let style = TextStyle {
        bold: label.has(Label::MINCHO_BOLD),
        ..TextStyle::plain(size, Color::BLACK)
    };
    for (i, (row, justify)) in rows.iter().enumerate() {
        let at = (x as f32 + left, y as f32 + top + i as f32 * (size + gap));
        pc::draw_row(canvas, font, at, row, justify.then_some(w as f32), style);
    }
}

/// One of the game's screens over the scene; a quiz question also gets
/// its text.
fn draw_own_screen(
    canvas: &mut Canvas,
    gothic: &mut Font,
    mincho: &mut Option<Font>,
    screen: &OwnScreen,
) {
    screen.draw(canvas);
    match &screen.kind {
        Kinds::Round(round) => draw_round_text(canvas, gothic, mincho, round),
        Kinds::Word(word) => word.draw_text(canvas, gothic),
        Kinds::Score(sheet) => sheet.draw(canvas, gothic),
        _ => {}
    }
}

/// The quiz question's text, as `0x4376b0` lays out each block: rows
/// wrapped at its width (`0x425560`, the rows broken by the width
/// justified), at most 20, a glyph's height and the gap apart, centred up
/// and down as asked; a block after a label starts after the label's
/// widest row, and the question's number sits on the question's first row.
fn draw_round_text(
    canvas: &mut Canvas,
    gothic: &mut Font,
    mincho: &mut Option<Font>,
    round: &QuizRound,
) {
    let size = quiz_round::TEXT_SIZE as f32;
    let step = quiz_round::TEXT_SIZE + quiz_round::LINE_GAP;
    let texts = round.texts();
    let mut widths = vec![0i32; texts.len()];
    let mut tops = vec![0i32; texts.len()];
    let mut laid = Vec::with_capacity(texts.len());
    for (i, block) in texts.iter().enumerate() {
        let (mut x, y, mut w, h) = block.rect;
        if let Some(label) = block.after.and_then(|j| widths.get(j)) {
            x += label;
            w -= label + quiz_round::LABEL_GAP;
        }
        let font = match mincho {
            Some(m) if block.mincho => m,
            _ => &mut *gothic,
        };
        let rows = pc::justified_rows(font, &block.text, size, w as f32);
        let rows = &rows[..rows.len().min(quiz_round::MAX_ROWS)];
        widths[i] = (rows.iter())
            .map(|(row, justify)| {
                if *justify {
                    w
                } else {
                    font.measure(row, size).ceil() as i32
                }
            })
            .max()
            .unwrap_or(0);
        tops[i] = y + if block.centre_y {
            (h - step * rows.len() as i32) / 2
        } else {
            0
        };
        laid.push((x, w, rows.to_vec()));
    }
    for (i, (block, (x, w, rows))) in texts.iter().zip(laid).enumerate() {
        let top = block.row_of.and_then(|j| tops.get(j)).unwrap_or(&tops[i]);
        let font = match mincho {
            Some(m) if block.mincho => m,
            _ => &mut *gothic,
        };
        let color = match block.ink {
            Ink::Label | Ink::Plain => Color::rgb(240, 240, 232),
            Ink::Lit => Color::rgb(240, 0, 0),
        };
        let style = TextStyle {
            bold: block.mincho,
            ..TextStyle::plain(size, color)
        };
        for (k, (row, justify)) in rows.iter().enumerate() {
            let at = (x as f32, (top + k as i32 * step) as f32);
            pc::draw_row(canvas, font, at, row, justify.then_some(w as f32), style);
        }
    }
}

/// Draws `popup` as it is `elapsed` frames after it started.
fn draw_popup(canvas: &mut Canvas, popup: &Popup, frames: &[Sprite], elapsed: u64) {
    let count = frames.len() as u64;
    if count == 0 {
        return;
    }
    let step = elapsed / popup_ticks(popup);
    let (first, last) = match popup.info().play {
        PopupPlay::Behind => {
            let i = step % count;
            (i, i)
        }
        PopupPlay::Once { .. } if step >= count => (count - 1, count - 1),
        PopupPlay::Once { restore: true, .. } => (step, step),
        // Drawn over the frames before it.
        PopupPlay::Once { restore: false, .. } => (0, step),
    };
    for frame in &frames[first as usize..=last as usize] {
        canvas.draw(frame, popup.x, popup.y, 255);
    }
}

/// The game's colour and shadow, then the player's text settings.
fn text_style(
    size: f32,
    contrast: bool,
    outline: Outline,
    color: Color,
    shadow: bool,
    bold: bool,
) -> TextStyle {
    TextStyle {
        size,
        color: if contrast { Color::WHITE } else { color },
        shadow: match outline {
            Outline::Off => None,
            Outline::Shadow => shadow.then_some(Color::BLACK),
            Outline::Outline => Some(Color::BLACK),
        },
        outline: outline == Outline::Outline,
        shadow_offset: (1, 1),
        bold,
    }
}

impl Session for Play {
    fn title(&self) -> String {
        self.title.clone()
    }

    /// The chapter (`sys 19`), shown in the original's window title.
    fn caption(&self) -> Option<String> {
        let chapter = &self.game.engine.chapter;
        (!chapter.is_empty()).then(|| chapter.clone())
    }

    fn resolution(&self) -> (u32, u32) {
        (WIDTH, HEIGHT)
    }

    fn start(&mut self, start: Start) -> Result<(), String> {
        let entry = self.entry.clone();
        match start {
            Start::Scene(id) => self.start_scene(&id),
            Start::NewGame | Start::OriginalTitle => self.boot(entry.as_deref()),
        }
    }

    fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent {
        self.frame = frame.number;
        if self.mixer.is_none() {
            self.mixer = Some(frame.mixer.clone());
            self.apply_volumes();
            let ducking = self.settings.int("BgmWithVoiceVol50p") != Some(0);
            frame.mixer.set_ducking(ducking.then_some(Ducking {
                channel: CHANNEL_VOICE,
                hold: DUCK_HOLD_FRAMES,
            }));
        }
        self.input(frame);
        self.run();
        if self.mode == Mode::Roll {
            // Its first picture, on the frame it starts.
            self.tick_roll(false);
        } else {
            if self.sanm_moves() || self.popups_move() {
                self.draw_scene();
            }
            self.move_mouths();
        }
        let event = self.event.take().unwrap_or(SessionEvent::Continue);
        if let Some(movie) = &self.movie {
            movie.draw(frame.canvas);
            return event;
        }
        match &self.transition {
            Some(t) if !t.done(frame.number) => t.draw(&self.canvas, frame.canvas, frame.number),
            _ => frame.canvas.blend_from(&self.canvas, 255),
        }
        if let Some(roll) = &self.roll {
            roll.draw(frame.canvas);
        }
        if self.history.is_some() {
            if !self.overlay {
                self.draw_history(&mut Surface::unscaled(frame.canvas));
            }
            return event;
        }
        self.draw_window(&mut Surface::unscaled(frame.canvas));
        if !self.overlay {
            self.draw_text(&mut Surface::unscaled(frame.canvas));
        }
        event
    }

    /// The original's history is open, or a word of the typing game takes
    /// every key (Escape gives it up).
    fn own_screen(&self) -> bool {
        self.history.is_some() || self.typing_round()
    }

    /// While the history is dragged away from the grip, the program's
    /// pointer for that way; the usual arrow otherwise.
    fn pointer(&self) -> Option<Arc<Pointer>> {
        let moved = self.history.as_ref()?.view.drag?.moved?;
        self.pointers.as_ref()?.for_steps(moved)
    }

    /// The start menu waits.
    fn at_title(&self) -> bool {
        matches!(&self.mode, Mode::Screen(menu) if menu.is_start_menu())
    }

    /// While a message or a choice waits, outside the menus and
    /// minigames (see [`crate::save`]).
    fn can_save(&self) -> bool {
        self.history.is_none()
            && matches!(self.mode, Mode::Message(_) | Mode::Choice(_))
            && self.game.can_save()
    }

    fn save(&self) -> Result<SaveData, String> {
        if !self.can_save() {
            return Err("the game can only be saved while it waits for you".into());
        }
        let mut save = self.game.save_state()?;
        save.window_glyphs = self.glyphs_before;
        // Music that played once and ended is not started again.
        if matches!(save.engine.music, Some((_, true))) && !self.playing(CHANNEL_MUSIC) {
            save.engine.music = None;
        }
        let e = &save.engine;
        let chapter = [&e.chapter, &e.date]
            .into_iter()
            .find(|t| !t.is_empty())
            .map(|t| self.names.expand(t))
            .unwrap_or_default();
        let excerpt = e.waiting.excerpt();
        Ok(SaveData {
            payload: serde_json::to_value(&save).map_err(|e| e.to_string())?,
            chapter,
            excerpt,
        })
    }

    fn load(&mut self, data: &SaveData) -> Result<(), String> {
        let save: SaveFile = serde_json::from_value(data.payload.clone())
            .map_err(|e| format!("this save cannot be read: {e}"))?;
        let request = self.game.restore(&save)?;
        self.stop_all();
        self.movie = None;
        self.roll = None;
        self.transition = None;
        self.history = None;
        self.music = None;
        self.hidden = false;
        self.overlay = false;
        self.stale = false;
        self.shown = Shown::default();
        self.window_glyphs = save.window_glyphs;
        let old = self.canvas.clone();
        self.play_cues();
        self.sync_scene();
        self.mode = self.wait_for(request, old);
        Ok(())
    }

    /// The load screen of `sys e1` closed without loading.
    fn dismissed(&mut self) {
        if self.mode == Mode::Paused {
            self.mode = Mode::Running;
        }
    }

    fn history(&self) -> Vec<HistoryEntry> {
        (self.game.engine.history.iter())
            .map(|line| HistoryEntry {
                speaker: line.speaker.clone(),
                text: line.text.clone(),
                voice: line.voice.clone(),
            })
            .collect()
    }

    fn play_voice(&mut self, voice: &str) {
        let clip = self.game.engine.assets().voice(voice);
        self.play(CHANNEL_VOICE, clip);
    }

    /// The original's history (`0x405260`) while a message or a choice
    /// waits, save point or not, unless high contrast is on or its
    /// pictures are missing.
    fn open_history(&mut self) -> bool {
        let waiting = matches!(self.mode, Mode::Message(_) | Mode::Choice(_));
        if !waiting || self.history.is_some() || self.game.engine.history.is_empty() {
            return false;
        }
        if self.player.high_contrast {
            return false;
        }
        let assets = self.game.engine.assets();
        let art = self.history_art.get_or_insert_with(|| Art::load(assets));
        if art.is_none() {
            return false;
        }
        self.history = Some(history::Screen::new(self.game.engine.history.len()));
        true
    }

    fn apply(&mut self, settings: &PlayerSettings) {
        self.player = settings.clone();
        self.game.engine.skip_unread = settings.skip_unread;
        self.game.engine.full_screen = settings.fullscreen;
        self.apply_volumes();
        if let Some(movie) = &mut self.movie {
            movie.set_clean(settings.clean_movies);
        }
        if self.font_choice.is_some_and(|c| c != settings.game_font) {
            match settings.game_font.load(FontFamily::Gothic) {
                Ok(font) => {
                    self.font = font;
                    self.mincho = mincho_for(settings.game_font);
                    self.font_choice = Some(settings.game_font);
                }
                Err(e) => eprintln!("{e}"),
            }
        }
    }

    fn options(&mut self, language: Language) -> Vec<GameOption> {
        // Mods installed while the game runs show up too.
        if let Some(dir) = &self.mods_dir {
            self.mods = mods::list(dir);
        }
        let mut fields = self.options.fields(language, self.ini_midi());
        fields.push(self.translation_option(language));
        fields
    }

    fn set_option(&mut self, id: &str, value: &str) -> Result<(), String> {
        let before = self.midi_music();
        if id == TRANSLATION_OPTION {
            let wanted = (!value.is_empty()).then_some(value);
            if let Err(e) = self.use_translation(wanted) {
                self.load_translation();
                return Err(e);
            }
            self.options.translation = wanted.map(str::to_string);
        } else {
            self.options.set(id, value)?;
        }
        if self.midi_music() != before
            && self.playing(CHANNEL_MUSIC)
            && let Some((name, midi, once)) = self.music.clone()
        {
            self.play_music(&name, midi.as_deref(), once);
        }
        if let Some(dir) = &self.data_dir
            && let Err(e) = self.options.store(dir)
        {
            eprintln!("could not save the game options: {e}");
        }
        Ok(())
    }

    fn silence(&mut self) {
        self.stop_all();
    }

    fn set_auto(&mut self, auto: bool) {
        self.auto = auto;
    }

    /// The title picture with every light on (`TITL2`; `TITL0` and
    /// `TITL1` are the same stage darker).
    fn cover(&mut self) -> Option<Arc<Sprite>> {
        self.game.engine.assets().picture("TITL2", &["crgb"])
    }

    fn set_overlay(&mut self, on: bool) {
        self.overlay = on;
    }

    fn draw_overlay(&mut self, surface: &mut Surface) {
        if !self.overlay || self.movie.is_some() {
            return;
        }
        if self.history.is_some() {
            self.draw_history(surface);
        } else {
            self.draw_text(surface);
        }
    }

    /// The gallery (see [`extras`]): the wallpapers, each one picture,
    /// then the event pictures with their variants.
    fn gallery(&mut self) -> Vec<GalleryEntry> {
        self.wallpapers();
        let (wallpapers, seen) = (&self.wallpapers, &self.game.engine.pictures);
        let wallpapers = (wallpapers.iter().flatten()).map(|w| GalleryEntry {
            variants: vec![w.open(seen)],
        });
        let events = extras::EVENTS.iter().map(|shots| GalleryEntry {
            variants: shots.iter().map(|s| seen.seen(s.key())).collect(),
        });
        wallpapers.chain(events).collect()
    }

    fn gallery_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let count = self.wallpapers().len();
        if let Some(wallpaper) = self.wallpapers().get(index).cloned() {
            return wallpaper.thumbnail(self.game.engine.assets());
        }
        let shots = extras::EVENTS.get(index - count)?;
        let seen = &self.game.engine.pictures;
        let shot = (shots.iter())
            .find(|s| seen.seen(s.key()))
            .unwrap_or(&shots[0]);
        shot.thumbnail(self.game.engine.assets())
    }

    /// VNRevival's scene replay ([`extras::SCENES`]): a scene opens once
    /// its event picture is in the gallery.
    fn scenes(&mut self) -> Vec<ReplayScene> {
        let seen = &self.game.engine.pictures;
        (extras::SCENES.iter())
            .map(|scene| ReplayScene {
                id: scene.script.to_string(),
                title: scene.title.to_string(),
                group: scene.group.to_string(),
                unlocked: scene.shots().iter().any(|s| seen.seen(s.key())),
            })
            .collect()
    }

    fn scene_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let shots = extras::SCENES.get(index)?.shots();
        let seen = &self.game.engine.pictures;
        let shot = (shots.iter())
            .find(|s| seen.seen(s.key()))
            .or(shots.first())?;
        shot.thumbnail(self.game.engine.assets())
    }

    fn gallery_picture(&mut self, index: usize, variant: usize) -> Option<Arc<Sprite>> {
        let count = self.wallpapers().len();
        if let Some(wallpaper) = self.wallpapers().get(index).cloned() {
            return (variant == 0)
                .then(|| wallpaper.picture(self.game.engine.assets()))
                .flatten();
        }
        let shot = *extras::EVENTS.get(index - count)?.get(variant)?;
        shot.picture(self.game.engine.assets())
    }

    /// The music room: the tracks of the table `sys 70` plays from that
    /// the game ships, by file name, heard as VNRevival keeps it (D19).
    fn tracks(&mut self) -> Vec<Track> {
        let room = self.music_room().to_vec();
        let heard = &self.game.engine.heard;
        room.iter()
            .map(|t| Track {
                title: t.name.to_string(),
                heard: i32::try_from(t.entry).is_ok_and(|n| heard.heard(n)),
            })
            .collect()
    }

    /// The recording, unless MIDI music is chosen and the track has a
    /// MIDI version (as `PlayBgm` picks).
    fn track(&mut self, index: usize) -> Option<Arc<vnr_core::Clip>> {
        let track = self.music_room().get(index)?.clone();
        if !track.recording || (track.midi.is_some() && self.midi_music()) {
            return None;
        }
        self.game.engine.assets().sound(track.name)
    }

    /// The MIDI version, when [`Session::track`] gives none.
    fn track_stream(&mut self, index: usize) -> Option<Box<dyn Stream>> {
        let file = self.music_room().get(index)?.midi.clone()?;
        self.midi_stream(&file, true)
    }

    fn freeze(&mut self, frozen: bool) {
        if let Some(mixer) = &self.mixer {
            mixer.set_paused(CHANNEL_MOVIE, frozen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vnr_core::Mixer;

    fn open() -> Option<Play> {
        let dir = std::env::var_os("PBOX_GAME_DIR")?;
        match Play::new(Path::new(&dir), "ぷれじゃ〜ボックス".into(), None, None) {
            Ok(play) => Some(play),
            Err(e) if e.to_string().contains("no Japanese font") => None,
            Err(e) => panic!("{e}"),
        }
    }

    /// Every scene of the extras replays on its own to its end, shows its
    /// event picture and goes back to the menu, the flags as they were
    /// (needs `PBOX_GAME_DIR`).
    #[test]
    fn every_scene_replays() {
        let Some(mut play) = open() else { return };
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let flags = |p: &Play| {
            (0..4096)
                .map(|i| p.game.engine.system.flag(i))
                .collect::<Vec<_>>()
        };
        let before = flags(&play);
        assert!(play.start(Start::Scene("start".into())).is_err());
        let mut n = 0;
        for (i, scene) in extras::SCENES.iter().enumerate() {
            play.game.engine.pictures = SeenPictures::default();
            assert!(!play.scenes()[i].unlocked, "{}", scene.script);
            play.start(Start::Scene(scene.script.into())).unwrap();
            assert!(play.game.engine.replay && !play.game.engine.saves_allowed());
            play.game.engine.skipping = true;
            let ended = |p: &Play| !p.game.engine.replay;
            n = play_until(&mut play, &mixer, &mut canvas, n, 60_000, (400, 280), ended);
            assert!(matches!(play.mode, Mode::Paused), "{}", scene.script);
            // Its own picture was shown, which opens it.
            assert!(play.scenes()[i].unlocked, "{}", scene.script);
            assert!(play.scene_thumbnail(i).is_some(), "{}", scene.script);
            assert_eq!(flags(&play), before, "{}", scene.script);
        }
        // A new game after a replay plays as usual.
        play.start(Start::NewGame).unwrap();
        assert!(!play.game.engine.replay && play.flags_before_replay.is_none());
    }

    /// The library card shows the lit title (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_cover_is_the_title() {
        let Some(mut play) = open() else { return };
        let cover = play.cover().expect("TITL2");
        assert_eq!((cover.width, cover.height), (WIDTH, HEIGHT));
    }

    /// The player's full-screen setting is the script's variable 0x15
    /// (needs `PBOX_GAME_DIR`).
    #[test]
    fn full_screen_follows_the_setting() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        for on in [true, false] {
            play.apply(&PlayerSettings {
                fullscreen: on,
                ..PlayerSettings::default()
            });
            assert_eq!(play.game.engine.full_screen, on);
        }
    }

    /// The original's history opens over a message with its bar, steps
    /// through the entries, puts a clicked one in the middle, drags with
    /// the program's pointers and closes (needs `PBOX_GAME_DIR`).
    #[test]
    fn history_uses_the_original_bar() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        play.game.engine.hour = Some(12);
        play.start(Start::OriginalTitle).unwrap();
        let ready = |p: &Play| {
            p.game.engine.history.len() >= 8 && matches!(&p.mode, Mode::Message(m) if m.at_end())
        };
        let mut number = play_until(&mut play, &mixer, &mut canvas, 0, 20_000, (400, 300), ready);
        let len = play.game.engine.history.len();
        assert!(play.open_history());
        assert!(play.own_screen());
        assert!(!play.can_save(), "no saving over the history");
        let mut frame = |play: &mut Play, canvas: &mut Canvas, input: &[InputEvent]| {
            number += 1;
            play.update(&mut Frame {
                number,
                input,
                canvas,
                mixer: &mixer,
            });
        };
        let view = |play: &Play| play.history.as_ref().expect("history open").view.clone();
        frame(&mut play, &mut canvas, &[]);
        shoot(&canvas, "history");
        assert_eq!(view(&play).current, len - 1);
        // Text is drawn left of the bar.
        let text = (canvas.rgba().chunks_exact(4).enumerate())
            .filter(|(i, p)| i % WIDTH as usize > 0x54 && i % (WIDTH as usize) < 600 && p[0] > 150)
            .count();
        assert!(text > 100, "{text} bright pixels of text");

        // The middle of each button, from the bar's map.
        let centre = |play: &Play, button: BarButton| {
            let art = play.history_art.as_ref().unwrap().as_ref().unwrap();
            let points: Vec<(i32, i32)> = (0..HEIGHT as i32)
                .flat_map(|y| (0..WIDTH as i32).map(move |x| (x, y)))
                .filter(|&(x, y)| art.button(x, y) == Some(button))
                .collect();
            assert!(!points.is_empty(), "{button:?} not on the map");
            let n = points.len() as i32;
            let x = points.iter().map(|p| p.0).sum::<i32>() / n;
            let y = points.iter().map(|p| p.1).sum::<i32>() / n;
            (x, y)
        };
        for button in BarButton::ALL {
            let (x, y) = centre(&play, button);
            assert_eq!(play.history_button(x, y), Some(button), "at {x},{y}");
        }
        let (x, y) = centre(&play, BarButton::Back);
        frame(&mut play, &mut canvas, &[InputEvent::MouseMove { x, y }]);
        assert_eq!(view(&play).hover, Some(BarButton::Back));
        assert!(view(&play).dimmed);
        shoot(&canvas, "history-hover");
        frame(&mut play, &mut canvas, &[click_at(x, y)]);
        assert_eq!(view(&play).current, len - 2);
        frame(&mut play, &mut canvas, &[InputEvent::Wheel(1)]);
        assert_eq!(view(&play).current, len - 3);
        frame(&mut play, &mut canvas, &[InputEvent::KeyDown(Key::Down)]);
        assert_eq!(view(&play).current, len - 2);
        let (x, y) = centre(&play, BarButton::PageBack);
        frame(&mut play, &mut canvas, &[click_at(x, y)]);
        assert_eq!(view(&play).current, len - 2 - PAGE);

        // A click on another entry puts it in the middle.
        let current = view(&play).current;
        let placed = play.history_placed();
        let &(other, top) = placed.iter().find(|p| p.0 != current).unwrap();
        frame(&mut play, &mut canvas, &[click_at(200, top + 4)]);
        assert_eq!(view(&play).current, other);

        // Dragged down with the middle button, it moves forward with the
        // program's pointer.
        let before = view(&play).current;
        let drag = [
            InputEvent::MouseDown {
                button: MouseButton::Middle,
                x: 400,
                y: 300,
            },
            InputEvent::MouseMove { x: 400, y: 350 },
        ];
        frame(&mut play, &mut canvas, &drag);
        assert_eq!(view(&play).drag.expect("dragging").moved, Some(1));
        assert_eq!(view(&play).current, before + 1);
        let pointer = play.pointer().expect("a pointer of the program's");
        assert!(Arc::ptr_eq(
            &pointer,
            &play.pointers.as_ref().unwrap().forward
        ));
        shoot(&canvas, "history-drag");
        let release = [InputEvent::MouseUp {
            button: MouseButton::Middle,
            x: 400,
            y: 350,
        }];
        frame(&mut play, &mut canvas, &release);
        assert!(view(&play).drag.is_none());
        assert!(play.pointer().is_none());

        // The right button closes it, and the message still waits.
        frame(
            &mut play,
            &mut canvas,
            &[InputEvent::MouseDown {
                button: MouseButton::Right,
                x: 400,
                y: 300,
            }],
        );
        assert!(play.history.is_none());
        assert!(!play.own_screen());
        assert!(matches!(&play.mode, Mode::Message(m) if m.at_end()));
    }

    fn click_at(x: i32, y: i32) -> InputEvent {
        InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        }
    }

    fn shoot(canvas: &Canvas, name: &str) {
        if let Some(out) = std::env::var_os("VNR_SHOT_DIR") {
            canvas
                .save_png(&Path::new(&out).join(format!("pbox-{name}.png")))
                .unwrap();
        }
    }

    /// Plays frames from `first`, clicking `click` every 20th, until
    /// `done` holds; panics after `limit` frames. The typing game's words
    /// type themselves (auto mode), unclicked, their voices and sounds
    /// ended (the test's mixer never ends them).
    fn play_until(
        play: &mut Play,
        mixer: &Mixer,
        canvas: &mut Canvas,
        first: u64,
        limit: u64,
        click: (i32, i32),
        done: impl Fn(&Play) -> bool,
    ) -> u64 {
        let input = [click_at(click.0, click.1)];
        for number in first..first + limit {
            let typing = play.typing_round();
            let input: &[InputEvent] = if number % 20 == 19 && !typing {
                &input
            } else {
                &[]
            };
            let mut frame = Frame {
                number,
                input,
                canvas,
                mixer,
            };
            play.update(&mut frame);
            assert!(!matches!(play.mode, Mode::Ended(_)), "{:?}", play.mode);
            if done(play) {
                return number + 1;
            }
            if let Mode::Screen(s) = &mut play.mode
                && let Kinds::Word(w) = &mut s.kind
            {
                w.round.auto = true;
                play.stop(CHANNEL_VOICE);
                play.stop(CHANNEL_SOUND);
            }
        }
        panic!("not reached in {limit} frames: {:?}", play.mode);
    }

    fn lit(canvas: &Canvas) -> usize {
        let pixels = canvas.rgba().chunks_exact(4);
        pixels
            .filter(|p| p[0] > 100 || p[1] > 100 || p[2] > 100)
            .count()
    }

    /// The greeting shows its pictures and characters with the messages
    /// in the window, then the menu after it, whose second entry leads to
    /// the start menu (needs `PBOX_GAME_DIR`).
    #[test]
    fn plays_the_greeting() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        play.game.engine.hour = Some(12);
        play.start(Start::OriginalTitle).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        // A message with a character on screen, all shown.
        let shown = |p: &Play| {
            matches!(&p.mode, Mode::Message(m) if m.at_end()) && !p.shown.cast.is_empty()
        };
        let mut n = play_until(&mut play, &mixer, &mut canvas, 0, 3000, (400, 300), shown);
        shoot(&canvas, "greeting");
        assert!(lit(&canvas) > 20_000, "only {} lit pixels", lit(&canvas));
        // The greeting's window (style 2): `TP13` under the text.
        let window = canvas.pixel(400, 580);
        assert_eq!((window.r, window.g, window.b), (32, 3, 43));

        // The two entries over the screen (`TP11A`, `TP12A`).
        let menu = |p: &Play| matches!(p.mode, Mode::Screen(_));
        n = play_until(&mut play, &mixer, &mut canvas, n, 20_000, (0, 0), menu);
        shoot(&canvas, "greeting-menu");
        let Some(menu) = (match &play.mode {
            Mode::Screen(s) => s.menu(),
            _ => None,
        }) else {
            unreachable!()
        };
        assert!(!play.at_title());
        assert_eq!((menu.len(), menu.value(1)), (2, 2));
        let at = menu.centre(1).unwrap();
        assert_eq!(menu.at(at.0, at.1), Some(1));
        // The second entry: the start menu, its after-story entry shut.
        let start_menu = |p: &Play| {
            matches!(&p.mode, Mode::Screen(m) if m.is_start_menu())
                && p.transition.as_ref().is_none_or(|t| t.done(p.frame))
        };
        n = play_until(&mut play, &mixer, &mut canvas, n, 2000, at, start_menu);
        shoot(&canvas, "start-menu");
        assert!(play.at_title());
        let Some(menu) = (match &play.mode {
            Mode::Screen(s) => s.menu(),
            _ => None,
        }) else {
            unreachable!()
        };
        assert_eq!(menu.len(), 7);
        assert_eq!(menu.value(3), 5);
        let before = canvas.pixel(400, 200);
        // Under the pointer, the quiz fills the big screen.
        let quiz = menu.centre(1).unwrap();
        let mut frame = Frame {
            number: n,
            input: &[InputEvent::MouseMove {
                x: quiz.0,
                y: quiz.1,
            }],
            canvas: &mut canvas,
            mixer: &mixer,
        };
        play.update(&mut frame);
        shoot(&canvas, "start-menu-quiz");
        assert!(
            matches!(&play.mode, Mode::Screen(m) if m.menu().is_some_and(|m| m.hover == Some(1)))
        );
        assert_ne!(canvas.pixel(400, 200), before);
        for sound in [
            screens::SOUND_MOVE,
            screens::SOUND_PICK,
            screens::SOUND_QUIT,
        ] {
            assert!(play.game.engine.assets().sound(sound).is_some(), "{sound}");
        }
        assert!(
            play.game.engine.missing().is_empty(),
            "{:?}",
            play.game.engine.missing()
        );
    }

    /// Holding Ctrl skips the messages read in an earlier playthrough and
    /// stops at the first new one (needs `PBOX_GAME_DIR`).
    #[test]
    fn skipping_stops_at_new_text() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        let data = std::env::temp_dir().join(format!("vnr-pbox-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        // No import of the original's records: only this test's reading.
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("read.json"), "{}").unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let messages = |p: &Play| p.game.engine.history.len();
        let waiting = |p: &Play| matches!(&p.mode, Mode::Message(m) if m.at_end());

        // First playthrough: read four messages by clicking.
        play.set_data_dir(Some(data.clone()));
        play.game.engine.hour = Some(12);
        play.start(Start::OriginalTitle).unwrap();
        let read = |p: &Play| p.game.engine.history.len() >= 4 && waiting(p);
        play_until(&mut play, &mixer, &mut canvas, 0, 5000, (400, 300), read);
        let seen = messages(&play);
        drop(play);

        // Second: Ctrl held from the start, no clicks.
        let mut play = open().unwrap();
        play.set_data_dir(Some(data.clone()));
        play.game.engine.hour = Some(12);
        play.start(Start::OriginalTitle).unwrap();
        let ctrl = [InputEvent::KeyDown(Key::Control)];
        for number in 0..1500 {
            let input: &[InputEvent] = if number == 0 { &ctrl } else { &[] };
            let mut frame = Frame {
                number,
                input,
                canvas: &mut canvas,
                mixer: &mixer,
            };
            play.update(&mut frame);
        }
        assert_eq!(messages(&play), seen + 1, "{:?}", play.mode);
        assert!(
            waiting(&play) && !play.game.engine.skipping,
            "{:?}",
            play.mode
        );
        drop(play);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A new save folder starts from the original's `SAVE` folder, which
    /// stays as it was, and the flags are written back when the PC menu
    /// opens (`sys 96`) (needs `PBOX_GAME_DIR`).
    #[test]
    fn imports_the_original_state() {
        use overflow_adv2::save::{self, Flags};
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let root = Path::new(&dir);
        let original = Original::new(root);
        let Some(flags_file) = original.flags() else {
            eprintln!("no SAVE/SAVEFL99.SAV, skipping");
            return;
        };
        let Ok(mut play) = Play::new(root, String::new(), Some("pchat"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        let read = |path: &Path| std::fs::read(path).unwrap();
        let before = read(&flags_file);
        let data = std::env::temp_dir().join(format!("vnr-pbox-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        play.set_data_dir(Some(data.clone()));

        let flags = Flags::parse(&before).unwrap();
        let engine = &play.game.engine;
        for (slot, value) in flags.nonzero() {
            let expected = if slot == 0x24 { 0 } else { value as i32 };
            assert_eq!(engine.system.flag(slot), expected, "flag {slot:#x}");
        }
        assert_eq!(engine.system.flag(save::SCENE_BASE), 1);
        if let Some(file) = original.read() {
            let scripts = vnr_core::resolve_ci(root, "PACK/SCRIPT.DAT").unwrap();
            let names = global::script_names(&scripts).unwrap();
            let records = save::parse_read(&read(&file)).unwrap();
            for r in &records {
                let name = &names[&r.script];
                assert!(engine.read.is_read(name, r.string), "{name} {}", r.string);
            }
            eprintln!("{} read records imported", records.len());
        }
        if let Some(file) = original.switches() {
            for r in save::parse_switch(&read(&file)).unwrap() {
                assert!(engine.chosen.contains((r.script, r.string)));
            }
        }

        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let pc = |p: &Play| matches!(&p.mode, Mode::Screen(s) if matches!(s.kind, Kinds::Pc(_)));
        play_until(&mut play, &mixer, &mut canvas, 0, 3000, (0, 0), pc);
        let stored = Flags::parse(&read(&data.join("system.sav"))).unwrap();
        for (slot, value) in flags.nonzero() {
            let expected = if slot == 0x24 { 0 } else { value };
            assert_eq!(stored.get(slot), Some(expected), "flag {slot:#x}");
        }
        assert_eq!(read(&flags_file), before);
        drop(play);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The pop-ups that play once show a frame every `ms`, over the
    /// frames before when they keep no background, and stay on the last;
    /// those behind the script loop at `ms / 17`.
    #[test]
    fn popups_keep_the_engine_timing() {
        let popup = |kind| Popup { kind, x: 0, y: 0 };
        // osboot: 54 ms (3 frames at 60 per second), cut by a click.
        assert_eq!(popup_ticks(&popup(0)), 3);
        assert!(matches!(
            popup(0).info().play,
            PopupPlay::Once {
                cut: true,
                restore: false
            }
        ));
        // ok: 200 ms; vs: 68 ms → 4 turns of 17 ms.
        assert_eq!(popup_ticks(&popup(6)), 12);
        assert_eq!(popup_ticks(&popup(19)), 4);
        assert!(popup_moves(&popup(6), 5, 60) && !popup_moves(&popup(6), 5, 61));
        assert!(popup_moves(&popup(19), 5, 10_000));

        // One opaque pixel of `shade`, left for even shades, right for odd.
        let frame = |shade: u8| {
            let mut rgba = vec![0; 8];
            let at = usize::from(shade % 2) * 4;
            rgba[at..at + 4].copy_from_slice(&[shade, shade, shade, 255]);
            Sprite::from_rgba(2, 1, rgba)
        };
        let frames = [frame(10), frame(21)];
        let mut canvas = Canvas::new(2, 1);
        // Without the background kept, the second frame goes over the first.
        draw_popup(&mut canvas, &popup(0), &frames, 3);
        assert_eq!(canvas.pixel(0, 0), Color::rgb(10, 10, 10));
        assert_eq!(canvas.pixel(1, 0), Color::rgb(21, 21, 21));
        // Done: the last frame alone.
        let mut canvas = Canvas::new(2, 1);
        draw_popup(&mut canvas, &popup(0), &frames, 100);
        assert_eq!(canvas.pixel(0, 0), Color::rgb(0, 0, 0));
    }

    /// The match screen's "VS" turns behind the script, which goes on
    /// (needs `PBOX_GAME_DIR`).
    #[test]
    fn popups_play_behind_the_script() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("pc1_ai"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let up = |p: &Play| p.shown.scene.popups.iter().any(|p| p.name() == "vs");
        let n = play_until(&mut play, &mixer, &mut canvas, 0, 5000, (400, 300), up);
        assert!(!matches!(play.mode, Mode::Popup { .. }), "{:?}", play.mode);
        // The pop-up's 180 × 180 at (310, 210).
        let shot = |play: &Play| {
            (210..390)
                .flat_map(|y| (310..490).map(move |x| (x, y)))
                .map(|(x, y)| play.canvas.pixel(x, y))
                .collect::<Vec<_>>()
        };
        let before = shot(&play);
        let mut frame = Frame {
            number: n + 8,
            input: &[],
            canvas: &mut canvas,
            mixer: &mixer,
        };
        play.update(&mut frame);
        shoot(&play.canvas, "popup-vs");
        assert_ne!(shot(&play), before, "the pop-up did not move");
    }

    /// The PC episodes' narration cards (script function 85): a label
    /// centred across the screen on white, in ＭＳ Ｐ明朝 with the game's
    /// own fonts (needs `PBOX_GAME_DIR`).
    #[test]
    fn narration_cards_are_centred() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("pc1_epi"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.apply(&PlayerSettings {
            game_font: FontChoice::Original,
            ..PlayerSettings::default()
        });
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let card = |p: &Play| {
            p.transition.is_none()
                && (p.shown.scene.labels.iter()).any(|l| l.text == "終業式の日。")
        };
        play_until(&mut play, &mixer, &mut canvas, 0, 3000, (0, 0), card);
        shoot(&play.canvas, "narration-card");
        // Its row 1 (rows at y = 249, 283, 317), 24 pixels high.
        let ink: Vec<u32> = (283..307)
            .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
            .filter(|&(x, y)| play.canvas.pixel(x, y).r < 128)
            .map(|(x, _)| x)
            .collect();
        let (left, right) = (ink.iter().min().unwrap(), ink.iter().max().unwrap());
        assert!(
            (left + right).abs_diff(WIDTH) < 16,
            "ink from {left} to {right}"
        );
        assert_eq!(play.canvas.pixel(20, 20).r, 255, "not on white");
    }

    /// The oden-stall scene runs its own animation: patches change while
    /// the script waits for a click (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_oden_stall_moves() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("afterpm1"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        // Past the first message, once the man at the counter was set
        // going (`sys 79 2 1`).
        let going = |p: &Play| {
            p.transition.is_none()
                && matches!(p.mode, Mode::Message(_))
                && p.shown.scene.sanm.as_ref().is_some_and(|s| s.writes[1] > 0)
        };
        // The switches first: the click takes their end (`basel07`).
        let n = play_until(&mut play, &mixer, &mut canvas, 0, 5000, (398, 418), going);
        assert!(play.shown.sanm.is_some(), "no scene buffer");
        let before = play.canvas.rgba().to_vec();
        let mut changes = 0;
        for number in n..n + 60 {
            let mut frame = Frame {
                number,
                input: &[],
                canvas: &mut canvas,
                mixer: &mixer,
            };
            let last = play.canvas.rgba().to_vec();
            play.update(&mut frame);
            changes += usize::from(play.canvas.rgba() != last.as_slice());
        }
        shoot(&play.canvas, "oden-stall");
        assert!(matches!(play.mode, Mode::Message(_)), "{:?}", play.mode);
        assert_ne!(play.canvas.rgba(), before.as_slice());
        // The steam steps every 6 ticks.
        assert!(changes >= 8, "only {changes} changes in 60 frames");
        // A panel's picture, switched on by the script.
        let panel = |p: &Play| {
            (p.shown.scene.sanm.as_ref())
                .is_some_and(|s| s.tracks.iter().any(|&(t, v)| t >= 0x14 && v != 0))
        };
        play_until(
            &mut play,
            &mixer,
            &mut canvas,
            n + 60,
            5000,
            (400, 300),
            panel,
        );
        shoot(&play.canvas, "oden-stall-panel");
    }

    /// The side story starts from its title (start and back, with no
    /// save) through transitions, with music playing (needs
    /// `PBOX_GAME_DIR`).
    #[test]
    fn plays_the_side_story() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let title = "ぷれじゃ〜ボックス".to_string();
        let mut play = match Play::new(Path::new(&dir), title, Some("gaiden"), None) {
            Ok(play) => play,
            Err(e) if e.to_string().contains("no Japanese font") => return,
            Err(e) => panic!("{e}"),
        };
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let title = |p: &Play| {
            matches!(&p.mode, Mode::Screen(s) if s.menu().is_some())
                && p.transition.as_ref().is_none_or(|t| t.done(p.frame))
        };
        let mut n = play_until(&mut play, &mixer, &mut canvas, 0, 3000, (0, 0), title);
        shoot(&canvas, "side-story-title");
        let Some(menu) = (match &play.mode {
            Mode::Screen(s) => s.menu(),
            _ => None,
        }) else {
            unreachable!()
        };
        assert_eq!((menu.len(), menu.value(1)), (2, 3));
        // `PGT01` at (189, 357), 423 × 55.
        let start = menu.centre(0).unwrap();
        assert_eq!(start, (189 + 211, 357 + 27));
        let fading = |p: &Play| {
            !matches!(p.mode, Mode::Screen(_))
                && p.transition.as_ref().is_some_and(|t| !t.done(p.frame))
        };
        n = play_until(&mut play, &mixer, &mut canvas, n, 3000, start, fading);
        let message = |p: &Play| matches!(&p.mode, Mode::Message(m) if m.at_end());
        play_until(&mut play, &mixer, &mut canvas, n, 3000, (0, 0), message);
        shoot(&canvas, "side-story");
        let Mode::Message(m) = &play.mode else {
            unreachable!()
        };
        assert_eq!(m.speaker.as_deref(), Some("【奨】"));
        // The bar's first button hides the window (`BOT.MSK` 0xfd).
        let hide = [click_at(759, 553)];
        let mut frame = Frame {
            number: n + 5000,
            input: &hide,
            canvas: &mut canvas,
            mixer: &mixer,
        };
        play.update(&mut frame);
        assert!(play.hidden && matches!(play.mode, Mode::Message(_)));
        assert!(mixer.is_playing(CHANNEL_MUSIC));
        assert!(lit(&canvas) > 20_000, "only {} lit pixels", lit(&canvas));
    }

    /// Plays one frame with `input`.
    fn feed(
        play: &mut Play,
        mixer: &Mixer,
        canvas: &mut Canvas,
        number: u64,
        input: &[InputEvent],
    ) {
        let mut frame = Frame {
            number,
            input,
            canvas,
            mixer,
        };
        play.update(&mut frame);
    }

    /// The staff room: Right turns the first category's page after the
    /// arrow lit for a while, `STAFSY` opens it, and the room comes back
    /// on that page (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_staff_room_turns_pages() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("staff"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let room = |p: &Play| {
            matches!(&p.mode, Mode::Screen(s) if matches!(s.kind, Kinds::Staff(_)))
                && p.transition.as_ref().is_none_or(|t| t.done(p.frame))
        };
        let mut n = play_until(&mut play, &mixer, &mut canvas, 0, 3000, (0, 0), room);
        shoot(&canvas, "staff-room");
        let page = |c: &Canvas| (c.pixel(460, 200), c.pixel(460, 300), c.pixel(400, 120));
        let first = page(&canvas);
        // The script's 100: category 1 lit (`STAF1M`'s mark).
        assert_ne!(
            canvas.pixel(80, 113),
            screens_room_pixel(&mut play, 80, 113)
        );
        feed(
            &mut play,
            &mixer,
            &mut canvas,
            n,
            &[InputEvent::KeyDown(Key::Right)],
        );
        let staff = |p: &Play| match &p.mode {
            Mode::Screen(s) => match &s.kind {
                Kinds::Staff(staff) => Some((staff.pages, s.busy())),
                _ => None,
            },
            _ => None,
        };
        assert_eq!(staff(&play).map(|(p, busy)| (p[1], busy)), Some((1, true)));
        for number in n + 1..n + 30 {
            feed(&mut play, &mixer, &mut canvas, number, &[]);
        }
        n += 30;
        assert_eq!(staff(&play).map(|(_, busy)| busy), Some(false));
        shoot(&canvas, "staff-room-page");
        let turned = page(&canvas);
        assert_ne!(turned, first);
        // `STAFSY` opens the page: 101.
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(724, 342)]);
        assert!(!matches!(play.mode, Mode::Screen(_)), "{:?}", play.mode);
        assert_eq!(play.staff_pages[1], 1);
        play_until(
            &mut play,
            &mixer,
            &mut canvas,
            n + 1,
            3000,
            (400, 300),
            room,
        );
        assert_eq!(staff(&play).map(|(p, _)| p[1]), Some(1));
        assert_eq!(page(&canvas), turned);
    }

    /// The typing game's menus: the title blinks until a click, the menu
    /// fades in with the pointer on its first entry, `TUTORIAL` leads to
    /// the lessons' board, whose eleven entries answer the script (needs
    /// `PBOX_GAME_DIR`).
    #[test]
    fn the_typing_menus_pick() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("pchat"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let pc = |p: &Play| match &p.mode {
            Mode::Screen(s) => match &s.kind {
                Kinds::Pc(m) => Some(m.clone()),
                _ => None,
            },
            _ => None,
        };
        let settled = |p: &Play| p.transition.as_ref().is_none_or(|t| t.done(p.frame));
        let title = |p: &Play| pc(p).is_some_and(|m| m.at_title()) && settled(p);
        let mut n = play_until(&mut play, &mixer, &mut canvas, 0, 3000, (0, 0), title);
        let dark = canvas.rgba().to_vec();
        // The line comes after 500 ms and goes 500 ms later.
        for number in n..n + 40 {
            feed(&mut play, &mixer, &mut canvas, number, &[]);
        }
        n += 40;
        assert_ne!(canvas.rgba(), &dark[..]);
        shoot(&canvas, "typing-title");
        for number in n..n + 30 {
            feed(&mut play, &mixer, &mut canvas, number, &[]);
        }
        n += 30;
        assert_eq!(canvas.rgba(), &dark[..]);
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(400, 300)]);
        n += 1;
        let menu = |p: &Play| pc(p).is_some_and(|m| !m.at_title()) && settled(p);
        n = play_until(&mut play, &mixer, &mut canvas, n, 300, (-1, -1), menu);
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        let m = pc(&play).unwrap();
        assert_eq!((m.len(), m.hover), (4, Some(0)));
        shoot(&canvas, "typing-menu");
        // Entry 2, the tutorial: messages, then the lessons' board.
        let (x, y) = m.centre(1).unwrap();
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(x, y)]);
        n += 1;
        assert!(pc(&play).is_none(), "{:?}", play.mode);
        let board = |p: &Play| pc(p).is_some_and(|m| m.len() == 11) && settled(p);
        n = play_until(&mut play, &mixer, &mut canvas, n, 5000, (20, 300), board);
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        shoot(&canvas, "typing-lessons");
        let m = pc(&play).unwrap();
        assert_eq!(m.hover, Some(0));
        let (x, y) = m.centre(4).unwrap();
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(x, y)]);
        assert!(pc(&play).is_none(), "{:?}", play.mode);
        assert_eq!(play.game.vm.variable(&mut play.game.engine, 12391), 5);
    }

    /// The typing menu's third entry: the options take clicks and the
    /// keys, EXIT stores them and the menu comes back (needs
    /// `PBOX_GAME_DIR`).
    #[test]
    fn the_typing_options_keep_their_choice() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("pchat"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        // From the screens' first values, whatever this INI holds.
        play.game.engine.options = Default::default();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let pc = |p: &Play| match &p.mode {
            Mode::Screen(s) => match &s.kind {
                Kinds::Pc(m) => Some(m.clone()),
                _ => None,
            },
            _ => None,
        };
        let options = |p: &Play| match &p.mode {
            Mode::Screen(s) => match &s.kind {
                Kinds::Typing(TypingScreen::Options(o)) if !s.busy() => Some((o.values, o.hover)),
                _ => None,
            },
            _ => None,
        };
        let settled = |p: &Play| p.transition.as_ref().is_none_or(|t| t.done(p.frame));
        let title = |p: &Play| pc(p).is_some_and(|m| m.at_title()) && settled(p);
        let mut n = play_until(&mut play, &mixer, &mut canvas, 0, 3000, (0, 0), title);
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(400, 300)]);
        n += 1;
        let menu = |p: &Play| pc(p).is_some_and(|m| !m.at_title()) && settled(p);
        n = play_until(&mut play, &mixer, &mut canvas, n, 300, (-1, -1), menu);
        let (x, y) = pc(&play).unwrap().centre(2).unwrap();
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(x, y)]);
        n += 1;
        let up = |p: &Play| options(p).is_some() && settled(p);
        n = play_until(&mut play, &mixer, &mut canvas, n, 300, (-1, -1), up);
        assert_eq!(options(&play).map(|o| o.0), Some([0; 4]));
        // かな, MANIA, then the continues by the keys: Down to row 3 and
        // Left round to FREE (the frames between click off the screen).
        let inputs = [
            click_at(514, 154),
            click_at(680, 260),
            InputEvent::KeyDown(Key::Down),
            InputEvent::KeyDown(Key::Left),
        ];
        for input in inputs {
            feed(&mut play, &mixer, &mut canvas, n, &[input]);
            n = play_until(&mut play, &mixer, &mut canvas, n + 1, 100, (-1, -1), up);
        }
        assert_eq!(options(&play).map(|o| o.0), Some([0, 1, 4, 4]));
        shoot(&canvas, "typing-options");
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(400, 460)]);
        n += 1;
        assert_eq!(play.game.engine.options.typing, [1, 4, 10]);
        play_until(&mut play, &mixer, &mut canvas, n, 300, (-1, -1), menu);
    }

    #[test]
    fn the_quiz_menus_pick() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("quizp"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        // From the screens' first values, whatever this INI holds.
        play.game.engine.options = Default::default();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let quiz = |p: &Play| match &p.mode {
            Mode::Screen(s) if !s.busy() => match &s.kind {
                Kinds::Quiz(m) => Some(m.clone()),
                _ => None,
            },
            _ => None,
        };
        let settled = |p: &Play| p.transition.as_ref().is_none_or(|t| t.done(p.frame));
        let on = |screen: &'static str| {
            move |p: &Play| quiz(p).is_some_and(|m| format!("{m:?}").contains(screen)) && settled(p)
        };
        // The title, the pointer on its first entry.
        let mut n = play_until(
            &mut play,
            &mixer,
            &mut canvas,
            0,
            3000,
            (-1, -1),
            on("title"),
        );
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        shoot(&canvas, "quiz-title");
        let title = quiz(&play).unwrap();
        assert!(format!("{title:?}").contains("hover: 1"), "{title:?}");
        // Options: new type, PONPON on, then EXIT.
        let options = |p: &Play| play_options(p);
        let (x, y) = title_centre(&play, 1);
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(x, y)]);
        n += 1;
        n = play_until(
            &mut play,
            &mixer,
            &mut canvas,
            n,
            300,
            (-1, -1),
            on("options"),
        );
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        shoot(&canvas, "quiz-options");
        for input in [click_at(644, 218), click_at(324, 498)] {
            feed(&mut play, &mixer, &mut canvas, n, &[input]);
            n += 1;
        }
        assert_eq!(options(&play), Some([0, 2, 0, 0]));
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(402, 558)]);
        n += 1;
        let engine = play.game.engine.options;
        assert_eq!((engine.quiz_level, engine.quiz_ponpon), (2, 1));
        // Back at the title; start: the questions, the greeting, the
        // opponents.
        n = play_until(
            &mut play,
            &mixer,
            &mut canvas,
            n,
            300,
            (-1, -1),
            on("title"),
        );
        let (x, y) = title_centre(&play, 0);
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(x, y)]);
        n += 1;
        n = play_until(
            &mut play,
            &mixer,
            &mut canvas,
            n,
            20000,
            (600, 100),
            on("opponents"),
        );
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        shoot(&canvas, "quiz-opponents");
        // Down from the first goes to the second, which shows its look.
        let before = canvas.rgba().to_vec();
        feed(
            &mut play,
            &mixer,
            &mut canvas,
            n,
            &[InputEvent::KeyDown(Key::Down)],
        );
        n += 1;
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        assert_ne!(canvas.rgba(), &before[..]);
        let quiz_now = quiz(&play).unwrap();
        assert!(format!("{quiz_now:?}").contains("hover: 2"), "{quiz_now:?}");
        // The continue question, over the screen as it is.
        let old = canvas.clone();
        let screen = Screen::QuizContinue { fade: 0 };
        play.mode = play.wait_for(
            Request::Screen {
                screen,
                variables: Vec::new(),
            },
            old,
        );
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        shoot(&canvas, "quiz-continue");
        // Ten seconds later it says no.
        for number in n..n + 11 * u64::from(vnr_core::FPS) {
            feed(&mut play, &mixer, &mut canvas, number, &[]);
            if !matches!(play.mode, Mode::Screen(_)) {
                break;
            }
        }
        assert!(!matches!(play.mode, Mode::Screen(_)), "{:?}", play.mode);
    }

    /// A typing match from `pc1_ai`: the VS slides in over the scene and
    /// stays in it (`sys 95`), the gauges come on screen after the rounds
    /// and go with the next scene; the continue question counts, YES
    /// answers 1 and the screen comes back (needs `PBOX_GAME_DIR`; shots
    /// `typing-versus-sliding`, `typing-versus`, `typing-gauges`,
    /// `typing-continue`).
    #[test]
    fn a_typing_match_shows_its_versus_and_gauges() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("pc1_ai"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        // The words come from pbox.obj, which a start at pc1_ai skips.
        for category in 0..0x22 {
            play.game.engine.typing.words.push(crate::game::Word {
                category,
                text: "<字:じ>".into(),
                translated: false,
                voice: String::new(),
                used: false,
            });
        }
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let versus = |p: &Play| {
            matches!(&p.mode, Mode::Screen(s)
                if matches!(&s.kind, Kinds::Typing(TypingScreen::Versus(_))))
        };
        let mut n = play_until(&mut play, &mixer, &mut canvas, 0, 20000, (600, 100), versus);
        // Halfway through the slide, input changes nothing.
        let start = n;
        for _ in 0..45 {
            feed(&mut play, &mixer, &mut canvas, n, &[click_at(400, 300)]);
            n += 1;
        }
        assert!(versus(&play));
        shoot(&canvas, "typing-versus-sliding");
        while versus(&play) {
            feed(&mut play, &mixer, &mut canvas, n, &[]);
            n += 1;
            assert!(n < start + 600, "the VS does not end");
        }
        // 25 steps of 60 ms and three seconds: 270 frames.
        let frames = n - start;
        assert!((260..300).contains(&frames), "{frames}");
        n = play_until(&mut play, &mixer, &mut canvas, n, 600, (-1, -1), |p| {
            p.shown.scene.versus.is_some()
        });
        shoot(&canvas, "typing-versus");
        n = play_until(&mut play, &mixer, &mut canvas, n, 40000, (600, 100), |p| {
            p.shown.gauges.iter().any(|(_, piece)| piece.is_some())
        });
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        shoot(&canvas, "typing-gauges");
        // The word typed: the opponent's gauge goes down.
        let gauges = play.game.engine.scene().gauges.clone();
        assert!(
            gauges.iter().all(|&(x, _)| x == typing::GAUGE_RIGHT_X),
            "{gauges:?}"
        );
        // The next scene shown drops them.
        n = play_until(&mut play, &mixer, &mut canvas, n, 40000, (600, 100), |p| {
            p.shown.gauges.is_empty() && p.transition.as_ref().is_none_or(|t| t.done(p.frame))
        });
        // The continue question over the screen as it is.
        let before = canvas.clone();
        play.mode = play.wait_for(
            Request::Screen {
                screen: Screen::TypingContinue { value: 3 },
                variables: Vec::new(),
            },
            before.clone(),
        );
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        assert_ne!(canvas.rgba(), before.rgba());
        let Mode::Screen(s) = &play.mode else {
            panic!("{:?}", play.mode)
        };
        let (x, y) = s.onward().unwrap();
        feed(
            &mut play,
            &mixer,
            &mut canvas,
            n,
            &[InputEvent::MouseMove { x, y }],
        );
        n += 1;
        shoot(&canvas, "typing-continue");
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(x, y)]);
        assert!(!matches!(play.mode, Mode::Screen(_)), "{:?}", play.mode);
    }

    /// A typing match ends with its score sheet over the screen halved;
    /// the total joins the scores, and a click turns the screen black
    /// before the script goes on (needs `PBOX_GAME_DIR`).
    #[test]
    fn a_typing_match_ends_with_its_score_sheet() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("pc1_ai"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        for category in 0..0x22 {
            play.game.engine.typing.words.push(crate::game::Word {
                category,
                text: "<字:じ>".into(),
                translated: false,
                voice: String::new(),
                used: false,
            });
        }
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let sheet =
            |p: &Play| matches!(&p.mode, Mode::Screen(s) if matches!(s.kind, Kinds::Score(_)));
        let mut n = play_until(
            &mut play,
            &mixer,
            &mut canvas,
            0,
            200_000,
            (600, 100),
            sheet,
        );
        let Mode::Screen(s) = &play.mode else {
            unreachable!()
        };
        let Kinds::Score(score) = &s.kind else {
            unreachable!()
        };
        let lines = &score.sheet.lines;
        assert!(lines[0].text.contains("ＶＳ"), "{lines:?}");
        let total = lines.last().unwrap().text.clone();
        let scores = &play.game.engine.typing.scores;
        assert_eq!(total, format!("スコア：{}", scores[0]), "{scores:?}");
        // It comes in with a cross-fade.
        assert!(play.transition.is_some());
        while play
            .transition
            .as_ref()
            .is_some_and(|t| !t.done(play.frame))
        {
            feed(&mut play, &mixer, &mut canvas, n, &[]);
            n += 1;
        }
        feed(&mut play, &mixer, &mut canvas, n, &[]);
        n += 1;
        shoot(&canvas, "typing-round-score");
        assert!(sheet(&play));
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(400, 300)]);
        n += 1;
        let end = n + 600;
        while sheet(&play) {
            feed(&mut play, &mixer, &mut canvas, n, &[]);
            n += 1;
            assert!(n < end, "the sheet does not end");
        }
        assert_eq!(lit(&canvas), 0);
    }

    /// A key by its place (USB HID usage), without Shift.
    fn key_at(code: u16) -> InputEvent {
        InputEvent::KeyPosition { code, shift: false }
    }

    /// The word of the typing game on screen.
    fn word_on(p: &Play) -> Option<&WordScreen> {
        match &p.mode {
            Mode::Screen(s) => match &s.kind {
                Kinds::Word(w) => Some(w),
                _ => None,
            },
            _ => None,
        }
    }

    /// Plays frames with the voices and sounds ended until `done`.
    fn play_quietly(
        play: &mut Play,
        mixer: &Mixer,
        canvas: &mut Canvas,
        n: &mut u64,
        done: impl Fn(&Play) -> bool,
    ) {
        let end = *n + 2000;
        while !done(play) {
            play.stop(CHANNEL_VOICE);
            play.stop(CHANNEL_SOUND);
            feed(play, mixer, canvas, *n, &[]);
            *n += 1;
            assert!(*n < end, "{:?}", play.mode);
        }
    }

    /// A word of a typing match is typed by the keys' places: the
    /// interface's shortcuts wait, a wrong key is a miss, the word's keys
    /// type it and the round is kept for the score sheets; the next word
    /// is given up by Escape (needs `PBOX_GAME_DIR`).
    #[test]
    fn a_typing_word_is_typed_by_its_keys() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("pc1_ai"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        for category in 0..0x22 {
            play.game.engine.typing.words.push(crate::game::Word {
                category,
                text: "<字:じ>".into(),
                translated: false,
                voice: String::new(),
                used: false,
            });
        }
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let mut n = play_until(&mut play, &mixer, &mut canvas, 0, 40000, (600, 100), |p| {
            word_on(p).is_some()
        });
        assert!(play.own_screen());
        let typing = |p: &Play| word_on(p).is_some_and(|w| w.round.typing());
        play_quietly(&mut play, &mixer, &mut canvas, &mut n, typing);
        let before = play.game.engine.typing.records.len();
        // Q is no key of じ: a miss, and `SE044`.
        feed(&mut play, &mixer, &mut canvas, n, &[key_at(0x14)]);
        n += 1;
        assert_eq!(word_on(&play).unwrap().round.misses, 1);
        play_quietly(&mut play, &mixer, &mut canvas, &mut n, typing);
        // J: the guide's first key turns red.
        feed(&mut play, &mixer, &mut canvas, n, &[key_at(0x0d)]);
        n += 1;
        assert_eq!(word_on(&play).unwrap().round.matcher.right, 1);
        shoot(&canvas, "typing-word");
        // I: the word is typed.
        feed(&mut play, &mixer, &mut canvas, n, &[key_at(0x0c)]);
        n += 1;
        assert!(word_on(&play).is_none(), "{:?}", play.mode);
        let records = &play.game.engine.typing.records;
        assert_eq!(records.len(), before + 1);
        let record = records.last().unwrap();
        assert_eq!(
            (record.answer, record.misses, record.right),
            (typing_round::TYPED, 1, 2)
        );
        assert_eq!(record.key_misses[usize::from(b'Q')], 1);
        // The next word: Escape gives it up at once.
        n = play_until(&mut play, &mixer, &mut canvas, n, 40000, (600, 100), |p| {
            word_on(p).is_some()
        });
        play_quietly(&mut play, &mixer, &mut canvas, &mut n, typing);
        feed(&mut play, &mixer, &mut canvas, n, &[key_at(0x29)]);
        assert!(word_on(&play).is_none(), "{:?}", play.mode);
        let record = play.game.engine.typing.records.last().unwrap();
        assert_eq!(record.answer, typing_round::GAVE_UP);
    }

    /// A word of opponent 0x21 lost: the gag plays on a black screen,
    /// keys do nothing, and the answer comes after it (needs
    /// `PBOX_GAME_DIR`).
    #[test]
    fn a_lost_word_of_opponent_0x21_plays_the_gag() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("pc1_ai"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let mut n = play_until(&mut play, &mixer, &mut canvas, 0, 20000, (600, 100), |p| {
            matches!(p.mode, Mode::Message(_))
        });
        // EASY at a speed of 1: a step a millisecond, so a step a frame.
        let word = crate::game::TypingWord {
            text: "<字:じ>".into(),
            translated: false,
            voice: String::new(),
            kind: 0,
            category: crate::screens::typing_word::GAG_CATEGORY,
            speed: 1,
            gauges: (1, 1),
            lesson: 0,
            mode: 0,
            flipped: false,
            level: 1,
            voiced: false,
        };
        let request = Request::Screen {
            screen: Screen::TypingRound(word),
            variables: Vec::new(),
        };
        play.mode = play.wait_for(request, canvas.clone());
        let gag = |p: &Play| word_on(p).is_some_and(WordScreen::gag_on);
        play_quietly(&mut play, &mixer, &mut canvas, &mut n, gag);
        assert!(play.game.engine.typing.records.is_empty());
        let mut shot = false;
        let end = n + 300;
        while word_on(&play).is_some() {
            feed(&mut play, &mixer, &mut canvas, n, &[key_at(0x0d)]);
            n += 1;
            assert!(n < end, "the gag does not end");
            if !shot && gag(&play) && lit(&canvas) > 10_000 {
                shoot(&canvas, "typing-gag-session");
                shot = true;
            }
        }
        assert!(shot, "the gag was never seen");
        // The time ran out; the keys during the gag counted nothing.
        let record = play.game.engine.typing.records.last().unwrap();
        assert_eq!(
            (record.answer, record.steps_left, record.misses),
            (typing_round::LOST, 0, 0)
        );
    }

    /// A quiz match from `quizp`: each question comes with its text, the
    /// pointer lights an answer, keys 1–4 answer (right, then one wrong),
    /// and the match plays to its end, back to the quiz's menus (needs
    /// `PBOX_GAME_DIR`; shots `quiz-round`, `quiz-right`, `quiz-wrong`).
    #[test]
    fn a_quiz_match_plays_to_its_end() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("quizp"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let settled = |p: &Play| p.transition.as_ref().is_none_or(|t| t.done(p.frame));
        let on = |screen: &'static str| {
            move |p: &Play| {
                settled(p)
                    && matches!(&p.mode, Mode::Screen(s) if !s.busy()
                        && matches!(&s.kind, Kinds::Quiz(m) if format!("{m:?}").contains(screen)))
            }
        };
        let mut n = play_until(
            &mut play,
            &mixer,
            &mut canvas,
            0,
            3000,
            (-1, -1),
            on("title"),
        );
        let (x, y) = title_centre(&play, 0);
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(x, y)]);
        n += 1;
        n = play_until(
            &mut play,
            &mixer,
            &mut canvas,
            n,
            20000,
            (600, 100),
            on("opponents"),
        );
        let Mode::Screen(s) = &play.mode else {
            unreachable!()
        };
        let (x, y) = s.onward().unwrap();
        feed(&mut play, &mixer, &mut canvas, n, &[click_at(x, y)]);
        n += 1;
        let round = |p: &Play| match &p.mode {
            Mode::Screen(s) => match &s.kind {
                Kinds::Round(r) => Some((**r).clone()),
                _ => None,
            },
            _ => None,
        };
        let red = |c: &Canvas, (x, y, w, h): (i32, i32, i32, i32)| {
            let mut count = 0;
            for py in y..y + h {
                for px in x..x + w {
                    let p = c.pixel(px as u32, py as u32);
                    count += usize::from(p.r > 200 && p.g < 60 && p.b < 60);
                }
            }
            count
        };
        let mut asked = Vec::new();
        let mut shot = None;
        let mut wrong_done = false;
        let mut results = Vec::new();
        let end = n + 200_000;
        while n < end {
            let input = match round(&play) {
                // The opening voice: a click cuts its wait.
                Some(r) if !r.answered() && !r.asking() => {
                    if n % 20 == 19 {
                        vec![click_at(-1, -1)]
                    } else {
                        Vec::new()
                    }
                }
                Some(r) if !r.answered() => {
                    let number = r.round().number;
                    if !asked.contains(&number) {
                        asked.push(number);
                        // The pointer on the first answer lights it.
                        let (x, y) = r.pointer_at(1).unwrap();
                        feed(
                            &mut play,
                            &mixer,
                            &mut canvas,
                            n,
                            &[InputEvent::MouseMove { x, y }],
                        );
                        n += 1;
                        feed(&mut play, &mixer, &mut canvas, n, &[]);
                        n += 1;
                        if asked.len() == 1 {
                            shoot(&canvas, "quiz-round");
                            assert!(red(&canvas, (164, 474, 217, 55)) > 50, "the lit answer");
                            // The bubble in the window's colour, blue.
                            let p = canvas.pixel(700, 420);
                            assert!(p.b > p.r.saturating_add(40), "{p:?}");
                            // The question's text, light on the bubble.
                            let text = r.texts();
                            assert!(!text[1].text.is_empty());
                        }
                        continue;
                    }
                    let correct = r.round().correct;
                    let slot = if !wrong_done && asked.len() == 2 {
                        wrong_done = true;
                        (1..=r.round().answers.len())
                            .find(|&k| k != correct)
                            .unwrap()
                    } else {
                        correct
                    };
                    let key = char::from_digit(slot as u32, 10).unwrap();
                    vec![InputEvent::KeyDown(Key::Char(key))]
                }
                Some(r) => {
                    if shot != Some(r.round().number) {
                        shot = Some(r.round().number);
                        let right = !wrong_done || asked.len() != 2;
                        results.push(right);
                        if results.len() <= 2 {
                            feed(&mut play, &mixer, &mut canvas, n, &[]);
                            n += 1;
                            shoot(&canvas, if right { "quiz-right" } else { "quiz-wrong" });
                        }
                    }
                    // A click cuts the waits for the sound and the voice.
                    if n % 20 == 19 {
                        vec![click_at(-1, -1)]
                    } else {
                        Vec::new()
                    }
                }
                None if !asked.is_empty() && on("")(&play) => break,
                None if n % 20 == 19 => vec![click_at(-1, -1)],
                None => Vec::new(),
            };
            feed(&mut play, &mixer, &mut canvas, n, &input);
            assert!(!matches!(play.mode, Mode::Ended(_)), "{:?}", play.mode);
            n += 1;
        }
        assert!(n < end, "the match did not end: {:?}", play.mode);
        assert!(asked.len() >= 3, "{asked:?}");
        assert_eq!(&results[..2], &[true, false]);
    }

    /// The quiz title's entry `i` centre.
    fn title_centre(play: &Play, i: usize) -> (i32, i32) {
        let Mode::Screen(s) = &play.mode else {
            panic!("{:?}", play.mode)
        };
        let Kinds::Quiz(screens::quiz::QuizMenu::Title(t)) = &s.kind else {
            panic!("{:?}", s.kind)
        };
        t.centre(i).unwrap()
    }

    /// The quiz options' values, while they are up.
    fn play_options(play: &Play) -> Option<[usize; 4]> {
        match &play.mode {
            Mode::Screen(s) => match &s.kind {
                Kinds::Quiz(screens::quiz::QuizMenu::Options(o)) => Some(o.values),
                _ => None,
            },
            _ => None,
        }
    }

    /// `STAF.crgb`'s pixel at `(x, y)`.
    fn screens_room_pixel(play: &mut Play, x: u32, y: u32) -> vnr_core::Color {
        let room = play
            .game
            .engine
            .assets()
            .picture("STAF", &["crgb"])
            .unwrap();
        let i = (y * room.width + x) as usize * 4;
        let p = &room.pixels[i..i + 4];
        vnr_core::Color::rgb(p[0], p[1], p[2])
    }

    /// The after-story's switches: two turned on come to the script as
    /// bits, after the curtain scene (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_switches_reach_the_script() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("afterpm1"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let switches = |p: &Play| {
            matches!(&p.mode, Mode::Screen(s) if matches!(s.kind, Kinds::Switches(_)))
                && p.transition.as_ref().is_none_or(|t| t.done(p.frame))
        };
        let mut n = play_until(&mut play, &mixer, &mut canvas, 0, 3000, (0, 0), switches);
        shoot(&canvas, "switches");
        let centre = |p: &Play, i| match &p.mode {
            Mode::Screen(s) => match &s.kind {
                Kinds::Switches(m) => m.centre(i).unwrap(),
                _ => unreachable!(),
            },
            _ => unreachable!(),
        };
        let off = canvas.pixel(centre(&play, 0).0 as u32 - 60, centre(&play, 0).1 as u32);
        for i in [0, 2] {
            let (x, y) = centre(&play, i);
            feed(&mut play, &mixer, &mut canvas, n, &[click_at(x, y)]);
            n += 1;
        }
        feed(
            &mut play,
            &mixer,
            &mut canvas,
            n,
            &[InputEvent::MouseMove { x: 0, y: 0 }],
        );
        n += 1;
        shoot(&canvas, "switches-on");
        let (x, y) = centre(&play, 0);
        assert_ne!(canvas.pixel(x as u32 - 60, y as u32), off);
        let Mode::Screen(s) = &play.mode else {
            unreachable!()
        };
        let Kinds::Switches(m) = &s.kind else {
            unreachable!()
        };
        assert_eq!(m.mask(), 0b101);
        let end = centre(&play, screens::switches::DONE);
        let start = n;
        let gone = |p: &Play| !matches!(p.mode, Mode::Screen(_));
        n = play_until(&mut play, &mixer, &mut canvas, n, 3000, end, gone);
        // The curtains alone take 1.8 s.
        assert!(
            n - start > 108,
            "the curtain scene took {} frames",
            n - start
        );
        let message = |p: &Play| matches!(p.mode, Mode::Message(_));
        play_until(&mut play, &mixer, &mut canvas, n, 3000, (400, 300), message);
        let mut variable = |id| play.game.vm.variable(&mut play.game.engine, id);
        // Bit 0 → $1120, bit 2 → $1121 (afterpm1.obj).
        assert_eq!((variable(1120), variable(1121), variable(1123)), (1, 1, 0));
    }

    /// Build 201's sounds are made for 22 050 Hz: the mixer gets two
    /// frames for each (needs `PBOX_GAME_DIR`).
    /// Each kind of `sys 40` runs its own effect with the game's rules,
    /// and a `GrpWipeWait` of 0 cuts (needs `PBOX_GAME_DIR`).
    #[test]
    fn transitions_take_their_effects() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        let old = Canvas::new(800, 600);
        let mut effect = |kind, mode| {
            play.start_transition(old.clone(), kind, mode, 0);
            play.transition.as_ref().map(|t| t.effect().clone())
        };
        assert!(effect(0, 0).is_none());
        assert!(matches!(effect(1, 0), Some(Effect::Fade)));
        assert!(matches!(effect(1, 1), Some(Effect::Mosaic)));
        assert!(matches!(effect(10, 1), Some(Effect::Mosaic)));
        assert!(matches!(effect(10, 0), Some(Effect::Fade)));
        // The menus' wipe: PM14200 at the softest blend.
        match effect(2, 0x215) {
            Some(Effect::Pattern { rule, soft: 32 }) => assert!(rule.iter().any(|&v| v != 0)),
            other => panic!("{other:?}"),
        }
        assert!(matches!(effect(4, 0), Some(Effect::Rule(_))));
        // Halfway shots over the oden stall's background.
        let mut new = Canvas::new(800, 600);
        let picture = play.game.engine.assets().picture("bg0001", &["crgb"]);
        new.draw(&picture.expect("bg0001"), 0, 0, 255);
        for (kind, mode, name) in [(2, 0x215, "wipe-pattern"), (1, 1, "wipe-mosaic")] {
            play.start_transition(old.clone(), kind, mode, 0);
            let t = play.transition.as_ref().unwrap();
            let mut out = Canvas::new(800, 600);
            t.draw(&new, &mut out, t.start_frame() + t.length() / 2);
            assert!(
                out.rgba().chunks_exact(4).any(|p| p[..3] != [0; 3]),
                "{name}"
            );
            shoot(&out, name);
        }
        // The mosaic's blocks are 16 pixels halfway.
        let t = play.transition.as_ref().unwrap();
        let mut out = Canvas::new(800, 600);
        t.draw(&new, &mut out, t.start_frame() + t.length() / 2);
        assert_eq!(out.pixel(400, 304), out.pixel(415, 319));
        play.wipe_wait = 0;
        play.start_transition(old.clone(), 1, 0, 0);
        assert!(play.transition.is_none());
    }

    /// A menu's sound plays once, though its `.adps` loads looping
    /// (needs `PBOX_GAME_DIR`).
    #[test]
    fn screen_sounds_play_once() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        assert!(
            play.game
                .engine
                .assets()
                .sound("se001")
                .unwrap()
                .is_looping()
        );
        let mixer = Mixer::new(CHANNELS);
        play.mixer = Some(mixer.clone());
        play.play_sound("se001");
        assert!(mixer.is_playing(CHANNEL_SOUND));
        // Ten seconds, far longer than the sound.
        mixer.mix(&mut vec![0i16; 2 * 22_050 * 10]);
        assert!(!mixer.is_playing(CHANNEL_SOUND));
    }

    #[test]
    fn sounds_play_at_the_engine_rate() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        let assets = play.game.engine.assets();
        assert_eq!(assets.sample_rate(), 22_050);
        let data = assets.sound_data("mm001.ADPS").expect("mm001.ADPS");
        let music = overflow_adv2::audio::decode_adps(&data).unwrap();
        let source = (music.intro.len() + music.looped.len()) / 2;
        let clip = assets.sound("mm001").expect("mm001");
        assert!(clip.is_looping());
        assert!(
            clip.frames().abs_diff(2 * source) <= 2,
            "{} vs {source}",
            clip.frames()
        );
    }

    /// The last chapter ends in the staff roll, with its music, which
    /// runs to its end (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_staff_roll_runs_to_its_end() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let Ok(mut play) = Play::new(Path::new(&dir), String::new(), Some("pm0926ga"), None) else {
            eprintln!("no font, skipping");
            return;
        };
        play.apply(&PlayerSettings {
            skip_unread: true,
            ..PlayerSettings::default()
        });
        play.start(Start::NewGame).unwrap();
        play.game.engine.hold_skip(true);
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let rolling = |p: &Play| p.mode == Mode::Roll;
        play_until(&mut play, &mixer, &mut canvas, 0, 40_000, (9, 9), rolling);
        play.game.engine.hold_skip(false);
        assert!(mixer.is_playing(CHANNEL_MUSIC));

        // Halfway through the first page.
        let start = play.frame;
        let page = roll::timeline()
            .iter()
            .find(|c| c.1 == Cue::Page(0))
            .unwrap()
            .0;
        let middle = start + (page + 480 * 13) * 60 / 1000;
        let reached = |p: &Play| p.frame >= middle;
        let n = play_until(
            &mut play,
            &mixer,
            &mut canvas,
            start + 1,
            2000,
            (9, 9),
            reached,
        );
        shoot(&canvas, "staff-roll");
        let changed = (70..530)
            .flat_map(|y| (556..756).map(move |x| (x, y)))
            .filter(|&(x, y)| canvas.pixel(x, y) != play.canvas.pixel(x, y))
            .count();
        assert!(changed > 1000, "only {changed} pixels of text");
        // Clicks do not leave a roll never seen.
        let ended = |p: &Play| p.roll.is_none();
        let end = play_until(&mut play, &mixer, &mut canvas, n, 6000, (9, 9), ended);
        let whole = roll::timeline().last().unwrap().0 * 60 / 1000;
        assert!((end - start).abs_diff(whole) < 5, "{} frames", end - start);
    }

    /// A background picture's mouths are patches inside it, one per
    /// speaker (needs `PBOX_GAME_DIR`).
    #[test]
    fn background_pictures_have_mouths() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        for mouth in play.game.engine.assets().picture_mouths("titl1") {
            assert_eq!(mouth.frames.len(), 3);
            assert!((1..32).contains(&mouth.speaker), "{}", mouth.speaker);
        }
        // Moved, the patch covers the picture there and nothing else.
        let mouths = play.game.engine.assets().picture_mouths("titl1");
        let speaker = mouths[0].speaker;
        let picture = play.game.engine.assets().picture("titl1", &["crgb"]);
        play.shown.background = picture;
        play.shown.mouths = mouths.into_iter().map(|m| (m, None)).collect();
        play.draw_scene();
        let before = play.canvas.clone();
        play.shown.mouths[0].1 = Some(2);
        play.draw_scene();
        let (mouth, _) = &play.shown.mouths[0];
        assert_eq!(mouth.speaker, speaker);
        let (w, h) = (mouth.frames[2].width, mouth.frames[2].height);
        let mut changed = 0;
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                if play.canvas.pixel(x, y) != before.pixel(x, y) {
                    changed += 1;
                    let (x, y) = (x as i32, y as i32);
                    let inside = (mouth.x..mouth.x + w as i32).contains(&x)
                        && (mouth.y..mouth.y + h as i32).contains(&y);
                    assert!(inside, "{x}, {y}");
                }
            }
        }
        assert!(changed > 20, "only {changed} pixels moved");
    }

    /// Choosing MIDI starts the track playing over in its other version,
    /// and is kept (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_music_changes_while_it_plays() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        let data = std::env::temp_dir().join(format!("vnr-pbox-music-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        play.set_data_dir(Some(data.clone()));
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let music =
            |p: &Play| p.playing(CHANNEL_MUSIC) && matches!(&p.music, Some((_, Some(_), _)));
        play_until(&mut play, &mixer, &mut canvas, 0, 20_000, (400, 300), music);
        let other = if play.ini_midi() { "pcm" } else { "midi" };
        play.set_option("music", other).unwrap();
        assert!(play.playing(CHANNEL_MUSIC));
        assert_eq!(play.options(Language::English)[0].value, other);
        assert_eq!(GameOptions::load(&data), play.options);
        // Fading out, the music does not come back.
        play.fade_music(4);
        assert!(play.music.is_none());
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The music room lists the `sys 70` table and plays every recording
    /// (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_music_room_lists_every_track() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        play.set_option("music", "pcm").unwrap();
        let tracks = play.tracks();
        assert_eq!(tracks.len(), 39);
        assert_eq!(
            (tracks[0].title.as_str(), tracks[38].title.as_str()),
            ("mm001", "pt101")
        );
        assert!(tracks.iter().all(|t| !t.heard));
        let room = play.music_room().to_vec();
        for (i, t) in room.iter().enumerate() {
            match play.track(i) {
                Some(clip) => assert!(clip.frames() > 0, "{}", t.name),
                None => panic!("{}", t.name),
            }
        }
        // With MIDI music the tracks that have a MIDI version are streams.
        let (with_midi, without) = (
            room.iter().position(|t| t.midi.is_some()).unwrap(),
            room.iter().position(|t| t.midi.is_none()).unwrap(),
        );
        play.set_option("music", "midi").unwrap();
        assert!(play.track(with_midi).is_none());
        assert!(play.track(without).is_some());
    }

    /// A track `sys 70` plays is heard, kept in `music.json` and across a
    /// new game (needs `PBOX_GAME_DIR`).
    #[test]
    fn played_music_is_heard() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        let data = std::env::temp_dir().join(format!("vnr-pbox-heard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        play.set_data_dir(Some(data.clone()));
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        play_until(&mut play, &mixer, &mut canvas, 0, 20_000, (400, 300), |p| {
            p.music.is_some()
        });
        let name = play.music.clone().unwrap().0;
        let entry = TRACKS.iter().position(|&(n, _)| n == name).unwrap();
        let index = (play.music_room().iter())
            .position(|t| t.entry == entry)
            .unwrap();
        assert!(play.tracks()[index].heard, "{name}");
        assert_eq!(play.tracks().iter().filter(|t| t.heard).count(), 1);
        play.start(Start::NewGame).unwrap();
        assert!(play.tracks()[index].heard, "{name} after a new game");
        assert!(HeardTracks::open(data.join("music.json")).heard(entry as i32));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The gallery holds the extras' wallpapers, open, and the one the
    /// ending installs, locked until `sys 1c` (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_gallery_holds_the_wallpapers() {
        use vnr_adv2::vm::{Host, Machine};
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        let data = std::env::temp_dir().join(format!("vnr-pbox-gallery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        play.set_data_dir(Some(data.clone()));
        let names: Vec<String> = play.wallpapers().iter().map(|w| w.name.clone()).collect();
        assert_eq!(names.len(), 26, "{names:?}");
        assert_eq!(
            (names[0].as_str(), names[16].as_str(), names[25].as_str()),
            ("PB01_800", extras::INSTALLED_WALLPAPER, "tyuuou_800")
        );
        let gallery = play.gallery();
        let locked: Vec<usize> = (0..26).filter(|&i| !gallery[i].seen()).collect();
        assert_eq!(locked, [16]);
        for i in [0, 16, 25] {
            let picture = play.gallery_picture(i, 0).unwrap();
            assert_eq!((picture.width, picture.height), (800, 600), "{}", names[i]);
            let thumb = play.gallery_thumbnail(i).unwrap();
            assert_eq!((thumb.width, thumb.height), (200, 150));
        }
        assert!(play.gallery_picture(0, 1).is_none());
        // The ending's `sys 1c` opens it, for good.
        play.game().engine.sys(&mut Machine::new(), 0x1c, &[]);
        assert!(play.gallery()[..26].iter().all(GalleryEntry::seen));
        play.start(Start::NewGame).unwrap();
        assert!(play.gallery()[16].seen());
        assert!(SeenPictures::open(data.join("pictures.json")).seen(extras::INSTALLED_WALLPAPER));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The event pictures follow the wallpapers, locked, every part of
    /// them in the pack and every variant 800 × 600; the staff roll opens
    /// its own (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_gallery_holds_the_event_pictures() {
        use vnr_adv2::vm::{Host, Machine, Value};
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        let data = std::env::temp_dir().join(format!("vnr-pbox-events-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        play.set_data_dir(Some(data.clone()));
        let gallery = play.gallery();
        assert_eq!(gallery.len(), 26 + extras::EVENTS.len());
        assert_eq!(extras::EVENTS.len(), 29);
        assert!(gallery[26..].iter().all(|e| !e.seen()));
        let mut keys = std::collections::BTreeSet::new();
        for (i, shots) in extras::EVENTS.iter().enumerate() {
            assert_eq!(gallery[26 + i].variants.len(), shots.len());
            for (v, shot) in shots.iter().enumerate() {
                assert!(keys.insert(shot.key()), "{} twice", shot.key());
                let assets = play.game.engine.assets();
                assert!(
                    assets.has_graphic(&format!("{}.crgb", shot.background)),
                    "{shot:?}"
                );
                if let Some(layer) = shot.layer {
                    assert!(assets.has_graphic(&format!("{layer}.char")), "{shot:?}");
                }
                let picture = play.gallery_picture(26 + i, v);
                let picture = picture.unwrap_or_else(|| panic!("{shot:?}"));
                assert_eq!((picture.width, picture.height), (800, 600), "{shot:?}");
            }
            assert!(play.gallery_picture(26 + i, shots.len()).is_none());
        }
        let thumb = play.gallery_thumbnail(26).unwrap();
        assert_eq!((thumb.width, thumb.height), (200, 150));
        assert!(play.gallery_thumbnail(26 + extras::EVENTS.len()).is_none());
        // The staff roll (`sys d3 seen track`) opens its pictures.
        let n = |v| Value::new(0, 0, v);
        play.game()
            .engine
            .sys(&mut Machine::new(), 0xd3, &[n(0), n(1)]);
        let gallery = play.gallery();
        let roll = gallery.len() - 1;
        assert!(gallery[roll].variants.iter().all(|&v| v));
        assert!(gallery[26..roll].iter().all(|e| !e.seen()));
        assert!(SeenPictures::open(data.join("pictures.json")).seen("END01_08"));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Every `.MIDD` track reads as a song (needs `PBOX_GAME_DIR`).
    #[test]
    fn midi_tracks_read() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set or no font, skipping");
            return;
        };
        let mut read = 0;
        for &(name, flags) in &crate::stage::TRACKS {
            if flags & 2 == 0 {
                continue;
            }
            let file = format!("{name}.MIDD");
            let data = play.game.engine.assets().sound_data(&file).expect(&file);
            let song = Song::from_smf(&data).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert_eq!(song.division, 480, "{file}");
            assert!(song.events.len() > 100, "{file}");
            read += 1;
        }
        assert_eq!(read, 34);
    }

    /// Plays `script` from its start, picking the first entry of every
    /// menu, until a message of window style `style` is all shown.
    fn reach_style(dir: &Path, script: &str, style: u8) -> (Play, Canvas) {
        let done =
            |p: &Play| matches!(&p.mode, Mode::Message(m) if m.window == style && m.at_end());
        reach(dir, script, done)
            .unwrap_or_else(|mode| panic!("no message of style {style} in {script}: {mode:?}"))
    }

    /// Plays `script` from its start, picking the first entry of every
    /// menu and choice, until `done`; else the mode it stopped in.
    fn reach(
        dir: &Path,
        script: &str,
        done: impl Fn(&Play) -> bool,
    ) -> Result<(Play, Canvas), Mode> {
        let title = "ぷれじゃ〜ボックス".to_string();
        let mut play = Play::new(dir, title, Some(script), None).unwrap();
        play.start(Start::NewGame).unwrap();
        drive(play, done)
    }

    /// [`reach`] from a game started already.
    fn drive(mut play: Play, done: impl Fn(&Play) -> bool) -> Result<(Play, Canvas), Mode> {
        // A fixed `rand`, so the quiz's answers (and whether the first
        // entry is right) are the same each run.
        play.game.engine.quiz.seed = 1;
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        for number in 0..20_000 {
            let click = match &play.mode {
                Mode::Choice(c) => {
                    let (x, y, w, h) = c.slot(0);
                    Some(click_at(x + w / 2, y + h / 2))
                }
                Mode::Screen(screen) if number % 20 == 19 => {
                    screen.onward().map(|(x, y)| click_at(x, y))
                }
                _ if number % 20 == 19 => Some(click_at(400, 100)),
                _ => None,
            };
            let input = click.as_slice();
            let mut frame = Frame {
                number,
                input,
                canvas: &mut canvas,
                mixer: &mixer,
            };
            play.update(&mut frame);
            if done(&play) {
                return Ok((play, canvas));
            }
        }
        Err(play.mode)
    }

    /// Loads `data` into a new game started from `start.obj` and checks
    /// it waits for `request` with `scene`, `history` and `machine`; then
    /// both games go on to the next message alike.
    fn loads_into_a_new_game(dir: &Path, data: &SaveData, from: &mut Play) {
        let title = "ぷれじゃ〜ボックス".to_string();
        let mut play = Play::new(dir, title, None, None).unwrap();
        play.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        play_until(&mut play, &mixer, &mut canvas, 0, 600, (0, 0), |p| {
            matches!(p.mode, Mode::Message(_))
        });
        play.load(data).unwrap();
        let (e, saved) = (&play.game.engine, &from.game.engine);
        assert_eq!(e.request(), saved.request());
        assert_eq!((e.scene(), e.staged()), (saved.scene(), saved.staged()));
        assert_eq!(e.history, saved.history);
        assert_eq!(play.game.vm.snapshot(), from.game.vm.snapshot());
        assert_eq!(
            std::mem::discriminant(&play.mode),
            std::mem::discriminant(&from.mode)
        );
        // The same picture once the text is out.
        let other = Mixer::new(CHANNELS);
        let mut theirs = Canvas::new(WIDTH, HEIGHT);
        let n = from.frame + 1;
        for (p, m, c) in [
            (&mut play, &mixer, &mut canvas),
            (from, &other, &mut theirs),
        ] {
            for i in 0..120 {
                feed(p, m, c, n + i, &[]);
            }
        }
        // Above the page mark, whose turn depends on when the text ended.
        let above = (WIDTH * 4 * 560) as usize;
        assert!(
            canvas.rgba()[..above] == theirs.rgba()[..above],
            "the loaded game looks different"
        );
        // And the same next stop.
        let next = |p: &Play| matches!(&p.mode, Mode::Choice(_) | Mode::Message(_));
        let advance = |p: &mut Play, m: &Mixer, c: &mut Canvas| {
            let click = match &p.mode {
                Mode::Choice(ch) => {
                    let (x, y, w, h) = ch.slot(0);
                    click_at(x + w / 2, y + h / 2)
                }
                _ => click_at(400, 100),
            };
            feed(p, m, c, n + 200, &[click]);
            play_until(p, m, c, n + 201, 3000, (400, 100), next);
            p.game.engine.request().cloned()
        };
        assert_eq!(
            advance(&mut play, &mixer, &mut canvas),
            advance(from, &other, &mut theirs)
        );
    }

    /// A save taken at a message of the story and one at its choice load
    /// into a new game; the menus of `start.obj` (save mode 1) cannot be
    /// saved (needs `PBOX_GAME_DIR`).
    #[test]
    fn saves_and_loads() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let dir = Path::new(&dir);
        let at_message = |p: &Play| {
            matches!(&p.mode, Mode::Message(m) if m.at_end()) && p.game.engine.history.len() >= 3
        };
        let (mut play, _) = reach(dir, "pm0907g", at_message).unwrap();
        assert!(play.can_save());
        let data = play.save().unwrap();
        assert!(!data.excerpt.is_empty() && !data.chapter.is_empty());
        loads_into_a_new_game(dir, &data, &mut play);

        let at_choice = |p: &Play| matches!(&p.mode, Mode::Choice(_));
        let (mut play, _) = reach(dir, "pm0907g", at_choice).unwrap();
        let data = play.save().unwrap();
        assert!(data.excerpt.contains(" / "), "{}", data.excerpt);
        loads_into_a_new_game(dir, &data, &mut play);

        let (play, _) = reach(dir, "start", |p| p.at_title()).unwrap();
        assert_eq!(play.game.engine.history_mode, 1);
        assert!(!play.can_save() && play.save().is_err());
    }

    /// A mod with every text of the game, each `ES<pool index>`, a long
    /// sentence and its placeholders, in `<dir>/es`.
    fn write_spanish_mod(game: &Path, dir: &Path) {
        use overflow_adv2::text::{self, Library};
        let pack = vnr_core::resolve_ci(game, "PACK/SCRIPT.DAT").unwrap();
        let mut pack = overflow_adv2::Pack::open(pack).unwrap();
        let mut scripts = Vec::new();
        for entry in pack.entries().to_vec() {
            let data = pack.read(&entry).unwrap();
            let script = overflow_adv2::script::Script::parse(&data).unwrap();
            scripts.push((entry.name.clone(), script));
        }
        let library = Library::from_scripts_in(scripts.iter().map(|(_, s)| s), pack.layout());
        let root = dir.join("es");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("text")).unwrap();
        std::fs::write(
            root.join("mod.json"),
            r#"{"name": "Español", "version": "0.1",
                "names": {"given": "Shō", "pure_mail": {"given": "Kei"}}}"#,
        )
        .unwrap();
        for (name, script) in &scripts {
            let mut catalog = text::export(name, script, &library, "es");
            for m in &mut catalog.messages {
                let index = m.context.as_deref().and_then(|c| c.rsplit(':').next());
                let kept = text::placeholders(&m.id).join(" ");
                let long = "¿Qué pasó, señor Núñez? Él dijo que sí, más o menos, aunque nadie le creyó del todo.";
                m.string = format!("ES{} {long} {kept}", index.unwrap())
                    .trim_end()
                    .to_string();
            }
            let file = format!("{}.po", text::script_key(name));
            std::fs::write(root.join("text").join(file), catalog.write()).unwrap();
        }
    }

    /// A translation mod replaces the messages, the choices, the quiz's
    /// questions and the typing game's words, gives the names, and can be
    /// turned off in the middle of a game (needs `PBOX_GAME_DIR`).
    #[test]
    fn plays_a_translation() {
        use crate::game::LIBRARIES;
        use overflow_adv2::pack::Layout;
        use overflow_adv2::text::{Library, Role, analyze};
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let dir = Path::new(&dir);
        let scratch = std::env::temp_dir().join(format!("vnr-pbox-mods-{}", std::process::id()));
        let (mods, data) = (scratch.join("mods"), scratch.join("data"));
        let _ = std::fs::remove_dir_all(&scratch);
        write_spanish_mod(dir, &mods);
        let japanese = |t: &str| t.chars().any(|c| ('\u{3040}'..='\u{9fff}').contains(&c));
        let translated = |t: &str| t.starts_with("ES") && !japanese(t);
        let open = |script: &str| {
            let title = "ぷれじゃ〜ボックス".to_string();
            let mut play = Play::new(dir, title, Some(script), None).unwrap();
            play.set_data_dir(Some(data.clone()));
            play.set_mods_dir(Some(mods.clone()));
            play
        };

        let mut play = open("pm0907g");
        let field = play.options(Language::Spanish).pop().unwrap();
        assert_eq!(field.id, TRANSLATION_OPTION);
        assert_eq!(field.value, "");
        assert_eq!(field.choices[1], ("es".into(), "Español 0.1".into()));
        assert!(play.set_option(TRANSLATION_OPTION, "nope").is_err());
        play.set_option(TRANSLATION_OPTION, "es").unwrap();
        assert_eq!(GameOptions::load(&data).translation.as_deref(), Some("es"));
        assert_eq!(play.game.engine.names.expand("$S0 $N0"), "Shō Kei");

        // A message and a choice of a story.
        play.start(Start::NewGame).unwrap();
        assert_eq!(play.game.engine.names.given, "Shō");
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let n = play_until(
            &mut play,
            &mixer,
            &mut canvas,
            0,
            20_000,
            (400, 100),
            |p| matches!(&p.mode, Mode::Message(m) if m.at_end()),
        );
        shoot(&canvas, "translated");
        let spoken = play.game.engine.history.last().unwrap();
        assert!(translated(&spoken.text), "{spoken:?}");
        let speaker = spoken.speaker.as_deref().unwrap();
        assert!(
            speaker.starts_with("ES367 ¿Qué") && speaker.ends_with(" Shō"),
            "{speaker}"
        );
        play_until(&mut play, &mixer, &mut canvas, n, 20_000, (400, 100), |p| {
            matches!(&p.mode, Mode::Choice(_))
        });
        shoot(&canvas, "translated-choice");
        let Mode::Choice(choice) = &play.mode else {
            unreachable!()
        };
        assert!(
            choice.options.iter().all(|o| translated(o)),
            "{:?}",
            choice.options
        );

        // The typing game's words, in the library.
        let library = {
            let assets = play.game.engine.assets();
            let scripts: Vec<_> = LIBRARIES
                .iter()
                .map(|n| assets.script(n).unwrap())
                .collect();
            Library::from_scripts_in(&scripts, Layout::Adv201)
        };
        let typing_words = |play: &mut Play| -> Vec<String> {
            let Game { vm, engine } = &mut play.game;
            let mut words = Vec::new();
            for (id, script) in vm.scripts_mut() {
                if engine.script_names.get(&id).map(String::as_str) != Some("pbox.obj") {
                    continue;
                }
                for entry in analyze(script, &library) {
                    if entry.roles.contains(&Role::Typing) {
                        words.push(script.text(entry.index).unwrap());
                    }
                }
            }
            words
        };
        let words = typing_words(&mut play);
        assert!(words.len() > 100, "{}", words.len());
        assert!(words.iter().all(|w| translated(w)), "{words:?}");

        // The quiz's questions and answers, as `sys 51` keeps them, in a
        // new session that keeps the choice.
        let mut play = open("quizp");
        play.start(Start::NewGame).unwrap();
        let (mut play, _) = drive(play, |p| !p.game.engine.quiz.questions.is_empty()).unwrap();
        for q in &play.game.engine.quiz.questions {
            assert!(translated(&q.text), "{q:?}");
            assert!(q.answers.iter().all(|a| translated(a)), "{q:?}");
        }

        // Off in the middle of the game: the original text again.
        play.set_option(TRANSLATION_OPTION, "").unwrap();
        assert_eq!(GameOptions::load(&data).translation, None);
        assert!(typing_words(&mut play).iter().all(|w| japanese(w)));
        assert_eq!(play.game.engine.names, Names::default());
        std::fs::remove_dir_all(scratch).unwrap();
    }

    /// `sys e1` opens the interface's load screen; closing it lets the
    /// script go on (needs `PBOX_GAME_DIR`).
    #[test]
    fn the_load_screen_waits_until_closed() {
        let Some(mut play) = open() else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        play.mode = play.wait_for(Request::LoadScreen, Canvas::new(WIDTH, HEIGHT));
        assert_eq!(play.mode, Mode::Paused);
        assert_eq!(play.event.take(), Some(SessionEvent::OpenLoad));
        assert!(!play.can_save());
        play.dismissed();
        assert_eq!(play.mode, Mode::Running);
    }

    /// The choices of the story (`sys 07`) and of the quiz (`sys 09`) in
    /// their slots: dark, and lit under the pointer; the option picked
    /// goes into the records only in the story (needs `PBOX_GAME_DIR`).
    #[test]
    fn choices_draw_their_slots() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let mixer = Mixer::new(CHANNELS);
        // The quiz from its title, which loads the questions: `qp_main`
        // asks on its second showing, after a lost match.
        for (script, style) in [("pm0907g", 0), ("quizp", 1)] {
            let choosing = |p: &Play| matches!(p.mode, Mode::Choice(_));
            let (mut play, mut canvas) = reach(Path::new(&dir), script, choosing).unwrap();
            let Mode::Choice(c) = &play.mode else {
                unreachable!()
            };
            assert_eq!(c.style, style);
            assert!(c.options.len() >= 2, "{:?}", c.options);
            assert_eq!(c.refs.len(), c.options.len());
            let ((x, y, w, h), first) = (c.slot(1), c.slot(0));
            let first_ref = c.refs[1];
            let at = (x + w / 2, y + h / 2);
            let mut step = |play: &mut Play, number, input: &[InputEvent]| {
                let mut frame = Frame {
                    number,
                    input,
                    canvas: &mut canvas,
                    mixer: &mixer,
                };
                play.update(&mut frame);
            };
            step(
                &mut play,
                30_000,
                &[InputEvent::MouseMove { x: at.0, y: at.1 }],
            );
            let Mode::Choice(c) = &play.mode else {
                unreachable!()
            };
            assert_eq!(c.hover, Some(1));
            drop(step);
            shoot(&canvas, &format!("choice-{style}"));
            // Inside the fill, clear of the text: the window's colour
            // (blue in the quiz) under the pointer, black elsewhere.
            let inside = (x + if style == 0 { 40 } else { 4 }) as u32;
            let (lit, dark) = (
                canvas.pixel(inside, y as u32 + 26),
                canvas.pixel(inside, first.1 as u32 + 26),
            );
            assert!(lit.b > dark.b + 40, "{script}: lit {lit:?} dark {dark:?}");
            let mut step = |play: &mut Play, number, input: &[InputEvent]| {
                let mut frame = Frame {
                    number,
                    input,
                    canvas: &mut canvas,
                    mixer: &mixer,
                };
                play.update(&mut frame);
            };
            step(&mut play, 30_001, &[click_at(at.0, at.1)]);
            assert!(!matches!(play.mode, Mode::Choice(_)));
            assert_eq!(play.game.engine.chosen.contains(first_ref), style == 0);
        }
    }

    /// The windows of the quiz, the PC tutorial's bubbles and the after
    /// story: their pictures under the text, and the text in their
    /// rectangles (needs `PBOX_GAME_DIR`).
    #[test]
    fn window_styles_draw_their_pictures() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        if FontChoice::default().load(FontFamily::Gothic).is_err() {
            return;
        }
        let dir = Path::new(&dir);
        for (script, style) in [
            ("qp_main", 1),
            ("pc_tut", 3),
            ("pc_tut", 5),
            ("afterpm1", 6),
        ] {
            let (play, canvas) = reach_style(dir, script, style);
            // The quiz's messages lie over its opponents' pictures: no shot.
            if style != 1 {
                shoot(&canvas, &format!("window-style-{style}"));
            }
            let Mode::Message(m) = &play.mode else {
                unreachable!()
            };
            let (x, y, w, h) = m.geometry.rect();
            let inside = |cell: &crate::window::Cell| {
                cell.x >= x
                    && cell.y >= y
                    && cell.x + cell.size <= x + w as i32 + cell.size
                    && cell.y + cell.size <= y + h as i32
            };
            assert!(
                m.cells().iter().all(inside),
                "{script}: text out of {:?}",
                m.geometry
            );
            if matches!(style, 3..=5) {
                // A speech bubble: white, its text black.
                let white = canvas.pixel((x + w as i32 - 12) as u32, (y + h as i32 - 12) as u32);
                assert_eq!((white.r, white.g, white.b), (255, 255, 255), "{script}");
            }
        }
    }

    /// Times a frame of a message in window style 0 with its text drawn
    /// over the game at 1440p, then one of the original's history over
    /// it. Run with `cargo test --release -p vnr-pbox window_timing --
    /// --ignored --nocapture` (needs `PBOX_GAME_DIR`).
    #[test]
    #[ignore]
    fn window_timing() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            return;
        };
        let (mut play, mut canvas) = reach_style(Path::new(&dir), "gaiden", 0);
        play.set_overlay(true);
        let mixer = Mixer::new(CHANNELS);
        let mut big = Canvas::new(2560, 1440);
        let runs: u32 = 200;
        let mut time = |play: &mut Play, first: u64| {
            let start = std::time::Instant::now();
            for number in 0..runs {
                let mut frame = Frame {
                    number: first + u64::from(number),
                    input: &[],
                    canvas: &mut canvas,
                    mixer: &mixer,
                };
                play.update(&mut frame);
                let mut surface = Surface::new(&mut big);
                let real = vnr_core::ui::Rect::new(320, 0, 1920, 1440);
                let mut game = surface.region(real, (WIDTH, HEIGHT));
                play.draw_overlay(&mut game);
            }
            start.elapsed().as_secs_f64() * 1000.0 / f64::from(runs)
        };
        let ms = time(&mut play, 100_000);
        assert!(matches!(&play.mode, Mode::Message(m) if m.at_end()));
        println!("window style 0, text at 2560x1440: {ms:.3} ms per frame");
        assert!(ms < 16.7);
        assert!(play.open_history());
        let ms = time(&mut play, 200_000);
        assert!(play.history.is_some());
        println!("history at 2560x1440: {ms:.3} ms per frame");
        assert!(ms < 16.7);
    }
}
