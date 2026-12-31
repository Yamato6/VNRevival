//! 妹でいこう！ running on the script machine.
//!
//! [`Game`] boots as `scrth.dll` does: `init.scr` runs, and it changes to
//! the prologue (`pror1.scr`). A script that ends ends the game (state
//! 0xe6): back to the title.
//!
//! [`Engine`] is the machine's host: it carries out the commands of
//! `scrth.dll` (the table at `0x10041ca0`), each from its handler. The
//! commands that take time in the original (a message, a choice, a wait,
//! a transition, a scroll, an ending) make the machine wait, and the game
//! resumes it when they are over.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_mainsystem::text::Translation;
use serde::{Deserialize, Serialize};
use vnr_core::mods::{self, ModEntry};
use vnr_core::ui::Surface;
use vnr_core::{
    BackendError, Canvas, Clip, Color, Ducking, FPS, Font, FontFamily, Frame, GalleryEntry,
    GameOption, HistoryEntry, InputEvent, Key, Language, Mixer, MouseButton, ReplayScene, SaveData,
    Session, SessionEvent, Settings as PlayerSettings, Sprite, Start, Track,
};

use crate::assets::Assets;
use crate::backlog::{self, Action as LogAction};
use crate::flags::{CHOICE_FLAGS, Flags, PICTURE_FLAGS, Store};
use crate::gallery::{self, SCENES, TRACKS};
use crate::ini::Ini;
use crate::manpu::{self, Anim, Kept};
use crate::message::{self, Art, Button, Look, Message, Pace, Pen, State};
use crate::movie::Movie;
use crate::omake::{self, Omake};
use crate::setup::{self, Setup};
use crate::stage::{self, Base, CENTRE, Figure, LEFT, Placed, RIGHT, ScreenMouth, Stage};
use crate::title::{self, Item as TitleItem, Menu};
use crate::vm::{Flow, Host, Library, Machine, Snapshot, Stop, Value};
use crate::wipe::{Kind, Mask, Wipe};

/// Mixer channels: two music players (`+0x1da4`), four sound channels
/// (`+0x1d34`) and the voice.
pub const CHANNEL_MUSIC: usize = 0;
pub const CHANNEL_SOUND: usize = 2;
pub const SOUND_CHANNELS: usize = 4;
pub const CHANNEL_VOICE: usize = 6;
pub const CHANNEL_MOVIE: usize = 7;
const CHANNELS: usize = 8;

const INIT: &str = "init";
/// Instructions run per frame at most.
const STEP_BUDGET: usize = 200_000;
const SAVE_VERSION: u32 = 1;
const HISTORY_LIMIT: usize = 0x200;
/// Music stays lowered this long after a voice (stereo frames).
const DUCK_HOLD_FRAMES: usize = 44_100 / 2;
/// How often what is kept across games is written if it changed.
const STORE_FRAMES: u64 = 10 * FPS as u64;
/// The hero's default names (`*2`, `*1`).
pub const GIVEN_NAME: &str = "久志";
pub const FAMILY_NAME: &str = "吉住";
/// `system[]` slots of the results.
const PICKED: u32 = 32;
const FLAG_RESULT: u32 = 33;
/// The mouth frames while a voice plays (`DAT_10044a38`): one step more
/// each time the mouths move, past [`MOUTH_MS`] since the last
/// (`FUN_10009a70`), frame 0 while the voice is quieter than
/// [`MOUTH_LEVEL`] (`FUN_1001b070`).
pub const MOUTH_PATTERN: [usize; 16] = [2, 1, 2, 0, 1, 2, 1, 0, 2, 1, 2, 0, 1, 0, 1, 0];
pub const MOUTH_MS: u64 = 125;
pub const MOUTH_LEVEL: u16 = 0x40;
/// How much of the voice ahead [`MOUTH_LEVEL`] is measured over: 10 ms.
pub const MOUTH_WINDOW: usize = 441;
/// `Ending` (`FUN_10002980`): each card and picture stays 18.25 s,
/// its 2 s cross-fade included; the last is held 4 s more, then the
/// screen and the song fade out in 1 s.
const ENDING_MS: u64 = 18_250;
const ENDING_CROSS_MS: u32 = 2000;
const ENDING_HOLD_MS: u64 = 4000;
const ENDING_OUT_MS: u32 = 1000;
const ENDING_SONG: &str = "KOIYORI";
/// The staff cards, `SYSDAT/staff01.CHR` to `staff12.CHR`.
const STAFF_CARDS: u32 = 12;
const HEROINES: [&str; 11] = [
    "mayuka", "haruru", "akiho", "fuyuno", "seika", "miori", "ikuko", "riko", "kazuki", "ena",
    "yuma",
];
/// The choice lines (`func_Setsel`).
const CHOICE_TOP: i32 = 200;
const CHOICE_STEP: i32 = 0x40;
const CHOICE_TEXT: Color = Color::rgb(0xc0, 0xc0, 0xc0);
const CHOICE_LIT: Color = Color::rgb(0xb0, 0xff, 0xff);
const TRANSLATION_OPTION: &str = "translation";
/// The opening movie, in the game's folder.
const OPENING_MOVIE: &str = "OPEN.avi";
/// The id of the opening movie in the interface's scene list, which has it
/// first, as for the other games; the original's recollections do not.
pub const MOVIE_SCENE: &str = "OPENING";

/// One option of a `Setsel`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    text: String,
    /// The option's number (its flag is 0x800 + number).
    number: i32,
    picked_before: bool,
}

/// The mouths' state while a voice plays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Lip {
    step: usize,
    frame: usize,
    moved: Option<u64>,
}

/// One step of the staff roll: what the screen shows and for how long.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EndingStep {
    picture: Option<String>,
    staff: Option<String>,
    ms: u64,
}

/// Where the game is.
#[derive(Debug, Clone, PartialEq)]
enum Mode {
    Running,
    /// `Putmes`: the message is on screen.
    Message,
    /// `Setsel` (state 400).
    Choice {
        items: Vec<Item>,
        hover: Option<usize>,
    },
    /// `Wait` (state 0x78): until this frame or a click.
    Wait {
        until: u64,
    },
    /// `Fade`: until the transition is over.
    Transition,
    /// `EVScr` (state 0x127): one step every `ms`.
    Scroll {
        dx: i32,
        dy: i32,
        steps: i32,
        done: i32,
        ms: u64,
        start: u64,
    },
    /// `Ending` (state 0x212): the steps in turn from `start`, then the
    /// fade out when `closing`. A click skips it once it was seen.
    Ending {
        steps: Vec<EndingStep>,
        at: usize,
        start: u64,
        skippable: bool,
        closing: bool,
    },
    /// `Manpu 4` and `5`: until slot `slot` rests, then the change (or,
    /// without one, the symbol goes away).
    Manpu {
        slot: usize,
        change: Option<i32>,
    },
    /// `Movie` (state 0xfa): until it ends or a click.
    Movie,
    /// The logo (states 0x109, 0x10a): fading in, held from `since`
    /// once its voice is over, fading out.
    Logo {
        phase: LogoPhase,
        since: u64,
    },
    /// `maintitle.BGD` until a click.
    Cover,
    /// The title's menu.
    Menu(Menu),
    /// The original's extras ([`omake`]), and the fades to and from them.
    Extras,
    /// VNRevival has a screen of its own open.
    Paused,
}

/// What comes once the fade of the extras is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Open(omake::Screen),
    /// The title, from its cover (title state 0).
    Title,
    /// A scene of the recollection mode, by index in [`SCENES`].
    Replay(usize),
}

/// The title's music fades this long once an extra is picked (title
/// state 100).
const EXTRAS_MUSIC_FADE_MS: i32 = 500;

/// Where the logo is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogoPhase {
    In,
    Hold,
    Out,
}

/// One line of the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    speaker: Option<String>,
    text: String,
    voice: Option<String>,
    /// `chr_set`'s character, for the backlog's colour and name (absent
    /// in saves made before it was kept).
    #[serde(default)]
    character: Option<i32>,
    /// A picked choice.
    #[serde(default)]
    choice: bool,
}

/// What `Setmes` prepared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Prepared {
    text: String,
    voice: Option<String>,
}

/// What a save keeps.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SaveFile {
    version: u32,
    vm: Snapshot,
    stage: Stage,
    shown: Stage,
    /// The looping music, and the intro played before it.
    music: Option<String>,
    #[serde(default)]
    manpu: Vec<Option<Kept>>,
    flags: Flags,
    speaker: String,
    character: i32,
    chapter: String,
    history: Vec<Entry>,
}

/// The host of the machine.
pub struct Engine {
    root: PathBuf,
    assets: Assets,
    ini: Ini,
    font: Font,
    art: Option<Art>,
    player: PlayerSettings,
    look: Look,
    mixer: Option<Mixer>,
    frame: u64,
    mode: Mode,
    event: Option<SessionEvent>,
    /// Where VNRevival keeps the saves.
    saves_dir: Option<PathBuf>,
    /// Started at the original title: the game comes back to it.
    original_title: bool,
    /// The staff roll ran to its end: the game goes on to the logo.
    credits_seen: bool,
    /// Replaying a scene of the recollection mode (`+0x5d44`): nothing
    /// is kept.
    replaying: bool,
    title_art: Option<Arc<title::Art>>,
    /// The original's extras while one is open, its pictures, what comes
    /// after the fade under way, and whether the scene replayed came from
    /// the recollection mode (which it goes back to, `0x10010036`).
    omake: Option<Omake>,
    omake_art: Option<omake::Art>,
    omake_next: Option<Next>,
    omake_return: bool,
    /// The original's option screen while it is open (state 0x118), its
    /// pictures, and its fade in or out (`true` once it closes).
    setup: Option<Setup>,
    setup_art: Option<setup::Art>,
    setup_wipe: Option<(Wipe, bool)>,
    /// Settings changed there, for VNRevival to keep.
    changed_settings: Option<PlayerSettings>,

    /// The screen being built and the one shown (`0x10052ac0`,
    /// `0x10052abc`).
    stage: Stage,
    shown: Stage,
    shown_canvas: Canvas,
    wipe: Option<Wipe>,
    mouths: Vec<ScreenMouth>,
    /// The mouths follow the voice: the pattern's step, the frame shown
    /// and when it last moved.
    lip: Option<Lip>,

    /// `chr_set`: the speaker's character, name and lip-sync mode.
    character: i32,
    speaker: String,
    lip_sync: bool,
    prepared: Prepared,
    message: Option<Message>,
    window_shown: bool,
    /// Hidden with the close button until a click.
    window_hidden: bool,
    hover: Option<Button>,
    pointer: (i32, i32),
    chapter: String,

    music: Option<String>,
    /// The manga symbols' slots.
    manpu: Vec<Option<Anim>>,
    movie: Option<Movie>,
    /// The movie was picked in the interface's scene list: its end goes
    /// back there.
    movie_scene: bool,
    /// The original's backlog, while it is open, and its pictures.
    backlog: Option<backlog::View>,
    backlog_art: Option<backlog::Art>,
    /// The text is written by [`Session::draw_overlay`], at the window's
    /// resolution, and not into the screen.
    overlay: bool,
    /// The text of the last frame drawn, kept for the overlay.
    pen: Pen,
    /// Which music channel plays (`+0x1e14`).
    music_player: usize,

    skipping: bool,
    auto: bool,
    end_wait: u64,
    clicked: bool,
    history: Vec<Entry>,
    unknown: Vec<String>,
    /// The game's flags (`+0x56e8`) and what is kept across games.
    flags: Flags,
    store: Store,
}

