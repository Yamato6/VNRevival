//! Snow Radish Vacation running on the script machine.
//!
//! [`Game`] boots like `OF_ADV3.EXE`: the machine starts with `sub.obj`,
//! `lib.obj` and `start.obj` loaded, and runs `start.obj` again whenever
//! a script halts (`FUN_00436500`). A new game goes straight to
//! `main.obj`, as the title's first item does.
//!
//! [`Engine`] is the machine's host: it implements the `sys` commands the
//! scripts use, each from its handler in `OF_ADV3.EXE` (the table of
//! `sys_init_handlers`, `0x432043`). The handlers that block in the
//! original (a message, a wait, a transition) ask the machine to wait and
//! the game resumes it once the wait is over.
//!
//! The game's own screens are drawn: the title menu (when started at the
//! original title, else it hands over to VNRevival's menu), the uniform
//! and map selections. The gallery hands over to VNRevival's extras,
//! which replay the scenes of [`crate::scenes`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use overflow_adv3::text::Translation;
use serde::{Deserialize, Serialize};
use vnr_adv2::character::{MOUTH_PERIOD, MOUTH_WINDOW, mouth_frame};
use vnr_adv2::system::{ChosenOptions, HeardTracks, SystemData};
use vnr_adv2::transition::Effect;
use vnr_core::mods::{self, ModEntry};
use vnr_core::{
    BackendError, Canvas, Clip, Color, Ducking, FPS, FontFamily, Frame, GalleryEntry, GameOption,
    HistoryEntry, InputEvent, Key, Language, Mixer, MouseButton, ReplayScene, SaveData, Session,
    SessionEvent, Settings as PlayerSettings, Sprite, Start, Track,
};

use crate::assets::{Assets, Placed};
use crate::choice::{self, Kind};
use crate::gallery;
use crate::history;
use crate::ini::Ini;
use crate::map::{self, MapView};
use crate::message::{self, Message, State};
use crate::options::GameOptions;
use crate::scenes::{self, ENDING, OPENING, SCENES, Scene};
use crate::snow::{self, Snow};
use crate::stage::{self, Op, Stage};
use crate::system::{ReadMessages, SeenPictures};
use crate::title::TitleView;
use crate::vm::{Flow, Host, KIND_STRING, KIND_VARIABLE, Library, Machine, Snapshot, Stop, kind};
use crate::window::{self, Button, Fonts, Look, Skin};
use crate::wipe::{self, Mask, Wipe};

/// Mixer channels.
pub const CHANNEL_MUSIC: usize = 0;
pub const CHANNEL_SOUND: usize = 1;
pub const CHANNEL_VOICE: usize = 2;
const CHANNELS: usize = 3;

const START: &str = "start.obj";
const MAIN: &str = "main.obj";
/// Instructions run per frame at most.
const STEP_BUDGET: usize = 100_000;
const SAVE_VERSION: u32 = 1;
/// History entries kept.
const HISTORY_LIMIT: usize = 300;
/// Music stays lowered this long after a voice (stereo frames).
const DUCK_HOLD_FRAMES: usize = 44_100 / 2;
/// Mixer calls per step of a fade (`sys 74`, `sys 64`) at mode 0
/// (`audio_scale_by_mode` halves, doubles, quarters or quadruples it for
/// modes 1 to 4). `FUN_004089d7` sets it only when `GrpWipeWait` is 15;
/// otherwise it stays 0, a step every call.
const FADE_PERIOD: u64 = 43;
/// Flag set once the game is finished: the title's other look.
const TITLE_FINISHED_FLAG: u16 = 0xcb;
/// How often the flags are written if they changed (frames).
const FLAG_STORE_FRAMES: u64 = 10 * FPS as u64;
/// Pause after the title's first fade (`FUN_0043fc51(500)`).
const TITLE_PAUSE_MS: u64 = 500;

/// Where the game is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    /// The machine runs.
    Running,
    /// A message (`sys 01`) is on screen.
    Message,
    /// A choice waits for the player; the result goes to `target`.
    Choice {
        items: Vec<String>,
        /// The values to store, by item.
        values: Vec<i32>,
        kinds: Vec<Kind>,
        layout: choice::Layout,
        /// The script and text index of each item, kept once picked
        /// (`sys 07`, `0b`); empty for the rest.
        keys: Vec<(u16, u16)>,
        target: Option<u32>,
        hover: Option<usize>,
        /// Where the arrow keys start when nothing is lit.
        last: usize,
    },
    /// `sys 21`: until this frame, or a click.
    Wait { until: u64 },
    /// `sys 65`, `83`, `85`: while the channel plays (a click ends the
    /// skippable ones).
    WaitChannel { channel: usize, skippable: bool },
    /// `sys 20`: a click.
    Click,
    /// `sys dc`: the uniform selection; the pick (1 to 3) goes to
    /// `target`.
    Select3 {
        hover: Option<usize>,
        target: Option<u32>,
    },
    /// `sys db`: the map (the last op of the stage); the place picked
    /// goes to `target`.
    Map { target: Option<u32> },
    /// `sys d5`: the title menu (the last op of the stage); the value of
    /// the item picked goes to `target`. Input waits for the fade and
    /// then `pause` more frames.
    Title { target: Option<u32>, pause: u64 },
    /// `sys 40`: until the transition is over.
    Transition,
    /// `sys dd`, `df`: the snow of the opening or the staff roll, until
    /// it ends or a click.
    Snow,
    /// The interface has a screen of its own open (load, extras).
    Paused,
}

/// One line of the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    speaker: Option<String>,
    text: String,
    voice: Option<String>,
    /// Text mode (`sys 05`), for the style of the game's history.
    #[serde(default)]
    mode: i32,
}

/// What a save keeps.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SaveFile {
    version: u32,
    vm: Snapshot,
    stage: Stage,
    shown: Stage,
    /// Track and whether it loops.
    music: Option<(i32, bool)>,
    /// A looping sound.
    sound: Option<String>,
    text_mode: i32,
    speaker: String,
    chapter: String,
    history: Vec<Entry>,
}

