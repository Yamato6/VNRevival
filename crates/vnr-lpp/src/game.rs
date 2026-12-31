//! Large PonPon running on the script machine.
//!
//! [`Game`] boots like `MAIN.EXE`: `DEFINE.OBJ` runs first and defines the
//! global subroutines, then `TITLE.OBJ` runs (`0x408d00`, `0x409710`).
//! [`Engine`] implements every engine command the scripts use (`0x80`–
//! `0xFD`, registered by `Game_RegisterCommands` `0x408850`), each checked
//! against its handler in `MAIN.EXE` as `FORMATS.md` documents them; an
//! unknown one is reported once on stderr.
//!
//! VNRevival's interface takes over some of the original's own screens:
//! `load_dialog` opens VNRevival's load screen and `name_dialog` its game
//! options. The title's おまけ runs the original's extras (`CGMODE` with
//! the CG gallery of [`crate::gallery`], `BGMMODE`, `HMODE`), and
//! VNRevival's extras are built from the same scripts ([`crate::extras`]). The message window, the choices and
//! the message log are the original's ([`crate::window`]) while the text
//! fits them and high contrast is off.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_lpp::ini::MainSys;
use overflow_lpp::script::{Arg, Text};
use overflow_lpp::text::Translation;
use serde::{Deserialize, Serialize};
use vnr_core::mods::{self, ModEntry};
use vnr_core::saves::Slots;
use vnr_core::ui::Surface;
use vnr_core::{
    BackendError, Canvas, Clip, Color, FPS, Font, FontChoice, FontFamily, Frame, GalleryEntry,
    GameOption, HistoryEntry, InputEvent, Key, Language, Mixer, MouseButton, Outline, ReplayScene,
    SaveData, Session, SessionEvent, Settings as PlayerSettings, Sprite, Start, TextStyle, Track,
};

use crate::assets::Assets;
use crate::extras::{self, CgEntry, Item};
use crate::gallery::{self, Gallery, Pick};
use crate::options::GameOptions;
use crate::scene::{self, Composed, HEIGHT, Layers, WIDTH};
use crate::screens::{self, Dir, Menu, MenuInput};
use crate::system::{GlobalFlags, HeardTracks, ReadMessages};
use crate::text::{self, Page};
use crate::transition::{self, Effect, Transition};
use crate::vm::{Code, Control, Host, Machine, Snapshot, Status};
use crate::window::{self, WindowStyle};

/// Mixer channels.
pub const CHANNEL_MUSIC: usize = 0;
pub const CHANNEL_SOUND: usize = 1;
/// Voices, of pages and of `play_voice`: the engine has one wave player
/// for both (`0x8c7b70`).
pub const CHANNEL_VOICE: usize = 2;

const DEFINE: &str = "DEFINE";
const TITLE: &str = "TITLE";
const START: &str = "START";
/// The original's H mode, which calls each scene it replays.
const HMODE: &str = "HMODE";
const STEP_BUDGET: usize = 200_000;
const TRANSLATION_OPTION: &str = "translation";
const SAVE_VERSION: u32 = 1;
/// `b20`: the chapter the save dialog names (set by `PRO.OBJ`,
/// `FIRSTn.OBJ`, `FASAn.OBJ` and `EPI1.OBJ`).
const CHAPTER_BYTE: usize = 20;

/// The save dialog's name for chapter `b20` (strings `0x421e7c` down to
/// `0x421e28`, format `0x421dfc`). 八日目 and 九日目 are never set.
fn chapter_name(b20: u8) -> Option<&'static str> {
    const NAMES: [&str; 11] = [
        "プロローグ",
        "初日",
        "二日目",
        "三日目",
        "四日目",
        "五日目",
        "六日目",
        "七日目",
        "八日目",
        "九日目",
        "エピローグ",
    ];
    NAMES.get(usize::from(b20)).copied()
}

/// History entries kept.
const HISTORY_LIMIT: usize = 300;

/// Lip sync: a step every 125 ms over 100 ms blocks of the voice; a block
/// is loud above 64 (`0x402e60`, `0x418060`).
const LIP_MS: u64 = 125;
const LIP_BLOCK: usize = 4410;
const LIP_LOUD: u16 = 64;
const LIP_CYCLE: [usize; 16] = [2, 0, 2, 1, 2, 1, 0, 2, 0, 1, 2, 1, 2, 0, 2, 1];
/// `.PCHR` frames and shake steps last 125 ms.
const STEP_MS: u64 = 125;
/// Staff roll pages are 13.3 s apart (`0x33f4` ms).
const ROLL_PAGE_MS: u64 = 0x33f4;

/// The message box, like Pure Mail's: it grows upwards when larger text
/// needs more room.
const BOX: (i32, i32, u32, u32) = (20, 424, 760, 166);
const BOX_TOP: i32 = 200;
const BOX_PADDING: f32 = 12.0;

/// The `[FontData]` slot of the speaker's name plate.
const SPEAKER_SLOT: i32 = 8;

/// Names a translation can give the hero by default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LppNames {
    pub family: Option<String>,
    pub given: Option<String>,
    pub family_reading: Option<String>,
    pub given_reading: Option<String>,
}

pub type LppMod = ModEntry<LppNames>;

/// One option of a choice (`choice_add value, seen, text`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceItem {
    pub value: i32,
    pub seen: bool,
    pub text: String,
}

/// One line of the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    speaker: Option<String>,
    text: String,
    voice: Option<String>,
    /// The page with its colours and sizes, for the original's log
    /// (saves made before it was kept show plain text).
    #[serde(default)]
    page: Page,
}

/// The original's message log (`MsgWin_Update` states 20000–`0x4ee9`):
/// the history entry shown in the middle, and the button under the
/// pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LogView {
    at: usize,
    hover: Option<usize>,
}

/// The log's buttons: `MESICON2.ICON` frames 4–7 (0–3 under the
/// pointer) at x = 768, and the pages each one moves (`0x407860`).
const LOG_BUTTONS: [(i32, isize); 4] = [(0, -3), (32, -1), (536, 1), (568, 3)];
const LOG_BUTTON_X: i32 = 768;
/// Space between the log's pages.
const LOG_GAP: f32 = 16.0;

/// The log button at (`x`, `y`).
fn log_button(x: i32, y: i32) -> Option<usize> {
    (LOG_BUTTON_X..LOG_BUTTON_X + 32)
        .contains(&x)
        .then(|| {
            LOG_BUTTONS
                .iter()
                .position(|&(top, _)| (top..top + 32).contains(&y))
        })
        .flatten()
}

/// Which screen a menu is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScreenKind {
    Title(i32),
    Map,
    Heart,
}

/// The map's stamina gauge going from the last map's value to the
/// current one (`0x402ff0` states 300–400): it shows the new value, then
/// alternates with the old one every 125 ms, eight times; input waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MapGauge {
    old: i32,
    new: i32,
    /// When the blinking started (after the fade-in).
    start: Option<u64>,
}

/// A `.PCHR` animation (`play_pchr`).
#[derive(Debug, Clone)]
struct Pchr {
    frames: Arc<Vec<Arc<Sprite>>>,
    x: i32,
    y: i32,
    /// Frames go over the characters (flag bit 0).
    after: bool,
    /// The last frame stays as the scene (flag `0x80`).
    keep: bool,
    plays: u64,
    start: u64,
    /// The scene without characters, and the characters alone.
    base: Canvas,
    chars: Vec<(Arc<Sprite>, i32, i32)>,
    shown: Option<usize>,
}

/// What the game is waiting for.
#[derive(Debug, Clone)]
enum Mode {
    Running,
    Message {
        page: Page,
        speaker: Option<String>,
        shown: usize,
        /// Frame until which a pause holds the text.
        hold: u64,
    },
    Choice {
        items: Vec<ChoiceItem>,
        hover: Option<usize>,
    },
    /// `wait`: until a frame; a click ends it unless `fixed`.
    Wait {
        until: u64,
        fixed: bool,
    },
    /// `wait` with flag `0x80`.
    Click,
    Transition,
    /// `wait_voice`: until the voice ends; a click ends it unless `fixed`.
    Voice {
        fixed: bool,
    },
    Screen {
        menu: Menu,
        kind: ScreenKind,
    },
    /// The original's CG gallery (`cg_mode 0` and `128`), as
    /// [`Engine::gallery`] holds it.
    Gallery,
    /// `cg_mode 1`: a CG of the gallery waits for confirm, or for its
    /// time in the slideshow (`0x4010f0` states 1000, `0x5dd`).
    CgWait {
        start: u64,
    },
    /// The staff roll waits for a page's time.
    Roll {
        until: u64,
    },
    Shake {
        start: u64,
        dx: i32,
        dy: i32,
        count: u64,
    },
    Pchr(Box<Pchr>),
    /// Stopped while the interface shows a screen.
    Paused,
    Ended(String),
}

/// The engine side: assets, presentation state and the commands.
pub struct Engine {
    assets: Assets,
    font: Font,
    font_choice: Option<FontChoice>,
    mixer: Option<Mixer>,
    frame: u64,
    mode: Mode,

    /// What the drawing commands staged, and its composition.
    layers: Layers,
    staged: Composed,
    /// What is on screen.
    shown_layers: Layers,
    shown: Composed,
    transition: Option<Transition>,
    /// Colour the scene becomes when the transition ends.
    leaves: Option<Color>,
    /// Screen offset of a shake.
    offset: (i32, i32),

    page: Page,
    /// The colour slot of the text (`{font p}`), kept from page to page.
    text_colour: i32,
    /// `[FontData]` `FontColorNN`: the text colours (`0xRRGGBB`).
    colours: Vec<Color>,
    speaker: Option<String>,
    /// The `voice` for the next page: name, "always play".
    voice: Option<(String, bool)>,
    voice_char: i32,
    choices: Vec<ChoiceItem>,
    window: bool,
    allow_save: bool,
    music: Option<(String, bool)>,

    /// Lip sync: the character whose mouth moves, the step, the last
    /// tick and the frame shown.
    lip_char: i32,
    lip_step: usize,
    lip_tick: u64,
    lip_frame: usize,

    /// The map's stamina gauge while it blinks.
    map_gauge: Option<MapGauge>,

    /// The original's message log, while it is open.
    log: Option<LogView>,

    /// The heart menu as `heart_menu 0` listed it, with the heroine last
    /// picked: modes 1 and 4 show it again (`HeartMenu_Open` `0x404580`).
    heart_menu: Option<Menu>,
    /// The original's CG gallery, kept from one `cg_mode` to the next.
    gallery: Option<Gallery>,
    /// Where the pointer last was.
    pointer: Option<(i32, i32)>,
    /// The thumbnails of the gallery's page shown, by page.
    thumbs: Option<(usize, Arc<gallery::Thumbs>)>,

    /// Staff roll: when page 0 started, and whether a click skipped it.
    roll_start: Option<u64>,
    roll_skipped: bool,

    skipping: bool,
    hidden: bool,
    auto: bool,
    reveal: f32,
    message_done: Option<u64>,
    /// Running the start-up unseen until the title, which then answers
    /// "new game".
    fast_start: bool,
    /// Started at the original title (`to_title` goes back to it).
    original_title: bool,
    /// Replaying a scene of the extras.
    replay: bool,
    asking_names: bool,
    event: Option<SessionEvent>,

    names: [String; 4],
    default_names: [String; 4],
    history: VecDeque<Entry>,
    options: GameOptions,
    player: PlayerSettings,
    global: GlobalFlags,
    read: ReadMessages,
    heard: HeardTracks,
    saves_dir: Option<PathBuf>,
    /// `MAINSYS.INI` settings (`ConfigNN`).
    config: Vec<u16>,
    unknown: std::collections::BTreeSet<u8>,
}

/// Shows the characters of `page` after `shown` whose time has come this
/// frame: each takes the player's character time (`cps`, `None` for
/// instant text) scaled by its own speed (`{offset p}`). `budget` keeps
/// the time left over between frames.
fn reveal(budget: &mut f32, cps: Option<f32>, page: &Page, shown: usize) -> usize {
    let total = page.text.chars().count();
    let Some(cps) = cps else {
        return total;
    };
    *budget += cps / FPS as f32;
    let mut shown = shown;
    while shown < total && *budget >= page.delay(shown) {
        *budget -= page.delay(shown);
        shown += 1;
    }
    if shown == total {
        *budget = 0.0;
    }
    shown
}

/// A `FontColorNN` value: `0xRRGGBB` (the glyph routines store its low
/// byte as the blue of the screen's BGR pixels, `0x417090`).
fn rgb(c: u32) -> Color {
    Color::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// `args[i]` as a file name.
fn name_arg(args: &[Arg], i: usize) -> String {
    match args.get(i) {
        Some(Arg::Name(n)) => n.clone(),
        _ => String::new(),
    }
}

fn text_arg(args: &[Arg], i: usize) -> Option<&Text> {
    match args.get(i) {
        Some(Arg::Text(t)) => Some(t),
        _ => None,
    }
}

fn frames_for(ms: u64) -> u64 {
    (ms * u64::from(FPS)).div_ceil(1000)
}

/// Runs a drawing command (`A1`–`A4`, `A8`–`AB`); returns whether `code`
/// is one. `shown` receives `canm_frame` target 0.
fn stage(
    layers: &mut Layers,
    staged: &mut Composed,
    shown: Option<&mut Canvas>,
    assets: &mut Assets,
    vm: &mut Machine,
    code: u8,
    args: &[Arg],
) -> bool {
    match code {
        0xA1 => layers.load_cg(&name_arg(args, 0)),
        0xA2 => layers.load_bg(&name_arg(args, 0)),
        0xA3 => {
            let slot = vm.arg(args, 0);
            layers.load_char(slot.max(0) as usize, &name_arg(args, 1));
        }
        0xA4 => layers.fill(vm.arg(args, 0) as u32),
        0xA8 => {
            let layer = vm.arg(args, 0);
            layers.load_canm(layer.max(0) as usize, &name_arg(args, 1));
        }
        0xA9 => {
            layers.drawn.clear();
            *staged = scene::compose_on(staged.canvas.clone(), layers, assets);
        }
        0xAA => {
            let target = vm.arg(args, 0);
            let layer = vm.arg(args, 1).max(0) as usize;
            let kind = vm.arg(args, 2) as u8;
            let frame = vm.arg(args, 3).max(0) as usize;
            if target == 0 {
                if let Some(shown) = shown {
                    scene::draw_frames(&staged.patches, shown, layer, kind, frame);
                }
            } else {
                scene::draw_frames(&staged.patches, &mut staged.canvas, layer, kind, frame);
                layers.drawn.push((layer, kind, frame));
            }
        }
        0xAB => {
            let slot = vm.arg(args, 0);
            let (x, y) = (vm.arg(args, 1), vm.arg(args, 2));
            layers.layer_pos(slot.max(0) as usize, x, y);
        }
        _ => return false,
    }
    true
}

/// A host that only stages pictures: runs `DEFINE.OBJ` and the
/// subroutines that stage gallery pictures, without playing anything.
struct Stager<'a> {
    assets: &'a mut Assets,
    layers: Layers,
    staged: Composed,
}

impl Host for Stager<'_> {
    fn command(&mut self, vm: &mut Machine, code: u8, args: &[Arg]) -> Control {
        stage(
            &mut self.layers,
            &mut self.staged,
            None,
            self.assets,
            vm,
            code,
            args,
        );
        Control::Continue
    }

    fn script(&mut self, name: &str) -> Result<Arc<Code>, String> {
        self.assets.script(name)
    }
}

/// A machine with `DEFINE.OBJ`'s subroutines and `config` as its `u`.
fn defined_machine(assets: &mut Assets, config: &[u16]) -> Result<Machine, String> {
    let mut vm = Machine::new();
    vm.vars.config = config.to_vec();
    vm.call(assets.script(DEFINE)?);
    let mut stager = Stager {
        assets,
        layers: Layers::default(),
        staged: Composed::black(),
    };
    match vm.run(&mut stager, STEP_BUDGET) {
        Status::Halted => Ok(vm),
        Status::Error(e) => Err(e),
        other => Err(format!("{DEFINE} did not end ({other:?})")),
    }
}

impl Engine {
    fn config(&self, slot: usize) -> i32 {
        i32::from(self.config.get(slot).copied().unwrap_or(0))
    }

    /// The `u` variables: `MAINSYS.INI`, then the game options.
    fn machine_config(&self) -> Vec<u16> {
        let mut config = self.config.clone();
        for (slot, value) in self.options.config() {
            if let Some(c) = config.get_mut(slot) {
                *c = value;
            }
        }
        config
    }

    fn channel_volume(&self, channel: usize) -> u16 {
        PlayerSettings::volume(match channel {
            CHANNEL_MUSIC => self.player.music,
            CHANNEL_SOUND => self.player.sound,
            _ => self.player.voice,
        })
    }

    fn apply_volumes(&self) {
        if let Some(mixer) = &self.mixer {
            for channel in [CHANNEL_MUSIC, CHANNEL_SOUND, CHANNEL_VOICE] {
                mixer.set_volume(channel, self.channel_volume(channel));
            }
        }
    }

    fn play(&self, channel: usize, clip: Option<Arc<Clip>>) {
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
        for channel in [CHANNEL_MUSIC, CHANNEL_SOUND, CHANNEL_VOICE] {
            self.stop(channel);
        }
    }

    fn playing(&self, channel: usize) -> bool {
        self.mixer.as_ref().is_some_and(|m| m.is_playing(channel))
    }

    /// `play_music`: song `TMnnn`.
    fn play_music(&mut self, name: &str, looping: bool) {
        self.music = Some((name.to_string(), looping));
        if let Some(n) = name.get(2..).and_then(|n| n.parse().ok()) {
            self.heard.hear(n);
        }
        let Some(mixer) = self.mixer.clone() else {
            return;
        };
        match self
            .assets
            .song(name)
            .and_then(|s| vnr_core::midi::stream(s, looping))
        {
            Some(stream) => {
                mixer.play_stream(CHANNEL_MUSIC, stream, self.channel_volume(CHANNEL_MUSIC))
            }
            None => mixer.stop(CHANNEL_MUSIC),
        }
    }

