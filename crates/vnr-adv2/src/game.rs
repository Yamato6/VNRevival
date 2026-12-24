//! Pure Mail running on the script machine.
//!
//! [`Game`] boots like `PMAIL.EXE` (`0x424d40`): it loads `pmail.obj` for
//! its shared functions, then runs `start.obj`. The [`Machine`] executes
//! the bytecode; [`Engine`] implements the engine functions (`sys`) on top
//! of the runtime.
//!
//! Every engine function the scripts call is implemented here, each
//! checked against its handler in `PMAIL.EXE`:
//!
//! | `sys` | Implemented as | Basis |
//! |---|---|---|
//! | `01` | show the logged text; its voice is the pool entry after it | handler reads the log; data |
//! | `03` | hide the message window at once | handler `0x4232f0`, `0x40d990` mode 2 |
//! | `05` | speaker style and name | handler `0x422440` |
//! | `07` | choice between the logged strings; 1-based answer into the variable; the option picked is recorded across playthroughs | handler `0x422b80`, drawn by `0x419f70` |
//! | `10` | continue in another script | handler `0x423440` |
//! | `12` | chapter title, shown in the window title | `0x4224b0`, `0x42b400` |
//! | `21`, `22` | wait (milliseconds); any input ends it. `22` is scaled by `MessageWait`/80, 1:1 with the INI default | `0x423320`, `0x4233a0` |
//! | `30` | background, clears characters | handler `0x4247b0` |
//! | `31` | character sprite: position, id, tint, mouth | handler `0x423740`; see [`crate::character`] |
//! | `40` | show the staged scene through a transition and wait for it | handler `0x423d40`; see [`crate::transition`] |
//! | `45` | fill the scene with a colour (r, g, b), clearing the background and characters; shown by the next `40` or `41` | handler `0x423de0`, `FillRGB` of `LOCPU.DLL` |
//! | `60` | sound effect; a second number other than 0 loops it until `63` or `64` | `0x423e60`, `0x427080`; the mixer restarts it at its end (`0x4202c0`) |
//! | `70`, `73` | music track `MM%03d` (its second number is the loop flag; `pmail.obj` always passes one that loops), stop music | `0x424680`, `0x407460`, `0x4246e0` |
//! | `80` | voice (style, plain file, file saying the hero's name); skipping stops the voice instead | handler `0x424090` |
//! | `d5` | title menu; 1-based choice into the variable. With VNRevival's menu, a new game answers 1 at once and otherwise the game returns to that menu | `0x422a10`, `0x42c890`; see [`TitleMenu`] |
//! | `e1` | load screen (title); closing it without loading resumes the script | `start.obj` |
//! | `04` | history entry only (the text is in pictures or windows) | handler `0x422d80` |
//! | `20` | wait for a click, as after a message | handler `0x4232b0`, `0x41ab10` |
//! | `63`, `83` | stop the sound effect, the voice | `0x426e00`, `0x424590` |
//! | `65`, `85` | wait until the sound effect, the voice ends | `0x424000`, `0x4245c0` |
//! | `a0`–`c3`, `33`, `34`, `50` | the in-game PC | see [`crate::pc`] |
//! | `11` | clear the game variables (ids below `0x4000`) | `0x401040` |
//! | `13`, `14` | restore points of the original's save (nothing to do) | `0x425730`, `0x425de0` |
//! | `17` | new game: ask for the hero's names (the interface shows the game options, as the original's dialog) | `0x421d20`; see [`crate::names`] |
//! | `18`, `d8` | clear the history and the chat log | `0x421d00`, `0x4220f0` |
//! | `d7` | unlock a scene of the replay list | `0x421f50`; see [`crate::system`] |
//! | `35` | play a movie (`MOVIE/<name>L_I5.AVI`); a click ends it | strings of `PMAIL.EXE`, `OF_ADV2.INI`; see [`crate::movie`] |
//! | `74`, `64` | fade out the music, the sound effect (time code 0–4) | `0x4246f0`, `0x424050`; see [`fade_frames`] |
//! | `d6` | record a memory of a heroine (picture, voice) | `0x421fc0`; see [`crate::roll`] |
//! | `d3` | the ending's staff roll (heroine, music track) | `0x422090`, `0x411260`; see [`crate::roll`] |
//! | `89` | the calendar's voice: a heroine says the date | `0x424190`; see [`calendar_voice`] |
//! | `15` | developer warning: printed on stderr | `0x422d40` |
//! | `41` | show the staged scene at once, without a transition | `0x423d20` |
//! | `19` | branch label, shown by the original in its window title (`%s - [%s][%s]`); nothing to do | `0x422530` |
//!
//! Engine variables (`0x5000`–`0x5FFF`) are the system flags of
//! [`crate::system`]: the machine reads and writes them through `0x410d00`
//! and `0x410ce0` (set up at `0x424d2a`), so what the scripts store there
//! (the extras flag `0x100`, the title style `0x106`, ...) outlives the
//! playthrough. Ids `0x0`–`0xE` are the exception: `0x410d00` computes
//! them from the engine's state, and the game keeps them with the save.
//!
//! `d0`–`d2` and `d4` belong to the original's extras menu
//! (`extra.obj`), which VNRevival replaces. Any other number is ignored
//! and reported once on stderr; the game's scripts use none.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use vnr_core::saves::Slots;
use vnr_core::settings::StartScreen;
use vnr_core::ui::Surface;
use vnr_core::{
    BackendError, Canvas, Clip, Color, Ducking, Font, FontChoice, FontFamily, Frame, GalleryEntry,
    GameOption, HistoryEntry, InputEvent, Key, Language, Mixer, MouseButton, Outline, Pointer,
    ReplayScene, SaveData, Session, SessionEvent, Settings as PlayerSettings, Sprite, Start,
    TextStyle, Track,
};

use crate::assets::Assets;
use crate::backlog::{self, Button, Drag, Entry, History, View};
use crate::character::{
    self, Cast, Character, CharacterState, MOUTH_PERIOD, MOUTH_WINDOW, Mouth, NO_TINT,
};
use crate::cursor::Pointers;
use crate::ini::Settings;
use crate::mods::{self, ModEntry};
use crate::movie::Movie;
use crate::names::{NameDefaults, Names};
use crate::options::GameOptions;
use crate::pc::{self, Label, Line, Mail, PcView, Popup};
use crate::roll::{self, Cue, Memories, Page};
use crate::save::{self, EngineState, SaveFile, SavedMode, SceneState};
use crate::system::{self, ChosenOptions, HeardTracks, ReadMessages, SystemData};
use crate::transition::{self, Effect, MorningPictures, Transition};
use crate::vm::{Control, Host, Machine, Status, Value};

/// Screen size of the engine.
pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 600;

/// Mixer channels.
pub const CHANNEL_MUSIC: usize = 0;
pub const CHANNEL_SOUND: usize = 1;
pub const CHANNEL_VOICE: usize = 2;
pub const CHANNEL_MOVIE: usize = 3;
pub const CHANNELS: usize = 4;

/// How long the music and sound effects stay at half volume after a
/// voice (`BgmWithVoiceVol50p`): the original's mixer (`0x4216a0`) holds
/// them lowered for 30 of its blocks after the voice channel stops, and
/// a block is `0xc0f0` bytes of 44.1 kHz 16-bit stereo (`0x421970`,
/// `0x4202c0`), about 8.4 s in all.
pub const DUCK_HOLD_FRAMES: usize = 30 * (0xc0f0 / 4);

/// Fade speed when a picture change is shown without `sys 40`
/// (240 ms).
const IMPLICIT_FADE_STEP: u32 = 16;
/// Engine variables below this id are the engine's own state, not
/// system flags (`0x410d00`).
const ENGINE_STATE_END: u16 = 0xF;
/// System flag "the extras are open" (`0x42c8cb`).
const EXTRAS_FLAG: usize = 0x100;
/// System flag of the title style: the heroine of the last ending seen,
/// written by `pm_end.obj` (`0` = `a` … `6` = `g`; 7 and 8, two of
/// Hiromi's endings, show `a`).
const TITLE_STYLE_FLAG: usize = 0x106;
/// Title styles (`TITL00a`–`TITL00g`).
const TITLE_STYLES: i32 = 7;
/// Frames (100 ms) the original waits before a message's text appears.
const MESSAGE_PAUSE: u64 = 6;
/// The title menu appears through patterned wipe `0x215` at speed 2,
/// then waits 500 ms (`0x42ca39`), when `sys d5` is given 0; otherwise
/// through a cross-fade at speed 1.
const TITLE_WIPE: i32 = 0x215;
const TITLE_PAUSE_MS: u64 = 500;
/// VNRevival's buttons to change the title style (previous, next).
const STYLE_ARROWS: [(i32, i32, u32, u32); 2] = [(708, 560, 36, 30), (750, 560, 36, 30)];
/// Variables of a playthrough: ids below this are cleared by `sys 11`
/// (`0x401040`); higher ones keep system data.
const GAME_VARIABLES_END: u16 = 0x4000;
/// Script with the shared functions, loaded first.
const LIBRARY: &str = "pmail";
/// The game option that picks the translation.
const TRANSLATION_OPTION: &str = "translation";
const STEP_BUDGET: usize = 200_000;
/// The message box of the original; it grows upwards (up to
/// [`BOX_TOP`]) when larger text needs more room.
const BOX: (i32, i32, u32, u32) = (20, 424, 760, 166);
const BOX_TOP: i32 = 200;
/// Space between the box edge and the text.
const BOX_PADDING: f32 = 12.0;
/// The inside of the original's message window (`WAKUH`, which it fills
/// with the `MesWin_*` colour).
const WINDOW_INSIDE: (i32, i32, u32, u32) = (50, 451, 700, 137);
/// Space between the window's inside and the text, across and down.
const WINDOW_MARGIN: (f32, f32) = (16.0, 8.0);
/// The window's buttons (`BOT.MSK`): hide the window, auto mode.
const WINDOW_BUTTONS: [(i32, i32, u32, u32); 2] = [(751, 546, 16, 16), (751, 563, 16, 16)];
/// A choice's options in the original (`0x419f70`): slots this wide and
/// tall, this far apart, centred on the screen.
const CHOICE_SLOT: (u32, u32, i32) = (512, 52, 68);
/// Row of the choice pictures (`SEL`, `SELH`) at a slot's top: `0x40cf50`
/// draws them this far up.
const CHOICE_ART_TOP: i32 = 206;
/// Space between an option's fill (`SELH`) and its text, across.
const CHOICE_MARGIN: f32 = 12.0;
/// Fill of a hovered option already picked in some playthrough (the
/// third tint of `SELH`, `0x416124`).
const CHOSEN_FILL: Color = Color::rgb(0, 150, 0);
/// The original's history (`0x4066a0`, `0x405bc0`): where names and
/// text start, the text as far from the right edge as from the left.
const HISTORY_NAME_X: f32 = 56.0;
const HISTORY_TEXT_X: f32 = 84.0;
/// The scene shows behind the history at a quarter of its brightness
/// (`HalfTone25P`): black at this opacity over it.
const HISTORY_SHADE: u8 = 191;
/// Frames between two steps while the history is dragged away from
/// the grip.
const DRAG_REPEAT: u64 = 6;
/// Where the grip's picture goes from the point the drag started.
const GRIP_OFFSET: (i32, i32) = (-15, -16);
/// Frames of the marks of a message waiting for a click, and game
/// frames each shows (`0x41ab10` moves on every tenth 17 ms wait).
const WAIT_FRAMES: usize = 4;
const WAIT_STEP: u64 = 10;
/// The order of the frames of the mark without auto mode, which goes
/// back and forth; the auto mode one goes round.
const WAIT_ORDER: [usize; 6] = [0, 1, 2, 3, 2, 1];

/// Text colour of options already picked (style 28, `0x41c150`).
const CHOSEN_TEXT: Color = Color::rgb(184, 248, 255);
/// Background picture formats: `.crgb`, and one `.dib` (`hiro17`).
const BACKGROUND: &[&str] = &["crgb", "dib"];

/// The fonts of the game text: one font for everything, or with the
/// original fonts one per family (the ini gives each speaker style a
/// mincho or a gothic font).
struct Fonts {
    gothic: Font,
    mincho: Option<Font>,
    /// With the original fonts, ＭＳ ゴシック (fixed width) for the PC's
    /// chat.
    chat: Option<Font>,
    /// The setting they come from; `None` for a font given with `--font`.
    choice: Option<FontChoice>,
}

impl Fonts {
    fn load(path: Option<&Path>, choice: FontChoice) -> Result<Self, BackendError> {
        if let Some(path) = path {
            return Ok(Self {
                gothic: Font::load(path, 0)?,
                mincho: None,
                chat: None,
                choice: None,
            });
        }
        let mincho = match choice {
            FontChoice::Original => Some(choice.load(FontFamily::Mincho)?),
            _ => None,
        };
        // ＭＳ ゴシック is the first face of the file ＭＳ Ｐゴシック is in.
        let chat = match choice {
            FontChoice::Original => (choice.find(FontFamily::Gothic))
                .filter(|(path, _)| {
                    path.file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case("msgothic.ttc"))
                })
                .and_then(|(path, _)| Font::load(&path, 0).ok()),
            _ => None,
        };
        Ok(Self {
            gothic: choice.load(FontFamily::Gothic)?,
            mincho,
            chat,
            choice: Some(choice),
        })
    }

    /// The font of the PC's text, and of its chat if it has its own.
    fn pc(&mut self) -> (&mut Font, Option<&mut Font>) {
        (&mut self.gothic, self.chat.as_mut())
    }

    fn get(&mut self, family: FontFamily) -> &mut Font {
        match (family, &mut self.mincho) {
            (FontFamily::Mincho, Some(mincho)) => mincho,
            _ => &mut self.gothic,
        }
    }
}

/// What the game is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    /// Running the script.
    Running,
    /// A message is on screen.
    Message {
        text: String,
        speaker: Option<String>,
        style: usize,
        shown: usize,
        /// Frames left before the text starts to appear.
        pause: u64,
    },
    /// A choice; the answer goes into `variable`. `refs` are the pool
    /// entries of the options' texts, which record the options picked.
    Choice {
        options: Vec<String>,
        refs: Vec<(u16, u16)>,
        variable: Option<u16>,
        hover: Option<usize>,
    },
    /// The title menu; it takes input from frame `ready` on (once it
    /// has appeared).
    Title {
        variable: Option<u16>,
        menu: TitleMenu,
        hover: Option<usize>,
        ready: u64,
    },
    /// Waiting until a frame number.
    Wait(u64),
    /// A pop-up plays until a frame number; when `cut`, a click ends it
    /// on its last frame (the program then fades to it, `0x40c3a0(1, 0,
    /// 0)`; here the pop-up is drawn over any fade, so it just jumps).
    /// Skipping does not shorten it.
    Popup { until: u64, cut: bool },
    /// Waiting for a click.
    Click,
    /// The staff roll of an ending.
    Roll,
    /// Waiting for a transition to end.
    Transition,
    /// Stopped while a menu is open.
    Paused,
    /// Waiting until a mixer channel is silent (a click skips).
    Channel(usize),
    /// A movie is playing (a click ends it).
    Movie,
    /// The script stopped.
    Ended(String),
}

/// What is on screen, apart from text.
#[derive(Clone, Default)]
struct Scene {
    fill: Option<Color>,
    background: Option<Arc<Sprite>>,
    characters: Cast,
    /// The PC screen drawn over the background.
    pc: PcView,
    /// Bumped on every change to `pc`, to notice them cheaply.
    pc_revision: u64,
    /// Name of the background picture, for saves.
    background_name: Option<String>,
}

impl Scene {
    fn draw(&self, canvas: &mut Canvas, fonts: &mut Fonts) {
        canvas.clear(self.fill.unwrap_or(Color::BLACK));
        if let Some(bg) = &self.background {
            canvas.draw(bg, 0, 0, 255);
        }
        self.characters.draw(canvas);
        let (font, chat) = fonts.pc();
        self.pc.draw(canvas, font, chat);
    }

    /// Clears what a new background or fill replaces.
    fn clear_layers(&mut self) {
        self.characters.clear();
        self.pc.clear();
        self.pc_revision += 1;
    }

    fn same_picture(&self, other: &Scene) -> bool {
        self.fill == other.fill
            && opt_ptr(&self.background) == opt_ptr(&other.background)
            && self.characters.same_picture(&other.characters)
    }
}

/// The engine side: assets, presentation state and the `sys` functions.
pub struct Engine {
    assets: Assets,
    settings: Settings,
    fonts: Fonts,
    mixer: Option<Mixer>,
    frame: u64,

    mode: Mode,
    /// Scene being built by the script.
    staged: Scene,
    /// Scene on screen.
    shown: Scene,
    shown_canvas: Canvas,
    /// Transition in progress.
    transition: Option<Transition>,
    /// `GrpWipeWait` (ms per transition step).
    wipe_wait: u32,
    /// Folder of the save slots, to know whether the title offers "Load".
    saves_dir: Option<PathBuf>,
    /// Position in the engine's mouth sequences.
    mouth_step: usize,
    /// Pictures of the morning wipe, once loaded (`None` inside if
    /// missing).
    morning: Option<Option<Arc<MorningPictures>>>,
    window_visible: bool,
    speaker: (usize, String),
    chapter: String,
    /// Engine variables below [`ENGINE_STATE_END`] (the others are
    /// system flags).
    engine_vars: BTreeMap<u16, i32>,
    unknown: BTreeSet<u8>,
    skipping: bool,
    hidden: bool,

    /// Chat lines since the last `sys a1`.
    chat_log: Vec<Line>,
    /// Lines of the mail being built (`sys b2`).
    mail_lines: Vec<Line>,
    /// Paragraphs of the letter being built (`sys c2`).
    letter: Vec<String>,
    /// Pop-up animations on screen.
    popups: Vec<Popup>,

    /// Names of the scripts loaded so far, by id (for saves).
    script_names: BTreeMap<u16, String>,
    /// Music track playing.
    music: Option<i32>,
    /// The sound effect last started with its loop flag (`sys 60`); a
    /// save keeps it while it still plays, as the original's does.
    looped_sound: Option<String>,
    /// What the interface should do after this frame.
    event: Option<SessionEvent>,
    /// Running the start-up at full speed, unseen, until the title,
    /// which is answered with "new game".
    fast_start: bool,
    /// Message history.
    history: History,
    /// The hero's names (set at a new game by `sys 17`).
    names: Names,
    /// Flags kept across playthroughs.
    system: SystemData,
    /// The player's settings (from the interface).
    player: PlayerSettings,
    /// This game's own options.
    options: GameOptions,
    /// Music heard, for the music room.
    heard: HeardTracks,
    /// Replaying a scene of the extras: going back to the extras script
    /// ends it.
    replay: bool,
    /// Fraction of a character of text still to reveal.
    reveal: f32,
    /// Install folder.
    root: PathBuf,
    /// The movie playing.
    movie: Option<Movie>,
    /// Messages read in any playthrough.
    read: ReadMessages,
    /// Auto mode (set by the interface).
    auto: bool,
    /// The original's message window, loaded on first use (`Some(None)`
    /// if its pictures are missing).
    window_art: Option<Option<WindowArt>>,
    /// Whether the message on screen is in the original's window (the
    /// text fits and high contrast is off); its buttons work then.
    framed: bool,
    /// The window button under the pointer.
    window_hover: Option<usize>,
    /// Whether the choice on screen is drawn in the original's frames
    /// (every option fits on one line and high contrast is off).
    choice_framed: bool,
    /// Options picked at a choice in any playthrough.
    chosen: ChosenOptions,
    /// The original's history screen, while it is open.
    history_view: Option<View>,
    /// Frame when the message on screen was fully shown.
    message_done: Option<u64>,
    /// Characters to read at the current click wait (for auto mode).
    click_chars: usize,
    /// `sys 17` is waiting for the names.
    asking_names: bool,
    /// Each heroine's memories (`sys d6`).
    memories: BTreeMap<i32, Memories>,
    /// The staff roll playing.
    roll: Option<StaffRoll>,
}

/// A staff roll in progress (see [`crate::roll`]).
struct StaffRoll {
    heroine: i32,
    /// Frame it started at.
    start: u64,
    /// Milliseconds since then, as of the last frame.
    now: u64,
    cues: Vec<(u64, Cue)>,
    next: usize,
    page: Option<Page>,
    /// A click or a key ends it.
    can_skip: bool,
}