/// The host of the machine: everything but the machine itself.
pub struct Engine {
    root: PathBuf,
    assets: Assets,
    ini: Ini,
    fonts: Fonts,
    skin: Option<Skin>,
    player: PlayerSettings,
    mixer: Option<Mixer>,
    frame: u64,
    mode: Mode,
    event: Option<SessionEvent>,
    /// Started at the original title rather than with a new game.
    original_title: bool,
    /// Replaying a scene of the extras: it ends where its section does,
    /// and nothing global is kept.
    replaying: bool,
    /// What ended the last replay.
    #[cfg_attr(not(test), allow(dead_code))]
    replay_end: Option<ReplayEnd>,
    /// The game's own history screen while it is open, with its lines,
    /// and its pictures once loaded.
    history_view: Option<(history::View, Vec<history::Line>)>,
    history_art: Option<history::Art>,
    /// Event pictures shown and music played, for the extras.
    seen: SeenPictures,
    heard: HeardTracks,
    /// The snow while it falls, what it is drawn with, the ticks it has
    /// run and the frame it began; the art of each plan once loaded.
    /// frame it began.
    snow: Option<(Snow, Arc<snow::Art>, u64, u64)>,
    snow_arts: Vec<(&'static str, Arc<snow::Art>)>,
    /// Where VNRevival keeps the saves (the title shows "Load" if any).
    saves_dir: Option<PathBuf>,

    stage: Stage,
    shown: Stage,
    shown_canvas: Canvas,
    wipe: Option<Wipe>,
    welcome: Option<Option<Arc<[Mask; 2]>>>,
    select_art: Option<Option<Arc<SelectArt>>>,
    mouths: Vec<stage::Mouths>,
    mouth: usize,
    mouth_step: usize,

    /// `sys 05`: text mode and speaker.
    text_mode: i32,
    speaker: String,
    message: Option<Message>,
    window_shown: bool,
    hover: Option<Button>,
    pointer: (i32, i32),
    chapter: String,

    music: Option<(i32, bool)>,
    sound: Option<String>,

    skipping: bool,
    auto: bool,
    /// Frames the current message has waited at its end (auto mode).
    end_wait: u64,
    clicked: bool,
    history: Vec<Entry>,
    /// Unknown commands, reported once.
    unknown: Vec<u8>,
    /// Kept across playthroughs (see [`crate::system`]).
    system: SystemData,
    read: ReadMessages,
    chosen: ChosenOptions,
}

impl Engine {
    fn channel_volume(&self, channel: usize) -> u16 {
        PlayerSettings::volume(match channel {
            CHANNEL_MUSIC => self.player.music,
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
        self.mixer.as_ref().is_some_and(|m| m.is_playing(channel))
    }

    /// The volume falls from 256 to 0 a step every `period` mixer calls
    /// (`FUN_004302d0`), one call every 2 frames at 22 050 Hz: 4 frames
    /// at 44 100 Hz; about a second at mode 0.
    fn fade(&self, channel: usize, mode: i32) {
        let base = if self.ini.wipe_wait == 15 {
            FADE_PERIOD
        } else {
            0
        };
        let period = match mode {
            1 => base / 2,
            2 => base * 2,
            3 => base / 4,
            4 => base * 4,
            _ => base,
        };
        if let Some(mixer) = &self.mixer {
            mixer.fade_out(channel, (256 * 4 * period.max(1)) as usize);
        }
    }

    /// `bgm_play_track`: `sr%03d.ADPS`, looping unless `looping` is 0.
    fn play_music(&mut self, track: i32, looping: bool) {
        self.music = Some((track, looping));
        if let Err(e) = self.heard.hear(track) {
            eprintln!("could not save the music heard: {e}");
        }
        let clip = self.assets.sound(&format!("sr{track:03}"), looping);
        self.play(CHANNEL_MUSIC, clip);
    }

    fn play_sound(&mut self, name: &str, looping: bool) {
        self.sound = looping.then(|| name.to_string());
        if self.skipping && !looping {
            return;
        }
        let clip = self.assets.sound(name, looping);
        self.play(CHANNEL_SOUND, clip);
    }

    fn play_voice(&mut self, name: &str) {
        if name.is_empty() || self.skipping {
            return;
        }
        let clip = self.assets.voice(name);
        self.play(CHANNEL_VOICE, clip);
    }

    fn stop_all(&mut self) {
        if let Some(mixer) = &self.mixer {
            mixer.stop_all();
        }
    }

    /// Paints the shown stage into its canvas and finds its mouths.
    fn repaint(&mut self) {
        self.shown.paint(&mut self.shown_canvas, &mut self.assets);
        self.mouths = self.shown.mouths(&mut self.assets);
    }

    /// Shows the stage through `effect`: the window goes away, as at the
    /// start of every effect (`screen_present_mode` 2).
    fn present(&mut self, wipe: Option<Wipe>) {
        self.window_shown = false;
        self.shown = self.stage.clone();
        self.repaint();
        self.wipe = if self.skipping { None } else { wipe };
    }

    fn welcome_masks(&mut self) -> Option<Arc<[Mask; 2]>> {
        if let Some(m) = &self.welcome {
            return m.clone();
        }
        let mut mask = |name: &str| {
            let p = self.assets.picture(name)?;
            let s = &p.sprite;
            Some(Mask {
                width: s.width as usize,
                gray: s.pixels.chunks_exact(4).map(|px| px[0]).collect(),
            })
        };
        let masks = mask("welcome2.img")
            .zip(mask("welcome3.img"))
            .map(|(a, b)| Arc::new([a, b]));
        self.welcome = Some(masks.clone());
        masks
    }

    /// Effect 11: the figure of `mode` walks in and stays on the stage.
    fn walk_in(&mut self, mode: i32, speed: i32) -> Flow {
        let (name, tint) = wipe::figure(mode);
        let old = self.shown_canvas.clone();
        let mut base = Canvas::new(old.width(), old.height());
        self.stage.paint(&mut base, &mut self.assets);
        let figure = self.assets.picture(&format!("{name}.chd"));
        self.stage.sprite(&name, 0, 0, 1, tint);
        let wipe = (speed != 5).then_some(figure).flatten().map(|f| {
            let f = if tint == stage::NO_TINT {
                f
            } else {
                window::tinted(&f, tint)
            };
            Wipe::walk_in(
                old,
                base,
                f,
                self.frame,
                wipe::step(speed),
                self.ini.wipe_wait,
            )
        });
        self.present(wipe);
        if self.wipe.is_some() {
            self.mode = Mode::Transition;
            Flow::Wait
        } else {
            Flow::Continue
        }
    }

    /// `sys 40 (effect, mode, speed)`.
    /// With effects off (or skipping) only the cut is left, but effect 11
    /// still puts its figure up, at speed 5 (`sys_40_screen_transition`).
    fn transition(&mut self, effect: i32, mode: i32, speed: i32) -> Flow {
        let wait = self.ini.wipe_wait;
        let off = !self.ini.wipes || wait == 0 || self.skipping;
        if effect == 0xb {
            return self.walk_in(mode, if off { 5 } else { speed });
        }
        let effect = if off { 0 } else { effect };
        let old = self.shown_canvas.clone();
        let step = wipe::step(speed);
        let wipe = match effect {
            0 => None,
            2 => {
                let rule =
                    vnr_adv2::transition::pattern_file(mode).and_then(|f| self.assets.gray(f));
                Some(Wipe::adv2(
                    Effect::pattern(mode, rule),
                    old,
                    self.frame,
                    step,
                    wait,
                ))
            }
            12 => match self.welcome_masks() {
                Some(masks) => Some(Wipe::welcome(masks, old, self.frame, step, wait)),
                None => Some(Wipe::dissolve(old, self.frame, step, wait)),
            },
            1 => Some(Wipe::mix(
                wipe::Blend::of_mode(mode),
                old,
                self.frame,
                step,
                wait,
            )),
            _ => Some(Wipe::dissolve(old, self.frame, step, wait)),
        };
        self.present(wipe);
        if self.wipe.is_some() {
            self.mode = Mode::Transition;
            Flow::Wait
        } else {
            Flow::Continue
        }
    }

    /// `text_show_entries`: the message of the text log.
    fn show_text(&mut self, vm: &mut Machine) -> Flow {
        let Some(&(table, index)) = vm.text_log().first() else {
            return Flow::Continue;
        };
        let library = vm.library().clone();
        let text = library.text(table, index);
        let translated = library.translated(table, index);
        let voice = library.text(table, index + 1);
        vm.clear_text();
        // `skip_mode_set` then `saverd_append`: skipping stops at a
        // message not read before, which is read from now on.
        self.see((table, index));
        let speaker = if self.text_mode == 1 {
            String::new()
        } else {
            self.speaker.clone()
        };
        let voice = (!voice.is_empty()).then_some(voice);
        let look = Look::new(&self.player);
        let message = Message::new(
            &mut self.fonts,
            &self.ini,
            &look,
            self.text_mode,
            &speaker,
            &text,
            translated,
            voice.clone(),
        );
        let glyphs = if translated {
            crate::text::parse_plain(&text, window::GLYPH_SIZE, 0)
        } else {
            crate::text::parse(&text, window::GLYPH_SIZE, 0)
        };
        let plain: String = glyphs
            .iter()
            .map(|g| if g.newline { '\n' } else { g.ch })
            .collect();
        self.history.push(Entry {
            speaker: (!speaker.is_empty()).then(|| strip_brackets(&speaker)),
            text: plain,
            voice: voice.clone(),
            mode: self.text_mode,
        });
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
        let style = self.ini.style(Ini::style_index(self.text_mode));
        match &voice {
            Some(v) if style.voice => self.play_voice(v),
            // A message without a voice lets the last one finish when
            // the player asked for it.
            None if self.player.keep_voice && !self.skipping => {}
            _ => self.stop(CHANNEL_VOICE),
        }
        self.message = Some(message);
        self.window_shown = true;
        self.end_wait = 0;
        self.mode = Mode::Message;
        Flow::Wait
    }

    /// A choice of the text log's entries (`sys 07`, `09`, `0b`):
    /// `by_value` stores the number after each entry, else its 1-based
    /// index. `sys 09` starts the arrow keys at the item the variable
    /// holds and lights its items in teal.
    fn choose_from_log(
        &mut self,
        vm: &mut Machine,
        args: &[u32],
        by_value: bool,
        store: bool,
    ) -> Flow {
        let library = vm.library().clone();
        let mut items = Vec::new();
        let mut values = Vec::new();
        let log = vm.text_log().to_vec();
        for (i, &(table, index)) in log.iter().enumerate() {
            items.push(library.text(table, index));
            values.push(if by_value {
                library.text(table, index + 1).trim().parse().unwrap_or(0)
            } else {
                i as i32 + 1
            });
        }
        vm.clear_text();
        if items.is_empty() {
            return Flow::Continue;
        }
        let target = target(args);
        if store {
            let start = target.map_or(1, |t| vm.value(self, t));
            let kinds = vec![Kind::Store; items.len()];
            return self.choice(items, values, kinds, Vec::new(), target, start);
        }
        // Items picked in an earlier playthrough (`FUN_00406172`).
        let keys = log;
        let kinds = (keys.iter())
            .map(|k| {
                if self.chosen.contains(*k) {
                    Kind::Seen
                } else {
                    Kind::Plain
                }
            })
            .collect();
        self.choice(items, values, kinds, keys, target, 1)
    }

    /// `choice_menu_run`: the window goes away and the items show as
    /// bars (see [`choice`]).
    fn choice_layout(&mut self, items: &[String]) -> choice::Layout {
        let look = Look::new(&self.player);
        let widths = (items.iter())
            .map(|s| choice::text_width(&mut self.fonts, &self.ini, s, &look))
            .collect();
        choice::Layout::new(widths, (stage::WIDTH as i32, stage::HEIGHT as i32))
    }

    /// Lays out again what is on screen after the text settings changed:
    /// the window, the message and the choices.
    fn apply_look(&mut self) {
        let look = Look::new(&self.player);
        if let Some(skin) = &mut self.skin {
            skin.set_look(&look);
        }
        if let Some(m) = &mut self.message {
            m.relayout(&mut self.fonts, &self.ini, &look);
        }
        if let Mode::Choice { items, .. } = &self.mode {
            let items = items.clone();
            let new = self.choice_layout(&items);
            if let Mode::Choice { layout, .. } = &mut self.mode {
                *layout = new;
            }
        }
    }

    /// Choice items laid out as bars (see [`choice`]).
    fn choice(
        &mut self,
        items: Vec<String>,
        values: Vec<i32>,
        kinds: Vec<Kind>,
        keys: Vec<(u16, u16)>,
        target: Option<u32>,
        start: i32,
    ) -> Flow {
        let layout = self.choice_layout(&items);
        self.window_shown = false;
        self.mode = Mode::Choice {
            last: (start.max(1) as usize - 1).min(items.len() - 1),
            items,
            values,
            kinds,
            layout,
            keys,
            target,
            hover: None,
        };
        Flow::Wait
    }

    fn select_art(&mut self) -> Option<Arc<SelectArt>> {
        if let Some(a) = &self.select_art {
            return a.clone();
        }
        let art = (|| {
            let base = self.assets.picture("selbase.evd")?;
            let items = [1, 2, 3].map(|i| self.assets.picture(&format!("stsel{i}a.chd")));
            Some(Arc::new(SelectArt { base, items }))
        })();
        self.select_art = Some(art.clone());
        art
    }

    /// `select3_screen` (`0x4027dd`): `selbase.evd` fades in (effect 1,
    /// speed 3) and the uniform under the pointer shows in colour
    /// (`stsel1a`–`3a.chd`, hit by their own pixels).
    fn select3(&mut self, target: Option<u32>) -> Flow {
        let Some(art) = self.select_art() else {
            return Flow::Continue;
        };
        let old = self.shown_canvas.clone();
        self.shown_canvas.clear(Color::BLACK);
        self.shown_canvas
            .draw(&art.base.sprite, art.base.x, art.base.y, 255);
        self.mouths.clear();
        self.window_shown = false;
        self.wipe = (!self.skipping)
            .then(|| Wipe::dissolve(old, self.frame, wipe::step(3), self.ini.wipe_wait.max(1)));
        self.mode = Mode::Select3 {
            hover: None,
            target,
        };
        Flow::Wait
    }

    /// `select_screen_with_time` (`0x401468`): the map fades in (effect
    /// 1, speed 1) over a stage with no sprites left. The arguments are
    /// where the five heroines are, one unused value, the places that can
    /// be picked, the time and the variable for the place picked.
    fn map(&mut self, vm: &mut Machine, args: &[u32]) -> Flow {
        let target_at = args.iter().rposition(|a| kind(*a) == KIND_VARIABLE);
        let values: Vec<i32> = args[..target_at.unwrap_or(args.len())]
            .iter()
            .map(|a| vm.value(self, *a))
            .collect();
        let value = |i: usize| values.get(i).copied().unwrap_or(0);
        let view = MapView {
            heroines: [0, 1, 2, 3, 4].map(value),
            places: value(6) as u32,
            time: value(7),
            affection: map::AFFECTION.map(|n| vm.get(self, 0x3000 + n)),
            hover: None,
        };
        self.stage.ops = vec![Op::Map(view)];
        let old = self.shown_canvas.clone();
        let wait = self.ini.wipe_wait;
        let wipe = (self.ini.wipes && wait > 0)
            .then(|| Wipe::dissolve(old, self.frame, wipe::step(1), wait));
        self.present(wipe);
        self.mode = Mode::Map {
            target: target_at.map(|i| args[i]),
        };
        Flow::Wait
    }

    /// `menu4_select` (`0x4403de`): the title menu fades in, at speed 2
    /// and with half a second's pause after it the first time (argument
    /// 0), at speed 1 after that.
    fn title(&mut self, vm: &mut Machine, args: &[u32]) -> Flow {
        let first = numbers(args).first().copied().unwrap_or(0) == 0;
        let saves = (self.saves_dir.as_ref()).is_some_and(|dir| {
            vnr_core::saves::Slots::new(dir.clone())
                .summaries()
                .iter()
                .any(Option::is_some)
        });
        let finished = vm.get(self, 0x5000 | TITLE_FINISHED_FLAG) != 0;
        self.stage.ops = vec![Op::Title(TitleView::new(saves, finished))];
        let old = self.shown_canvas.clone();
        let wait = self.ini.wipe_wait;
        let step = wipe::step(if first { 2 } else { 1 });
        let wipe =
            (self.ini.wipes && wait > 0).then(|| Wipe::dissolve(old, self.frame, step, wait));
        self.message = None;
        self.present(wipe);
        self.mode = Mode::Title {
            target: target(args),
            pause: if first && !self.skipping {
                TITLE_PAUSE_MS * FPS as u64 / 1000
            } else {
                0
            },
        };
        Flow::Wait
    }

    /// The title menu on the stage, if it is there.
    fn title_view(&self) -> Option<TitleView> {
        match self.stage.ops.last() {
            Some(Op::Title(view)) => Some(view.clone()),
            _ => None,
        }
    }

    /// Lights item `hover` of the title menu.
    fn set_title_hover(&mut self, hover: Option<usize>) {
        for stage in [&mut self.stage, &mut self.shown] {
            if let Some(Op::Title(view)) = stage.ops.last_mut() {
                view.hover = hover;
            }
        }
        self.repaint();
    }

    /// The title menu takes input (its fade and pause are over).
    fn title_ready(&self) -> bool {
        matches!(self.mode, Mode::Title { pause: 0, .. }) && self.wipe.is_none()
    }

    /// The map on the stage, if it is there.
    fn map_view(&self) -> Option<MapView> {
        match self.stage.ops.last() {
            Some(Op::Map(view)) => Some(view.clone()),
            _ => None,
        }
    }

    /// Lights place `hover` of the map.
    fn set_map_hover(&mut self, hover: Option<usize>) {
        for stage in [&mut self.stage, &mut self.shown] {
            if let Some(Op::Map(view)) = stage.ops.last_mut() {
                view.hover = hover;
            }
        }
        self.repaint();
    }

    /// `sys 04` (`sys_04_mark_read_record`, used by `lib.obj`): the
    /// message of the first string argument is read.
    fn mark_read(&mut self, args: &[u32]) {
        if let Some(&arg) = args.iter().find(|a| kind(**a) == KIND_STRING) {
            self.see(((arg >> 20) as u16, arg as u16));
        }
    }

    /// Marks a message read; skipping stops if it was not, unless the
    /// player asked to skip everything.
    fn see(&mut self, key: (u16, u16)) {
        if self.read.mark(key) && self.skipping && !self.player.skip_unread {
            self.skipping = false;
        }
    }

    /// Copies the flags into what is kept across playthroughs and writes
    /// it if they changed (the title menu does, `FUN_004185f7`).
    /// `sys dd`, `df`: the snow begins over what is shown.
    fn start_snow(&mut self, vm: &mut Machine, plan: snow::Plan) -> Flow {
        if self.skipping {
            return Flow::Continue;
        }
        let key = plan.pictures[0];
        let art = match self.snow_arts.iter().find(|(k, _)| *k == key) {
            Some((_, art)) => art.clone(),
            None => {
                let art = snow::Art::load(&mut self.assets, &plan);
                self.snow_arts.push((key, art.clone()));
                art
            }
        };
        self.window_shown = false;
        self.snow = Some((Snow::new(plan, vm.random() as u32), art, 0, self.frame));
        self.mode = Mode::Snow;
        Flow::Wait
    }

    /// The replayed scene is over: back to the list.
    fn end_replay(&mut self) -> Flow {
        self.event = Some(SessionEvent::ToMenu);
        self.mode = Mode::Paused;
        Flow::Wait
    }

    fn keep_flags(&mut self, vm: &Machine) {
        if self.replaying {
            return;
        }
        for (i, &f) in vm.flags.iter().enumerate() {
            if self.system.flag(i) != f {
                self.system.set_flag(i, f);
            }
        }
        if let Err(e) = self.system.store() {
            eprintln!("could not save the flags: {e}");
        }
        if let Err(e) = self.read.flush() {
            eprintln!("could not save the messages read: {e}");
        }
    }

    fn report(&mut self, id: u8) {
        if !self.unknown.contains(&id) {
            self.unknown.push(id);
            eprintln!("adv3: sys {id:02x} is not implemented");
        }
    }
}

/// The pictures of the uniform selection.
#[derive(Debug)]
struct SelectArt {
    base: Placed,
    items: [Option<Placed>; 3],
}

impl SelectArt {
    /// The uniform under `(x, y)`.
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        self.items
            .iter()
            .position(|p| p.as_ref().is_some_and(|p| window::covers(p, x, y)))
    }
}

/// `【name】` as `name`.
fn strip_brackets(s: &str) -> String {
    s.trim()
        .trim_start_matches('【')
        .trim_end_matches('】')
        .to_string()
}

/// The variable a handler stores its result in: its last argument that is
/// a variable reference.
fn target(args: &[u32]) -> Option<u32> {
    args.iter()
        .rev()
        .copied()
        .find(|a| kind(*a) == KIND_VARIABLE)
}

/// The immediate arguments, as the handlers collect them (kind 0, low 16
/// bits signed).
/// Whether `sys id` lies past the end of a replayed scene: the next scene
/// mark, a change of script, the map, the title or the game's other screens.
/// What ended a replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReplayEnd {
    /// One of the calls of [`ends_scene`].
    Sys(u8),
    /// The script ran to its end.
    Halt,
}

fn ends_scene(id: u8) -> bool {
    matches!(
        id,
        0x10 | 0x13 | 0x1a | 0x1c | 0x1d | 0xd1 | 0xd5 | 0xdb | 0xdc | 0xe1
    )
}

fn numbers(args: &[u32]) -> Vec<i32> {
    args.iter()
        .filter(|a| kind(**a) == 0)
        .map(|a| *a as u16 as i16 as i32)
        .collect()
}

/// The string arguments.
fn strings(vm: &Machine, args: &[u32]) -> Vec<String> {
    args.iter()
        .filter(|a| kind(**a) == KIND_STRING)
        .filter_map(|a| vm.text_of(*a))
        .collect()
}

impl Host for Engine {
    fn sys(&mut self, vm: &mut Machine, id: u8, args: &[u32]) -> Flow {
        let n = numbers(args);
        let num = |i: usize| n.get(i).copied().unwrap_or(0);
        if self.replaying && ends_scene(id) {
            self.replay_end = Some(ReplayEnd::Sys(id));
            return self.end_replay();
        }
        match id {
            // Messages and choices.
            0x01 => return self.show_text(vm),
            0x0a => vm.clear_text(),
            0x05 => {
                self.text_mode = num(0);
                self.speaker = strings(vm, args).pop().unwrap_or_default();
            }
            0x07 => return self.choose_from_log(vm, args, false, false),
            0x09 => return self.choose_from_log(vm, args, true, true),
            0x0b => return self.choose_from_log(vm, args, true, false),
            0x02 => self.window_shown = self.message.is_some(),
            0x03 => self.window_shown = false,
            // Chapter and scene titles (shown in the window title).
            0x12 | 0x19 => {
                if let Some(t) = strings(vm, args).pop().filter(|t| !t.is_empty()) {
                    self.chapter = t;
                }
            }
            // Scripts.
            0x10 => {
                let name = strings(vm, args).pop().unwrap_or_default();
                vm.jump_script(self, &name);
                vm.pop_n(args.len());
            }
            0x1c => {
                let name = strings(vm, args).pop().unwrap_or_default();
                vm.call_script(self, &name);
            }
            0x1d => vm.return_script(self),
            0x11 => {
                vm.clear_variables();
                self.message = None;
            }
            // Pictures.
            0x30 => {
                let name = strings(vm, args).pop().unwrap_or_default();
                if !name.is_empty() {
                    if name.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("EV"))
                        && let Err(e) = self.seen.see(&name)
                    {
                        eprintln!("could not save the pictures seen: {e}");
                    }
                    self.stage.event(&name);
                }
            }
            0x31 => {
                let name = strings(vm, args).pop().unwrap_or_default();
                if !name.is_empty() {
                    self.stage
                        .sprite(&name, num(0), num(1), num(2), [num(3), num(4), num(5)]);
                }
            }
            0x45 => {
                let c = |v: i32| v.clamp(0, 255) as u8;
                self.stage.fill([c(num(0)), c(num(1)), c(num(2))]);
            }
            0x40 => {
                let (effect, mode, speed) = (num(0), num(1), num(2));
                return self.transition(effect, mode, speed);
            }
            0x41 | 0x42 => {}
            // Waits.
            0x21 => {
                if !self.skipping {
                    let ms = num(0).max(0) as u64;
                    self.mode = Mode::Wait {
                        until: self.frame + ms * FPS as u64 / 1000,
                    };
                    return Flow::Wait;
                }
            }
            0x20 => {
                self.mode = Mode::Click;
                return Flow::Wait;
            }
            0x65 | 0x83 | 0x85 => {
                let channel = if id == 0x65 {
                    CHANNEL_SOUND
                } else {
                    CHANNEL_VOICE
                };
                if self.playing(channel) && !self.skipping {
                    self.mode = Mode::WaitChannel {
                        channel,
                        skippable: id != 0x83,
                    };
                    return Flow::Wait;
                }
            }
            // Sound.
            0x60 => {
                let name = strings(vm, args).pop().unwrap_or_default();
                if !name.is_empty() {
                    self.play_sound(&name, num(0) != 0);
                }
            }
            0x63 => {
                self.sound = None;
                self.stop(CHANNEL_SOUND);
            }
            0x64 => {
                self.sound = None;
                self.fade(CHANNEL_SOUND, num(0));
            }
            0x66 => {
                if let Some(t) = target(args) {
                    vm.store(t, i32::from(self.playing(CHANNEL_SOUND)));
                }
            }
            0x70 => self.play_music(num(0), num(1) != 0),
            0x73 => {
                self.music = None;
                self.stop(CHANNEL_MUSIC);
            }
            0x74 => {
                self.music = None;
                self.fade(CHANNEL_MUSIC, num(0));
            }
            0x80 => {
                let s = strings(vm, args);
                let voice = match s.as_slice() {
                    [a, b, ..] if !b.is_empty() => b.clone(),
                    [a, ..] => a.clone(),
                    [] => String::new(),
                };
                self.play_voice(&voice);
            }
            0x88 => {
                self.sound = None;
                self.stop(CHANNEL_SOUND);
                self.stop(CHANNEL_VOICE);
            }
            // The game's own screens.
            0xd5 => {
                if !self.original_title {
                    self.event = Some(SessionEvent::ToMenu);
                    self.mode = Mode::Paused;
                    return Flow::Wait;
                }
                // `sys_d5_menu4_select` writes what is kept first.
                self.keep_flags(vm);
                return self.title(vm, args);
            }
            0xdc => {
                if self.select_art().is_some() {
                    return self.select3(target(args));
                }
                return self.choice(
                    (1..=3).map(|i| i.to_string()).collect(),
                    vec![1, 2, 3],
                    vec![Kind::Plain; 3],
                    Vec::new(),
                    target(args),
                    1,
                );
            }
            0xe1 => {
                self.event = Some(SessionEvent::OpenLoad);
                self.mode = Mode::Paused;
                return Flow::Wait;
            }
            0xd1 => {
                self.event = Some(SessionEvent::OpenExtras);
                self.mode = Mode::Paused;
                return Flow::Wait;
            }
            0x1a => {
                self.event = Some(SessionEvent::Exit);
                self.mode = Mode::Paused;
                return Flow::Wait;
            }
            0xdb => return self.map(vm, args),
            0xd4 | 0xde => {
                if let Some(t) = target(args) {
                    vm.store(t, 1);
                }
                self.report(id);
            }
            0xd2 | 0xf0 => {
                if let Some(t) = target(args) {
                    vm.store(t, 0);
                }
                self.report(id);
            }
            // Bookkeeping without a picture: read marks, scene values,
            // stage set-up, string slots, debug boxes, the skip flag.
            0x04 => self.mark_read(args),
            0x13 | 0x14 | 0x15 | 0x1b | 0x1e | 0xe4 => {}
            // Sticker text and the extras' screens, not drawn yet.
            0xdd => return self.start_snow(vm, snow::OPENING),
            0xdf => return self.start_snow(vm, snow::STAFF_ROLL),
            0x34 | 0xd0 => self.report(id),
            _ => self.report(id),
        }
        Flow::Continue
    }