    /// Back to the state of a fresh start.
    fn reset(&mut self) {
        self.stop_all();
        self.mode = Mode::Running;
        self.layers = Layers::default();
        self.staged = Composed::black();
        self.shown_layers = Layers::default();
        self.shown = Composed::black();
        self.transition = None;
        self.leaves = None;
        self.offset = (0, 0);
        self.page = Page::default();
        self.text_colour = text::DEFAULT_COLOUR;
        self.speaker = None;
        self.voice = None;
        self.voice_char = 0;
        self.choices.clear();
        self.window = false;
        self.allow_save = false;
        self.music = None;
        self.lip_char = 0;
        self.lip_frame = 0;
        self.map_gauge = None;
        self.heart_menu = None;
        self.gallery = None;
        self.log = None;
        self.roll_start = None;
        self.roll_skipped = false;
        self.skipping = false;
        self.hidden = false;
        self.reveal = 0.0;
        self.message_done = None;
        self.fast_start = false;
        self.replay = false;
        self.asking_names = false;
        self.event = None;
        self.names = self.options.names(&self.default_names);
        self.history.clear();
    }

    fn engine_speed(&self, speed: i32) -> i32 {
        transition::speed(speed, self.config(4))
    }

    /// Shows the staged scene through `effect` at engine speed `speed`.
    fn present(&mut self, effect: Effect, speed: i32) {
        let old = self.shown.canvas.clone();
        self.shown = self.staged.clone();
        self.shown_layers = self.layers.clone();
        self.lip_frame = 0;
        let t = Transition::new(effect, old, self.frame, speed);
        self.leaves = t.leaves();
        if self.skipping || t.length_ms() == 0 {
            self.transition = None;
            self.finish_transition();
        } else {
            self.transition = Some(t);
        }
    }

    /// What happens once a transition is over.
    fn finish_transition(&mut self) {
        self.transition = None;
        if let Some(colour) = self.leaves.take() {
            self.shown.canvas.clear(colour);
            self.staged.canvas.clear(colour);
        }
    }

    /// The fade-in of a screen (`0x40c1b0`) for an engine speed.
    fn screen_effect(&self, from_black: bool) -> Effect {
        let smooth = self.config(17) != 0;
        if self.config(4) == 0 {
            Effect::Cut(None)
        } else if from_black {
            let tint = |white, into| {
                if smooth {
                    Effect::Tint { white, into }
                } else {
                    Effect::DitherTint { white, into }
                }
            };
            tint(false, false)
        } else if smooth {
            Effect::Fade
        } else {
            Effect::Dither
        }
    }

    /// Opens a menu screen over the staged scene.
    fn open_screen(&mut self, menu: Menu, kind: ScreenKind, fade: Option<(bool, i32)>) -> Control {
        let mut picture = self.staged.clone();
        self.draw_menu(&menu, &mut picture.canvas);
        self.show_screen(picture, fade);
        self.mode = Mode::Screen { menu, kind };
        Control::Yield
    }

    /// Shows a screen's picture, faded in (`0x40c1b0`) or at once.
    fn show_screen(&mut self, picture: Composed, fade: Option<(bool, i32)>) {
        self.window = false;
        let old = self.shown.canvas.clone();
        self.shown = picture;
        self.transition = match fade {
            Some((from_black, speed)) if !self.skipping => {
                let effect = self.screen_effect(from_black);
                let t = Transition::new(effect, old, self.frame, speed);
                (t.length_ms() > 0).then_some(t)
            }
            _ => None,
        };
    }

    /// `cg_mode n` (`0x4023a0`): 0 opens the gallery on its first page,
    /// 1 waits on the CG shown, and any other value shows the gallery
    /// again where it was, or in the slideshow goes on to the next CG
    /// at once.
    fn cg_mode(&mut self, vm: &mut Machine, args: &[Arg]) -> Control {
        let mode = vm.arg(args, 0);
        if mode == 1 {
            self.mode = Mode::CgWait { start: self.frame };
            return Control::Yield;
        }
        let mut gallery = match self.gallery.take() {
            Some(gallery) if mode != 0 => gallery,
            _ => Gallery::new(self.pointer),
        };
        if mode != 0
            && let Some(next) = gallery.next_in_show()
        {
            vm.vars.set_word(1, next);
            self.gallery = Some(gallery);
            return Control::Continue;
        }
        refresh_gallery(&mut gallery, vm);
        self.gallery = Some(gallery);
        self.open_gallery()
    }

    /// Shows the gallery's page over the staged scene, faded in at speed
    /// 3 − `Config04` (states 0 and 10).
    fn open_gallery(&mut self) -> Control {
        let mut picture = self.staged.clone();
        self.draw_gallery(&mut picture.canvas);
        let speed = (3 - self.config(4)).clamp(-2, 2);
        self.show_screen(picture, Some((false, speed)));
        self.mode = Mode::Gallery;
        Control::Yield
    }

    fn draw_gallery(&mut self, canvas: &mut Canvas) {
        let Some(gallery) = &self.gallery else {
            return;
        };
        let page = gallery.page;
        if self.thumbs.as_ref().is_none_or(|(p, _)| *p != page) {
            let thumbs = self.assets.thumbnails(&gallery.thumbnails());
            self.thumbs = Some((page, Arc::new(thumbs.unwrap_or_default())));
        }
        let frames = self.assets.frames(gallery::PACK, "PRGB");
        if let (Some(gallery), Some(frames), Some((_, thumbs))) =
            (&self.gallery, frames, &self.thumbs)
        {
            gallery.draw(canvas, &frames, thumbs);
        }
    }

    /// Redraws the gallery on show.
    fn redraw_gallery(&mut self) {
        let mut canvas = self.staged.canvas.clone();
        self.draw_gallery(&mut canvas);
        self.shown.canvas = canvas;
    }

    /// Draws the original's window into the picture, under the text
    /// (`draw_text_box`): the darkened band and the mark of a page waiting
    /// for a click while the page fits the window, or the choices' rows
    /// while every option fits on one.
    fn draw_window(&mut self, canvas: &mut Canvas, now: u64) {
        if let Some(view) = self.log {
            // The scene at half or a quarter of its brightness, or black
            // without `Config24` (`0x407860`), and the buttons.
            if self.config(24) == 0 {
                canvas.clear(Color::BLACK);
            } else {
                window::darken(canvas, self.config(18) != 0);
            }
            if let Some(frames) = self.assets.frames("MESICON2", "ICON") {
                for (b, &(y, _)) in LOG_BUTTONS.iter().enumerate() {
                    let frame = if view.hover == Some(b) { b } else { b + 4 };
                    if let Some(sprite) = frames.get(frame) {
                        canvas.draw(sprite, LOG_BUTTON_X, y, 255);
                    }
                }
            }
            return;
        }
        let choice = matches!(self.mode, Mode::Choice { .. });
        if self.hidden || !(self.window || choice) || self.player.high_contrast {
            return;
        }
        let size = self.player.text_px();
        let line = self.player.line_height(size);
        let style = WindowStyle::new(self.config(17), self.config(18));
        match &self.mode {
            Mode::Message {
                page,
                speaker,
                shown,
                ..
            } => {
                let lines = layout_page(&mut self.font, page, size, window::TEXT_WIDTH);
                let height = page_height(&self.player, &lines, speaker.is_some(), line);
                if height > window::TEXT_HEIGHT + 2.0 {
                    return;
                }
                window::darken_window(canvas, style);
                let Some(done) = self
                    .message_done
                    .filter(|_| *shown >= page.text.chars().count())
                else {
                    return;
                };
                if let Some(frames) = self.assets.frames("MESICON", "ICON") {
                    let ms = now.saturating_sub(done) * 1000 / u64::from(FPS);
                    let step = (ms / window::MARK_STEP_MS) as usize;
                    let cycle = window::MARK_CYCLE;
                    let frame = cycle[step % cycle.len()] + if self.auto { 4 } else { 0 };
                    if let Some(sprite) = frames.get(frame) {
                        let (x, y) = window::MARK_POS;
                        canvas.draw(sprite, x, y, 255);
                    }
                }
            }
            Mode::Choice { items, hover } => {
                if let Some((x, top, w)) = choice_layout(&mut self.font, items, size, false) {
                    for (i, item) in items.iter().enumerate() {
                        let y = top + i as i32 * window::CHOICE_ROW;
                        let selected = *hover == Some(i);
                        window::choice_row(canvas, (x, y, w), selected, item.seen, style.soft);
                    }
                }
            }
            _ => {}
        }
    }

    /// Where each choice is, for the pointer.
    fn choice_rects(&mut self) -> Vec<(i32, i32, u32, u32)> {
        let Mode::Choice { items, .. } = &self.mode else {
            return Vec::new();
        };
        let size = self.player.text_px();
        let count = items.len();
        match choice_layout(&mut self.font, items, size, self.player.high_contrast) {
            Some((x, top, w)) => (0..count)
                .map(|i| {
                    let y = top + i as i32 * window::CHOICE_ROW;
                    (x, y, w, window::CHOICE_ROW as u32)
                })
                .collect(),
            None => {
                let line = self.player.line_height(size);
                (0..count).map(|i| choice_rect(i, count, line)).collect()
            }
        }
    }

    fn draw_menu(&mut self, menu: &Menu, canvas: &mut Canvas) {
        if let Some(frames) = self.assets.frames(menu.pack, "PRGB") {
            menu.draw(canvas, &frames);
        }
    }

    /// Redraws the screen of the menu on show.
    fn redraw_screen(&mut self) {
        let Mode::Screen { menu, .. } = &self.mode else {
            return;
        };
        let menu = menu.clone();
        let mut canvas = self.staged.canvas.clone();
        self.draw_menu(&menu, &mut canvas);
        self.shown.canvas = canvas;
    }

    fn has_saves(&self) -> bool {
        (self.saves_dir.as_ref()).is_some_and(|dir| {
            Slots::new(dir.clone())
                .summaries()
                .iter()
                .any(Option::is_some)
        })
    }

    /// Keeps the global flags and the playthroughs finished.
    fn keep_globals(&mut self, vm: &Machine) {
        let new = self.global.merge_block(&vm.vars.flags);
        if (self.global.merge_plays(&vm.vars.bytes) || new)
            && let Err(e) = self.global.store()
        {
            eprintln!("could not save the global flags: {e}");
        }
    }

    fn push_history(&mut self, entry: Entry) {
        if entry.text.trim().is_empty() {
            return;
        }
        if self.history.len() == HISTORY_LIMIT {
            self.history.pop_front();
        }
        self.history.push_back(entry);
    }

    /// `show_text`: shows the page built so far.
    fn show_text(&mut self, vm: &Machine) -> Control {
        let page = std::mem::take(&mut self.page);
        let voice = self.voice.take();
        if page.is_empty() {
            return Control::Continue;
        }
        // The voice plays when flagged, or when the speaking character's
        // voice is on (`MsgWin_Update` state 0).
        let k = self.voice_char;
        let character_on = (2..=9).contains(&k) && self.options.voices[(k - 2) as usize];
        let voice = voice.filter(|(_, always)| *always || character_on);
        if let Some((name, _)) = &voice {
            let clip = self.assets.sound(name);
            self.play(CHANNEL_VOICE, clip);
            self.lip_char = k;
            self.lip_step = 0;
        }
        if let Some((script, pc)) = vm.position() {
            let new = self.read.mark(script, pc);
            if new && self.skipping && !self.fast_start && !self.player.skip_unread {
                self.skipping = false;
            }
        }
        self.window = true;
        self.message_done = None;
        self.push_history(Entry {
            speaker: self.speaker.clone(),
            text: page.text.clone(),
            voice: voice.map(|(n, _)| n),
            page: page.clone(),
        });
        self.mode = Mode::Message {
            page,
            speaker: self.speaker.clone(),
            shown: 0,
            hold: 0,
        };
        Control::Yield
    }

    /// `play_pchr name, flags, x, y, repeat, sound`.
    fn play_pchr(&mut self, vm: &mut Machine, args: &[Arg]) -> Control {
        if self.config(25) == 0 {
            return Control::Continue;
        }
        let name = name_arg(args, 0);
        let flags = vm.arg(args, 1);
        let (x, y) = (vm.arg(args, 2), vm.arg(args, 3));
        let repeat = vm.arg(args, 4).max(1) as u64;
        let sound = name_arg(args, 5);
        let Some(frames) = self.assets.frames(&name, "PCHR").filter(|f| !f.is_empty()) else {
            return Control::Continue;
        };
        let mut bare = self.layers.clone();
        bare.chars = [None, None];
        let base = scene::compose(&bare, &mut self.assets).canvas;
        let chars = (0..2)
            .filter_map(|slot| {
                let name = self.layers.chars[slot].as_ref()?;
                let sprite = self.assets.picture(name, "CHAR")?;
                let (x, y) = self.layers.pos[slot];
                Some((sprite, x, y))
            })
            .collect();
        // The message window closes and the playing voice stops; the
        // sound plays on the voice's wave player (`Cmd_PlayPchr`
        // `0x40a5d0`).
        self.window = false;
        self.stop(CHANNEL_VOICE);
        self.lip_char = 0;
        if !sound.starts_with('@') {
            let clip = self.assets.sound(&sound);
            self.play(CHANNEL_VOICE, clip);
        }
        self.mode = Mode::Pchr(Box::new(Pchr {
            frames,
            x,
            y,
            after: flags & 1 != 0,
            keep: flags & 0x80 != 0,
            plays: repeat,
            start: self.frame,
            base,
            chars,
            shown: None,
        }));
        Control::Yield
    }

    /// Advances a `.PCHR` animation; returns whether it is over.
    fn tick_pchr(&mut self) -> bool {
        let Mode::Pchr(p) = &mut self.mode else {
            return true;
        };
        let step = (self.frame - p.start) * 1000 / u64::from(FPS) / STEP_MS;
        let total = p.frames.len() as u64 * p.plays;
        let index = (step.min(total - 1) % p.frames.len() as u64) as usize;
        if p.shown != Some(index) {
            let mut canvas = p.base.clone();
            let frame = &p.frames[index];
            if !p.after {
                canvas.draw(frame, p.x, p.y, 255);
            }
            for (sprite, x, y) in &p.chars {
                canvas.draw(sprite, *x, *y, 255);
            }
            if p.after {
                canvas.draw(frame, p.x, p.y, 255);
            }
            self.shown.canvas = canvas;
            p.shown = Some(index);
        }
        let sound = (self.mixer.as_ref()).is_some_and(|m| m.is_playing(CHANNEL_VOICE));
        if step < total || sound && !self.skipping {
            return false;
        }
        let keep = p.keep;
        if keep {
            // The last frame becomes the scene; every layer is cleared.
            self.layers = Layers::default();
            self.staged.canvas = self.shown.canvas.clone();
            self.staged.patches.clear();
        } else {
            self.staged = scene::compose(&self.layers, &mut self.assets);
            self.shown = self.staged.clone();
        }
        self.shown_layers = self.layers.clone();
        true
    }

    /// Moves the mouth of the speaking character (`0x402e60`).
    fn move_mouths(&mut self) {
        if self.lip_char < 2 || self.shown.patches.is_empty() || self.transition.is_some() {
            return;
        }
        let tick = self.frame * 1000 / u64::from(FPS) / LIP_MS;
        if tick == self.lip_tick {
            return;
        }
        self.lip_tick = tick;
        let peak = (self.mixer.as_ref())
            .filter(|_| !self.skipping)
            .and_then(|m| m.peak(CHANNEL_VOICE, LIP_BLOCK));
        let frame = match peak {
            Some(p) if p > LIP_LOUD => {
                let f = LIP_CYCLE[self.lip_step % LIP_CYCLE.len()];
                self.lip_step += 1;
                f
            }
            _ => {
                if peak.is_none() {
                    self.lip_step = 0;
                }
                0
            }
        };
        if frame != self.lip_frame {
            self.lip_frame = frame;
            let shown = &mut self.shown;
            scene::draw_mouths(
                &shown.patches,
                &mut shown.canvas,
                self.lip_char as u8,
                frame,
            );
        }
    }

    fn report_unknown(&mut self, code: u8) {
        if self.unknown.insert(code) {
            eprintln!("engine command {code:#04x} is not implemented");
        }
    }
}