/// Mixer frames of a fade-out with time code `code` (`sys 74`, `64`) and
/// base `base` (see [`fade_base`]).
///
/// The engine lowers the volume in 256 steps of `period` samples, where
/// `period` is the base scaled by the code: × 1, ½, 2, ¼, 4 for codes
/// 0–4, and the code itself above that (`0x407290`). With base 43 codes
/// 0–4 last ¼, ⅛, ½, 1/16 and 1 second.
pub fn fade_frames(code: i32, base: i32) -> usize {
    let period = match code {
        0 => base,
        1 => base / 2,
        2 => base * 2,
        3 => base / 4,
        4 => base * 4,
        other => other.max(0),
    };
    256 * period.max(0) as usize
}

/// The fade base for `GrpWipeWait` (`wipe_wait`): `0x407600` sets it to
/// 43 only when that setting is 15 (its default); otherwise it keeps its
/// initial 0 and fades with codes 0–4 stop the sound at once. The setting
/// is field `0x374` of the settings at `0xf59de6`, read and written with
/// the key names of `0x416830`.
pub fn fade_base(wipe_wait: u32) -> i32 {
    if wipe_wait == 15 { 43 } else { 0 }
}

/// The voice of the calendar (`sys 89`): character `who` saying date
/// `day` (`MMDD`, from June 13 to July 22), as `V<c><kind><c>00<nn>`.
/// Characters 3–9 speak for themselves with kind 51; 10 and 11 are
/// character 3 with kinds 53 and 55, 12 is character 9 with kind 51
/// (`0x424190`). The files are in `SOUND.DAT`, not with the other voices,
/// and the engine plays them as a sound effect (`0x427080`).
pub fn calendar_voice(who: i32, day: i32) -> Option<String> {
    let n = match day {
        613..=630 => day - 612,
        701..=722 => day - 682,
        _ => return None,
    };
    let (c, kind) = match who {
        3..=9 => (who, 51),
        10 => (3, 53),
        11 => (3, 55),
        12 => (9, 51),
        0 => (0, 51),
        1 => (1, 53),
        2 => (2, 55),
        _ => return None,
    };
    Some(format!("V{c}{kind}{c}00{n:02}"))
}

impl Engine {
    fn play(&self, channel: usize, clip: Option<Arc<vnr_core::Clip>>) {
        if let (Some(mixer), Some(clip)) = (&self.mixer, clip) {
            mixer.play(channel, clip, self.channel_volume(channel));
        }
    }

    /// Mixer volume of a channel from the settings.
    fn channel_volume(&self, channel: usize) -> u16 {
        PlayerSettings::volume(match channel {
            CHANNEL_MUSIC | CHANNEL_MOVIE => self.player.music,
            CHANNEL_SOUND => self.player.sound,
            _ => self.player.voice,
        })
    }