    fn special(&self, index: u16) -> Option<i32> {
        // 2 is full screen (the title waits 2 s more in it) and 7 a Large
        // PonPon install without its MAIN.EXE: both 0, a window and no
        // registry. The clock (3) and date (4) are never read.
        match index {
            0x1e..=0x23 | 0x28..=0x47 => self.ini.special(index),
            1..=7 => Some(0),
            _ => None,
        }
    }
}

/// A running game.
/// A translation mod (its `names` are not used: the names are texts of
/// the scripts).
type Adv3Mod = ModEntry<serde::de::IgnoredAny>;

/// The id of the translation option.
const TRANSLATION_OPTION: &str = "translation";

pub struct Game {
    title: String,
    vm: Machine,
    engine: Engine,
    /// The scripts with their original texts.
    original: Arc<Library>,
    /// VNRevival's own options for the game.
    game_options: GameOptions,
    /// The folder of the game's mods, and the mods in it.
    mods_dir: Option<PathBuf>,
    mods: Vec<Adv3Mod>,
    /// The gallery's pictures and the music tracks, once listed.
    pictures: Option<Vec<Vec<String>>>,
    tracks: Option<Vec<i32>>,
}

impl Game {
    /// Where VNRevival keeps this game's saves.
    /// Also reads what the game keeps across playthroughs there, the
    /// first time from the original's `SAVE` folder.
    pub fn set_saves_dir(&mut self, dir: Option<PathBuf>) {
        self.engine.saves_dir.clone_from(&dir);
        let Some(dir) = dir else { return };
        let root = &self.engine.root;
        let original = |name: &str| vnr_core::resolve_ci(root, &format!("SAVE/{name}"));
        match SystemData::open(dir.join("system.sav"), original("SAVEFL.SAV").as_deref()) {
            Ok(data) => self.engine.system = data,
            Err(e) => eprintln!("could not read the flags: {e}"),
        }
        self.engine.read =
            ReadMessages::open(dir.join("read.json"), original("SAVERD.SAV").as_deref());
        self.engine.chosen =
            ChosenOptions::open(dir.join("chosen.json"), original("SAVESW.SAV").as_deref());
        self.engine.seen = SeenPictures::open(dir.join("pictures.json"));
        self.engine.heard = HeardTracks::open(dir.join("music.json"));
        self.game_options = GameOptions::load(&dir);
        self.load_translation();
        for (i, f) in self.vm.flags.iter_mut().enumerate() {
            *f = self.engine.system.flag(i);
        }
    }