impl Host for Engine {
    fn command(&mut self, vm: &mut Machine, code: u8, args: &[Arg]) -> Control {
        if stage(
            &mut self.layers,
            &mut self.staged,
            Some(&mut self.shown.canvas),
            &mut self.assets,
            vm,
            code,
            args,
        ) {
            return Control::Continue;
        }
        match code {
            0x80 => {
                if let Some(t) = text_arg(args, 0) {
                    self.page.push(t, &self.names, &mut self.text_colour);
                }
            }
            0x81 => return self.show_text(vm),
            0x82 => self.window = true,
            0x83 => self.window = false,
            0x84 => {
                self.speaker = text_arg(args, 0).and_then(|t| text::speaker(t, &self.names));
            }
            0x85 => {
                self.choices.clear();
                self.window = false;
            }
            0x86 => {
                let value = vm.arg(args, 0);
                let seen = vm.arg(args, 1) != 0;
                let text =
                    text_arg(args, 2).map_or_else(String::new, |t| text::plain(t, &self.names));
                self.choices.push(ChoiceItem { value, seen, text });
            }
            0x87 => {
                let initial = vm.arg(args, 0);
                if self.choices.is_empty() {
                    return Control::Continue;
                }
                self.skipping &= self.fast_start;
                let hover = self.choices.iter().position(|c| c.value == initial);
                self.mode = Mode::Choice {
                    items: self.choices.clone(),
                    hover: hover.or(Some(0)),
                };
                return Control::Yield;
            }
            // `read_flag`: VNRevival keeps its own record of what was read.
            0x88 => {}
            0x89 => {
                let always = vm.arg(args, 1) != 0;
                self.voice = Some((name_arg(args, 0), always));
            }
            0xA0 => {
                // The message window closes first (`Cmd_Transition`).
                self.window = false;
                let effect = vm.arg(args, 0);
                let speed = self.engine_speed(vm.arg(args, 1));
                let smooth = self.config(17) != 0;
                let Some(code) = transition::code(effect, smooth, self.config(4) == 0) else {
                    return Control::Continue;
                };
                let assets = &mut self.assets;
                let effect = Effect::load(code, |name, ext| assets.mask(name, ext));
                self.present(effect, speed);
                if self.transition.is_some() {
                    self.mode = Mode::Transition;
                    return Control::Yield;
                }
            }
            0xA5 => return self.play_pchr(vm, args),
            0xA6 => {
                // The message window closes first (`Cmd_Shake` `0x40a800`).
                self.window = false;
                let (dx, dy) = (vm.arg(args, 0), vm.arg(args, 1));
                let count = vm.arg(args, 2).max(0) as u64;
                if self.skipping || count == 0 {
                    return Control::Continue;
                }
                self.mode = Mode::Shake {
                    start: self.frame,
                    dx,
                    dy,
                    count,
                };
                return Control::Yield;
            }
            0xA7 => {
                // `load_cg_variant name, hair, ponpon` (never used).
                let mut name = name_arg(args, 0);
                let suffix = match (vm.arg(args, 1) != 0, vm.arg(args, 2) != 0) {
                    (true, true) => "_HP",
                    (true, false) => "_H",
                    (false, true) => "_P",
                    _ => "",
                };
                if self.assets.has_picture(&format!("{name}{suffix}.CRGB")) {
                    name.push_str(suffix);
                }
                self.layers.load_cg(&name);
            }
            0xC0 => {
                let looping = vm.arg(args, 1) != 0;
                self.play_music(&name_arg(args, 0), looping);
            }
            0xC1 => {
                self.music = None;
                self.stop(CHANNEL_MUSIC);
            }
            0xC2 => {
                let ms = match vm.arg(args, 0) {
                    1 => 500,
                    2 => 2000,
                    3 => 250,
                    4 => 4000,
                    _ => 1000,
                };
                self.music = None;
                if let Some(mixer) = &self.mixer {
                    mixer.fade_out(CHANNEL_MUSIC, ms * 44_100 / 1000);
                }
            }
            0xC4 => {
                // The playing voice stops first; skipping plays none
                // (`Cmd_PlayAdp4` `0x40ae10`).
                self.stop(CHANNEL_VOICE);
                if !self.skipping {
                    let clip = self.assets.sound(&name_arg(args, 0));
                    self.play(CHANNEL_VOICE, clip);
                    self.lip_char = self.voice_char;
                    self.lip_step = 0;
                }
            }
            0xC5 => self.stop(CHANNEL_VOICE),
            0xC6 => {
                // States 0xc600-0xc602: the voice stops when the wait ends.
                if self.skipping || !self.playing(CHANNEL_VOICE) {
                    self.stop(CHANNEL_VOICE);
                    return Control::Continue;
                }
                self.mode = Mode::Voice {
                    fixed: vm.arg(args, 0) & 1 != 0,
                };
                return Control::Yield;
            }
            0xC7 => self.voice_char = vm.arg(args, 0),
            0xF2 => {
                let ms = vm.arg(args, 0).max(0) as u64;
                let flags = vm.arg(args, 1);
                if flags & 0x80 != 0 {
                    if self.skipping {
                        return Control::Continue;
                    }
                    self.message_done = None;
                    self.mode = Mode::Click;
                } else {
                    if self.skipping {
                        return Control::Continue;
                    }
                    self.mode = Mode::Wait {
                        until: self.frame + frames_for(ms),
                        fixed: flags & 1 != 0,
                    };
                }
                return Control::Yield;
            }
            0xF3 => {
                if self.replay {
                    return Control::Continue;
                }
                self.event = Some(SessionEvent::AskOptions);
                self.asking_names = true;
                self.mode = Mode::Paused;
                return Control::Yield;
            }
            0xF4 => {
                // The gauge shows the stamina of the last map (`w132`),
                // then blinks to the current one (`w130`), which becomes
                // the last (`Map_Open` `0x404230`).
                let old = screens::gauge(vm.vars.word(132));
                let new = screens::gauge(vm.vars.word(130));
                vm.vars.set_word(132, vm.vars.word(130));
                self.map_gauge = Some(MapGauge {
                    old,
                    new,
                    start: None,
                });
                let speed = (3 - self.config(4)).clamp(-2, 2);
                return self.open_screen(
                    screens::map(&vm.vars, old),
                    ScreenKind::Map,
                    Some((true, speed)),
                );
            }
            0xF5 => self.keep_globals(vm),
            0xF6 => self.allow_save = vm.arg(args, 0) != 0,
            0xF7 => vm.vars.set_word(1, if self.has_saves() { -1 } else { 0 }),
            0xF8 => {
                self.event = Some(SessionEvent::OpenLoad);
                self.mode = Mode::Paused;
                return Control::Yield;
            }
            0xF9 => {
                self.keep_globals(vm);
                // Back to the original title: `START.OBJ`, as on later
                // loads (`Script_LoadTitleOrStart` `0x409710`).
                if self.original_title
                    && let Ok(start) = self.assets.script(START)
                {
                    vm.stop();
                    vm.goto(start);
                    self.stop_all();
                    self.window = false;
                    self.allow_save = false;
                    return Control::Continue;
                }
                self.event = Some(SessionEvent::ToMenu);
                self.mode = Mode::Paused;
                return Control::Yield;
            }
            0xFA => {
                let mode = vm.arg(args, 0);
                let menu = match self.heart_menu.take() {
                    Some(menu) if mode != 0 => menu,
                    _ => screens::heart(&vm.vars),
                };
                self.heart_menu = Some(menu.clone());
                if mode == 4 {
                    // Only drawn into the staged scene, and every layer
                    // is cleared so that `redraw` keeps it.
                    if let Some(frames) = self.assets.frames(menu.pack, "PRGB") {
                        menu.draw(&mut self.staged.canvas, &frames);
                    }
                    self.layers.clear();
                    return Control::Continue;
                }
                let fade = (mode == 0).then(|| (true, (3 - self.config(4)).clamp(-2, 2)));
                return self.open_screen(menu, ScreenKind::Heart, fade);
            }
            0xFB => return self.cg_mode(vm, args),
            0xFC => {
                let mode = vm.arg(args, 0);
                if self.fast_start && mode == 0 {
                    // A new game from VNRevival's menu: start at once.
                    self.fast_start = false;
                    self.skipping = false;
                    vm.vars.set_word(1, 0);
                    return Control::Continue;
                }
                let first = vm.vars.word(1);
                let menu = screens::title(mode, &vm.vars, first);
                let speed = (5 - self.config(4)).clamp(-2, 2);
                return self.open_screen(menu, ScreenKind::Title(mode), Some((false, speed)));
            }
            0xFD => {
                let page = vm.arg(args, 0).max(0) as u64;
                if page == 0 || self.roll_start.is_none() {
                    self.roll_start = Some(self.frame);
                    self.roll_skipped = false;
                }
                let until = self.roll_start.unwrap_or(self.frame) + frames_for(page * ROLL_PAGE_MS);
                if self.roll_skipped || self.skipping || self.frame >= until {
                    return self.roll_page();
                }
                self.mode = Mode::Roll { until };
                return Control::Yield;
            }
            _ => self.report_unknown(code),
        }
        Control::Continue
    }

    fn script(&mut self, name: &str) -> Result<Arc<Code>, String> {
        self.assets.script(name)
    }
}

impl Engine {
    /// Shows a staff roll page: a fade at speed −1, or 2 once skipped.
    fn roll_page(&mut self) -> Control {
        let speed = if self.roll_skipped { 2 } else { -1 };
        let effect = if self.config(17) == 0 {
            Effect::Dither
        } else {
            Effect::Fade
        };
        self.present(effect, speed);
        if self.transition.is_some() {
            self.mode = Mode::Transition;
            return Control::Yield;
        }
        self.mode = Mode::Running;
        Control::Continue
    }
}

/// Marks the gallery's page from the flags as the script reads them and
/// the `ConfigNN` settings.
fn refresh_gallery(gallery: &mut Gallery, vm: &Machine) {
    let config = |slot: usize| vm.vars.config.get(slot).is_some_and(|&v| v != 0);
    gallery.refresh(|n| vm.flag(n), config);
}

/// A save.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SaveFile {
    version: u32,
    machine: Snapshot,
    layers: Layers,
    music: Option<(String, bool)>,
    window: bool,
    speaker: Option<String>,
    voice_char: i32,
    allow_save: bool,
    names: [String; 4],
    history: Vec<Entry>,
    mode: SavedMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum SavedMode {
    Message { page: Page, speaker: Option<String> },
    Choice { items: Vec<ChoiceItem> },
}

/// The game.
pub struct Game {
    title: String,
    root: PathBuf,
    entry: Option<String>,
    vm: Machine,
    engine: Engine,
    data_dir: Option<PathBuf>,
    mods_dir: Option<PathBuf>,
    mods: Vec<LppMod>,
    overlay: bool,
    /// The extras, read from the scripts on first use.
    gallery: Option<Vec<CgEntry>>,
    songs: Option<Vec<Item>>,
    scenes: Option<Vec<Item>>,
    /// A machine that stages gallery pictures.
    stager: Option<Machine>,
}

/// The scripts in which "unlock all" shows every kept flag as set (see
/// [`Machine::reveal_in`]): the title enables おまけ from `f4000` and the
/// extras screens show what the kept flags hold; scenes replayed from
/// them run other scripts and read the real flags.
fn revealed(unlock_all: bool) -> Vec<&'static str> {
    if unlock_all {
        vec![START, DEFINE, "CGMODE", "BGMMODE", HMODE]
    } else {
        Vec::new()
    }
}

impl Game {
    pub fn new(
        root: &Path,
        title: String,
        entry: Option<&str>,
        font: Option<PathBuf>,
    ) -> Result<Self, BackendError> {
        let assets = Assets::open(root)?;
        let ini = vnr_core::find_ci(root, "MAINSYS.INI")
            .and_then(|p| std::fs::read(p).ok())
            .map(|d| MainSys::parse(&d))
            .unwrap_or_else(|| MainSys::parse(b""));
        let mut default_names: [String; 4] = ["伊能", "歩", "いのう", "あゆむ"].map(String::from);
        for (slot, name) in default_names.iter_mut().zip(&ini.names) {
            if !name.is_empty() {
                slot.clone_from(name);
            }
        }
        let (font, font_choice) = match &font {
            Some(path) => (Font::load(path, 0)?, None),
            None => {
                let choice = FontChoice::default();
                (choice.load(FontFamily::Gothic)?, Some(choice))
            }
        };
        let options = GameOptions::default();
        let engine = Engine {
            assets,
            font,
            font_choice,
            mixer: None,
            frame: 0,
            mode: Mode::Running,
            layers: Layers::default(),
            staged: Composed::black(),
            shown_layers: Layers::default(),
            shown: Composed::black(),
            transition: None,
            leaves: None,
            offset: (0, 0),
            page: Page::default(),
            text_colour: text::DEFAULT_COLOUR,
            colours: ini.fonts.iter().map(|f| rgb(f.color)).collect(),
            speaker: None,
            voice: None,
            voice_char: 0,
            choices: Vec::new(),
            window: false,
            allow_save: false,
            music: None,
            lip_char: 0,
            lip_step: 0,
            lip_tick: 0,
            lip_frame: 0,
            map_gauge: None,
            log: None,
            heart_menu: None,
            gallery: None,
            pointer: None,
            thumbs: None,
            roll_start: None,
            roll_skipped: false,
            skipping: false,
            hidden: false,
            auto: false,
            reveal: 0.0,
            message_done: None,
            fast_start: false,
            original_title: false,
            replay: false,
            asking_names: false,
            event: None,
            names: options.names(&default_names),
            default_names,
            history: VecDeque::new(),
            options,
            player: PlayerSettings::default(),
            global: GlobalFlags::default(),
            read: ReadMessages::default(),
            heard: HeardTracks::default(),
            saves_dir: None,
            config: ini.config.to_vec(),
            unknown: std::collections::BTreeSet::new(),
        };
        Ok(Self {
            title,
            root: root.to_path_buf(),
            entry: entry.map(str::to_string),
            vm: Machine::new(),
            engine,
            data_dir: None,
            mods_dir: None,
            mods: Vec::new(),
            overlay: false,
            gallery: None,
            songs: None,
            scenes: None,
            stager: None,
        })
    }

    /// Sets the folder of the game's own data and reads it.
    pub fn set_data_dir(&mut self, dir: Option<PathBuf>) {
        self.engine.saves_dir.clone_from(&dir);
        self.data_dir = dir;
        let Some(dir) = &self.data_dir else {
            return;
        };
        let original = vnr_core::resolve_ci(&self.root, "SAVEDATA");
        let e = &mut self.engine;
        e.global = GlobalFlags::open(dir.join("global.json"), original.as_deref());
        e.options = GameOptions::load(dir);
        e.names = e.options.names(&e.default_names);
        e.heard = HeardTracks::open(dir.join("music.json"));
        e.read = ReadMessages::open(dir.join("read.json"));
        self.stager = None;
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
        let wanted = self.engine.options.translation.clone();
        if let Err(e) = self.use_translation(wanted.as_deref()) {
            eprintln!("could not use the translation: {e}");
            if let Err(e) = self.use_translation(None) {
                eprintln!("could not go back to the original text: {e}");
            }
        }
    }

    /// Shows the texts of mod `id`, or the original ones.
    fn use_translation(&mut self, id: Option<&str>) -> Result<(), String> {
        let loaded = match id {
            Some(id) => {
                let dir = self.mods_dir.as_deref().ok_or("there is no mods folder")?;
                let entry = (self.mods.iter())
                    .find(|m| m.id == id)
                    .ok_or_else(|| format!("there is no mod {id} in {}", dir.display()))?
                    .clone();
                let (translation, issues) = Translation::load_dir(&mods::text_dir(&dir.join(id)))
                    .map_err(|e| e.to_string())?;
                mods::report(id, &issues);
                Some((entry, translation))
            }
            None => None,
        };
        let e = &mut self.engine;
        let mut defaults: [String; 4] = ["伊能", "歩", "いのう", "あゆむ"].map(String::from);
        if let Some(ini) = vnr_core::find_ci(&self.root, "MAINSYS.INI")
            .and_then(|p| std::fs::read(p).ok())
            .map(|d| MainSys::parse(&d))
        {
            for (slot, name) in defaults.iter_mut().zip(&ini.names) {
                if !name.is_empty() {
                    slot.clone_from(name);
                }
            }
        }
        if let Some((entry, _)) = &loaded {
            let n = &entry.info.names;
            for (slot, name) in
                defaults
                    .iter_mut()
                    .zip([&n.family, &n.given, &n.family_reading, &n.given_reading])
            {
                if let Some(name) = name {
                    slot.clone_from(name);
                }
            }
        }
        e.default_names = defaults;
        e.assets
            .set_translation(loaded.map(|(entry, t)| (entry.id, t)));
        self.gallery = None;
        self.songs = None;
        self.scenes = None;
        self.stager = None;
        // The running scripts are read again, translated.
        if self.vm.is_running() {
            let snapshot = self.vm.snapshot();
            let config = self.vm.vars.config.clone();
            let mut vm = defined_machine(&mut self.engine.assets, &config)?;
            vm.restore(&snapshot, &mut self.engine)?;
            vm.vars.config = config;
            vm.reveal_in = revealed(self.engine.player.unlock_all);
            self.vm = vm;
        }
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
        let value = (self.engine.options.translation.as_ref())
            .filter(|id| choices.iter().any(|(c, _)| c == *id))
            .cloned()
            .unwrap_or_default();
        let folder = (self.mods_dir.as_ref()).map_or_else(String::new, |d| d.display().to_string());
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

    /// A machine with the subroutines defined and the variables of a
    /// fresh start.
    fn fresh_machine(&mut self) -> Result<Machine, String> {
        let config = self.engine.machine_config();
        let mut vm = defined_machine(&mut self.engine.assets, &config)?;
        vm.reveal_in = revealed(self.engine.player.unlock_all);
        self.engine.global.apply(&mut vm.vars.flags);
        self.engine.global.apply_plays(&mut vm.vars.bytes);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_millis() as u32);
        vm.vars.seed(seed);
        Ok(vm)
    }

    /// Starts `script` from a clean state.
    fn boot(&mut self, script: &str) -> Result<(), String> {
        let mut vm = self.fresh_machine()?;
        let code = self.engine.assets.script(script)?;
        vm.goto(code);
        self.vm = vm;
        let original_title = self.engine.original_title;
        self.engine.reset();
        self.engine.original_title = original_title;
        Ok(())
    }

    fn save_state(&self) -> Result<(SaveFile, String), String> {
        let e = &self.engine;
        let (mode, excerpt) = match &e.mode {
            Mode::Message { page, speaker, .. } => (
                SavedMode::Message {
                    page: page.clone(),
                    speaker: speaker.clone(),
                },
                page.text.clone(),
            ),
            Mode::Choice { items, .. } => (
                SavedMode::Choice {
                    items: items.clone(),
                },
                (items.iter().map(|c| c.text.as_str()))
                    .collect::<Vec<_>>()
                    .join(" / "),
            ),
            _ => return Err("the game can only be saved while it waits for you".into()),
        };
        let save = SaveFile {
            version: SAVE_VERSION,
            machine: self.vm.snapshot(),
            layers: e.shown_layers.clone(),
            music: e.music.clone(),
            window: e.window,
            speaker: e.speaker.clone(),
            voice_char: e.voice_char,
            allow_save: e.allow_save,
            names: e.names.clone(),
            history: e.history.iter().cloned().collect(),
            mode,
        };
        Ok((save, excerpt))
    }