impl Engine {
    fn channel_volume(&self, channel: usize) -> u16 {
        PlayerSettings::volume(match channel {
            CHANNEL_MUSIC | 1 => self.player.music,
            CHANNEL_VOICE => self.player.voice,
            CHANNEL_MOVIE => self.player.music,
            _ => self.player.sound,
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

    fn fade_out(&self, channel: usize, ms: i32) {
        let Some(mixer) = &self.mixer else { return };
        if ms <= 0 {
            mixer.stop(channel);
        } else {
            mixer.fade_out(channel, ms as usize * 44_100 / 1000);
        }
    }

    /// `VOICE_BGMH`: the music lowered while a voice plays.
    fn apply_ducking(&self) {
        let Some(mixer) = &self.mixer else { return };
        mixer.set_ducking(self.ini.duck_music().then_some(Ducking {
            channel: CHANNEL_VOICE,
            hold: DUCK_HOLD_FRAMES,
        }));
    }

    fn playing(&self, channel: usize) -> bool {
        self.mixer.as_ref().is_some_and(|m| m.is_playing(channel))
    }

    fn stop_all(&mut self) {
        if let Some(mixer) = &self.mixer {
            mixer.stop_all();
        }
    }

    /// `Playbgm` mode 1 and 2: the loop `BGMDATA/<name>.ogg` on the other
    /// player. The intro the scripts never give is left out.
    fn play_music(&mut self, name: &str, fade_ms: i32) {
        self.fade_out(CHANNEL_MUSIC + self.music_player, fade_ms);
        self.music_player ^= 1;
        self.music = Some(name.to_string());
        if !self.replaying {
            self.store.heard.insert(name.to_ascii_uppercase());
        }
        let path = format!("BGMDATA/{name}.ogg");
        if !self.assets.has(&path) {
            // `Playbgm 1, "bg01c", 0` in the scripts plays nothing.
            self.assets.report(&path, "no such music");
            return;
        }
        let clip = self.assets.sound(&path, true);
        self.play(CHANNEL_MUSIC + self.music_player, clip);
    }

    fn stop_music(&mut self, ms: i32) {
        self.music = None;
        self.fade_out(CHANNEL_MUSIC, ms);
        self.fade_out(CHANNEL_MUSIC + 1, ms);
    }

    fn play_voice(&mut self, name: &str) {
        if self.skipping {
            return;
        }
        let path = format!("VDATA/{name}.ogg");
        if !self.assets.has(&path) {
            return;
        }
        let clip = self.assets.sound(&path, false);
        self.play(CHANNEL_VOICE, clip);
    }

    /// Paints the shown screen and finds its mouths.
    fn repaint(&mut self) {
        self.shown.paint(&mut self.shown_canvas, &mut self.assets);
        self.mouths = self.shown.mouths(&mut self.assets);
    }

    fn wipe_ms(&self, ms: Option<i32>) -> u32 {
        if self.skipping && self.ini.wipe_skip() {
            return 0;
        }
        ms.map_or(self.ini.wipe_ms(), |m| m.max(0) as u32)
    }

    /// The mask of `Fade` type `kind` (6 to 34): `BGDATA/0001.ALP` on,
    /// `0006` left out.
    fn mask(&mut self, kind: i32) -> Option<Arc<Mask>> {
        let mut n = kind - 5;
        if n >= 6 {
            n += 1;
        }
        let path = format!("BGDATA/{n:04}.ALP");
        let path = if self.assets.has(&path) {
            path
        } else {
            "BGDATA/0001.ALP".to_string()
        };
        let (width, height, values) = self.assets.mask(&path)?;
        Some(Arc::new(Mask {
            width,
            height,
            values,
        }))
    }

    /// `func_Fade` (`0x1001d450`).
    fn fade(&mut self, kind: i32, ms: Option<i32>) -> Flow {
        let ms = self.wipe_ms(ms);
        self.window_shown = false;
        let old = self.shown_canvas.clone();
        let kind = match kind {
            0 => {
                self.stage = Stage::default();
                Kind::ToColor(Color::BLACK)
            }
            1 => Kind::FromColor(Color::BLACK),
            2 => Kind::ToColor(Color::WHITE),
            3 => Kind::FromColor(Color::WHITE),
            5 => {
                self.stage.clear_sprites();
                Kind::Cross
            }
            6..=34 => match self.mask(kind) {
                Some(mask) => Kind::Mask(mask, 2),
                None => Kind::Cross,
            },
            _ => Kind::Cross,
        };
        self.shown = self.stage.clone();
        self.repaint();
        if let Kind::ToColor(c) = kind {
            self.shown_canvas.clear(c);
            self.mouths.clear();
        }
        if ms == 0 {
            self.wipe = None;
            return Flow::Continue;
        }
        let new = self.shown_canvas.clone();
        self.wipe = Some(Wipe::new(kind, old, new, self.frame, ms));
        self.mode = Mode::Transition;
        Flow::Wait
    }

    /// The picture of `Ldev`: its `_h` variant when the setting asks.
    fn event_path(&mut self, name: &str) -> String {
        if self.ini.hair() {
            let hair = format!("EVDATA/{name}_h.CGD");
            if self.assets.has(&hair) {
                return hair;
            }
        }
        let path = format!("EVDATA/{name}.CGD");
        if self.assets.has(&path) {
            path
        } else {
            self.assets.report(&path, "missing, BLACK shown");
            "EVDATA/BLACK.CGD".into()
        }
    }

    fn sprite_path(&mut self, name: &str) -> String {
        let path = format!("CHRDATA/{name}.CHR");
        if self.assets.has(&path) {
            path
        } else {
            self.assets.report(&path, "missing, STmayuka01ab shown");
            "CHRDATA/STmayuka01ab.CHR".into()
        }
    }

    /// Puts sprite `name` at `x`, replacing the one there.
    fn put_sprite(&mut self, name: &str, character: i32, x: i32, y: i32, replace: bool) {
        let figure = Figure {
            path: self.sprite_path(name),
            x,
            y,
            character,
        };
        match self.stage.sprite_at(x).filter(|_| replace) {
            Some(i) => self.stage.sprites[i] = figure,
            None if self.stage.sprites.len() < stage::MAX_SPRITES => {
                self.stage.sprites.push(figure);
            }
            None => {}
        }
    }

    /// `LLdchr` / `RLdchr`: a sprite on one side; a lone centre sprite
    /// moves to the other.
    fn side_sprite(&mut self, name: &str, character: i32, x: i32) {
        if self.stage.sprites.len() == 1 && self.stage.sprites[0].x == CENTRE {
            self.stage.sprites[0].x = -x;
        }
        self.put_sprite(name, character, x, 0, true);
    }

    /// `Putmes` (`0x1001fe20`).
    fn show_message(&mut self, vm: &Machine) -> Flow {
        let prepared = std::mem::take(&mut self.prepared);
        let voice = prepared.voice.filter(|_| self.ini.voice_on(self.character));
        if let Some(v) = &voice {
            self.play_voice(v);
            self.lip = self.lip_sync.then(Lip::default);
        } else {
            self.lip = None;
        }
        let color = self.ini.text_color(self.character);
        let m = Message::new(
            &mut self.font,
            self.art.as_ref(),
            &self.look,
            &self.speaker,
            self.character,
            &prepared.text,
            color,
            voice.clone(),
        );
        self.history.push(Entry {
            speaker: (!self.speaker.is_empty()).then(|| self.speaker.clone()),
            text: prepared.text,
            voice,
            character: Some(self.character),
            choice: false,
        });
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.message = Some(m);
        self.window_shown = true;
        self.end_wait = 0;
        // Skipping read text only: the machine knows whether it was read.
        let _ = vm;
        self.mode = Mode::Message;
        Flow::Wait
    }

    /// `func_Setsel` (`0x10018b20`): the texts and their numbers.
    fn choice(&mut self, args: &[Value]) -> Flow {
        let mut texts = Vec::new();
        let mut numbers = Vec::new();
        for a in args {
            match a {
                Value::Str(s) => texts.push(s.clone()),
                Value::Int(n) => numbers.push(*n),
                Value::Ref(_) => {}
            }
        }
        let items: Vec<Item> = (texts.into_iter().zip(numbers))
            .map(|(text, number)| Item {
                picked_before: self.picked(number),
                text,
                number,
            })
            .collect();
        if items.is_empty() {
            return Flow::Continue;
        }
        self.skipping = false;
        self.mode = Mode::Choice { items, hover: None };
        Flow::Wait
    }

    fn picked(&self, number: i32) -> bool {
        let n = CHOICE_FLAGS.wrapping_add_signed(number);
        self.flags.flag(n) || self.store.system.flag(n)
    }

    /// `Ending`: sets the game as finished and rolls the staff cards over
    /// the heroine's pictures (`FUN_10002980`): each two cards one of
    /// `ED01` to `ED06`, then `ED07` and `ED08` alone, to `KOIYORI`.
    fn ending(&mut self, args: &[Value]) -> Flow {
        let (set, heroine) = match args {
            [a, b, ..] => (a.int() == 1, b.int()),
            [b] => (false, b.int()),
            [] => (false, 0),
        };
        if set {
            self.store.system.set_system(0, true);
        }
        let Some(name) = HEROINES.get(heroine as usize) else {
            return Flow::Continue;
        };
        let picture = |n: u32| format!("SYSDAT/{name}ED{n:02}.CGD");
        let mut steps = (0..STAFF_CARDS)
            .map(|i| EndingStep {
                picture: Some(picture(i / 2 + 1)),
                staff: Some(format!("SYSDAT/staff{:02}.CHR", i + 1)),
                ms: ENDING_MS,
            })
            .collect::<Vec<_>>();
        for n in [7, 8] {
            steps.push(EndingStep {
                picture: Some(picture(n)),
                staff: None,
                ms: ENDING_MS,
            });
        }
        if let Some(last) = steps.last_mut() {
            last.ms += ENDING_HOLD_MS;
        }
        // Bit 1 (`+0x12f4`): the staff roll was seen through once.
        let skippable = self.store.system.system(1);
        self.skipping = false;
        self.window_shown = false;
        self.message = None;
        self.manpu.iter_mut().for_each(|a| *a = None);
        self.stage = Stage::default();
        self.shown = Stage::default();
        self.repaint();
        self.shown_canvas.clear(Color::BLACK);
        self.stop_all();
        self.play_music(ENDING_SONG, 0);
        self.ending_step(&steps[0]);
        self.mode = Mode::Ending {
            steps,
            at: 0,
            start: self.frame,
            skippable,
            closing: false,
        };
        Flow::Wait
    }

    /// Cross-fades to one step of the staff roll.
    fn ending_step(&mut self, step: &EndingStep) {
        let old = self.shown_canvas.clone();
        let mut new = old.clone();
        new.clear(Color::BLACK);
        for path in [&step.picture, &step.staff].into_iter().flatten() {
            if let Some(p) = self.assets.picture(path) {
                new.draw(&p.sprite, p.x, p.y, 255);
            }
        }
        self.shown_canvas = new.clone();
        self.wipe = Some(Wipe::new(
            Kind::Cross,
            old,
            new,
            self.frame,
            ENDING_CROSS_MS,
        ));
    }

    /// The end of the staff roll (state 0x5a): to black with the song.
    fn ending_close(&mut self) {
        let old = self.shown_canvas.clone();
        self.shown_canvas.clear(Color::BLACK);
        let new = self.shown_canvas.clone();
        self.wipe = Some(Wipe::new(
            Kind::ToColor(Color::BLACK),
            old,
            new,
            self.frame,
            ENDING_OUT_MS,
        ));
        self.stop_music(ENDING_OUT_MS as i32);
    }

    /// `func_Movie`: plays `name` unless skipping.
    fn movie(&mut self, name: &str) -> Flow {
        if self.skipping {
            return Flow::Continue;
        }
        match Movie::open(&self.root, name) {
            Ok(mut m) => {
                let volume = self.channel_volume(CHANNEL_MOVIE);
                m.start(self.mixer.as_ref(), CHANNEL_MOVIE, volume, self.frame);
                self.movie = Some(m);
                self.window_shown = false;
                self.mode = Mode::Movie;
                Flow::Wait
            }
            Err(e) => {
                eprintln!("{e}");
                Flow::Continue
            }
        }
    }

    /// Shows `path` alone through `kind` over `ms`.
    fn present(&mut self, path: Option<&str>, kind: Kind, ms: u32) {
        let old = self.shown_canvas.clone();
        self.stage = Stage {
            base: path.map(|p| {
                Base::Background(Placed {
                    path: p.to_string(),
                    x: 0,
                    y: 0,
                })
            }),
            ..Stage::default()
        };
        self.shown = self.stage.clone();
        self.repaint();
        if let Kind::ToColor(c) = kind {
            self.shown_canvas.clear(c);
        }
        let new = self.shown_canvas.clone();
        self.wipe = Some(Wipe::new(kind, old, new, self.frame, ms));
    }

    /// Whether the game was finished: system bit 0 (`+0x12f4`).
    fn finished(&self) -> bool {
        self.store.system.system(0)
    }

    fn has_saves(&self) -> bool {
        (self.saves_dir.as_ref()).is_some_and(|dir| {
            vnr_core::saves::Slots::new(dir.clone())
                .summaries()
                .iter()
                .any(Option::is_some)
        })
    }

    /// The logo (state 0x109).
    fn logo(&mut self) {
        self.present(
            Some(title::LOGO),
            Kind::FromColor(Color::BLACK),
            title::FADE_MS,
        );
        if self.finished() {
            let clip = self.assets.sound(title::LOGO_VOICE, false);
            self.play(CHANNEL_VOICE, clip);
        }
        self.mode = Mode::Logo {
            phase: LogoPhase::In,
            since: self.frame,
        };
    }

    /// `maintitle.BGD` and the title's music (`FUN_10022350`, step 0).
    fn cover(&mut self) {
        if self.title_art.is_none() {
            self.title_art = title::Art::load(&mut self.assets);
        }
        if self.music.as_deref() != Some(title::MUSIC) {
            self.play_music(title::MUSIC, 0);
        }
        self.present(
            Some(title::COVER),
            Kind::FromColor(Color::BLACK),
            title::FADE_MS,
        );
        self.mode = Mode::Cover;
    }

    /// `title.BGD` and the menu.
    fn title_menu(&mut self) {
        self.present(Some(title::TITLE), Kind::Cross, title::CROSS_MS);
        self.mode = Mode::Menu(Menu::main(self.has_saves(), self.extras_open()));
    }

    /// おたのしみ is on the title: the game was finished, or the extras
    /// are unlocked.
    fn extras_open(&self) -> bool {
        self.finished() || self.player.unlock_all
    }

    /// An extra was picked (title states 0x14 and 100): the music fades
    /// out in 500 ms and the screen to black in a second, then `screen`
    /// opens.
    fn leave_title(&mut self, screen: omake::Screen) {
        self.stop_music(EXTRAS_MUSIC_FADE_MS);
        self.present(None, Kind::ToColor(Color::BLACK), title::FADE_MS);
        self.mode = Mode::Extras;
        self.omake_next = Some(Next::Open(screen));
    }

    /// Draws the extras' screen, or the CG it shows.
    fn draw_omake(&mut self, canvas: &mut Canvas) {
        let Some(o) = &self.omake else {
            return;
        };
        if let Some(name) = o.view_name() {
            canvas.clear(Color::BLACK);
            if let Some(p) = self.assets.picture(&format!("EVDATA/{name}.CGD")) {
                canvas.draw(&p.sprite, p.x, p.y, 255);
            }
        } else if let Some(art) = &mut self.omake_art {
            o.draw(canvas, art);
        }
    }

    /// The extras' screen as it is now.
    fn omake_canvas(&mut self) -> Canvas {
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        canvas.clear(Color::BLACK);
        self.draw_omake(&mut canvas);
        canvas
    }

    /// The extras' screen goes to black in a second, then `next`.
    fn close_omake(&mut self, next: Next) {
        let old = self.omake_canvas();
        let mut black = Canvas::new(stage::WIDTH, stage::HEIGHT);
        black.clear(Color::BLACK);
        self.omake = None;
        self.wipe = Some(Wipe::new(
            Kind::ToColor(Color::BLACK),
            old,
            black,
            self.frame,
            title::FADE_MS,
        ));
        self.omake_next = Some(next);
    }

    /// The option screen as it is now.
    fn setup_canvas(&mut self) -> Canvas {
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        if let (Some(s), Some(art)) = (&self.setup, &self.setup_art) {
            s.draw(&mut canvas, art, &self.player, self.ini.wipe_ms() as i32);
        }
        canvas
    }

    /// The engine's clock for the manga symbols, in ms.
    fn now(&self) -> u64 {
        self.frame * 1000 / FPS as u64
    }

    /// `func_Manpu` (`0x10021810`).
    fn manpu(&mut self, args: &[Value]) -> Flow {
        let order = int(args, 0);
        if order != Some(0) && !self.ini.manpu() {
            return Flow::Continue;
        }
        let now = self.now();
        if let Some(name) = string(args, 0) {
            // Load: name, mode, [slot], [sequence], [x], [y].
            let slot = int(args, 2).unwrap_or(0).clamp(0, 7) as usize;
            let mode = int(args, 1).unwrap_or(0);
            let Some(mut anim) = Anim::load(&mut self.assets, name) else {
                self.manpu[slot] = None;
                return Flow::Continue;
            };
            anim.x = int(args, 4).unwrap_or(0);
            anim.y = -int(args, 5).unwrap_or(0);
            if mode == 1 {
                // Plays the sequence and waits for it to rest.
                anim.start(int(args, 3).unwrap_or(0), now);
                self.manpu[slot] = Some(anim);
                return self.manpu_wait(slot, None);
            }
            self.manpu[slot] = Some(anim);
            return Flow::Continue;
        }
        let slot = int(args, 1).unwrap_or(0).clamp(0, 7) as usize;
        match order.unwrap_or(0) {
            0 => self.manpu[slot] = None,
            2 => {
                if let Some(a) = &mut self.manpu[slot] {
                    a.x = int(args, 2).unwrap_or(0);
                    a.y = -int(args, 3).unwrap_or(0);
                }
            }
            3 => {
                if let Some(a) = &mut self.manpu[slot] {
                    if let Some(x) = int(args, 3) {
                        a.x = x;
                    }
                    if let Some(y) = int(args, 4) {
                        a.y = -y;
                    }
                    if !a.start(int(args, 2).unwrap_or(0), now) {
                        eprintln!("Manpu don't Start.");
                    }
                }
            }
            4 => return self.manpu_wait(slot, Some(int(args, 2).unwrap_or(0))),
            5 => return self.manpu_wait(slot, None),
            _ => {}
        }
        Flow::Continue
    }

    /// Waits for slot `slot` to rest, then changes it to `change` or
    /// takes it away.
    fn manpu_wait(&mut self, slot: usize, change: Option<i32>) -> Flow {
        if self.manpu[slot].is_none() {
            return Flow::Continue;
        }
        if self.manpu_done(slot, change) {
            return Flow::Continue;
        }
        self.mode = Mode::Manpu { slot, change };
        Flow::Wait
    }

    /// One try of the wait of [`Engine::manpu_wait`]; skipping ends it.
    fn manpu_done(&mut self, slot: usize, change: Option<i32>) -> bool {
        let now = self.now();
        let skip = self.skipping;
        let Some(a) = &mut self.manpu[slot] else {
            return true;
        };
        match change {
            Some(seq) => {
                if a.change_at_rest(seq, now) {
                    return true;
                }
                if skip {
                    a.start(seq, now);
                    return true;
                }
                false
            }
            None => {
                if a.stop_at_rest() || skip {
                    self.manpu[slot] = None;
                    return true;
                }
                false
            }
        }
    }

    /// Keeps the game's flags in the system's (saved, loaded, ended).
    fn keep_flags(&mut self) {
        if self.replaying {
            return;
        }
        self.store.system.merge(&self.flags);
    }

    fn report(&mut self, name: &str) {
        if !self.unknown.iter().any(|n| n == name) {
            eprintln!("MainSystem: command {name} is not implemented");
            self.unknown.push(name.to_string());
        }
    }

    /// The text with the hero's names in place (`FUN_10008b00`).
    fn names_in(text: &str) -> String {
        text.replace("*1", FAMILY_NAME).replace("*2", GIVEN_NAME)
    }
}

/// The input of the original's own screens (the extras, the options).
fn screen_input(events: &[InputEvent]) -> omake::Input {
    let mut input = omake::Input::default();
    for event in events {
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
            InputEvent::KeyDown(Key::Up) => input.dir = Some(omake::Dir::Up),
            InputEvent::KeyDown(Key::Down) => input.dir = Some(omake::Dir::Down),
            InputEvent::KeyDown(Key::Left) => input.dir = Some(omake::Dir::Left),
            InputEvent::KeyDown(Key::Right) => input.dir = Some(omake::Dir::Right),
            _ => {}
        }
    }
    input
}

fn int(args: &[Value], i: usize) -> Option<i32> {
    match args.get(i) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    }
}

fn string(args: &[Value], i: usize) -> Option<&str> {
    args.get(i).and_then(Value::as_str)
}

impl Host for Engine {
    fn call(&mut self, vm: &mut Machine, name: &str, args: &[Value]) -> Flow {
        match name {
            "chr_set" => {
                self.character = int(args, 0).unwrap_or(0);
                self.speaker = string(args, 1).unwrap_or_default().to_string();
                self.lip_sync = int(args, 2) != Some(1);
                Flow::Continue
            }
            "Setmes" => {
                let text = Self::names_in(string(args, 0).unwrap_or_default());
                // With the default names voice 1 says them.
                let voice = string(args, 1)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string);
                self.prepared = Prepared { text, voice };
                Flow::Continue
            }
            "Putmes" => self.show_message(vm),
            "Setsel" => self.choice(args),
            "Ldbg" => {
                let name = string(args, 0).unwrap_or("NOBG");
                let mut path = format!("BGDATA/{name}.BGD");
                if !self.assets.has(&path) {
                    self.assets.report(&path, "missing, NOBG shown");
                    path = "BGDATA/NOBG.BGD".into();
                }
                self.stage.base = Some(Base::Background(Placed { path, x: 0, y: 0 }));
                self.stage.clear_sprites();
                self.stage.tint = int(args, 1).unwrap_or(0);
                Flow::Continue
            }
            "Ldev" => {
                let name = string(args, 0).unwrap_or("BLACK");
                let path = self.event_path(name);
                self.stage.base = Some(Base::Event(Placed { path, x: 0, y: 0 }));
                self.stage.clear_sprites();
                if let Some(n) = int(args, 1) {
                    self.flags
                        .set_flag(PICTURE_FLAGS.wrapping_add_signed(n), true);
                }
                Flow::Continue
            }
            "Ldchr" => {
                let name = string(args, 0).unwrap_or_default().to_string();
                let character = int(args, 1).unwrap_or(0);
                let x = int(args, 2).unwrap_or(0);
                let y = int(args, 3).unwrap_or(0);
                let keep = int(args, 4) == Some(1);
                self.put_sprite(&name, character, x, y, !keep);
                Flow::Continue
            }
            "LLdchr" | "RLdchr" => {
                let file = string(args, 0).unwrap_or_default().to_string();
                let character = int(args, 1).unwrap_or(0);
                let x = if name == "LLdchr" { LEFT } else { RIGHT };
                self.side_sprite(&file, character, x);
                Flow::Continue
            }
            "Cch" | "Lch" | "Rch" => {
                let x = match name {
                    "Lch" => LEFT,
                    "Rch" => RIGHT,
                    _ => CENTRE,
                };
                let file = string(args, 0).unwrap_or_default().to_string();
                let character = int(args, 1).unwrap_or(0);
                self.put_sprite(&file, character, x, 0, true);
                Flow::Continue
            }
            "Ccc" => {
                self.stage.clear_sprites();
                Flow::Continue
            }
            "Fade" => self.fade(int(args, 0).unwrap_or(4), int(args, 1)),
            "Playbgm" => {
                match int(args, 0).unwrap_or(0) {
                    0 | 3 => {
                        let ms = int(args, 1).unwrap_or(1000);
                        self.stop_music(ms);
                    }
                    mode @ (1 | 2) => match args.get(1) {
                        Some(Value::Str(name)) => {
                            let fade = if mode == 1 {
                                int(args, 2).unwrap_or(1000)
                            } else {
                                0
                            };
                            let name = name.clone();
                            self.play_music(&name, fade);
                        }
                        _ => self.report("Playbgm (a track number)"),
                    },
                    _ => self.report("Playbgm (mode)"),
                }
                Flow::Continue
            }
            "Playse" => {
                let channel = CHANNEL_SOUND + (int(args, 0).unwrap_or(0).clamp(0, 3) as usize);
                match int(args, 1).unwrap_or(0) {
                    0 => self.stop(channel),
                    mode @ (1 | 2) => {
                        if !(self.skipping && mode == 1)
                            && let Some(file) = string(args, 2)
                        {
                            let clip = self.assets.sound(&format!("SEDATA/{file}.ogg"), mode == 2);
                            self.play(channel, clip);
                        }
                    }
                    3 => self.fade_out(channel, int(args, 2).unwrap_or(2000)),
                    _ => {}
                }
                Flow::Continue
            }
            "Wait" => {
                if self.skipping {
                    return Flow::Continue;
                }
                let ms = int(args, 0).unwrap_or(0).max(0) as u64;
                self.mode = Mode::Wait {
                    until: self.frame + ms * FPS as u64 / 1000,
                };
                Flow::Wait
            }
            "EVScr" => {
                let steps = int(args, 2).unwrap_or(0);
                if steps <= 0 {
                    return Flow::Continue;
                }
                self.window_shown = false;
                self.mode = Mode::Scroll {
                    dx: int(args, 0).unwrap_or(0),
                    dy: int(args, 1).unwrap_or(0),
                    steps,
                    done: 0,
                    ms: int(args, 3).unwrap_or(100).max(1) as u64,
                    start: self.frame,
                };
                Flow::Wait
            }
            "Setflag" | "Resetflag" => {
                if let Some(n) = int(args, 0)
                    && n >= 0
                {
                    self.flags.set_flag(n as u32, name == "Setflag");
                }
                Flow::Continue
            }
            "Getflag" => {
                let on = int(args, 0).is_some_and(|n| n >= 0 && self.flags.flag(n as u32));
                vm.set_system(FLAG_RESULT, i32::from(on));
                Flow::Continue
            }
            "Setsysbit" => {
                if let Some(n) = int(args, 0)
                    && n >= 0
                {
                    let on = int(args, 1).unwrap_or(1) != 0;
                    self.flags.set_system(n as u32, on);
                }
                Flow::Continue
            }
            "Getsysbit" => {
                let on = int(args, 0).is_some_and(|n| {
                    n >= 0 && (self.flags.system(n as u32) || self.store.system.system(n as u32))
                });
                vm.set_system(FLAG_RESULT, i32::from(on));
                Flow::Continue
            }
            "Setrcflag" => {
                if let Some(n) = int(args, 0) {
                    self.flags
                        .set_flag(PICTURE_FLAGS.wrapping_add_signed(n), true);
                }
                Flow::Continue
            }
            "Change" => {
                let to = string(args, 0).unwrap_or_default();
                let to = to.split(',').next().unwrap_or_default().to_string();
                self.chapter = to.clone();
                Flow::Change(to)
            }
            "Ending" => self.ending(args),
            "BgdXY" => Flow::Continue,
            "Manpu" => self.manpu(args),
            "Movie" => self.movie(string(args, 0).unwrap_or_default()),
            "Scroll" => {
                self.report(name);
                Flow::Continue
            }
            _ => {
                self.report(name);
                Flow::Continue
            }
        }
    }
}