    /// A choice menu waits for the player.
    pub fn on_choice(&self) -> bool {
        matches!(self.engine.mode, Mode::Choice { .. })
    }

    /// The title menu waits for the player (`sys d5`).
    pub fn on_title(&self) -> bool {
        matches!(self.engine.mode, Mode::Title { .. })
    }

    /// The map selection waits for the player (`sys db`).
    pub fn on_map(&self) -> bool {
        matches!(self.engine.mode, Mode::Map { .. })
    }

    /// The current entry of the game's own history, while it is open, and
    /// whether a drag goes on.
    pub fn history_at(&self) -> Option<(usize, bool)> {
        let (view, _) = self.engine.history_view.as_ref()?;
        Some((view.at, view.drag.is_some()))
    }

    pub fn new(root: &Path, title: String) -> Result<Self, BackendError> {
        let library = crate::library(root)?;
        let assets = Assets::open(root)?;
        let ini = Ini::load(root);
        let player = PlayerSettings::default();
        let fonts = load_fonts(&player)?;
        let mut engine = Engine {
            root: root.to_path_buf(),
            assets,
            ini,
            fonts,
            skin: None,
            player,
            mixer: None,
            frame: 0,
            mode: Mode::Running,
            event: None,
            original_title: false,
            replaying: false,
            replay_end: None,
            history_view: None,
            history_art: None,
            seen: SeenPictures::default(),
            heard: HeardTracks::default(),
            snow: None,
            snow_arts: Vec::new(),
            saves_dir: None,
            stage: Stage::default(),
            shown: Stage::default(),
            shown_canvas: Canvas::new(stage::WIDTH, stage::HEIGHT),
            wipe: None,
            welcome: None,
            select_art: None,
            mouths: Vec::new(),
            mouth: 0,
            mouth_step: 0,
            text_mode: 0,
            speaker: String::new(),
            message: None,
            window_shown: false,
            hover: None,
            pointer: (0, 0),
            chapter: String::new(),
            music: None,
            sound: None,
            skipping: false,
            auto: false,
            end_wait: 0,
            clicked: false,
            history: Vec::new(),
            unknown: Vec::new(),
            system: SystemData::default(),
            read: ReadMessages::default(),
            chosen: ChosenOptions::default(),
        };
        engine.skin = Skin::load(&mut engine.assets, &engine.ini);
        engine.apply_look();
        engine.shown_canvas.clear(Color::BLACK);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_millis() as u32);
        Ok(Self {
            title,
            original: library.clone(),
            vm: Machine::new(library, seed),
            engine,
            game_options: GameOptions::default(),
            mods_dir: None,
            mods: Vec::new(),
            pictures: None,
            tracks: None,
        })
    }

    pub fn root(&self) -> &Path {
        &self.engine.root
    }

    /// Sets the folder of the game's mods and uses the translation the
    /// options name.
    pub fn set_mods_dir(&mut self, dir: Option<PathBuf>) {
        self.mods = dir.as_deref().map(mods::list).unwrap_or_default();
        self.mods_dir = dir;
        self.load_translation();
    }

    /// Uses the translation the options name, or the original text if it
    /// cannot be read (the choice is kept for the next start).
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
        let library = match &loaded {
            Some((id, t)) => {
                let (library, issues) = self.original.translated_by(Some(t));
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

    /// The machine with `name` as its script.
    fn boot(&mut self, name: &str) {
        self.vm.load_main(name);
        self.engine.mode = Mode::Running;
    }

    /// Reads input for this frame.
    fn input(&mut self, frame: &Frame<'_>) {
        let e = &mut self.engine;
        e.clicked = false;
        let mut advance = false;
        let mut pick: Option<usize> = None;
        let mut moved: Option<i32> = None;
        let mut mouse_moved = false;
        let mut place: Option<usize> = None;
        let mut title: Option<usize> = None;
        let mut letter: Option<usize> = None;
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
                    match &e.mode {
                        Mode::Choice { layout, .. } => {
                            pick = layout.item_at(*x, *y);
                            continue;
                        }
                        Mode::Select3 { .. } => {
                            pick = (e.select_art.clone().flatten()).and_then(|a| a.at(*x, *y));
                            continue;
                        }
                        Mode::Title { .. } => {
                            if e.title_ready() {
                                title = e.title_view().and_then(|v| v.item_at(*x, *y)).or(title);
                            }
                            continue;
                        }
                        Mode::Map { .. } => {
                            place = (e.map_view())
                                .and_then(|v| v.place_at(&mut e.assets, *x, *y))
                                .or(place);
                            continue;
                        }
                        _ => {}
                    }
                    let button = e
                        .skin
                        .as_ref()
                        .filter(|_| e.window_shown)
                        .and_then(|s| s.button_at(*x, *y));
                    match button {
                        Some(Button::History) => e.event = Some(SessionEvent::OpenHistory),
                        Some(Button::Auto) => e.event = Some(SessionEvent::ToggleAuto),
                        None => advance = true,
                    }
                }
                InputEvent::KeyDown(Key::Enter) => match &e.mode {
                    Mode::Choice { hover: Some(h), .. } | Mode::Select3 { hover: Some(h), .. } => {
                        pick = Some(*h)
                    }
                    Mode::Map { .. } => {
                        place = e.map_view().and_then(|v| v.hover).or(place);
                    }
                    Mode::Title { .. } => {
                        if e.title_ready() {
                            title = e.title_view().and_then(|v| v.hover).or(title);
                        }
                    }
                    _ => advance = true,
                },
                InputEvent::KeyDown(Key::Space) if e.ini.space_mode => advance = true,
                InputEvent::KeyDown(Key::Up) => moved = Some(-1),
                InputEvent::KeyDown(Key::Down) => moved = Some(1),
                InputEvent::KeyDown(Key::Left) => moved = Some(-1),
                InputEvent::KeyDown(Key::Right) => moved = Some(1),
                // On a choice the wheel moves through the items; up with
                // none lit opens the history.
                InputEvent::Wheel(n) if matches!(e.mode, Mode::Choice { hover: Some(_), .. }) => {
                    moved = Some(if *n > 0 { -1 } else { 1 });
                }
                InputEvent::Wheel(n) if *n < 0 && matches!(e.mode, Mode::Choice { .. }) => {
                    moved = Some(1);
                }
                InputEvent::Wheel(n) if *n > 0 => {
                    e.event = Some(SessionEvent::OpenHistory);
                }
                InputEvent::KeyDown(Key::Char(c @ 'a'..='i')) => {
                    letter = Some(*c as usize - 'a' as usize);
                }
                InputEvent::Wheel(n) if *n < 0 => advance = true,
                _ => {}
            }
        }
        e.hover = e
            .skin
            .as_ref()
            .filter(|_| e.window_shown)
            .and_then(|s| s.button_at(e.pointer.0, e.pointer.1));
        if let Mode::Select3 { hover, .. } = &mut e.mode {
            if let Some(d) = moved {
                *hover = Some(hover.map_or(if d > 0 { 0 } else { 2 }, |h| {
                    (h as i32 + d).rem_euclid(3) as usize
                }));
            } else if mouse_moved && let Some(art) = e.select_art.clone().flatten() {
                *hover = art.at(e.pointer.0, e.pointer.1);
            }
        }
        if matches!(e.mode, Mode::Map { .. })
            && let Some(view) = e.map_view()
        {
            let hover = match moved {
                Some(d) => view.step(d),
                None if mouse_moved => view.place_at(&mut e.assets, e.pointer.0, e.pointer.1),
                None => view.hover,
            };
            if hover != view.hover {
                e.set_map_hover(hover);
            }
        }
        if e.title_ready()
            && let Some(view) = e.title_view()
        {
            let hover = match moved {
                Some(d) => Some(view.step(d)),
                None if mouse_moved => view.item_at(e.pointer.0, e.pointer.1),
                None => view.hover,
            };
            if hover != view.hover {
                e.set_title_hover(hover);
            }
        }
        if let Mode::Choice {
            items,
            layout,
            hover,
            last,
            ..
        } = &mut e.mode
        {
            let n = items.len();
            if let Some(i) = letter.filter(|&i| i < n) {
                *hover = Some(i);
            } else if let Some(d) = moved {
                *hover = Some(choice::step(*hover, *last, n, d));
            } else if mouse_moved {
                *hover = layout.item_at(e.pointer.0, e.pointer.1);
            }
            if let Some(h) = *hover {
                *last = h;
            }
        }
        e.clicked = advance;
        if let Some(i) = pick {
            self.pick(i);
        }
        if let Some(p) = place {
            self.pick_place(p);
        }
        if let Some(i) = title {
            self.pick_title(i);
        }
    }

    /// Leaves the title menu with item `i`, lit, staying on the stage.
    fn pick_title(&mut self, i: usize) {
        let Mode::Title { target, .. } = self.engine.mode else {
            return;
        };
        let Some(value) = self.engine.title_view().and_then(|v| v.value(i)) else {
            return;
        };
        if let Some(t) = target {
            self.vm.store(t, value);
        }
        self.engine.set_title_hover(Some(i));
        self.resume();
    }

    /// Leaves the map with `place`, lit, staying on the stage.
    fn pick_place(&mut self, place: usize) {
        let Mode::Map { target } = self.engine.mode else {
            return;
        };
        if let Some(t) = target {
            self.vm.store(t, place as i32);
        }
        self.engine.wipe = None;
        self.engine.set_map_hover(Some(place));
        self.resume();
    }

    /// The player picked item `i` of the choice.
    fn pick(&mut self, i: usize) {
        if let Mode::Select3 { target, .. } = self.engine.mode {
            self.pick_uniform(i, target);
            return;
        }
        let Mode::Choice {
            values,
            keys,
            target,
            ..
        } = &self.engine.mode
        else {
            return;
        };
        let Some(&value) = values.get(i) else { return };
        if let Some(t) = *target {
            self.vm.store(t, value);
        }
        // `FUN_0040602e` and `saverd_append`: the item was picked, and
        // read.
        if let Some(&key) = keys.get(i) {
            if let Err(e) = self.engine.chosen.choose(key) {
                eprintln!("could not save the items chosen: {e}");
            }
            self.engine.read.mark(key);
        }
        self.engine.message = None;
        self.engine.window_shown = false;
        self.resume();
    }

    /// Leaves the uniform selection with uniform `i`: the screen before
    /// it fades back (effect 1, speed 3).
    fn pick_uniform(&mut self, i: usize, target: Option<u32>) {
        if let Some(t) = target {
            self.vm.store(t, i as i32 + 1);
        }
        let e = &mut self.engine;
        let mut old = e.shown_canvas.clone();
        if let Some(p) = (e.select_art.clone().flatten()).and_then(|a| a.items[i].clone()) {
            old.draw(&p.sprite, p.x, p.y, 255);
        }
        e.repaint();
        e.wipe = (!e.skipping)
            .then(|| Wipe::dissolve(old, e.frame, wipe::step(3), e.ini.wipe_wait.max(1)));
        e.mode = Mode::Transition;
    }

    fn resume(&mut self) {
        self.engine.mode = Mode::Running;
        self.vm.resumed();
    }

    /// Moves the current wait on by one frame.
    fn tick(&mut self) {
        let ms = 1000 / FPS as u64;
        let e = &mut self.engine;
        let click = e.clicked;
        let skip = e.skipping;
        match e.mode.clone() {
            Mode::Message => {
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
                    self.resume();
                }
            }
            Mode::Snow => {
                let Some((snow, art, ticks, began)) = e.snow.as_mut() else {
                    self.resume();
                    return;
                };
                let due = (e.frame - *began) * 1000 / FPS as u64 / snow.plan.tick_ms;
                let mut voice = None;
                while *ticks < due && !snow.done {
                    voice = voice.or(snow.step(art));
                    *ticks += 1;
                }
                if snow.done || click || skip {
                    // `voice_stop_immediate`, the screen as it was.
                    e.snow = None;
                    e.stop(CHANNEL_VOICE);
                    self.resume();
                } else if let Some(voice) = voice {
                    let clip = e.assets.voice(voice);
                    e.play(CHANNEL_VOICE, clip);
                }
            }
            Mode::Wait { until } => {
                if click || skip || e.frame >= until {
                    self.resume();
                }
            }
            Mode::WaitChannel { channel, skippable } => {
                if !e.playing(channel) || skip || (skippable && click) {
                    self.resume();
                }
            }
            Mode::Click => {
                if click || skip {
                    self.resume();
                }
            }
            Mode::Transition => {
                if e.wipe.as_ref().is_none_or(|w| w.done(e.frame)) {
                    e.wipe = None;
                    self.resume();
                }
            }
            Mode::Map { .. } => {
                if e.wipe.as_ref().is_some_and(|w| w.done(e.frame)) {
                    e.wipe = None;
                }
            }
            Mode::Title { target, pause } => {
                if e.wipe.as_ref().is_some_and(|w| w.done(e.frame)) {
                    e.wipe = None;
                } else if e.wipe.is_none() && pause > 0 {
                    e.mode = Mode::Title {
                        target,
                        pause: pause - 1,
                    };
                }
            }
            Mode::Running | Mode::Choice { .. } | Mode::Select3 { .. } | Mode::Paused => {}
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
                Stop::Halt if self.engine.replaying => {
                    self.engine.replay_end = Some(ReplayEnd::Halt);
                    self.engine.end_replay();
                }
                Stop::Halt => {
                    // FUN_00436500: silence, a black screen, start.obj.
                    self.engine.keep_flags(&self.vm);
                    let e = &mut self.engine;
                    e.stop_all();
                    e.music = None;
                    e.sound = None;
                    e.message = None;
                    e.stage = Stage::default();
                    e.present(None);
                    self.vm.restart();
                }
            }
        }
    }

    /// Moves the mouth of the speaker while their voice plays.
    fn move_mouths(&mut self) {
        let e = &mut self.engine;
        if e.mouths.is_empty() || !e.frame.is_multiple_of(MOUTH_PERIOD) {
            return;
        }
        let peak = (e.mixer.as_ref())
            .filter(|_| !e.skipping)
            .and_then(|m| m.peak(CHANNEL_VOICE, MOUTH_WINDOW));
        e.mouth = mouth_frame(peak, &mut e.mouth_step);
    }

    fn draw(&mut self, canvas: &mut Canvas) {
        let e = &mut self.engine;
        if let (Mode::Snow, Some((snow, art, ..))) = (&e.mode, &e.snow) {
            snow.draw(canvas, &e.shown_canvas, art);
            return;
        }
        if e.wipe.is_none()
            && let Mode::Choice {
                items,
                kinds,
                layout,
                hover,
                ..
            } = &e.mode
        {
            canvas.blend_from(&e.shown_canvas, 255);
            let bar = e.assets.picture("SELH.CHD");
            choice::draw(
                canvas,
                &mut e.fonts,
                bar.as_ref(),
                &e.ini,
                layout,
                items,
                kinds,
                *hover,
                &Look::new(&e.player),
            );
            return;
        }
        match &e.wipe {
            Some(w) => w.draw(&e.shown_canvas, canvas, e.frame),
            None => {
                canvas.blend_from(&e.shown_canvas, 255);
                for m in &e.mouths {
                    m.draw(canvas, e.text_mode, e.mouth);
                }
                if let Mode::Select3 { hover: Some(h), .. } = e.mode
                    && let Some(p) =
                        (e.select_art.clone().flatten()).and_then(|a| a.items[h].clone())
                {
                    canvas.draw(&p.sprite, p.x, p.y, 255);
                }
            }
        }
        if !e.window_shown || e.wipe.is_some() {
            return;
        }
        let Some(skin) = &e.skin else { return };
        let look = Look::new(&e.player);
        if let Some(m) = &e.message {
            m.draw(canvas, &mut e.fonts, skin, e.auto, e.hover, &look);
        }
    }

    fn save_file(&self) -> SaveFile {
        let e = &self.engine;
        SaveFile {
            version: SAVE_VERSION,
            vm: self.vm.snapshot(),
            stage: e.stage.clone(),
            shown: e.shown.clone(),
            music: e.music,
            sound: e.sound.clone(),
            text_mode: e.text_mode,
            speaker: e.speaker.clone(),
            chapter: e.chapter.clone(),
            history: e.history.clone(),
        }
    }

    /// Input while the history screen is open.
    fn history_input(&mut self, frame: &Frame<'_>) {
        use history::Action;
        let e = &mut self.engine;
        let Some((view, lines)) = e.history_view.as_mut() else {
            return;
        };
        let mut actions = Vec::new();
        for event in frame.input {
            if let Some(drag) = &mut view.drag {
                // The drag follows the pointer; the next click or key ends
                // it and does nothing else.
                match event {
                    InputEvent::MouseMove { x, y } => drag.pointer = (*x, *y),
                    InputEvent::MouseDown { .. }
                    | InputEvent::Wheel(_)
                    | InputEvent::KeyDown(_) => view.drag = None,
                    _ => {}
                }
                continue;
            }
            let action = match event {
                InputEvent::MouseMove { x, y } => {
                    view.hover = e.history_art.as_ref().and_then(|a| a.button_at(*x, *y));
                    None
                }
                InputEvent::MouseDown {
                    button: MouseButton::Middle,
                    x,
                    y,
                } => {
                    view.drag = Some(history::Drag::new((*x, *y)));
                    None
                }
                InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => match e.history_art.as_ref().and_then(|a| a.button_at(*x, *y)) {
                    Some(b) => Some(b.action()),
                    None => view.entry_at(&mut e.fonts, &e.ini, lines, *y).map(|i| {
                        if i == view.at {
                            Action::Voice
                        } else {
                            Action::Show(i)
                        }
                    }),
                },
                InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                } => Some(Action::Close),
                InputEvent::Wheel(n) if *n > 0 => Some(Action::Move(-1)),
                InputEvent::Wheel(n) if *n < 0 => Some(Action::Move(1)),
                InputEvent::KeyDown(Key::Up) => Some(Action::Move(-1)),
                InputEvent::KeyDown(Key::Down) => Some(Action::Move(1)),
                InputEvent::KeyDown(Key::PageUp | Key::Left) => Some(Action::Move(-4)),
                InputEvent::KeyDown(Key::PageDown | Key::Right) => Some(Action::Move(4)),
                InputEvent::KeyDown(Key::Enter) => Some(Action::Voice),
                InputEvent::KeyDown(Key::Escape | Key::Backspace | Key::Space) => {
                    Some(Action::Close)
                }
                _ => None,
            };
            actions.extend(action);
        }
        if let Some(drag) = &mut view.drag
            && let Some(n) = drag.tick(1000 / FPS as u64)
        {
            actions.push(Action::Move(n));
        }
        for action in actions {
            let Some((view, lines)) = e.history_view.as_mut() else {
                return;
            };
            match action {
                Action::Move(n) => {
                    if !view.step(n, lines.len()) {
                        e.history_view = None;
                    }
                }
                Action::Show(i) => view.at = i,
                Action::Voice => {
                    if let Some(voice) = lines.get(view.at).and_then(|l| l.voice.clone()) {
                        let clip = e.assets.voice(&voice);
                        e.play(CHANNEL_VOICE, clip);
                    }
                }
                Action::Close => e.history_view = None,
            }
        }
    }

    fn draw_history(&mut self, canvas: &mut Canvas) {
        let e = &mut self.engine;
        let (Some((view, lines)), Some(art)) = (e.history_view.as_mut(), e.history_art.as_ref())
        else {
            return;
        };
        view.draw(canvas, &e.shown_canvas, &mut e.fonts, &e.ini, lines, art);
    }

    /// The gallery's pictures, listed from the pack the first time.
    fn gallery_pictures(&mut self) -> &Vec<Vec<String>> {
        self.pictures
            .get_or_insert_with(|| gallery::pictures(&self.engine.assets.picture_names()))
    }

    /// After a replay: the machine as at start-up with the kept flags, and
    /// nothing on the stage.
    fn reset(&mut self) {
        let seed = self.vm.random() as u32;
        self.vm = Machine::new(self.vm.library().clone(), seed);
        for (i, f) in self.vm.flags.iter_mut().enumerate() {
            *f = self.engine.system.flag(i);
        }
        let e = &mut self.engine;
        e.replaying = false;
        e.replay_end = None;
        e.stop_all();
        e.music = None;
        e.sound = None;
        e.message = None;
        e.window_shown = false;
        e.wipe = None;
        e.stage = Stage::default();
        e.shown = Stage::default();
        e.repaint();
        e.chapter.clear();
        e.history.clear();
        e.event = None;
    }

    /// Starts `scene` from the state its save kept.
    fn replay(&mut self, scene: &Scene) -> Result<(), String> {
        let seed = self.vm.random() as u32;
        self.replay_from(
            scene.snapshot(seed),
            scene.stage(),
            scene.track(),
            scene.title.to_string(),
        )
    }

    /// Starts a replay from `vm`, with `stage` shown and `music` playing.
    fn replay_from(
        &mut self,
        vm: Snapshot,
        stage: Stage,
        music: Option<i32>,
        chapter: String,
    ) -> Result<(), String> {
        let save = SaveFile {
            version: SAVE_VERSION,
            vm,
            shown: stage.clone(),
            stage,
            music: music.map(|t| (t, true)),
            sound: None,
            text_mode: 0,
            speaker: String::new(),
            chapter,
            history: Vec::new(),
        };
        self.restore(save)?;
        self.engine.replaying = true;
        Ok(())
    }

    fn restore(&mut self, save: SaveFile) -> Result<(), String> {
        self.vm.restore(&save.vm)?;
        let e = &mut self.engine;
        e.stop_all();
        e.stage = save.stage;
        e.shown = save.shown;
        e.repaint();
        e.wipe = None;
        e.text_mode = save.text_mode;
        e.speaker = save.speaker;
        e.chapter = save.chapter;
        e.history = save.history;
        e.message = None;
        e.window_shown = false;
        e.music = None;
        e.sound = None;
        if let Some((track, looping)) = save.music {
            e.play_music(track, looping);
        }
        if let Some(name) = save.sound {
            e.play_sound(&name, true);
        }
        e.mode = Mode::Running;
        e.event = None;
        Ok(())
    }
}