    fn restore(&mut self, save: SaveFile) -> Result<(), String> {
        let mut vm = self.fresh_machine()?;
        let config = vm.vars.config.clone();
        vm.restore(&save.machine, &mut self.engine)?;
        vm.vars.config = config;
        self.engine.global.apply(&mut vm.vars.flags);
        self.engine.global.apply_plays(&mut vm.vars.bytes);
        self.vm = vm;
        let original_title = self.engine.original_title;
        let e = &mut self.engine;
        e.reset();
        e.original_title = original_title;
        e.layers = save.layers;
        e.staged = scene::compose(&e.layers, &mut e.assets);
        for &(layer, kind, frame) in &e.layers.drawn {
            scene::draw_frames(&e.staged.patches, &mut e.staged.canvas, layer, kind, frame);
        }
        e.shown = e.staged.clone();
        e.shown_layers = e.layers.clone();
        if let Some((name, looping)) = save.music {
            e.play_music(&name, looping);
        }
        e.window = save.window;
        e.speaker = save.speaker;
        e.voice_char = save.voice_char;
        e.allow_save = save.allow_save;
        e.names = save.names;
        e.history = save.history.into();
        e.mode = match save.mode {
            SavedMode::Message { page, speaker } => Mode::Message {
                shown: page.text.chars().count(),
                page,
                speaker,
                hold: 0,
            },
            SavedMode::Choice { items } => {
                e.choices.clone_from(&items);
                Mode::Choice {
                    items,
                    hover: Some(0),
                }
            }
        };
        Ok(())
    }

    fn input(&mut self, frame: &Frame<'_>) {
        if self.engine.log.is_some() {
            self.log_input(frame.input);
            return;
        }
        let e = &mut self.engine;
        let mut advance = false;
        let mut menu_input = MenuInput::default();
        for event in frame.input {
            match *event {
                InputEvent::MouseMove { x, y } => {
                    menu_input.pointer = Some((x, y));
                    e.pointer = Some((x, y));
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    menu_input.pointer = Some((x, y));
                    e.pointer = Some((x, y));
                    menu_input.click = Some((x, y));
                    if e.hidden {
                        e.hidden = false;
                    } else {
                        advance = true;
                    }
                }
                InputEvent::KeyDown(Key::Enter | Key::Space) => {
                    advance = true;
                    menu_input.confirm = true;
                }
                InputEvent::MouseDown {
                    button: MouseButton::Middle,
                    ..
                } => e.hidden = !e.hidden,
                InputEvent::KeyDown(Key::Control) if !e.fast_start => e.skipping = true,
                InputEvent::KeyUp(Key::Control) if !e.fast_start => e.skipping = false,
                InputEvent::KeyDown(Key::Up) => menu_input.dir = Some(Dir::Up),
                InputEvent::KeyDown(Key::Down) => menu_input.dir = Some(Dir::Down),
                InputEvent::KeyDown(Key::Left) => menu_input.dir = Some(Dir::Left),
                InputEvent::KeyDown(Key::Right) => menu_input.dir = Some(Dir::Right),
                InputEvent::Wheel(n) => menu_input.wheel += n,
                _ => {}
            }
        }
        let skip = e.skipping;
        let now = frame.number;
        let cps = e.player.chars_per_second();
        let voice_busy = e.player.wait_voice && e.playing(CHANNEL_VOICE);
        let rects = e.choice_rects();
        let mut answer: Option<i32> = None;
        let mut redraw = false;
        let mut redraw_gallery = false;
        let mut turn_page = false;
        let mut w16: Option<i32> = None;
        match &mut e.mode {
            Mode::Message {
                page, shown, hold, ..
            } => {
                let total = page.text.chars().count();
                if *shown < total && !(advance || skip) {
                    if now >= *hold {
                        let before = *shown;
                        *shown = reveal(&mut e.reveal, cps, page, *shown);
                        // Stop at a pause the text passed.
                        if let Some(&(at, ms)) = page
                            .pauses
                            .iter()
                            .find(|(at, _)| *at > before && *at <= *shown)
                        {
                            *shown = at;
                            *hold = now + frames_for(u64::from(ms));
                            e.reveal = 0.0;
                        }
                    }
                } else if *shown < total {
                    *shown = total;
                    if skip {
                        e.mode = Mode::Running;
                        e.stop(CHANNEL_VOICE);
                    }
                } else {
                    let done = *e.message_done.get_or_insert(now);
                    let auto = e.auto && !voice_busy && now >= done + e.player.auto_wait(total);
                    if advance || skip || auto {
                        // Leaving a page stops its voice (`MsgWin_Update`
                        // state 0x3eb), unless the player keeps it.
                        e.mode = Mode::Running;
                        if skip || !e.player.keep_voice {
                            e.stop(CHANNEL_VOICE);
                        }
                    }
                }
            }
            Mode::Choice { items, hover } => {
                let count = items.len();
                // The selection stays when the pointer leaves the rows.
                if let Some((x, y)) = menu_input.pointer
                    && let Some(i) = (0..count).find(|&i| hit(rects[i], x, y))
                {
                    *hover = Some(i);
                }
                if let Some(dir) = menu_input.dir {
                    let delta = match dir {
                        Dir::Up => -1,
                        Dir::Down => 1,
                        _ => 0,
                    };
                    let at = hover.map_or(0, |h| h as i32);
                    *hover = Some((at + delta).rem_euclid(count as i32) as usize);
                }
                let picked = match menu_input.click {
                    Some((x, y)) => (0..count).find(|&i| hit(rects[i], x, y)),
                    None if advance => *hover,
                    None => None,
                };
                if let Some(i) = picked {
                    answer = Some(items[i].value);
                }
            }
            Mode::Wait { until, fixed } => {
                if now >= *until || (advance && !*fixed) || skip {
                    e.mode = Mode::Running;
                }
            }
            Mode::Click => {
                let done = *e.message_done.get_or_insert(now);
                let auto = e.auto && !voice_busy && now >= done + e.player.auto_wait(0);
                if advance || skip || auto {
                    e.mode = Mode::Running;
                }
            }
            Mode::Transition => {
                if skip {
                    e.transition = None;
                }
                if e.transition.as_ref().is_none_or(|t| t.done(now)) {
                    e.finish_transition();
                    e.mode = Mode::Running;
                }
            }
            Mode::Voice { fixed } => {
                let fixed = *fixed;
                if !e.playing(CHANNEL_VOICE) || (advance && !fixed) || skip {
                    e.mode = Mode::Running;
                    if skip || !e.player.keep_voice {
                        e.stop(CHANNEL_VOICE);
                    }
                }
            }
            Mode::Screen { menu, kind } => {
                if e.transition.is_some() {
                    // A click ends the fade-in.
                    if advance || skip {
                        e.transition = None;
                    }
                } else if let Some(gauge) = e.map_gauge.as_mut() {
                    let start = *gauge.start.get_or_insert(now);
                    let step = (now - start) * 1000 / u64::from(FPS) / STEP_MS;
                    let done = gauge.old == gauge.new || step >= 8;
                    let shown = if done || step.is_multiple_of(2) {
                        gauge.new
                    } else {
                        gauge.old
                    };
                    redraw = screens::set_gauge(menu, shown);
                    if done {
                        if screens::too_tired(gauge.new) {
                            answer = Some(-1);
                        }
                        e.map_gauge = None;
                    }
                } else {
                    let before = menu.selected;
                    let picked = menu.input(&menu_input);
                    redraw = menu.selected != before;
                    if *kind == ScreenKind::Heart {
                        e.heart_menu = Some(menu.clone());
                    }
                    if let Some(value) = picked {
                        answer = Some(value);
                    }
                }
            }
            Mode::Gallery => {
                if e.transition.is_some() {
                    // A click ends the fade-in.
                    if advance || skip {
                        e.transition = None;
                    }
                } else if let Some(gallery) = e.gallery.as_mut() {
                    let (moved, pick) = gallery.input(&menu_input);
                    redraw_gallery = moved;
                    match pick {
                        Some(Pick::Close(value)) => answer = Some(value),
                        Some(Pick::Page) => turn_page = true,
                        None => {}
                    }
                }
            }
            Mode::CgWait { start } => {
                // Confirm shows the next variant; in the slideshow it ends
                // the show, or the CG's time passes (states 1000, `0x5dd`).
                let show = e.gallery.as_mut().filter(|g| g.slideshow.is_some());
                let ms = (now - *start) * 1000 / u64::from(FPS);
                match show {
                    Some(gallery) if advance => {
                        gallery.slideshow = None;
                        w16 = Some(-1);
                    }
                    Some(_) if ms > gallery::SHOW_MS => w16 = Some(0),
                    None if advance => w16 = Some(0),
                    _ => {}
                }
                if w16.is_some() {
                    e.mode = Mode::Running;
                }
            }
            Mode::Roll { until } => {
                if advance {
                    e.roll_skipped = true;
                }
                if now >= *until || e.roll_skipped || skip {
                    e.mode = Mode::Running;
                    e.roll_page();
                }
            }
            Mode::Shake {
                start,
                dx,
                dy,
                count,
            } => {
                let step = (now - *start) * 1000 / u64::from(FPS) / STEP_MS;
                if step >= *count * 4 || skip {
                    e.offset = (0, 0);
                    e.mode = Mode::Running;
                } else {
                    e.offset = match step % 4 {
                        0 => (-*dx, -*dy),
                        2 => (*dx, *dy),
                        _ => (0, 0),
                    };
                }
            }
            Mode::Pchr(_) => {
                if e.tick_pchr() {
                    e.mode = Mode::Running;
                }
            }
            Mode::Running | Mode::Paused | Mode::Ended(_) => {}
        }
        if redraw {
            e.redraw_screen();
        }
        if redraw_gallery {
            e.redraw_gallery();
        }
        if let Some(value) = w16 {
            self.vm.vars.set_word(16, value);
        }
        if turn_page && let Some(gallery) = self.engine.gallery.as_mut() {
            refresh_gallery(gallery, &self.vm);
            self.engine.open_gallery();
        }
        if let Some(value) = answer {
            self.vm.vars.set_word(1, value);
            let e = &mut self.engine;
            if matches!(e.mode, Mode::Screen { .. } | Mode::Gallery) {
                // A screen stays in the work buffer when it closes, under
                // what is drawn next (`FUN_00404480`).
                e.staged.canvas = e.shown.canvas.clone();
            }
            e.window = false;
            e.mode = Mode::Running;
        }
    }

    /// The log takes every input (`MsgWin_Update` state `0x4e2c`): up and
    /// down or the wheel move one page, left and right three, as do the
    /// buttons; confirm replays the page's voice; cancel closes it.
    fn log_input(&mut self, events: &[InputEvent]) {
        let e = &mut self.engine;
        let last = e.history.len().saturating_sub(1);
        let Some(view) = e.log.as_mut() else {
            return;
        };
        let (mut replay, mut close) = (false, false);
        let mut moves = 0isize;
        for event in events {
            match *event {
                InputEvent::MouseMove { x, y } => view.hover = log_button(x, y),
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => match log_button(x, y) {
                    Some(b) => moves += LOG_BUTTONS[b].1,
                    None => replay = true,
                },
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                }
                | InputEvent::KeyDown(Key::Escape) => close = true,
                InputEvent::KeyDown(Key::Enter | Key::Space) => replay = true,
                InputEvent::KeyDown(Key::Up) => moves -= 1,
                InputEvent::KeyDown(Key::Down) => moves += 1,
                InputEvent::KeyDown(Key::Left) => moves -= 3,
                InputEvent::KeyDown(Key::Right) => moves += 3,
                InputEvent::Wheel(n) => moves -= n as isize,
                _ => {}
            }
        }
        view.at = view.at.saturating_add_signed(moves).min(last);
        let at = view.at;
        if close {
            e.log = None;
            return;
        }
        if replay && let Some(voice) = e.history.get(at).and_then(|h| h.voice.clone()) {
            self.play_voice(&voice);
        }
    }

    /// The log's pages over the darkened scene (`0x407860`): the page
    /// shown in the middle, the others above and below it at half
    /// brightness.
    fn draw_log(&mut self, canvas: &mut Surface) {
        let e = &mut self.engine;
        let Some(view) = e.log else {
            return;
        };
        let size = e.player.text_px();
        let line = e.player.line_height(size);
        let style = text_style(&e.player, size);
        let colours = &e.colours;
        let font = &mut e.font;
        let pages: Vec<(Option<String>, Page)> = (e.history.iter())
            .map(|h| {
                let mut page = h.page.clone();
                if page.text.is_empty() {
                    page.text.clone_from(&h.text);
                }
                (h.speaker.clone(), page)
            })
            .collect();
        let heights: Vec<(Vec<Line>, f32)> = (pages.iter())
            .map(|(speaker, page)| {
                let lines = layout_page(font, page, size, window::TEXT_WIDTH);
                let h = page_height(&e.player, &lines, speaker.is_some(), line);
                (lines, h)
            })
            .collect();
        let Some((_, middle)) = heights.get(view.at) else {
            return;
        };
        let top = (HEIGHT as f32 - middle) / 2.0;
        let mut at = vec![(view.at, top)];
        let mut y = top;
        for i in (0..view.at).rev() {
            if y < 0.0 {
                break;
            }
            y -= LOG_GAP + heights[i].1;
            at.push((i, y));
        }
        let mut y = top + middle;
        for (i, (_, h)) in heights.iter().enumerate().skip(view.at + 1) {
            if y >= HEIGHT as f32 {
                break;
            }
            y += LOG_GAP;
            at.push((i, y));
            y += h;
        }
        for (i, mut y) in at {
            let (speaker, page) = &pages[i];
            let dim = i != view.at;
            let colour = |slot: i32| {
                let c = usize::try_from(slot)
                    .ok()
                    .and_then(|s| colours.get(s).copied())
                    .unwrap_or(Color::WHITE);
                if dim {
                    Color::rgb(c.r >> 1, c.g >> 1, c.b >> 1)
                } else {
                    c
                }
            };
            if let Some(speaker) = speaker {
                let s = TextStyle {
                    color: colour(SPEAKER_SLOT),
                    ..style
                };
                canvas.text(font, window::SPEAKER_LEFT, y, speaker, s);
                y += line;
            }
            let lines = &heights[i].0;
            let all = page.text.chars().count();
            draw_lines(
                canvas,
                font,
                &e.player,
                page,
                lines,
                (window::TEXT_LEFT, y),
                all,
                &|slot, size| TextStyle {
                    size,
                    color: colour(slot),
                    ..style
                },
            );
        }
    }

    fn draw_text_box(&mut self, canvas: &mut Surface) {
        if self.engine.log.is_some() {
            self.draw_log(canvas);
            return;
        }
        let e = &mut self.engine;
        // `choice_start` closes the message window, but the choices show.
        let choice = matches!(e.mode, Mode::Choice { .. });
        if e.hidden || !(e.window || choice) {
            return;
        }
        let size = e.player.text_px();
        let line = e.player.line_height(size);
        let contrast = e.player.high_contrast;
        let window = if contrast {
            Color::BLACK
        } else {
            Color::rgba(0, 0, 0, 160).with_opacity(e.player.window_alpha())
        };
        let outline = e.player.outline;
        let sized = |color: Color, size: f32| TextStyle {
            size,
            color: if contrast { Color::WHITE } else { color },
            shadow: match outline {
                Outline::Off => None,
                Outline::Shadow | Outline::Outline => Some(Color::BLACK),
            },
            outline: outline == Outline::Outline,
            shadow_offset: SHADOW_OFFSET,
            bold: false,
        };
        let style = |color: Color| sized(color, size);
        let font = &mut e.font;
        let colours = &e.colours;
        // `[FontData]` colours; white where the file has none.
        let colour = |slot: i32| {
            usize::try_from(slot)
                .ok()
                .and_then(|i| colours.get(i).copied())
                .unwrap_or(Color::WHITE)
        };
        match &e.mode {
            Mode::Message {
                page,
                speaker,
                shown,
                ..
            } => {
                // The original's window while the page fits in it and high
                // contrast is off; otherwise a box that fits the page.
                let framed = (!contrast)
                    .then(|| layout_page(font, page, size, window::TEXT_WIDTH))
                    .filter(|lines| {
                        page_height(&e.player, lines, speaker.is_some(), line)
                            <= window::TEXT_HEIGHT + 2.0
                    });
                let (lines, left, speaker_left, mut top, bottom) = if let Some(lines) = framed {
                    let top = window::TEXT_TOP as f32;
                    (
                        lines,
                        window::TEXT_LEFT,
                        window::SPEAKER_LEFT,
                        top,
                        top + window::TEXT_HEIGHT,
                    )
                } else {
                    let lines = layout_page(font, page, size, BOX.2 as f32 - 40.0);
                    let height = page_height(&e.player, &lines, speaker.is_some(), line);
                    let (x, y, w, h) = message_box(height);
                    canvas.fill_rect(x, y, w, h, window);
                    let left = x as f32 + 20.0;
                    (
                        lines,
                        left,
                        left,
                        y as f32 + BOX_PADDING,
                        (y + h as i32) as f32 - BOX_PADDING,
                    )
                };
                if let Some(speaker) = speaker {
                    // The name plate's font slot (`Msg_SetSpeaker` `0x4082a0`).
                    canvas.text(
                        font,
                        speaker_left,
                        top,
                        speaker,
                        style(colour(SPEAKER_SLOT)),
                    );
                    top += line;
                }
                // Only the lines that fit.
                let mut room = bottom + 2.0 - top;
                let fitting: Vec<Line> = (lines.into_iter())
                    .take_while(|l| {
                        let fits = l.largest <= room;
                        room -= e.player.line_height(l.largest);
                        fits
                    })
                    .collect();
                draw_lines(
                    canvas,
                    font,
                    &e.player,
                    page,
                    &fitting,
                    (left, top),
                    *shown,
                    &|slot, size| sized(colour(slot), size),
                );
            }
            Mode::Choice { items, hover } => {
                let count = items.len();
                if let Some((_, top, _)) = choice_layout(font, items, size, contrast) {
                    // The rows are drawn with the scene (`draw_window`);
                    // the texts are centred, in colour 7 (new) or 5 (seen),
                    // at half brightness when not selected (`0x406f70`).
                    for (i, item) in items.iter().enumerate() {
                        let mut c = colour(if item.seen { 5 } else { 7 });
                        if *hover != Some(i) {
                            c = Color::rgb(c.r >> 1, c.g >> 1, c.b >> 1);
                        }
                        let tx = (WIDTH as f32 - font.measure(&item.text, size)) / 2.0;
                        let ty =
                            (top + i as i32 * window::CHOICE_ROW) as f32 + window::CHOICE_TEXT_TOP;
                        canvas.text(font, tx, ty, &item.text, style(c));
                    }
                    return;
                }
                let (x, y, w, h) = message_box(count as f32 * line);
                canvas.fill_rect(x, y, w, h, window);
                for (i, item) in items.iter().enumerate() {
                    let rect = choice_rect(i, count, line);
                    if *hover == Some(i) {
                        // Blue for new options, green for those taken before.
                        let tint = if item.seen {
                            Color::rgba(96, 255, 96, 70)
                        } else {
                            Color::rgba(128, 160, 255, 80)
                        };
                        canvas.fill_rect(rect.0, rect.1, rect.2, rect.3, tint);
                    }
                    let colour = if item.seen {
                        Color::rgb(200, 255, 200)
                    } else {
                        Color::WHITE
                    };
                    canvas.text(
                        font,
                        rect.0 as f32 + 10.0,
                        rect.1 as f32 + (line - size) / 2.0,
                        &format!("{}. {}", i + 1, item.text),
                        style(colour),
                    );
                }
            }
            _ => {}
        }
    }

    fn draw_end(&mut self, canvas: &mut Surface) {
        let Mode::Ended(reason) = &self.engine.mode else {
            return;
        };
        let style = TextStyle {
            size: 18.0,
            color: Color::WHITE,
            shadow: Some(Color::BLACK),
            outline: false,
            shadow_offset: (1, 1),
            bold: false,
        };
        let reason = reason.clone();
        let font = &mut self.engine.font;
        let mut top = 250.0;
        for line in font.wrap(&reason, 18.0, 760.0) {
            canvas.text(font, 20.0, top, &line, style);
            top += 24.0;
        }
    }

    fn gallery_entries(&mut self) -> &[CgEntry] {
        if self.gallery.is_none() {
            let entries = (self.engine.assets.script("CGMODE"))
                .map(|code| extras::gallery(&code.script))
                .unwrap_or_default();
            self.gallery = Some(entries);
        }
        self.gallery.as_deref().unwrap_or_default()
    }

    fn song_items(&mut self) -> &[Item] {
        if self.songs.is_none() {
            let songs = (self.engine.assets.script("BGMMODE"))
                .map(|code| extras::songs(&code.script))
                .unwrap_or_default();
            self.songs = Some(songs);
        }
        self.songs.as_deref().unwrap_or_default()
    }

    fn scene_items(&mut self) -> &[Item] {
        if self.scenes.is_none() {
            let scenes = (self.engine.assets.script("HMODE"))
                .map(|code| extras::scenes(&code.script))
                .unwrap_or_default();
            self.scenes = Some(scenes);
        }
        self.scenes.as_deref().unwrap_or_default()
    }

    /// CG `id` as `DEFINE.OBJ` subroutines 12 and 8 stage it.
    fn stage_cg(&mut self, id: i32) -> Option<Canvas> {
        if self.stager.is_none() {
            let config = self.engine.machine_config();
            match defined_machine(&mut self.engine.assets, &config) {
                Ok(vm) => self.stager = Some(vm),
                Err(e) => {
                    eprintln!("could not stage the gallery: {e}");
                    return None;
                }
            }
        }
        let vm = self.stager.as_mut()?;
        let mut host = Stager {
            assets: &mut self.engine.assets,
            layers: Layers::default(),
            staged: Composed::black(),
        };
        vm.vars.set_word(16, id);
        vm.run_sub(&mut host, 12, STEP_BUDGET).ok()?;
        vm.vars.set_word(16, 1);
        vm.vars.set_word(17, 0);
        vm.run_sub(&mut host, 8, STEP_BUDGET).ok()?;
        Some(host.staged.canvas)
    }
}