    /// Applies changed settings to what is playing.
    fn apply_volumes(&self) {
        if let Some(mixer) = &self.mixer {
            for channel in [CHANNEL_MUSIC, CHANNEL_SOUND, CHANNEL_VOICE, CHANNEL_MOVIE] {
                mixer.set_volume(channel, self.channel_volume(channel));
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

    /// Starts music track `MM%03d`, or stops the music.
    fn play_music(&mut self, track: Option<i32>) {
        self.music = track;
        match track {
            Some(track) => {
                if let Err(e) = self.heard.hear(track) {
                    eprintln!("could not save the music heard: {e}");
                }
                let clip = self.assets.sound(&format!("mm{track:03}"));
                self.play(CHANNEL_MUSIC, clip);
            }
            None => self.stop(CHANNEL_MUSIC),
        }
    }

    /// `sys 60`: starts a sound effect, looping it when `looping`.
    fn play_sound(&mut self, name: &str, looping: bool) {
        let clip = self.assets.sound(name).map(|clip| {
            if looping && !clip.is_looping() {
                Arc::new((*clip).clone().looping_from(0))
            } else {
                clip
            }
        });
        self.looped_sound = looping.then(|| name.to_string());
        self.play(CHANNEL_SOUND, clip);
    }

    /// The looping sound effect, if it still plays.
    fn playing_loop(&self) -> Option<String> {
        let playing = (self.mixer.as_ref()).is_some_and(|m| m.is_playing(CHANNEL_SOUND));
        self.looped_sound.clone().filter(|_| playing)
    }

    /// `ASABASE` and `ASAFLASH`, loaded on first use.
    fn morning_pictures(&mut self) -> Option<Arc<MorningPictures>> {
        if self.morning.is_none() {
            let base = self.assets.gray("ASABASE.ALPF");
            let flash = self.assets.gray("ASAFLASH.ALPA");
            self.morning = Some(match (base, flash) {
                (Some((200, 150, base)), Some((250, 200, flash))) => {
                    Some(Arc::new(MorningPictures { base, flash }))
                }
                _ => None,
            });
        }
        self.morning.clone().flatten()
    }

    fn stop(&self, channel: usize) {
        if let Some(mixer) = &self.mixer {
            mixer.stop(channel);
        }
    }

    fn stop_all(&self) {
        for channel in [CHANNEL_MUSIC, CHANNEL_SOUND, CHANNEL_VOICE, CHANNEL_MOVIE] {
            self.stop(channel);
        }
    }

    /// Back to the state of a fresh start.
    fn reset(&mut self) {
        self.stop_all();
        self.mode = Mode::Running;
        self.staged = Scene::default();
        self.shown = Scene::default();
        self.shown_canvas.clear(Color::BLACK);
        self.transition = None;
        self.window_visible = false;
        self.speaker = (0, String::new());
        self.chapter.clear();
        self.engine_vars.clear();
        self.skipping = false;
        self.hidden = false;
        self.framed = false;
        self.window_hover = None;
        self.chat_log.clear();
        self.mail_lines.clear();
        self.letter.clear();
        self.popups.clear();
        self.music = None;
        self.looped_sound = None;
        self.event = None;
        self.fast_start = false;
        self.replay = false;
        self.history = History::default();
        self.history_view = None;
        self.names = self.options.names.clone();
        self.reveal = 0.0;
        self.movie = None;
        self.memories.clear();
        self.roll = None;
    }

    /// The rows of history entry `index` in the original's history:
    /// the name, if any, then the text wrapped.
    fn history_rows(&mut self, index: usize) -> Vec<HistoryRow> {
        let Some(entry) = self.history.get(index) else {
            return Vec::new();
        };
        let (speaker, text, style) = (entry.speaker.clone(), entry.text.clone(), entry.style);
        let size = self.player.text_px();
        let width = WIDTH as f32 - 2.0 * HISTORY_TEXT_X;
        let mut rows: Vec<_> = speaker
            .map(|name| (HISTORY_NAME_X, name, true))
            .into_iter()
            .collect();
        let font = self.fonts.get(self.settings.char_style(style).family);
        for paragraph in text.split('\n') {
            for line in font.wrap(paragraph, size, width) {
                rows.push((HISTORY_TEXT_X, line, false));
            }
        }
        rows
    }

    /// The entries of the original's history on screen, as `(entry,
    /// top, rows)` (see [`backlog::layout`]).
    fn history_placed(&mut self, view: &View) -> Vec<(usize, i32, Vec<HistoryRow>)> {
        let line = self.player.line_height(self.player.text_px());
        let mut rows = BTreeMap::new();
        let placed = backlog::layout(self.history.len(), view.current, HEIGHT as i32, |i| {
            let entry = self.history_rows(i);
            let height = (entry.len() as f32 * line).ceil() as i32;
            rows.insert(i, entry);
            height
        });
        placed
            .into_iter()
            .map(|(i, top)| (i, top, rows.remove(&i).unwrap_or_default()))
            .collect()
    }

    /// The history entry at `(x, y)`, if any.
    fn history_entry_at(&mut self, view: &View, x: i32, y: i32) -> Option<usize> {
        let line = self.player.line_height(self.player.text_px());
        let (left, right) = (
            HISTORY_NAME_X as i32,
            (WIDTH as f32 - HISTORY_TEXT_X) as i32,
        );
        self.history_placed(view)
            .into_iter()
            .find(|(_, top, rows)| {
                let bottom = *top + (rows.len() as f32 * line).ceil() as i32;
                (left..right).contains(&x) && (*top..bottom).contains(&y)
            })
            .map(|(i, _, _)| i)
    }

    /// Replays the voice of history entry `index`, if it has one.
    fn replay_history_voice(&mut self, index: usize) {
        if let Some(voice) = self.history.get(index).and_then(|e| e.voice.clone()) {
            let clip = self.assets.voice(&voice);
            self.play(CHANNEL_VOICE, clip);
        }
    }

    /// The original's history (`0x4066a0`): the scene darkened, the
    /// entry in the middle at full brightness and the others at half,
    /// and the bar on the right.
    fn draw_history(&mut self, canvas: &mut Surface) {
        let Some(view) = self.history_view.clone() else {
            return;
        };
        canvas.fill_rect(0, 0, WIDTH, HEIGHT, Color::rgba(0, 0, 0, HISTORY_SHADE));
        let size = self.player.text_px();
        let line = self.player.line_height(size);
        let (contrast, outline) = (self.player.high_contrast, self.player.outline);
        for (i, top, rows) in self.history_placed(&view) {
            let style = self.history.get(i).map_or(1, |e| e.style);
            for (n, (x, text, name)) in rows.iter().enumerate() {
                // Names in the first style, as in the message window.
                let cs = self.settings.char_style(if *name { 0 } else { style });
                let color = if i == view.current {
                    cs.color
                } else {
                    half(cs.color)
                };
                let ts = text_style(size, contrast, outline, color, cs.shadow, cs.bold);
                let y = top as f32 + n as f32 * line;
                canvas.text(self.fonts.get(cs.family), *x, y, text, ts);
            }
        }
        let Some(art) = (self.window_art.as_ref())
            .and_then(Option::as_ref)
            .and_then(|art| art.history.as_ref())
        else {
            return;
        };
        art.bar.draw(canvas);
        if view.dimmed {
            art.dark.draw(canvas);
        }
        match (view.drag, &art.grip) {
            (Some(drag), Some(grip)) => {
                let (dx, dy) = (drag.x + GRIP_OFFSET.0, drag.y + GRIP_OFFSET.1);
                grip[0].draw_at(canvas, dx, dy);
                let mark = match drag.moved {
                    None => None,
                    Some(0) => Some(&grip[1]),
                    Some(..0) => Some(&grip[2]),
                    Some(_) => Some(&grip[3]),
                };
                if let Some(mark) = mark {
                    mark.draw_at(canvas, dx, dy);
                }
            }
            (Some(_), None) => {}
            (None, _) => {
                if let Some(button) = view.hover {
                    art.lit[button.index()].draw(canvas);
                }
            }
        }
    }

    /// The button of the history's bar at `(x, y)`, if any.
    fn history_button(&self, x: i32, y: i32) -> Option<Button> {
        (self.window_art.as_ref())
            .and_then(Option::as_ref)
            .and_then(|art| art.history.as_ref())?
            .button(x, y)
    }

    /// Input while the original's history is open (`0x4066a0`): the
    /// bar's buttons, the arrows and the wheel move through the entries,
    /// a click on an entry puts it in the middle or, if it already is,
    /// plays its voice again, and the middle button drags. One step
    /// forward at the last entry closes it, as do the right button,
    /// Escape, Backspace, Space and the bar's last button.
    fn history_input(&mut self, input: &[InputEvent], frame: u64) {
        let Some(mut view) = self.history_view.take() else {
            return;
        };
        let len = self.history.len();
        let mut open = true;
        for event in input {
            // Anything else ends a drag, and then does what it does.
            if view.drag.is_some()
                && !matches!(
                    event,
                    InputEvent::MouseMove { .. }
                        | InputEvent::KeyUp(_)
                        | InputEvent::MouseUp { .. }
                )
            {
                view.drag = None;
            }
            let steps = match *event {
                InputEvent::MouseMove { x, y } => {
                    view.pointer = (x, y);
                    let hover = self.history_button(x, y);
                    if hover != view.hover {
                        view.hover = hover;
                        view.dimmed = true;
                    }
                    None
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    view.pointer = (x, y);
                    match self.history_button(x, y) {
                        Some(Button::PageBack) => Some(-(backlog::PAGE as i32)),
                        Some(Button::Back) => Some(-1),
                        Some(Button::Forward) => Some(1),
                        Some(Button::PageForward) => Some(backlog::PAGE as i32),
                        Some(Button::Close) => {
                            open = false;
                            None
                        }
                        None => {
                            match self.history_entry_at(&view, x, y) {
                                Some(i) if i != view.current => view.centre(i),
                                _ => self.replay_history_voice(view.current),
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
                    view.drag = Some(Drag {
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
                    view.drag = None;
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
                    self.replay_history_voice(view.current);
                    None
                }
                InputEvent::Wheel(n) if n > 0 => Some(-1),
                InputEvent::Wheel(n) if n < 0 => Some(1),
                InputEvent::KeyDown(Key::Up) => Some(-1),
                InputEvent::KeyDown(Key::Down) => Some(1),
                InputEvent::KeyDown(Key::PageUp) => Some(-(backlog::PAGE as i32)),
                InputEvent::KeyDown(Key::PageDown) => Some(backlog::PAGE as i32),
                InputEvent::KeyUp(Key::Control) => {
                    self.skipping = false;
                    None
                }
                _ => None,
            };
            if let Some(steps) = steps
                && !view.step(steps, len)
            {
                open = false;
            }
            if !open {
                return;
            }
        }
        // Away from the grip, the history moves on by itself.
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
        self.history_view = Some(view);
    }

    /// `sys d3`: starts the staff roll of `heroine` with music `track`.
    fn start_roll(&mut self, heroine: i32, track: i32) -> Control {
        self.window_visible = false;
        self.play_music(Some(track));
        let seen =
            self.system.flag(roll::ending_flag(heroine)) != 0 || self.system.flag(0x136) != 0;
        self.roll = Some(StaffRoll {
            heroine,
            start: self.frame,
            now: 0,
            cues: roll::timeline(),
            next: 0,
            page: None,
            can_skip: seen,
        });
        self.mode = Mode::Roll;
        Control::Yield
    }

    /// Runs the staff roll up to frame `frame`; `skip` asks to end it.
    fn tick_roll(&mut self, frame: u64, skip: bool) {
        let Some(roll) = &mut self.roll else {
            self.mode = Mode::Running;
            return;
        };
        roll.now = frame.saturating_sub(roll.start) * 1000 / u64::from(vnr_core::FPS);
        // A skip goes to the last pictures, unless they are on already.
        let last_pictures_due = roll.cues[roll.next..]
            .iter()
            .any(|c| matches!(c.1, Cue::Ending { picture: 2, .. }));
        if skip && roll.can_skip && last_pictures_due {
            roll.cues.truncate(roll.next);
            roll.cues.extend(roll::skip_tail(roll.now));
            roll.page = None;
        }
        let heroine = roll.heroine;
        let mut due = Vec::new();
        while let Some(&(at, cue)) = roll.cues.get(roll.next) {
            if at > roll.now {
                break;
            }
            due.push((at, cue));
            roll.next += 1;
        }
        for (at, cue) in due {
            self.roll_cue(heroine, at, cue);
        }
    }

    fn roll_cue(&mut self, heroine: i32, at: u64, cue: Cue) {
        let ending = |n: u8| format!("END{heroine:02}_{n:02}");
        match cue {
            Cue::Ending { picture, slow } => {
                let name = ending(picture);
                self.staged = Scene {
                    background: self.assets.picture(&name, &["crgb"]),
                    background_name: Some(name),
                    ..Scene::default()
                };
                self.present(Effect::Fade, transition::step(if slow { 4 } else { 0 }));
            }
            Cue::Memory(slot) => {
                let name = ending(1);
                let mut scene = Scene {
                    background: self.assets.picture(&name, &["crgb"]),
                    background_name: Some(name),
                    ..Scene::default()
                };
                let picture = self
                    .memories
                    .get(&heroine)
                    .and_then(|m| m.slot(slot))
                    .map(str::to_string);
                if let Some(picture) = picture
                    && let Some(sprite) = self.assets.picture(&picture, &["edg"])
                {
                    scene.characters.show(Character {
                        id: 0,
                        name: picture,
                        x: 0,
                        y: 0,
                        tint: NO_TINT,
                        sprite: Arc::new(roll::place(&sprite, (WIDTH, HEIGHT))),
                        mouth: None,
                        mouth_frame: 0,
                    });
                }
                self.staged = scene;
                self.present(Effect::Fade, transition::step(0));
            }
            Cue::Page(n) => {
                let flags = (self.system.flag(0x10d) != 0, self.system.flag(0x10e) != 0);
                let file = roll::page_file(n, flags.0, flags.1);
                let page = match self.assets.gray(&file) {
                    Some((608, _, rows)) => Some(Page {
                        rows,
                        start: at,
                        height: roll::PAGES[n].1,
                    }),
                    _ => {
                        eprintln!("staff roll page {file} not found");
                        None
                    }
                };
                if let Some(roll) = &mut self.roll {
                    roll.page = page;
                }
            }
            Cue::FadeMusic => {
                self.music = None;
                if let Some(mixer) = &self.mixer {
                    mixer.fade_out(CHANNEL_MUSIC, fade_frames(4, fade_base(self.wipe_wait)));
                }
            }
            Cue::End => {
                self.roll = None;
                self.play_music(None);
                self.system.set_flag(roll::ending_flag(heroine), 1);
                if let Err(e) = self.system.store() {
                    eprintln!("could not save the system data: {e}");
                }
                if self.mode == Mode::Roll {
                    self.mode = Mode::Running;
                }
            }
        }
    }

    /// `sys 74` / `64`: fades a channel out.
    fn fade(&mut self, channel: usize, code: i32) {
        if channel == CHANNEL_MUSIC {
            self.music = None;
        }
        if let Some(mixer) = &self.mixer {
            let frames = if self.skipping {
                0
            } else {
                fade_frames(code, fade_base(self.wipe_wait))
            };
            mixer.fade_out(channel, frames);
        }
    }

    /// `sys 35`: plays a movie and waits for it.
    fn play_movie(&mut self, name: &str) -> Control {
        if self.skipping {
            return Control::Continue;
        }
        let small = self.settings.int("MovieType") == Some(1);
        match Movie::open(&self.root, name, small) {
            Ok(mut movie) => {
                movie.set_clean(self.player.clean_movies);
                self.stop(CHANNEL_MUSIC);
                let volume = self.channel_volume(CHANNEL_MOVIE);
                movie.start(self.mixer.as_ref(), CHANNEL_MOVIE, volume, self.frame);
                self.movie = Some(movie);
                self.mode = Mode::Movie;
                Control::Yield
            }
            Err(e) => {
                eprintln!("{e}");
                Control::Continue
            }
        }
    }

    /// Ends the movie (finished or skipped).
    fn end_movie(&mut self) {
        self.movie = None;
        self.stop(CHANNEL_MOVIE);
        if self.mode == Mode::Movie {
            self.mode = Mode::Running;
        }
    }

    /// Waits until `channel` is silent.
    fn wait_channel(&mut self, channel: usize) -> Control {
        let playing = self.mixer.as_ref().is_some_and(|m| m.is_playing(channel));
        if !playing || self.skipping {
            return Control::Continue;
        }
        self.present_if_changed();
        self.mode = Mode::Channel(channel);
        Control::Yield
    }

    /// What a new background or fill clears: characters, everything on
    /// the PC screen except the chat log, and pop-ups.
    fn clear_pc_layers(&mut self) {
        self.staged.clear_layers();
        self.mail_lines.clear();
        self.popups.clear();
    }

    /// A character sprite (`sys 31`), tinted, with its mouth; `None` if
    /// the picture is missing.
    fn character(&mut self, state: CharacterState) -> Option<Character> {
        let sprite = self.assets.picture(&state.name, &["char"])?;
        let sprite = if state.tint == NO_TINT {
            sprite
        } else {
            Arc::new(character::tinted(&sprite, state.tint))
        };
        let mouth = self.assets.mouth(&state.name).map(|mouth| {
            if state.tint == NO_TINT {
                mouth
            } else {
                Arc::new(Mouth {
                    speaker: mouth.speaker,
                    frames: (mouth.frames.iter())
                        .map(|f| character::tinted(f, state.tint))
                        .collect(),
                })
            }
        });
        Some(Character {
            id: state.id,
            name: state.name,
            x: state.x,
            y: state.y,
            tint: state.tint,
            sprite,
            mouth,
            mouth_frame: 0,
        })
    }

    /// Every [`MOUTH_PERIOD`] frames, moves the mouth of the character
    /// whose voice plays (`0x4093d0`).
    fn move_mouths(&mut self) {
        if !self.frame.is_multiple_of(MOUTH_PERIOD) || self.shown.characters.is_empty() {
            return;
        }
        let peak = (self.mixer.as_ref())
            .filter(|_| !self.skipping)
            .and_then(|m| m.peak(CHANNEL_VOICE, MOUTH_WINDOW));
        let frame = character::mouth_frame(peak, &mut self.mouth_step);
        if self.shown.characters.set_mouths(self.speaker.0, frame) {
            self.shown.draw(&mut self.shown_canvas, &mut self.fonts);
        }
    }

    /// Shows the staged scene through `effect` at progress step `step`.
    fn present(&mut self, effect: Effect, step: u32) {
        self.transition = match effect {
            Effect::Cut => None,
            _ if self.skipping => None,
            effect => Some(Transition::new(
                effect,
                self.shown_canvas.clone(),
                self.frame,
                step,
                self.wipe_wait,
            )),
        };
        self.shown = self.staged.clone();
        self.shown.draw(&mut self.shown_canvas, &mut self.fonts);
    }

    /// Shows the staged scene if it differs from the one on screen:
    /// picture changes fade, PC text changes appear at once.
    fn present_if_changed(&mut self) {
        if !self.shown.same_picture(&self.staged) {
            self.present(Effect::Fade, IMPLICIT_FADE_STEP);
        } else if self.shown.pc_revision != self.staged.pc_revision {
            self.present(Effect::Cut, 1);
        }
    }

    /// Changes the PC view of the staged scene.
    fn stage_pc(&mut self, change: impl FnOnce(&mut PcView)) {
        change(&mut self.staged.pc);
        self.staged.pc_revision += 1;
    }

    /// Waits for a click on text of `chars` characters (auto mode waits
    /// as for a message that long).
    fn wait_click(&mut self, chars: usize) -> Control {
        self.message_done = None;
        self.click_chars = chars;
        self.mode = Mode::Click;
        Control::Yield
    }

    /// Adds a chat line, shows the log and waits for a click.
    fn chat_line(&mut self, vm: &Machine, args: &[Value]) -> Control {
        let Some(line) = self.line_arg(vm, args) else {
            return Control::Continue;
        };
        let voice = args.iter().find_map(|&v| voice_after(vm, &self.names, v));
        if let Some(voice) = &voice {
            let clip = self.assets.voice(voice);
            self.play(CHANNEL_VOICE, clip);
        }
        let chars = line.text.chars().count();
        self.history.push(Entry {
            speaker: None,
            text: line.text.clone(),
            voice,
            style: line.style.max(0) as usize,
        });
        self.chat_log.push(line);
        let tail = self.chat_tail();
        self.stage_pc(|pc| pc.chat = Some(tail));
        self.present_if_changed();
        if self.skipping {
            return Control::Continue;
        }
        self.wait_click(chars)
    }

    /// The end of the chat log: enough lines to fill the window.
    /// The taskbar clock's pictures ([`pc::CLOCK_DIGITS`]).
    fn clock_digits(&mut self) -> Vec<Option<Arc<Sprite>>> {
        pc::CLOCK_DIGITS
            .iter()
            .map(|name| self.assets.picture(name, &["img"]))
            .collect()
    }

    fn chat_tail(&self) -> Vec<Line> {
        let start = self.chat_log.len().saturating_sub(pc::CHAT_ROWS);
        self.chat_log[start..].to_vec()
    }

    /// `(style, text)` arguments as a [`Line`].
    fn line_arg(&mut self, vm: &Machine, args: &[Value]) -> Option<Line> {
        let style = args.first().map_or(0, |&v| vm.number(self, v));
        let text = args.get(1).and_then(|&v| vm.text(v))?;
        Some(Line {
            style,
            text: self.names.expand(&text),
        })
    }

    fn message(&mut self, vm: &mut Machine) -> Control {
        let logged = vm.take_log_values();
        // The message is known by the pool entry of its first text.
        let key = logged
            .iter()
            .find(|v| vm.text(**v).is_some())
            .and_then(|v| {
                let script = self.script_names.get(&v.script())?;
                Some((script.clone(), v.low()))
            });
        let mut text = String::new();
        let mut voice = None;
        for value in &logged {
            if let Some(t) = vm.text(*value) {
                text.push_str(&t);
            }
            // The voice files are the two pool entries after the text:
            // plain, and one saying the hero's default name.
            let entry =
                |offset: u16| vm.pool_text(value.script(), value.low().wrapping_add(offset));
            voice = self.names.pick_voice(entry(1), entry(2)).or(voice);
        }
        // Skipping plays no voice (`0x422777`); the one playing goes on.
        if let Some(voice) = voice.as_ref().filter(|_| !self.skipping) {
            let clip = self.assets.voice(voice);
            self.play(CHANNEL_VOICE, clip);
        }
        let text = self.names.expand(&text);
        if text.trim().is_empty() {
            return Control::Continue;
        }
        if let Some((script, index)) = key {
            let new = self.read.mark(&script, index);
            // Skipping stops at text not read before, unless the player
            // asked to skip everything.
            if new && self.skipping && !self.fast_start && !self.player.skip_unread {
                self.skipping = false;
            }
        }
        self.message_done = None;
        self.present_if_changed();
        self.window_visible = true;
        let speaker = self.names.expand(&self.speaker.1);
        self.history.push(Entry {
            speaker: (!speaker.is_empty()).then(|| speaker.clone()),
            text: text.clone(),
            voice,
            style: self.speaker.0,
        });
        self.mode = Mode::Message {
            text,
            speaker: (!speaker.is_empty()).then_some(speaker),
            style: self.speaker.0,
            shown: 0,
            // The original waits 100 ms before the text unless skipping
            // (`0x4227af`, `0x422807`).
            pause: if self.skipping { 0 } else { MESSAGE_PAUSE },
        };
        Control::Yield
    }

    /// Writes the system flags if they changed.
    fn store_system(&mut self) {
        if let Err(e) = self.system.store() {
            eprintln!("could not save the system data: {e}");
        }
    }

    /// Title styles the player can pick: all of them with "unlock all",
    /// otherwise `a`, the game's own, and those of the heroines whose
    /// ending was seen (style `n` is heroine `n + 3`).
    fn title_styles(&self) -> Vec<i32> {
        let own = self.system.flag(TITLE_STYLE_FLAG);
        (0..TITLE_STYLES)
            .filter(|&n| {
                n == 0
                    || n == own
                    || self.player.unlock_all
                    || self.system.flag(roll::ending_flag(n + 3)) != 0
            })
            .collect()
    }

    /// The title style: the player's pick while it is available, else
    /// the game's.
    fn title_style(&self) -> i32 {
        (self.options.title_style)
            .filter(|n| self.title_styles().contains(n))
            .unwrap_or_else(|| self.system.flag(TITLE_STYLE_FLAG))
    }

    /// The title menu as things stand.
    fn title_menu(&self) -> TitleMenu {
        let saves = (self.saves_dir.as_ref()).is_some_and(|dir| {
            Slots::new(dir.clone())
                .summaries()
                .iter()
                .any(Option::is_some)
        });
        let extras = self.system.flag(EXTRAS_FLAG) != 0 || self.player.unlock_all;
        TitleMenu::new(self.title_style(), extras, saves)
    }

    /// Stages the title screen: its background with the buttons drawn in,
    /// as `0x42c890` draws them before the transition.
    fn stage_title(&mut self, menu: &TitleMenu) {
        let name = menu.background();
        let picture = self.assets.picture(&name, &["crgb"]).map(|bg| {
            let mut canvas = Canvas::new(WIDTH, HEIGHT);
            canvas.draw(&bg, 0, 0, 255);
            for (i, &(button, _)) in menu.buttons.iter().enumerate() {
                let (x, y, ..) = menu.rect(i);
                if let Some(b) = self.assets.picture(&format!("TITL{button:02}"), &["img"]) {
                    canvas.draw(&b, x, y, 255);
                }
            }
            Arc::new(Sprite::from_rgba(WIDTH, HEIGHT, canvas.rgba().to_vec()))
        });
        self.staged = Scene {
            background: picture,
            background_name: Some(name),
            ..Scene::default()
        };
    }

    /// Moves the title style `delta` places among the available ones and
    /// keeps the pick.
    fn restyle(&mut self, delta: i32) {
        let styles = self.title_styles();
        if styles.len() < 2 || !matches!(self.mode, Mode::Title { .. }) {
            return;
        }
        let at = styles.iter().position(|&n| n == self.title_style());
        let next = (at.unwrap_or(0) as i32 + delta).rem_euclid(styles.len() as i32);
        self.options.title_style = Some(styles[next as usize]);
        if let Some(dir) = &self.saves_dir
            && let Err(e) = self.options.store(dir)
        {
            eprintln!("could not save the game options: {e}");
        }
        self.refresh_title();
    }

    /// Shows the title again as things stand now (its style, "Extra"),
    /// if it is on screen.
    fn refresh_title(&mut self) {
        if !matches!(self.mode, Mode::Title { .. }) {
            return;
        }
        let menu = self.title_menu();
        self.stage_title(&menu);
        self.present(Effect::Fade, IMPLICIT_FADE_STEP);
        if let Mode::Title { menu: shown, .. } = &mut self.mode {
            *shown = menu;
        }
    }

    fn report_unknown(&mut self, number: u8) {
        if self.unknown.insert(number) {
            eprintln!(
                "note: {} is not implemented yet",
                crate::vm::sys_label(number)
            );
        }
    }
}

/// The voice file stored as the pool entry after a text argument, if
/// that entry looks like one (`V…`, letters and digits).
fn voice_after(vm: &Machine, names: &Names, value: Value) -> Option<String> {
    vm.text(value)?;
    let entry = |offset: u16| {
        vm.pool_text(value.script(), value.low().wrapping_add(offset))
            .filter(|v| {
                v.len() >= 5
                    && v.starts_with(['V', 'v'])
                    && v.bytes().all(|b| b.is_ascii_alphanumeric())
            })
    };
    let plain = entry(1)?;
    names.pick_voice(Some(plain), entry(2))
}

fn opt_ptr(sprite: &Option<Arc<Sprite>>) -> Option<*const Sprite> {
    sprite.as_ref().map(Arc::as_ptr)
}

impl Host for Engine {
    fn sys(&mut self, vm: &mut Machine, number: u8, args: &[Value]) -> Control {
        let num = |vm: &Machine, host: &mut Self, i: usize| {
            args.get(i).map_or(0, |&v| vm.number(host, v))
        };
        let text = |i: usize| args.get(i).and_then(|&v| vm.text(v)).unwrap_or_default();
        match number {
            0x01 => return self.message(vm),
            0x03 => self.window_visible = false,
            0x05 => {
                let style = num(vm, self, 0).max(0) as usize;
                self.speaker = (style, text(1));
            }
            0x07 => {
                let (options, refs) = vm
                    .take_log_values()
                    .into_iter()
                    .filter_map(|v| Some((self.names.expand(&vm.text(v)?), (v.script(), v.low()))))
                    .unzip();
                let variable = args.iter().find_map(|&v| vm.variable_ref(v));
                self.present_if_changed();
                self.window_visible = true;
                self.mode = Mode::Choice {
                    options,
                    refs,
                    variable,
                    hover: None,
                };
                return Control::Yield;
            }
            0x10 => {
                let name = text(0);
                let stem = name.to_ascii_lowercase();
                if self.replay && (stem.starts_with("extra.") || stem.starts_with("start.")) {
                    self.stop_all();
                    self.event = Some(SessionEvent::ToMenu);
                    self.mode = Mode::Paused;
                    return Control::Yield;
                }
                match self.assets.script(&name) {
                    Ok(script) => {
                        self.script_names.insert(script.id, name);
                        vm.start(script);
                    }
                    Err(e) => {
                        self.mode = Mode::Ended(e.to_string());
                        return Control::Yield;
                    }
                }
            }
            0x12 => self.chapter = text(0),
            0x21 | 0x22 => {
                let ms = num(vm, self, 0).clamp(0, 10_000) as u64;
                if !self.skipping && ms > 0 {
                    self.mode = Mode::Wait(self.frame + (ms * 60).div_ceil(1000));
                    return Control::Yield;
                }
            }
            0x30 => {
                let name = text(0);
                self.staged.background = self.assets.picture(&name, BACKGROUND);
                if self.system.see_picture(&name)
                    && let Err(e) = self.system.store()
                {
                    eprintln!("could not save the system data: {e}");
                }
                self.staged.background_name = Some(name);
                self.staged.fill = None;
                self.clear_pc_layers();
            }
            0x31 => {
                let name = text(2);
                if !name.is_empty() {
                    let state = CharacterState {
                        id: num(vm, self, 3),
                        name,
                        x: num(vm, self, 0),
                        y: num(vm, self, 1),
                        tint: [4, 5, 6].map(|i| num(vm, self, i)),
                    };
                    match self.character(state.clone()) {
                        Some(character) => self.staged.characters.show(character),
                        None => self.staged.characters.remove(state.id),
                    }
                }
            }
            0x40 => {
                let kind = num(vm, self, 0);
                let mode = num(vm, self, 1);
                let step = transition::step(num(vm, self, 2));
                let effect = match kind {
                    0 => Effect::Cut,
                    2 => {
                        let rule = transition::pattern_file(mode).and_then(|f| self.assets.gray(f));
                        Effect::pattern(mode, rule)
                    }
                    // Its picture is not on the DVD; the engine returns
                    // without showing anything.
                    7 => return Control::Continue,
                    3 => match self.morning_pictures() {
                        Some(pictures) => Effect::morning(mode, pictures),
                        None => Effect::Fade,
                    },
                    4 => self
                        .assets
                        .gray("OVERFLOW.ALPM")
                        .and_then(|(w, h, rule)| Effect::rule(mode, rule, w, h))
                        .unwrap_or(Effect::Fade),
                    _ => Effect::Fade,
                };
                self.present(effect, step);
                // The engine returns only when the effect is over.
                if self.transition.is_some() {
                    self.mode = Mode::Transition;
                    return Control::Yield;
                }
            }
            0x45 => {
                let c = |v: i32| v.clamp(0, 255) as u8;
                self.staged.fill = Some(Color::rgb(
                    c(num(vm, self, 0)),
                    c(num(vm, self, 1)),
                    c(num(vm, self, 2)),
                ));
                self.staged.background = None;
                self.staged.background_name = None;
                self.clear_pc_layers();
            }
            // Backlog entry; the visible text of these lines is in the
            // pictures or the mail window.
            0x04 => {
                let voice = self.names.pick_voice(Some(text(2)), Some(text(3)));
                let line = self.names.expand(&text(1));
                // The number before the text (`0x422d80`).
                let style = num(vm, self, 0).max(0) as usize;
                self.history.push(Entry {
                    speaker: None,
                    text: line,
                    voice,
                    style,
                });
            }
            0x20 => {
                if !self.skipping {
                    self.present_if_changed();
                    return self.wait_click(0);
                }
            }
            // The composed scene becomes the screen at once (`0x423d20`
            // copies the work buffer to the screen's): what the PC
            // set-up drew appears without a transition.
            0x41 => self.present(Effect::Cut, 1),
            // Desktop shortcuts to other installed games; a branch label
            // for the window title.
            0x32 | 0x19 => {}
            0x15 => eprintln!("note from the script: {}", text(0)),
            0x74 => {
                let code = num(vm, self, 0);
                self.fade(CHANNEL_MUSIC, code);
            }
            0x64 => {
                let code = num(vm, self, 0);
                self.fade(CHANNEL_SOUND, code);
            }
            0xD6 => {
                let heroine = num(vm, self, 0);
                self.memories
                    .entry(heroine)
                    .or_default()
                    .record(text(1), text(2));
            }
            0xD3 => {
                let (heroine, track) = (num(vm, self, 0), num(vm, self, 1));
                return self.start_roll(heroine, track);
            }
            0x89 => {
                let (who, day) = (num(vm, self, 0), num(vm, self, 1));
                let speaks = calendar_voice(who, day).filter(|_| !self.skipping);
                if let Some(voice) = speaks {
                    self.play_sound(&voice, false);
                }
            }
            0x33 => {
                let kind = num(vm, self, 0);
                let at = (num(vm, self, 1), num(vm, self, 2));
                if let Some(&(name, w, h, ms, cut, restore)) =
                    usize::try_from(kind).ok().and_then(|k| pc::POPUPS.get(k))
                    && let Some(frames) = self.assets.animation(name, w, h)
                {
                    self.present_if_changed();
                    let popup = Popup {
                        frames,
                        at,
                        start: self.frame,
                        ticks: (u64::from(ms) * 60).div_ceil(1000).max(1),
                        restore,
                    };
                    let until = self.frame + popup.length();
                    self.popups.push(popup);
                    self.mode = Mode::Popup { until, cut };
                    return Control::Yield;
                }
            }
            0x34 => {
                let label = Label {
                    text: self.names.expand(&text(0)),
                    rect: (
                        num(vm, self, 1),
                        num(vm, self, 2),
                        num(vm, self, 3).max(0) as u32,
                        num(vm, self, 4).max(0) as u32,
                    ),
                    size: num(vm, self, 5).clamp(8, 64) as f32,
                    gap: num(vm, self, 6).clamp(0, 64) as f32,
                };
                self.stage_pc(|pc| {
                    if pc.labels.len() < pc::MAX_LABELS {
                        pc.labels.push(label);
                    }
                });
            }
            0x35 => return self.play_movie(&text(0)),
            0x50 => {
                let clock = text(0);
                let digits = self.clock_digits();
                self.stage_pc(|pc| {
                    pc.clock = Some(clock);
                    pc.digits = digits;
                });
            }
            0x63 => self.stop(CHANNEL_SOUND),
            0x65 => return self.wait_channel(CHANNEL_SOUND),
            0x83 => self.stop(CHANNEL_VOICE),
            0x85 => return self.wait_channel(CHANNEL_VOICE),
            0xA0 | 0xA2 | 0xA4 => return self.chat_line(vm, args),
            0xA1 => {
                self.chat_log.clear();
                self.stage_pc(|pc| pc.chat = None);
            }
            0xA3 => {
                let tail = self.chat_tail();
                self.stage_pc(|pc| pc.chat = Some(tail));
            }
            0xB0 | 0xB2 => {
                if let Some(line) = self.line_arg(vm, args) {
                    if number == 0xB0
                        && let Some(voice) =
                            args.iter().find_map(|&v| voice_after(vm, &self.names, v))
                    {
                        let clip = self.assets.voice(&voice);
                        self.play(CHANNEL_VOICE, clip);
                    }
                    self.mail_lines.push(line);
                }
            }
            0xB1 => {
                self.mail_lines.clear();
                self.stage_pc(|pc| pc.mail = None);
            }
            0xB3 => {
                let frame = pc::MAIL_FRAME.map(|name| self.assets.picture(name, &["img"]));
                let mail = Mail {
                    rect: (
                        num(vm, self, 0),
                        num(vm, self, 1),
                        num(vm, self, 2).max(0) as u32,
                        num(vm, self, 3).max(0) as u32,
                    ),
                    size: num(vm, self, 4).clamp(8, 64) as f32,
                    gap: num(vm, self, 5).clamp(0, 64) as f32,
                    lines: self.mail_lines.clone(),
                    frame,
                };
                self.stage_pc(|pc| pc.mail = Some(mail));
                // Scripts close the window right after; the player reads
                // it first.
                self.present_if_changed();
                if !self.skipping {
                    let chars = self.mail_lines.iter().map(|l| l.text.chars().count()).sum();
                    return self.wait_click(chars);
                }
            }
            0xC1 => {
                self.letter.clear();
                self.stage_pc(|pc| pc.letter = None);
            }
            0xC2 => self.letter.push(self.names.expand(&text(1))),
            0xC3 => {
                let index = usize::try_from(num(vm, self, 0)).ok();
                let page = index.and_then(|i| self.letter.get(i)).cloned();
                let pages = self.letter.clone();
                self.stage_pc(|pc| {
                    pc.letter = page;
                    pc.letter_pages = pages;
                    pc.letter_page = index.unwrap_or(0);
                });
            }
            0x60 => {
                let looping = num(vm, self, 1) != 0;
                self.play_sound(&text(0), looping);
            }
            0x70 => {
                let track = num(vm, self, 0);
                self.play_music(Some(track));
            }
            0x73 => self.play_music(None),
            0xE1 => {
                self.event = Some(SessionEvent::OpenLoad);
                self.mode = Mode::Paused;
                return Control::Yield;
            }
            // Skipping stops the voice instead (`0x424170`).
            0x80 if self.skipping => self.stop(CHANNEL_VOICE),
            0x80 => {
                if let Some(voice) = self.names.pick_voice(Some(text(1)), Some(text(2))) {
                    let clip = self.assets.voice(&voice);
                    self.play(CHANNEL_VOICE, clip);
                }
            }
            0x17 => {
                self.names = self.options.names.clone();
                if self.replay {
                    return Control::Continue;
                }
                self.event = Some(SessionEvent::AskOptions);
                self.asking_names = true;
                self.mode = Mode::Paused;
                return Control::Yield;
            }
            0x11 => vm.clear_variables(GAME_VARIABLES_END),
            0xD7 => {
                if self.system.unlock_scene(&text(0))
                    && let Err(e) = self.system.store()
                {
                    eprintln!("could not save the system data: {e}");
                }
            }
            // Clear the history and the PC logs (title, extras).
            0x18 | 0xD8 => {
                self.history = History::default();
                self.chat_log.clear();
                self.mail_lines.clear();
                self.letter.clear();
                self.stage_pc(|pc| pc.chat = None);
            }
            // Restore points for the original's save; ours hold the whole
            // state.
            0x13 | 0x14 => {}
            0xD5 => {
                let variable = args.iter().find_map(|&v| vm.variable_ref(v));
                if self.fast_start {
                    // "New game", on a clean screen.
                    self.fast_start = false;
                    self.skipping = false;
                    self.stop_all();
                    self.staged = Scene::default();
                    self.present(Effect::Cut, 1);
                    self.window_visible = false;
                    self.chapter.clear();
                    if let Some(var) = variable {
                        vm.set_variable(self, var, 1);
                    }
                    return Control::Continue;
                }
                if self.player.start == StartScreen::Universal {
                    self.stop_all();
                    self.event = Some(SessionEvent::ToMenu);
                    self.mode = Mode::Paused;
                    return Control::Yield;
                }
                // The number argument picks how the menu appears.
                let mut how = 0;
                for &v in args {
                    if vm.variable_ref(v).is_none() {
                        how = vm.number(self, v);
                        break;
                    }
                }
                let menu = self.title_menu();
                self.stage_title(&menu);
                let pause = if how == 0 {
                    let rule =
                        transition::pattern_file(TITLE_WIPE).and_then(|f| self.assets.gray(f));
                    self.present(Effect::pattern(TITLE_WIPE, rule), transition::step(2));
                    (TITLE_PAUSE_MS * vnr_core::FPS as u64).div_ceil(1000)
                } else {
                    self.present(Effect::Fade, transition::step(1));
                    0
                };
                let shown = self.transition.as_ref().map_or(0, Transition::length);
                self.window_visible = false;
                self.chapter.clear();
                self.mode = Mode::Title {
                    variable,
                    menu,
                    hover: None,
                    ready: self.frame + shown + pause,
                };
                return Control::Yield;
            }
            other => self.report_unknown(other),
        }
        Control::Continue
    }

    fn engine_variable(&mut self, id: u16) -> i32 {
        match usize::from(id) {
            _ if id < ENGINE_STATE_END => self.engine_vars.get(&id).copied().unwrap_or(0),
            // The style picked on the title menu also picks who says the
            // publisher's name and the calendar's default voice, as the
            // game's own style does.
            TITLE_STYLE_FLAG => self.title_style(),
            flag => self.system.flag(flag),
        }
    }

    fn set_engine_variable(&mut self, id: u16, value: i32) {
        if id < ENGINE_STATE_END {
            self.engine_vars.insert(id, value);
        } else {
            self.system.set_flag(usize::from(id), value);
            self.store_system();
        }
    }
}

/// The title menu (`0x42c890`). Its buttons are `TITL01`–`TITL03.IMG`
/// (start, load, extras; 423 × 55 at x = 189); the one under the pointer
/// shows `TITL0n<v>.IMG` instead, with stars and a line, over background
/// `TITL00<v>.CRGB`, where the variant `v` (`a`–`g`) is system flag
/// `0x106`. "Load" is there only with a save, "Extra" only once flag
/// `0x100` is set; the buttons are spread by how many there are.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TitleMenu {
    variant: char,
    /// `(button, top)`; the button (1–3) is also the answer of the menu.
    buttons: Vec<(i32, i32)>,
}

impl TitleMenu {
    fn new(variant: i32, extras: bool, saves: bool) -> Self {
        let variant = if (0..7).contains(&variant) {
            variant
        } else {
            0
        };
        let buttons = match (extras, saves) {
            (true, true) => vec![(1, 326), (2, 388), (3, 450)],
            (true, false) => vec![(1, 357), (3, 419)],
            (false, true) => vec![(1, 357), (2, 419)],
            (false, false) => vec![(1, 388)],
        };
        Self {
            variant: (b'a' + variant as u8) as char,
            buttons,
        }
    }

    fn background(&self) -> String {
        format!("TITL00{}", self.variant)
    }

    fn rect(&self, i: usize) -> (i32, i32, u32, u32) {
        (189, self.buttons[i].1, 423, 55)
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.buttons.len()).find(|&i| hit(self.rect(i), x, y))
    }
}

/// The message box for content `height` pixels tall.
fn message_box(height: f32) -> (i32, i32, u32, u32) {
    let (x, y, w, h) = BOX;
    let bottom = y + h as i32;
    let needed = ((height + 2.0 * BOX_PADDING).ceil() as i32)
        .max(h as i32)
        .min(bottom - BOX_TOP);
    (x, bottom - needed, w, needed as u32)
}

/// Option `i` of `count`, with lines `line` pixels tall.
fn choice_rect(i: usize, count: usize, line: f32) -> (i32, i32, u32, u32) {
    let (x, y, w, _) = message_box(count as f32 * line);
    (
        x + 10,
        y + BOX_PADDING as i32 + (i as f32 * line) as i32,
        w - 20,
        line as u32,
    )
}

fn hit(rect: (i32, i32, u32, u32), x: i32, y: i32) -> bool {
    x >= rect.0 && y >= rect.1 && x < rect.0 + rect.2 as i32 && y < rect.1 + rect.3 as i32
}

/// Slot of option `i` of `count` in the original's choice.
fn choice_slot(i: usize, count: usize) -> (i32, i32, u32, u32) {
    let (w, h, step) = CHOICE_SLOT;
    let top = (HEIGHT as i32 - count as i32 * step) / 2;
    ((WIDTH - w) as i32 / 2, top + i as i32 * step, w, h)
}

/// Where option `i` of `count` takes clicks.
fn choice_hit_rect(framed: bool, i: usize, count: usize, line: f32) -> (i32, i32, u32, u32) {
    if framed {
        choice_slot(i, count)
    } else {
        choice_rect(i, count, line)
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

/// A row of the original's history: where it starts, its text, and
/// whether it is a name.
type HistoryRow = (f32, String, bool);

/// `color` at half brightness, the original's second colour of a style.
fn half(color: Color) -> Color {
    Color::rgb(color.r / 2, color.g / 2, color.b / 2)
}

/// The message window button at `(x, y)`, if any.
fn window_button(x: i32, y: i32) -> Option<usize> {
    WINDOW_BUTTONS.iter().position(|&rect| hit(rect, x, y))
}

/// A picture cut to its visible part, with its place on the screen.
struct Piece {
    x: i32,
    y: i32,
    sprite: Sprite,
}

impl Piece {
    /// The visible part of a full-screen picture (`None` if it is empty).
    fn cut(picture: &Sprite) -> Option<Self> {
        let width = picture.width as usize;
        let mut bounds: Option<(usize, usize, usize, usize)> = None;
        for (i, pixel) in picture.pixels.chunks_exact(4).enumerate() {
            if pixel[3] != 0 {
                let (x, y) = (i % width, i / width);
                bounds = Some(match bounds {
                    None => (x, y, x, y),
                    Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
                });
            }
        }
        let (left, top, right, bottom) = bounds?;
        let mut pixels = Vec::with_capacity((right - left + 1) * (bottom - top + 1) * 4);
        for y in top..=bottom {
            pixels.extend_from_slice(
                &picture.pixels[(y * width + left) * 4..(y * width + right + 1) * 4],
            );
        }
        Some(Self {
            x: left as i32,
            y: top as i32,
            sprite: Sprite {
                width: (right - left + 1) as u32,
                height: (bottom - top + 1) as u32,
                pixels,
            },
        })
    }

    fn draw(&self, canvas: &mut Surface) {
        self.draw_moved(canvas, 0);
    }

    /// Draws it `dy` pixels lower.
    fn draw_moved(&self, canvas: &mut Surface, dy: i32) {
        self.draw_at(canvas, 0, dy);
    }

    /// Draws it moved by `(dx, dy)`.
    fn draw_at(&self, canvas: &mut Surface, dx: i32, dy: i32) {
        let sprite = &self.sprite;
        canvas.blend_sprite_scaled(
            sprite,
            self.x + dx,
            self.y + dy,
            sprite.width,
            sprite.height,
        );
    }

    /// Its place and size.
    fn rect(&self) -> (i32, i32, u32, u32) {
        (self.x, self.y, self.sprite.width, self.sprite.height)
    }
}

/// The original's message window (loaded at `0x4161cd`, drawn by
/// `0x40d990` and `0x41a940`): its frame, its buttons, each button lit
/// under the pointer, and the auto button lit while auto mode is on.
struct WindowArt {
    frame: Piece,
    buttons: Piece,
    hover: [Piece; 2],
    auto_on: Piece,
    /// The frame of a choice's option (`SEL`) and the part its fill
    /// covers (`SELH`, which the original tints), as the pictures place
    /// them; `None` if they are missing.
    choice: Option<(Piece, (i32, i32, u32, u32))>,
    /// The history's bar; `None` if its pictures are missing.
    history: Option<HistoryArt>,
    /// The mark of a message waiting for a click (`CURSOR01`), and the
    /// one in auto mode (`CURSOR02`), four frames each; empty if missing.
    waiting: [Vec<Piece>; 2],
}

/// The bar of the original's history (loaded at `0x4163a2`, drawn by
/// `0x4066a0`): the bar with its buttons, the buttons dark, each button
/// lit, the map of where they are, and the grip of a drag with the
/// middle button with its marks for still, back and forward.
struct HistoryArt {
    bar: Piece,
    dark: Piece,
    lit: [Piece; 5],
    /// `RIRE.MAP`: `(width, values)` of the screen, a button where a
    /// value is `0xfa`–`0xfe`.
    map: (u32, Vec<u8>),
    /// `guri`, `guri00`, `guri01`, `guri02`, if they are all there.
    grip: Option<[Piece; 4]>,
}

impl HistoryArt {
    fn load(assets: &mut Assets) -> Option<Self> {
        let mut pieces = |names: &[&str]| -> Option<Vec<Piece>> {
            names
                .iter()
                .map(|name| Piece::cut(&*assets.picture(name, &["char"])?))
                .collect()
        };
        let [bar, dark] = <[Piece; 2]>::try_from(pieces(&["RIRE", "RIREA"])?).ok()?;
        let lit = pieces(&["RIREB1", "RIREB2", "RIREB3", "RIREB4", "RIREB5"])?
            .try_into()
            .ok()?;
        let grip = pieces(&["guri", "guri00", "guri01", "guri02"]).and_then(|p| p.try_into().ok());
        let (width, _, values) = assets.gray("RIRE.MAP")?;
        Some(Self {
            bar,
            dark,
            lit,
            map: (width, values),
            grip,
        })
    }

    /// The button at `(x, y)`, if any.
    fn button(&self, x: i32, y: i32) -> Option<Button> {
        let (width, values) = &self.map;
        if x < 0 || y < 0 || x >= *width as i32 {
            return None;
        }
        let value = values.get(y as usize * *width as usize + x as usize)?;
        Button::from_map(*value)
    }
}

impl WindowArt {
    fn load(assets: &mut Assets) -> Option<Self> {
        let pieces: Option<Vec<Piece>> = ["WAKU", "BOT", "BOTA1", "BOTA2", "BOTB"]
            .iter()
            .map(|name| Piece::cut(&*assets.picture(name, &["char"])?))
            .collect();
        let [frame, buttons, hide, auto, auto_on] = <[Piece; 5]>::try_from(pieces?).ok()?;
        let mut piece = |name| Piece::cut(&*assets.picture(name, &["char"])?);
        let choice = piece("SEL").zip(piece("SELH").map(|fill| fill.rect()));
        Some(Self {
            frame,
            buttons,
            hover: [hide, auto],
            auto_on,
            choice,
            history: HistoryArt::load(assets),
            waiting: ["CURSOR01", "CURSOR02"].map(|name| {
                (assets.screen_frames(name, WAIT_FRAMES))
                    .and_then(|frames| frames.iter().map(Piece::cut).collect())
                    .unwrap_or_default()
            }),
        })
    }
}

/// The game.
pub struct Game {
    title: String,
    /// Install folder (for the original's own files).
    root: PathBuf,
    /// Script to start instead of `start.obj` (for testing).
    entry: Option<String>,
    /// Music tracks in the sound pack, once listed.
    tracks: Option<Vec<i32>>,
    vm: Machine,
    engine: Engine,
    /// Folder of the game's own data (options, system flags); `None`
    /// keeps them in memory.
    data_dir: Option<PathBuf>,
    /// Folder of the game's mods, and the mods found there.
    mods_dir: Option<PathBuf>,
    mods: Vec<ModEntry>,
    /// The text is drawn by [`Session::draw_overlay`], not into the
    /// game's screen.
    overlay: bool,
    /// The program's pointers for a history drag; `None` without them.
    pointers: Option<Pointers>,
}

impl Game {
    /// Opens the game; [`Session::start`] boots it. With `entry`, every
    /// start runs that script instead of `start.obj`.
    pub fn new(
        root: &Path,
        title: String,
        entry: Option<&str>,
        font: Option<PathBuf>,
    ) -> Result<Self, BackendError> {
        let assets = Assets::open(root)?;
        let settings = Settings::load(vnr_core::find_ci(root, "OF_ADV2.INI").as_deref());
        let wipe_wait = settings
            .int("GrpWipeWait")
            .map_or(transition::DEFAULT_WAIT_MS, |v| v.clamp(1, 1000) as u32);
        let engine = Engine {
            assets,
            settings,
            fonts: Fonts::load(font.as_deref(), FontChoice::default())?,
            mixer: None,
            frame: 0,
            mode: Mode::Running,
            staged: Scene::default(),
            shown: Scene::default(),
            shown_canvas: Canvas::new(WIDTH, HEIGHT),
            transition: None,
            wipe_wait,
            mouth_step: 0,
            saves_dir: None,
            morning: None,
            window_visible: false,
            speaker: (0, String::new()),
            chapter: String::new(),
            engine_vars: BTreeMap::new(),
            unknown: BTreeSet::new(),
            skipping: false,
            hidden: false,
            chat_log: Vec::new(),
            mail_lines: Vec::new(),
            letter: Vec::new(),
            popups: Vec::new(),
            script_names: BTreeMap::new(),
            music: None,
            looped_sound: None,
            event: None,
            fast_start: false,
            history: History::default(),
            names: Names::default(),
            system: SystemData::default(),
            player: PlayerSettings::default(),
            options: GameOptions::default(),
            heard: HeardTracks::default(),
            replay: false,
            reveal: 0.0,
            root: root.to_path_buf(),
            movie: None,
            read: ReadMessages::default(),
            auto: false,
            window_art: None,
            framed: false,
            window_hover: None,
            choice_framed: false,
            chosen: ChosenOptions::default(),
            history_view: None,
            message_done: None,
            click_chars: 0,
            asking_names: false,
            memories: BTreeMap::new(),
            roll: None,
        };
        Ok(Self {
            title,
            root: root.to_path_buf(),
            entry: entry.map(str::to_string),
            tracks: None,
            vm: Machine::new(),
            engine,
            data_dir: None,
            mods_dir: None,
            mods: Vec::new(),
            overlay: false,
            pointers: Pointers::find(root),
        })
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
        let wanted = self.engine.options.translation.clone();
        if let Err(e) = self.use_translation(wanted.as_deref()) {
            eprintln!("could not use the translation: {e}");
            if let Err(e) = self.use_translation(None) {
                eprintln!("could not go back to the original text: {e}");
            }
        }
    }

    /// Shows the texts of mod `id`, or the original ones (`None`), from
    /// the next line on.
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
        let e = &mut self.engine;
        let defaults = Arc::new(loaded.as_ref().map_or_else(NameDefaults::default, |m| {
            NameDefaults::with(&m.entry.info.names)
        }));
        e.assets
            .set_translation(loaded.map(|m| (m.entry.id, m.translation)))
            .map_err(|e| e.to_string())?;
        e.options.names.set_defaults(defaults.clone());
        e.names.set_defaults(defaults);
        for (script_id, script) in self.vm.scripts_mut() {
            if let Some(name) = e.script_names.get(&script_id) {
                e.assets.translate(name, script);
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
        let value = (self.engine.options.translation.as_ref())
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

    /// Sets the folder of the game's own data and reads it: the options
    /// and the flags kept across playthroughs (imported from the
    /// original's `SAVE/SAVEFL99.SAV` the first time).
    pub fn set_data_dir(&mut self, dir: Option<PathBuf>) {
        self.engine.saves_dir.clone_from(&dir);
        self.data_dir = dir;
        let Some(dir) = &self.data_dir else {
            return;
        };
        let original = vnr_core::resolve_ci(&self.root, "SAVE/SAVEFL99.SAV");
        match SystemData::open(dir.join("system.sav"), original.as_deref()) {
            Ok(data) => self.engine.system = data,
            Err(e) => eprintln!("could not read the system data: {e}"),
        }
        self.engine.options = GameOptions::load(dir);
        self.engine.heard = HeardTracks::open(dir.join("music.json"));
        self.engine.read = ReadMessages::open(dir.join("read.json"));
        let original = vnr_core::resolve_ci(&self.root, "SAVE/SAVESW99.SAV");
        self.engine.chosen = ChosenOptions::open(dir.join("chosen.json"), original.as_deref());
        self.load_translation();
    }

    /// Loads the scripts and starts `script` from a clean state.
    fn boot(&mut self, script: &str) -> Result<(), String> {
        let e = &mut self.engine;
        let mut vm = Machine::new();
        let library = e.assets.script(LIBRARY).map_err(|e| e.to_string())?;
        let mut names = BTreeMap::from([(library.id, LIBRARY.to_string())]);
        vm.load_library(library);
        let first = e.assets.script(script).map_err(|e| e.to_string())?;
        names.insert(first.id, script.to_string());
        vm.start(first);
        self.vm = vm;
        e.script_names = names;
        e.reset();
        Ok(())
    }

    /// The current state as a save, with the chapter and text for the
    /// slot list, if the game is waiting for the player.
    fn save_state(&self) -> Result<(SaveFile, String, String), String> {
        let e = &self.engine;
        let (mode, excerpt) = match &e.mode {
            Mode::Message {
                text,
                speaker,
                style,
                ..
            } => (
                SavedMode::Message {
                    text: text.clone(),
                    speaker: speaker.clone(),
                    style: *style,
                },
                text.clone(),
            ),
            Mode::Choice {
                options,
                refs,
                variable,
                ..
            } => (
                SavedMode::Choice {
                    options: options.clone(),
                    refs: refs.clone(),
                    variable: *variable,
                },
                options.join(" / "),
            ),
            Mode::Click => {
                let shown = &e.shown.pc;
                let text = shown
                    .mail
                    .as_ref()
                    .and_then(|m| m.lines.first())
                    .or_else(|| shown.chat.as_ref().and_then(|c| c.last()))
                    .map(|l| l.text.clone())
                    .or_else(|| shown.letter.clone())
                    .unwrap_or_default();
                (SavedMode::Click, text)
            }
            _ => return Err("the game can only be saved while it waits for you".into()),
        };
        let machine = self.vm.snapshot();
        let scripts = Machine::scripts_used(&machine)
            .into_iter()
            .map(|id| {
                e.script_names
                    .get(&id)
                    .map(|name| (id, name.clone()))
                    .ok_or_else(|| format!("script {id} has no known name"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let scene = &e.shown;
        let save = SaveFile {
            version: save::VERSION,
            scripts,
            machine,
            engine: EngineState {
                scene: SceneState {
                    fill: scene.fill.map(|c| [c.r, c.g, c.b]),
                    background: scene.background_name.clone(),
                    characters: scene.characters.0.iter().map(Character::state).collect(),
                    pc: scene.pc.clone(),
                },
                music: e.music,
                sound: e.playing_loop(),
                chapter: e.chapter.clone(),
                speaker: e.speaker.clone(),
                window_visible: e.window_visible,
                engine_variables: e.engine_vars.iter().map(|(k, v)| (*k, *v)).collect(),
                chat_log: e.chat_log.clone(),
                mail_lines: e.mail_lines.clone(),
                letter: e.letter.clone(),
                history: e.history.clone(),
                names: e.names.clone(),
                memories: e.memories.clone(),
                mode,
            },
        };
        Ok((save, e.names.expand(&e.chapter), excerpt))
    }

    /// Continues from a save.
    fn restore(&mut self, save: SaveFile) -> Result<(), String> {
        let e = &mut self.engine;
        // Build the machine first, so a broken save changes nothing.
        let mut vm = Machine::new();
        let library = e.assets.script(LIBRARY).map_err(|e| e.to_string())?;
        let mut names = BTreeMap::from([(library.id, LIBRARY.to_string())]);
        vm.load_library(library);
        for (id, name) in &save.scripts {
            let script = e.assets.script(name).map_err(|e| e.to_string())?;
            if script.id != *id {
                return Err(format!(
                    "{name} is script {}, the save expects {id}",
                    script.id
                ));
            }
            names.insert(*id, name.clone());
            vm.load_library(script);
        }
        vm.restore(&save.machine)?;
        self.vm = vm;

        let state = save.engine;
        e.script_names.extend(names);
        let mut scene = Scene {
            fill: state.scene.fill.map(|[r, g, b]| Color::rgb(r, g, b)),
            ..Scene::default()
        };
        if let Some(name) = state.scene.background {
            scene.background = e.assets.picture(&name, BACKGROUND);
            scene.background_name = Some(name);
        }
        for saved in state.scene.characters {
            if let Some(character) = e.character(saved) {
                scene.characters.show(character);
            }
        }
        scene.pc = state.scene.pc;
        if let Some(mail) = &mut scene.pc.mail {
            mail.frame = pc::MAIL_FRAME.map(|name| e.assets.picture(name, &["img"]));
        }
        if scene.pc.clock.is_some() {
            scene.pc.digits = e.clock_digits();
        }
        scene.pc_revision = e.staged.pc_revision + 1;
        e.staged = scene;
        e.present(Effect::Cut, 1);
        e.popups.clear();
        e.stop(CHANNEL_VOICE);
        e.stop(CHANNEL_SOUND);
        e.looped_sound = None;
        if let Some(name) = &state.sound {
            e.play_sound(name, true);
        }
        e.play_music(state.music);
        e.chapter = state.chapter;
        e.speaker = state.speaker;
        e.window_visible = state.window_visible;
        // Saves made before engine variables were system flags carry them
        // all; what they set is kept as progress.
        e.engine_vars.clear();
        for (id, value) in state.engine_variables {
            if id < ENGINE_STATE_END {
                e.engine_vars.insert(id, value);
            } else if value != 0 && e.system.flag(usize::from(id)) == 0 {
                e.system.set_flag(usize::from(id), value);
            }
        }
        e.store_system();
        e.chat_log = state.chat_log;
        e.mail_lines = state.mail_lines;
        e.letter = state.letter;
        e.history = state.history;
        e.history_view = None;
        e.names = state.names;
        e.names.set_defaults(e.options.names.defaults().clone());
        e.memories = state.memories;
        e.skipping = false;
        e.hidden = false;
        e.event = None;
        e.fast_start = false;
        e.mode = match state.mode {
            SavedMode::Message {
                text,
                speaker,
                style,
            } => Mode::Message {
                shown: text.chars().count(),
                text,
                speaker,
                style,
                pause: 0,
            },
            SavedMode::Choice {
                options,
                refs,
                variable,
            } => Mode::Choice {
                options,
                refs,
                variable,
                hover: None,
            },
            SavedMode::Click => Mode::Click,
        };
        Ok(())
    }

    fn input(&mut self, frame: &Frame<'_>) {
        let e = &mut self.engine;
        if e.history_view.is_some() {
            e.history_input(frame.input, frame.number);
            return;
        }
        let mut advance = false;
        let mut pointer = None;
        let mut click = None;
        // Left and right change the title style.
        let mut turn: i32 = 0;
        for event in frame.input {
            match *event {
                InputEvent::MouseMove { x, y } => pointer = Some((x, y)),
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    pointer = Some((x, y));
                    // The window's buttons (`0x41ad59`): hide it, or turn
                    // auto mode on or off (which the interface keeps).
                    match window_button(x, y).filter(|_| e.framed) {
                        Some(0) => e.hidden = true,
                        Some(_) => e.event = Some(SessionEvent::ToggleAuto),
                        None => {
                            click = Some((x, y));
                            if e.hidden {
                                e.hidden = false;
                            } else {
                                advance = true;
                            }
                        }
                    }
                }
                InputEvent::KeyDown(Key::Enter | Key::Space) => advance = true,
                InputEvent::MouseDown {
                    button: MouseButton::Middle,
                    ..
                } => e.hidden = !e.hidden,
                InputEvent::KeyDown(Key::Control) if !e.fast_start => e.skipping = true,
                InputEvent::KeyUp(Key::Control) if !e.fast_start => e.skipping = false,
                InputEvent::KeyDown(Key::Up) => move_hover(&mut e.mode, -1),
                InputEvent::KeyDown(Key::Down) => move_hover(&mut e.mode, 1),
                InputEvent::KeyDown(Key::Left) => turn -= 1,
                InputEvent::KeyDown(Key::Right) => turn += 1,
                _ => {}
            }
        }
        if !e.framed {
            e.window_hover = None;
        } else if let Some((x, y)) = pointer {
            e.window_hover = window_button(x, y);
        }
        let skip = e.skipping;
        let step = e.reveal_step();
        let voice_busy = e.player.wait_voice
            && e.mixer
                .as_ref()
                .is_some_and(|m| m.is_playing(CHANNEL_VOICE));
        let line = e.player.line_height(e.player.text_px());
        let mut answer: Option<(Option<u16>, i32)> = None;
        let mut roll = false;
        match &mut e.mode {
            Mode::Message {
                text, shown, pause, ..
            } => {
                let total = text.chars().count();
                if *pause > 0 && !(advance || skip) {
                    *pause -= 1;
                } else if *shown < total && !(advance || skip) {
                    *shown = (*shown + step).min(total);
                } else if *shown < total {
                    *shown = total;
                    if skip {
                        e.mode = Mode::Running;
                    }
                } else {
                    // Auto mode: move on after a time that grows with the
                    // text (and once the voice has ended).
                    let done = *e.message_done.get_or_insert(frame.number);
                    let auto =
                        e.auto && !voice_busy && frame.number >= done + e.player.auto_wait(total);
                    if advance || skip || auto {
                        e.mode = Mode::Running;
                    }
                }
            }
            Mode::Choice {
                options,
                refs,
                variable,
                hover,
            } => {
                let count = options.len();
                let framed = e.choice_framed;
                let at =
                    |x, y| (0..count).find(|&i| hit(choice_hit_rect(framed, i, count, line), x, y));
                if let Some((x, y)) = pointer {
                    *hover = at(x, y);
                }
                let picked = match click {
                    Some((x, y)) => at(x, y),
                    None if advance => *hover,
                    None => None,
                };
                if let Some(i) = picked {
                    if let Some(&option) = refs.get(i)
                        && let Err(err) = e.chosen.choose(option)
                    {
                        eprintln!("could not save the options picked: {err}");
                    }
                    answer = Some((*variable, i as i32 + 1));
                }
            }
            Mode::Title {
                variable,
                menu,
                hover,
                ready,
            } => {
                if frame.number < *ready {
                    // A click or Ctrl ends the opening.
                    if advance || skip {
                        e.transition = None;
                        *ready = frame.number;
                    }
                    turn = 0;
                } else {
                    if let Some((x, y)) = pointer {
                        *hover = menu.at(x, y);
                    }
                    let picked = match click {
                        Some((x, y)) => menu.at(x, y),
                        None if advance => *hover,
                        None => None,
                    };
                    match picked.map(|i| menu.buttons[i].0) {
                        // The extras belong to the interface.
                        Some(3) => e.event = Some(SessionEvent::OpenExtras),
                        Some(button) => answer = Some((*variable, button)),
                        None => {}
                    }
                    if let Some((x, y)) = click {
                        if hit(STYLE_ARROWS[0], x, y) {
                            turn = -1;
                        } else if hit(STYLE_ARROWS[1], x, y) {
                            turn = 1;
                        }
                    }
                }
            }
            Mode::Wait(until) => {
                if frame.number >= *until || advance || skip {
                    e.mode = Mode::Running;
                }
            }
            Mode::Popup { until, cut } => {
                if frame.number >= *until {
                    e.mode = Mode::Running;
                } else if *cut && advance {
                    if let Some(popup) = e.popups.last_mut() {
                        popup.start = frame.number.saturating_sub(popup.length());
                    }
                    e.mode = Mode::Running;
                }
            }
            Mode::Click => {
                let done = *e.message_done.get_or_insert(frame.number);
                let auto = e.auto
                    && !voice_busy
                    && frame.number >= done + e.player.auto_wait(e.click_chars);
                if advance || skip || auto {
                    e.mode = Mode::Running;
                }
            }
            Mode::Transition => {
                if skip {
                    e.transition = None;
                }
                if e.transition.as_ref().is_none_or(|t| t.done(frame.number)) {
                    e.mode = Mode::Running;
                }
            }
            Mode::Channel(channel) => {
                let playing = e.mixer.as_ref().is_some_and(|m| m.is_playing(*channel));
                if !playing || advance || skip {
                    e.mode = Mode::Running;
                }
            }
            Mode::Movie => {
                let playing = match e.movie.as_mut() {
                    Some(movie) => movie.advance(e.mixer.as_ref(), CHANNEL_MOVIE, frame.number),
                    None => false,
                };
                if !playing || advance || skip {
                    e.end_movie();
                }
            }
            Mode::Roll => roll = true,
            Mode::Running | Mode::Paused | Mode::Ended(_) => {}
        }
        if roll {
            self.engine.tick_roll(frame.number, advance);
        }
        if turn != 0 && answer.is_none() {
            self.engine.restyle(turn.signum());
        }
        if let Some((variable, value)) = answer {
            if let Some(var) = variable {
                self.vm.set_variable(&mut self.engine, var, value);
            }
            self.engine.window_visible = false;
            self.engine.mode = Mode::Running;
        }
    }

    fn draw_text_box(&mut self, canvas: &mut Surface) {
        let e = &mut self.engine;
        // The staff roll draws over the whole screen.
        e.framed = false;
        e.choice_framed = false;
        if e.history_view.is_some() {
            e.draw_history(canvas);
            return;
        }
        if e.roll.is_some() {
            return;
        }
        if e.hidden || !e.window_visible {
            return;
        }
        let size = e.player.text_px();
        let line = e.player.line_height(size);
        let contrast = e.player.high_contrast;
        if !contrast && e.window_art.is_none() {
            e.window_art = Some(WindowArt::load(&mut e.assets));
        }
        let window = if contrast {
            Color::BLACK
        } else {
            e.settings
                .message_window()
                .with_opacity(e.player.window_alpha())
        };
        let player = &e.player;
        let (contrast_on, outline) = (player.high_contrast, player.outline);
        let style = |color: Color, shadow: bool, bold: bool| {
            text_style(size, contrast_on, outline, color, shadow, bold)
        };
        match &e.mode {
            Mode::Message {
                text,
                speaker,
                style: n,
                shown,
                ..
            } => {
                let cs = e.settings.char_style(*n);
                let ts = style(cs.color, cs.shadow, cs.bold);
                let font = e.fonts.get(cs.family);
                let lines = |font: &mut Font, width: f32| {
                    font.wrap(text, size, width).len() + usize::from(speaker.is_some())
                };
                // The original's window while the text fits in it and
                // high contrast is off; otherwise a box that fits the
                // whole message, so it does not grow while the text
                // appears.
                let (x, y, w, h) = WINDOW_INSIDE;
                let framed_width = w as f32 - 2.0 * WINDOW_MARGIN.0;
                let art = (e.window_art.as_ref())
                    .and_then(Option::as_ref)
                    .filter(|_| !contrast)
                    .filter(|_| {
                        lines(font, framed_width) as f32 * line <= h as f32 - 2.0 * WINDOW_MARGIN.1
                    });
                e.framed = art.is_some();
                let (left, mut top, bottom, width) = if let Some(art) = art {
                    canvas.fill_rect(x, y, w, h, window);
                    art.frame.draw(canvas);
                    art.buttons.draw(canvas);
                    if e.auto {
                        art.auto_on.draw(canvas);
                    }
                    if let Some(i) = e.window_hover {
                        art.hover[i].draw(canvas);
                    }
                    // Once the message is all shown, the mark that it
                    // waits for a click, from the tenth step on.
                    let marks = &art.waiting[usize::from(e.auto)];
                    let steps = (e.message_done)
                        .filter(|_| *shown >= text.chars().count())
                        .map_or(0, |done| e.frame.saturating_sub(done) / WAIT_STEP);
                    if steps > 0 && !marks.is_empty() {
                        let n = (steps - 1) as usize;
                        let frame = if e.auto {
                            n % marks.len()
                        } else {
                            WAIT_ORDER[n % WAIT_ORDER.len()].min(marks.len() - 1)
                        };
                        marks[frame].draw(canvas);
                    }
                    (
                        x as f32 + WINDOW_MARGIN.0,
                        y as f32 + WINDOW_MARGIN.1,
                        (y + h as i32) as f32 - WINDOW_MARGIN.1,
                        framed_width,
                    )
                } else {
                    let width = BOX.2 as f32 - 40.0;
                    let (x, y, w, h) = message_box(lines(font, width) as f32 * line);
                    canvas.fill_rect(x, y, w, h, window);
                    (
                        x as f32 + 20.0,
                        y as f32 + BOX_PADDING,
                        (y + h as i32) as f32 - BOX_PADDING,
                        width,
                    )
                };
                if let Some(speaker) = speaker {
                    canvas.text(font, left, top, speaker, ts);
                    top += line;
                }
                // Wrap the whole text and show its beginning, so a word
                // does not move to the next line while it appears.
                let mut left_chars = *shown;
                'lines: for (n, paragraph) in text.split('\n').enumerate() {
                    if n > 0 {
                        left_chars = left_chars.saturating_sub(1);
                    }
                    for text_line in font.wrap(paragraph, size, width) {
                        if left_chars == 0 || top + size > bottom + 2.0 {
                            break 'lines;
                        }
                        let part: String = text_line.chars().take(left_chars).collect();
                        left_chars -= part.chars().count();
                        canvas.text(font, left, top, &part, ts);
                        top += line;
                    }
                }
            }
            Mode::Choice {
                options,
                refs,
                hover,
                ..
            } => {
                let count = options.len();
                // The original's frames while every option fits on one
                // line (`0x419f70`, `0x40cf50`).
                let cs = e.settings.char_style(1);
                let font = e.fonts.get(cs.family);
                let art = (e.window_art.as_ref())
                    .and_then(Option::as_ref)
                    .and_then(|art| art.choice.as_ref())
                    .filter(|_| !contrast)
                    .filter(|_| count as i32 * CHOICE_SLOT.2 <= HEIGHT as i32)
                    .filter(|(_, fill)| {
                        let width = fill.2 as f32 - 2.0 * CHOICE_MARGIN;
                        size <= fill.3 as f32
                            && options.iter().all(|o| font.wrap(o, size, width).len() <= 1)
                    });
                if let Some((frame, fill)) = art {
                    e.choice_framed = true;
                    for (i, option) in options.iter().enumerate() {
                        let slot = choice_slot(i, count);
                        let dy = slot.1 - CHOICE_ART_TOP;
                        let chosen = refs.get(i).is_some_and(|&r| e.chosen.contains(r));
                        let hovered = *hover == Some(i);
                        // Black under the options, the window's colour
                        // (green if picked before) under the pointer;
                        // the text at half brightness unless hovered.
                        let tint = match (hovered, chosen) {
                            (false, _) => Color::BLACK,
                            (true, false) => e.settings.message_window(),
                            (true, true) => CHOSEN_FILL,
                        };
                        canvas.fill_rect(
                            fill.0,
                            fill.1 + dy,
                            fill.2,
                            fill.3,
                            tint.with_opacity(e.player.window_alpha()),
                        );
                        frame.draw_moved(canvas, dy);
                        let color = if chosen { CHOSEN_TEXT } else { cs.color };
                        let color = if hovered { color } else { half(color) };
                        let ts = style(color, cs.shadow, cs.bold);
                        let width = font.measure(option, size);
                        canvas.text(
                            font,
                            fill.0 as f32 + (fill.2 as f32 - width) / 2.0,
                            (fill.1 + dy) as f32 + (fill.3 as f32 - size) / 2.0,
                            option,
                            ts,
                        );
                    }
                    return;
                }
                let (x, y, w, h) = message_box(count as f32 * line);
                canvas.fill_rect(x, y, w, h, window);
                let cs = e.settings.char_style(0);
                let ts = style(cs.color, true, false);
                for (i, option) in options.iter().enumerate() {
                    let rect = choice_rect(i, count, line);
                    if *hover == Some(i) {
                        canvas.fill_rect(
                            rect.0,
                            rect.1,
                            rect.2,
                            rect.3,
                            Color::rgba(255, 255, 255, 60),
                        );
                    }
                    canvas.text(
                        e.fonts.get(cs.family),
                        rect.0 as f32 + 10.0,
                        rect.1 as f32 + (line - size) / 2.0,
                        &format!("{}. {option}", i + 1),
                        ts,
                    );
                }
            }
            _ => {}
        }
    }

    /// The title menu's hovered button and VNRevival's style arrows; the
    /// other buttons are part of the background.
    fn draw_title(&mut self, canvas: &mut Canvas) {
        let e = &mut self.engine;
        let Mode::Title {
            menu, hover, ready, ..
        } = &e.mode
        else {
            return;
        };
        if e.frame < *ready || e.transition.is_some() {
            return;
        }
        let (menu, hover) = (menu.clone(), *hover);
        if let Some(i) = hover {
            let (x, y, ..) = menu.rect(i);
            let name = format!("TITL{:02}{}", menu.buttons[i].0, menu.variant);
            if let Some(picture) = e.assets.picture(&name, &["img"]) {
                canvas.draw(&picture, x, y, 255);
            }
        }
        if e.title_styles().len() > 1 {
            let style = TextStyle {
                size: 18.0,
                color: Color::WHITE,
                shadow: None,
                outline: false,
                shadow_offset: (1, 1),
                bold: false,
            };
            let font = e.fonts.get(FontFamily::Gothic);
            for ((x, y, w, h), arrow) in STYLE_ARROWS.into_iter().zip(["◀", "▶"]) {
                canvas.fill_rect(x, y, w, h, Color::rgba(0, 0, 0, 110));
                let left = x as f32 + (w as f32 - font.measure(arrow, 18.0)) / 2.0;
                font.draw_line(canvas, left, y as f32 + 4.0, arrow, style);
            }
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
        let font = self.engine.fonts.get(FontFamily::Gothic);
        let mut top = 250.0;
        for line in font.wrap(&reason, 18.0, 760.0) {
            canvas.text(font, 20.0, top, &line, style);
            top += 24.0;
        }
    }
}

fn move_hover(mode: &mut Mode, delta: i32) {
    let (hover, count) = match mode {
        Mode::Choice { hover, options, .. } => (hover, options.len()),
        Mode::Title { hover, menu, .. } => (hover, menu.buttons.len()),
        _ => return,
    };
    if count == 0 {
        return;
    }
    let next = match *hover {
        None => 0,
        Some(i) => (i as i32 + delta).rem_euclid(count as i32) as usize,
    };
    *hover = Some(next);
}

impl Session for Game {
    fn title(&self) -> String {
        self.title.clone()
    }

    /// `sys 12`'s chapter, which the original shows only in its window
    /// title (`0x42b400`, `"%s - [%s]"`).
    fn caption(&self) -> Option<String> {
        let e = &self.engine;
        (!e.chapter.is_empty()).then(|| e.names.expand(&e.chapter))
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
                self.boot("start")?;
                self.engine.fast_start = true;
                self.engine.skipping = true;
                Ok(())
            }
            Start::OriginalTitle => self.boot("start"),
            Start::Scene(id) => {
                let known = system::SCENES.iter().any(|s| s.eq_ignore_ascii_case(&id));
                if !known {
                    return Err(format!("{id} is not a scene of the replay list"));
                }
                self.boot(&id)?;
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
            // `BgmWithVoiceVol50p` (on unless the INI turns it off).
            let ducking = self.engine.settings.int("BgmWithVoiceVol50p") != Some(0);
            frame.mixer.set_ducking(ducking.then_some(Ducking {
                channel: CHANNEL_VOICE,
                hold: DUCK_HOLD_FRAMES,
            }));
            // A save loaded before the first frame had no mixer yet.
            if let Some(track) = self.engine.music {
                self.engine.play_music(Some(track));
            }
            if let Some(name) = self.engine.looped_sound.clone() {
                self.engine.play_sound(&name, true);
            }
        }
        self.input(frame);
        if self.engine.mode == Mode::Running {
            match self.vm.run(&mut self.engine, STEP_BUDGET) {
                Status::Running | Status::Yielded => {}
                Status::Halted => self.engine.mode = Mode::Ended("― END ―".into()),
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
        if let Some(movie) = &self.engine.movie {
            movie.draw(frame.canvas);
            return event;
        }

        match &self.engine.transition {
            Some(t) if !t.done(frame.number) => {
                t.draw(&self.engine.shown_canvas, frame.canvas, frame.number);
            }
            _ => {
                self.engine.transition = None;
                frame.canvas.blend_from(&self.engine.shown_canvas, 255);
            }
        }
        for popup in &self.engine.popups {
            popup.draw(frame.canvas, frame.number);
        }
        if let Some(roll) = &self.engine.roll
            && let Some(page) = &roll.page
        {
            page.draw(frame.canvas, roll.now);
        }
        self.draw_title(frame.canvas);
        if !self.overlay {
            let mut text = Surface::unscaled(frame.canvas);
            self.draw_text_box(&mut text);
            self.draw_end(&mut text);
        }
        event
    }

    fn can_save(&self) -> bool {
        self.engine.history_view.is_none()
            && matches!(
                self.engine.mode,
                Mode::Message { .. } | Mode::Choice { .. } | Mode::Click
            )
    }

    fn save(&self) -> Result<SaveData, String> {
        let (save, chapter, excerpt) = self.save_state()?;
        Ok(SaveData {
            payload: serde_json::to_value(save).map_err(|e| e.to_string())?,
            chapter,
            excerpt,
        })
    }

    fn load(&mut self, data: &SaveData) -> Result<(), String> {
        let save: SaveFile = serde_json::from_value(data.payload.clone())
            .map_err(|e| format!("this save cannot be read: {e}"))?;
        if save.version != save::VERSION {
            return Err(format!(
                "save format {} is not supported (expected {})",
                save.version,
                save::VERSION
            ));
        }
        self.restore(save)
    }

    fn dismissed(&mut self) {
        let e = &mut self.engine;
        if e.asking_names {
            e.asking_names = false;
            e.names = e.options.names.clone();
        }
        if e.mode == Mode::Paused {
            e.mode = Mode::Running;
        }
    }

    fn options(&mut self, language: Language) -> Vec<GameOption> {
        // Mods installed while the game runs show up too.
        if let Some(dir) = &self.mods_dir {
            self.mods = mods::list(dir);
        }
        let mut fields = self.engine.options.fields(language);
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
        }
        if let Some(dir) = &self.data_dir
            && let Err(e) = self.engine.options.store(dir)
        {
            eprintln!("could not save the game options: {e}");
        }
        Ok(())
    }

    fn history(&self) -> Vec<HistoryEntry> {
        self.engine
            .history
            .entries()
            .map(|e| HistoryEntry {
                speaker: e.speaker.clone(),
                text: e.text.clone(),
                voice: e.voice.clone(),
            })
            .collect()
    }

    fn play_voice(&mut self, voice: &str) {
        let clip = self.engine.assets.voice(voice);
        self.engine.play(CHANNEL_VOICE, clip);
    }

    /// The original's history, unless high contrast is on or its
    /// pictures are missing.
    fn open_history(&mut self) -> bool {
        if !self.can_save() || self.engine.history.is_empty() {
            return false;
        }
        let e = &mut self.engine;
        if e.player.high_contrast {
            return false;
        }
        if e.window_art.is_none() {
            e.window_art = Some(WindowArt::load(&mut e.assets));
        }
        let art = (e.window_art.as_ref())
            .and_then(Option::as_ref)
            .is_some_and(|art| art.history.is_some());
        if art {
            e.history_view = Some(View::new(e.history.len()));
        }
        art
    }

    fn at_title(&self) -> bool {
        matches!(self.engine.mode, Mode::Title { .. })
    }

    fn own_screen(&self) -> bool {
        self.engine.history_view.is_some()
    }

    /// While the history is dragged away from the grip, the program's
    /// pointer for that way (`0x406b59`); the usual arrow otherwise.
    fn pointer(&self) -> Option<Arc<Pointer>> {
        let moved = self.engine.history_view.as_ref()?.drag?.moved?;
        self.pointers.as_ref()?.for_steps(moved)
    }

    fn apply(&mut self, settings: &PlayerSettings) {
        let unlocked = self.engine.player.unlock_all;
        self.engine.player = settings.clone();
        // "Extra" and the styles follow "unlock all" at once.
        if settings.unlock_all != unlocked {
            self.engine.refresh_title();
        }
        self.engine.apply_volumes();
        if let Some(movie) = &mut self.engine.movie {
            movie.set_clean(settings.clean_movies);
        }
        let fonts = &self.engine.fonts;
        if fonts.choice.is_some_and(|c| c != settings.game_font) {
            match Fonts::load(None, settings.game_font) {
                Ok(fonts) => self.engine.fonts = fonts,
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
        // The title screen's background.
        self.engine.assets.picture("TITL00a", &["crgb"])
    }

    fn set_overlay(&mut self, on: bool) {
        self.overlay = on;
    }

    fn draw_overlay(&mut self, surface: &mut Surface) {
        // As in update: nothing over a movie or the unseen start-up.
        if !self.overlay || self.engine.fast_start || self.engine.movie.is_some() {
            return;
        }
        self.draw_text_box(surface);
        self.draw_end(surface);
    }

    fn freeze(&mut self, frozen: bool) {
        if let Some(mixer) = &self.engine.mixer {
            mixer.set_paused(CHANNEL_MOVIE, frozen);
        }
    }

    fn gallery(&mut self) -> Vec<GalleryEntry> {
        let system = &self.engine.system;
        system::GALLERY
            .iter()
            .enumerate()
            .map(|(i, variants)| GalleryEntry {
                variants: (0..variants.len())
                    .map(|k| {
                        system.variant_seen(i, k + 1)
                            || (k == 0 && system.picture_seen(i) && variants.len() == 1)
                    })
                    .collect(),
            })
            .collect()
    }

    fn gallery_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let variants = system::GALLERY.get(index)?;
        let assets = &mut self.engine.assets;
        variants
            .iter()
            .find_map(|name| assets.picture(name, &["cgm"]))
            .or_else(|| assets.picture(variants.first()?, BACKGROUND))
    }

    fn gallery_picture(&mut self, index: usize, variant: usize) -> Option<Arc<Sprite>> {
        let name = system::GALLERY.get(index)?.get(variant)?;
        self.engine.assets.picture(name, BACKGROUND)
    }

    fn tracks(&mut self) -> Vec<Track> {
        let tracks = self
            .tracks
            .get_or_insert_with(|| self.engine.assets.music_tracks());
        tracks
            .iter()
            .enumerate()
            .map(|(i, &n)| Track {
                title: format!("Track {:02}", i + 1),
                heard: self.engine.heard.heard(n),
            })
            .collect()
    }

    fn track(&mut self, index: usize) -> Option<Arc<Clip>> {
        let n = *self.tracks.as_ref()?.get(index)?;
        self.engine.assets.sound(&format!("mm{n:03}"))
    }

    fn scenes(&mut self) -> Vec<ReplayScene> {
        let mut counts = std::collections::HashMap::new();
        system::SCENES
            .iter()
            .zip(system::SCENE_INFO)
            .enumerate()
            .map(|(i, (script, (group, _)))| {
                let n = counts.entry(group).or_insert(0);
                *n += 1;
                ReplayScene {
                    id: script.to_string(),
                    title: format!("{n:02}"),
                    group: system::group_name(group).to_string(),
                    unlocked: self.engine.system.scene_unlocked(i),
                }
            })
            .collect()
    }

    fn scene_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        let (_, name) = system::SCENE_INFO.get(index)?;
        let assets = &mut self.engine.assets;
        assets
            .picture(name, &["cgm"])
            .or_else(|| assets.picture(name, BACKGROUND))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_wraps_around() {
        let menu = TitleMenu::new(0, true, true);
        let mut mode = Mode::Title {
            variable: None,
            menu: menu.clone(),
            hover: None,
            ready: 0,
        };
        move_hover(&mut mode, -1);
        move_hover(&mut mode, -1);
        assert_eq!(
            mode,
            Mode::Title {
                variable: None,
                menu,
                hover: Some(2),
                ready: 0,
            }
        );
    }

    #[test]
    fn title_menu_follows_the_engine() {
        let first = TitleMenu::new(0, false, false);
        assert_eq!(first.buttons, [(1, 388)]);
        assert_eq!(first.background(), "TITL00a");
        let later = TitleMenu::new(3, true, false);
        assert_eq!(later.buttons, [(1, 357), (3, 419)]);
        assert_eq!(later.background(), "TITL00d");
        assert_eq!(later.at(200, 420), Some(1));
        assert_eq!(later.at(100, 420), None);
        assert_eq!(TitleMenu::new(9, true, true).variant, 'a');
    }

    /// Opens the game in `ADV2_GAME_DIR`; `None` without it or without
    /// a Japanese font.
    fn open(entry: Option<&str>) -> Option<Game> {
        let dir = std::env::var_os("ADV2_GAME_DIR")?;
        match Game::new(Path::new(&dir), "Pure Mail".into(), entry, None) {
            Ok(game) => Some(game),
            Err(e) if e.to_string().contains("no Japanese font") => None,
            Err(e) => panic!("{e}"),
        }
    }

    /// Settings that show the game's own title.
    fn original_title() -> PlayerSettings {
        PlayerSettings {
            start: StartScreen::Original,
            ..PlayerSettings::default()
        }
    }

    fn click_at(x: i32, y: i32) -> InputEvent {
        InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        }
    }

    /// One frame. The names a new game asks for are taken as they are,
    /// as the interface does when the player closes its screen.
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

    /// A click on the first option of the choice on screen, or where it
    /// would be (clicks also advance messages).
    fn first_option(game: &Game) -> [InputEvent; 1] {
        let e = &game.engine;
        let (x, y, ..) = match &e.mode {
            Mode::Choice { options, .. } if e.choice_framed => choice_slot(0, options.len()),
            _ => choice_rect(0, 1, 30.0),
        };
        [click_at(x + 5, y + 5)]
    }

    fn shoot(canvas: &Canvas, name: &str) {
        if let Some(out) = std::env::var_os("VNR_SHOT_DIR") {
            canvas
                .save_png(&Path::new(&out).join(format!("{name}.png")))
                .unwrap();
        }
    }

    /// Plays the prologue clicking through (first option of every
    /// choice) until `done` holds, for at most `limit` frames. Saves the
    /// screen to `$VNR_SHOT_DIR/<name>.png` when that is set.
    fn play_prologue_until(name: &str, limit: u64, done: impl Fn(&Engine) -> bool) -> Option<Game> {
        let mut game = open(Some("PRO1"))?;
        game.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        for number in 0..limit {
            let click = first_option(&game);
            let input: &[InputEvent] = if number % 20 == 19 { &click } else { &[] };
            step(&mut game, &mixer, &mut canvas, number, input);
            assert!(
                !matches!(game.engine.mode, Mode::Ended(_)),
                "{:?}",
                game.engine.mode
            );
            if done(&game.engine) {
                shoot(&canvas, name);
                return Some(game);
            }
        }
        panic!("{name}: not reached in {limit} frames");
    }

    /// The staff roll shows a recorded memory and scrolls its pages; an
    /// ending already seen can be skipped, and the roll marks it seen
    /// (needs `ADV2_GAME_DIR`).
    #[test]
    fn staff_roll_shows_memories_and_pages() {
        let Some(mut game) = open(Some("PRO1")) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        game.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        step(&mut game, &mixer, &mut canvas, 0, &[]);
        for _ in 0..roll::MEMORIES {
            game.engine
                .memories
                .entry(3)
                .or_default()
                .record("hiro01".into(), "V30070122".into());
        }
        let start = game.engine.frame;
        assert_eq!(game.engine.start_roll(3, 23), Control::Yield);
        assert_eq!(game.engine.mode, Mode::Roll);
        assert!(mixer.is_playing(CHANNEL_MUSIC));

        // Halfway through the first page; the memory is in the last slot.
        let cues = roll::timeline();
        let page0 = cues.iter().find(|c| c.1 == Cue::Page(0)).unwrap().0;
        let at = page0 + 300 * 13;
        let mut number = start;
        while game.engine.roll.as_ref().is_none_or(|r| r.now < at) {
            number += 1;
            step(&mut game, &mixer, &mut canvas, number, &[]);
        }
        shoot(&canvas, "staff-roll");
        let roll = game.engine.roll.as_ref().unwrap();
        assert!(roll.page.as_ref().is_some_and(|p| p.scrolling(roll.now)));
        // The window has dark text on the light background.
        let dark = (70..530)
            .flat_map(|y| (556..756).map(move |x| (x, y)))
            .filter(|&(x, y)| canvas.pixel(x, y).r < 100)
            .count();
        assert!(dark > 200, "only {dark} dark pixels in the roll window");
        // The memory's picture is at the left, over the background.
        let names: Vec<&str> = (game.engine.shown.characters.0.iter())
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, ["hiro01"]);

        // Not seen before: no skipping.
        number += 1;
        step(
            &mut game,
            &mixer,
            &mut canvas,
            number,
            &[click_at(400, 300)],
        );
        assert_eq!(game.engine.mode, Mode::Roll);
        // Seen: a click goes to the last pictures, then it ends.
        game.engine.roll.as_mut().unwrap().can_skip = true;
        number += 1;
        step(
            &mut game,
            &mixer,
            &mut canvas,
            number,
            &[click_at(400, 300)],
        );
        let limit = number + (2 * roll::SLOW_FADE_MS * 60 / 1000) + 10;
        while game.engine.mode == Mode::Roll {
            number += 1;
            assert!(number < limit, "the roll did not end");
            step(&mut game, &mixer, &mut canvas, number, &[]);
        }
        assert!(game.engine.roll.is_none());
        assert_eq!(game.engine.system.flag(roll::ending_flag(3)), 1);
        assert_eq!(game.engine.music, None);
    }

    #[test]
    fn fades_and_calendar_voices() {
        let base = fade_base(15);
        assert_eq!(fade_frames(0, base), 256 * 43);
        assert_eq!(fade_frames(4, base), 256 * 172);
        assert_eq!(fade_frames(3, base), 256 * 10);
        assert_eq!(fade_frames(7, base), 256 * 7);
        // Any other GrpWipeWait leaves the base at 0: codes 0-4 cut.
        assert_eq!(fade_frames(0, fade_base(20)), 0);
        assert_eq!(fade_frames(7, fade_base(20)), 256 * 7);
        assert_eq!(calendar_voice(3, 613).as_deref(), Some("V35130001"));
        assert_eq!(calendar_voice(12, 722).as_deref(), Some("V95190040"));
        assert_eq!(calendar_voice(10, 701).as_deref(), Some("V35330019"));
        assert_eq!(calendar_voice(3, 631), None);
        assert_eq!(calendar_voice(13, 701), None);
        // Every speaker has a file for every day, in SOUND.DAT.
        if let Some(dir) = std::env::var_os("ADV2_GAME_DIR") {
            let mut assets = Assets::open(Path::new(&dir)).unwrap();
            let days = (613..=630).chain(701..=722);
            for who in 3..=12 {
                for day in days.clone() {
                    let name = calendar_voice(who, day).unwrap();
                    assert!(assets.sound(&name).is_some(), "{name}");
                }
            }
        }
    }

    /// `sys 60` with its loop flag: the effect repeats until another
    /// one replaces it (a save keeps it while it plays). The game
    /// lowers its music under voices (needs `ADV2_GAME_DIR`).
    #[test]
    fn looped_sound_effects_repeat_and_voices_lower_the_music() {
        let Some(mut game) = open(None) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        step(&mut game, &mixer, &mut canvas, 0, &[]);
        let e = &mut game.engine;
        // `pmail.obj` asks for SE08 (its sound 8) with the loop flag.
        let clip = e.assets.sound("SE08").unwrap();
        assert!(!clip.is_looping());
        let mut out = vec![0i16; (clip.frames() + 1000) * 2];
        e.play_sound("SE08", true);
        mixer.mix(&mut out);
        assert!(mixer.is_playing(CHANNEL_SOUND));
        assert_eq!(e.playing_loop().as_deref(), Some("SE08"));
        e.play_sound("SE08", false);
        mixer.mix(&mut out);
        assert!(!mixer.is_playing(CHANNEL_SOUND));
        assert_eq!(e.playing_loop(), None);

        // The music halves while a voice plays.
        let music = Clip::mono(&[10_000; 64]).looping_from(0);
        mixer.play(CHANNEL_MUSIC, Arc::new(music), vnr_core::FULL_VOLUME);
        mixer.play(
            CHANNEL_VOICE,
            Arc::new(Clip::mono(&[0; 4000])),
            vnr_core::FULL_VOLUME,
        );
        let mut out = vec![0i16; 2000];
        mixer.mix(&mut out);
        assert_eq!(out[out.len() - 2], 5_000);
    }

    /// Larger text, an outline and high contrast: the box grows to fit
    /// a long message (needs `ADV2_GAME_DIR`).
    #[test]
    fn text_settings_reshape_the_message_box() {
        let long_message = |e: &Engine| match &e.mode {
            Mode::Message { text, shown, .. } => {
                *shown >= text.chars().count() && text.chars().count() >= 60
            }
            _ => false,
        };
        let Some(mut game) = play_prologue_until("text-default", 40_000, long_message) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let settings = PlayerSettings {
            text_size: vnr_core::settings::MAX_STEP,
            line_spacing: vnr_core::settings::MAX_STEP,
            outline: Outline::Outline,
            high_contrast: true,
            ..PlayerSettings::default()
        };
        game.apply(&settings);
        step(&mut game, &mixer, &mut canvas, 1, &[]);
        shoot(&canvas, "text-large");
        let Mode::Message { text, speaker, .. } = game.engine.mode.clone() else {
            panic!("{:?}", game.engine.mode);
        };
        let size = settings.text_px();
        let line = settings.line_height(size);
        let lines = game
            .engine
            .fonts
            .get(FontFamily::Gothic)
            .wrap(&text, size, 720.0)
            .len()
            + usize::from(speaker.is_some());
        let (_, y, _, h) = message_box(lines as f32 * line);
        assert!(y < BOX.1, "{lines} lines of {line} px fit the original box");
        assert!(h as f32 >= lines as f32 * line);
        // High contrast: an opaque black box.
        assert_eq!(canvas.pixel(25, y as u32 + 2), Color::BLACK);

        // As an overlay, the screen comes without the box, and the
        // overlay drawn over it pixel for pixel gives the same picture.
        game.set_overlay(true);
        let mut screen = Canvas::new(WIDTH, HEIGHT);
        step(&mut game, &mixer, &mut screen, 1, &[]);
        assert_ne!(screen.pixel(25, y as u32 + 2), Color::BLACK);
        let mut text = Surface::unscaled(&mut screen);
        game.draw_overlay(&mut text);
        let touched = text.touched_real().expect("no overlay");
        assert!(
            touched.y <= y && touched.bottom() >= y + h as i32,
            "{touched:?}"
        );
        for row in y as u32..(y as u32 + h).min(HEIGHT) {
            for x in 0..WIDTH {
                assert_eq!(screen.pixel(x, row), canvas.pixel(x, row), "({x}, {row})");
            }
        }
        // At twice the size, the box is where it was, twice as large.
        let mut large = Canvas::new(WIDTH * 2, HEIGHT * 2);
        large.clear(Color::WHITE);
        let mut whole = Surface::unscaled(&mut large);
        let mut text = whole.region(
            vnr_core::ui::Rect::new(0, 0, WIDTH * 2, HEIGHT * 2),
            (WIDTH, HEIGHT),
        );
        game.draw_overlay(&mut text);
        assert_eq!(large.pixel(50, 2 * y as u32 + 4), Color::BLACK);
        assert_eq!(large.pixel(50, 2 * y as u32 - 4), Color::WHITE);
        game.set_overlay(false);

        // The original fonts can still be picked.
        game.apply(&PlayerSettings {
            game_font: FontChoice::Original,
            ..PlayerSettings::default()
        });
        assert_eq!(game.engine.fonts.choice, Some(FontChoice::Original));
        step(&mut game, &mixer, &mut canvas, 2, &[]);
        shoot(&canvas, "text-original");
    }

    fn showing_message(e: &Engine) -> bool {
        matches!(&e.mode, Mode::Message { text, shown, .. } if *shown >= text.chars().count())
    }

    /// Auto mode moves on by itself, and waits for the voice when asked
    /// (needs `ADV2_GAME_DIR`).
    #[test]
    fn auto_mode_advances_messages() {
        let Some(mut game) = play_prologue_until("auto", 40_000, showing_message) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        // The mixer the game took on its first frame.
        let mixer = game.engine.mixer.clone().unwrap();
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let entries = game.history().len();
        game.apply(&PlayerSettings {
            wait_voice: false,
            ..PlayerSettings::default()
        });
        game.set_auto(true);
        // The slowest wait for a long message is well under 10 seconds.
        let mut number = 100_000;
        while game.history().len() == entries && number < 100_600 {
            step(&mut game, &mixer, &mut canvas, number, &[]);
            number += 1;
        }
        assert!(game.history().len() > entries, "auto mode did not move on");

        // Waiting for the voice: nothing happens while it plays.
        game.apply(&PlayerSettings::default());
        let mut waited = 0;
        while !showing_message(&game.engine) && waited < 2_000 {
            step(&mut game, &mixer, &mut canvas, number, &[]);
            number += 1;
            waited += 1;
        }
        let entries = game.history().len();
        mixer.play(CHANNEL_VOICE, Arc::new(Clip::mono(&[0; 4])), 256);
        for _ in 0..1_000 {
            step(&mut game, &mixer, &mut canvas, number, &[]);
            number += 1;
        }
        assert_eq!(game.history().len(), entries, "auto mode did not wait");
        mixer.stop(CHANNEL_VOICE);
        for _ in 0..600 {
            step(&mut game, &mixer, &mut canvas, number, &[]);
            number += 1;
        }
        assert!(
            game.history().len() > entries,
            "{:?} voice {}",
            game.engine.mode,
            mixer.is_playing(CHANNEL_VOICE)
        );
    }

    /// Holding Ctrl stops at text not read before, and skips text read in
    /// an earlier playthrough (needs `ADV2_GAME_DIR`).
    #[test]
    fn skipping_stops_at_unread_text() {
        let dir = data_dir("read");
        let play = |ctrl_from: u64, frames: u64, skip_unread: bool| -> Option<(Game, usize)> {
            let mut game = open(Some("PRO1"))?;
            game.set_data_dir(Some(dir.clone()));
            game.apply(&PlayerSettings {
                skip_unread,
                ..PlayerSettings::default()
            });
            game.start(Start::NewGame).unwrap();
            let mixer = Mixer::new(CHANNELS);
            let mut canvas = Canvas::new(WIDTH, HEIGHT);
            let ctrl = [InputEvent::KeyDown(Key::Control)];
            for number in 0..frames {
                let click = first_option(&game);
                let input: &[InputEvent] = if number == ctrl_from {
                    &ctrl
                } else if number < ctrl_from && number % 20 == 19 {
                    &click
                } else {
                    &[]
                };
                step(&mut game, &mixer, &mut canvas, number, input);
            }
            let read = game.history().len();
            Some((game, read))
        };
        // First playthrough: read some messages by clicking.
        let Some((first, read)) = play(u64::MAX, 3_000, false) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        assert!(read >= 5, "only {read} messages read");
        let texts: Vec<String> = first.history().into_iter().map(|e| e.text).collect();
        drop(first);
        assert!(dir.join("read.json").is_file());

        // Second: Ctrl from the start passes what was read and stops at
        // the first new message (chat and backlog lines between do not
        // stop it).
        let (game, reached) = play(1, 3_000, false).unwrap();
        assert!(!game.engine.skipping, "still skipping");
        assert!(matches!(game.engine.mode, Mode::Message { .. }));
        let history = game.history();
        assert!(reached > read, "stopped before the new text");
        let again: Vec<&String> = history[..read].iter().map(|e| &e.text).collect();
        assert!(again.iter().copied().eq(texts.iter()), "a different way");
        assert!(
            !texts.contains(&history[reached - 1].text),
            "stopped at a message read before"
        );
        drop(game);

        // Skipping unread text too: it does not stop there.
        let (game, reached) = play(1, 3_000, true).unwrap();
        assert!(reached > read + 1, "stopped at unread text");
        drop(game);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn chatting(e: &Engine) -> bool {
        e.mode == Mode::Click && e.shown.pc.chat.as_ref().is_some_and(|c| c.len() >= 10)
    }

    /// Saves in the middle of the first chat, loads the save into a fresh
    /// copy and keeps playing; the title's "Load" asks the interface for
    /// the load screen (needs `ADV2_GAME_DIR`).
    #[test]
    fn saves_and_loads() {
        let Some(mut game) = play_prologue_until("save", 40_000, chatting) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        assert!(game.can_save());
        let data = game.save().unwrap();
        assert!(!data.excerpt.is_empty());
        let machine = game.vm.snapshot();
        let chat = game.engine.chat_log.clone();

        let mut fresh = open(None).unwrap();
        fresh.load(&data).unwrap();
        assert_eq!(fresh.vm.snapshot(), machine);
        assert_eq!(fresh.engine.chat_log, chat);
        assert_eq!(fresh.engine.mode, Mode::Click);
        assert_eq!(
            fresh.engine.shown.background_name,
            game.engine.shown.background_name
        );

        // Both copies play on identically.
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        for number in 0..600 {
            let input: &[InputEvent] = if number % 20 == 5 {
                &[InputEvent::KeyDown(Key::Enter)]
            } else {
                &[]
            };
            step(&mut game, &mixer, &mut canvas, number, input);
            step(&mut fresh, &mixer, &mut canvas, number, input);
        }
        assert_eq!(fresh.vm.snapshot(), game.vm.snapshot());
        assert!(fresh.engine.chat_log.len() > chat.len());

        // From the original title, which offers "Load" once there is a
        // save: it asks for the load screen.
        let dir = data_dir("load");
        Slots::new(dir.clone()).write(0, &data).unwrap();
        let mut booted = open(None).unwrap();
        booted.set_data_dir(Some(dir.clone()));
        booted.apply(&original_title());
        booted.start(Start::OriginalTitle).unwrap();
        let asked = (0..1500).any(|number| {
            let load = match &booted.engine.mode {
                Mode::Title { menu, .. } => menu.buttons.iter().position(|b| b.0 == 2),
                _ => None,
            };
            let input: Vec<InputEvent> = match (load, &booted.engine.mode) {
                (Some(i), Mode::Title { menu, .. }) if number % 20 == 19 => {
                    let (x, y, ..) = menu.rect(i);
                    vec![click_at(x + 5, y + 5)]
                }
                _ if number % 20 == 19 => vec![click_at(0, 0)],
                _ => vec![],
            };
            step(&mut booted, &mixer, &mut canvas, number, &input) == SessionEvent::OpenLoad
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert!(asked, "the title never asked for the load screen");
        booted.load(&data).unwrap();
        assert_eq!(booted.vm.snapshot(), machine);
    }

    /// Writes a mod that translates every text of the game as
    /// `ES<index>` and a long Spanish sentence (keeping the placeholders)
    /// into `<dir>/es`.
    fn write_spanish_mod(dir: &Path) {
        use overflow_adv2::text::{self, Library};
        let game = std::env::var_os("ADV2_GAME_DIR").unwrap();
        let pack = vnr_core::resolve_ci(Path::new(&game), "PACK/SCRIPT.DAT").unwrap();
        let mut pack = overflow_adv2::Pack::open(pack).unwrap();
        let mut scripts = Vec::new();
        for entry in pack.entries().to_vec() {
            let data = pack.read(&entry).unwrap();
            scripts.push((
                entry.name.clone(),
                overflow_adv2::script::Script::parse(&data).unwrap(),
            ));
        }
        let library = Library::from_scripts(scripts.iter().map(|(_, s)| s));
        let root = dir.join("es");
        std::fs::create_dir_all(root.join("text")).unwrap();
        std::fs::write(
            root.join("mod.json"),
            r#"{"name": "Español", "version": "0.1", "names": {"surname": "Ogata", "given": "Kei"}}"#,
        )
        .unwrap();
        for (name, script) in &scripts {
            let mut catalog = text::export(name, script, &library, "es");
            for m in &mut catalog.messages {
                let index = m
                    .context
                    .as_deref()
                    .and_then(|c| c.rsplit(':').next())
                    .unwrap();
                let kept = text::placeholders(&m.id).join(" ");
                let long = "¿Qué pasó, señor Núñez? Él dijo que sí, más o menos, aunque nadie le creyó del todo.";
                m.string = format!("ES{index} {long} {kept}").trim_end().to_string();
            }
            let file = format!("{}.po", text::script_key(name));
            std::fs::write(root.join("text").join(file), catalog.write()).unwrap();
        }
    }

    /// A translation mod replaces the text, the speaker and the hero's
    /// default names, keeps the voices, and can be turned off in the
    /// middle of a game (needs `ADV2_GAME_DIR`).
    #[test]
    fn plays_a_translation() {
        let Some(mut game) = open(Some("PRO1")) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        let mods = data_dir("mods");
        write_spanish_mod(&mods);
        let data = data_dir("mods-data");
        game.set_data_dir(Some(data.clone()));
        game.set_mods_dir(Some(mods.clone()));
        let field = game.options(Language::Spanish).pop().unwrap();
        assert_eq!(field.id, TRANSLATION_OPTION);
        assert_eq!(field.value, "");
        assert_eq!(field.choices.len(), 2);
        assert_eq!(field.choices[1], ("es".into(), "Español 0.1".into()));
        assert!(game.set_option(TRANSLATION_OPTION, "nope").is_err());
        game.set_option(TRANSLATION_OPTION, "es").unwrap();
        assert_eq!(game.engine.options.names.given, "Kei");
        // The choice is kept.
        assert_eq!(GameOptions::load(&data).translation.as_deref(), Some("es"));

        game.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let japanese = |t: &str| t.chars().any(|c| ('\u{3040}'..='\u{9fff}').contains(&c));
        let mut spoken = None;
        let mut number = 0;
        let mut play_until =
            |game: &mut Game, canvas: &mut Canvas, done: &dyn Fn(&Engine) -> bool| {
                for _ in 0..40_000 {
                    number += 1;
                    let click = first_option(game);
                    let input: &[InputEvent] = if number % 20 == 19 { &click } else { &[] };
                    step(game, &mixer, canvas, number, input);
                    if done(&game.engine) {
                        return;
                    }
                }
                panic!("not reached");
            };
        let spoken_message = |e: &Engine| match &e.mode {
            Mode::Message {
                text,
                speaker: Some(_),
                shown,
                ..
            } => *shown >= text.chars().count(),
            _ => false,
        };
        play_until(&mut game, &mut canvas, &spoken_message);
        shoot(&canvas, "translated");
        if let Mode::Message { text, speaker, .. } = &game.engine.mode {
            assert!(text.starts_with("ES") && !japanese(text), "{text}");
            let speaker = speaker.as_deref().unwrap();
            assert!(!japanese(speaker), "{speaker}");
            spoken = Some(text.clone());
        }
        assert!(game.history().iter().any(|e| e.voice.is_some()));

        // Back to the original from the next message on.
        game.set_option(TRANSLATION_OPTION, "").unwrap();
        assert_eq!(game.engine.options.names.given, "圭");
        let other_message = |e: &Engine| match &e.mode {
            Mode::Message { text, shown, .. } => {
                *shown >= text.chars().count() && Some(text) != spoken.as_ref()
            }
            _ => false,
        };
        play_until(&mut game, &mut canvas, &other_message);
        if let Mode::Message { text, .. } = &game.engine.mode {
            assert!(japanese(text), "{text}");
        }
        let _ = std::fs::remove_dir_all(&mods);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The history has the chat lines and named messages (needs
    /// `ADV2_GAME_DIR`).
    #[test]
    fn keeps_a_history() {
        let Some(game) = play_prologue_until("history-before", 40_000, chatting) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        let history = game.history();
        assert!(history.iter().any(|e| e.speaker.is_some()));
        assert!(history.iter().any(|e| e.text.starts_with("ＥＶＥ：")));
    }

    /// A scratch data folder for a test.
    /// A fresh data folder for `tag`, as a new player's: clear system
    /// flags, not the ones the original game left in the install's
    /// `SAVE` folder (which a new folder would otherwise import).
    fn data_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vnr-adv2-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("system.sav"), vec![0u8; crate::system::FLAGS * 4]).unwrap();
        dir
    }

    /// Engine variables above `0xE` are the system flags, kept across
    /// playthroughs; the lower ones are not (needs `ADV2_GAME_DIR`).
    #[test]
    fn engine_variables_are_system_flags() {
        let Some(mut game) = open(None) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        let dir = data_dir("flags");
        game.set_data_dir(Some(dir.clone()));
        let vm = &mut game.vm;
        vm.set_variable(&mut game.engine, 0x5100, 1);
        vm.set_variable(&mut game.engine, 0x5003, 9);
        assert_eq!(game.engine.system.flag(0x100), 1);
        assert_eq!(game.engine.system.flag(0x003), 0);
        assert_eq!(game.vm.variable(&mut game.engine, 0x5003), 9);

        // A new start (and another session) still has the flag.
        game.boot("start").unwrap();
        assert_eq!(game.vm.variable(&mut game.engine, 0x5100), 1);
        assert_eq!(game.vm.variable(&mut game.engine, 0x5003), 0);
        let mut again = open(None).unwrap();
        again.set_data_dir(Some(dir.clone()));
        assert_eq!(again.engine.system.flag(0x100), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Extra" shows once the game opened the extras or with "unlock
    /// all"; the styles offered follow the endings seen (needs
    /// `ADV2_GAME_DIR`).
    #[test]
    fn title_menu_extras_and_styles() {
        let Some(mut game) = open(None) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        let e = &mut game.engine;
        let extras = |e: &Engine| e.title_menu().buttons.iter().any(|b| b.0 == 3);
        assert!(!extras(e));
        assert_eq!(e.title_styles(), [0]);
        e.system.set_flag(EXTRAS_FLAG, 1);
        assert!(extras(e));
        e.system.set_flag(EXTRAS_FLAG, 0);

        // Saki's ending (heroine 5) opens style c; the game's own style
        // is always there.
        e.system.set_flag(roll::ending_flag(5), 1);
        e.system.set_flag(TITLE_STYLE_FLAG, 4);
        assert_eq!(e.title_styles(), [0, 2, 4]);
        assert_eq!(e.title_menu().variant, 'e');
        e.options.title_style = Some(2);
        assert_eq!(e.title_style(), 2);
        assert_eq!(e.engine_variable(TITLE_STYLE_FLAG as u16), 2);
        assert_eq!(e.title_menu().variant, 'c');
        // A pick no longer available falls back to the game's.
        e.options.title_style = Some(6);
        assert_eq!(e.title_style(), 4);

        e.player.unlock_all = true;
        assert!(extras(e));
        assert_eq!(e.title_styles(), (0..7).collect::<Vec<_>>());
        assert_eq!(e.title_style(), 6);
    }

    /// The title appears through the original's wipe and pause, taking
    /// no choice meanwhile (a click only ends the opening); left and
    /// right change its style (needs `ADV2_GAME_DIR`).
    #[test]
    fn title_appears_like_the_original() {
        let Some(mut game) = open(None) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        let dir = data_dir("title");
        game.set_data_dir(Some(dir.clone()));
        game.apply(&PlayerSettings {
            unlock_all: true,
            ..original_title()
        });
        game.start(Start::OriginalTitle).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let mut number = 0;
        // Click through the notices and the logo until the title.
        while !matches!(game.engine.mode, Mode::Title { .. }) {
            assert!(number < 3000, "no title");
            let input: &[InputEvent] = if number % 20 == 19 {
                &[click_at(0, 0)]
            } else {
                &[]
            };
            step(&mut game, &mixer, &mut canvas, number, input);
            number += 1;
        }
        let transition = game.engine.transition.as_ref().expect("no wipe");
        assert!(matches!(
            transition.effect(),
            Effect::Pattern { soft: 32, .. }
        ));
        let opened = transition.start_frame() + transition.length();
        let Mode::Title { ready, menu, .. } = &game.engine.mode else {
            unreachable!()
        };
        assert_eq!(*ready, opened + 30);
        assert_eq!(menu.buttons.len(), 2, "start and extra");
        let start = menu.rect(0);
        // Halfway through, a click on "Start" only ends the opening.
        let press = [click_at(start.0 + 5, start.1 + 5)];
        let halfway = (number + opened) / 2;
        while number < halfway {
            step(&mut game, &mixer, &mut canvas, number, &[]);
            number += 1;
        }
        assert!(game.engine.transition.is_some());
        step(&mut game, &mixer, &mut canvas, number, &press);
        number += 1;
        assert!(game.engine.transition.is_none());
        assert!(matches!(game.engine.mode, Mode::Title { ready, .. } if ready < number));

        // Right moves to the next style and keeps it.
        let right = [InputEvent::KeyDown(Key::Right)];
        step(&mut game, &mixer, &mut canvas, number, &right);
        number += 1;
        let Mode::Title { menu, .. } = &game.engine.mode else {
            panic!("{:?}", game.engine.mode)
        };
        assert_eq!(menu.variant, 'b');
        assert_eq!(GameOptions::load(&dir).title_style, Some(1));
        shoot(&game.engine.shown_canvas, "title-style-b");

        // "Unlock all" turned off shows the title as the progress stands:
        // no "Extra", the game's own style; on again, both come back.
        let title = |game: &Game| match &game.engine.mode {
            Mode::Title { menu, .. } => (menu.buttons.len(), menu.variant),
            other => panic!("{other:?}"),
        };
        game.apply(&original_title());
        assert_eq!(title(&game), (1, 'a'));
        game.apply(&PlayerSettings {
            unlock_all: true,
            ..original_title()
        });
        assert_eq!(title(&game), (2, 'b'));
        assert_eq!(GameOptions::load(&dir).title_style, Some(1));
        while game.engine.transition.is_some() {
            step(&mut game, &mixer, &mut canvas, number, &[]);
            number += 1;
        }

        // Now "Start" answers.
        step(&mut game, &mixer, &mut canvas, number, &press);
        assert!(!matches!(game.engine.mode, Mode::Title { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "New game" from VNRevival's menu runs the start-up unseen and
    /// answers the title at once (needs `ADV2_GAME_DIR`).
    #[test]
    fn new_game_skips_the_title() {
        let Some(mut game) = open(None) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        game.apply(&PlayerSettings::default());
        game.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let mut asked = 0;
        for number in 0..4000 {
            let input: &[InputEvent] = if number % 20 == 19 && !game.engine.fast_start {
                &[click_at(0, 0)]
            } else {
                &[]
            };
            // Asking for the names (`sys 17`) is the only event.
            match step(&mut game, &mixer, &mut canvas, number, input) {
                SessionEvent::AskOptions => asked += 1,
                event => assert_eq!(event, SessionEvent::Continue),
            }
            assert!(!matches!(
                game.engine.mode,
                Mode::Title { .. } | Mode::Ended(_)
            ));
            if game.engine.fast_start {
                assert_eq!(canvas.pixel(400, 300), Color::BLACK);
            }
            if game.engine.chapter == "プロローグ"
                && matches!(game.engine.mode, Mode::Message { .. })
            {
                shoot(&canvas, "new-game");
                assert_eq!(asked, 1, "the names are asked once");
                return;
            }
        }
        panic!("the prologue never started");
    }

    /// The dream script reaches a morning wipe, which blocks the script
    /// and ends on the new picture (needs `ADV2_GAME_DIR`; screenshots of
    /// its middle go to `$VNR_SHOT_DIR`).
    #[test]
    fn plays_a_morning_wipe() {
        plays_a_wipe("PM_DREAM", "morning", |e| {
            matches!(e, Effect::Morning { .. })
        });
    }

    /// A scene reaches a patterned wipe, which blocks the script and
    /// ends on the new picture (needs `ADV2_GAME_DIR`; screenshots of its
    /// middle go to `$VNR_SHOT_DIR`).
    #[test]
    fn plays_a_pattern_wipe() {
        plays_a_wipe("pm618k2", "pattern", |e| {
            matches!(e, Effect::Pattern { .. })
        });
    }

    /// Every patterned wipe rule on the DVD is 200 × 150 (needs
    /// `ADV2_GAME_DIR`).
    #[test]
    fn pattern_rules_decode() {
        let Some(dir) = std::env::var_os("ADV2_GAME_DIR") else {
            eprintln!("ADV2_GAME_DIR not set, skipping");
            return;
        };
        let mut assets = Assets::open(Path::new(&dir)).unwrap();
        let mut missing = Vec::new();
        for name in transition::PATTERNS {
            match assets.gray(name) {
                Some((w, h, rule)) => {
                    assert_eq!((w, h, rule.len()), (200, 150, 30_000), "{name}");
                }
                None => missing.push(name),
            }
        }
        // The engine knows one rule the DVD does not ship.
        assert_eq!(missing, ["AP00200.ALPF"]);
    }

    /// Plays `script` clicking through until a transition that `wanted`
    /// accepts runs, and checks that it blocks the script and ends on the
    /// new picture.
    fn plays_a_wipe(script: &str, name: &str, wanted: impl Fn(&Effect) -> bool) {
        let Some(mut game) = open(Some(script)) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        game.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let click = [click_at(0, 0)];
        // Sound plays, and the script waits for some to end (the
        // calendar voice).
        let mut audio = vec![0i16; 2 * 44_100 / vnr_core::FPS as usize];
        let mut seen = None;
        for number in 0..30_000 {
            let waiting = matches!(game.engine.mode, Mode::Message { .. } | Mode::Click);
            let input: &[InputEvent] = if waiting && number % 10 == 9 {
                &click
            } else {
                &[]
            };
            step(&mut game, &mixer, &mut canvas, number, input);
            mixer.mix(&mut audio);
            let wipe = game
                .engine
                .transition
                .as_ref()
                .filter(|t| wanted(t.effect()));
            if let Some(t) = wipe {
                assert_eq!(game.engine.mode, Mode::Transition);
                let start = t.start_frame();
                let length = t.length();
                if seen.is_none() {
                    seen = Some((start, length, game.engine.shown_canvas.clone()));
                }
                let at = number - start;
                if [length / 4, length / 2, length * 3 / 4].contains(&at) {
                    shoot(&canvas, &format!("{name}-{at}"));
                }
            } else if let Some((start, length, target)) = &seen {
                assert!(number >= start + length, "ended early at {number}");
                // The picture is the scene the wipe led to (text may be
                // drawn on top at the edges; a transition the script starts
                // right after shows it on its first frame).
                for (x, y) in [(400, 150), (100, 300), (700, 350)] {
                    assert_eq!(canvas.pixel(x, y), target.pixel(x, y));
                }
                return;
            }
        }
        panic!("no {name} wipe reached");
    }

    /// Characters stand at their side of the screen and move their mouth
    /// while their voice plays (needs `ADV2_GAME_DIR`).
    #[test]
    fn characters_stand_and_speak() {
        let Some(mut game) = open(Some("pm617k2")) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        game.start(Start::NewGame).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let mut audio = vec![0i16; 2 * 44_100 / vnr_core::FPS as usize];
        let click = [click_at(0, 0)];
        let (mut side, mut spoke) = (false, false);
        for number in 0..60_000 {
            let waiting = matches!(game.engine.mode, Mode::Message { .. } | Mode::Click);
            let voice = mixer.is_playing(CHANNEL_VOICE);
            let input: &[InputEvent] = if waiting && !voice && number % 10 == 9 {
                &click
            } else {
                &[]
            };
            step(&mut game, &mixer, &mut canvas, number, input);
            mixer.mix(&mut audio);
            let cast = &game.engine.shown.characters.0;
            let still = game.engine.transition.is_none();
            if !side
                && still
                && let Some(c) = cast.iter().find(|c| c.x != 0)
            {
                side = true;
                assert!(c.x == 200 || c.x == -200, "{} at {}", c.name, c.x);
                shoot(&canvas, "character-side");
            }
            if !spoke && let Some(c) = cast.iter().find(|c| c.mouth_frame > 0) {
                spoke = true;
                let mouth = c.mouth.as_ref().unwrap();
                assert_eq!(mouth.speaker, game.engine.speaker.0, "{}", c.name);
                assert!(voice);
                shoot(&canvas, "character-mouth");
            }
            if side && spoke {
                return;
            }
        }
        panic!("side character: {side}, moving mouth: {spoke}");
    }

    /// Every `sys 33` pop-up decodes at its size (needs `ADV2_GAME_DIR`).
    #[test]
    fn popups_decode() {
        let Some(dir) = std::env::var_os("ADV2_GAME_DIR") else {
            eprintln!("ADV2_GAME_DIR not set, skipping");
            return;
        };
        let mut assets = Assets::open(Path::new(&dir)).unwrap();
        for (name, w, h, ..) in pc::POPUPS {
            let frames = assets.animation(name, w, h).expect(name);
            assert!(
                frames.iter().all(|f| (f.width, f.height) == (w, h)),
                "{name}"
            );
            // A frame with no visible pixel is a blank pop-up.
            let shown = frames
                .iter()
                .any(|f| f.pixels.chunks_exact(4).any(|p| p[3] > 0));
            assert!(shown, "{name} shows nothing");
        }
    }

    /// The prologue opens the chat, then a mail from EVE (needs
    /// `ADV2_GAME_DIR`).
    #[test]
    fn prologue_uses_the_pc() {
        let settled = |e: &Engine| chatting(e) && e.transition.is_none();
        let Some(game) = play_prologue_until("chat", 40_000, settled) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        assert!(
            game.engine
                .chat_log
                .iter()
                .any(|l| l.text.contains("ＥＶＥ"))
        );

        let reading = |e: &Engine| {
            e.mode == Mode::Click && e.shown.pc.mail.is_some() && e.transition.is_none()
        };
        let game = play_prologue_until("mail", 80_000, reading).unwrap();
        let mail = game.engine.shown.pc.mail.as_ref().unwrap();
        assert_eq!(mail.lines[0].text, "ごめんなさい");
        assert!(mail.lines.len() > 5);
    }

    /// Boots Pure Mail to its own title, picks "new game" and reads a few
    /// messages (needs `ADV2_GAME_DIR`).
    #[test]
    fn plays_the_opening() {
        let Some(mut game) = open(None) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        game.apply(&original_title());
        game.start(Start::OriginalTitle).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        // Clicking on "Start" also skips the notices shown before the
        // title; afterwards, click elsewhere to read messages.
        // Without saves "Start" covers y = 388..443 or, with "Extra",
        // 357..412.
        let start = [click_at(200, 400)];
        let click = [click_at(0, 0)];
        for number in 0..2600 {
            let input: &[InputEvent] = match number {
                _ if number % 20 != 0 => &[],
                20..1200 => &start,
                1210.. => &click,
                _ => &[],
            };
            step(&mut game, &mixer, &mut canvas, number, input);
        }
        assert!(
            !matches!(game.engine.mode, Mode::Ended(_)),
            "{:?}",
            game.engine.mode
        );
        assert_eq!(game.engine.chapter, "プロローグ");
        assert_eq!(game.caption().as_deref(), Some("プロローグ"));
        let lit = canvas.rgba().chunks_exact(4).filter(|p| p[0] > 128).count();
        assert!(lit > 500, "only {lit} bright pixels");
    }

    /// A message that fits is shown in the original's window, whose
    /// buttons hide it and toggle auto mode, with the mark that it waits
    /// for a click once all shown; high contrast (or text too large for
    /// it) uses VNRevival's box (needs `ADV2_GAME_DIR`).
    #[test]
    fn messages_use_the_original_window_while_they_fit() {
        let Some(mut game) = play_prologue_until("window", 3000, |e| {
            e.framed
                && matches!(&e.mode, Mode::Message { text, shown, .. } if *shown >= text.chars().count())
        }) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        // The marks of a message waiting for a click, at the window's
        // bottom right corner.
        let art = game.engine.window_art.as_ref().unwrap().as_ref().unwrap();
        for marks in &art.waiting {
            assert_eq!(marks.len(), WAIT_FRAMES);
            for mark in marks {
                let (x, y, w, h) = mark.rect();
                assert!(
                    x >= 700 && y >= 540 && w <= 40 && h <= 40,
                    "{:?}",
                    mark.rect()
                );
            }
        }
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let corner = |canvas: &Canvas| {
            let mut pixels = Vec::new();
            for y in 560..588 {
                for x in 722..750 {
                    pixels.push(canvas.pixel(x, y));
                }
            }
            pixels
        };
        // Not at once, then after a few steps.
        game.engine.message_done = Some(10_001);
        step(&mut game, &mixer, &mut canvas, 10_001, &[]);
        let before = corner(&canvas);
        step(&mut game, &mixer, &mut canvas, 10_001 + 2 * WAIT_STEP, &[]);
        shoot(&canvas, "window_wait");
        assert_ne!(corner(&canvas), before, "no mark");

        let mut number = 10_100;
        let mut frame = |game: &mut Game, input: &[InputEvent]| {
            number += 1;
            step(game, &mixer, &mut canvas, number, input)
        };
        let (x, y, ..) = WINDOW_BUTTONS[1];
        assert_eq!(
            frame(&mut game, &[click_at(x + 8, y + 8)]),
            SessionEvent::ToggleAuto
        );
        assert!(matches!(game.engine.mode, Mode::Message { .. }));
        let (x, y, ..) = WINDOW_BUTTONS[0];
        frame(&mut game, &[click_at(x + 8, y + 8)]);
        assert!(game.engine.hidden);
        frame(&mut game, &[click_at(0, 0)]);
        assert!(!game.engine.hidden && game.engine.framed);

        game.engine.player.high_contrast = true;
        frame(&mut game, &[]);
        assert!(!game.engine.framed);
        // The buttons' place then belongs to the box.
        assert_eq!(
            frame(&mut game, &[click_at(x + 8, y + 8)]),
            SessionEvent::Continue
        );
    }

    /// Choices use the original's frames: slots centred on the screen,
    /// the hovered one in the window's colour; the option picked is
    /// recorded, and drawn in its own colour from then on. High contrast
    /// uses VNRevival's box (needs `ADV2_GAME_DIR`).
    #[test]
    fn choices_use_the_original_frames() {
        let Some(mut game) = play_prologue_until("choice", 30_000, |e| {
            matches!(e.mode, Mode::Choice { .. }) && e.choice_framed
        }) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        let Mode::Choice { options, refs, .. } = &game.engine.mode else {
            unreachable!()
        };
        let (count, first) = (options.len(), refs[0]);
        assert_eq!(refs.len(), count);
        assert!(!game.engine.chosen.contains(first));
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let mut number = 10_000;
        let mut frame = |game: &mut Game, canvas: &mut Canvas, input: &[InputEvent]| {
            number += 1;
            step(game, &mixer, canvas, number, input)
        };
        let (x, y, w, h) = choice_slot(0, count);
        let (cx, cy) = (x + w as i32 / 2, y + h as i32 / 2);
        frame(
            &mut game,
            &mut canvas,
            &[InputEvent::MouseMove { x: cx, y: cy }],
        );
        assert!(matches!(
            game.engine.mode,
            Mode::Choice { hover: Some(0), .. }
        ));
        shoot(&canvas, "choice_hover");
        // The window's colour under the hovered option, black (over
        // the scene) under the others.
        let window = game.engine.settings.message_window();
        let fill = canvas.pixel((x + 30) as u32, cy as u32);
        assert!(fill.b > fill.r, "{fill:?} for {window:?}");

        game.engine.player.high_contrast = true;
        frame(&mut game, &mut canvas, &[]);
        assert!(!game.engine.choice_framed);
        game.engine.player.high_contrast = false;
        frame(&mut game, &mut canvas, &[]);
        assert!(game.engine.choice_framed);

        frame(&mut game, &mut canvas, &[click_at(cx, cy)]);
        assert!(!matches!(game.engine.mode, Mode::Choice { .. }));
        assert!(game.engine.chosen.contains(first));
    }

    /// The history opens in the original's screen: its bar's buttons,
    /// the wheel, the arrows, a click on an entry and a drag with the
    /// middle button move through it, one step past the last entry
    /// closes it, and the game waits meanwhile (needs `ADV2_GAME_DIR`).
    #[test]
    fn history_uses_the_original_bar() {
        let Some(mut game) = play_prologue_until("history-before", 30_000, |e| {
            matches!(e.mode, Mode::Message { .. }) && e.history.len() >= 8
        }) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        let mode = game.engine.mode.clone();
        let len = game.engine.history.len();
        assert!(game.open_history());
        assert!(game.own_screen());
        assert!(!game.can_save(), "no saving over the history");
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let mut number = 40_000;
        let mut frame = |game: &mut Game, canvas: &mut Canvas, input: &[InputEvent]| {
            number += 1;
            step(game, &mixer, canvas, number, input)
        };
        let view = |game: &Game| game.engine.history_view.clone().expect("history open");
        frame(&mut game, &mut canvas, &[]);
        shoot(&canvas, "history");
        assert_eq!(view(&game).current, len - 1);
        // The middle of each button, from the bar's map.
        let centre = |game: &Game, button: Button| {
            let art = game.engine.window_art.as_ref().unwrap().as_ref().unwrap();
            let (width, values) = &art.history.as_ref().unwrap().map;
            let width = *width as usize;
            let points: Vec<(usize, usize)> = (values.iter().enumerate())
                .filter(|&(_, &v)| Button::from_map(v) == Some(button))
                .map(|(i, _)| (i % width, i / width))
                .collect();
            assert!(!points.is_empty(), "{button:?} not on the map");
            let n = points.len();
            let x = points.iter().map(|p| p.0).sum::<usize>() / n;
            let y = points.iter().map(|p| p.1).sum::<usize>() / n;
            (x as i32, y as i32)
        };
        for button in Button::ALL {
            let (x, y) = centre(&game, button);
            assert!(x > 700, "{button:?} at {x}");
            assert_eq!(game.engine.history_button(x, y), Some(button));
        }

        let (x, y) = centre(&game, Button::Back);
        frame(&mut game, &mut canvas, &[InputEvent::MouseMove { x, y }]);
        assert_eq!(view(&game).hover, Some(Button::Back));
        assert!(view(&game).dimmed);
        shoot(&canvas, "history_hover");
        frame(&mut game, &mut canvas, &[click_at(x, y)]);
        assert_eq!(view(&game).current, len - 2);
        frame(&mut game, &mut canvas, &[InputEvent::Wheel(1)]);
        assert_eq!(view(&game).current, len - 3);
        frame(&mut game, &mut canvas, &[InputEvent::KeyDown(Key::Down)]);
        assert_eq!(view(&game).current, len - 2);
        let (x, y) = centre(&game, Button::PageBack);
        frame(&mut game, &mut canvas, &[click_at(x, y)]);
        assert_eq!(view(&game).current, len - 2 - backlog::PAGE);

        // A click on another entry puts it in the middle.
        let current = view(&game).current;
        let placed = game.engine.history_placed(&view(&game));
        let &(other, top, _) = placed.iter().find(|p| p.0 != current).unwrap();
        frame(&mut game, &mut canvas, &[click_at(200, top + 4)]);
        assert_eq!(view(&game).current, other);

        // Dragged down with the middle button, it moves forward.
        let before = view(&game).current;
        frame(
            &mut game,
            &mut canvas,
            &[
                InputEvent::MouseDown {
                    button: MouseButton::Middle,
                    x: 400,
                    y: 300,
                },
                InputEvent::MouseMove { x: 400, y: 350 },
            ],
        );
        let drag = view(&game).drag.expect("dragging");
        assert_eq!(drag.moved, Some(1));
        let pointer = game.pointer().expect("a pointer of the game's");
        let pointers = game.pointers.as_ref().unwrap();
        assert!(Arc::ptr_eq(&pointer, &pointers.forward));
        assert_eq!(view(&game).current, before + 1);
        shoot(&canvas, "history_drag");
        frame(
            &mut game,
            &mut canvas,
            &[InputEvent::MouseUp {
                button: MouseButton::Middle,
                x: 400,
                y: 350,
            }],
        );
        assert!(view(&game).drag.is_none());

        // Forward past the last entry closes it; the game has waited.
        for _ in 0..len {
            frame(&mut game, &mut canvas, &[InputEvent::KeyDown(Key::Down)]);
            if !game.own_screen() {
                break;
            }
        }
        assert!(!game.own_screen());
        assert_eq!(game.engine.mode, mode);
        assert!(game.can_save());

        assert!(game.open_history());
        frame(&mut game, &mut canvas, &[InputEvent::KeyDown(Key::Escape)]);
        assert!(!game.own_screen());
        // With high contrast, the interface's history.
        game.engine.player.high_contrast = true;
        assert!(!game.open_history());
    }

    /// The extras: every scene and gallery entry has a thumbnail, the
    /// music decodes, and a replayed scene ends by asking for the menu
    /// (needs `ADV2_GAME_DIR`).
    #[test]
    fn extras_and_scene_replay() {
        let Some(mut game) = open(None) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        assert_eq!(game.gallery().len(), system::GALLERY.len());
        for i in 0..system::GALLERY.len() {
            assert!(game.gallery_thumbnail(i).is_some(), "gallery {i}");
            assert!(game.gallery_picture(i, 0).is_some(), "gallery {i}");
        }
        let scenes = game.scenes();
        assert_eq!(scenes.len(), 32);
        for (i, scene) in scenes.iter().enumerate() {
            let thumb = game.scene_thumbnail(i).expect(&scene.id);
            assert_eq!((thumb.width, thumb.height), (160, 120));
        }
        let tracks = game.tracks();
        assert!(tracks.len() > 10, "{} tracks", tracks.len());
        assert!(game.track(0).is_some_and(|c| c.is_looping()));

        game.start(Start::Scene("hiro00".into())).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let skip = [InputEvent::KeyDown(Key::Control)];
        for number in 0..20_000 {
            let pick = first_option(&game);
            let input: &[InputEvent] = match number {
                0 => &skip,
                _ if number % 10 == 0 => &pick,
                _ => &[],
            };
            let event = step(&mut game, &mixer, &mut canvas, number, input);
            assert!(
                !matches!(game.engine.mode, Mode::Ended(_)),
                "{:?}",
                game.engine.mode
            );
            if event == SessionEvent::ToMenu {
                return;
            }
        }
        panic!("the scene never ended");
    }

    #[test]
    fn plays_the_opening_movie() {
        let Some(mut game) = open(None) else {
            eprintln!("ADV2_GAME_DIR not set or no font, skipping");
            return;
        };
        // The first scene of the replay list is the opening movie.
        game.start(Start::Scene("etc00".into())).unwrap();
        let mixer = Mixer::new(CHANNELS);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        // One frame of sound per frame, as the audio device would take.
        let mut sound = vec![0i16; 2 * 44_100 / vnr_core::FPS as usize];
        let mut number = 0;
        let mut run = |game: &mut Game, canvas: &mut Canvas, frames: u64, input: &[InputEvent]| {
            let mut event = SessionEvent::Continue;
            for _ in 0..frames {
                event = step(game, &mixer, canvas, number, input);
                mixer.mix(&mut sound);
                number += 1;
                if event != SessionEvent::Continue {
                    break;
                }
            }
            event
        };
        run(&mut game, &mut canvas, 1, &[]);
        assert_eq!(game.engine.mode, Mode::Movie);
        assert!(mixer.is_playing(CHANNEL_MOVIE));

        // 40 seconds in: a picture over the whole screen.
        run(&mut game, &mut canvas, 40 * 60, &[]);
        assert_eq!(game.engine.mode, Mode::Movie);
        shoot(&canvas, "movie-40s");
        let lit = (0..HEIGHT)
            .step_by(20)
            .flat_map(|y| (0..WIDTH).step_by(20).map(move |x| (x, y)))
            .filter(|&(x, y)| canvas.pixel(x, y).r > 40)
            .count();
        assert!(lit > 100, "{lit} lit samples");

        // Behind a menu the sound holds, and so does the picture.
        let position = mixer.position(CHANNEL_MOVIE);
        game.freeze(true);
        mixer.mix(&mut [0i16; 1470]);
        assert_eq!(mixer.position(CHANNEL_MOVIE), position);
        game.freeze(false);

        // A click ends it, and the replay goes back to the extras.
        let event = run(&mut game, &mut canvas, 600, &[click_at(400, 300)]);
        assert_eq!(event, SessionEvent::ToMenu);
        assert!(game.engine.movie.is_none());
        assert!(!mixer.is_playing(CHANNEL_MOVIE));
    }
}