fn load_fonts(player: &PlayerSettings) -> Result<Fonts, BackendError> {
    let gothic = player
        .game_font
        .load(FontFamily::Gothic)
        .map_err(|e| format!("no font for the game's text: {e}"))?;
    let mincho = player.game_font.load(FontFamily::Mincho).ok();
    Ok(Fonts { gothic, mincho })
}

impl Drop for Game {
    fn drop(&mut self) {
        self.engine.keep_flags(&self.vm);
    }
}

impl Session for Game {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn options(&mut self, language: Language) -> Vec<GameOption> {
        // Mods installed while the game runs show up too.
        if let Some(dir) = &self.mods_dir {
            self.mods = mods::list(dir);
        }
        vec![self.translation_option(language)]
    }

    fn set_option(&mut self, id: &str, value: &str) -> Result<(), String> {
        if id != TRANSLATION_OPTION {
            return Err(format!("no option {id}"));
        }
        let wanted = (!value.is_empty()).then_some(value);
        if let Err(e) = self.use_translation(wanted) {
            self.load_translation();
            return Err(e);
        }
        self.game_options.translation = wanted.map(str::to_string);
        if let Some(dir) = &self.engine.saves_dir
            && let Err(e) = self.game_options.store(dir)
        {
            eprintln!("could not save the game options: {e}");
        }
        Ok(())
    }