/// A line of a page.
struct Line {
    /// The index of its first character.
    at: usize,
    chars: Vec<char>,
    /// Its largest size: `{spacing p}` scales the player's size.
    largest: f32,
    /// The width its glyphs are spread over, for a line broken by the
    /// width.
    justify: Option<f32>,
}

/// Where the original's text shadow falls (`Config19`, on in the shipped
/// `MAINSYS.INI`): `Text_DrawGlyph` (`0x4172d0`) draws each glyph in
/// black two pixels right and one down before drawing it.
const SHADOW_OFFSET: (i32, i32) = (2, 1);

/// The game text's style at `size`, in white.
fn text_style(player: &PlayerSettings, size: f32) -> TextStyle {
    TextStyle {
        size,
        color: Color::WHITE,
        shadow: match player.outline {
            Outline::Off => None,
            Outline::Shadow | Outline::Outline => Some(Color::BLACK),
        },
        outline: player.outline == Outline::Outline,
        shadow_offset: SHADOW_OFFSET,
        bold: false,
    }
}

/// Draws the first `shown` characters of `lines` of `page` from
/// (`left`, `top`), in runs of one colour slot and size on each line's
/// baseline; `style` gives a run's style. A justified line is drawn a
/// glyph at a time, as `Msg_ShowPage` (`0x408000`) places it: at the
/// whole pixel below a pen that moves by the glyph's width and an equal
/// share of the room the line leaves.
#[allow(clippy::too_many_arguments)]
fn draw_lines(
    canvas: &mut Surface,
    font: &mut Font,
    player: &PlayerSettings,
    page: &Page,
    lines: &[Line],
    (left, mut top): (f32, f32),
    shown: usize,
    style: &dyn Fn(i32, f32) -> TextStyle,
) {
    let size = player.text_px();
    for line in lines {
        let (at, chars) = (line.at, &line.chars);
        let shown = shown.saturating_sub(at).min(chars.len());
        if shown == 0 {
            break;
        }
        let baseline = top + font.ascent(line.largest);
        if let Some(width) = line.justify {
            let mut buf = [0u8; 4];
            let widths: Vec<f32> = (chars.iter().enumerate())
                .map(|(i, c)| font.measure(c.encode_utf8(&mut buf), size * page.scale(at + i)))
                .collect();
            let share = ((width - widths.iter().sum::<f32>()) / chars.len() as f32).max(0.0);
            let mut pen = left;
            for (i, c) in chars[..shown].iter().enumerate() {
                let glyph_size = size * page.scale(at + i);
                let glyph_top = baseline - font.ascent(glyph_size);
                let glyph = c.encode_utf8(&mut buf);
                let style = style(page.colour(at + i), glyph_size);
                canvas.text(font, pen.floor(), glyph_top, glyph, style);
                pen += widths[i] + share;
            }
            top += player.line_height(line.largest);
            continue;
        }
        let mut x = left;
        let mut start = 0;
        while start < shown {
            let key = |i: usize| (page.colour(at + i), page.scale(at + i));
            let first = key(start);
            let end = (start..shown).find(|&i| key(i) != first).unwrap_or(shown);
            let run: String = chars[start..end].iter().collect();
            let run_size = size * first.1;
            let run_top = baseline - font.ascent(run_size);
            canvas.text(font, x, run_top, &run, style(first.0, run_size));
            x += font.measure(&run, run_size);
            start = end;
        }
        top += player.line_height(line.largest);
    }
}

fn layout_page(font: &mut Font, page: &Page, size: f32, width: f32) -> Vec<Line> {
    let size_of = |i: usize| size * page.scale(i);
    let mut lines = Vec::new();
    let mut at = 0;
    for paragraph in page.text.split('\n') {
        let base = at;
        let wrapped = font.wrap_sized(paragraph, width, |i| size_of(base + i));
        let last = wrapped.len().saturating_sub(1);
        for (row, text_line) in wrapped.into_iter().enumerate() {
            let chars: Vec<char> = text_line.chars().collect();
            let largest = (0..chars.len())
                .map(|i| size_of(at + i))
                .fold(size, f32::max);
            let len = chars.len();
            lines.push(Line {
                at,
                chars,
                largest,
                // A line broken by the width fills it.
                justify: (row < last).then_some(width),
            });
            at += len;
        }
        // The `\n`.
        at += 1;
    }
    lines
}

/// The height of a page's lines, and of the speaker's line before them.
fn page_height(player: &PlayerSettings, lines: &[Line], speaker: bool, line: f32) -> f32 {
    (lines.iter())
        .map(|l| player.line_height(l.largest))
        .sum::<f32>()
        + if speaker { line } else { 0.0 }
}

/// The original's choice box (x, top, width) when every option fits on
/// one of its 40-pixel rows and high contrast is off.
fn choice_layout(
    font: &mut Font,
    items: &[ChoiceItem],
    size: f32,
    contrast: bool,
) -> Option<(i32, i32, u32)> {
    let widest = (items.iter())
        .map(|item| font.measure(&item.text, size))
        .fold(0.0, f32::max);
    let fits = !contrast
        && (1..=15).contains(&items.len())
        && size + window::CHOICE_TEXT_TOP <= window::CHOICE_ROW as f32
        && widest + 40.0 <= WIDTH as f32;
    fits.then(|| window::choice_box(items.len(), widest))
}

fn message_box(height: f32) -> (i32, i32, u32, u32) {
    let (x, y, w, h) = BOX;
    let bottom = y + h as i32;
    let needed = ((height + 2.0 * BOX_PADDING).ceil() as i32)
        .max(h as i32)
        .min(bottom - BOX_TOP);
    (x, bottom - needed, w, needed as u32)
}

fn choice_rect(i: usize, count: usize, line: f32) -> (i32, i32, u32, u32) {
    let (x, y, w, h) = message_box(count as f32 * line);
    let top = y as f32 + (h as f32 - count as f32 * line) / 2.0;
    (
        x + 10,
        (top + i as f32 * line) as i32,
        w - 20,
        line.ceil() as u32,
    )
}

fn hit(rect: (i32, i32, u32, u32), x: i32, y: i32) -> bool {
    x >= rect.0 && y >= rect.1 && x < rect.0 + rect.2 as i32 && y < rect.1 + rect.3 as i32
}