type MsMod = ModEntry<serde::de::IgnoredAny>;

/// VNRevival's options for the game, kept as `options.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct GameOptions {
    translation: Option<String>,
    /// The original's settings changed in VNRevival, as `GAME.INI` keys.
    settings: std::collections::BTreeMap<String, i32>,
}

impl GameOptions {
    fn load(dir: &Path) -> Self {
        std::fs::read(dir.join("options.json"))
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default()
    }

    fn store(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(dir.join("options.json"), json)
    }
}

/// The running game.
pub struct Game {
    title: String,
    vm: Machine,
    engine: Engine,
    /// The scripts with their original texts.
    original: Arc<Library>,
    game_options: GameOptions,
    mods_dir: Option<PathBuf>,
    mods: Vec<MsMod>,
}

fn load_font(player: &PlayerSettings) -> Result<Font, BackendError> {
    Ok(player
        .game_font
        .load(FontFamily::Gothic)
        .map_err(|e| format!("no font for the game's text: {e}"))?)
}

impl Game {
    pub fn new(root: &Path, title: String) -> Result<Self, BackendError> {
        let library = crate::library(root)?;
        let mut assets = Assets::open(root)?;
        let ini = Ini::load(root);
        let player = PlayerSettings::default();
        let font = load_font(&player)?;
        let art = Art::load(&mut assets);
        let mut shown_canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        shown_canvas.clear(Color::BLACK);
        let engine = Engine {
            root: root.to_path_buf(),
            assets,
            ini,
            font,
            art,
            look: Look::new(&player),
            player,
            mixer: None,
            frame: 0,
            mode: Mode::Running,
            event: None,
            saves_dir: None,
            original_title: false,
            credits_seen: false,
            replaying: false,
            title_art: None,
            omake: None,
            omake_art: None,
            omake_next: None,
            omake_return: false,
            setup: None,
            setup_art: None,
            setup_wipe: None,
            changed_settings: None,
            stage: Stage::default(),
            shown: Stage::default(),
            shown_canvas,
            wipe: None,
            mouths: Vec::new(),
            lip: None,
            character: 0,
            speaker: String::new(),
            lip_sync: true,
            prepared: Prepared::default(),
            message: None,
            window_shown: false,
            window_hidden: false,
            hover: None,
            pointer: (0, 0),
            chapter: String::new(),
            music: None,
            manpu: vec![None; manpu::SLOTS],
            movie: None,
            movie_scene: false,
            backlog: None,
            backlog_art: None,
            overlay: false,
            pen: Pen::default(),
            music_player: 0,
            skipping: false,
            auto: false,
            end_wait: 0,
            clicked: false,
            history: Vec::new(),
            unknown: Vec::new(),
            flags: Flags::default(),
            store: Store::default(),
        };
        Ok(Self {
            title,
            original: library.clone(),
            vm: Machine::new(library),
            engine,
            game_options: GameOptions::default(),
            mods_dir: None,
            mods: Vec::new(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.engine.root
    }

    /// Where VNRevival keeps this game's saves, and what the game keeps
    /// across playthroughs (the first time from the original's `SAVE`).
    pub fn set_saves_dir(&mut self, dir: Option<PathBuf>) {
        self.engine.saves_dir.clone_from(&dir);
        let Some(dir) = dir else { return };
        self.engine.store = Store::open(dir.clone(), &self.engine.root);
        self.vm.read = self.engine.store.read.clone();
        self.game_options = GameOptions::load(&dir);
        for (key, &value) in &self.game_options.settings {
            self.engine.ini.set(key, value);
        }
        self.load_translation();
    }

    pub fn set_mods_dir(&mut self, dir: Option<PathBuf>) {
        self.mods = dir.as_deref().map(mods::list).unwrap_or_default();
        self.mods_dir = dir;
        self.load_translation();
    }

    /// A choice waits for the player.
    pub fn on_choice(&self) -> bool {
        matches!(self.engine.mode, Mode::Choice { .. })
    }

    /// The message on screen, if one waits.
    pub fn message_text(&self) -> Option<&str> {
        (self.engine.mode == Mode::Message)
            .then(|| self.engine.message.as_ref().map(|m| m.text.as_str()))
            .flatten()
    }

    /// The running script.
    pub fn script(&self) -> &str {
        self.vm.script_name()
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

    fn use_translation(&mut self, id: Option<&str>) -> Result<(), String> {
        let library = match id {
            Some(id) => {
                let dir = self.mods_dir.as_deref().ok_or("there is no mods folder")?;
                if !self.mods.iter().any(|m| m.id == id) {
                    return Err(format!("there is no mod {id} in {}", dir.display()));
                }
                let (translation, issues) = Translation::load_dir(&mods::text_dir(&dir.join(id)))
                    .map_err(|e| e.to_string())?;
                mods::report(id, &issues);
                let (library, issues) = self.original.translated_by(&translation);
                mods::report(id, &issues);
                Arc::new(library)
            }
            None => self.original.clone(),
        };
        self.vm.set_library(library);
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

    /// A new game (`FUN_1000f4d0`, state 0xa0): the system's flags, then
    /// `init.scr`.
    fn new_game(&mut self) {
        self.reset();
        self.engine.flags = Flags::default();
        let system = self.engine.store.system.clone();
        self.engine.flags.merge(&system);
        self.vm.reset();
        self.vm.load(INIT);
        self.engine.mode = Mode::Running;
    }

    /// Nothing on screen, nothing playing.
    fn reset(&mut self) {
        let e = &mut self.engine;
        e.stop_all();
        e.music = None;
        e.message = None;
        e.window_shown = false;
        e.wipe = None;
        e.stage = Stage::default();
        e.shown = Stage::default();
        e.repaint();
        e.chapter.clear();
        e.history.clear();
        e.event = None;
        e.prepared = Prepared::default();
        e.speaker.clear();
        e.character = 0;
        e.manpu.iter_mut().for_each(|a| *a = None);
        e.movie = None;
        e.movie_scene = false;
        e.backlog = None;
        e.omake = None;
        e.omake_next = None;
        e.setup = None;
        e.setup_wipe = None;
    }

    /// The game is over (state 0xe6): what it found is kept, and the
    /// player is back at the menu.
    fn game_over(&mut self) {
        self.engine.keep_flags();
        self.engine.flags.end_game();
        self.store();
        self.reset();
        if self.engine.replaying && std::mem::take(&mut self.engine.omake_return) {
            // Back to the recollection mode (`0x10010036`).
            self.engine.replaying = false;
            self.engine.mode = Mode::Extras;
            self.engine.omake_next = Some(Next::Open(omake::Screen::Scenes));
        } else if self.engine.replaying {
            self.engine.replaying = false;
            self.engine.mode = Mode::Paused;
            self.engine.event = Some(SessionEvent::ToMenu);
        } else if self.engine.original_title {
            // After the staff roll the original goes back to the logo
            // (state 0x109).
            if std::mem::take(&mut self.engine.credits_seen) {
                self.engine.logo();
            } else {
                self.engine.cover();
            }
        } else {
            self.engine.mode = Mode::Paused;
            self.engine.event = Some(SessionEvent::ToMenu);
        }
    }

    /// The player picked `item` of the title.
    fn pick_title(&mut self, item: TitleItem) {
        if item == TitleItem::Options {
            self.open_setup();
            return;
        }
        let e = &mut self.engine;
        match item {
            TitleItem::Start => {
                e.replaying = false;
                e.stop_music(title::FADE_MS as i32);
                self.new_game();
                let e = &mut self.engine;
                e.present(None, Kind::ToColor(Color::BLACK), 0);
                e.wipe = None;
            }
            TitleItem::Load => e.event = Some(SessionEvent::OpenLoad),
            TitleItem::Options => {}
            TitleItem::Extras => e.mode = Mode::Menu(Menu::extras()),
            TitleItem::Gallery => e.leave_title(omake::Screen::Gallery),
            TitleItem::Music => e.leave_title(omake::Screen::Music),
            TitleItem::Scenes => e.leave_title(omake::Screen::Scenes),
            TitleItem::Back => {
                e.mode = Mode::Menu(Menu::main(e.has_saves(), e.extras_open()));
            }
            TitleItem::Exit => e.event = Some(SessionEvent::Exit),
        }
    }

    fn store(&mut self) {
        self.engine.store.read.clone_from(&self.vm.read);
        if let Err(e) = self.engine.store.store() {
            eprintln!("could not save what the game keeps: {e}");
        }
    }

    fn resume(&mut self) {
        self.engine.mode = Mode::Running;
        self.vm.resumed();
    }

    /// Reads this frame's input.
    fn input(&mut self, frame: &Frame<'_>) {
        let e = &mut self.engine;
        e.clicked = false;
        if e.mode == Mode::Extras {
            self.omake_input(frame);
            return;
        }
        let mut advance = false;
        let mut pick: Option<usize> = None;
        let mut title_pick: Option<usize> = None;
        let mut moved: Option<i32> = None;
        let mut mouse_moved = false;
        let mut open_setup = false;
        for event in frame.input {
            match event {
                InputEvent::KeyDown(Key::Control) => e.skipping = true,
                InputEvent::KeyUp(Key::Control) => e.skipping = false,
                InputEvent::MouseMove { x, y } => {
                    e.pointer = (*x, *y);
                    mouse_moved = true;
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    e.pointer = (*x, *y);
                    if let Mode::Menu(menu) = &e.mode {
                        if e.wipe.is_none() {
                            title_pick = menu.at(*x, *y).or(title_pick);
                        }
                        continue;
                    }
                    if let Mode::Choice { items, .. } = &e.mode {
                        pick = choice_at(items, *x, *y).or(pick);
                        continue;
                    }
                    if e.window_hidden {
                        e.window_hidden = false;
                        continue;
                    }
                    let button = (e.window_shown && e.mode == Mode::Message)
                        .then(|| message::button_at(*x, *y))
                        .flatten();
                    match button {
                        Some(Button::History) => e.event = Some(SessionEvent::OpenHistory),
                        Some(Button::Skip) => e.skipping = !e.skipping,
                        Some(Button::Auto) => e.event = Some(SessionEvent::ToggleAuto),
                        Some(Button::Options) => open_setup = true,
                        Some(Button::Hide) => e.window_hidden = true,
                        None => advance = true,
                    }
                }
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                } => {
                    if e.mode == Mode::Message {
                        e.window_hidden = !e.window_hidden;
                    }
                }
                InputEvent::KeyDown(Key::Enter | Key::Space) => match &e.mode {
                    Mode::Choice { hover: Some(h), .. } => pick = Some(*h),
                    Mode::Menu(m) if e.wipe.is_none() => title_pick = m.hover.or(title_pick),
                    _ if e.window_hidden => e.window_hidden = false,
                    _ => advance = true,
                },
                InputEvent::KeyDown(Key::Escape) if matches!(&e.mode, Mode::Menu(m) if !m.is_main()) =>
                {
                    title_pick = Some(3);
                }
                InputEvent::KeyDown(Key::Up) => moved = Some(-1),
                InputEvent::KeyDown(Key::Down) => moved = Some(1),
                InputEvent::Wheel(n) if *n > 0 => {
                    if !matches!(e.mode, Mode::Choice { .. }) {
                        e.event = Some(SessionEvent::OpenHistory);
                    } else {
                        moved = Some(-1);
                    }
                }
                InputEvent::Wheel(n) if *n < 0 => match e.mode {
                    Mode::Choice { .. } => moved = Some(1),
                    _ => advance = true,
                },
                _ => {}
            }
        }
        if e.mode != Mode::Message || !e.window_shown {
            e.hover = None;
        } else {
            e.hover = message::button_at(e.pointer.0, e.pointer.1);
        }
        if let Mode::Menu(menu) = &mut e.mode {
            if let Some(d) = moved {
                menu.hover = menu.step(d);
            } else if mouse_moved {
                menu.hover = menu.at(e.pointer.0, e.pointer.1);
            }
        }
        if let Mode::Choice { items, hover } = &mut e.mode {
            let n = items.len() as i32;
            if let Some(d) = moved {
                *hover = Some(match *hover {
                    Some(h) => (h as i32 + d).rem_euclid(n) as usize,
                    None if d > 0 => 0,
                    None => (n - 1) as usize,
                });
            } else if mouse_moved {
                *hover = choice_at(items, e.pointer.0, e.pointer.1);
            }
        }
        e.clicked = advance && !e.window_hidden;
        if open_setup {
            self.open_setup();
            return;
        }
        if let Some(i) = pick {
            self.pick(i);
        }
        if let Some(i) = title_pick
            && let Mode::Menu(menu) = &self.engine.mode
            && let Some(&item) = menu.items.get(i)
        {
            self.pick_title(item);
        }
    }

    /// Opens `screen` of the original's extras, fading in from black in a
    /// second (state 1 of each).
    fn open_omake(&mut self, screen: omake::Screen) {
        let e = &mut self.engine;
        let all = e.player.unlock_all;
        let hair = e.ini.hair();
        let seen = |n: u32| {
            let f = PICTURE_FLAGS + n;
            all || e.store.system.flag(f) || e.flags.flag(f)
        };
        let o = match screen {
            omake::Screen::Gallery => Omake::gallery(seen, hair),
            omake::Screen::Music => Omake::music(),
            omake::Screen::Scenes => {
                let heroines = (0..gallery::SCENE_HEROINES.len() as u32)
                    .map(|i| all || e.store.system.system(100 + i))
                    .collect();
                let open = SCENES.iter().map(|s| seen(s.flag)).collect();
                Omake::scenes(heroines, open, hair)
            }
        };
        if e.omake_art.as_ref().is_none_or(|a| a.screen() != screen) {
            e.omake_art = Some(omake::Art::load(&mut e.assets, screen));
        }
        e.omake = Some(o);
        let new = e.omake_canvas();
        let mut black = Canvas::new(stage::WIDTH, stage::HEIGHT);
        black.clear(Color::BLACK);
        e.wipe = Some(Wipe::new(
            Kind::FromColor(Color::BLACK),
            black,
            new,
            e.frame,
            title::FADE_MS,
        ));
        e.mode = Mode::Extras;
    }

    /// The extras' frame: the player's input, once no fade is under way.
    fn omake_input(&mut self, frame: &Frame<'_>) {
        let input = screen_input(frame.input);
        let e = &mut self.engine;
        if let Some(p) = input.pointer {
            e.pointer = p;
        }
        if e.wipe.is_some() || e.omake_next.is_some() {
            return;
        }
        let now = e.now();
        let Some(o) = e.omake.as_mut() else {
            return;
        };
        let before = o.clone();
        let Some(cue) = o.input(input, now) else {
            return;
        };
        match cue {
            omake::Cue::Leave => {
                if before.screen == omake::Screen::Music {
                    e.stop_music(0);
                }
                e.close_omake(Next::Title);
            }
            omake::Cue::Cross => {
                // A CG opens or closes through a second's cross-fade
                // (states 0xb and 0xe).
                let after = e.omake.replace(before);
                let old = e.omake_canvas();
                e.omake = after;
                let new = e.omake_canvas();
                e.wipe = Some(Wipe::new(Kind::Cross, old, new, e.frame, title::FADE_MS));
            }
            omake::Cue::Replay(i) => e.close_omake(Next::Replay(i)),
            omake::Cue::Play(t) => e.play_music(TRACKS[t].0, 0),
            omake::Cue::Stop => e.stop_music(0),
        }
    }

    /// The fade of the extras is over: what comes next.
    fn omake_step(&mut self, next: Next) {
        match next {
            Next::Open(screen) => self.open_omake(screen),
            Next::Title => self.engine.cover(),
            Next::Replay(i) => {
                let script = SCENES[i].script;
                if let Err(err) = self.replay(script) {
                    eprintln!("{err}");
                    self.open_omake(omake::Screen::Scenes);
                    return;
                }
                self.engine.omake_return = true;
            }
        }
    }

    /// Sets `GAME.INI`'s `key`, kept in VNRevival's options.
    fn set_ini(&mut self, key: &str, value: i32) {
        self.engine.ini.set(key, value);
        self.game_options.settings.insert(key.to_string(), value);
        if key == "MANPU" && value == 0 {
            self.engine.manpu.iter_mut().for_each(|a| *a = None);
        }
        self.engine.apply_ducking();
        self.store_options();
    }

    fn store_options(&self) {
        if let Some(dir) = &self.engine.saves_dir
            && let Err(e) = self.game_options.store(dir)
        {
            eprintln!("could not save the game options: {e}");
        }
    }

    /// The screen as the game shows it now.
    fn game_canvas(&mut self) -> Canvas {
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        canvas.clear(Color::BLACK);
        self.draw(&mut canvas);
        canvas
    }

    /// Opens the option screen (state 0x118) over what is shown, through a
    /// second's cross-fade (state 1). The game waits under it.
    fn open_setup(&mut self) {
        let old = self.game_canvas();
        let e = &mut self.engine;
        e.skipping = false;
        e.hover = None;
        if e.setup_art.is_none() {
            e.setup_art = Some(setup::Art::load(&mut e.assets));
        }
        e.setup = Some(Setup::default());
        let new = e.setup_canvas();
        let wipe = Wipe::new(Kind::Cross, old, new, e.frame, title::FADE_MS);
        e.setup_wipe = Some((wipe, false));
    }

    /// The option screen's frame: its fades, or the player's input.
    fn setup_frame(&mut self, frame: &mut Frame<'_>) {
        let e = &mut self.engine;
        if let Some((wipe, closing)) = &e.setup_wipe {
            wipe.draw(frame.canvas, e.frame);
            if wipe.done(e.frame) {
                if *closing {
                    e.setup = None;
                }
                e.setup_wipe = None;
            }
            return;
        }
        let input = screen_input(frame.input);
        if let Some(p) = input.pointer {
            e.pointer = p;
        }
        let mut player = e.player.clone();
        let wipe = e.ini.wipe_ms() as i32;
        let cue = e
            .setup
            .as_mut()
            .and_then(|s| s.input(input, &mut player, wipe));
        match cue {
            Some(setup::Cue::Changed) => {
                self.apply(&player);
                self.engine.changed_settings = Some(player);
            }
            Some(setup::Cue::Wipe(ms)) => self.set_ini("CGWIPESPD", ms),
            Some(setup::Cue::Detail) => self.engine.event = Some(SessionEvent::OpenSettings),
            Some(setup::Cue::Leave) => {
                // Back where it was opened from, through a second's fade
                // (state 0x14).
                let e = &mut self.engine;
                let old = e.setup_canvas();
                let setup = e.setup.take();
                let new = self.game_canvas();
                let e = &mut self.engine;
                e.setup = setup;
                let wipe = Wipe::new(Kind::Cross, old, new, e.frame, title::FADE_MS);
                wipe.draw(frame.canvas, e.frame);
                e.setup_wipe = Some((wipe, true));
                return;
            }
            None => {}
        }
        let e = &mut self.engine;
        let canvas = e.setup_canvas();
        frame.canvas.blend_from(&canvas, 255);
    }

    /// Replays the scene of `script` as a game of its own (`+0x5d44`).
    fn replay(&mut self, script: &str) -> Result<(), String> {
        self.new_game();
        self.engine.replaying = true;
        self.engine.omake_return = false;
        self.vm.reset();
        if !self.vm.load(script) {
            self.engine.replaying = false;
            return Err(format!("the script of {script} is missing"));
        }
        Ok(())
    }

    /// The player picked option `i` of the choice.
    fn pick(&mut self, i: usize) {
        let Mode::Choice { items, .. } = &self.engine.mode else {
            return;
        };
        let Some(item) = items.get(i).cloned() else {
            return;
        };
        let e = &mut self.engine;
        e.flags
            .set_flag(CHOICE_FLAGS.wrapping_add_signed(item.number), true);
        e.store
            .system
            .set_flag(CHOICE_FLAGS.wrapping_add_signed(item.number), true);
        e.history.push(Entry {
            speaker: None,
            text: format!("→ {}", item.text),
            voice: None,
            character: None,
            choice: true,
        });
        self.vm.set_system(PICKED, i as i32);
        self.resume();
    }

    /// Moves the current wait on by one frame.
    fn tick(&mut self) {
        let ms = 1000 / FPS as u64;
        let e = &mut self.engine;
        let click = e.clicked;
        let skip = e.skipping && (e.player.skip_unread || self.vm.message_was_read());
        match e.mode.clone() {
            Mode::Message => {
                if e.window_hidden {
                    return;
                }
                let cps = e.player.chars_per_second();
                let voice = e.playing(CHANNEL_VOICE);
                let Some(m) = e.message.as_mut() else {
                    self.resume();
                    return;
                };
                let waiting = matches!(m.state, State::Page | State::End);
                if waiting {
                    e.end_wait += 1;
                } else {
                    e.end_wait = 0;
                }
                let auto = e.auto
                    && waiting
                    && e.end_wait >= e.player.auto_wait(m.len())
                    && !(e.player.wait_voice && voice);
                m.update(
                    message::Input {
                        advance: click,
                        skip,
                        auto,
                    },
                    cps,
                    ms,
                );
                if m.state == State::Done {
                    if !skip && !e.player.keep_voice {
                        e.stop(CHANNEL_VOICE);
                    }
                    e.lip = None;
                    self.resume();
                }
            }
            Mode::Wait { until } => {
                if click || e.skipping || e.frame >= until {
                    self.resume();
                }
            }
            Mode::Transition => {
                if e.skipping || e.wipe.as_ref().is_none_or(|w| w.done(e.frame)) {
                    e.wipe = None;
                    self.resume();
                }
            }
            Mode::Scroll {
                dx,
                dy,
                steps,
                done,
                ms: step_ms,
                start,
            } => {
                let due = if e.skipping {
                    steps
                } else {
                    let elapsed = (e.frame - start) * 1000 / FPS as u64;
                    ((elapsed / step_ms) as i32).min(steps)
                };
                if due > done {
                    let n = due - done;
                    for stage in [&mut e.stage, &mut e.shown] {
                        if let Some(Base::Event(p)) = &mut stage.base {
                            p.x += dx * n;
                            p.y += dy * n;
                        }
                    }
                    e.repaint();
                }
                if due >= steps {
                    self.resume();
                } else {
                    e.mode = Mode::Scroll {
                        dx,
                        dy,
                        steps,
                        done: due,
                        ms: step_ms,
                        start,
                    };
                }
            }
            Mode::Ending {
                steps,
                at,
                start,
                skippable,
                closing,
            } => {
                let faded = e.wipe.as_ref().is_none_or(|w| w.done(e.frame));
                if faded {
                    e.wipe = None;
                }
                if closing {
                    if faded {
                        e.store.system.set_system(1, true);
                        e.credits_seen = true;
                        self.resume();
                    }
                    return;
                }
                let elapsed = (e.frame - start) * 1000 / FPS as u64;
                if skippable && (click || e.skipping)
                    || elapsed >= steps[at].ms && at + 1 == steps.len()
                {
                    e.ending_close();
                    e.mode = Mode::Ending {
                        steps,
                        at,
                        start,
                        skippable,
                        closing: true,
                    };
                } else if elapsed >= steps[at].ms {
                    e.ending_step(&steps[at + 1]);
                    e.mode = Mode::Ending {
                        steps,
                        at: at + 1,
                        start: e.frame,
                        skippable,
                        closing,
                    };
                }
            }
            Mode::Logo { phase, since } => {
                let done = e.wipe.as_ref().is_none_or(|w| w.done(e.frame));
                if done {
                    e.wipe = None;
                }
                match phase {
                    LogoPhase::In if done => {
                        e.mode = Mode::Logo {
                            phase: LogoPhase::Hold,
                            since: e.frame,
                        };
                    }
                    LogoPhase::Hold => {
                        if e.playing(CHANNEL_VOICE) {
                            e.mode = Mode::Logo {
                                phase,
                                since: e.frame,
                            };
                        } else if click
                            || (e.frame - since) * 1000 / FPS as u64 >= title::LOGO_WAIT_MS
                        {
                            e.present(None, Kind::ToColor(Color::BLACK), title::FADE_MS);
                            e.mode = Mode::Logo {
                                phase: LogoPhase::Out,
                                since,
                            };
                        }
                    }
                    LogoPhase::Out if done => e.cover(),
                    _ => {}
                }
            }
            Mode::Cover => {
                if e.wipe.as_ref().is_some_and(|w| w.done(e.frame)) {
                    e.wipe = None;
                }
                if click {
                    e.title_menu();
                }
            }
            Mode::Menu(_) => {
                if e.wipe.as_ref().is_some_and(|w| w.done(e.frame)) {
                    e.wipe = None;
                }
            }
            Mode::Extras => {
                if e.wipe.as_ref().is_some_and(|w| !w.done(e.frame)) {
                    return;
                }
                e.wipe = None;
                let now = e.now();
                if let Some(o) = &mut e.omake {
                    o.tick(now);
                }
                if let Some(next) = e.omake_next.take() {
                    self.omake_step(next);
                }
            }
            Mode::Movie => {
                let going = (e.movie.as_mut())
                    .is_some_and(|m| m.advance(e.mixer.as_ref(), CHANNEL_MOVIE, e.frame));
                if !going || click || e.skipping {
                    e.stop(CHANNEL_MOVIE);
                    e.movie = None;
                    if std::mem::take(&mut e.movie_scene) {
                        e.mode = Mode::Paused;
                        e.event = Some(SessionEvent::ToMenu);
                    } else {
                        self.resume();
                    }
                }
            }
            Mode::Manpu { slot, change } => {
                if e.manpu_done(slot, change) {
                    self.resume();
                }
            }
            Mode::Running | Mode::Choice { .. } | Mode::Paused => {}
        }
    }

    /// Moves the manga symbols on.
    fn animate(&mut self) {
        let now = self.engine.now();
        for a in self.engine.manpu.iter_mut().flatten() {
            a.step(now);
        }
        let e = &mut self.engine;
        let speaking = e.playing(CHANNEL_VOICE);
        if let Some(lip) = &mut e.lip {
            if !speaking {
                lip.frame = 0;
            } else if lip.moved.is_none_or(|t| now >= t + MOUTH_MS) {
                lip.moved = Some(now);
                let level = (e.mixer.as_ref()).and_then(|m| m.peak(CHANNEL_VOICE, MOUTH_WINDOW));
                lip.frame = match level {
                    Some(l) if l > MOUTH_LEVEL => MOUTH_PATTERN[lip.step],
                    _ => 0,
                };
                lip.step = (lip.step + 1) % MOUTH_PATTERN.len();
            }
        }
    }

    /// Runs the machine until it waits.
    fn run(&mut self) {
        for _ in 0..8 {
            if self.engine.mode != Mode::Running {
                return;
            }
            match self.vm.run(&mut self.engine, STEP_BUDGET) {
                Stop::Wait => {}
                Stop::Budget => return,
                Stop::End => {
                    self.game_over();
                    return;
                }
            }
        }
    }

    /// The backlog's line for each entry of the history.
    fn backlog_lines(&self) -> Vec<backlog::Line> {
        let e = &self.engine;
        (e.history.iter())
            .map(|h| {
                // Saves made before `choice` was kept mark one by its arrow.
                let old_choice =
                    h.character.is_none() && h.speaker.is_none() && h.text.starts_with("→ ");
                if h.choice || old_choice {
                    return backlog::Line {
                        name: None,
                        text: h.text.trim_start_matches("→ ").to_string(),
                        color: Color::WHITE,
                        voice: None,
                    };
                }
                let named = match h.character {
                    Some(c) => c != backlog::NARRATOR,
                    None => h.speaker.is_some(),
                };
                backlog::Line {
                    name: named.then(|| h.speaker.clone().unwrap_or_default()),
                    text: h.text.clone(),
                    color: e.ini.text_color(h.character.unwrap_or(0)),
                    voice: h.voice.clone(),
                }
            })
            .collect()
    }

    /// Opens the original's backlog (state 200), unless high contrast asks
    /// for VNRevival's own history.
    fn open_backlog(&mut self) -> bool {
        let e = &self.engine;
        let at_text = matches!(e.mode, Mode::Message | Mode::Choice { .. });
        if !at_text || e.history.is_empty() || e.player.high_contrast {
            return false;
        }
        let lines = self.backlog_lines();
        let e = &mut self.engine;
        if e.backlog_art.is_none() {
            e.backlog_art = backlog::Art::load(&mut e.assets);
        }
        e.stop(CHANNEL_VOICE);
        e.backlog = Some(backlog::View::new(lines, e.look));
        true
    }

    /// The backlog's input (state 0xc9).
    fn backlog_input(&mut self, frame: &Frame<'_>) {
        let e = &mut self.engine;
        let Some(view) = e.backlog.as_mut() else {
            return;
        };
        let mut actions = Vec::new();
        for event in frame.input {
            let action = match event {
                InputEvent::MouseMove { x, y } => {
                    e.pointer = (*x, *y);
                    None
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    e.pointer = (*x, *y);
                    match backlog::button_at(*x, *y) {
                        Some(b) => Some(b.action()),
                        None => view.entry_at(&mut e.font, *x, *y).map(LogAction::Show),
                    }
                }
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                }
                | InputEvent::KeyDown(Key::Escape | Key::Backspace) => Some(LogAction::Close),
                InputEvent::Wheel(n) if *n > 1 => Some(LogAction::Page(-1)),
                InputEvent::Wheel(n) if *n > 0 => Some(LogAction::Move(-1)),
                InputEvent::Wheel(n) if *n < 0 => Some(LogAction::OnOrClose { page: *n < -1 }),
                InputEvent::KeyDown(Key::Up) => Some(LogAction::Move(-1)),
                InputEvent::KeyDown(Key::Down) => Some(LogAction::OnOrClose { page: false }),
                InputEvent::KeyDown(Key::PageUp | Key::Left) => Some(LogAction::Page(-1)),
                InputEvent::KeyDown(Key::PageDown | Key::Right) => Some(LogAction::Page(1)),
                InputEvent::KeyDown(Key::Enter | Key::Space) => Some(LogAction::Voice),
                _ => None,
            };
            actions.extend(action);
        }
        view.hover = backlog::button_at(e.pointer.0, e.pointer.1);
        for action in actions {
            let Some(view) = e.backlog.as_mut() else {
                break;
            };
            let mut voice = false;
            match action {
                LogAction::Move(n) => view.step(n),
                LogAction::Page(d) => {
                    let page = view.page(&mut e.font);
                    view.step(d * page);
                }
                LogAction::OnOrClose { .. } if view.at_last() => e.backlog = None,
                LogAction::OnOrClose { page } => {
                    let n = if page { view.page(&mut e.font) } else { 1 };
                    view.step(n);
                }
                LogAction::Show(i) => {
                    view.at = i;
                    voice = true;
                }
                LogAction::Voice => voice = true,
                LogAction::Close => {
                    e.backlog = None;
                    e.stop(CHANNEL_VOICE);
                }
            }
            let line = e.backlog.as_ref().map(|v| &v.lines[v.at]);
            if voice && let Some(v) = line.and_then(|l| l.voice.clone()) {
                e.stop(CHANNEL_VOICE);
                e.play_voice(&v);
            }
        }
    }

    /// Draws the frame again, as `update` last did.
    #[cfg(test)]
    fn draw_now(&mut self, canvas: &mut Canvas) {
        if self.engine.backlog.is_some() {
            self.draw_backlog(canvas);
        } else {
            self.draw(canvas);
        }
    }

    /// The scene, without the window, and the backlog over it.
    fn draw_backlog(&mut self, canvas: &mut Canvas) {
        let e = &mut self.engine;
        e.pen = Pen::new(e.overlay);
        canvas.blend_from(&e.shown_canvas, 255);
        for m in &e.mouths {
            m.draw(canvas, 0);
        }
        for a in e.manpu.iter().flatten() {
            a.draw(canvas);
        }
        if let Some(view) = &mut e.backlog {
            view.draw(canvas, &mut e.font, &mut e.pen, e.backlog_art.as_ref());
        }
    }

    fn draw(&mut self, canvas: &mut Canvas) {
        let e = &mut self.engine;
        e.pen = Pen::new(e.overlay);
        if let (Mode::Movie, Some(m)) = (&e.mode, &e.movie) {
            m.draw(canvas);
            return;
        }
        match &e.wipe {
            Some(w) => {
                w.draw(canvas, e.frame);
                for a in e.manpu.iter().flatten() {
                    a.draw(canvas);
                }
                return;
            }
            None if e.omake.is_some() => {
                e.draw_omake(canvas);
                return;
            }
            None => {
                canvas.blend_from(&e.shown_canvas, 255);
                let frame = e.lip.as_ref().map(|l| l.frame);
                for m in &e.mouths {
                    let speaking = frame.filter(|_| m.character == e.character);
                    m.draw(canvas, speaking.unwrap_or(0));
                }
                for a in e.manpu.iter().flatten() {
                    a.draw(canvas);
                }
            }
        }
        if let (Mode::Menu(menu), Some(art)) = (&e.mode, &e.title_art) {
            menu.draw(canvas, art);
            return;
        }
        if let Mode::Choice { items, hover } = &e.mode {
            let art = e.art.as_ref();
            draw_choice(canvas, &mut e.font, &mut e.pen, art, items, *hover, &e.look);
            return;
        }
        if !e.window_shown || e.window_hidden {
            return;
        }
        let pace = if e.skipping {
            Pace::Skip
        } else if e.auto {
            Pace::Auto
        } else {
            Pace::Normal
        };
        if let (Some(m), Some(art)) = (&e.message, &e.art) {
            m.draw(canvas, &mut e.font, &mut e.pen, art, &e.look, pace, e.hover);
        }
    }

    fn save_file(&self) -> SaveFile {
        let e = &self.engine;
        SaveFile {
            version: SAVE_VERSION,
            vm: self.vm.snapshot(),
            stage: e.stage.clone(),
            shown: e.shown.clone(),
            music: e.music.clone(),
            manpu: e.manpu.iter().map(|a| a.as_ref().map(Anim::kept)).collect(),
            flags: e.flags.clone(),
            speaker: e.speaker.clone(),
            character: e.character,
            chapter: e.chapter.clone(),
            history: e.history.clone(),
        }
    }

    fn restore(&mut self, save: SaveFile) -> Result<(), String> {
        if !self.vm.restore(&save.vm) {
            return Err(format!("the script {} is missing", save.vm.script));
        }
        self.reset();
        let e = &mut self.engine;
        e.stage = save.stage;
        e.shown = save.shown;
        e.repaint();
        e.flags = save.flags;
        let system = e.store.system.clone();
        e.flags.merge(&system);
        e.speaker = save.speaker;
        e.character = save.character;
        e.chapter = save.chapter;
        e.history = save.history;
        if let Some(name) = save.music {
            e.play_music(&name, 0);
        }
        let now = e.now();
        for (slot, kept) in save.manpu.into_iter().enumerate().take(manpu::SLOTS) {
            e.manpu[slot] = kept.and_then(|k| {
                let mut a = Anim::load(&mut e.assets, &k.file)?;
                a.x = k.x;
                a.y = k.y;
                if let Some(seq) = k.sequence {
                    a.start(seq, now);
                }
                Some(a)
            });
        }
        e.mode = Mode::Running;
        Ok(())
    }
}

/// Where the choice lines go: `(x, y)` of each and the width of the
/// longest in glyphs (`func_Setsel`).
fn choice_layout(items: &[Item]) -> (i32, Vec<i32>, i32) {
    let longest = items
        .iter()
        .map(|i| i.text.chars().count())
        .max()
        .unwrap_or(0) as i32;
    let x = (0x19 - longest) * 0x20 / 2;
    let ys = (0..items.len() as i32)
        .map(|i| CHOICE_TOP + CHOICE_STEP * i)
        .collect();
    (x, ys, longest)
}

/// The option under `(x, y)`: the rectangles of `func_Setsel`.
fn choice_at(items: &[Item], x: i32, y: i32) -> Option<usize> {
    let (left, ys, longest) = choice_layout(items);
    ys.iter().position(|&top| {
        x >= left - 0x18 && x < longest * 0x20 + 8 + left && y >= top - 6 && y < top + 0x1a
    })
}

/// The choice: each option on its plate (`FUN_10006da0`; the second
/// plate for an option picked in an earlier game) and its text
/// (`FUN_10018a10`), lit under the pointer.
fn draw_choice(
    canvas: &mut Canvas,
    font: &mut Font,
    pen: &mut Pen,
    art: Option<&Art>,
    items: &[Item],
    hover: Option<usize>,
    look: &Look,
) {
    let (x, ys, longest) = choice_layout(items);
    for (i, (item, &y)) in items.iter().zip(&ys).enumerate() {
        let lit = hover == Some(i);
        let style = usize::from(lit) + if item.picked_before { 2 } else { 0 };
        if let Some(art) = art {
            art.draw_plate(canvas, x - 0x18, y - 6, style, longest);
        }
        let size = look.size;
        let w = font.measure(&item.text, size);
        let tx = ((longest * 0x20) as f32 - w) / 2.0 - 16.0 + x as f32 + 16.0;
        let color = if lit { CHOICE_LIT } else { CHOICE_TEXT };
        let text_style = vnr_core::TextStyle::plain(size, color);
        pen.line(canvas, font, tx, y as f32, &item.text, text_style);
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        self.engine.keep_flags();
        self.store();
    }
}

impl Session for Game {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn options(&mut self, language: Language) -> Vec<GameOption> {
        if let Some(dir) = &self.mods_dir {
            self.mods = mods::list(dir);
        }
        let mut fields = crate::options::fields(&self.engine.ini, language);
        fields.push(self.translation_option(language));
        fields
    }

    fn set_option(&mut self, id: &str, value: &str) -> Result<(), String> {
        if id == TRANSLATION_OPTION {
            let wanted = (!value.is_empty()).then_some(value);
            if let Err(e) = self.use_translation(wanted) {
                self.load_translation();
                return Err(e);
            }
            self.game_options.translation = wanted.map(str::to_string);
        } else {
            let value = crate::options::parse(id, value)?;
            self.set_ini(id, value);
            return Ok(());
        }
        self.store_options();
        Ok(())
    }

    fn changed_settings(&mut self) -> Option<PlayerSettings> {
        self.engine.changed_settings.take()
    }

    fn caption(&self) -> Option<String> {
        let c = &self.engine.chapter;
        (!c.is_empty()).then(|| c.clone())
    }

    fn resolution(&self) -> (u32, u32) {
        (stage::WIDTH, stage::HEIGHT)
    }

    fn start(&mut self, start: Start) -> Result<(), String> {
        match start {
            Start::NewGame => {
                self.engine.original_title = false;
                self.engine.replaying = false;
                self.new_game();
                Ok(())
            }
            Start::OriginalTitle => {
                self.engine.original_title = true;
                self.reset();
                self.engine.logo();
                Ok(())
            }
            Start::Scene(id) if id == MOVIE_SCENE => {
                self.engine.original_title = false;
                self.engine.replaying = false;
                self.reset();
                Movie::open(&self.engine.root, OPENING_MOVIE)?;
                // It starts on the first frame, which brings the mixer.
                self.engine.mode = Mode::Paused;
                self.engine.movie_scene = true;
                Ok(())
            }
            Start::Scene(id) => {
                let scene = (SCENES.iter())
                    .find(|s| s.script == id)
                    .ok_or_else(|| format!("no scene {id}"))?;
                self.replay(scene.script)
            }
        }
    }

    fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent {
        self.engine.frame = frame.number;
        if frame.number.is_multiple_of(STORE_FRAMES) {
            self.store();
        }
        if self.engine.mixer.is_none() {
            self.engine.mixer = Some(frame.mixer.clone());
            self.engine.apply_volumes();
            self.engine.apply_ducking();
            if let Some(name) = self.engine.music.clone() {
                self.engine.play_music(&name, 0);
            }
        }
        let e = &mut self.engine;
        if e.movie_scene && e.movie.is_none() && !matches!(e.movie(OPENING_MOVIE), Flow::Wait) {
            e.movie_scene = false;
            e.event = Some(SessionEvent::ToMenu);
        }
        if self.engine.backlog.is_some() {
            // The game waits while the backlog is open.
            self.backlog_input(frame);
            self.draw_backlog(frame.canvas);
            return self.engine.event.take().unwrap_or(SessionEvent::Continue);
        }
        if self.engine.setup.is_some() {
            // The game waits while the option screen is open.
            self.setup_frame(frame);
            return self.engine.event.take().unwrap_or(SessionEvent::Continue);
        }
        self.input(frame);
        self.animate();
        self.tick();
        self.run();
        self.draw(frame.canvas);
        self.engine.event.take().unwrap_or(SessionEvent::Continue)
    }

    fn at_title(&self) -> bool {
        matches!(
            &self.engine.mode,
            Mode::Menu(_) | Mode::Cover | Mode::Logo { .. }
        )
    }

    fn open_history(&mut self) -> bool {
        self.open_backlog()
    }

    fn set_overlay(&mut self, on: bool) {
        self.engine.overlay = on;
    }

    fn draw_overlay(&mut self, surface: &mut Surface) {
        let e = &mut self.engine;
        for w in e.pen.kept() {
            surface.text(&mut e.font, w.x, w.y, &w.text, w.style);
        }
    }

    fn own_screen(&self) -> bool {
        self.engine.backlog.is_some()
            || self.engine.setup.is_some()
            || self.engine.mode == Mode::Extras
    }

    /// A scene picked in the original's recollection mode is playing.
    fn in_scene(&self) -> bool {
        self.engine.replaying && self.engine.omake_return
    }

    /// Ends that scene as its script's end would: back to the
    /// recollection mode.
    fn leave_scene(&mut self) {
        if self.in_scene() {
            self.game_over();
        }
    }

    /// `Movie.mod` hides the pointer once a movie starts (`ShowCursor(FALSE)`
    /// at `0x10001351`) and shows it again when it stops (`0x1000136d`).
    fn hides_pointer(&self) -> bool {
        self.engine.movie.is_some()
    }

    fn can_save(&self) -> bool {
        matches!(self.engine.mode, Mode::Message | Mode::Choice { .. })
    }

    fn save(&self) -> Result<SaveData, String> {
        let save = self.save_file();
        let excerpt = (self.engine.message.as_ref())
            .map(Message::excerpt)
            .unwrap_or_default();
        Ok(SaveData {
            payload: serde_json::to_value(&save).map_err(|e| e.to_string())?,
            chapter: self.engine.chapter.clone(),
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

    fn dismissed(&mut self) {
        if self.engine.mode == Mode::Paused {
            self.resume();
        }
    }

    fn history(&self) -> Vec<HistoryEntry> {
        (self.engine.history.iter())
            .map(|e| HistoryEntry {
                speaker: e.speaker.clone(),
                text: e.text.clone(),
                voice: e.voice.clone(),
            })
            .collect()
    }

    fn play_voice(&mut self, voice: &str) {
        let clip = self
            .engine
            .assets
            .sound(&format!("VDATA/{voice}.ogg"), false);
        self.engine.play(CHANNEL_VOICE, clip);
    }

    fn apply(&mut self, settings: &PlayerSettings) {
        let font_changed = settings.game_font != self.engine.player.game_font;
        self.engine.player = settings.clone();
        self.engine.look = Look::new(settings);
        self.engine.apply_volumes();
        if font_changed {
            match load_font(settings) {
                Ok(font) => self.engine.font = font,
                Err(e) => eprintln!("{e}"),
            }
        }
        let e = &mut self.engine;
        if let Some(m) = &mut e.message {
            m.relayout(&mut e.font, &e.look);
        }
    }

    fn silence(&mut self) {
        self.engine.stop_all();
    }

    fn gallery(&mut self) -> Vec<GalleryEntry> {
        let e = &self.engine;
        let seen = |n: u32| {
            let f = PICTURE_FLAGS + n;
            e.store.system.flag(f) || e.flags.flag(f)
        };
        gallery::entries()
            .map(|cg| GalleryEntry {
                variants: std::iter::once(seen(cg.0))
                    .chain(cg.2.map(|(n, _)| seen(n)))
                    .collect(),
            })
            .collect()
    }

    fn gallery_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        self.gallery_picture(index, 0)
    }

    fn gallery_picture(&mut self, index: usize, variant: usize) -> Option<Arc<Sprite>> {
        let cg = gallery::entries().nth(index)?;
        let name = match variant {
            0 => cg.1,
            _ => cg.2?.1,
        };
        let p = self.engine.assets.picture(&format!("EVDATA/{name}.CGD"))?;
        if (p.x, p.y, p.sprite.width, p.sprite.height) == (0, 0, stage::WIDTH, stage::HEIGHT) {
            return Some(p.sprite);
        }
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        canvas.clear(Color::BLACK);
        canvas.draw(&p.sprite, p.x, p.y, 255);
        Some(Arc::new(Sprite::from_rgba(
            stage::WIDTH,
            stage::HEIGHT,
            canvas.rgba().to_vec(),
        )))
    }

    fn tracks(&mut self) -> Vec<Track> {
        let e = &self.engine;
        let all = e.finished();
        TRACKS
            .iter()
            .map(|(file, title)| Track {
                title: title.to_string(),
                heard: all || e.store.heard.contains(&file.to_ascii_uppercase()),
            })
            .collect()
    }

    fn track(&mut self, index: usize) -> Option<Arc<Clip>> {
        let (file, _) = TRACKS.get(index)?;
        self.engine
            .assets
            .sound(&format!("BGMDATA/{file}.ogg"), false)
    }

    fn scenes(&mut self) -> Vec<ReplayScene> {
        let movie = ReplayScene {
            id: MOVIE_SCENE.into(),
            title: String::new(),
            group: "オープニング".into(),
            unlocked: true,
        };
        let e = &self.engine;
        let mut count = [0; gallery::SCENE_HEROINES.len()];
        let scenes = SCENES.iter().map(|s| {
            count[s.heroine] += 1;
            let f = PICTURE_FLAGS + s.flag;
            ReplayScene {
                id: s.script.to_string(),
                title: format!("{:02}", count[s.heroine]),
                group: gallery::SCENE_HEROINES[s.heroine].to_string(),
                unlocked: e.store.system.flag(f) || e.flags.flag(f),
            }
        });
        std::iter::once(movie).chain(scenes).collect()
    }

    /// The title's cover for the movie; the scene's 160 × 120 slot of its
    /// heroine's `LBSAMnn.TEXB`. 冬乃's fourth scene has none: her sheet
    /// holds three, as in the original.
    fn scene_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let Some(index) = index.checked_sub(1) else {
            let cover = self.engine.assets.picture(title::COVER)?;
            return Some(cover.sprite);
        };
        let s = SCENES.get(index)?;
        let sheet = (self.engine.assets)
            .picture(&format!("SYSDAT/LBSAM{:02}.TEXB", s.heroine))?
            .sprite;
        let x = s.thumbnail * 160;
        if x + 160 > sheet.width {
            return None;
        }
        Some(Arc::new(message::cut(&sheet, x, 0, 160, 120)))
    }

    /// The title's cover, `maintitle.BGD`.
    fn cover(&mut self) -> Option<Arc<Sprite>> {
        Some(self.engine.assets.picture(title::COVER)?.sprite)
    }

    fn set_auto(&mut self, auto: bool) {
        self.engine.auto = auto;
    }

    /// The movie's sound is its clock: it holds behind the interface's
    /// screens, so the picture goes on where it stopped.
    fn freeze(&mut self, frozen: bool) {
        if let Some(mixer) = &self.engine.mixer
            && self.engine.movie.is_some()
        {
            mixer.set_paused(CHANNEL_MOVIE, frozen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod walkthrough;

    fn game_dir() -> Option<PathBuf> {
        let dir = std::env::var_os("MAINSYSTEM_GAME_DIR");
        if dir.is_none() {
            eprintln!("MAINSYSTEM_GAME_DIR not set, skipping");
        }
        dir.map(PathBuf::from)
    }

    #[test]
    fn hero_names_are_put_in_place() {
        assert_eq!(Engine::names_in("*1君、*2"), "吉住君、久志");
    }

    #[test]
    fn choices_are_centred_on_the_longest() {
        let items: Vec<Item> = ["ああ", "いいいい"]
            .iter()
            .enumerate()
            .map(|(i, t)| Item {
                text: t.to_string(),
                number: i as i32,
                picked_before: false,
            })
            .collect();
        let (x, ys, longest) = choice_layout(&items);
        assert_eq!((x, longest), ((25 - 4) * 16, 4));
        assert_eq!(ys, vec![200, 264]);
        assert_eq!(choice_at(&items, x, 270), Some(1));
        assert_eq!(choice_at(&items, x, 100), None);
    }

    /// A click on to the next message cuts the voice, as in the original,
    /// unless the player keeps it: then it plays on.
    #[test]
    fn a_click_cuts_the_voice_unless_kept() {
        let Some(dir) = game_dir() else { return };
        let games: Vec<(Game, Mixer)> = [false, true]
            .into_iter()
            .map(|keep| {
                let mut game = Game::new(&dir, String::new()).unwrap();
                game.engine.player.keep_voice = keep;
                game.start(Start::NewGame).unwrap();
                (game, Mixer::new(16))
            })
            .collect();
        let [(mut cut, cut_mixer), (mut kept, kept_mixer)]: [(Game, Mixer); 2] =
            games.try_into().ok().unwrap();
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let mut step = |game: &mut Game, mixer: &Mixer, input: &[InputEvent]| {
            game.update(&mut Frame {
                number: game.engine.frame + 1,
                input,
                canvas: &mut canvas,
                mixer,
            });
        };
        let click = [InputEvent::MouseDown {
            button: MouseButton::Left,
            x: 400,
            y: 300,
        }];
        let at_end = |game: &Game| {
            (game.engine.message.as_ref())
                .is_some_and(|m| m.state == State::End && game.engine.mode == Mode::Message)
        };
        let long = || Arc::new(vnr_core::audio::Clip::mono(&vec![1000; 44_100 * 20]));
        // At the end of each message both play a long voice and take the
        // click; one of the messages after it has no voice of its own.
        let mut checked = false;
        for _ in 0..60 * 600 {
            let (a, b) = (at_end(&cut), at_end(&kept));
            assert_eq!(a, b, "the two games went apart");
            if !a {
                step(&mut cut, &cut_mixer, &[]);
                step(&mut kept, &kept_mixer, &[]);
                continue;
            }
            cut_mixer.play(CHANNEL_VOICE, long(), 256);
            kept_mixer.play(CHANNEL_VOICE, long(), 256);
            step(&mut cut, &cut_mixer, &click);
            step(&mut kept, &kept_mixer, &click);
            assert!(kept_mixer.is_playing(CHANNEL_VOICE));
            if !cut_mixer.is_playing(CHANNEL_VOICE) {
                checked = true;
                break;
            }
        }
        assert!(checked, "no click cut a voice");
    }

    /// As an overlay, the screen comes without its text, and the overlay
    /// drawn over it pixel for pixel gives the same picture: the message
    /// window's and the backlog's. At twice the size it is where it was.
    #[test]
    fn the_overlay_writes_the_text_left_out() {
        let Some(dir) = game_dir() else { return };
        let mut game = Game::new(&dir, "妹でいこう！".into()).unwrap();
        game.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(16);
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let named = |game: &Game| {
            (game.engine.message.as_ref()).is_some_and(|m| {
                m.state == State::End && !m.speaker.is_empty() && game.engine.mode == Mode::Message
            })
        };
        while !named(&game) || game.engine.history.len() < 3 {
            let number = game.engine.frame + 1;
            let at_end = (game.engine.message.as_ref()).is_some_and(|m| m.state == State::End);
            let click = [InputEvent::MouseDown {
                button: MouseButton::Left,
                x: 400,
                y: 300,
            }];
            let input: &[InputEvent] = if at_end && number.is_multiple_of(10) {
                &click
            } else {
                &[]
            };
            game.update(&mut Frame {
                number,
                input,
                canvas: &mut canvas,
                mixer: &mixer,
            });
            assert!(number < 60 * 600, "the prologue does not move on");
        }
        let same_with_overlay = |game: &mut Game, what: &str| {
            let (w, h) = (stage::WIDTH, stage::HEIGHT);
            game.set_overlay(false);
            let mut whole = Canvas::new(w, h);
            game.draw_now(&mut whole);
            assert!(game.engine.pen.kept().is_empty());
            game.set_overlay(true);
            let mut screen = Canvas::new(w, h);
            game.draw_now(&mut screen);
            assert!(!game.engine.pen.kept().is_empty(), "{what}: no text kept");
            let differs = (0..h).any(|y| (0..w).any(|x| screen.pixel(x, y) != whole.pixel(x, y)));
            assert!(differs, "{what}: the text is still in the screen");
            let mut text = Surface::unscaled(&mut screen);
            game.draw_overlay(&mut text);
            let touched = text.touched_real().expect("no overlay");
            for y in 0..h {
                for x in 0..w {
                    assert_eq!(screen.pixel(x, y), whole.pixel(x, y), "{what}: ({x}, {y})");
                }
            }
            // At twice the size, over white: the text is where it was.
            let mut large = Canvas::new(w * 2, h * 2);
            large.clear(Color::WHITE);
            let mut surface = Surface::unscaled(&mut large);
            let mut text = surface.region(vnr_core::ui::Rect::new(0, 0, w * 2, h * 2), (w, h));
            game.draw_overlay(&mut text);
            let large_touched = text.touched_real().expect("no overlay");
            assert_eq!(large_touched.y / 2, touched.y, "{what}");
            assert!(large_touched.h >= touched.h * 2 - 4, "{what}");
            game.set_overlay(false);
        };
        same_with_overlay(&mut game, "message");
        assert!(game.open_history());
        same_with_overlay(&mut game, "backlog");
    }

    /// The original's backlog: opens over the scene on the last message,
    /// moves, replays a voice and closes, and VNRevival's history takes
    /// its place in high contrast. Writes `backlog*.png` to
    /// `MAINSYSTEM_SHOTS` if set.
    #[test]
    fn the_backlog_shows_the_history() {
        let Some(dir) = game_dir() else { return };
        let shots = std::env::var_os("MAINSYSTEM_SHOTS").map(PathBuf::from);
        let mut game = Game::new(&dir, "妹でいこう！".into()).unwrap();
        game.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(16);
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let step = |game: &mut Game, canvas: &mut Canvas, input: &[InputEvent]| {
            game.update(&mut Frame {
                number: game.engine.frame + 1,
                input,
                canvas,
                mixer: &mixer,
            })
        };
        let click = |button, x, y| InputEvent::MouseDown { button, x, y };
        // Twelve messages in.
        while game.engine.history.len() < 12 {
            let at_end = (game.engine.message.as_ref())
                .is_some_and(|m| m.state == State::End && game.engine.mode == Mode::Message);
            let number = game.engine.frame;
            let input = if at_end && number.is_multiple_of(10) {
                vec![click(MouseButton::Left, 400, 300)]
            } else {
                vec![]
            };
            step(&mut game, &mut canvas, &input);
            assert!(number < 60 * 600, "the prologue does not move on");
        }
        while game.engine.mode != Mode::Message {
            step(&mut game, &mut canvas, &[]);
        }

        // The wheel up opens it, through the interface, on the last entry.
        assert_eq!(
            step(&mut game, &mut canvas, &[InputEvent::Wheel(1)]),
            SessionEvent::OpenHistory
        );
        assert!(game.open_history());
        assert!(game.own_screen());
        let count = game.engine.history.len();
        let at = |game: &Game| game.engine.backlog.as_ref().unwrap().at;
        assert_eq!(at(&game), count - 1);
        let message = game.engine.message.as_ref().unwrap().elapsed;
        step(&mut game, &mut canvas, &[]);
        assert_eq!(
            game.engine.message.as_ref().unwrap().elapsed,
            message,
            "the game waits"
        );
        if let Some(dir) = &shots {
            canvas.save_png(&dir.join("backlog.png")).unwrap();
        }
        // The bar is there, and the scene is darkened.
        assert_eq!(canvas.pixel(790, 10), {
            let mut c = Canvas::new(800, 600);
            c.draw(
                &game.engine.backlog_art.as_ref().unwrap().bar_for_tests(),
                744,
                0,
                255,
            );
            c.pixel(790, 10)
        });

        // Back with the wheel and the arrow, half a page with the button.
        step(&mut game, &mut canvas, &[InputEvent::Wheel(1)]);
        step(&mut game, &mut canvas, &[InputEvent::KeyDown(Key::Up)]);
        assert_eq!(at(&game), count - 3);
        step(
            &mut game,
            &mut canvas,
            &[click(MouseButton::Left, 770, 150)],
        );
        let paged = at(&game);
        assert!(paged < count - 4, "{paged}");
        if let Some(dir) = &shots {
            canvas.save_png(&dir.join("backlog_back.png")).unwrap();
        }
        // The current entry's voice with the voice button.
        let voiced = (0..count)
            .rev()
            .find(|&i| game.engine.history[i].voice.is_some());
        if let Some(i) = voiced {
            game.engine.backlog.as_mut().unwrap().at = i;
            step(
                &mut game,
                &mut canvas,
                &[click(MouseButton::Left, 770, 300)],
            );
            assert!(mixer.is_playing(CHANNEL_VOICE));
        }
        // The down arrow at the last entry closes it.
        game.engine.backlog.as_mut().unwrap().at = count - 1;
        step(&mut game, &mut canvas, &[InputEvent::KeyDown(Key::Down)]);
        assert!(!game.own_screen());
        assert_eq!(game.engine.mode, Mode::Message);

        // A right click closes it too, and stops the voice.
        assert!(game.open_history());
        step(
            &mut game,
            &mut canvas,
            &[click(MouseButton::Right, 400, 300)],
        );
        assert!(!game.own_screen());
        assert!(!mixer.is_playing(CHANNEL_VOICE));

        // In high contrast VNRevival's history takes its place.
        let settings = PlayerSettings {
            high_contrast: true,
            ..PlayerSettings::default()
        };
        game.apply(&settings);
        assert!(!game.open_history());
    }

    /// Plays the start of the prologue, a click a second, and writes a
    /// picture of each message to `MAINSYSTEM_SHOTS` if set.
    #[test]
    fn the_prologue_plays() {
        let Some(dir) = game_dir() else { return };
        let shots = std::env::var_os("MAINSYSTEM_SHOTS").map(PathBuf::from);
        let mut game = Game::new(&dir, "妹でいこう！".into()).unwrap();
        game.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(16);
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let mut messages = 0;
        let mut waited = 0;
        for number in 0..60 * 120u64 {
            let click = [InputEvent::MouseDown {
                button: MouseButton::Left,
                x: 400,
                y: 300,
            }];
            let at_end = (game.engine.message.as_ref())
                .is_some_and(|m| m.state == State::End && game.engine.mode == Mode::Message);
            if at_end {
                waited += 1;
            }
            let input: &[InputEvent] = if at_end && waited > 30 {
                waited = 0;
                messages += 1;
                if let Some(dir) = &shots
                    && messages <= 40
                {
                    canvas
                        .save_png(&dir.join(format!("ms{messages:03}.png")))
                        .unwrap();
                }
                &click
            } else {
                &[]
            };
            let mut frame = Frame {
                number,
                input,
                canvas: &mut canvas,
                mixer: &mixer,
            };
            game.update(&mut frame);
            if messages >= 40 {
                break;
            }
        }
        assert!(
            messages >= 40,
            "only {messages} messages, in {}",
            game.script()
        );
        assert!(game.engine.unknown.is_empty(), "{:?}", game.engine.unknown);
    }

    /// Skips through a whole game picking option `pick` (or the last)
    /// at every choice; returns the scripts run.
    fn play_through(dir: &Path, pick: usize) -> Vec<String> {
        let mut game = Game::new(dir, String::new()).unwrap();
        game.engine.player.skip_unread = true;
        game.start(Start::NewGame).unwrap();
        let mut scripts: Vec<String> = Vec::new();
        for frame in 0..20_000_000u64 {
            game.engine.frame = frame;
            game.engine.skipping = true;
            let script = game.vm.script_name().to_string();
            if !script.is_empty() && scripts.last() != Some(&script) {
                scripts.push(script);
            }
            match &game.engine.mode {
                Mode::Choice { items, .. } => {
                    let i = pick.min(items.len() - 1);
                    game.pick(i);
                }
                Mode::Paused => {
                    assert_eq!(game.engine.event.take(), Some(SessionEvent::ToMenu));
                    eprintln!("ended at {}", game.vm.ip());
                    return scripts;
                }
                _ => {}
            }
            game.engine.clicked = true;
            game.tick();
            game.run();
        }
        panic!("no end, in {}", game.vm.script_name());
    }

    #[test]
    fn a_game_reaches_its_end() {
        let Some(dir) = game_dir() else { return };
        for pick in [0, 1, 2] {
            let scripts = play_through(&dir, pick);
            eprintln!("pick {pick}: {}", scripts.join(" "));
        }
    }

    /// The opening plays on its own channel, holds behind the interface's
    /// screens and ends with a click.
    #[test]
    fn the_opening_holds_behind_a_menu() {
        let Some(dir) = game_dir() else { return };
        let mut game = Game::new(&dir, String::new()).unwrap();
        let mixer = Mixer::new(16);
        game.engine.mixer = Some(mixer.clone());
        assert!(matches!(game.engine.movie("OPEN.avi"), Flow::Wait));
        assert_eq!(game.engine.mode, Mode::Movie);
        assert!(mixer.is_playing(CHANNEL_MOVIE));
        assert!(game.hides_pointer(), "no pointer over the movie");

        // Behind a menu the sound, and with it the picture, holds.
        mixer.mix(&mut [0i16; 1470]);
        let position = mixer.position(CHANNEL_MOVIE);
        game.freeze(true);
        mixer.mix(&mut [0i16; 1470]);
        assert_eq!(mixer.position(CHANNEL_MOVIE), position);
        game.freeze(false);
        mixer.mix(&mut [0i16; 1470]);
        assert!(mixer.position(CHANNEL_MOVIE) > position);

        // A click ends it.
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let click = [InputEvent::MouseDown {
            button: MouseButton::Left,
            x: 400,
            y: 300,
        }];
        for (number, input) in [(1, &click[..]), (2, &[][..])] {
            game.update(&mut Frame {
                number,
                input,
                canvas: &mut canvas,
                mixer: &mixer,
            });
        }
        assert!(game.engine.movie.is_none());
        assert!(!mixer.is_playing(CHANNEL_MOVIE));
        assert!(!game.hides_pointer(), "the pointer is back");
    }

    /// The interface's scene list has the opening movie first, under the
    /// title's cover; its end goes back to the list.
    #[test]
    fn the_library_card_shows_the_cover() {
        let Some(dir) = game_dir() else { return };
        let mut game = Game::new(&dir, String::new()).unwrap();
        let cover = game.cover().expect("no cover");
        assert_eq!((cover.width, cover.height), (stage::WIDTH, stage::HEIGHT));
    }

    #[test]
    fn the_opening_movie_is_a_scene() {
        let Some(dir) = game_dir() else { return };
        let mut game = Game::new(&dir, String::new()).unwrap();
        let mixer = Mixer::new(16);
        let scenes = game.scenes();
        assert_eq!(scenes.len(), SCENES.len() + 1);
        assert_eq!(scenes[0].id, MOVIE_SCENE);
        assert!(scenes[0].unlocked && scenes[0].title.is_empty());
        let cover = game.scene_thumbnail(0).unwrap();
        assert_eq!((cover.width, cover.height), (stage::WIDTH, stage::HEIGHT));

        // The interface starts it before the session has a mixer.
        game.start(Start::Scene(MOVIE_SCENE.into())).unwrap();
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let click = [InputEvent::MouseDown {
            button: MouseButton::Left,
            x: 400,
            y: 300,
        }];
        let mut events = Vec::new();
        for (number, input) in [(1, &[][..]), (2, &click[..]), (3, &[][..])] {
            events.push(game.update(&mut Frame {
                number,
                input,
                canvas: &mut canvas,
                mixer: &mixer,
            }));
            if number == 1 {
                assert_eq!(game.engine.mode, Mode::Movie);
                assert!(mixer.is_playing(CHANNEL_MOVIE) && game.hides_pointer());
            }
        }
        assert!(events.contains(&SessionEvent::ToMenu), "{events:?}");
        assert!(game.engine.movie.is_none() && !mixer.is_playing(CHANNEL_MOVIE));
        assert_eq!(game.engine.mode, Mode::Paused);
    }

    /// The mouths step through the pattern every 125 ms while the voice
    /// is loud, and close while it is quiet.
    #[test]
    fn mouths_follow_the_voice_level() {
        let Some(dir) = game_dir() else { return };
        let mut game = Game::new(&dir, String::new()).unwrap();
        let mixer = Mixer::new(16);
        game.engine.mixer = Some(mixer.clone());
        let mut frames = Vec::new();
        for loud in [true, false] {
            let level = if loud { 1000 } else { 0x20 };
            let clip = Arc::new(vnr_core::audio::Clip::mono(&vec![level; 44_100 * 10]));
            mixer.play(CHANNEL_VOICE, clip, 256);
            game.engine.lip = Some(Lip::default());
            for frame in 0..FPS as u64 {
                game.engine.frame = frame;
                game.animate();
                frames.push(game.engine.lip.unwrap().frame);
            }
        }
        let shown = |range: std::ops::Range<usize>| {
            let mut f = frames[range].to_vec();
            f.dedup();
            f
        };
        // 0, 133, 266 ... ms: the pattern's first steps, eight frames each.
        assert_eq!(shown(0..FPS as usize), [2, 1, 2, 0, 1, 2, 1, 0]);
        assert!(frames[FPS as usize..].iter().all(|&f| f == 0));
    }

    /// Akiho's end rolls the staff cards over her pictures, cannot be
    /// skipped the first time, and goes back to the logo.
    #[test]
    fn the_staff_roll_runs_to_the_logo() {
        let Some(dir) = game_dir() else { return };
        let shots = std::env::var_os("MAINSYSTEM_SHOTS").map(PathBuf::from);
        let mut game = Game::new(&dir, String::new()).unwrap();
        game.engine.player.skip_unread = true;
        game.start(Start::NewGame).unwrap();
        game.engine.original_title = true;
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let mut frame = 0;
        while !matches!(game.engine.mode, Mode::Ending { .. }) {
            assert!(frame < 20_000_000, "no staff roll");
            game.engine.frame = frame;
            game.engine.skipping = true;
            if let Mode::Choice { items, .. } = &game.engine.mode {
                game.pick(1.min(items.len() - 1));
            }
            game.engine.clicked = true;
            game.tick();
            game.run();
            frame += 1;
        }
        assert_eq!(game.vm.script_name(), "91ak_end");
        assert!(game.engine.assets.has("BGMDATA/KOIYORI.ogg"));
        let start = frame;
        let mut seen = Vec::new();
        while let Mode::Ending {
            steps,
            at,
            skippable,
            ..
        } = &game.engine.mode
        {
            assert!(!skippable);
            if seen.last() != Some(at) {
                seen.push(*at);
                let step = &steps[*at];
                for p in [&step.picture, &step.staff].into_iter().flatten() {
                    assert!(game.engine.assets.has(p), "{p}");
                }
            }
            game.engine.frame = frame;
            // Neither clicks nor skipping cut it short the first time.
            game.engine.clicked = true;
            game.engine.skipping = true;
            game.tick();
            game.run();
            if let Some(dir) = &shots
                && (frame - start) % (FPS as u64 * 40) == FPS as u64 * 10
            {
                game.draw(&mut canvas);
                let n = (frame - start) / (FPS as u64 * 40);
                canvas
                    .save_png(&dir.join(format!("ending{n}.png")))
                    .unwrap();
            }
            frame += 1;
        }
        assert_eq!(seen, (0..14).collect::<Vec<_>>());
        let seconds = (frame - start) / FPS as u64;
        assert!((259..=262).contains(&seconds), "{seconds} s");
        assert!(matches!(game.engine.mode, Mode::Logo { .. }));
        assert!(game.engine.store.system.system(1));
    }

    /// Logo, cover and menu at the original title; はじめから starts the
    /// prologue.
    #[test]
    fn the_original_title_leads_to_the_game() {
        let Some(dir) = game_dir() else { return };
        let shots = std::env::var_os("MAINSYSTEM_SHOTS").map(PathBuf::from);
        let mut game = Game::new(&dir, String::new()).unwrap();
        game.start(Start::OriginalTitle).unwrap();
        let mixer = Mixer::new(16);
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let click = |x, y| {
            vec![
                InputEvent::MouseMove { x, y },
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                },
            ]
        };
        let mut seen = Vec::new();
        for number in 0..60 * 30u64 {
            let name = match &game.engine.mode {
                Mode::Logo { .. } => "logo",
                Mode::Cover => "cover",
                Mode::Menu(_) => "menu",
                _ => "game",
            };
            if seen.last() != Some(&name) {
                seen.push(name);
            }
            let settled = game.engine.wipe.is_none();
            let input = match (name, settled && number % 30 == 0) {
                ("cover", true) => click(400, 300),
                ("menu", true) => {
                    if let Some(dir) = &shots {
                        canvas.save_png(&dir.join("title.png")).unwrap();
                    }
                    click(400, 323 + 20)
                }
                _ => Vec::new(),
            };
            if name == "logo"
                && number == 90
                && let Some(dir) = &shots
            {
                canvas.save_png(&dir.join("logo.png")).unwrap();
            }
            let mut frame = Frame {
                number,
                input: &input,
                canvas: &mut canvas,
                mixer: &mixer,
            };
            game.update(&mut frame);
            if game.engine.mode == Mode::Message {
                break;
            }
        }
        assert_eq!(seen, ["logo", "cover", "menu", "game"]);
        assert_eq!(game.script(), "pror1");
    }

    /// Runs frames until `done`, giving `input` on the first.
    fn drive(
        game: &mut Game,
        frame: &mut u64,
        canvas: &mut Canvas,
        mixer: &Mixer,
        input: &[InputEvent],
        done: impl Fn(&Game) -> bool,
    ) {
        for i in 0..60 * 20 {
            let given: &[InputEvent] = if i == 0 { input } else { &[] };
            let mut f = Frame {
                number: *frame,
                input: given,
                canvas,
                mixer,
            };
            *frame += 1;
            game.update(&mut f);
            if i > 0 && done(game) {
                return;
            }
        }
        panic!("never got there, in {:?}", game.engine.mode);
    }

    #[test]
    fn the_titles_extras_are_the_originals() {
        let Some(dir) = game_dir() else { return };
        let shots = std::env::var_os("MAINSYSTEM_SHOTS").map(PathBuf::from);
        let mut game = Game::new(&dir, String::new()).unwrap();
        game.apply(&PlayerSettings {
            unlock_all: true,
            ..PlayerSettings::default()
        });
        game.start(Start::OriginalTitle).unwrap();
        let mixer = Mixer::new(16);
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let mut n = 0;
        let click = |x, y| {
            vec![
                InputEvent::MouseMove { x, y },
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                },
            ]
        };
        let settled = |g: &Game| g.engine.wipe.is_none();
        let open = |screen| {
            move |g: &Game| {
                settled(g) && g.engine.omake.as_ref().is_some_and(|o| o.screen == screen)
            }
        };
        let cover = |g: &Game| g.engine.mode == Mode::Cover;
        let shot = |canvas: &Canvas, name: &str| {
            if let Some(dir) = &shots {
                canvas.save_png(&dir.join(name)).unwrap();
            }
        };
        let to_extras = |game: &mut Game, n: &mut u64, canvas: &mut Canvas, row: i32| {
            drive(game, n, canvas, &mixer, &[], |g| cover(g) && settled(g));
            let menu = |g: &Game| matches!(g.engine.mode, Mode::Menu(_)) && settled(g);
            drive(game, n, canvas, &mixer, &click(400, 300), menu);
            // おたのしみ is there with the extras unlocked.
            drive(
                game,
                n,
                canvas,
                &mixer,
                &click(400, 323 + 3 * 45 + 20),
                |g| matches!(&g.engine.mode, Mode::Menu(m) if !m.is_main()),
            );
            drive(
                game,
                n,
                canvas,
                &mixer,
                &click(400, 323 + row * 45 + 20),
                |g| g.engine.mode == Mode::Extras,
            );
            assert_eq!(game.engine.music, None, "the title's music fades out");
        };

        // The CG mode: a picture opens and closes, exit goes to the cover.
        to_extras(&mut game, &mut n, &mut canvas, 0);
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &[],
            open(omake::Screen::Gallery),
        );
        let page = |g: &Game| g.engine.omake.as_ref().unwrap().page;
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(500, 550),
            |g| page(g) == 1,
        );
        shot(&canvas, "cg-mode.png");
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(70, 120),
            |g| settled(g) && g.engine.omake.as_ref().unwrap().view.is_some(),
        );
        assert_eq!(game.engine.omake.as_ref().unwrap().view, Some(12));
        shot(&canvas, "cg-view.png");
        let closed = |g: &Game| settled(g) && g.engine.omake.as_ref().unwrap().view.is_none();
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(10, 10),
            closed,
        );
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(750, 560),
            cover,
        );
        assert_eq!(game.engine.music.as_deref(), Some(title::MUSIC));

        // The sound mode: a track picked and played.
        to_extras(&mut game, &mut n, &mut canvas, 1);
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &[],
            open(omake::Screen::Music),
        );
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(100, 170),
            |g| g.engine.omake.as_ref().unwrap().track == Some(1),
        );
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(410, 560),
            |g| g.engine.music.is_some(),
        );
        assert_eq!(game.engine.music.as_deref(), Some(TRACKS[1].0));
        shot(&canvas, "sound-mode.png");
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(750, 560),
            cover,
        );
        assert_eq!(game.engine.music.as_deref(), Some(title::MUSIC));

        // The recollection mode: a scene replays, and leaving it from the
        // pause menu comes back here.
        to_extras(&mut game, &mut n, &mut canvas, 2);
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &[],
            open(omake::Screen::Scenes),
        );
        assert_eq!(game.engine.omake.as_ref().unwrap().heroine, Some(0));
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(240, 250),
            |g| g.engine.mode == Mode::Message,
        );
        shot(&canvas, "recollection-scene.png");
        assert!(game.in_scene() && game.script().starts_with("mayuka_728ma"));
        game.leave_scene();
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &[],
            open(omake::Screen::Scenes),
        );
        assert!(!game.in_scene() && !game.engine.replaying);
        shot(&canvas, "recollection-mode.png");
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(750, 560),
            cover,
        );
    }

    /// おぷしょん and the window's OPTION open the original's option
    /// screen over what is shown; it changes VNRevival's settings and
    /// `CGWIPESPD`, and goes back where it was opened from.
    #[test]
    fn the_option_screen_is_the_originals() {
        let Some(dir) = game_dir() else { return };
        let shots = std::env::var_os("MAINSYSTEM_SHOTS").map(PathBuf::from);
        let mut game = Game::new(&dir, String::new()).unwrap();
        game.start(Start::OriginalTitle).unwrap();
        let mixer = Mixer::new(16);
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        let mut n = 0;
        let click = |x, y| {
            vec![
                InputEvent::MouseMove { x, y },
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                },
            ]
        };
        let settled = |g: &Game| g.engine.wipe.is_none() && g.engine.setup_wipe.is_none();
        let open = |g: &Game| g.engine.setup.is_some() && settled(g);
        let menu = |g: &Game| matches!(g.engine.mode, Mode::Menu(_)) && settled(g);
        let cover = |g: &Game| g.engine.mode == Mode::Cover && settled(g);
        drive(&mut game, &mut n, &mut canvas, &mixer, &[], cover);
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(400, 300),
            menu,
        );
        // おぷしょん, the third of the menu.
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(400, 323 + 2 * 45 + 20),
            open,
        );
        assert_eq!(game.engine.music.as_deref(), Some(title::MUSIC));
        assert!(game.own_screen());
        if let Some(dir) = &shots {
            canvas.save_png(&dir.join("options.png")).unwrap();
        }
        // BGM's first step, then 画面切替速度's おそい.
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(530, 150),
            |_| true,
        );
        let changed = game.changed_settings().expect("settings for VNRevival");
        assert_eq!(changed.music, 0);
        assert_eq!(game.engine.player.music, 0);
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(450, 364),
            |_| true,
        );
        assert_eq!(game.engine.ini.wipe_ms(), 1000);
        assert_eq!(game.game_options.settings.get("CGWIPESPD"), Some(&1000));
        // 詳細設定画面へ asks for VNRevival's settings.
        let mut f = Frame {
            number: n,
            input: &click(400, 560),
            canvas: &mut canvas,
            mixer: &mixer,
        };
        n += 1;
        assert_eq!(game.update(&mut f), SessionEvent::OpenSettings);
        // EXIT: back to the menu.
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(750, 560),
            |g| g.engine.setup.is_none(),
        );
        assert!(menu(&game));

        // The window's OPTION, then Escape back to the message.
        game.start(Start::NewGame).unwrap();
        drive(&mut game, &mut n, &mut canvas, &mixer, &[], |g| {
            g.engine.mode == Mode::Message && g.engine.wipe.is_none()
        });
        let script = game.script().to_string();
        drive(
            &mut game,
            &mut n,
            &mut canvas,
            &mixer,
            &click(683, 437),
            open,
        );
        assert_eq!(game.engine.mode, Mode::Message, "the game waits under it");
        let escape = [InputEvent::KeyDown(Key::Escape)];
        drive(&mut game, &mut n, &mut canvas, &mixer, &escape, |g| {
            g.engine.setup.is_none()
        });
        assert_eq!(
            (&game.engine.mode, game.script()),
            (&Mode::Message, script.as_str())
        );
    }

    #[test]
    fn every_scene_replays_to_its_end() {
        let Some(dir) = game_dir() else { return };
        let mut game = Game::new(&dir, String::new()).unwrap();
        for scene in SCENES {
            game.start(Start::Scene(scene.script.into())).unwrap();
            let mut ended = false;
            for frame in 0..2_000_000u64 {
                game.engine.frame = frame;
                game.engine.skipping = true;
                if let Mode::Choice { .. } = game.engine.mode {
                    game.pick(0);
                }
                if game.engine.mode == Mode::Paused {
                    assert_eq!(game.engine.event.take(), Some(SessionEvent::ToMenu));
                    ended = true;
                    break;
                }
                game.engine.clicked = true;
                game.tick();
                game.run();
            }
            assert!(ended, "{} does not end", scene.script);
        }
        assert!(game.engine.unknown.is_empty(), "{:?}", game.engine.unknown);
    }

    #[test]
    fn every_gallery_picture_and_track_is_there() {
        let Some(dir) = game_dir() else { return };
        let mut game = Game::new(&dir, String::new()).unwrap();
        let count = game.gallery().len();
        assert_eq!(count, 215);
        for (i, cg) in gallery::entries().enumerate() {
            assert!(game.gallery_picture(i, 0).is_some(), "{}", cg.1);
            if cg.2.is_some() {
                assert!(game.gallery_picture(i, 1).is_some(), "{} (2)", cg.1);
            }
        }
        for (file, _) in TRACKS {
            assert!(
                game.engine.assets.has(&format!("BGMDATA/{file}.ogg")),
                "{file}"
            );
        }
        for (i, s) in SCENES.iter().enumerate() {
            let thumb = game.scene_thumbnail(i + 1);
            assert!(
                thumb.is_some() || s.script == "fuyuno_801fu_01",
                "{}",
                s.script
            );
        }
    }
}