    fn caption(&self) -> Option<String> {
        let c = &self.engine.chapter;
        (!c.is_empty()).then(|| c.clone())
    }

    fn resolution(&self) -> (u32, u32) {
        (stage::WIDTH, stage::HEIGHT)
    }

    fn start(&mut self, start: Start) -> Result<(), String> {
        if self.engine.replaying {
            self.reset();
        }
        match start {
            Start::NewGame => {
                self.boot(MAIN);
                Ok(())
            }
            Start::OriginalTitle => {
                self.engine.original_title = true;
                self.boot(START);
                Ok(())
            }
            Start::Scene(id) if id == OPENING || id == ENDING => {
                let script = if id == OPENING {
                    "start.obj"
                } else {
                    "end.obj"
                };
                let seed = self.vm.random() as u32;
                let vm = scenes::from_start(script, seed);
                self.replay_from(vm, Stage::default(), None, String::new())
            }
            Start::Scene(id) => {
                let scene = Scene::find(&id).ok_or_else(|| format!("no scene {id}"))?;
                self.replay(scene)
            }
        }
    }

    fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent {
        self.engine.frame = frame.number;
        if frame.number.is_multiple_of(FLAG_STORE_FRAMES) {
            self.engine.keep_flags(&self.vm);
        }
        if self.engine.mixer.is_none() {
            self.engine.mixer = Some(frame.mixer.clone());
            self.engine.apply_volumes();
            let ducking = self.engine.ini.duck_music;
            frame.mixer.set_ducking(ducking.then_some(Ducking {
                channel: CHANNEL_VOICE,
                hold: DUCK_HOLD_FRAMES,
            }));
            if let Some((track, looping)) = self.engine.music {
                self.engine.play_music(track, looping);
            }
            if let Some(name) = self.engine.sound.clone() {
                self.engine.play_sound(&name, true);
            }
        }
        if self.engine.history_view.is_some() {
            self.history_input(frame);
            self.draw_history(frame.canvas);
            return SessionEvent::Continue;
        }
        self.input(frame);
        self.tick();
        self.run();
        self.move_mouths();
        self.draw(frame.canvas);
        self.engine.event.take().unwrap_or(SessionEvent::Continue)
    }