fn sprite_of(canvas: &Canvas) -> Arc<Sprite> {
    Arc::new(Sprite::from_rgba(
        canvas.width(),
        canvas.height(),
        canvas.rgba().to_vec(),
    ))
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
            return self.boot(&entry);
        }
        match start {
            Start::NewGame => {
                self.engine.original_title = false;
                self.boot(TITLE)?;
                self.engine.fast_start = true;
                self.engine.skipping = true;
                Ok(())
            }
            Start::OriginalTitle => {
                self.engine.original_title = true;
                self.boot(TITLE)
            }
            Start::Scene(id) => {
                let value = (self.scene_items().iter())
                    .find(|s| extras::scene_script(s.value).eq_ignore_ascii_case(&id))
                    .map(|s| s.value)
                    .ok_or_else(|| format!("{id} is not a scene of the replay list"))?;
                self.engine.original_title = false;
                let mut vm = self.fresh_machine()?;
                // As `HMODE.OBJ` subroutine 200 does before the scene.
                vm.vars.set_word(32, 1);
                for w in 33..=35 {
                    vm.vars.set_word(w, 0);
                }
                vm.vars.set_word(1, value);
                let mut stager = Stager {
                    assets: &mut self.engine.assets,
                    layers: Layers::default(),
                    staged: Composed::black(),
                };
                vm.run_sub(&mut stager, 11, STEP_BUDGET)?;
                let layers = stager.layers;
                vm.call(self.engine.assets.script(&extras::scene_script(value))?);
                self.vm = vm;
                self.engine.reset();
                self.engine.layers = layers;
                self.engine.staged = scene::compose(&self.engine.layers, &mut self.engine.assets);
                self.engine.replay = true;
                Ok(())
            }
        }
    }

    fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent {
        self.engine.frame = frame.number;
        if self.engine.mixer.is_none() {
            self.engine.mixer = Some(frame.mixer.clone());
            self.engine.apply_volumes();
            if let Some((name, looping)) = self.engine.music.clone() {
                self.engine.play_music(&name, looping);
            }
        }
        self.input(frame);
        if matches!(self.engine.mode, Mode::Running) {
            match self.vm.run(&mut self.engine, STEP_BUDGET) {
                Status::Running | Status::Yielded => {}
                Status::Halted => {
                    if self.engine.replay {
                        self.engine.event = Some(SessionEvent::ToMenu);
                        self.engine.mode = Mode::Paused;
                    } else {
                        self.engine.mode = Mode::Ended("― END ―".into());
                    }
                }
                Status::Error(e) => {
                    eprintln!("script error: {e}");
                    self.engine.mode = Mode::Ended(format!("script error: {e}"));
                }
            }
        }
        self.engine.move_mouths();
        let event = self.engine.event.take().unwrap_or(SessionEvent::Continue);
        if self.engine.fast_start {
            frame.canvas.clear(Color::BLACK);
            return event;
        }
        let e = &mut self.engine;
        match &e.transition {
            Some(t) if !t.done(frame.number) => t.draw(&e.shown.canvas, frame.canvas, frame.number),
            Some(_) => {
                e.finish_transition();
                frame.canvas.blend_from(&e.shown.canvas, 255);
            }
            None if e.offset != (0, 0) => {
                frame.canvas.clear(Color::BLACK);
                let sprite = sprite_of(&e.shown.canvas);
                frame.canvas.draw(&sprite, e.offset.0, e.offset.1, 255);
            }
            None => frame.canvas.blend_from(&e.shown.canvas, 255),
        }
        e.draw_window(frame.canvas, frame.number);
        if !self.overlay {
            let mut text = Surface::unscaled(frame.canvas);
            self.draw_text_box(&mut text);
            self.draw_end(&mut text);
        }
        event
    }

    fn can_save(&self) -> bool {
        self.engine.allow_save
            && !self.engine.replay
            && matches!(self.engine.mode, Mode::Message { .. } | Mode::Choice { .. })
    }

    fn save(&self) -> Result<SaveData, String> {
        let (save, excerpt) = self.save_state()?;
        let chapter = save.machine.bytes.get(CHAPTER_BYTE).copied();
        Ok(SaveData {
            payload: serde_json::to_value(save).map_err(|e| e.to_string())?,
            chapter: chapter.and_then(chapter_name).unwrap_or_default().into(),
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
        let e = &mut self.engine;
        if e.asking_names {
            e.asking_names = false;
            e.names = e.options.names(&e.default_names);
        }
        if matches!(e.mode, Mode::Paused) {
            e.mode = Mode::Running;
        }
    }

    fn options(&mut self, language: Language) -> Vec<GameOption> {
        if let Some(dir) = &self.mods_dir {
            self.mods = mods::list(dir);
        }
        let e = &self.engine;
        let flag = |n: usize| e.global.flag(n) || self.vm.vars.flag(n);
        let mut fields = e.options.fields(language, &e.default_names, flag);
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
            self.engine.options.translation = wanted.map(str::to_string);
        } else {
            self.engine.options.set(id, value)?;
            // Settings take effect at once, as the original's dialog.
            for (slot, value) in self.engine.options.config() {
                if let Some(c) = self.vm.vars.config.get_mut(slot) {
                    *c = value;
                }
            }
            self.stager = None;
        }
        if let Some(dir) = &self.data_dir
            && let Err(e) = self.engine.options.store(dir)
        {
            eprintln!("could not save the game options: {e}");
        }
        Ok(())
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

    /// The original's log, unless high contrast is on.
    fn open_history(&mut self) -> bool {
        let e = &mut self.engine;
        let at_text = matches!(e.mode, Mode::Message { .. } | Mode::Choice { .. });
        if !at_text || e.history.is_empty() || e.player.high_contrast {
            return false;
        }
        e.log = Some(LogView {
            at: e.history.len() - 1,
            hover: None,
        });
        true
    }

    fn at_title(&self) -> bool {
        matches!(
            self.engine.mode,
            Mode::Screen {
                kind: ScreenKind::Title(_),
                ..
            }
        )
    }

    fn own_screen(&self) -> bool {
        self.engine.log.is_some()
    }

    /// A scene picked in the original's H mode (`HMODE.OBJ`) is playing.
    fn in_scene(&self) -> bool {
        !self.engine.replay && self.vm.called_from(HMODE)
    }

    /// Ends that scene as its own end does (the music stopped, the
    /// screen black), back to the H mode's list.
    fn leave_scene(&mut self) {
        if !self.in_scene() || !self.vm.return_to(HMODE) {
            return;
        }
        self.vm.vars.set_word(38, 0);
        let e = &mut self.engine;
        e.stop_all();
        e.music = None;
        e.mode = Mode::Running;
        e.log = None;
        e.transition = None;
        e.leaves = None;
        e.offset = (0, 0);
        e.page = Page::default();
        e.speaker = None;
        e.voice = None;
        e.choices.clear();
        e.window = false;
        e.hidden = false;
        e.message_done = None;
        e.layers = Layers::default();
        e.staged = Composed::black();
        e.shown_layers = Layers::default();
        e.shown = Composed::black();
    }

    fn play_voice(&mut self, voice: &str) {
        let clip = self.engine.assets.sound(voice);
        // Replays move no mouth (`0x406572`).
        self.engine.lip_char = 0;
        self.engine.play(CHANNEL_VOICE, clip);
    }

    fn apply(&mut self, settings: &PlayerSettings) {
        let unlocked = self.engine.player.unlock_all;
        self.engine.player = settings.clone();
        self.vm.reveal_in = revealed(settings.unlock_all);
        // `START.OBJ` reads `f4000` before it shows the title: run it
        // again, so that おまけ follows the change at once.
        if settings.unlock_all != unlocked
            && self.at_title()
            && let Err(e) = self.boot(START)
        {
            eprintln!("could not show the title again: {e}");
        }
        self.engine.apply_volumes();
        if self
            .engine
            .font_choice
            .is_some_and(|c| c != settings.game_font)
        {
            match settings.game_font.load(FontFamily::Gothic) {
                Ok(font) => {
                    self.engine.font = font;
                    self.engine.font_choice = Some(settings.game_font);
                }
                Err(e) => eprintln!("{e}"),
            }
        }
    }

    fn silence(&mut self) {
        self.engine.stop_all();
        if let Err(e) = self.engine.read.flush() {
            eprintln!("could not save the messages read: {e}");
        }
    }

    fn set_auto(&mut self, auto: bool) {
        self.engine.auto = auto;
    }

    fn cover(&mut self) -> Option<Arc<Sprite>> {
        self.engine.assets.picture("TITLE", "CRGB")
    }

    fn set_overlay(&mut self, on: bool) {
        self.overlay = on;
    }

    fn draw_overlay(&mut self, surface: &mut Surface) {
        if !self.overlay || self.engine.fast_start {
            return;
        }
        self.draw_text_box(surface);
        self.draw_end(surface);
    }

    fn gallery(&mut self) -> Vec<GalleryEntry> {
        let entries = self.gallery_entries().to_vec();
        let global = &self.engine.global;
        entries
            .iter()
            .map(|entry| GalleryEntry {
                variants: entry
                    .variants
                    .iter()
                    .map(|&(flag, _)| global.flag(flag))
                    .collect(),
            })
            .collect()
    }

    fn gallery_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let page = index / 20;
        let slot = index % 20;
        let ponpon = usize::from(self.engine.options.ponpon);
        let thumbs = self
            .engine
            .assets
            .thumbnails(&format!("CGMODE{:02}", page + 1))?;
        thumbs
            .get(slot * 4 + 2 * ponpon)
            .map(|(colour, _)| colour.clone())
    }

    fn gallery_picture(&mut self, index: usize, variant: usize) -> Option<Arc<Sprite>> {
        let &(_, id) = self.gallery_entries().get(index)?.variants.get(variant)?;
        self.stage_cg(id).map(|c| sprite_of(&c))
    }

    fn tracks(&mut self) -> Vec<Track> {
        let songs = self.song_items().to_vec();
        songs
            .iter()
            .map(|s| Track {
                title: s.title.clone(),
                heard: self.engine.heard.heard(s.value),
            })
            .collect()
    }

    fn track_stream(&mut self, index: usize) -> Option<Box<dyn vnr_core::audio::Stream>> {
        let value = self.song_items().get(index)?.value;
        let name = format!("TM{value:03}");
        let song = self.engine.assets.song(&name)?;
        // The ending song does not loop (`DEFINE.OBJ` subroutine 51).
        vnr_core::midi::stream(song, value != 15)
    }

    fn scenes(&mut self) -> Vec<ReplayScene> {
        let scenes = self.scene_items().to_vec();
        // Numbered within each heroine, as the interface shows the group
        // before the title.
        let mut counts = std::collections::HashMap::new();
        scenes
            .iter()
            .map(|s| {
                let group = extras::group(&s.title);
                let n = counts.entry(group.clone()).or_insert(0);
                *n += 1;
                ReplayScene {
                    id: extras::scene_script(s.value),
                    title: format!("{n:02}"),
                    group,
                    unlocked: self.engine.global.flag(extras::scene_flag(s.value)),
                }
            })
            .collect()
    }

    fn scene_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let value = self.scene_items().get(index)?.value;
        let code = self
            .engine
            .assets
            .script(&extras::scene_script(value))
            .ok()?;
        let id = extras::first_cg_id(&code.script)?;
        self.stage_cg(id).map(|c| sprite_of(&c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapters_follow_the_save_dialog() {
        assert_eq!(chapter_name(0), Some("プロローグ"));
        assert_eq!(chapter_name(1), Some("初日"));
        assert_eq!(chapter_name(7), Some("七日目"));
        assert_eq!(chapter_name(10), Some("エピローグ"));
        assert_eq!(chapter_name(11), None);
    }

    /// A line broken by the width is spread over it, as `Msg_ShowPage`
    /// does; the last line of a paragraph is not.
    #[test]
    fn wrapped_lines_fill_the_width() {
        let Ok(mut font) = vnr_core::FontChoice::Original.load(vnr_core::FontFamily::Gothic) else {
            eprintln!("no font, skipping");
            return;
        };
        let mut page = Page::default();
        page.text =
            "ごめんなさい。ヘンな意味があった訳じゃなくて、ただ聞いてみたかっただけ\nでも".into();
        let (size, width) = (20.0, 200.0);
        let lines = layout_page(&mut font, &page, size, width);
        assert!(lines.len() > 3);
        let last = lines.len() - 1;
        assert!(lines[..last - 1].iter().all(|l| l.justify == Some(width)));
        assert!(lines[last - 1].justify.is_none() && lines[last].justify.is_none());
        assert_eq!(lines[last].chars, ['で', 'も']);

        // The first line's ink ends near the width, the last line's near
        // its natural end.
        let right = |font: &mut Font, line: &Line| {
            let mut canvas = Canvas::new(240, 40);
            let player = PlayerSettings::default();
            let style = |_: i32, size: f32| TextStyle {
                size,
                color: Color::WHITE,
                shadow: None,
                outline: false,
                shadow_offset: (1, 1),
                bold: false,
            };
            let one = [Line {
                at: line.at,
                chars: line.chars.clone(),
                largest: line.largest,
                justify: line.justify,
            }];
            let mut surface = Surface::unscaled(&mut canvas);
            let at = (0.0, 0.0);
            draw_lines(
                &mut surface,
                font,
                &player,
                &page,
                &one,
                at,
                usize::MAX,
                &style,
            );
            let inked = |x: u32| (0..40).any(|y| canvas.pixel(x, y).r > 128);
            (0..240).rev().find(|&x| inked(x)).unwrap() as f32
        };
        assert!(width - right(&mut font, &lines[0]) <= size * 0.25);
        let natural = font.measure(&lines[last].chars.iter().collect::<String>(), size);
        assert!((right(&mut font, &lines[last]) - natural).abs() <= size * 0.25);
    }

    /// Opens the game in `LPP_GAME_DIR`; `None` without it or without a
    /// Japanese font.
    fn open() -> Option<Game> {
        let dir = std::env::var_os("LPP_GAME_DIR")?;
        match Game::new(Path::new(&dir), "Large PonPon".into(), None, None) {
            Ok(game) => Some(game),
            Err(e) if e.to_string().contains("no Japanese font") => None,
            Err(e) => panic!("{e}"),
        }
    }

    fn click_at(x: i32, y: i32) -> InputEvent {
        InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        }
    }

    /// One frame; the names a new game asks for are taken as they are.
    fn step(
        game: &mut Game,
        mixer: &Mixer,
        canvas: &mut Canvas,
        number: u64,
        input: &[InputEvent],
    ) -> SessionEvent {
        let mut frame = Frame {
            number,
            input,
            canvas,
            mixer,
        };
        let event = game.update(&mut frame);
        if event == SessionEvent::AskOptions {
            game.dismissed();
        }
        event
    }

    fn shoot(canvas: &Canvas, name: &str) {
        if let Some(out) = std::env::var_os("VNR_SHOT_DIR") {
            canvas
                .save_png(&Path::new(&out).join(format!("{name}.png")))
                .unwrap();
        }
    }

    /// Runs, clicking every `every` frames at `(x, y)`, until `done`.
    fn run_until(
        game: &mut Game,
        canvas: &mut Canvas,
        from: u64,
        limit: u64,
        every: u64,
        at: (i32, i32),
        mut done: impl FnMut(&Engine, SessionEvent) -> bool,
    ) -> u64 {
        let mixer = Mixer::new(3);
        let click = [click_at(at.0, at.1)];
        for number in from..from + limit {
            let input: &[InputEvent] = if number % every == every - 1 {
                &click
            } else {
                &[]
            };
            let event = step(game, &mixer, canvas, number, input);
            assert!(
                !matches!(game.engine.mode, Mode::Ended(_)),
                "{:?}",
                game.engine.mode
            );
            if done(&game.engine, event) {
                return number + 1;
            }
        }
        panic!("not reached in {limit} frames: {:?}", game.engine.mode);
    }

    /// With "unlock all" the title offers おまけ from the first start, and
    /// follows a change made while it is shown; the kept flags are never
    /// written (needs `LPP_GAME_DIR`).
    #[test]
    fn unlock_all_opens_the_titles_extras() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        let title = |e: &Engine, _| {
            matches!(
                e.mode,
                Mode::Screen {
                    kind: ScreenKind::Title(0),
                    ..
                }
            ) && e.transition.is_none()
        };
        let extras = |game: &Game| match &game.engine.mode {
            Mode::Screen { menu, .. } => menu.items[2].enabled,
            other => panic!("not at the title: {other:?}"),
        };
        let unlock = |on| PlayerSettings {
            unlock_all: on,
            ..PlayerSettings::default()
        };
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        // Set before the start, as when a game opens.
        game.apply(&unlock(true));
        game.start(Start::OriginalTitle).unwrap();
        let mut n = run_until(&mut game, &mut canvas, 0, 60 * 60, 30, (5, 5), title);
        assert!(extras(&game));
        game.apply(&unlock(false));
        n = run_until(&mut game, &mut canvas, n, 60 * 20, 1000, (5, 5), title);
        assert!(!extras(&game));
        game.apply(&unlock(true));
        run_until(&mut game, &mut canvas, n, 60 * 20, 1000, (5, 5), title);
        assert!(extras(&game));
        assert!(!game.vm.vars.flag(4000));
    }

    /// The title's おまけ opens the original's extras: the CG gallery
    /// (pages, a CG and back to its page, the slideshow and its end by a
    /// click) and the H mode, whose scene the pause menu can leave for
    /// the list (needs `LPP_GAME_DIR`).
    #[test]
    fn the_titles_extras_are_the_originals() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let mixer = Mixer::new(3);
        let click = |game: &mut Game, canvas: &mut Canvas, n: u64, x, y| {
            let event = step(game, &mixer, canvas, n, &[click_at(x, y)]);
            assert_ne!(event, SessionEvent::OpenExtras);
            n + 1
        };
        let settled = |e: &Engine| e.transition.is_none();
        let title = |mode| {
            move |e: &Engine, _| {
                matches!(e.mode, Mode::Screen { kind: ScreenKind::Title(m), .. } if m == mode)
                    && e.transition.is_none()
            }
        };
        let gallery = |e: &Engine| e.gallery.clone().unwrap();
        let in_gallery = |e: &Engine, _| matches!(e.mode, Mode::Gallery) && settled(e);
        let at_cg = |e: &Engine, _| matches!(e.mode, Mode::CgWait { .. });
        let never = u64::MAX;
        game.apply(&PlayerSettings {
            unlock_all: true,
            ..PlayerSettings::default()
        });
        game.start(Start::OriginalTitle).unwrap();
        let mut n = run_until(&mut game, &mut canvas, 0, 60 * 60, 30, (5, 5), title(0));

        // おまけ, then CG mode.
        n = click(&mut game, &mut canvas, n, 300, 460);
        n = run_until(&mut game, &mut canvas, n, 60 * 10, never, (0, 0), title(1));
        n = click(&mut game, &mut canvas, n, 300, 350);
        n = run_until(
            &mut game,
            &mut canvas,
            n,
            60 * 10,
            never,
            (0, 0),
            in_gallery,
        );
        assert_eq!(gallery(&game.engine).page, 0);
        assert!(
            gallery(&game.engine)
                .cells
                .iter()
                .all(|c| *c != gallery::Cell::Locked)
        );
        for _ in 0..2 {
            step(&mut game, &mixer, &mut canvas, n, &[]);
            n += 1;
        }
        shoot(&canvas, "lpp_gallery");

        // The next page, its first CG, and back to that page.
        n = click(&mut game, &mut canvas, n, 700, 520);
        n = run_until(
            &mut game,
            &mut canvas,
            n,
            60 * 10,
            never,
            (0, 0),
            in_gallery,
        );
        assert_eq!(gallery(&game.engine).page, 1);
        n = click(&mut game, &mut canvas, n, 90, 80);
        assert_eq!(game.vm.vars.word(1), 20);
        n = run_until(&mut game, &mut canvas, n, 60 * 10, never, (0, 0), at_cg);
        shoot(&canvas, "lpp_gallery_cg");
        n = run_until(
            &mut game,
            &mut canvas,
            n,
            60 * 30,
            30,
            (300, 500),
            in_gallery,
        );
        assert_eq!(gallery(&game.engine).page, 1);

        // The slideshow moves on by itself; a click ends it.
        n = click(&mut game, &mut canvas, n, 200, 500);
        n = run_until(&mut game, &mut canvas, n, 60 * 15, never, (0, 0), |e, _| {
            e.gallery.as_ref().and_then(|g| g.slideshow) == Some(1)
                && matches!(e.mode, Mode::CgWait { .. })
        });
        n = run_until(
            &mut game,
            &mut canvas,
            n,
            60 * 10,
            30,
            (300, 500),
            in_gallery,
        );
        assert_eq!(gallery(&game.engine).slideshow, None);

        // Back to the extras menu, then H mode and its first scene.
        n = click(&mut game, &mut canvas, n, 570, 530);
        n = run_until(&mut game, &mut canvas, n, 60 * 10, never, (0, 0), title(1));
        n = click(&mut game, &mut canvas, n, 300, 450);
        n = run_until(&mut game, &mut canvas, n, 60 * 10, never, (0, 0), |e, _| {
            matches!(e.mode, Mode::Choice { .. }) && settled(e)
        });
        assert!(!game.in_scene());
        if let Mode::Choice { hover, .. } = &mut game.engine.mode {
            *hover = Some(0);
        }
        step(
            &mut game,
            &mixer,
            &mut canvas,
            n,
            &[InputEvent::KeyDown(Key::Enter)],
        );
        n += 1;
        n = run_until(&mut game, &mut canvas, n, 60 * 30, never, (0, 0), |e, _| {
            matches!(e.mode, Mode::Message { .. })
        });
        assert!(game.in_scene());
        game.leave_scene();
        assert!(!game.in_scene());
        run_until(&mut game, &mut canvas, n, 60 * 10, never, (0, 0), |e, _| {
            matches!(e.mode, Mode::Choice { .. }) && settled(e)
        });
        assert!(!game.in_scene());
    }

    #[test]
    fn plays_the_title_and_a_new_game() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::OriginalTitle).unwrap();
        // Clicks skip the logos; the title menu appears.
        let mut n = run_until(&mut game, &mut canvas, 0, 60 * 60, 30, (5, 5), |e, _| {
            matches!(
                e.mode,
                Mode::Screen {
                    kind: ScreenKind::Title(0),
                    ..
                }
            ) && e.transition.is_none()
        });
        n = run_until(&mut game, &mut canvas, n, 5, 1000, (5, 5), |_, _| true);
        shoot(&canvas, "lpp_title");
        assert_ne!(canvas.pixel(400, 300), Color::BLACK);

        // A new game from VNRevival's menu skips to the story, asking for
        // the names on the way.
        game.start(Start::NewGame).unwrap();
        let mut asked = 0;
        n = run_until(
            &mut game,
            &mut canvas,
            n,
            60 * 120,
            20,
            (400, 300),
            |e, event| {
                asked += usize::from(event == SessionEvent::AskOptions);
                matches!(e.mode, Mode::Message { .. }) && e.transition.is_none() && !e.fast_start
            },
        );
        assert_eq!(asked, 1);
        assert!(game.can_save());
        let mut frames = 0;
        n = run_until(&mut game, &mut canvas, n, 200, 1000, (5, 5), |_, _| {
            frames += 1;
            frames == 120
        });
        shoot(&canvas, "lpp_first_message");

        // Saving and loading comes back to the same page.
        let save = game.save().unwrap();
        assert_eq!(save.chapter, "プロローグ");
        let text = |g: &Game| match &g.engine.mode {
            Mode::Message { page, .. } => page.text.clone(),
            other => panic!("{other:?}"),
        };
        let before = text(&game);
        run_until(
            &mut game,
            &mut canvas,
            n,
            60 * 20,
            15,
            (400, 300),
            |e, _| matches!(&e.mode, Mode::Message { page, .. } if page.text != before),
        );
        game.load(&save).unwrap();
        assert_eq!(text(&game), before);
        assert!(!game.history().is_empty());
    }

    /// `DEFINE.OBJ` subroutine 4 gives each speaker a colour slot of
    /// `[FontData]`: るり香's lines are in slot 11 (`00FFA870`).
    #[test]
    fn characters_speak_in_their_colours() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        assert_eq!(game.engine.colours.len(), 21);
        assert_eq!(game.engine.colours[11], Color::rgb(0xFF, 0xA8, 0x70));
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::Scene("F4026".into())).unwrap();
        let mut colours = None;
        let n = run_until(
            &mut game,
            &mut canvas,
            0,
            60 * 60 * 5,
            10,
            (400, 300),
            |e, _| {
                if let Mode::Message { page, speaker, .. } = &e.mode
                    && speaker.as_deref() == Some("るり香")
                {
                    colours = Some((page.colour(0), e.text_colour));
                }
                colours.is_some()
            },
        );
        assert_eq!(colours, Some((11, 11)));
        let mut frames = 0;
        run_until(&mut game, &mut canvas, n, 200, 1000, (5, 5), |_, _| {
            frames += 1;
            frames == 120
        });
        shoot(&canvas, "lpp_colours");
    }

    /// The original's log: the pages over the darkened scene; the keys
    /// and the buttons move through them, cancel closes it.
    #[test]
    fn the_log_shows_past_pages() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        let mixer = Mixer::new(3);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::Scene("F4026".into())).unwrap();
        let n = run_until(
            &mut game,
            &mut canvas,
            0,
            60 * 60 * 5,
            10,
            (400, 300),
            |e, _| e.history.len() >= 6 && matches!(e.mode, Mode::Message { .. }),
        );
        let last = game.engine.history.len() - 1;
        assert!(game.open_history());
        assert!(game.own_screen());
        let mut number = n;
        let mut press = |game: &mut Game, canvas: &mut Canvas, input: &[InputEvent]| {
            step(game, &mixer, canvas, number, input);
            number += 1;
        };
        press(&mut game, &mut canvas, &[InputEvent::KeyDown(Key::Up)]);
        press(&mut game, &mut canvas, &[]);
        assert_eq!(game.engine.log.map(|v| v.at), Some(last - 1));
        shoot(&canvas, "lpp_log");
        // The scene is darkened; the up button is drawn at (768, 32).
        let scene = game.engine.shown.canvas.pixel(10, 300);
        assert!(canvas.pixel(10, 300).r <= scene.r / 2 + 1);
        assert_ne!(canvas.pixel(784, 48), canvas.pixel(700, 48));
        // The "back three" button, then down past the end.
        press(&mut game, &mut canvas, &[click_at(780, 10)]);
        assert_eq!(game.engine.log.map(|v| v.at), Some(last - 4));
        let down = vec![InputEvent::KeyDown(Key::Down); 9];
        press(&mut game, &mut canvas, &down);
        assert_eq!(game.engine.log.map(|v| v.at), Some(last));
        press(&mut game, &mut canvas, &[InputEvent::KeyDown(Key::Escape)]);
        assert!(!game.own_screen());
    }

    /// `{spacing p}` makes the sound effects of scene F4020 larger.
    #[test]
    fn sound_words_are_larger() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::Scene("F4020".into())).unwrap();
        let n = run_until(
            &mut game,
            &mut canvas,
            0,
            60 * 60 * 5,
            10,
            (400, 300),
            |e, _| matches!(&e.mode, Mode::Message { page, .. } if page.text.contains("どくんっ")),
        );
        let words = |e: &Engine| match &e.mode {
            Mode::Message { page, .. } => (0..page.text.chars().count())
                .filter(|&i| page.scale(i) > 1.0)
                .count(),
            _ => 0,
        };
        assert_eq!(words(&game.engine), 4);
        run_until(
            &mut game,
            &mut canvas,
            n,
            60 * 30,
            100_000,
            (5, 5),
            |e, _| {
                matches!(&e.mode, Mode::Message { page, shown, .. }
                if *shown == page.text.chars().count())
                    && e.transition.is_none()
            },
        );
        shoot(&canvas, "lpp_sizes");
    }

    #[test]
    fn extras_come_from_the_scripts() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        let gallery = game.gallery();
        // Four pages of 20; the last holds 13.
        assert_eq!(gallery.len(), 73);
        assert!(gallery.iter().all(|g| !g.variants.is_empty()));
        let picture = game.gallery_picture(0, 0).expect("no picture");
        assert_eq!((picture.width, picture.height), (WIDTH, HEIGHT));
        assert!(game.gallery_thumbnail(0).is_some());
        let tracks = game.tracks();
        assert_eq!(tracks.len(), 15);
        assert_eq!(tracks[0].title, "オープニング");
        let scenes = game.scenes();
        assert_eq!(scenes.len(), 16);
        let first = &scenes[0];
        assert_eq!(
            (
                first.id.as_str(),
                first.group.as_str(),
                first.title.as_str()
            ),
            ("F4026", "るり香", "01")
        );
        assert_eq!(
            (scenes[1].group.as_str(), scenes[1].title.as_str()),
            ("るり香", "02")
        );
        assert!(game.scene_thumbnail(0).is_some());

        // A scene plays and goes back to the menu at its end.
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::Scene("F4016".into())).unwrap();
        let n = run_until(
            &mut game,
            &mut canvas,
            0,
            60 * 30,
            20,
            (400, 300),
            |e, _| matches!(e.mode, Mode::Message { .. }) && e.transition.is_none(),
        );
        // Let the text come out before the picture.
        let mixer = Mixer::new(3);
        for i in 0..60 {
            step(&mut game, &mixer, &mut canvas, n + i, &[]);
        }
        let n = n + 60;
        shoot(&canvas, "lpp_scene");
        assert!(!game.can_save());
        run_until(
            &mut game,
            &mut canvas,
            n,
            60 * 60 * 10,
            4,
            (400, 300),
            |_, event| event == SessionEvent::ToMenu,
        );
    }

    /// Plays a route skipping, answering choices and screens with the
    /// keyboard, until its ending: the choices, the map and the heart
    /// menu all come up on the way. Screenshots of each go to
    /// `$VNR_SHOT_DIR`. The route met nobody, so it ends without the staff
    /// roll (`ENDING.OBJ` goes back to the title before `SROLL`).
    #[test]
    fn walks_a_route() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        let mixer = Mixer::new(3);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::NewGame).unwrap();
        game.engine.player.skip_unread = true;
        let mut seen: Vec<String> = Vec::new();
        // Screens answered so far, the one on now and how long it has
        // been up, and the times the heroine list came up since the map.
        let (mut screens, mut current, mut since) = (0usize, None::<String>, 0u64);
        let (mut downs, mut lists) = (0usize, 0usize);
        let mut ended = false;
        let mut shot = None;
        // Whether a call's heart screen (`heart_menu 4`) was kept by the
        // `redraw` after it.
        let mut called = false;
        for number in 0..40_000u64 {
            let kind = match &game.engine.mode {
                Mode::Screen { kind, .. } => Some(format!("{kind:?}")),
                Mode::Choice { .. } => Some("Choice".to_string()),
                Mode::Ended(why) => panic!("ended: {why}"),
                _ => None,
            };
            if kind != current {
                if let Some(k) = &kind {
                    if !seen.contains(k) {
                        shot = Some(format!("lpp_walk_{}", k.to_lowercase()));
                        seen.push(k.clone());
                    }
                    match k.as_str() {
                        "Map" => {
                            lists = 0;
                            // Yukari's phone number (`f199`): without it
                            // the heart only says he does not know it.
                            game.vm.vars.set_flag(199, true);
                        }
                        "Heart" => lists += 1,
                        _ => {}
                    }
                } else {
                    screens += 1;
                }
                current = kind.clone();
                since = 0;
                downs = 0;
            }
            since += 1;
            assert!(
                since < 2000,
                "stuck on {current:?} at {:?}",
                game.vm.position()
            );
            let mut input = Vec::new();
            if !game.engine.skipping && !game.engine.fast_start {
                input.push(InputEvent::KeyDown(Key::Control));
            }
            if let Some(k) = &current
                && since % 8 == 0
            {
                if k == "Map" && screens % 3 == 0 {
                    // The heart, which lists the heroines.
                    input.push(click_at(90, 410));
                } else if k == "Heart" && lists > 1 {
                    // After one call, back to the map.
                    input.push(InputEvent::KeyDown(Key::Left));
                    input.push(InputEvent::KeyDown(Key::Enter));
                } else if downs < screens % 4 {
                    // Each screen moves a different number of times
                    // before confirming, to see more of the game.
                    input.push(InputEvent::KeyDown(Key::Down));
                    downs += 1;
                } else {
                    input.push(InputEvent::KeyDown(Key::Enter));
                }
            }
            let event = step(&mut game, &mixer, &mut canvas, number, &input);
            if game.vm.position().is_some_and(|(s, _)| s == "HEART_C")
                && game.engine.layers.base == scene::Base::None
            {
                let staged = &game.engine.staged.canvas;
                let lit = (0..WIDTH)
                    .step_by(40)
                    .flat_map(|x| (0..HEIGHT).step_by(40).map(move |y| (x, y)))
                    .any(|(x, y)| staged.pixel(x, y) != Color::BLACK);
                assert!(lit, "the heart screen was lost at {:?}", game.vm.position());
                if !called {
                    shoot(staged, "lpp_walk_call");
                    called = true;
                }
            }
            // Once the screen is drawn.
            if let Some(name) = shot.take() {
                shoot(&canvas, &name);
                if name.ends_with("choice") {
                    // The choices' box darkens the scene.
                    let (x, y, w, h) = game.engine.choice_rects()[0];
                    let (px, py) = ((x + w as i32 / 2) as u32, (y + h as i32 / 2) as u32);
                    let scene = game.engine.shown.canvas.pixel(px, py);
                    assert_ne!(canvas.pixel(px, py), scene, "the choices are not drawn");
                }
            }
            if event == SessionEvent::ToMenu {
                let (script, _) = game.vm.position().unwrap();
                assert_eq!(script, "ENDING");
                ended = true;
                break;
            }
        }
        eprintln!("seen: {seen:?}");
        assert!(ended, "the route did not end");
        assert!(called, "no call to a heroine");
        for kind in ["Choice", "Map", "Heart"] {
            assert!(seen.iter().any(|s| s == kind), "{kind} not reached");
        }
    }

    /// The staff roll waits for each page's time; a click skips the rest.
    #[test]
    fn staff_roll_waits_and_skips() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        let mixer = Mixer::new(3);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.boot("SROLL").unwrap();
        let mut number = 0;
        let mut frame = |game: &mut Game, canvas: &mut Canvas, input: &[InputEvent]| {
            step(game, &mixer, canvas, number, input);
            number += 1;
            number
        };
        // Page 1 waits 0x33f4 ms after page 0.
        while !matches!(game.engine.mode, Mode::Roll { .. }) {
            assert!(frame(&mut game, &mut canvas, &[]) < 600, "no staff roll");
        }
        let Mode::Roll { until } = game.engine.mode else {
            unreachable!()
        };
        let start = game.engine.roll_start.unwrap();
        assert_eq!(until - start, frames_for(ROLL_PAGE_MS));
        while game.engine.frame < start + 300 {
            frame(&mut game, &mut canvas, &[]);
        }
        shoot(&canvas, "lpp_staff_roll");
        assert!(matches!(game.engine.mode, Mode::Roll { .. }));
        // A click: the other pages go by at once.
        frame(&mut game, &mut canvas, &[click_at(400, 300)]);
        while !matches!(game.engine.mode, Mode::Ended(_)) {
            assert!(
                frame(&mut game, &mut canvas, &[]) < start + 3000,
                "the skipped roll did not end: {:?}",
                game.engine.mode
            );
        }
        assert!(game.engine.roll_skipped);
    }

    /// Where to go on the map each half hour, from the five-heroine chart
    /// of a walkthrough (A.S.D.S, "ら～じPonPon 攻略"): per day from
    /// 11/27, `(time, place)` on the game's 12-hour clock (0:00 is noon).
    const CHART: [&[(&str, &str)]; 7] = [
        &[
            ("10:30", "るり香"),
            ("11:00", "るり香"),
            ("11:30", "ナース"),
            ("0:00", "桃里"),
            ("0:30", "入口"),
            ("1:00", "駅"),
            ("1:30", "入口"),
            ("2:00", "ナース"),
            ("2:30", "ナース"),
            ("3:00", "ナース"),
            ("3:30", "駅"),
            ("4:30", "入口"),
            ("5:00", "駅"),
            ("5:30", "入口"),
            ("6:00", "るり香"),
            ("6:30", "るり香"),
            ("7:00", "るり香"),
            ("7:30", "るり香"),
        ],
        &[
            ("10:00", "入口"),
            ("10:30", "るり香"),
            ("11:00", "ナース"),
            ("11:30", "ナース"),
            ("0:00", "ナース"),
            ("0:30", "診察室"),
            ("1:00", "屋上"),
            ("1:30", "桃里"),
            ("2:00", "休憩室"),
            ("2:30", "ナース"),
            ("3:00", "受付"),
            ("3:30", "駅"),
            ("4:30", "桃里"),
            ("5:30", "るり香"),
            ("6:00", "るり香"),
            ("6:30", "るり香"),
            ("7:00", "ナース"),
            ("7:30", "桃里"),
        ],
        &[
            ("5:00", "駅"),
            ("5:30", "駅"),
            ("6:00", "駅"),
            ("6:30", "るり香"),
            ("7:30", "休憩室"),
        ],
        &[
            ("5:00", "駅"),
            ("5:30", "駅"),
            ("6:00", "駅"),
            ("6:30", "診察室"),
            ("7:30", "るり香"),
        ],
        &[
            ("10:00", "るり香"),
            ("11:00", "るり香"),
            ("11:30", "ナース"),
            ("0:00", "屋上"),
            ("0:30", "ナース"),
            ("1:00", "ナース"),
            ("1:30", "ナース"),
            ("2:00", "るり香"),
            ("2:30", "診察室"),
            ("3:00", "屋上"),
            ("3:30", "るり香"),
            ("4:00", "ナース"),
            ("4:30", "ナース"),
            ("5:00", "診察室"),
            ("5:30", "診察室"),
            ("6:00", "るり香"),
            ("6:30", "屋上"),
            ("7:00", "自宅"),
        ],
        &[
            ("10:00", "るり香"),
            ("11:00", "ナース"),
            ("11:30", "ナース"),
            ("0:00", "屋上"),
            ("0:30", "るり香"),
            ("1:00", "ナース"),
            ("1:30", "ナース"),
            ("2:00", "診察室"),
            ("2:30", "受付"),
            ("3:00", "入口"),
            ("3:30", "駅"),
            ("4:30", "自宅"),
            ("5:00", "駅"),
            ("5:30", "自宅"),
            ("6:00", "自宅"),
            ("6:30", "自宅"),
            ("7:00", "休憩室"),
        ],
        &[
            ("10:00", "自宅"),
            ("0:30", "ナース"),
            ("1:30", "ナース"),
            ("2:00", "るり香"),
            ("2:30", "診察室"),
            ("3:00", "桃里"),
            ("3:30", "ナース"),
            ("6:00", "るり香"),
            ("6:30", "るり香"),
            ("7:00", "るり香"),
            ("7:30", "るり香"),
        ],
    ];

    /// The chart's answers, in order (some cut short as the chart has
    /// them).
    const ANSWERS: [&str; 30] = [
        "目覚まし時計を止める",
        "本当のことを説明する",
        "そう",
        "するつもり",
        "好き",
        "美咲ちゃんが来るだろうから待つ",
        "ハダカで寝て待つ",
        "役不足なんかじゃないと思う",
        "えっちだった",
        "俺がやった",
        "助ける",
        "飲む",
        "仕事に行く",
        "親身になって話を聞く",
        "じっと待とう",
        "毒？",
        "いいよ",
        "愛してる",
        "会社へ行く",
        "いや、お風呂に入ろう",
        "今日は休む",
        "こっそり近づいていたずらする",
        "ゆかりの乳を揉みつづけたい",
        // "愛してい" in the chart.
        "愛してる",
        "愛人にしてやろう",
        "今日は休む",
        "いいよ",
        "なってきた",
        "わかった",
        "今日は休む",
    ];
    const LAST_ANSWERS: [&str; 5] = [
        "いいよ",
        "このままで調べる",
        "説得する",
        "るり香に仕事を辞めて欲しい",
        "好き",
    ];

    /// Frames before a route test answers the screen or choice on show:
    /// the map takes input once its stamina gauge has blinked (1 s).
    fn act_after(e: &Engine) -> u64 {
        match e.mode {
            Mode::Screen {
                kind: ScreenKind::Map,
                ..
            } => 80,
            _ => 8,
        }
    }

    /// The map place a chart name stands for.
    fn chart_place(name: &str) -> i32 {
        match name {
            "自宅" => 0,
            "駅" => 1,
            "入口" => 10,
            "受付" => 20,
            "休憩室" => 21,
            "ナース" => 22,
            "るり香" => 23,
            "桃里" => 24,
            "診察室" => 25,
            "屋上" => 26,
            _ => panic!("unknown place {name}"),
        }
    }

    /// Plays the walkthrough's five-heroine chart to its ending: every
    /// heroine's epilogue, then the staff roll.
    #[test]
    fn follows_the_guide() {
        let Some(mut game) = open() else {
            eprintln!("LPP_GAME_DIR not set or no font, skipping");
            return;
        };
        let mixer = Mixer::new(3);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::NewGame).unwrap();
        game.engine.player.skip_unread = true;
        let mut answers: std::collections::VecDeque<&str> =
            ANSWERS.iter().chain(&LAST_ANSWERS).copied().collect();
        let mut keys = std::collections::VecDeque::new();
        let mut ending = None;
        let (mut current, mut since) = (None::<String>, 0u64);
        let mut ended = false;
        for number in 0..200_000u64 {
            let kind = match &game.engine.mode {
                Mode::Screen { kind, .. } => Some(format!("{kind:?}")),
                Mode::Choice { .. } => Some("Choice".to_string()),
                Mode::Ended(why) => panic!("ended: {why}"),
                _ => None,
            };
            if kind != current {
                current = kind.clone();
                since = 0;
            }
            since += 1;
            assert!(
                since < 2000,
                "stuck on {current:?} at {:?}",
                game.vm.position()
            );
            let mut input = Vec::new();
            if !game.engine.skipping && !game.engine.fast_start {
                input.push(InputEvent::KeyDown(Key::Control));
            }
            if since == act_after(&game.engine) {
                match &game.engine.mode {
                    Mode::Screen {
                        menu,
                        kind: ScreenKind::Map,
                    } => {
                        let vars = &game.vm.vars;
                        // `w131` is the day of the week, 1 on Saturday 11/27.
                        let day = (vars.word(131) - 1).clamp(0, 6) as usize;
                        let half = vars.word(128);
                        let time = format!("{}:{:02}", (half / 2) % 12, (half % 2) * 30);
                        let Some(&(_, place)) = CHART[day].iter().find(|(t, _)| *t == time) else {
                            panic!("the chart has no place for day {day} at {time}");
                        };
                        eprintln!("11/27+{day} {time}: {place}");
                        let value = chart_place(place);
                        let item = menu.items.iter().find(|i| i.value == value).unwrap();
                        let (x, y, w, h) = item.hit;
                        input.push(click_at(x + w as i32 / 2, y + h as i32 / 2));
                    }
                    Mode::Choice { items, .. } => {
                        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
                        // The chart's next answer, or the first choice
                        // where the chart leaves it to the player.
                        let picked = answers
                            .front()
                            .and_then(|a| texts.iter().position(|t| t.contains(a)));
                        if picked.is_some() {
                            answers.pop_front();
                        }
                        let at = picked.unwrap_or(0);
                        eprintln!("choice {texts:?} -> {}", texts[at]);
                        // One key a frame: the game takes one direction
                        // a frame.
                        keys = std::iter::repeat_n(Key::Down, at)
                            .chain([Key::Enter])
                            .collect();
                        if let Mode::Choice { hover, .. } = &mut game.engine.mode {
                            *hover = Some(0);
                        }
                    }
                    Mode::Screen { .. } => input.push(InputEvent::KeyDown(Key::Enter)),
                    _ => {}
                }
            }
            if since > 8
                && let Some(key) = keys.pop_front()
            {
                input.push(InputEvent::KeyDown(key));
            }
            let event = step(&mut game, &mixer, &mut canvas, number, &input);
            if game.vm.vars.script_name() == "ENDING" && ending.is_none() {
                let flags: Vec<usize> = (470..=483)
                    .chain(560..=565)
                    .chain([10])
                    .filter(|&f| game.vm.vars.flag(f))
                    .collect();
                ending = Some(flags);
            }
            if event == SessionEvent::ToMenu {
                ended = true;
                break;
            }
        }
        assert!(ended, "the chart did not end");
        assert!(answers.is_empty(), "answers left: {answers:?}");
        // `ENDING.OBJ` plays one block per heroine whose flag pair is
        // set, then the staff roll.
        let ending = ending.expect("no ending");
        for pair in [[471, 472], [473, 474], [476, 476], [480, 481], [482, 483]] {
            assert!(
                pair.iter().any(|f| ending.contains(f)),
                "no epilogue {pair:?}: {ending:?}"
            );
        }
        assert!(game.engine.roll_start.is_some(), "no staff roll");
    }

    /// A step of a route from `tests/data/routes.txt`.
    #[derive(Debug, Clone)]
    enum RouteStep {
        Map(i32),
        Answer(String),
        /// Go where the head nurse is (`w135`, drawn by `DEFINE`
        /// subroutine 72 for each half hour) until the end of this day.
        Follow(i32),
    }

    /// The step, and when the guide has it: half hours from 11/27 0:00 for
    /// places, the start of the day for answers.
    #[derive(Debug, Clone)]
    struct Step {
        at: Option<i32>,
        what: RouteStep,
    }

    /// A route of `tests/data/routes.txt`.
    struct Route {
        name: String,
        /// The ending flags, `bad`, or the script it ends in.
        ending: String,
        /// Whether it starts with the global flags the route before it
        /// left (a playthrough after it), and the global flags it must
        /// leave set.
        carry: bool,
        global: Vec<usize>,
        steps: Vec<Step>,
    }

    /// The routes of `tests/data/routes.txt`.
    fn routes() -> Vec<Route> {
        let mut routes: Vec<Route> = Vec::new();
        let mut last = 0;
        for line in include_str!("../tests/data/routes.txt").lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix("route ") {
                routes.push(Route {
                    name: name.to_string(),
                    ending: String::new(),
                    carry: false,
                    global: Vec::new(),
                    steps: Vec::new(),
                });
                last = 0;
                continue;
            }
            if line == "carry" {
                routes.last_mut().unwrap().carry = true;
                continue;
            }
            if let Some(flags) = line.strip_prefix("global ") {
                let flags = flags.split(' ').map(|f| f.parse().unwrap());
                routes.last_mut().unwrap().global = flags.collect();
                continue;
            }
            if let Some(ending) = line.strip_prefix("ending ") {
                routes.last_mut().unwrap().ending = ending.to_string();
                continue;
            }
            let mut parts = line.splitn(4, ' ');
            let (kind, day, time, what) = (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
            );
            let day = day.parse::<i32>().ok();
            let step = match kind {
                "M" => {
                    // The guide's 12-hour clock: 10:00 to 7:30 (p.m.). Two
                    // places at one time are a slip for consecutive ones.
                    let at = day.zip(time.split_once(':')).map(|(d, (h, m))| {
                        let h: i32 = h.parse().unwrap();
                        let h = if h < 8 { h + 12 } else { h };
                        (d * 48 + h * 2 + m.parse::<i32>().unwrap() / 30).max(last + 1)
                    });
                    last = at.unwrap_or(last);
                    Step {
                        at,
                        what: RouteStep::Map(what.parse().unwrap()),
                    }
                }
                "F" => Step {
                    at: Some(day.unwrap() * 48),
                    what: RouteStep::Follow(what.parse().unwrap()),
                },
                _ => Step {
                    at: Some(day.unwrap_or(0) * 48),
                    what: RouteStep::Answer(what.to_string()),
                },
            };
            routes.last_mut().unwrap().steps.push(step);
        }
        routes
    }

    /// Full-width letters and signs as ASCII, dots as `.`, without spaces,
    /// to compare the guide's answers with the game's.
    fn fold(text: &str) -> String {
        text.chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| match c {
                '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap(),
                '・' => '.',
                c => c,
            })
            .collect::<String>()
            .replace('…', "...")
            .replace("こと", "事")
    }

    /// How much `answer` reads like `option`: 1 when it is part of it, 0
    /// when their numbers differ, else the share of characters in common,
    /// in order.
    fn likeness(answer: &str, option: &str) -> f32 {
        let (a, o) = (fold(answer), fold(option));
        if o.contains(&a) {
            return 1.0;
        }
        // "2時間" is not "1時間".
        let digits = |t: &str| t.chars().filter(char::is_ascii_digit).collect::<String>();
        if digits(&a) != digits(&o) {
            return 0.0;
        }
        let (a, o): (Vec<char>, Vec<char>) = (a.chars().collect(), o.chars().collect());
        let mut table = vec![vec![0usize; o.len() + 1]; a.len() + 1];
        for i in 0..a.len() {
            for j in 0..o.len() {
                table[i + 1][j + 1] = if a[i] == o[j] {
                    table[i][j] + 1
                } else {
                    table[i][j + 1].max(table[i + 1][j])
                };
            }
        }
        2.0 * table[a.len()][o.len()] as f32 / (a.len() + o.len()).max(1) as f32
    }

    /// How a route ended.
    #[derive(Debug)]
    struct Outcome {
        /// The `ENDING.OBJ` flags set (see [`ENDING_FLAGS`]).
        ending: Option<Vec<usize>>,
        roll: bool,
        /// Steps never used, and what the run did on its own.
        left: usize,
        log: Vec<String>,
        /// The scripts the run went through, and the last lines it showed.
        scripts: Vec<String>,
        last: Vec<String>,
        /// The global flags at the end.
        global: crate::system::GlobalFlags,
    }

    /// The flags `EPI1`, `EPI2` and `ENDING` choose their blocks by.
    const ENDING_FLAGS: [usize; 27] = [
        470, 471, 472, 473, 474, 475, 476, 477, 478, 479, 480, 481, 482, 483, 484, 485, 486, 487,
        488, 489, 554, 561, 562, 563, 564, 565, 10,
    ];

    /// The rests at home, in half hours.
    const RESTS: [(&str, i32); 4] = [("3時間", 6), ("2時間", 4), ("1時間", 2), ("30分", 1)];

    /// Plays `steps` from a new game to the ending, with `finished`
    /// playthroughs and the global flags `global` before it. On the map it
    /// goes where the next place says once its time has come, resting at
    /// home until then; at a choice it takes the first pending answer that
    /// fits. The random numbers start from a fixed seed.
    fn play_route(
        steps: &[Step],
        finished: u8,
        global: Option<&crate::system::GlobalFlags>,
    ) -> Option<Outcome> {
        let mut game = open()?;
        if let Some(global) = global {
            game.engine.global = global.clone();
        }
        let mut bytes = vec![0; 512];
        bytes[crate::system::PLAYS_BYTE] = finished;
        game.engine.global.merge_plays(&bytes);
        let mixer = Mixer::new(3);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        game.start(Start::NewGame).unwrap();
        game.vm.vars.seed(1);
        game.engine.player.skip_unread = true;
        let mut done = vec![false; steps.len()];
        let mut log = Vec::new();
        let mut keys = std::collections::VecDeque::new();
        let mut ending = None;
        let (mut current, mut since) = (None::<String>, 0u64);
        let is_map = |i: usize| matches!(steps[i].what, RouteStep::Map(_) | RouteStep::Follow(_));
        let (mut scripts, mut last) = (Vec::<String>::new(), Vec::<String>::new());
        for number in 0..400_000u64 {
            let kind = match &game.engine.mode {
                Mode::Screen { kind, .. } => Some(format!("{kind:?}")),
                Mode::Choice { .. } => Some("Choice".to_string()),
                Mode::Ended(why) => panic!("ended: {why}"),
                _ => None,
            };
            if kind != current {
                current = kind.clone();
                since = 0;
            }
            since += 1;
            assert!(
                since < 2000,
                "stuck on {current:?} at {:?}",
                game.vm.position()
            );
            let mut input = Vec::new();
            if !game.engine.skipping && !game.engine.fast_start {
                input.push(InputEvent::KeyDown(Key::Control));
            }
            let vars = &game.vm.vars;
            let now = (vars.word(131) - 1).clamp(0, 6) * 48 + vars.word(128);
            // The next place to go, and the one after it.
            let mut places = (0..steps.len()).filter(|&i| is_map(i) && !done[i]);
            let (place, after) = (places.next(), places.next());
            if since == act_after(&game.engine) {
                match &game.engine.mode {
                    Mode::Screen {
                        menu,
                        kind: ScreenKind::Map,
                    } => {
                        // Answers of past days the game never asked for.
                        for i in 0..steps.len() {
                            if !done[i] && !is_map(i) && steps[i].at.unwrap() + 48 <= now {
                                log.push(format!("{now}: not asked: {:?}", steps[i].what));
                                done[i] = true;
                            }
                        }
                        // Of the places whose time has come, the last.
                        let due = |i: Option<usize>| {
                            i.is_some_and(|i| steps[i].at.is_none_or(|at| at <= now))
                        };
                        for i in 0..steps.len() {
                            if let RouteStep::Follow(until) = steps[i].what
                                && !done[i]
                                && now >= (until + 1) * 48
                            {
                                done[i] = true;
                            }
                        }
                        let mut places = (0..steps.len()).filter(|&i| is_map(i) && !done[i]);
                        let mut place = places.next();
                        let pending: Vec<usize> = (0..steps.len())
                            .filter(|&i| is_map(i) && !done[i])
                            .collect();
                        let mut rest = pending.into_iter().skip(1);
                        while due(place) {
                            let later = rest.next();
                            if !due(later) || later.is_some_and(|i| steps[i].at.is_none()) {
                                break;
                            }
                            let i = place.unwrap();
                            log.push(format!("{now}: missed {:?}", steps[i]));
                            done[i] = true;
                            place = later;
                        }
                        let value = match place.filter(|&i| due(Some(i))) {
                            Some(i) => {
                                // Answers before this place are past.
                                for j in 0..i {
                                    if !done[j] && steps[j].at.unwrap_or(0) < now - now % 48 {
                                        log.push(format!("{now}: not asked: {:?}", steps[j].what));
                                        done[j] = true;
                                    }
                                }
                                match steps[i].what {
                                    RouteStep::Follow(_) => {
                                        let nurse = game.vm.vars.word(135);
                                        log.push(format!(
                                            "{now}: nurse at {nurse} (met {})",
                                            game.vm.vars.word(134)
                                        ));
                                        nurse.max(0)
                                    }
                                    RouteStep::Map(value) => {
                                        done[i] = true;
                                        value
                                    }
                                    RouteStep::Answer(_) => unreachable!(),
                                }
                            }
                            None => {
                                log.push(format!("{now}: home"));
                                0
                            }
                        };
                        if std::env::var_os("LPP_ROUTE_TRACE").is_some() {
                            let w130 = game.vm.vars.word(130);
                            let w64: Vec<i32> = (64..=69).map(|w| game.vm.vars.word(w)).collect();
                            log.push(format!(
                                "{now}: go {value} (w130 {w130}, w64.. {w64:?}) after {scripts:?}"
                            ));
                            scripts.clear();
                        }
                        let item = menu.items.iter().find(|i| i.value == value).unwrap();
                        let (x, y, w, h) = item.hit;
                        input.push(click_at(x + w as i32 / 2, y + h as i32 / 2));
                    }
                    Mode::Choice { items, .. } => {
                        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
                        // Pending answers up to the place after the next,
                        // not before their day.
                        let until = after.unwrap_or(steps.len());
                        let found = (0..until)
                            .filter(|&i| !done[i] && !is_map(i) && steps[i].at.unwrap() <= now)
                            .find_map(|i| {
                                let RouteStep::Answer(a) = &steps[i].what else {
                                    unreachable!()
                                };
                                let at = texts.iter().position(|t| likeness(a, t) >= 0.75)?;
                                Some((i, at))
                            });
                        let at = match found {
                            Some((i, at)) => {
                                done[i] = true;
                                log.push(format!(
                                    "{now}: {texts:?}: {} (w130 {})",
                                    texts[at],
                                    game.vm.vars.word(130)
                                ));
                                at
                            }
                            None => {
                                // At home: out when the next place is due,
                                // else the longest rest that is not too long.
                                // Following the nurse, the shortest rest.
                                let wait = match place.map(|i| &steps[i].what) {
                                    Some(RouteStep::Follow(_)) => Some(1),
                                    _ => place.and_then(|i| steps[i].at).map(|at| at - now),
                                };
                                let rest = RESTS.iter().find_map(|&(name, half)| {
                                    let at = texts.iter().position(|t| fold(t).contains(name))?;
                                    wait.is_some_and(|w| w >= half).then_some(at)
                                });
                                let out = texts.iter().position(|t| *t == "出かける");
                                let neutral = texts.iter().position(|t| t.contains("寄らない"));
                                let at = rest.or(out).or(neutral).unwrap_or(0);
                                log.push(format!(
                                    "{now}: {texts:?} not in the guide: {}",
                                    texts[at]
                                ));
                                at
                            }
                        };
                        keys = std::iter::repeat_n(Key::Down, at)
                            .chain([Key::Enter])
                            .collect();
                        if let Mode::Choice { hover, .. } = &mut game.engine.mode {
                            *hover = Some(0);
                        }
                    }
                    Mode::Screen { .. } => input.push(InputEvent::KeyDown(Key::Enter)),
                    _ => {}
                }
            }
            if since > 8
                && let Some(key) = keys.pop_front()
            {
                input.push(InputEvent::KeyDown(key));
            }
            let event = step(&mut game, &mixer, &mut canvas, number, &input);
            let script = game.vm.vars.script_name();
            if scripts.last().is_none_or(|s| *s != script) {
                scripts.push(script);
            }
            if let Mode::Message { page, .. } = &game.engine.mode
                && last.last().is_none_or(|t| *t != page.text)
            {
                last.push(page.text.clone());
                if last.len() > 6 {
                    last.remove(0);
                }
            }
            if game.vm.vars.script_name() == "ENDING" && ending.is_none() {
                let set = ENDING_FLAGS
                    .iter()
                    .copied()
                    .filter(|&f| game.vm.vars.flag(f));
                ending = Some(set.collect());
            }
            if event == SessionEvent::ToMenu {
                for (i, step) in steps.iter().enumerate().filter(|&(i, _)| !done[i]) {
                    log.push(format!("left {i}: {step:?}"));
                }
                return Some(Outcome {
                    ending,
                    roll: game.engine.roll_start.is_some(),
                    left: done.iter().filter(|d| !**d).count(),
                    log,
                    scripts: scripts.split_off(scripts.len().saturating_sub(8)),
                    last,
                    global: game.engine.global.clone(),
                });
            }
        }
        let left = steps.iter().zip(&done).find(|(_, d)| !**d);
        panic!("the route did not end; next: {left:?}");
    }

    /// Plays every route of the second walkthrough (`tests/data/routes.txt`)
    /// to its ending. `LPP_ROUTE` plays one; `LPP_ROUTE_TRACE` logs every
    /// move.
    #[test]
    fn routes_of_the_walkthrough() {
        let only = std::env::var("LPP_ROUTE").ok();
        let routes = routes();
        // A route that carries on from the one before plays it too.
        let wanted = |i: usize| {
            only.as_ref().is_none_or(|o| {
                (i..routes.len())
                    .take_while(|&j| j == i || routes[j].carry)
                    .any(|j| routes[j].name == *o)
            })
        };
        let mut global = None;
        for (finished, route) in routes.iter().enumerate() {
            if !wanted(finished) {
                continue;
            }
            let carried = global.take().filter(|_| route.carry);
            let Some(outcome) = play_route(&route.steps, finished as u8, carried.as_ref()) else {
                return;
            };
            let name = &route.name;
            eprintln!(
                "== {name}: {:?} roll {} left {}",
                outcome.ending, outcome.roll, outcome.left
            );
            for line in &outcome.log {
                eprintln!("   {line}");
            }
            eprintln!("   scripts {:?}", outcome.scripts);
            let kept: Vec<usize> = (4000..4064).filter(|&f| outcome.global.flag(f)).collect();
            eprintln!("   global {kept:?}");
            for line in &outcome.last {
                eprintln!("   > {}", line.replace('\n', " "));
            }
            assert_eq!(outcome.left, 0, "{name}: steps never used");
            for &flag in &route.global {
                assert!(
                    outcome.global.flag(flag),
                    "{name}: global flag {flag} not set"
                );
            }
            global = Some(outcome.global.clone());
            if route.ending == "bad" {
                // `ENDING` without a heroine: back to the title, no roll.
                assert_eq!(outcome.ending, Some(Vec::new()), "{name}");
                assert!(!outcome.roll, "{name}: a staff roll");
            } else if route.ending.starts_with(|c: char| c.is_ascii_digit()) {
                let ending = outcome.ending.as_ref().map(|flags| {
                    flags
                        .iter()
                        .map(|f| f.to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                });
                assert_eq!(ending.as_deref(), Some(route.ending.as_str()), "{name}");
                assert!(outcome.roll, "{name}: no staff roll");
            } else {
                assert_eq!(outcome.ending, None, "{name}");
                assert_eq!(outcome.scripts.last(), Some(&route.ending), "{name}");
            }
        }
    }
}