    fn at_title(&self) -> bool {
        self.on_title()
    }

    fn open_history(&mut self) -> bool {
        let e = &mut self.engine;
        let at_text = matches!(e.mode, Mode::Message | Mode::Choice { .. });
        if !at_text || e.history.is_empty() || e.player.high_contrast {
            return false;
        }
        if e.history_art.is_none() {
            e.history_art = Some(history::Art::load(&mut e.assets));
        }
        let lines: Vec<history::Line> = e
            .history
            .iter()
            .map(|h| history::Line {
                name: h.speaker.as_ref().map(|s| format!("【{s}】")),
                text: h.text.clone(),
                mode: h.mode,
                voice: h.voice.clone(),
            })
            .collect();
        let view = history::View::new(lines.len(), Look::new(&e.player));
        e.history_view = Some((view, lines));
        true
    }

    fn can_save(&self) -> bool {
        matches!(self.engine.mode, Mode::Message | Mode::Choice { .. })
    }

    fn save(&self) -> Result<SaveData, String> {
        let save = self.save_file();
        let excerpt = self
            .engine
            .message
            .as_ref()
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
        self.engine
            .history
            .iter()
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

    fn apply(&mut self, settings: &PlayerSettings) {
        let font_changed = settings.game_font != self.engine.player.game_font;
        let look_changed = Look::new(settings) != Look::new(&self.engine.player);
        self.engine.player = settings.clone();
        self.engine.apply_volumes();
        if font_changed {
            match load_fonts(settings) {
                Ok(fonts) => self.engine.fonts = fonts,
                Err(e) => eprintln!("{e}"),
            }
        }
        if font_changed || look_changed {
            self.engine.apply_look();
        }
    }

    fn silence(&mut self) {
        self.engine.stop_all();
    }

    /// The title menu's picture of a first play (look 0, `title`).
    fn cover(&mut self) -> Option<Arc<Sprite>> {
        self.engine.assets.picture("T00b.EVD").map(|p| p.sprite)
    }

    fn set_auto(&mut self, auto: bool) {
        self.engine.auto = auto;
    }

    fn gallery(&mut self) -> Vec<GalleryEntry> {
        self.gallery_pictures();
        let seen = &self.engine.seen;
        (self.pictures.iter().flatten())
            .map(|variants| GalleryEntry {
                variants: variants.iter().map(|n| seen.seen(n)).collect(),
            })
            .collect()
    }

    fn gallery_thumbnail(&mut self, index: usize) -> Option<Arc<Sprite>> {
        self.gallery_picture(index, 0)
    }

    fn gallery_picture(&mut self, index: usize, variant: usize) -> Option<Arc<Sprite>> {
        let name = self.gallery_pictures().get(index)?.get(variant)?.clone();
        let p = self.engine.assets.picture(&format!("{name}.evd"))?;
        if (p.x, p.y) == (0, 0) && p.sprite.width == stage::WIDTH {
            return Some(p.sprite);
        }
        // Cut to what it covers: put it back on the screen.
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
        let tracks = self
            .tracks
            .get_or_insert_with(|| gallery::tracks(&self.engine.assets.sound_names()));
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
        if self.tracks.is_none() {
            self.tracks();
        }
        let n = *self.tracks.as_ref()?.get(index)?;
        self.engine.assets.sound(&format!("sr{n:03}"), false)
    }

    fn scenes(&mut self) -> Vec<ReplayScene> {
        let library = self.vm.library().clone();
        // The opening first, as in the other games.
        let opening = ReplayScene {
            id: OPENING.into(),
            title: String::new(),
            group: "オープニング".into(),
            unlocked: true,
        };
        let scenes = SCENES.iter().map(|s| ReplayScene {
            id: s.id(),
            title: s.shown_title(&library),
            group: s.group.to_string(),
            unlocked: s
                .first_message(&library)
                .is_some_and(|k| self.engine.read.is_read(k)),
        });
        // The staff roll last, once the game was finished.
        let finished = self.vm.flags[usize::from(TITLE_FINISHED_FLAG)] != 0
            || self.engine.system.flag(usize::from(TITLE_FINISHED_FLAG)) != 0;
        let ending = ReplayScene {
            id: ENDING.into(),
            title: String::new(),
            group: "エンディング".into(),
            unlocked: finished,
        };
        std::iter::once(opening)
            .chain(scenes)
            .chain(std::iter::once(ending))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets_go() {
        assert_eq!(strip_brackets("【神楽】"), "神楽");
    }

    #[test]
    fn immediates_are_signed() {
        assert_eq!(numbers(&[65292, 0x20003]), vec![-244]);
    }

    /// The places of the map as the walkthrough names them, by number
    /// (`main.obj` 4316–4385 names them in its debug labels).
    const PLACE_NAMES: [&str; map::PLACES] = [
        "止の部屋",
        "浅葱と巴の部屋",
        "踊り場",
        "玄関",
        "寝室",
        "リビング",
        "風呂",
        "倉庫",
        "スノーラディッシュ",
        "店の外",
    ];
    /// The heroines in the order of the map's arguments.
    const HEROINE_NAMES: [&str; 5] = ["萌葱", "ありす", "浅葱", "巴", "初花"];

    /// A step of a route of `tests/data/routes.txt`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Step {
        /// The map at this time (minutes since the start of day 1), with
        /// heroine `who` at the place: go there.
        Map {
            time: i32,
            place: usize,
            who: Option<usize>,
        },
        /// A choice: take this item.
        Choose(String),
    }

    /// A route of `tests/data/routes.txt`.
    #[derive(Debug, Default)]
    struct Route {
        name: String,
        steps: Vec<Step>,
        ending: Option<String>,
    }

    /// Minutes since the start of day 1 of `day` (1–3) and `hh:mm`.
    fn minutes(day: &str, clock: &str) -> i32 {
        let day: i32 = day.parse().expect("a day");
        let (h, m) = clock.split_once(':').expect("hh:mm");
        (day - 1) * 1440 + h.parse::<i32>().unwrap() * 60 + m.parse::<i32>().unwrap()
    }

    fn routes() -> Vec<Route> {
        let mut routes: Vec<Route> = Vec::new();
        for line in include_str!("../tests/data/routes.txt").lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            if words[0] == "route" {
                routes.push(Route {
                    name: words[1].to_string(),
                    ..Route::default()
                });
                continue;
            }
            if words[0] == "follow" {
                let from = routes
                    .iter()
                    .find(|r| r.name == words[1])
                    .unwrap_or_else(|| panic!("no route {}", words[1]));
                let until = minutes(words[2], words[3]);
                let end = from
                    .steps
                    .iter()
                    .position(|s| matches!(s, Step::Map { time, .. } if *time == until))
                    .unwrap_or_else(|| panic!("no map at {line}"));
                let end = from.steps[end + 1..]
                    .iter()
                    .position(|s| matches!(s, Step::Map { .. }))
                    .map_or(from.steps.len(), |n| end + 1 + n);
                let steps = from.steps[..end].to_vec();
                routes.last_mut().expect("a route").steps.extend(steps);
                continue;
            }
            let route = routes.last_mut().expect("a line before the first route");
            if let Some(item) = line.strip_prefix('>') {
                route.steps.push(Step::Choose(item.trim().to_string()));
            } else if words[0] == "ending" {
                route.ending = Some(words[1].to_string());
            } else {
                let place = PLACE_NAMES
                    .iter()
                    .position(|p| *p == words[2])
                    .unwrap_or_else(|| panic!("no place {line}"))
                    + 1;
                let who = words.get(3).map(|w| {
                    HEROINE_NAMES
                        .iter()
                        .position(|h| h == w)
                        .unwrap_or_else(|| panic!("no heroine {line}"))
                });
                route.steps.push(Step::Map {
                    time: minutes(words[0], words[1]),
                    place,
                    who,
                });
            }
        }
        routes
    }

    /// `minutes` as the walkthrough writes it.
    fn clock(time: i32) -> String {
        format!(
            "day {} {:02}:{:02}",
            time / 1440 + 1,
            time / 60 % 24,
            time % 60
        )
    }

    /// Plays `route` from a new game with skip held; returns the script
    /// the game ended in, before it went back to `start.obj`.
    fn play_route(dir: &Path, route: &Route) -> String {
        let name = &route.name;
        let mut game = Game::new(dir, "Snow Radish Vacation".into()).unwrap();
        game.engine.player.skip_unread = true;
        game.start(Start::NewGame).unwrap();
        let mut steps = route.steps.iter();
        let mut last = String::new();
        for frame in 0..2_000_000u64 {
            game.engine.frame = frame;
            game.engine.skipping = true;
            let script = game.vm.script_name();
            if script != "start.obj" {
                last = script;
            }
            match &game.engine.mode {
                Mode::Select3 { target, .. } => {
                    let target = *target;
                    game.pick_uniform(0, target);
                }
                Mode::Choice { items, .. } => {
                    let items: Vec<&str> = items.iter().map(|i| i.trim()).collect();
                    let wanted = match steps.next() {
                        Some(Step::Choose(item)) => item,
                        other => panic!(
                            "{name}: the choice {items:?} in {} where the route has {other:?}",
                            game.vm.script_name(),
                        ),
                    };
                    let i = (items.iter().position(|t| t == wanted))
                        .unwrap_or_else(|| panic!("{name}: {wanted:?} is not among {items:?}"));
                    game.pick(i);
                }
                Mode::Map { .. } => {
                    let view = game.engine.map_view().expect("the map on the stage");
                    let (time, place, who) = match steps.next() {
                        Some(Step::Map { time, place, who }) => (*time, *place, *who),
                        other => panic!(
                            "{name}: the map at {} where the route has {other:?}",
                            clock(view.time)
                        ),
                    };
                    let at = PLACE_NAMES[place - 1];
                    assert_eq!(
                        clock(view.time),
                        clock(time),
                        "{name}: the map's time (going to {at})"
                    );
                    assert!(
                        view.enabled(place),
                        "{name}: {at} is not on the map at {}",
                        clock(time)
                    );
                    if let Some(h) = who {
                        assert_eq!(
                            view.heroines[h],
                            place as i32,
                            "{name}: {} is not at {at} at {}",
                            HEROINE_NAMES[h],
                            clock(time)
                        );
                    }
                    game.pick_place(place);
                }
                Mode::Paused => {
                    assert_eq!(
                        game.engine.event.take(),
                        Some(SessionEvent::ToMenu),
                        "{name}: paused in {}",
                        game.vm.script_name()
                    );
                    let left: Vec<_> = steps.collect();
                    assert!(left.is_empty(), "{name}: steps left: {left:?}");
                    return last;
                }
                _ => {}
            }
            game.engine.event = None;
            game.engine.clicked = true;
            game.tick();
            game.run();
        }
        panic!("{name}: no end, in {}", game.vm.script_name());
    }

    /// Plays every route of the walkthrough, each from a new game
    /// (`ADV3_ROUTE` names the only one to play).
    #[test]
    fn the_library_card_shows_the_title() {
        let Some(dir) = std::env::var_os("ADV3_GAME_DIR").map(PathBuf::from) else {
            eprintln!("ADV3_GAME_DIR not set, skipping");
            return;
        };
        let mut game = Game::new(&dir, String::new()).unwrap();
        let cover = game.cover().expect("no cover");
        assert_eq!((cover.width, cover.height), (800, 600));
    }

    #[test]
    fn routes_of_the_walkthrough() {
        let Some(dir) = std::env::var_os("ADV3_GAME_DIR").map(PathBuf::from) else {
            eprintln!("ADV3_GAME_DIR not set, skipping");
            return;
        };
        let only = std::env::var("ADV3_ROUTE").ok();
        for route in routes() {
            if only.as_ref().is_some_and(|o| *o != route.name) {
                continue;
            }
            let ending = play_route(&dir, &route);
            eprintln!("== {}: ended in {ending}", route.name);
            if let Some(wanted) = &route.ending {
                assert_eq!(&ending, wanted, "{}: the ending", route.name);
            }
        }
    }

    /// How a replay went: what ended it, the script it ended in, the
    /// history's length and the choices met.
    #[derive(Debug)]
    struct Replayed {
        end: Option<ReplayEnd>,
        script: String,
        lines: usize,
        choices: Vec<Vec<String>>,
    }

    /// Replays scene `id` with skip held, taking item `pick` of every
    /// choice (the last one if there are fewer), until it goes back to the
    /// menu.
    fn replay_to_end(game: &mut Game, id: &str, pick: usize) -> Replayed {
        game.start(Start::Scene(id.to_string())).unwrap();
        game.engine.replay_end = None;
        let mut choices = Vec::new();
        for frame in 0..200_000u64 {
            game.engine.frame = frame;
            game.engine.skipping = true;
            match &game.engine.mode {
                Mode::Choice { items, .. } => {
                    let i = pick.min(items.len() - 1);
                    choices.push(items.clone());
                    game.pick(i);
                }
                Mode::Paused => {
                    assert_eq!(
                        game.engine.event.take(),
                        Some(SessionEvent::ToMenu),
                        "{id}: paused in {}",
                        game.vm.script_name()
                    );
                    assert!(game.vm.errors.is_empty(), "{id}: {:?}", game.vm.errors);
                    return Replayed {
                        end: game.engine.replay_end,
                        script: game.vm.script_name(),
                        lines: game.engine.history.len(),
                        choices,
                    };
                }
                Mode::Title { .. } | Mode::Map { .. } | Mode::Select3 { .. } => {
                    panic!("{id}: {:?} in {}", game.engine.mode, game.vm.script_name())
                }
                _ => {}
            }
            game.engine.clicked = true;
            game.tick();
            game.run();
        }
        panic!("{id}: no end, in {}", game.vm.script_name());
    }

    /// Every scene of the extras plays to the end of its section (`sys
    /// 1d`, the return to `main.obj`), down every branch of its choices;
    /// the opening to the title menu and the ending to its jump back to
    /// `start.obj`.
    #[test]
    fn every_memory_replays_to_its_end() {
        let Some(dir) = std::env::var_os("ADV3_GAME_DIR").map(PathBuf::from) else {
            eprintln!("ADV3_GAME_DIR not set, skipping");
            return;
        };
        let mut game = Game::new(&dir, "Snow Radish Vacation".into()).unwrap();
        game.engine.player.skip_unread = true;
        let mut branches = 0;
        for scene in SCENES {
            let id = scene.id();
            let first = replay_to_end(&mut game, &id, 0);
            let most = first.choices.iter().map(Vec::len).max().unwrap_or(1);
            let mut runs = vec![first];
            for pick in 1..most {
                runs.push(replay_to_end(&mut game, &id, pick));
            }
            for (pick, r) in runs.iter().enumerate() {
                eprintln!("{id} {} {} (item {pick}): {r:?}", scene.script, scene.title);
                assert_eq!(r.end, Some(ReplayEnd::Sys(0x1d)), "{id} item {pick}");
                assert_eq!(r.script, scene.script, "{id} item {pick}");
                assert!(r.lines > 10, "{id} item {pick}: {} lines", r.lines);
            }
            branches += runs.len();
        }
        assert_eq!(SCENES.len(), 22);
        // 萌葱ビデオ asks one question of two answers.
        assert_eq!(branches, 23);
        // The install's Char04_Cg and Char05_Cg are 1: `lib.obj` takes
        // 萌葱's and 浅葱's H events, as the original does.
        for event in ["EV04", "EV07", "EV11"] {
            assert!(game.engine.seen.seen(&format!("{event}HNa")), "{event}");
            assert!(!game.engine.seen.seen(&format!("{event}NNa")), "{event}");
        }

        let opening = replay_to_end(&mut game, OPENING, 0);
        assert_eq!(opening.end, Some(ReplayEnd::Sys(0xd5)), "{opening:?}");
        assert_eq!(opening.script, "start.obj");
        let ending = replay_to_end(&mut game, ENDING, 0);
        assert_eq!(ending.end, Some(ReplayEnd::Sys(0x10)), "{ending:?}");
        assert_eq!(ending.script, "end.obj");
        assert!(game.engine.unknown.is_empty(), "{:?}", game.engine.unknown);
    }
}
