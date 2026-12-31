//! The universal interface around every game.
//!
//! [`Shell`] is the [`App`] the frontends run. It is laid out in
//! [`ui::WIDTH`] × [`ui::HEIGHT`] interface pixels and drawn at the size
//! of the canvas it is given (see [`ui::Surface`]); it shows the game's
//! own screen scaled to
//! fit (with bands at the sides when the aspect ratios differ) and owns
//! everything that is not the game itself: the main menu, the pause menu,
//! saving and loading, the history, the settings and the extras (CG
//! gallery, music room, scene replay). The game is a [`Session`]
//! provided by its backend.
//!
//! In a game, Escape or the right mouse button open the pause menu; F2
//! saves, F3 loads, F4 opens the settings and the wheel (up) or Page Up
//! open the history.
//!
//! The game's own options (the hero's name) are text fields: while one
//! is being typed into, [`Shell::text_input`] tells the frontend to send
//! text and input method events.

mod extras;
mod library;
mod options;

pub use extras::MUSIC_CHANNEL;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::app::{App, Flow, Frame, InputEvent, Key, MouseButton};
use crate::audio::Mixer;
use crate::gfx::{Canvas, Color, Sprite};
use crate::lang::{Language, Strings};
use crate::library::Library;
use crate::saves::{QUICK, SLOTS, SlotSummary, Slots};
use crate::session::{HistoryEntry, OriginalSave, Pointer, Session, SessionEvent, Start};
use crate::settings::{GameSettings, MAX_LEVEL, MAX_STEP, Outline, Settings, StartScreen, Upscale};
use crate::text::{Font, FontChoice, FontFamily, TextStyle};
use crate::ui::{self, Rect, State, theme};
use crate::upscale::Upscaler;
use crate::{GameInfo, Launcher};

/// Where the shell keeps its files.
#[derive(Debug, Clone, Default)]
pub struct ShellOptions {
    /// Folder of `settings.json` and `lang/`; `None` keeps settings in
    /// memory only.
    pub data_dir: Option<PathBuf>,
    /// The game's save folder; `None` disables saving.
    pub saves: Option<PathBuf>,
    /// A font file chosen on the command line: it replaces both font
    /// settings.
    pub font_file: Option<PathBuf>,
}

/// A change of the window the shell asks the frontend for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowRequest {
    pub fullscreen: bool,
}

/// Loads the interface font: `path` if given, else an installed
/// Japanese gothic font (game texts in the history are Japanese).
pub fn load_font(path: Option<&Path>) -> Result<Font, String> {
    match path {
        Some(path) => Font::load(path, 0),
        None => FontChoice::default().load(FontFamily::Gothic),
    }
}

const MENU_ITEMS: [&str; 7] = [
    "menu.start",
    "menu.load",
    "menu.extras",
    "menu.settings",
    "menu.library",
    "menu.about",
    "menu.quit",
];
const PAUSE_ITEMS: [&str; 10] = [
    "pause.resume",
    "pause.save",
    "pause.load",
    "pause.history",
    "pause.auto",
    "pause.settings",
    "pause.extras",
    "pause.menu",
    "pause.library",
    "pause.quit",
];
/// Settings tabs; the last one, the game's options, only for a game
/// that has some.
const TABS: [&str; 5] = [
    "settings.tab.system",
    "settings.tab.sound",
    "settings.tab.screen",
    "settings.tab.reading",
    "settings.tab.game",
];

/// One setting row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Setting {
    Language,
    Start,
    Fullscreen,
    Upscale,
    CleanMovies,
    UnlockAll,
    Master,
    Music,
    Sound,
    Voice,
    CleanAudio,
    TextSpeed,
    Window,
    Font,
    GameFont,
    TextSize,
    LineSpacing,
    Outline,
    HighContrast,
    AutoSpeed,
    WaitVoice,
    KeepVoice,
    SkipUnread,
}

impl Setting {
    fn tab(tab: usize) -> &'static [Setting] {
        match tab {
            0 => &[
                Setting::Language,
                Setting::Font,
                Setting::Start,
                Setting::Fullscreen,
                Setting::Upscale,
                Setting::CleanMovies,
                Setting::UnlockAll,
            ],
            1 => &[
                Setting::Master,
                Setting::Music,
                Setting::Sound,
                Setting::Voice,
                Setting::CleanAudio,
            ],
            2 => &[
                Setting::GameFont,
                Setting::TextSize,
                Setting::LineSpacing,
                Setting::Outline,
                Setting::HighContrast,
                Setting::Window,
            ],
            _ => &[
                Setting::TextSpeed,
                Setting::AutoSpeed,
                Setting::WaitVoice,
                Setting::KeepVoice,
                Setting::SkipUnread,
            ],
        }
    }

    /// Highest value of a level setting.
    fn max(self) -> u8 {
        match self {
            Setting::TextSize | Setting::LineSpacing => MAX_STEP,
            _ => MAX_LEVEL,
        }
    }

    /// Value of an on/off setting.
    fn toggle(self, s: &mut Settings) -> Option<&mut bool> {
        Some(match self {
            Setting::Fullscreen => &mut s.fullscreen,
            Setting::UnlockAll => &mut s.unlock_all,
            Setting::CleanMovies => &mut s.clean_movies,
            Setting::CleanAudio => &mut s.clean_audio,
            Setting::HighContrast => &mut s.high_contrast,
            Setting::WaitVoice => &mut s.wait_voice,
            Setting::KeepVoice => &mut s.keep_voice,
            Setting::SkipUnread => &mut s.skip_unread,
            _ => return None,
        })
    }

    fn key(self) -> &'static str {
        match self {
            Setting::Language => "settings.language",
            Setting::Start => "settings.start",
            Setting::Fullscreen => "settings.fullscreen",
            Setting::Upscale => "settings.upscale",
            Setting::CleanMovies => "settings.clean_movies",
            Setting::UnlockAll => "settings.unlock_all",
            Setting::Master => "settings.master",
            Setting::Music => "settings.music",
            Setting::Sound => "settings.sound",
            Setting::Voice => "settings.voice",
            Setting::CleanAudio => "settings.clean_audio",
            Setting::TextSpeed => "settings.text_speed",
            Setting::Window => "settings.window",
            Setting::Font => "settings.font",
            Setting::GameFont => "settings.game_font",
            Setting::TextSize => "settings.text_size",
            Setting::LineSpacing => "settings.line_spacing",
            Setting::Outline => "settings.outline",
            Setting::HighContrast => "settings.high_contrast",
            Setting::AutoSpeed => "settings.auto_speed",
            Setting::WaitVoice => "settings.wait_voice",
            Setting::KeepVoice => "settings.keep_voice",
            Setting::SkipUnread => "settings.skip_unread",
        }
    }

    fn level(self, s: &mut Settings) -> Option<&mut u8> {
        Some(match self {
            Setting::Master => &mut s.master,
            Setting::Music => &mut s.music,
            Setting::Sound => &mut s.sound,
            Setting::Voice => &mut s.voice,
            Setting::TextSpeed => &mut s.text_speed,
            Setting::Window => &mut s.window,
            Setting::TextSize => &mut s.text_size,
            Setting::LineSpacing => &mut s.line_spacing,
            Setting::AutoSpeed => &mut s.auto_speed,
            _ => return None,
        })
    }

    /// Steps a choice or toggle forwards or backwards.
    fn cycle(self, s: &mut Settings, forward: bool) {
        match self {
            Setting::Language => {
                let all = Language::ALL;
                let i = all.iter().position(|&l| l == s.language).unwrap_or(0);
                let n = all.len();
                s.language = all[if forward {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                }];
            }
            Setting::Start => {
                s.start = match s.start {
                    StartScreen::Universal => StartScreen::Original,
                    StartScreen::Original => StartScreen::Universal,
                }
            }
            Setting::Font | Setting::GameFont => {
                let font = if self == Setting::Font {
                    &mut s.font
                } else {
                    &mut s.game_font
                };
                let all = FontChoice::installed();
                let i = all.iter().position(|f| f == font).unwrap_or(0);
                let n = all.len();
                *font = all[if forward {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                }];
            }
            Setting::Outline => {
                const ALL: [Outline; 3] = [Outline::Off, Outline::Shadow, Outline::Outline];
                let i = ALL.iter().position(|&o| o == s.outline).unwrap_or(1);
                s.outline = ALL[if forward { (i + 1) % 3 } else { (i + 2) % 3 }];
            }
            Setting::Upscale => {
                const ALL: [Upscale; 3] = [Upscale::Off, Upscale::Smooth, Upscale::Sharp];
                let i = ALL.iter().position(|&u| u == s.upscale).unwrap_or(0);
                s.upscale = ALL[if forward { (i + 1) % 3 } else { (i + 2) % 3 }];
            }
            other => {
                let max = other.max();
                if let Some(on) = other.toggle(s) {
                    *on = !*on;
                } else if let Some(level) = other.level(s) {
                    *level = if forward {
                        (*level + 1).min(max)
                    } else {
                        level.saturating_sub(1)
                    };
                }
            }
        }
    }
}

/// History rows, laid out once when the screen opens.
#[derive(Debug, Clone)]
struct HistoryRow {
    entry: usize,
    text: String,
    speaker: bool,
    /// The first text row of an entry (marked when it has a voice).
    first: bool,
    /// Space above the row.
    gap: i32,
}

enum Screen {
    MainMenu {
        focus: Option<usize>,
    },
    Pause {
        focus: Option<usize>,
    },
    Slots {
        saving: bool,
        list: Vec<Option<SlotSummary>>,
        focus: Option<usize>,
        error: Option<String>,
        /// Opened by the game itself (its title's load option).
        requested: bool,
        /// The original program's saves, offered when loading.
        originals: Vec<OriginalSave>,
    },
    /// The saves of the original program.
    Originals {
        list: Vec<OriginalSave>,
        page: usize,
        focus: Option<usize>,
        error: Option<String>,
    },
    /// Asks before going back to the last choice.
    ConfirmChoice {
        focus: Option<usize>,
    },
    History {
        entries: Vec<HistoryEntry>,
        rows: Vec<HistoryRow>,
        /// First row shown.
        scroll: usize,
        /// Text size and row height, from the text settings.
        size: f32,
        row: i32,
    },
    Settings {
        tab: usize,
        focus: Option<usize>,
    },
    Extras(extras::Extras),
    Viewer(extras::Viewer),
    Library(library::LibraryScreen),
    Picker(library::Picker),
    Options(options::OptionsScreen),
    /// What VNRevival is, its author and license.
    About {
        focus: Option<usize>,
    },
}

/// What a screen asks for after its input.
enum Action {
    Push(Screen),
    /// Close the top screen.
    Close,
    Start(Start),
    Save(usize),
    Load(usize),
    /// Load a save of the original program, by its id.
    LoadOriginal(u32),
    /// Leave the game for the main menu.
    ToMenu,
    /// Leave a scene for the game's own scene list.
    LeaveScene,
    /// Go back to the last choice of the game.
    ChooseAgain,
    /// Go on from an entry of the history.
    ResumeFrom(usize),
    /// Replace the top screen.
    Replace(Screen),
    /// Leave the game for the library.
    ChangeGame,
    /// Open a game of the library.
    OpenGame(PathBuf),
    Quit,
}

/// The session when no game is open (the library is on screen).
struct NoGame;

impl Session for NoGame {
    fn title(&self) -> String {
        "VNRevival".into()
    }

    fn resolution(&self) -> (u32, u32) {
        (800, 600)
    }

    fn start(&mut self, _start: Start) -> Result<(), String> {
        Err("no game is open".into())
    }

    fn update(&mut self, _frame: &mut Frame<'_>) -> SessionEvent {
        SessionEvent::ToMenu
    }

    fn can_save(&self) -> bool {
        false
    }

    fn save(&self) -> Result<crate::session::SaveData, String> {
        Err("no game is open".into())
    }

    fn load(&mut self, _data: &crate::session::SaveData) -> Result<(), String> {
        Err("no game is open".into())
    }
}

/// The universal interface: see the [module docs](self).
pub struct Shell {
    session: Box<dyn Session>,
    game: Canvas,
    /// Frames the game has run (it stands still under the menus).
    game_frame: u64,
    /// The frontend can show the game's screen itself, upscaled (see
    /// [`Shell::game_layer`]).
    layer_support: bool,
    /// The next frame leaves the canvas as it is (see
    /// [`Shell::skip_drawing`]).
    skip_draw: bool,
    /// The game's screen at its size in the interface canvas.
    game_view: Upscaler,
    /// `game_view` darkened for the menus over it; `None` when out of
    /// date.
    dimmed: Option<Vec<u8>>,
    started: bool,
    /// Whether a game is in progress (else the main menu is the base).
    in_game: bool,
    font: Font,
    settings: Settings,
    data_dir: Option<PathBuf>,
    strings: Strings,
    slots: Option<Slots>,
    screens: Vec<Screen>,
    mouse: (i32, i32),
    mixer: Option<Mixer>,
    window: Option<WindowRequest>,
    quit: bool,
    /// Whether the game has any extras.
    extras: bool,
    /// Extras thumbnails loaded so far.
    thumbs: HashMap<extras::ThumbKey, Option<Arc<Sprite>>>,
    /// A scene of the extras is being replayed.
    replaying: bool,
    /// The game is in progress but a screen covers it.
    frozen: bool,
    /// Ctrl was released while the game was not getting the input (a
    /// screen covered it); it gets the release when it runs again, or it
    /// would go on skipping.
    ctrl_released: bool,
    /// The font file from the command line.
    font_file: Option<PathBuf>,
    /// Font of the game text in the history and the settings preview
    /// (`None`: it could not be loaded, the interface font is used).
    game_font: Option<Font>,
    /// Auto mode is on.
    auto: bool,
    /// Finds and opens games for the library, when there is one.
    launcher: Option<Box<dyn Launcher>>,
    library: Library,
    /// Install folder of the open game, when it came from the launcher.
    game_root: Option<PathBuf>,
    /// Whether the game has options of its own.
    has_options: bool,
}

/// History layout.
const HISTORY_PANEL: Rect = Rect::new(140, 40, 1000, 640);
/// History text size for the default game text size (22).
const HISTORY_SIZE: f32 = 20.0;
const HISTORY_GAP: i32 = 12;
const HISTORY_TOP: i32 = HISTORY_PANEL.y + 80;
const HISTORY_BOTTOM: i32 = HISTORY_PANEL.y + 640 - 50;

impl Shell {
    pub fn new(session: Box<dyn Session>, font: Font, options: ShellOptions) -> Self {
        let mut font = font;
        let mut settings: Settings = options
            .data_dir
            .as_ref()
            .map(|d| Settings::load(&d.join("settings.json")))
            .unwrap_or_default();
        settings.unlock_all =
            (options.saves.as_deref()).is_some_and(|d| GameSettings::load(d).unlock_all);
        if options.font_file.is_none() && settings.font != FontChoice::default() {
            match settings.font.load(FontFamily::Gothic) {
                Ok(chosen) => font = chosen,
                Err(e) => eprintln!("{e}"),
            }
        }
        let game_font = match &options.font_file {
            Some(path) => Font::load(path, 0),
            None => settings.game_font.load(FontFamily::Gothic),
        };
        let game_font = game_font.map_err(|e| eprintln!("{e}")).ok();
        let lang_dir = options.data_dir.as_ref().map(|d| d.join("lang"));
        let strings = Strings::new(settings.language, lang_dir.as_deref());
        let (w, h) = session.resolution();
        let mut session = session;
        // The shell draws the game's text itself, at its real size.
        session.set_overlay(true);
        let extras = !(session.gallery().is_empty()
            && session.tracks().is_empty()
            && session.scenes().is_empty());
        let has_options = !session.options(settings.language).is_empty();
        Self {
            session,
            extras,
            has_options,
            thumbs: HashMap::new(),
            replaying: false,
            frozen: false,
            ctrl_released: false,
            font_file: options.font_file.clone(),
            game_font,
            auto: false,
            launcher: None,
            library: Library::open(options.data_dir.clone()),
            game_root: None,
            game: Canvas::new(w, h),
            game_frame: 0,
            layer_support: false,
            skip_draw: false,
            game_view: Upscaler::new(),
            dimmed: None,
            started: false,
            in_game: false,
            font,
            window: settings
                .fullscreen
                .then_some(WindowRequest { fullscreen: true }),
            settings,
            data_dir: options.data_dir,
            strings,
            slots: options.saves.map(Slots::new),
            screens: Vec::new(),
            mouse: (0, 0),
            mixer: None,
            quit: false,
        }
    }

    /// The launcher alone: the library of games is the first screen.
    pub fn launcher(launcher: Box<dyn Launcher>, font: Font, options: ShellOptions) -> Self {
        let mut shell = Self::new(Box::new(NoGame), font, options);
        shell.launcher = Some(launcher);
        shell.started = true;
        shell.fill_covers();
        shell.screens = vec![shell.library_screen()];
        shell
    }

    /// Stores the covers the library is missing (games added before their
    /// backend had one), opening each such game without starting it.
    fn fill_covers(&mut self) {
        let Some(launcher) = &self.launcher else {
            return;
        };
        for game in self.library.games() {
            if self
                .library
                .cover_path(&game.root)
                .is_none_or(|p| p.is_file())
            {
                continue;
            }
            let Ok(Some(info)) = launcher.detect(&game.root) else {
                continue;
            };
            let Some(cover) = launcher.open(&info).ok().and_then(|mut s| s.cover()) else {
                continue;
            };
            if let Err(e) = self.library.save_cover(&game.root, &cover) {
                eprintln!("could not save the cover: {e}");
            }
        }
    }

    /// Gives a shell opened on a game the launcher, so that "Change game"
    /// works; the game is added to the library.
    pub fn attach_launcher(&mut self, launcher: Box<dyn Launcher>, game: &GameInfo) {
        self.launcher = Some(launcher);
        self.library.add(game);
        self.library.touch(&game.root);
        if self.library.last_folder().is_none()
            && let Some(parent) = game.root.parent()
        {
            self.library.set_last_folder(parent);
        }
        self.game_root = Some(game.root.clone());
        self.store_cover();
    }

    /// Saves the open game's cover in the library, once.
    fn store_cover(&mut self) {
        let Some(root) = self.game_root.clone() else {
            return;
        };
        if let Some(cover) = self.session.cover()
            && let Err(e) = self.library.save_cover(&root, &cover)
        {
            eprintln!("could not save the cover: {e}");
        }
    }

    /// Opens the game in `root` from the library.
    fn open_game(&mut self, root: &Path) -> Result<(), String> {
        let launcher = self.launcher.as_ref().ok_or("no launcher")?;
        let info = launcher
            .detect(root)?
            .ok_or_else(|| format!("no supported game in {} any more", root.display()))?;
        let session = launcher.open(&info)?;
        self.slots = crate::save_dir(&info).map(Slots::new);
        self.read_game_settings();
        self.set_session(session);
        self.library.touch(root);
        self.game_root = Some(root.to_path_buf());
        self.store_cover();
        self.screens.clear();
        match self.settings.start {
            StartScreen::Original => self.start(Start::OriginalTitle),
            StartScreen::Universal => self.screens.push(Screen::MainMenu { focus: None }),
        }
        Ok(())
    }

    /// Puts `session` in place of the current one, before it starts.
    fn set_session(&mut self, session: Box<dyn Session>) {
        let mut session = session;
        session.set_overlay(true);
        self.extras = !(session.gallery().is_empty()
            && session.tracks().is_empty()
            && session.scenes().is_empty());
        self.has_options = !session.options(self.settings.language).is_empty();
        let (w, h) = session.resolution();
        self.session = session;
        self.game = Canvas::new(w, h);
        self.game_frame = 0;
        self.in_game = false;
        self.replaying = false;
        self.frozen = false;
        self.auto = false;
        self.thumbs.clear();
        // A game that lowers its music under voices turns it on again.
        if let Some(mixer) = &self.mixer {
            mixer.set_ducking(None);
        }
        self.apply_settings();
    }

    /// Closes the game and shows the library.
    fn change_game(&mut self) {
        self.session.silence();
        self.slots = None;
        self.read_game_settings();
        self.set_session(Box::new(NoGame));
        self.game_root = None;
        self.screens = vec![self.library_screen()];
    }

    /// Starts the game at once instead of showing the start screen of
    /// the settings.
    pub fn begin(&mut self, start: Start) {
        self.started = true;
        self.start(start);
    }

    /// A change of the window the frontend should make, once.
    pub fn take_window_request(&mut self) -> Option<WindowRequest> {
        self.window.take()
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Takes the open game's own settings from its save folder.
    fn read_game_settings(&mut self) {
        let game = (self.slots.as_ref()).map(|s| GameSettings::load(s.dir()));
        self.settings.unlock_all = game.is_some_and(|g| g.unlock_all);
    }

    /// The rows of settings tab `tab`. The open game's own settings show
    /// only while a game with a save folder is open.
    fn setting_rows(&self, tab: usize) -> Vec<Setting> {
        let game = self.slots.is_some();
        (Setting::tab(tab).iter().copied())
            .filter(|&s| game || s != Setting::UnlockAll)
            .collect()
    }

    /// Changes the settings (as the settings screen does).
    pub fn set_settings(&mut self, settings: Settings) {
        let unlock_all = self.settings.unlock_all;
        if settings.unlock_all != unlock_all
            && let Some(slots) = &self.slots
        {
            let game = GameSettings {
                unlock_all: settings.unlock_all,
            };
            if let Err(e) = game.store(slots.dir()) {
                eprintln!("could not save the game's settings: {e}");
            }
        }
        let language = self.settings.language;
        let fullscreen = self.settings.fullscreen;
        let (font, game_font) = (self.settings.font, self.settings.game_font);
        self.settings = settings;
        if self.font_file.is_none() {
            if self.settings.font != font {
                match self.settings.font.load(FontFamily::Gothic) {
                    Ok(chosen) => self.font = chosen,
                    Err(e) => eprintln!("{e}"),
                }
            }
            if self.settings.game_font != game_font {
                match self.settings.game_font.load(FontFamily::Gothic) {
                    Ok(chosen) => self.game_font = Some(chosen),
                    Err(e) => eprintln!("{e}"),
                }
            }
        }
        if self.settings.language != language {
            let dir = self.data_dir.as_ref().map(|d| d.join("lang"));
            self.strings = Strings::new(self.settings.language, dir.as_deref());
        }
        if self.settings.fullscreen != fullscreen {
            self.window = Some(WindowRequest {
                fullscreen: self.settings.fullscreen,
            });
        }
        self.apply_settings();
        if let Some(dir) = &self.data_dir {
            let path = dir.join("settings.json");
            if let Err(e) = self.settings.store(&path) {
                eprintln!("could not save settings to {}: {e}", path.display());
            }
        }
    }

    fn apply_settings(&mut self) {
        if let Some(mixer) = &self.mixer {
            mixer.set_master_volume(Settings::volume(self.settings.master));
            mixer.set_clean(self.settings.clean_audio);
        }
        self.session.apply(&self.settings);
    }

    /// Where text is being typed (a field of the game's options), in
    /// interface pixels; `None` when no text is expected. While it is
    /// `Some`, the frontend should send [`InputEvent::Text`] and
    /// [`InputEvent::Composition`] and place the input method's window
    /// near it.
    pub fn text_input(&self) -> Option<Rect> {
        match self.screens.last() {
            Some(Screen::Options(o)) => o.editing_rect(),
            _ => None,
        }
    }

    /// Number of settings tabs.
    fn tab_count(&self) -> usize {
        if self.has_options {
            TABS.len()
        } else {
            options::GAME_TAB
        }
    }

    /// The settings tabs, with `active` selected.
    fn draw_tabs(&mut self, canvas: &mut ui::Surface, active: usize) {
        for (t, key) in TABS.iter().enumerate().take(self.tab_count()) {
            let state = if t == active {
                State::Active
            } else {
                State::of(tab_rect(t).contains(self.mouse), true)
            };
            let text = self.strings.get(key).to_string();
            ui::button(canvas, &mut self.font, tab_rect(t), &text, state);
        }
    }

    /// The settings screen on tab `tab`.
    fn settings_tab(&mut self, tab: usize) -> Screen {
        if tab == options::GAME_TAB {
            self.options_screen(false)
        } else {
            Screen::Settings { tab, focus: None }
        }
    }

    /// Whether the game is running with no menu over it.
    pub fn in_game(&self) -> bool {
        self.in_game && self.screens.is_empty()
    }

    /// The game being played.
    pub fn session(&self) -> &dyn Session {
        self.session.as_ref()
    }

    /// The game being played, to change it.
    pub fn session_mut(&mut self) -> &mut dyn Session {
        self.session.as_mut()
    }

    /// The game's screen, as last drawn.
    pub fn game_canvas(&self) -> &Canvas {
        &self.game
    }

    /// Tells the shell the frontend can show the game's screen as a
    /// layer of its own (see [`Shell::game_layer`]).
    pub fn support_game_layer(&mut self) {
        self.layer_support = true;
    }

    /// The next frame runs without drawing the interface: the frontend
    /// is catching up and only shows the last of the frames it runs.
    pub fn skip_drawing(&mut self) {
        self.skip_draw = true;
    }

    /// The game's screen and where it goes (in interface pixels), when
    /// the frontend should show it under the interface, upscaled with
    /// [`Settings::upscale`]: the interface then leaves that rectangle
    /// transparent (alpha 0) except for what it draws over the game.
    /// `None` while menus are open: they dim the game, which is then
    /// drawn into the interface as usual.
    pub fn game_layer(&self) -> Option<(&Canvas, Rect)> {
        (self.layer_support && self.settings.upscale != Upscale::Off && self.in_game())
            .then(|| (&self.game, self.viewport()))
    }

    /// The game's own mouse pointer, while the game is in front.
    pub fn pointer(&self) -> Option<Arc<Pointer>> {
        self.session.pointer().filter(|_| self.in_game())
    }

    /// Whether the game hides the mouse pointer, while it is in front.
    pub fn hides_pointer(&self) -> bool {
        self.in_game() && self.session.hides_pointer()
    }

    /// Where the game's screen is drawn.
    pub fn viewport(&self) -> Rect {
        let (gw, gh) = (self.game.width().max(1), self.game.height().max(1));
        let scale = f64::min(
            f64::from(ui::WIDTH) / f64::from(gw),
            f64::from(ui::HEIGHT) / f64::from(gh),
        );
        let w = (f64::from(gw) * scale).round() as u32;
        let h = (f64::from(gh) * scale).round() as u32;
        Rect::new(
            (ui::WIDTH as i32 - w as i32) / 2,
            (ui::HEIGHT as i32 - h as i32) / 2,
            w,
            h,
        )
    }

    /// Interface coordinates to game coordinates.
    pub fn to_game(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let v = self.viewport();
        let gx = i64::from(x - v.x) * i64::from(self.game.width()) / i64::from(v.w.max(1));
        let gy = i64::from(y - v.y) * i64::from(self.game.height()) / i64::from(v.h.max(1));
        (gx as i32, gy as i32)
    }

    fn start(&mut self, start: Start) {
        self.session.silence();
        self.replaying = matches!(start, Start::Scene(_));
        match self.session.start(start) {
            Ok(()) => {
                self.in_game = true;
                self.screens.clear();
                self.apply_settings();
            }
            Err(e) => {
                eprintln!("could not start the game: {e}");
                self.back_to_menu();
            }
        }
    }

    fn back_to_menu(&mut self) {
        self.session.silence();
        self.set_auto(false);
        if self.replaying {
            self.end_replay();
            return;
        }
        if self.settings.start == StartScreen::Original && self.in_game {
            // The game's own title is the menu.
            self.start(Start::OriginalTitle);
            return;
        }
        self.in_game = false;
        self.screens = vec![Screen::MainMenu { focus: None }];
    }

    /// Back to the scene list after a replayed scene. With the game's own
    /// title as the start screen, the list opens over that title.
    fn end_replay(&mut self) {
        self.replaying = false;
        self.set_auto(false);
        self.in_game = false;
        self.session.silence();
        if self.settings.start == StartScreen::Original {
            self.start(Start::OriginalTitle);
            if self.in_game {
                let list = self.extras_screen(false, extras::SCENES);
                self.screens.push(list);
            }
            return;
        }
        let list = self.extras_screen(false, extras::SCENES);
        self.screens = vec![Screen::MainMenu { focus: None }, list];
    }

    fn slots_screen(&self, saving: bool, requested: bool) -> Screen {
        let mut list = (self.slots.as_ref()).map_or_else(|| vec![None; SLOTS], Slots::summaries);
        // The quick save is there to load, once there is one.
        let quick = (self.slots.as_ref()).and_then(|slots| slots.summary(QUICK));
        list.extend(quick.filter(|_| !saving).map(Some));
        Screen::Slots {
            saving,
            list,
            focus: None,
            error: self
                .slots
                .is_none()
                .then(|| self.strings.get("slots.disabled").to_string()),
            requested,
            originals: if saving {
                Vec::new()
            } else {
                self.session.original_saves()
            },
        }
    }

    fn history_screen(&mut self) -> Option<Screen> {
        let entries = self.session.history();
        if entries.is_empty() {
            return None;
        }
        let width = HISTORY_PANEL.w as f32 - 120.0;
        let size = (self.settings.text_px() * HISTORY_SIZE / 22.0).round();
        let row = self.settings.line_height(size) as i32 + 3;
        let mut rows = Vec::new();
        for (i, entry) in entries.iter().enumerate() {
            let mut gap = HISTORY_GAP;
            if let Some(speaker) = &entry.speaker {
                rows.push(HistoryRow {
                    entry: i,
                    text: speaker.clone(),
                    speaker: true,
                    first: false,
                    gap,
                });
                gap = 0;
            }
            for (n, line) in self
                .text_font()
                .wrap(&entry.text, size, width)
                .into_iter()
                .enumerate()
            {
                rows.push(HistoryRow {
                    entry: i,
                    text: line,
                    speaker: false,
                    first: n == 0,
                    gap,
                });
                gap = 0;
            }
        }
        let scroll = history_last_page(&rows, row);
        Some(Screen::History {
            entries,
            rows,
            scroll,
            size,
            row,
        })
    }

    fn can_save(&self) -> bool {
        self.in_game && !self.replaying && self.slots.is_some() && self.session.can_save()
    }

    /// Runs one game frame with the input translated to game pixels.
    fn run_game(&mut self, input: &[InputEvent], mixer: &Mixer) {
        let released = std::mem::take(&mut self.ctrl_released);
        let translated: Vec<InputEvent> = released
            .then_some(InputEvent::KeyUp(Key::Control))
            .into_iter()
            .chain(input.iter().cloned())
            .map(|event| match event {
                InputEvent::MouseMove { x, y } => {
                    let (x, y) = self.to_game((x, y));
                    InputEvent::MouseMove { x, y }
                }
                InputEvent::MouseDown { button, x, y } => {
                    let (x, y) = self.to_game((x, y));
                    InputEvent::MouseDown { button, x, y }
                }
                InputEvent::MouseUp { button, x, y } => {
                    let (x, y) = self.to_game((x, y));
                    InputEvent::MouseUp { button, x, y }
                }
                other => other,
            })
            .collect();
        let mut frame = Frame {
            number: self.game_frame,
            input: &translated,
            canvas: &mut self.game,
            mixer,
        };
        let event = self.session.update(&mut frame);
        self.game_frame += 1;
        if let Some(settings) = self.session.changed_settings() {
            self.set_settings(settings);
        }
        match event {
            SessionEvent::Continue => {}
            SessionEvent::ToMenu if self.replaying => self.end_replay(),
            SessionEvent::ToMenu => {
                self.in_game = false;
                self.session.silence();
                if self.settings.start == StartScreen::Original {
                    // The game's own title is the menu.
                    self.start(Start::OriginalTitle);
                    if self.in_game {
                        return;
                    }
                }
                self.screens = vec![Screen::MainMenu { focus: None }];
            }
            SessionEvent::Exit if self.launcher.is_some() => self.change_game(),
            SessionEvent::Exit => self.quit = true,
            SessionEvent::OpenLoad => {
                let screen = self.slots_screen(false, true);
                self.screens.push(screen);
            }
            SessionEvent::OpenExtras if self.extras => {
                let screen = self.extras_screen(true, extras::GALLERY);
                self.screens.push(screen);
            }
            SessionEvent::OpenExtras => self.session.dismissed(),
            SessionEvent::AskOptions if self.has_options && !self.replaying => {
                let screen = self.options_screen(true);
                self.screens.push(screen);
            }
            SessionEvent::AskOptions => self.session.dismissed(),
            SessionEvent::ToggleAuto => self.set_auto(!self.auto),
            SessionEvent::OpenSave if self.can_save() => {
                let screen = self.slots_screen(true, true);
                self.screens.push(screen);
            }
            SessionEvent::OpenSave => self.session.dismissed(),
            SessionEvent::OpenSettings => self.screens.push(Screen::Settings {
                tab: 0,
                focus: None,
            }),
            SessionEvent::OpenHistory => {
                if !self.session.open_history()
                    && let Some(screen) = self.history_screen()
                {
                    self.screens.push(screen);
                }
            }
            SessionEvent::QuickSave => {
                if self.can_save()
                    && let Some(slots) = &self.slots
                {
                    let result = self
                        .session
                        .save()
                        .and_then(|data| slots.write(QUICK, &data).map_err(|e| e.to_string()));
                    if let Err(e) = result {
                        eprintln!("quick save: {e}");
                    }
                }
            }
            SessionEvent::QuickLoad => {
                if self.replaying {
                    return;
                }
                if let Some(slots) = &self.slots {
                    match slots.read(QUICK) {
                        Ok(Some(data)) => {
                            self.session.silence();
                            match self.session.load(&data) {
                                Ok(()) => self.apply_settings(),
                                Err(e) => eprintln!("quick load: {e}"),
                            }
                        }
                        Ok(None) => {}
                        Err(e) => eprintln!("quick load: {e}"),
                    }
                }
            }
            SessionEvent::Quit => self.quit = true,
        }
    }

    /// Remembers whether Ctrl ends up released in input the game does not
    /// get.
    fn note_ctrl(&mut self, input: &[InputEvent]) {
        for event in input {
            match event {
                InputEvent::KeyUp(Key::Control) => self.ctrl_released = true,
                InputEvent::KeyDown(Key::Control) => self.ctrl_released = false,
                _ => {}
            }
        }
    }

    /// Shortcuts while playing; `true` if one was taken.
    fn game_shortcuts(&mut self, input: &[InputEvent]) -> bool {
        for event in input {
            let screen = match event {
                InputEvent::KeyDown(Key::Escape)
                | InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                } => Some(Screen::Pause { focus: None }),
                InputEvent::KeyDown(Key::F(2)) if self.can_save() => {
                    Some(self.slots_screen(true, false))
                }
                InputEvent::KeyDown(Key::F(3)) => Some(self.slots_screen(false, false)),
                InputEvent::KeyDown(Key::F(4)) => Some(Screen::Settings {
                    tab: 0,
                    focus: None,
                }),
                InputEvent::Wheel(1..) | InputEvent::KeyDown(Key::PageUp)
                    if self.session.can_save() =>
                {
                    if self.session.open_history() {
                        return true;
                    }
                    self.history_screen()
                }
                InputEvent::KeyDown(Key::Char('a')) => {
                    self.set_auto(!self.auto);
                    None
                }
                _ => None,
            };
            if let Some(screen) = screen {
                self.screens.push(screen);
                return true;
            }
        }
        false
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Push(screen) => self.screens.push(screen),
            Action::Close => {
                match self.screens.pop() {
                    Some(Screen::Slots {
                        requested: true, ..
                    }) => self.session.dismissed(),
                    Some(Screen::Extras(ex)) if ex.requested => self.session.dismissed(),
                    Some(Screen::Options(o)) if o.asked => self.session.dismissed(),
                    _ => {}
                }
                if self.screens.is_empty() && !self.in_game {
                    self.screens.push(Screen::MainMenu { focus: None });
                }
            }
            Action::Start(start) => self.start(start),
            Action::Save(slot) => {
                let result = match (&self.slots, self.session.save()) {
                    (Some(slots), Ok(data)) => slots.write(slot, &data).map_err(|e| e.to_string()),
                    (None, _) => Err(self.strings.get("slots.disabled").to_string()),
                    (_, Err(e)) => Err(e),
                };
                self.finish_slot(result, false);
            }
            Action::Load(slot) => {
                let result = match &self.slots {
                    Some(slots) => match slots.read(slot) {
                        Ok(Some(data)) => {
                            self.session.silence();
                            self.session.load(&data)
                        }
                        Ok(None) => Err(self.strings.get("slots.empty").to_string()),
                        Err(e) => Err(e.to_string()),
                    },
                    None => Err(self.strings.get("slots.disabled").to_string()),
                };
                self.finish_slot(result, true);
            }
            Action::LoadOriginal(id) => {
                self.session.silence();
                let result = self.session.load_original(id);
                self.finish_slot(result, true);
            }
            Action::ToMenu => self.back_to_menu(),
            Action::LeaveScene => {
                self.screens.pop();
                self.set_auto(false);
                self.session.leave_scene();
            }
            Action::ChooseAgain => {
                // The question.
                self.screens.pop();
                let result = self.session.choose_again();
                self.went_back(result);
            }
            Action::ResumeFrom(entry) => {
                let result = self.session.resume_from(entry);
                self.went_back(result);
            }
            Action::Replace(screen) => {
                self.screens.pop();
                self.screens.push(screen);
            }
            Action::ChangeGame => self.change_game(),
            Action::OpenGame(root) => {
                if let Err(e) = self.open_game(&root)
                    && let Some(Screen::Library(lib)) = self.screens.last_mut()
                {
                    lib.error = Some(e);
                }
            }
            Action::Quit => self.quit = true,
        }
    }

    /// The game went back to an earlier point: it goes on from there.
    fn went_back(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.screens.clear();
                self.set_auto(false);
            }
            Err(e) => eprintln!("could not go back: {e}"),
        }
    }

    fn finish_slot(&mut self, result: Result<(), String>, loading: bool) {
        match result {
            Ok(()) if loading => {
                self.in_game = true;
                self.screens.clear();
                self.apply_settings();
            }
            Ok(()) => {
                self.screens.pop();
            }
            Err(e) => {
                if let Some(Screen::Slots { error, .. } | Screen::Originals { error, .. }) =
                    self.screens.last_mut()
                {
                    *error = Some(e);
                }
            }
        }
    }

    fn screen_input(&mut self, screen: &mut Screen, input: &[InputEvent]) -> Vec<Action> {
        let mut actions = Vec::new();
        let back = |event: &InputEvent| {
            matches!(
                event,
                InputEvent::KeyDown(Key::Escape)
                    | InputEvent::MouseDown {
                        button: MouseButton::Right,
                        ..
                    }
            )
        };
        match screen {
            Screen::Extras(ex) => return self.extras_input(ex, input),
            Screen::Viewer(v) => return self.viewer_input(v, input),
            Screen::Library(lib) => return self.library_input(lib, input),
            Screen::Picker(p) => return self.picker_input(p, input),
            Screen::Options(o) => return self.options_input(o, input),
            Screen::MainMenu { focus } => {
                let rects = menu_rects();
                for event in input {
                    let picked = list_input(event, &rects, focus);
                    if let Some(i) = picked.filter(|&i| self.menu_enabled(i)) {
                        actions.push(match MENU_ITEMS[i] {
                            "menu.start" => Action::Start(Start::NewGame),
                            "menu.load" => Action::Push(self.slots_screen(false, false)),
                            "menu.extras" => {
                                Action::Push(self.extras_screen(false, extras::GALLERY))
                            }
                            "menu.settings" => Action::Push(Screen::Settings {
                                tab: 0,
                                focus: None,
                            }),
                            "menu.library" => Action::ChangeGame,
                            "menu.about" => Action::Push(Screen::About { focus: None }),
                            "menu.quit" => Action::Quit,
                            _ => continue,
                        });
                    }
                }
            }
            Screen::Pause { focus } => {
                let rects = pause_rects();
                for event in input {
                    if back(event) {
                        actions.push(Action::Close);
                        continue;
                    }
                    let picked = list_input(event, &rects, focus);
                    if let Some(i) = picked.filter(|&i| self.pause_enabled(i)) {
                        let action = match self.pause_key(i) {
                            "pause.resume" => Action::Close,
                            "pause.save" => Action::Push(self.slots_screen(true, false)),
                            "pause.load" => Action::Push(self.slots_screen(false, false)),
                            "pause.history" if self.session.open_history() => Action::Close,
                            "pause.history" => match self.history_screen() {
                                Some(screen) => Action::Push(screen),
                                None => continue,
                            },
                            "pause.settings" => Action::Push(Screen::Settings {
                                tab: 0,
                                focus: None,
                            }),
                            "pause.menu" => Action::ToMenu,
                            "pause.extras" => {
                                Action::Replace(self.extras_screen(false, extras::GALLERY))
                            }
                            "pause.scenes" => Action::LeaveScene,
                            "pause.choice" => Action::Push(Screen::ConfirmChoice { focus: None }),
                            "pause.library" => Action::ChangeGame,
                            "pause.auto" => {
                                self.set_auto(!self.auto);
                                Action::Close
                            }
                            _ => Action::Quit,
                        };
                        actions.push(action);
                    }
                }
            }
            Screen::Slots {
                saving,
                list,
                focus,
                originals,
                ..
            } => {
                let mut rects: Vec<Rect> = (0..list.len()).map(slot_rect).collect();
                if !originals.is_empty() {
                    rects.push(originals_rect());
                }
                for event in input {
                    if back(event) {
                        actions.push(Action::Close);
                        continue;
                    }
                    if let Some(i) = list_input(event, &rects, focus) {
                        if i == list.len() {
                            actions.push(Action::Push(Screen::Originals {
                                list: originals.clone(),
                                page: 0,
                                focus: None,
                                error: None,
                            }));
                            break;
                        } else if *saving {
                            actions.push(Action::Save(i));
                        } else if list[i].is_some() {
                            actions.push(Action::Load(i));
                        }
                    }
                }
            }
            Screen::Originals {
                list, page, focus, ..
            } => {
                let pages = originals_pages(list);
                for event in input {
                    if back(event) {
                        actions.push(Action::Close);
                        continue;
                    }
                    let shown = originals_page(list, *page);
                    let mut rects: Vec<Rect> = (0..shown.len()).map(slot_rect).collect();
                    if pages > 1 {
                        rects.extend(pager_rects());
                    }
                    let turn = match event {
                        InputEvent::KeyDown(Key::PageUp | Key::Left) => Some(false),
                        InputEvent::KeyDown(Key::PageDown | Key::Right) => Some(true),
                        InputEvent::Wheel(n) => Some(*n < 0),
                        _ => match list_input(event, &rects, focus) {
                            Some(i) if i < shown.len() => {
                                actions.push(Action::LoadOriginal(shown[i].id));
                                None
                            }
                            Some(i) => Some(i > shown.len()),
                            None => None,
                        },
                    };
                    if let Some(forward) = turn.filter(|_| pages > 1) {
                        *page = (*page + if forward { 1 } else { pages - 1 }) % pages;
                        *focus = None;
                    }
                }
            }
            Screen::About { focus } => {
                for event in input {
                    if back(event) || list_input(event, &[about_close_rect()], focus).is_some() {
                        actions.push(Action::Close);
                        break;
                    }
                }
            }
            Screen::ConfirmChoice { focus } => {
                for event in input {
                    if back(event) {
                        actions.push(Action::Close);
                        continue;
                    }
                    // The answers are side by side.
                    let event = match event {
                        InputEvent::KeyDown(Key::Left) => &InputEvent::KeyDown(Key::Up),
                        InputEvent::KeyDown(Key::Right) => &InputEvent::KeyDown(Key::Down),
                        other => other,
                    };
                    if let Some(i) = list_input(event, &confirm_rects(), focus) {
                        actions.push(if i == 0 {
                            Action::ChooseAgain
                        } else {
                            Action::Close
                        });
                        break;
                    }
                }
            }
            Screen::History {
                entries,
                rows,
                scroll,
                row,
                ..
            } => {
                let (row_h, last) = (*row, history_last_page(rows, *row));
                for event in input {
                    match *event {
                        _ if back(event) => actions.push(Action::Close),
                        InputEvent::Wheel(n) if n > 0 => *scroll = scroll.saturating_sub(3),
                        InputEvent::KeyDown(Key::Up) => *scroll = scroll.saturating_sub(1),
                        InputEvent::KeyDown(Key::PageUp) => *scroll = scroll.saturating_sub(10),
                        InputEvent::Wheel(_) | InputEvent::KeyDown(Key::Down | Key::PageDown) => {
                            if *scroll >= last {
                                actions.push(Action::Close);
                            } else {
                                let step = match event {
                                    InputEvent::KeyDown(Key::Down) => 1,
                                    InputEvent::KeyDown(Key::PageDown) => 10,
                                    _ => 3,
                                };
                                *scroll = (*scroll + step).min(last);
                            }
                        }
                        InputEvent::MouseDown {
                            button: MouseButton::Left,
                            x,
                            y,
                        } => {
                            let resume = (self.session.can_resume())
                                .then(|| resume_button(rows, *scroll, row_h, (x, y)))
                                .flatten()
                                .filter(|(_, r)| r.contains((x, y)));
                            if let Some((entry, _)) = resume {
                                actions.push(Action::ResumeFrom(entry));
                                break;
                            }
                            let hit = history_layout(rows, *scroll, row_h)
                                .find(|(_, top, row)| {
                                    (top..&(top + row_h)).contains(&&y)
                                        && x >= HISTORY_PANEL.x
                                        && x < HISTORY_PANEL.right()
                                        && entries[row.entry].voice.is_some()
                                })
                                .map(|(_, _, row)| row.entry);
                            if let Some(voice) = hit.and_then(|i| entries[i].voice.clone()) {
                                self.session.play_voice(&voice);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Screen::Settings { tab, focus } => {
                let mut settings = self.settings.clone();
                let tabs = self.tab_count();
                for event in input {
                    if back(event) {
                        actions.push(Action::Close);
                        continue;
                    }
                    let rows = self.setting_rows(*tab);
                    match *event {
                        InputEvent::MouseMove { x, y } => {
                            if let Some(i) =
                                (0..rows.len()).find(|&i| setting_row(i).contains((x, y)))
                            {
                                *focus = Some(i);
                            }
                        }
                        InputEvent::MouseDown {
                            button: MouseButton::Left,
                            x,
                            y,
                        } => {
                            if let Some(t) = (0..tabs).find(|&t| tab_rect(t).contains((x, y))) {
                                if t == options::GAME_TAB {
                                    actions.push(Action::Replace(self.settings_tab(t)));
                                    break;
                                }
                                *tab = t;
                                *focus = None;
                            } else if let Some(i) =
                                (0..rows.len()).find(|&i| setting_row(i).contains((x, y)))
                            {
                                *focus = Some(i);
                                let setting = rows[i];
                                let bar = level_rect(i);
                                let max = setting.max();
                                if let Some(level) = setting.level(&mut settings) {
                                    if (bar.x..bar.right() + 8).contains(&x) {
                                        *level = ui::level_at(bar, max, x);
                                    }
                                } else {
                                    let back_half = x < bar.x + bar.w as i32 / 3;
                                    setting.cycle(&mut settings, !back_half);
                                }
                            }
                        }
                        InputEvent::KeyDown(Key::Up) => {
                            *focus = Some(focus.map_or(0, |i| (i + rows.len() - 1) % rows.len()));
                        }
                        InputEvent::KeyDown(Key::Down) => {
                            *focus = Some(focus.map_or(0, |i| (i + 1) % rows.len()));
                        }
                        InputEvent::KeyDown(key @ (Key::PageUp | Key::PageDown)) => {
                            *tab = if key == Key::PageUp {
                                (*tab + tabs - 1) % tabs
                            } else {
                                (*tab + 1) % tabs
                            };
                            *focus = None;
                            if *tab == options::GAME_TAB {
                                actions.push(Action::Replace(self.settings_tab(*tab)));
                                break;
                            }
                        }
                        InputEvent::KeyDown(key @ (Key::Left | Key::Right | Key::Enter)) => {
                            if let Some(&setting) = focus.and_then(|i| rows.get(i)) {
                                setting.cycle(&mut settings, key != Key::Left);
                            }
                        }
                        _ => {}
                    }
                }
                if settings != self.settings {
                    self.set_settings(settings);
                }
            }
        }
        actions
    }

    fn menu_enabled(&self, i: usize) -> bool {
        match MENU_ITEMS[i] {
            "menu.load" => self.slots.is_some(),
            "menu.extras" => self.extras,
            "menu.library" => self.launcher.is_some(),
            _ => true,
        }
    }

    /// Item `i` of the pause menu. The extras are for the title: a scene of
    /// the game's own replay mode has the way back to its list in their
    /// place, and a game that can go back, the way to the last choice.
    fn pause_key(&self, i: usize) -> &'static str {
        match PAUSE_ITEMS[i] {
            "pause.extras" if self.session.in_scene() => "pause.scenes",
            "pause.extras" if !self.replaying && self.session.can_choose_again() => "pause.choice",
            key => key,
        }
    }

    fn pause_enabled(&self, i: usize) -> bool {
        match self.pause_key(i) {
            "pause.save" => self.can_save(),
            "pause.load" => self.slots.is_some(),
            "pause.history" => self.session.can_save() || self.session.in_scene() || self.replaying,
            "pause.extras" => self.extras && !self.replaying && self.session.at_title(),
            "pause.library" => self.launcher.is_some(),
            _ => true,
        }
    }

    /// Turns auto mode on or off.
    fn set_auto(&mut self, auto: bool) {
        self.auto = auto;
        self.session.set_auto(auto);
    }

    /// Whether auto mode is on.
    pub fn auto(&self) -> bool {
        self.auto
    }

    fn draw(&mut self, canvas: &mut ui::Surface) {
        if !self.in_game {
            ui::backdrop(canvas);
        }
        if self.in_game {
            canvas.clear(Color::BLACK);
            let v = self.viewport();
            let layer = self.game_layer().is_some();
            let dim = !self.screens.is_empty();
            let real = canvas.real(v);
            if layer {
                canvas.set_alpha(v.x, v.y, v.w, v.h, 0);
            } else {
                // Resized only when the game's screen changes (and then
                // only the rows that did), with the upscaling setting.
                let filter = self.settings.upscale;
                if self
                    .game_view
                    .update(&self.game, real.w, real.h, filter)
                    .is_some()
                {
                    self.dimmed = None;
                }
                if dim {
                    // The game stands still under the menus: darken it
                    // once.
                    let view = &self.game_view;
                    let dimmed = self.dimmed.get_or_insert_with(|| darken(view.pixels()));
                    canvas.copy_real(real, dimmed);
                } else {
                    canvas.copy_real(real, self.game_view.pixels());
                }
            }
            // The game's text, at its real size over its screen.
            let size = (self.game.width(), self.game.height());
            let mut overlay = canvas.region(real, size);
            self.session.draw_overlay(&mut overlay);
            let text_box = overlay.touched_real();
            if let Some(r) = text_box.filter(|_| dim) {
                canvas.fill_real(r, theme::DIM);
            }
            if self.auto {
                let text = self.strings.get("game.auto").to_string();
                let w = self.font.measure(&text, 18.0).ceil() as u32 + 44;
                let badge = Rect::new(v.right() - 12 - w as i32, v.y + 10, w, 30);
                canvas.fill_round(badge, 15.0, Color::rgba(12, 13, 20, 190));
                canvas.fill_round(
                    Rect::new(badge.x + 14, badge.y + 11, 8, 8),
                    4.0,
                    theme::ACCENT,
                );
                ui::label_centered(
                    canvas,
                    &mut self.font,
                    Rect::new(badge.x + 22, badge.y, badge.w - 26, badge.h),
                    &text,
                    18.0,
                    theme::TEXT,
                );
                if dim {
                    canvas.fill_round(badge, 15.0, theme::DIM);
                }
            }
            // The bands at the sides are black: dimmed, they stay so.
        }
        let screens = std::mem::take(&mut self.screens);
        for (i, screen) in screens.iter().enumerate() {
            // A screen over another: what is under it steps back.
            if i > 0 {
                canvas.fill_rect(0, 0, ui::WIDTH, ui::HEIGHT, theme::DIM);
            }
            self.draw_screen(canvas, screen);
        }
        self.screens = screens;
    }

    fn draw_screen(&mut self, canvas: &mut ui::Surface, screen: &Screen) {
        let mouse = self.mouse;
        match screen {
            Screen::Extras(ex) => self.draw_extras(canvas, ex),
            Screen::Viewer(v) => self.draw_viewer(canvas, v),
            Screen::Library(lib) => self.draw_library(canvas, lib),
            Screen::Picker(p) => self.draw_picker(canvas, p),
            Screen::Options(o) => self.draw_options(canvas, o),
            Screen::MainMenu { focus } => {
                let title = self.session.title();
                let f = &mut self.font;
                let title = ui::fit(f, &title, 44.0, 1100.0);
                ui::label_centered(
                    canvas,
                    f,
                    Rect::new(0, 104, ui::WIDTH, 60),
                    &title,
                    44.0,
                    theme::TEXT,
                );
                canvas.fill_round(Rect::new(610, 178, 60, 3), 1.5, theme::ACCENT);
                for (i, r) in menu_rects().into_iter().enumerate() {
                    let enabled = self.menu_enabled(i);
                    let state = State::of(*focus == Some(i), enabled);
                    let text = self.strings.get(MENU_ITEMS[i]).to_string();
                    ui::button(canvas, &mut self.font, r, &text, state);
                }
                let f = &mut self.font;
                ui::seal(
                    canvas,
                    f,
                    Rect::new(18, ui::HEIGHT as i32 - 44, 28, 28),
                    "蘇",
                    17.0,
                );
                ui::label(
                    canvas,
                    f,
                    52,
                    ui::HEIGHT as i32 - 40,
                    concat!("VNRevival ", env!("CARGO_PKG_VERSION")),
                    ui::SMALL_SIZE,
                    theme::MUTED,
                );
            }
            Screen::Pause { focus } => {
                let rects = pause_rects();
                let panel = Rect::new(
                    rects[0].x - 30,
                    rects[0].y - 80,
                    rects[0].w + 60,
                    (rects[rects.len() - 1].bottom() - rects[0].y + 110) as u32,
                );
                ui::panel(canvas, panel);
                let title = self.strings.get("pause.title").to_string();
                ui::heading(canvas, &mut self.font, panel, &title);
                for (i, r) in rects.into_iter().enumerate() {
                    let state = State::of(*focus == Some(i), self.pause_enabled(i));
                    let text = self.strings.get(self.pause_key(i)).to_string();
                    ui::button(canvas, &mut self.font, r, &text, state);
                }
            }
            Screen::Slots {
                saving,
                list,
                focus,
                error,
                originals,
                ..
            } => {
                let panel = Rect::new(60, 30, 1160, 660);
                ui::panel(canvas, panel);
                let title = self
                    .strings
                    .get(if *saving { "slots.save" } else { "slots.load" })
                    .to_string();
                ui::heading(canvas, &mut self.font, panel, &title);
                let empty = self.strings.get("slots.empty").to_string();
                let quick = self.strings.get("slots.quick").to_string();
                for (i, slot) in list.iter().enumerate() {
                    let r = slot_rect(i);
                    if i == QUICK {
                        // In the heading's row, on one line.
                        ui::item(canvas, r, State::of(*focus == Some(i), true));
                        let saved = slot.as_ref().map_or_else(String::new, |s| {
                            format!("{quick}   {}   {}", s.saved_at, s.chapter)
                        });
                        let f = &mut self.font;
                        let text = ui::fit(f, &saved, ui::SMALL_SIZE, r.w as f32 - 36.0);
                        ui::label(
                            canvas,
                            f,
                            r.x + 18,
                            r.y + 11,
                            &text,
                            ui::SMALL_SIZE,
                            theme::TEXT,
                        );
                        continue;
                    }
                    let focused = *focus == Some(i);
                    let number = format!("{:02}", i + 1);
                    let slot = slot.as_ref();
                    slot_row(
                        canvas,
                        &mut self.font,
                        r,
                        &number,
                        slot,
                        focused,
                        *saving,
                        &empty,
                    );
                }
                if !originals.is_empty() {
                    let r = originals_rect();
                    let text = self.strings.get("slots.originals").to_string();
                    let state = State::of(*focus == Some(list.len()), true);
                    ui::button(canvas, &mut self.font, r, &text, state);
                }
                if let Some(error) = error {
                    slot_error(canvas, &mut self.font, panel, error);
                }
            }
            Screen::Originals {
                list,
                page,
                focus,
                error,
            } => {
                let panel = Rect::new(60, 30, 1160, 660);
                ui::panel(canvas, panel);
                let title = self.strings.get("slots.originals.title").to_string();
                ui::heading(canvas, &mut self.font, panel, &title);
                let shown = originals_page(list, *page);
                for (i, save) in shown.iter().enumerate() {
                    let (r, focused) = (slot_rect(i), *focus == Some(i));
                    let saved = Some(&save.summary);
                    slot_row(
                        canvas,
                        &mut self.font,
                        r,
                        &save.label,
                        saved,
                        focused,
                        false,
                        "",
                    );
                }
                let pages = originals_pages(list);
                if pages > 1 {
                    let [back, next] = pager_rects();
                    for (n, (r, text)) in [(back, "◀"), (next, "▶")].into_iter().enumerate() {
                        let state = State::of(*focus == Some(shown.len() + n), true);
                        ui::button(canvas, &mut self.font, r, text, state);
                    }
                    let between = (next.x - back.right()) as u32;
                    ui::label_centered(
                        canvas,
                        &mut self.font,
                        Rect::new(back.right(), back.y, between, back.h),
                        &format!("{} / {pages}", page + 1),
                        ui::TEXT_SIZE,
                        theme::TEXT,
                    );
                }
                if let Some(error) = error {
                    slot_error(canvas, &mut self.font, panel, error);
                }
            }
            Screen::About { focus } => self.draw_about(canvas, *focus),
            Screen::ConfirmChoice { focus } => {
                let panel = Rect::new(320, 250, 640, 210);
                ui::panel(canvas, panel);
                let text = self.strings.get("confirm.choice").to_string();
                let line = Rect::new(panel.x, panel.y + 30, panel.w, 60);
                let size = ui::TEXT_SIZE;
                ui::label_centered(canvas, &mut self.font, line, &text, size, theme::TEXT);
                let keys = ["confirm.yes", "confirm.no"];
                for (i, (r, key)) in confirm_rects().into_iter().zip(keys).enumerate() {
                    let text = self.strings.get(key).to_string();
                    let state = State::of(*focus == Some(i), true);
                    ui::button(canvas, &mut self.font, r, &text, state);
                }
            }
            Screen::History {
                entries,
                rows,
                scroll,
                size,
                row,
            } => {
                let (size, row_h) = (*size, *row);
                ui::panel(canvas, HISTORY_PANEL);
                let title = self.strings.get("history.title").to_string();
                ui::heading(canvas, &mut self.font, HISTORY_PANEL, &title);
                let hover = history_layout(rows, *scroll, row_h)
                    .find(|(_, top, _)| (*top..top + row_h).contains(&mouse.1))
                    .map(|(_, _, row)| row.entry)
                    .filter(|&e| entries[e].voice.is_some() && HISTORY_PANEL.contains(mouse));
                for (_, top, row) in history_layout(rows, *scroll, row_h) {
                    let color = if row.speaker {
                        theme::ACCENT
                    } else if hover == Some(row.entry) {
                        Color::rgb(255, 230, 150)
                    } else {
                        theme::TEXT
                    };
                    let x = HISTORY_PANEL.x + if row.speaker { 40 } else { 60 };
                    if row.first && entries[row.entry].voice.is_some() {
                        // A mark before lines with a voice.
                        let mark = top + (size * 0.55) as i32 - 4;
                        canvas.fill_rect(HISTORY_PANEL.x + 40, mark, 8, 8, theme::ACCENT);
                    }
                    ui::label(canvas, self.text_font(), x, top, &row.text, size, color);
                }
                let resume = (self.session.can_resume())
                    .then(|| resume_button(rows, *scroll, row_h, mouse))
                    .flatten();
                if let Some((_, r)) = resume {
                    ui::item(canvas, r, State::of(r.contains(mouse), true));
                    let text = self.strings.get("history.resume").to_string();
                    let f = &mut self.font;
                    ui::label_centered(canvas, f, r, &text, ui::SMALL_SIZE, theme::TEXT);
                }
                let hint = self.strings.get("history.hint").to_string();
                ui::label(
                    canvas,
                    &mut self.font,
                    HISTORY_PANEL.x + 28,
                    HISTORY_PANEL.bottom() - 36,
                    &hint,
                    ui::SMALL_SIZE,
                    theme::MUTED,
                );
            }
            Screen::Settings { tab, focus } => {
                let panel = Rect::new(190, 60, 900, 600);
                ui::panel(canvas, panel);
                let title = self.strings.get("settings.title").to_string();
                ui::heading(canvas, &mut self.font, panel, &title);
                self.draw_tabs(canvas, *tab);
                for (i, setting) in self.setting_rows(*tab).into_iter().enumerate() {
                    let row = setting_row(i);
                    ui::item(canvas, row, State::of(*focus == Some(i), true));
                    let name = self.strings.get(setting.key()).to_string();
                    ui::label(
                        canvas,
                        &mut self.font,
                        row.x + 20,
                        row.y + 14,
                        &name,
                        ui::TEXT_SIZE,
                        theme::TEXT,
                    );
                    let control = setting_control(i);
                    let mut settings = self.settings.clone();
                    if let Some(&mut level) = setting.level(&mut settings) {
                        let bar = level_rect(i);
                        ui::level_bar(canvas, bar, level, setting.max());
                        let value = match setting {
                            Setting::TextSpeed if level == MAX_LEVEL => {
                                self.strings.get("common.instant").to_string()
                            }
                            Setting::TextSize => format!("{}", self.settings.text_px()),
                            _ => level.to_string(),
                        };
                        ui::label(
                            canvas,
                            &mut self.font,
                            bar.right() + 16,
                            row.y + 14,
                            &value,
                            ui::TEXT_SIZE,
                            theme::ACCENT,
                        );
                    } else {
                        let value = match setting {
                            Setting::Language => self.settings.language.name().to_string(),
                            Setting::Start => self
                                .strings
                                .get(match self.settings.start {
                                    StartScreen::Universal => "settings.start.universal",
                                    StartScreen::Original => "settings.start.original",
                                })
                                .to_string(),
                            Setting::Font | Setting::GameFont => {
                                let font = if setting == Setting::Font {
                                    self.settings.font
                                } else {
                                    self.settings.game_font
                                };
                                match font {
                                    FontChoice::Original => {
                                        self.strings.get("settings.font.original").to_string()
                                    }
                                    font => font.name().to_string(),
                                }
                            }
                            Setting::Outline => self
                                .strings
                                .get(match self.settings.outline {
                                    Outline::Off => "settings.outline.off",
                                    Outline::Shadow => "settings.outline.shadow",
                                    Outline::Outline => "settings.outline.outline",
                                })
                                .to_string(),
                            Setting::Upscale => self
                                .strings
                                .get(match self.settings.upscale {
                                    Upscale::Off => "settings.upscale.off",
                                    Upscale::Smooth => "settings.upscale.smooth",
                                    Upscale::Sharp => "settings.upscale.sharp",
                                })
                                .to_string(),
                            other => match other.toggle(&mut settings) {
                                Some(&mut on) => self
                                    .strings
                                    .get(if on { "common.on" } else { "common.off" })
                                    .to_string(),
                                None => String::new(),
                            },
                        };
                        let arrows = if *focus == Some(i) {
                            theme::ACCENT
                        } else {
                            theme::MUTED
                        };
                        let f = &mut self.font;
                        ui::label(canvas, f, control.x, row.y + 14, "◀", ui::TEXT_SIZE, arrows);
                        ui::label_centered(
                            canvas,
                            f,
                            control,
                            &value,
                            ui::TEXT_SIZE,
                            theme::ACCENT,
                        );
                        ui::label(
                            canvas,
                            f,
                            control.right() - 24,
                            row.y + 14,
                            "▶",
                            ui::TEXT_SIZE,
                            arrows,
                        );
                    }
                }
                if *tab == TEXT_TAB {
                    self.draw_text_preview(canvas);
                }
            }
        }
    }

    /// The font of the game text.
    fn text_font(&mut self) -> &mut Font {
        match &mut self.game_font {
            Some(font) => font,
            None => &mut self.font,
        }
    }

    /// A sample message as the game text settings draw it.
    fn draw_text_preview(&mut self, canvas: &mut ui::Surface) {
        let rows = Setting::tab(TEXT_TAB).len();
        let top = setting_row(rows - 1).bottom() + 10;
        let area = Rect::new(220, top, 840, (660 - top - 12).max(20) as u32);
        let alpha = self.settings.window_alpha();
        let back = if self.settings.high_contrast {
            Color::BLACK
        } else {
            Color::rgba(20, 30, 90, alpha.max(40))
        };
        canvas.fill_rect(area.x, area.y, area.w, area.h, back);
        // Game text is drawn at 800 × 600 and shown scaled by 1.2.
        let size = self.settings.text_px() * 1.2;
        let shadow = (self.settings.outline != Outline::Off).then_some(Color::BLACK);
        let style = TextStyle {
            shadow,
            outline: self.settings.outline == Outline::Outline,
            shadow_offset: (1, 1),
            ..TextStyle::plain(size, Color::WHITE)
        };
        let sample = self.strings.get("settings.preview").to_string();
        let line = self.settings.line_height(size);
        let mut y = area.y as f32 + 6.0;
        for text in self
            .text_font()
            .wrap(&sample, size, area.w as f32 - 32.0)
            .iter()
            .take(2)
        {
            if y + line > area.bottom() as f32 + 4.0 {
                break;
            }
            canvas.text(self.text_font(), area.x as f32 + 16.0, y, text, style);
            y += line;
        }
    }
}

/// RGBA `pixels` under [`theme::DIM`] (black at its alpha).
fn darken(pixels: &[u8]) -> Vec<u8> {
    let keep = 255 - u32::from(theme::DIM.a);
    pixels
        .chunks_exact(4)
        .flat_map(|p| {
            let c = |v: u8| {
                let x = u32::from(v) * keep + 128;
                ((x + (x >> 8)) >> 8) as u8
            };
            [c(p[0]), c(p[1]), c(p[2]), p[3]]
        })
        .collect()
}

/// Moves the focus of a list of items with the mouse or the keyboard;
/// returns the item picked by a click, Enter or Space.
fn list_input(event: &InputEvent, rects: &[Rect], focus: &mut Option<usize>) -> Option<usize> {
    let n = rects.len();
    match *event {
        InputEvent::MouseMove { x, y } => {
            *focus = rects.iter().position(|r| r.contains((x, y)));
            None
        }
        InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        } => {
            let hit = rects.iter().position(|r| r.contains((x, y)));
            if hit.is_some() {
                *focus = hit;
            }
            hit
        }
        InputEvent::KeyDown(Key::Up) if n > 0 => {
            *focus = Some(focus.map_or(n - 1, |i| (i + n - 1) % n));
            None
        }
        InputEvent::KeyDown(Key::Down) if n > 0 => {
            *focus = Some(focus.map_or(0, |i| (i + 1) % n));
            None
        }
        InputEvent::KeyDown(Key::Enter | Key::Space) => *focus,
        _ => None,
    }
}

fn menu_rects() -> Vec<Rect> {
    (0..MENU_ITEMS.len())
        .map(|i| Rect::new(480, 228 + i as i32 * 60, 320, 48))
        .collect()
}

fn pause_rects() -> Vec<Rect> {
    let h = PAUSE_ITEMS.len() as i32 * 60;
    let top = (ui::HEIGHT as i32 - h) / 2 + 30;
    (0..PAUSE_ITEMS.len())
        .map(|i| Rect::new(500, top + i as i32 * 60, 280, 48))
        .collect()
}

/// The place of pause menu item `key`.
#[cfg(test)]
fn pause_item(key: &str) -> Rect {
    let i = PAUSE_ITEMS
        .iter()
        .position(|&k| k == key)
        .expect("no such item");
    pause_rects()[i]
}

/// The place of a slot in the list; the quick one is beside the heading.
fn slot_rect(i: usize) -> Rect {
    if i == QUICK {
        return Rect::new(650, 44, 540, 42);
    }
    let col = (i / 5) as i32;
    let row = (i % 5) as i32;
    Rect::new(90 + col * 560, 110 + row * 112, 540, 100)
}

/// The button of the original program's saves, between the heading and the
/// quick save.
fn originals_rect() -> Rect {
    Rect::new(390, 44, 244, 42)
}

/// Saves of the original program on one page of their list.
const ORIGINALS_PAGE: usize = SLOTS;

fn originals_pages(list: &[OriginalSave]) -> usize {
    list.len().div_ceil(ORIGINALS_PAGE).max(1)
}

fn originals_page(list: &[OriginalSave], page: usize) -> &[OriginalSave] {
    list.chunks(ORIGINALS_PAGE).nth(page).unwrap_or_default()
}

/// The buttons that turn the page of that list.
fn pager_rects() -> [Rect; 2] {
    [Rect::new(950, 44, 60, 42), Rect::new(1130, 44, 60, 42)]
}

/// The panel of the about screen.
const ABOUT_PANEL: Rect = Rect::new(290, 100, 700, 520);

/// Where VNRevival's pages are.
const WEBSITE: &str = "https://yamato6.github.io/VNRevival-web/";

fn about_close_rect() -> Rect {
    Rect::new(540, ABOUT_PANEL.bottom() - 72, 200, 48)
}

impl Shell {
    fn draw_about(&mut self, canvas: &mut ui::Surface, focus: Option<usize>) {
        let p = ABOUT_PANEL;
        ui::panel(canvas, p);
        let f = &mut self.font;
        ui::seal(canvas, f, Rect::new(p.x + 40, p.y + 36, 64, 64), "蘇", 36.0);
        ui::label(
            canvas,
            f,
            p.x + 124,
            p.y + 30,
            "VNRevival",
            38.0,
            theme::TEXT,
        );
        let version = concat!("v", env!("CARGO_PKG_VERSION"));
        ui::label(
            canvas,
            f,
            p.x + 126,
            p.y + 78,
            version,
            ui::SMALL_SIZE,
            theme::MUTED,
        );
        let width = (p.w - 80) as f32;
        let mut y = p.y + 130;
        let tagline = self.strings.get("about.tagline").to_string();
        for line in self.font.wrap(&tagline, ui::TEXT_SIZE, width) {
            ui::label(
                canvas,
                &mut self.font,
                p.x + 40,
                y,
                &line,
                ui::TEXT_SIZE,
                theme::TEXT,
            );
            y += 30;
        }
        canvas.fill_rect(p.x + 40, y + 14, p.w - 80, 1, theme::BORDER);
        y += 34;
        let license = format!(
            "{} · Copyright © 2026 {}",
            env!("CARGO_PKG_LICENSE"),
            env!("CARGO_PKG_AUTHORS")
        );
        let source = env!("CARGO_PKG_REPOSITORY");
        let rows = [
            ("about.author", env!("CARGO_PKG_AUTHORS")),
            ("about.license", license.as_str()),
            ("about.website", WEBSITE.trim_start_matches("https://")),
            ("about.source", source.trim_start_matches("https://")),
        ];
        for (key, value) in rows {
            let name = self.strings.get(key).to_string();
            let f = &mut self.font;
            ui::label(canvas, f, p.x + 40, y, &name, ui::SMALL_SIZE, theme::MUTED);
            ui::label(canvas, f, p.x + 220, y - 2, value, 18.0, theme::TEXT);
            y += 34;
        }
        y += 10;
        let games = self.strings.get("about.games").to_string();
        for line in self.font.wrap(&games, ui::SMALL_SIZE, width) {
            let f = &mut self.font;
            ui::label(canvas, f, p.x + 40, y, &line, ui::SMALL_SIZE, theme::MUTED);
            y += 24;
        }
        let text = self.strings.get("common.back").to_string();
        let state = State::of(focus == Some(0), true);
        ui::button(canvas, &mut self.font, about_close_rect(), &text, state);
    }
}

/// The answers of a question: yes and no.
fn confirm_rects() -> [Rect; 2] {
    [Rect::new(380, 376, 240, 48), Rect::new(660, 376, 240, 48)]
}

/// One save of a list, or an empty slot (`empty` says so).
#[allow(clippy::too_many_arguments)]
fn slot_row(
    canvas: &mut ui::Surface,
    f: &mut Font,
    r: Rect,
    number: &str,
    slot: Option<&SlotSummary>,
    focused: bool,
    saving: bool,
    empty: &str,
) {
    let usable = saving || slot.is_some();
    if slot.is_some() || (focused && usable) {
        ui::item(canvas, r, State::of(focused, usable));
    } else {
        // An empty slot: only its outline, dashed.
        ui::dashed(canvas, r, theme::BORDER);
    }
    let mark = Rect::new(r.x + 18, r.y + 27, 46, 46);
    if slot.is_some() {
        ui::seal(canvas, f, mark, number, ui::TEXT_SIZE);
    } else {
        ui::label_centered(canvas, f, mark, number, ui::TEXT_SIZE, theme::DISABLED);
    }
    let x = r.x + 84;
    let width = r.w as f32 - 104.0;
    match slot {
        Some(s) => {
            let head = format!("{}   {}", s.saved_at, s.chapter);
            let head = ui::fit(f, head.trim_start(), ui::TEXT_SIZE, width);
            ui::label(canvas, f, x, r.y + 18, &head, ui::TEXT_SIZE, theme::TEXT);
            let text = ui::fit(f, &s.excerpt, ui::SMALL_SIZE, width);
            ui::label(canvas, f, x, r.y + 54, &text, ui::SMALL_SIZE, theme::MUTED);
        }
        None => {
            let color = if usable {
                theme::MUTED
            } else {
                theme::DISABLED
            };
            ui::label(canvas, f, x, r.y + 36, empty, ui::TEXT_SIZE, color);
        }
    }
}

/// Why a save could not be written or read, under the list.
fn slot_error(canvas: &mut ui::Surface, f: &mut Font, panel: Rect, error: &str) {
    let (x, y) = (panel.x + 28, panel.bottom() - 36);
    let text = format!("! {error}");
    ui::label(canvas, f, x, y, &text, ui::SMALL_SIZE, theme::ERROR);
}

fn tab_rect(t: usize) -> Rect {
    Rect::new(220 + t as i32 * 170, 140, 160, 46)
}

/// The settings tab with the text preview.
const TEXT_TAB: usize = 2;

fn setting_row(i: usize) -> Rect {
    Rect::new(220, 204 + i as i32 * 62, 840, 54)
}

fn setting_control(i: usize) -> Rect {
    let row = setting_row(i);
    Rect::new(row.x + 400, row.y + 8, 420, 42)
}

/// The level bar of a setting row.
fn level_rect(i: usize) -> Rect {
    let c = setting_control(i);
    Rect::new(c.x, c.y + 8, c.w - 110, c.h - 16)
}

/// Rows of the history from `scroll` that fit, with their top `y`.
fn history_layout(
    rows: &[HistoryRow],
    scroll: usize,
    height: i32,
) -> impl Iterator<Item = (usize, i32, &HistoryRow)> {
    let mut y = HISTORY_TOP;
    rows.iter()
        .enumerate()
        .skip(scroll)
        .map(move |(i, row)| {
            let top = y + if i == scroll { 0 } else { row.gap };
            y = top + height;
            (i, top, row)
        })
        .take_while(move |(_, top, _)| top + height <= HISTORY_BOTTOM)
}

/// The entry under the mouse and its button to go on from there, at the
/// right end of the entry's first row in sight.
fn resume_button(
    rows: &[HistoryRow],
    scroll: usize,
    row_height: i32,
    mouse: (i32, i32),
) -> Option<(usize, Rect)> {
    let under = history_layout(rows, scroll, row_height).find(|(_, top, _)| {
        (*top..top + row_height).contains(&mouse.1) && HISTORY_PANEL.contains(mouse)
    });
    let entry = under?.2.entry;
    let (_, top, _) =
        history_layout(rows, scroll, row_height).find(|(_, _, row)| row.entry == entry)?;
    let width = 200;
    let x = HISTORY_PANEL.right() - width - 24;
    Some((entry, Rect::new(x, top, width as u32, row_height as u32)))
}

/// The scroll position that shows the last rows.
fn history_last_page(rows: &[HistoryRow], row_height: i32) -> usize {
    let mut height = 0;
    let mut first = rows.len();
    for i in (0..rows.len()).rev() {
        let h = row_height
            + if first == rows.len() {
                0
            } else {
                rows[i + 1].gap
            };
        if height + h > HISTORY_BOTTOM - HISTORY_TOP {
            break;
        }
        height += h;
        first = i;
    }
    first.min(rows.len().saturating_sub(1))
}

impl App for Shell {
    fn title(&self) -> String {
        let title = self.session.title();
        match self.session.caption() {
            Some(caption) => format!("{title} - [{caption}]"),
            None => title,
        }
    }

    fn resolution(&self) -> (u32, u32) {
        (ui::WIDTH, ui::HEIGHT)
    }

    fn update(&mut self, frame: &mut Frame<'_>) -> Flow {
        if self.mixer.is_none() {
            self.mixer = Some(frame.mixer.clone());
            self.apply_settings();
        }
        if !self.started {
            self.started = true;
            match self.settings.start {
                StartScreen::Original => self.start(Start::OriginalTitle),
                StartScreen::Universal => self.screens.push(Screen::MainMenu { focus: None }),
            }
        }
        for event in frame.input {
            match *event {
                InputEvent::MouseMove { x, y }
                | InputEvent::MouseDown { x, y, .. }
                | InputEvent::MouseUp { x, y, .. } => self.mouse = (x, y),
                _ => {}
            }
        }
        let mut ran = false;
        if let Some(mut screen) = self.screens.pop() {
            let depth = self.screens.len();
            let actions = self.screen_input(&mut screen, frame.input);
            // A screen can be replaced while handling its input (a load
            // that clears everything); keep it only if the stack is as it
            // was.
            if self.screens.len() == depth {
                self.screens.push(screen);
            }
            for action in actions {
                self.act(action);
            }
        } else if self.in_game && (self.session.own_screen() || !self.game_shortcuts(frame.input)) {
            self.run_game(frame.input, frame.mixer);
            ran = true;
        }
        if !ran {
            self.note_ctrl(frame.input);
        }
        let frozen = self.in_game && !self.screens.is_empty();
        if frozen != self.frozen {
            self.frozen = frozen;
            self.session.freeze(frozen);
        }
        if !std::mem::take(&mut self.skip_draw) {
            self.draw(&mut ui::Surface::new(frame.canvas));
        }
        if self.quit {
            self.session.silence();
            Flow::Quit
        } else {
            Flow::Continue
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SaveData;

    use std::cell::RefCell;
    use std::rc::Rc;

    /// What the test game saw.
    #[derive(Default)]
    struct Log {
        frames: u64,
        clicks: Vec<(i32, i32)>,
        /// Ctrl presses (`true`) and releases (`false`) received.
        ctrl: Vec<bool>,
        started: Vec<Start>,
        loaded: Option<SaveData>,
        dismissed: bool,
        /// Every `freeze` call.
        frozen: Vec<bool>,
        /// Last `set_auto`.
        auto: Option<bool>,
        /// What the next frame returns.
        next: Option<SessionEvent>,
        /// Text drawn as an overlay (a white box at the bottom).
        overlay: bool,
        /// The game has a history screen of its own, and it is open.
        own_history: bool,
        history_open: bool,
        /// A scene of the game's own replay mode is running.
        in_scene: bool,
        /// Escape presses received.
        escapes: usize,
        /// The game can go back; what it was asked.
        goes_back: bool,
        went_back: Vec<Option<usize>>,
        /// Saves of the original program there are, and the one loaded.
        originals: u32,
        original: Option<u32>,
    }

    /// A game that records what it is told.
    #[derive(Default, Clone)]
    struct Counter(Rc<RefCell<Log>>);

    impl Session for Counter {
        fn title(&self) -> String {
            "Counter".into()
        }

        fn resolution(&self) -> (u32, u32) {
            (800, 600)
        }

        fn cover(&mut self) -> Option<Arc<Sprite>> {
            Some(Arc::new(Sprite::from_rgb(2, 2, &[255; 12])))
        }

        fn start(&mut self, start: Start) -> Result<(), String> {
            self.0.borrow_mut().started.push(start);
            Ok(())
        }

        fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent {
            let mut log = self.0.borrow_mut();
            log.frames += 1;
            for event in frame.input {
                match *event {
                    InputEvent::MouseDown { x, y, .. } => log.clicks.push((x, y)),
                    InputEvent::KeyDown(Key::Control) => log.ctrl.push(true),
                    InputEvent::KeyUp(Key::Control) => log.ctrl.push(false),
                    InputEvent::KeyDown(Key::Escape) => {
                        log.escapes += 1;
                        log.history_open = false;
                    }
                    _ => {}
                }
            }
            frame.canvas.clear(Color::rgb(200, 0, 0));
            log.next.take().unwrap_or(SessionEvent::Continue)
        }

        fn set_overlay(&mut self, on: bool) {
            self.0.borrow_mut().overlay = on;
        }

        fn draw_overlay(&mut self, surface: &mut ui::Surface) {
            if self.0.borrow().overlay {
                surface.fill_rect(100, 500, 600, 80, Color::WHITE);
            }
        }

        fn can_save(&self) -> bool {
            true
        }

        fn save(&self) -> Result<SaveData, String> {
            Ok(SaveData {
                payload: serde_json::json!({ "frames": self.0.borrow().frames }),
                chapter: "One".into(),
                excerpt: "Hello".into(),
            })
        }

        fn load(&mut self, data: &SaveData) -> Result<(), String> {
            self.0.borrow_mut().loaded = Some(data.clone());
            Ok(())
        }

        fn original_saves(&self) -> Vec<OriginalSave> {
            (0..self.0.borrow().originals)
                .map(|id| OriginalSave {
                    id,
                    label: format!("{}", id + 1),
                    summary: SlotSummary {
                        saved_at: "2004-08-15 09:50".into(),
                        chapter: "One".into(),
                        excerpt: "Hello".into(),
                    },
                })
                .collect()
        }

        fn load_original(&mut self, id: u32) -> Result<(), String> {
            if id == 0 {
                return Err("bad save".into());
            }
            self.0.borrow_mut().original = Some(id);
            Ok(())
        }

        fn dismissed(&mut self) {
            self.0.borrow_mut().dismissed = true;
        }

        fn freeze(&mut self, frozen: bool) {
            self.0.borrow_mut().frozen.push(frozen);
        }

        fn set_auto(&mut self, auto: bool) {
            self.0.borrow_mut().auto = Some(auto);
        }

        fn history(&self) -> Vec<HistoryEntry> {
            vec![HistoryEntry {
                speaker: Some("A".into()),
                text: "line".into(),
                voice: None,
            }]
        }

        fn can_resume(&self) -> bool {
            self.0.borrow().goes_back
        }

        fn resume_from(&mut self, index: usize) -> Result<(), String> {
            self.0.borrow_mut().went_back.push(Some(index));
            Ok(())
        }

        fn can_choose_again(&self) -> bool {
            self.0.borrow().goes_back
        }

        fn choose_again(&mut self) -> Result<(), String> {
            self.0.borrow_mut().went_back.push(None);
            Ok(())
        }

        fn open_history(&mut self) -> bool {
            let mut log = self.0.borrow_mut();
            log.history_open = log.own_history;
            log.own_history
        }

        fn own_screen(&self) -> bool {
            self.0.borrow().history_open
        }

        fn in_scene(&self) -> bool {
            self.0.borrow().in_scene
        }

        fn leave_scene(&mut self) {
            self.0.borrow_mut().in_scene = false;
        }

        fn pointer(&self) -> Option<Arc<Pointer>> {
            Some(Arc::new(Pointer {
                sprite: Sprite {
                    width: 1,
                    height: 1,
                    pixels: vec![255; 4],
                },
                hot: (0, 0),
            }))
        }

        fn hides_pointer(&self) -> bool {
            true
        }

        fn gallery(&mut self) -> Vec<crate::session::GalleryEntry> {
            vec![
                crate::session::GalleryEntry {
                    variants: vec![false, true],
                },
                crate::session::GalleryEntry {
                    variants: vec![false],
                },
            ]
        }

        fn scenes(&mut self) -> Vec<crate::session::ReplayScene> {
            vec![crate::session::ReplayScene {
                id: "s1".into(),
                title: "01".into(),
                group: "A".into(),
                unlocked: true,
            }]
        }
    }

    /// A game with one option, a name, that it asks for at once.
    #[derive(Default, Clone)]
    struct Named {
        name: Rc<RefCell<String>>,
        asked: Rc<RefCell<bool>>,
        dismissed: Rc<RefCell<bool>>,
    }

    impl Session for Named {
        fn title(&self) -> String {
            "Named".into()
        }

        fn resolution(&self) -> (u32, u32) {
            (800, 600)
        }

        fn start(&mut self, _start: Start) -> Result<(), String> {
            Ok(())
        }

        fn update(&mut self, _frame: &mut Frame<'_>) -> SessionEvent {
            if self.asked.replace(true) {
                SessionEvent::Continue
            } else {
                SessionEvent::AskOptions
            }
        }

        fn can_save(&self) -> bool {
            false
        }

        fn save(&self) -> Result<SaveData, String> {
            Err("no".into())
        }

        fn load(&mut self, _data: &SaveData) -> Result<(), String> {
            Err("no".into())
        }

        fn dismissed(&mut self) {
            *self.dismissed.borrow_mut() = true;
        }

        fn options(&mut self, _language: Language) -> Vec<crate::session::GameOption> {
            vec![crate::session::GameOption {
                id: "name".into(),
                label: "Name".into(),
                value: self.name.borrow().clone(),
                default: "k".into(),
                max_chars: 4,
                hint: None,
                choices: Vec::new(),
            }]
        }

        fn set_option(&mut self, id: &str, value: &str) -> Result<(), String> {
            assert_eq!(id, "name");
            if value.is_empty() {
                return Err("empty".into());
            }
            *self.name.borrow_mut() = value.into();
            Ok(())
        }
    }

    #[test]
    fn game_options_take_typed_text() {
        let Some(font) = font() else {
            eprintln!("no font, skipping");
            return;
        };
        let game = Named::default();
        *game.name.borrow_mut() = "k".into();
        let mut shell = Shell::new(Box::new(game.clone()), font, ShellOptions::default());
        let mixer = Mixer::new(2);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        let key = InputEvent::KeyDown;
        let text = |s: &str| InputEvent::Text(s.into());
        let compose = |s: &str| InputEvent::Composition(s.into());
        shell.begin(Start::NewGame);

        // The new game asks: typing goes into the first field.
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert_eq!(shell.text_input(), Some(options::field_rect(0)));
        step(&mut shell, &mixer, &mut canvas, &[text("ab")]);
        // Keys an input method is composing with are its own.
        step(&mut shell, &mixer, &mut canvas, &[compose("x")]);
        step(&mut shell, &mixer, &mut canvas, &[key(Key::Backspace)]);
        step(&mut shell, &mixer, &mut canvas, &[key(Key::Escape)]);
        assert!(shell.text_input().is_some(), "escape while composing");
        // Its commit, and the key that ended it in the same frame.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[compose(""), text("c"), key(Key::Enter)],
        );
        step(&mut shell, &mixer, &mut canvas, &[text("de")]);
        let Some(Screen::Options(o)) = shell.screens.last() else {
            panic!("no options screen");
        };
        assert_eq!(o.values[0], "kabc", "at most 4 characters");
        step(&mut shell, &mixer, &mut canvas, &[key(Key::Backspace)]);
        // Enter keeps the field; on the last one it leaves the fields,
        // and then starts.
        step(&mut shell, &mixer, &mut canvas, &[key(Key::Enter)]);
        assert_eq!(*game.name.borrow(), "kab");
        assert!(shell.text_input().is_none() && !*game.dismissed.borrow());
        step(&mut shell, &mixer, &mut canvas, &[key(Key::Enter)]);
        assert!(*game.dismissed.borrow() && shell.in_game());

        // The settings' last tab has them too; an empty name is refused.
        step(&mut shell, &mixer, &mut canvas, &[key(Key::F(4))]);
        step(&mut shell, &mixer, &mut canvas, &[key(Key::PageUp)]);
        assert!(matches!(shell.screens.last(), Some(Screen::Options(o)) if !o.asked));
        let field = options::field_rect(0);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(field.x + 5, field.y + 5)],
        );
        let erase = vec![key(Key::Backspace); 3];
        step(&mut shell, &mixer, &mut canvas, &erase);
        step(&mut shell, &mixer, &mut canvas, &[key(Key::Escape)]);
        let Some(Screen::Options(o)) = shell.screens.last() else {
            panic!("an empty name closed the screen");
        };
        assert!(o.error.is_some());
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[text("z"), key(Key::Escape)],
        );
        assert!(shell.in_game());
        assert_eq!(*game.name.borrow(), "z");
    }

    fn font() -> Option<Font> {
        load_font(None).ok()
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vnr-shell-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn click(x: i32, y: i32) -> InputEvent {
        InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        }
    }

    fn step(shell: &mut Shell, mixer: &Mixer, canvas: &mut Canvas, input: &[InputEvent]) -> Flow {
        let mut frame = Frame {
            number: 0,
            input,
            canvas,
            mixer,
        };
        shell.update(&mut frame)
    }

    /// A frame run while the frontend catches up leaves the canvas as it
    /// is; the next one draws again.
    #[test]
    fn skipped_frames_do_not_draw() {
        let Some(font) = font() else {
            eprintln!("no font, skipping");
            return;
        };
        let mixer = Mixer::new(1);
        let mut shell = Shell::new(Box::new(Counter::default()), font, ShellOptions::default());
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        canvas.clear(Color::rgb(1, 2, 3));
        let blank = canvas.clone();
        shell.skip_drawing();
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert_eq!(canvas, blank);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert_ne!(canvas, blank);
    }

    #[test]
    fn letterboxes_and_maps_the_mouse() {
        let Some(font) = font() else {
            eprintln!("no font, skipping");
            return;
        };
        let shell = Shell::new(Box::new(Counter::default()), font, ShellOptions::default());
        assert_eq!(shell.viewport(), Rect::new(160, 0, 960, 720));
        assert_eq!(shell.to_game((160, 0)), (0, 0));
        assert_eq!(shell.to_game((640, 360)), (400, 300));
        assert_eq!(shell.to_game((1119, 719)), (799, 599));
    }

    /// On a larger canvas the interface is the same, scaled: the same
    /// colours where the same things are.
    #[test]
    fn interface_draws_at_any_resolution() {
        if font().is_none() {
            eprintln!("no font, skipping");
            return;
        }
        let mixer = Mixer::new(1);
        let draw = |w: u32, h: u32, in_game: bool| {
            let font = font().unwrap();
            let mut shell = Shell::new(Box::new(Counter::default()), font, ShellOptions::default());
            shell.support_game_layer();
            shell.set_settings(Settings {
                upscale: Upscale::Smooth,
                ..Settings::default()
            });
            if in_game {
                shell.begin(Start::NewGame);
            }
            let mut canvas = Canvas::new(w, h);
            step(&mut shell, &mixer, &mut canvas, &[]);
            canvas
        };
        let small = draw(1280, 720, false);
        let large = draw(1920, 1080, false);
        let r = menu_rects()[0];
        let probes = [(r.x + 4, r.y + r.h as i32 / 2), (r.x - 30, r.y), (640, 150)];
        for (x, y) in probes {
            let (lx, ly) = ((x * 3 / 2) as u32, (y * 3 / 2) as u32);
            assert_eq!(
                small.pixel(x as u32, y as u32),
                large.pixel(lx, ly),
                "({x}, {y})"
            );
        }
        // The hole for the upscaled game scales too.
        let large = draw(1920, 1080, true);
        assert_eq!(large.pixel(240, 540).a, 0);
        assert_eq!(large.pixel(1679, 540).a, 0);
        assert_eq!(large.pixel(239, 540).a, 255);
        assert_eq!(large.pixel(1680, 540).a, 255);
    }

    /// Times drawing the pause menu over the game at 1280 × 720, 1080p
    /// and 1440p. Run with `cargo test --release -p vnr-core
    /// interface_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn interface_timing() {
        if font().is_none() {
            return;
        }
        let mixer = Mixer::new(1);
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440)] {
            for scene in ["main menu", "playing", "pause"] {
                let mut shell = Shell::new(
                    Box::new(Counter::default()),
                    font().unwrap(),
                    ShellOptions::default(),
                );
                if scene != "main menu" {
                    shell.begin(Start::NewGame);
                }
                let mut canvas = Canvas::new(w, h);
                if scene == "pause" {
                    let escape = [InputEvent::KeyDown(Key::Escape)];
                    step(&mut shell, &mixer, &mut canvas, &escape);
                }
                step(&mut shell, &mixer, &mut canvas, &[]);
                const RUNS: u32 = 30;
                let start = std::time::Instant::now();
                for _ in 0..RUNS {
                    step(&mut shell, &mixer, &mut canvas, &[]);
                }
                println!("{w}x{h} {scene}: {:?} per frame", start.elapsed() / RUNS);
            }
        }
    }

    /// The game's overlay is drawn at the interface's real size over the
    /// game: into the hole of the upscaled game layer too, and dimmed
    /// with the game under the menus.
    #[test]
    fn game_overlay_is_drawn_over_the_game() {
        let Some(font) = font() else {
            eprintln!("no font, skipping");
            return;
        };
        let game = Counter::default();
        let log = game.0.clone();
        let mut shell = Shell::new(Box::new(game), font, ShellOptions::default());
        assert!(log.borrow().overlay);
        shell.support_game_layer();
        shell.set_settings(Settings {
            upscale: Upscale::Sharp,
            ..Settings::default()
        });
        shell.begin(Start::NewGame);
        let mixer = Mixer::new(1);
        let mut canvas = Canvas::new(1920, 1080);
        step(&mut shell, &mixer, &mut canvas, &[]);
        // Game (100, 500) is interface (280, 600), real (420, 900).
        assert_eq!(canvas.pixel(420, 900), Color::WHITE);
        assert_eq!(canvas.pixel(419, 900).a, 0);
        assert_eq!(canvas.pixel(420, 899).a, 0);
        assert_eq!(canvas.pixel(1319, 1019), Color::WHITE);

        let escape = [InputEvent::KeyDown(Key::Escape)];
        step(&mut shell, &mixer, &mut canvas, &escape);
        // Under the pause menu: dimmed with the game (white at 105/255).
        assert_eq!(canvas.pixel(430, 1010), Color::rgb(105, 105, 105));
        assert_eq!(canvas.pixel(430, 890), Color::rgb(82, 0, 0));
    }

    /// With upscaling on and a frontend that supports it, the game is
    /// left to the frontend: a transparent hole in the interface while
    /// playing, drawn into the interface as usual under the pause menu.
    #[test]
    fn upscaled_game_is_a_layer_under_the_interface() {
        let Some(font) = font() else {
            eprintln!("no font, skipping");
            return;
        };
        let mut shell = Shell::new(Box::new(Counter::default()), font, ShellOptions::default());
        let mixer = Mixer::new(1);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        shell.set_settings(Settings {
            upscale: Upscale::Sharp,
            ..Settings::default()
        });
        shell.begin(Start::NewGame);
        step(&mut shell, &mixer, &mut canvas, &[]);
        // Not without the frontend's support (headless, screenshots).
        assert!(shell.game_layer().is_none());
        assert_eq!(canvas.pixel(640, 360).a, 255);

        shell.support_game_layer();
        step(&mut shell, &mixer, &mut canvas, &[]);
        let (game, v) = shell.game_layer().unwrap();
        assert_eq!((game.width(), game.height()), (800, 600));
        assert_eq!(v, Rect::new(160, 0, 960, 720));
        assert_eq!(canvas.pixel(640, 360).a, 0);
        // The bands at the sides stay opaque.
        assert_eq!(canvas.pixel(80, 360), Color::BLACK);

        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[InputEvent::KeyDown(Key::Escape)],
        );
        assert!(shell.game_layer().is_none());
        assert_eq!(canvas.pixel(640, 360).a, 255);
    }

    /// Ctrl released while a screen covers the game reaches the game
    /// when it runs again, once; released and pressed again, nothing
    /// changes for the game.
    #[test]
    fn ctrl_released_under_a_screen_reaches_the_game() {
        let Some(font) = font() else {
            eprintln!("no font, skipping");
            return;
        };
        let game = Counter::default();
        let log = game.0.clone();
        let mut shell = Shell::new(Box::new(game), font, ShellOptions::default());
        let mixer = Mixer::new(1);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        step(&mut shell, &mixer, &mut canvas, &[]);
        let start = menu_rects()[0];
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(start.x + 5, start.y + 5)],
        );
        assert!(shell.in_game());

        let press = InputEvent::KeyDown(Key::Control);
        let release = InputEvent::KeyUp(Key::Control);
        let escape = InputEvent::KeyDown(Key::Escape);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            std::slice::from_ref(&press),
        );
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            std::slice::from_ref(&escape),
        );
        assert!(!shell.in_game());
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            std::slice::from_ref(&release),
        );
        assert_eq!(log.borrow().ctrl, [true]);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            std::slice::from_ref(&escape),
        );
        step(&mut shell, &mixer, &mut canvas, &[]);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert_eq!(log.borrow().ctrl, [true, false]);

        // Released and held again under the pause: still held.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            std::slice::from_ref(&press),
        );
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            std::slice::from_ref(&escape),
        );
        step(&mut shell, &mixer, &mut canvas, &[release, press]);
        step(&mut shell, &mixer, &mut canvas, &[escape]);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert_eq!(log.borrow().ctrl, [true, false, true]);
    }

    /// A game's own history opens in place of the interface's, from the
    /// wheel and from the pause menu, and gets the keys meanwhile.
    #[test]
    fn a_games_own_history_takes_the_input() {
        let Some(font) = font() else {
            eprintln!("no font, skipping");
            return;
        };
        let game = Counter::default();
        let log = game.0.clone();
        log.borrow_mut().own_history = true;
        let mut shell = Shell::new(Box::new(game), font, ShellOptions::default());
        let mixer = Mixer::new(1);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        step(&mut shell, &mixer, &mut canvas, &[]);
        let start = menu_rects()[0];
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(start.x + 5, start.y + 5)],
        );
        assert!(shell.in_game());

        step(&mut shell, &mixer, &mut canvas, &[InputEvent::Wheel(1)]);
        assert!(log.borrow().history_open);
        assert!(shell.in_game(), "no screen of the interface");
        assert!(
            shell.pointer().is_some(),
            "the game's pointer over the game"
        );
        assert!(shell.hides_pointer(), "the game hides it over the game");
        // Escape reaches the game, which closes its history.
        let escape = InputEvent::KeyDown(Key::Escape);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            std::slice::from_ref(&escape),
        );
        assert_eq!(log.borrow().escapes, 1);
        assert!(!log.borrow().history_open);
        assert!(shell.in_game());

        // Now Escape pauses; the pause's history opens the game's.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            std::slice::from_ref(&escape),
        );
        assert!(!shell.in_game());
        assert!(
            shell.pointer().is_none(),
            "the system's pointer over the pause"
        );
        assert!(!shell.hides_pointer(), "shown over the pause");
        let i = PAUSE_ITEMS
            .iter()
            .position(|&k| k == "pause.history")
            .unwrap();
        let item = pause_rects()[i];
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(item.x + 5, item.y + 5)],
        );
        assert!(log.borrow().history_open);
        assert!(shell.in_game(), "the pause closed");

        // Without one, the interface's.
        log.borrow_mut().history_open = false;
        log.borrow_mut().own_history = false;
        step(&mut shell, &mixer, &mut canvas, &[InputEvent::Wheel(1)]);
        assert!(matches!(shell.screens.last(), Some(Screen::History { .. })));
    }

    /// A scene of the game's own replay mode is left from the pause menu,
    /// where the extras are otherwise.
    #[test]
    fn the_pause_menu_leaves_a_scene() {
        let Some(font) = font() else { return };
        let log = Rc::new(RefCell::new(Log::default()));
        let mut shell = Shell::new(
            Box::new(Counter(log.clone())),
            font,
            ShellOptions::default(),
        );
        let mut settings = shell.settings().clone();
        settings.start = StartScreen::Original;
        shell.set_settings(settings);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        let mixer = Mixer::new(2);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert!(shell.in_game());
        let extras = PAUSE_ITEMS
            .iter()
            .position(|&k| k == "pause.extras")
            .unwrap();
        assert_eq!(shell.pause_key(extras), "pause.extras");
        assert!(!shell.pause_enabled(extras), "not at the title");

        log.borrow_mut().in_scene = true;
        assert_eq!(shell.pause_key(extras), "pause.scenes");
        let item = pause_rects()[extras];
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[InputEvent::KeyDown(Key::Escape)],
        );
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(item.x + 5, item.y + 5)],
        );
        assert!(!log.borrow().in_scene);
        assert!(shell.in_game(), "the game goes on");
    }

    /// A game that can go back does so from the pause menu, to its last
    /// choice, and from a line of the history.
    #[test]
    fn a_game_goes_back_to_a_choice_or_a_line() {
        let Some(font) = font() else { return };
        let log = Rc::new(RefCell::new(Log::default()));
        let mut shell = Shell::new(
            Box::new(Counter(log.clone())),
            font,
            ShellOptions::default(),
        );
        let mut settings = shell.settings().clone();
        settings.start = StartScreen::Original;
        shell.set_settings(settings);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        let mixer = Mixer::new(2);
        let mut go = |shell: &mut Shell, event| step(shell, &mixer, &mut canvas, &[event]);
        go(&mut shell, InputEvent::MouseMove { x: 0, y: 0 });
        log.borrow_mut().goes_back = true;
        let item = pause_item("pause.extras");
        go(&mut shell, InputEvent::KeyDown(Key::Escape));
        go(&mut shell, click(item.x + 5, item.y + 5));
        // It asks first; "no" leaves the pause menu open.
        let [yes, no] = confirm_rects();
        go(&mut shell, click(no.x + 5, no.y + 5));
        assert!(matches!(shell.screens.last(), Some(Screen::Pause { .. })));
        assert!(log.borrow().went_back.is_empty());
        go(&mut shell, click(item.x + 5, item.y + 5));
        go(&mut shell, click(yes.x + 5, yes.y + 5));
        assert_eq!(log.borrow().went_back, [None]);
        assert!(shell.in_game(), "the game goes on");

        go(&mut shell, InputEvent::Wheel(1));
        let Some(Screen::History { rows, row, .. }) = shell.screens.last() else {
            panic!("no history");
        };
        let (_, top, _) = history_layout(rows, 0, *row).next().unwrap();
        let at = (HISTORY_PANEL.right() - 100, top + 5);
        assert_eq!(resume_button(rows, 0, *row, at).unwrap().0, 0);
        go(&mut shell, click(at.0, at.1));
        assert_eq!(log.borrow().went_back, [None, Some(0)]);
        assert!(shell.in_game(), "the history closed");
    }

    /// The quick save is in the list to load and not in the one to save.
    #[test]
    fn the_quick_save_can_be_loaded_from_the_list() {
        let Some(font) = font() else { return };
        let dir = scratch("quick");
        let log = Rc::new(RefCell::new(Log::default()));
        let options = ShellOptions {
            saves: Some(dir.clone()),
            ..ShellOptions::default()
        };
        let mut shell = Shell::new(Box::new(Counter(log.clone())), font, options);
        let count = |screen| match screen {
            Screen::Slots { list, .. } => list.len(),
            _ => 0,
        };
        assert_eq!(count(shell.slots_screen(false, false)), SLOTS);
        let data = Counter::default().save().unwrap();
        Slots::new(dir.clone()).write(QUICK, &data).unwrap();
        assert_eq!(count(shell.slots_screen(true, false)), SLOTS);
        assert_eq!(count(shell.slots_screen(false, false)), SLOTS + 1);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        step(&mut shell, &Mixer::new(2), &mut canvas, &[]);
        let list = shell.slots_screen(false, false);
        shell.screens.push(list);
        let r = slot_rect(QUICK);
        step(
            &mut shell,
            &Mixer::new(2),
            &mut canvas,
            &[click(r.x + 5, r.y + 5)],
        );
        assert_eq!(log.borrow().loaded.as_ref(), Some(&data));
        assert!(shell.in_game());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The original program's saves are in a list of their own, in pages,
    /// offered only when there are some and only to load.
    #[test]
    fn saves_of_the_original_can_be_loaded() {
        let Some(font) = font() else { return };
        let log = Rc::new(RefCell::new(Log::default()));
        let mut shell = Shell::new(
            Box::new(Counter(log.clone())),
            font,
            ShellOptions::default(),
        );
        let offered = |screen| match screen {
            Screen::Slots { originals, .. } => originals.len(),
            _ => 0,
        };
        assert_eq!(offered(shell.slots_screen(false, false)), 0);
        log.borrow_mut().originals = 12;
        assert_eq!(offered(shell.slots_screen(true, false)), 0);
        assert_eq!(offered(shell.slots_screen(false, false)), 12);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        let mixer = Mixer::new(2);
        let mut go = |shell: &mut Shell, event| step(shell, &mixer, &mut canvas, &[event]);
        go(&mut shell, InputEvent::MouseMove { x: 0, y: 0 });
        let list = shell.slots_screen(false, false);
        shell.screens.push(list);
        let at = |r: Rect| click(r.x + 5, r.y + 5);
        go(&mut shell, at(originals_rect()));
        // The first cannot be read: the list stays and says so.
        go(&mut shell, at(slot_rect(0)));
        let Some(Screen::Originals { error, .. }) = shell.screens.last() else {
            panic!("the list closed");
        };
        assert_eq!(error.as_deref(), Some("bad save"));
        // Back and in again, then the second page.
        go(&mut shell, InputEvent::KeyDown(Key::Escape));
        go(&mut shell, at(originals_rect()));
        go(&mut shell, at(pager_rects()[1]));
        go(&mut shell, at(slot_rect(2)));
        assert_eq!(log.borrow().original, None, "there is no third one");
        go(&mut shell, at(slot_rect(1)));
        assert_eq!(log.borrow().original, Some(11));
        assert!(shell.in_game() && shell.screens.is_empty());
    }

    /// "Unlock all" belongs to each game: it is kept in the game's save
    /// folder, not in the shared settings, and offered only while a game
    /// is open.
    #[test]
    fn unlock_all_belongs_to_each_game() {
        if font().is_none() {
            eprintln!("no font, skipping");
            return;
        }
        let dir = scratch("unlock");
        let options = |saves: &str| ShellOptions {
            data_dir: Some(dir.join("data")),
            saves: Some(dir.join(saves)),
            font_file: None,
        };
        let open = |saves: &str| {
            Shell::new(
                Box::new(Counter::default()),
                font().unwrap(),
                options(saves),
            )
        };
        let mut shell = open("a");
        assert!(!shell.settings().unlock_all);
        assert!(shell.setting_rows(0).contains(&Setting::UnlockAll));
        let mut settings = shell.settings().clone();
        settings.unlock_all = true;
        shell.set_settings(settings);
        assert!(GameSettings::load(&dir.join("a")).unlock_all);
        let shared = std::fs::read_to_string(dir.join("data/settings.json")).unwrap();
        assert!(!shared.contains("unlock_all"));
        // Another game starts locked; the first stays unlocked.
        assert!(!open("b").settings().unlock_all);
        assert!(open("a").settings().unlock_all);
        // The library has no game to unlock.
        shell.change_game();
        assert!(!shell.settings().unlock_all);
        assert!(!shell.setting_rows(0).contains(&Setting::UnlockAll));
        assert!(GameSettings::load(&dir.join("a")).unlock_all);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn menu_game_pause_and_saves() {
        let Some(font) = font() else {
            eprintln!("no font, skipping");
            return;
        };
        let dir = scratch("flow");
        let options = ShellOptions {
            data_dir: Some(dir.join("data")),
            saves: Some(dir.join("saves")),
            font_file: None,
        };
        let game = Counter::default();
        let log = game.0.clone();
        let mut shell = Shell::new(Box::new(game), font, options);
        let mixer = Mixer::new(1);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);

        // The main menu comes first; the game does not run under it.
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert!(!shell.in_game());
        assert_eq!(log.borrow().frames, 0);
        let start = menu_rects()[0];
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(start.x + 5, start.y + 5)],
        );
        assert!(shell.in_game());
        assert_eq!(log.borrow().started, [Start::NewGame]);

        // Clicks reach the game in its own pixels; the game is scaled.
        step(&mut shell, &mixer, &mut canvas, &[click(640, 360)]);
        assert_eq!(canvas.pixel(640, 360), Color::rgb(200, 0, 0));
        assert_eq!(canvas.pixel(10, 360), Color::BLACK);
        assert_eq!(log.borrow().clicks, [(400, 300)]);

        // A toggles auto mode, shown over the game.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[InputEvent::KeyDown(Key::Char('a'))],
        );
        assert!(shell.auto());
        assert_eq!(log.borrow().auto, Some(true));

        // Escape pauses: the game stops.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[InputEvent::KeyDown(Key::Escape)],
        );
        assert!(!shell.in_game());
        assert_eq!(log.borrow().frozen, [true]);
        let frames = log.borrow().frames;
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert_eq!(log.borrow().frames, frames);
        let save = pause_item("pause.save");
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(save.x + 5, save.y + 5)],
        );
        let slot = slot_rect(2);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(slot.x + 5, slot.y + 5)],
        );
        // Back at the pause menu after saving.
        assert!(matches!(shell.screens.last(), Some(Screen::Pause { .. })));
        let saved = Slots::new(dir.join("saves")).read(2).unwrap().unwrap();
        assert_eq!(saved.chapter, "One");

        // Load it from the pause menu: back in the game.
        let load = pause_item("pause.load");
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(load.x + 5, load.y + 5)],
        );
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(slot.x + 5, slot.y + 5)],
        );
        assert!(shell.in_game());
        assert_eq!(log.borrow().loaded.as_ref().unwrap().chapter, "One");
        assert_eq!(log.borrow().frozen, [true, false]);

        // The game's own load request: closing it tells the game.
        log.borrow_mut().next = Some(SessionEvent::OpenLoad);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert!(matches!(
            shell.screens.last(),
            Some(Screen::Slots {
                requested: true,
                ..
            })
        ));
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[InputEvent::KeyDown(Key::Escape)],
        );
        assert!(log.borrow().dismissed);
        assert!(shell.in_game());

        // Settings persist.
        let mut settings = shell.settings().clone();
        settings.music = 1;
        shell.set_settings(settings);
        assert_eq!(Settings::load(&dir.join("data/settings.json")).music, 1);

        // Main menu from the pause menu, then quit.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[InputEvent::KeyDown(Key::Escape)],
        );
        let menu = pause_item("pause.menu");
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(menu.x + 5, menu.y + 5)],
        );
        assert!(!shell.in_game());
        assert!(matches!(
            shell.screens.last(),
            Some(Screen::MainMenu { .. })
        ));
        // Leaving the game ends auto mode.
        assert!(!shell.auto());
        assert_eq!(log.borrow().auto, Some(false));
        let quit = menu_rects()[6];
        let flow = step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(quit.x + 5, quit.y + 5)],
        );
        assert_eq!(flow, Flow::Quit);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Finds a game in folders named `game`; opens a [`Counter`].
    struct FakeLauncher(Counter);

    impl Launcher for FakeLauncher {
        fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, String> {
            Ok(
                (dir.file_name() == Some("game".as_ref())).then(|| GameInfo {
                    engine: "test",
                    title: "Counter".into(),
                    root: dir.to_path_buf(),
                    details: Vec::new(),
                }),
            )
        }

        fn open(&self, _game: &GameInfo) -> Result<Box<dyn Session>, String> {
            Ok(Box::new(self.0.clone()))
        }
    }

    #[test]
    fn about_opens_from_the_library_and_the_menu() {
        let Some(font) = font() else {
            return;
        };
        let dir = scratch("about");
        let options = ShellOptions {
            data_dir: Some(dir.join("data")),
            saves: None,
            font_file: None,
        };
        let mut shell = Shell::launcher(Box::new(FakeLauncher(Counter::default())), font, options);
        let mixer = Mixer::new(1);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        let about = library::about_rect();
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(about.x + 5, about.y + 5)],
        );
        assert!(matches!(
            shell.screens.as_slice(),
            [Screen::Library(_), Screen::About { .. }]
        ));
        let back = about_close_rect();
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(back.x + 5, back.y + 5)],
        );
        assert!(matches!(shell.screens.as_slice(), [Screen::Library(_)]));

        let Some(font) = self::font() else {
            return;
        };
        let options = ShellOptions {
            data_dir: Some(dir.join("data")),
            saves: None,
            font_file: None,
        };
        let mut shell = Shell::new(Box::new(Counter::default()), font, options);
        step(&mut shell, &mixer, &mut canvas, &[]);
        let item = MENU_ITEMS.iter().position(|&k| k == "menu.about").unwrap();
        let r = menu_rects()[item];
        step(&mut shell, &mixer, &mut canvas, &[click(r.x + 5, r.y + 5)]);
        assert!(matches!(shell.screens.last(), Some(Screen::About { .. })));
        let escape = InputEvent::KeyDown(Key::Escape);
        step(&mut shell, &mixer, &mut canvas, &[escape]);
        assert!(matches!(
            shell.screens.as_slice(),
            [Screen::MainMenu { .. }]
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_covers_are_stored_when_the_library_opens() {
        let Some(font) = font() else {
            return;
        };
        let dir = scratch("covers");
        let root = dir.join("game");
        std::fs::create_dir_all(&root).unwrap();
        let data = dir.join("data");
        let mut library = Library::open(Some(data.clone()));
        let game = FakeLauncher(Counter::default())
            .detect(&root)
            .unwrap()
            .unwrap();
        library.add(&game);
        assert!(library.cover(&root).is_none());
        let options = ShellOptions {
            data_dir: Some(data),
            saves: None,
            font_file: None,
        };
        let shell = Shell::launcher(Box::new(FakeLauncher(Counter::default())), font, options);
        assert!(shell.library.cover(&root).is_some());
        assert_eq!(shell.session().title(), "VNRevival");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn library_adds_opens_and_changes_games() {
        let Some(font) = font() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("vnr-launcher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let games = dir.join("games");
        std::fs::create_dir_all(games.join("game")).unwrap();
        std::fs::create_dir_all(games.join("other")).unwrap();
        // The picker opens where it was last.
        Library::open(Some(dir.join("data"))).set_last_folder(&games);

        let game = Counter::default();
        let log = game.0.clone();
        let options = ShellOptions {
            data_dir: Some(dir.join("data")),
            saves: None,
            font_file: None,
        };
        let mut shell = Shell::launcher(Box::new(FakeLauncher(game)), font, options);
        let mixer = Mixer::new(1);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert!(matches!(shell.screens.as_slice(), [Screen::Library(_)]));
        assert_eq!(shell.session().title(), "VNRevival");

        // Add a game: the picker lists `..`, `game`, `other`.
        let add = library::add_rect();
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(add.x + 5, add.y + 5)],
        );
        let Some(Screen::Picker(_)) = shell.screens.last() else {
            panic!("no picker");
        };
        let use_button = library::use_rect();
        // Nothing to use in the parent folder.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(use_button.x + 5, use_button.y + 5)],
        );
        assert!(matches!(shell.screens.last(), Some(Screen::Picker(_))));
        let row = library::picker_row(1);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(row.x + 5, row.y + 5)],
        );
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(use_button.x + 5, use_button.y + 5)],
        );
        assert!(matches!(shell.screens.as_slice(), [Screen::Library(_)]));
        assert_eq!(shell.library.games().len(), 1);

        // Open it: the universal menu of that game.
        let card = library::card_rect(0);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(card.x + 40, card.y + 60)],
        );
        assert!(matches!(
            shell.screens.as_slice(),
            [Screen::MainMenu { .. }]
        ));
        assert_eq!(shell.session().title(), "Counter");
        assert!(shell.library.games()[0].last_played.is_some());
        let start = menu_rects()[0];
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(start.x + 5, start.y + 5)],
        );
        assert!(shell.in_game());
        assert_eq!(log.borrow().started, [Start::NewGame]);

        // Back to the main menu, then "Change game": the library again.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[InputEvent::KeyDown(Key::Escape)],
        );
        let menu = pause_item("pause.menu");
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(menu.x + 5, menu.y + 5)],
        );
        let change = menu_rects()[4];
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(change.x + 5, change.y + 5)],
        );
        assert!(matches!(shell.screens.as_slice(), [Screen::Library(_)]));
        assert_eq!(shell.session().title(), "VNRevival");

        // With the game's own title at start, opening shows the game
        // itself, with nothing over it.
        let mut settings = shell.settings().clone();
        settings.start = StartScreen::Original;
        shell.set_settings(settings);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(card.x + 40, card.y + 60)],
        );
        assert!(
            shell.in_game(),
            "{} screens over the game",
            shell.screens.len()
        );
        assert_eq!(log.borrow().started.last(), Some(&Start::OriginalTitle));

        // There "Main menu" is the game's own title again.
        log.borrow_mut().next = Some(SessionEvent::ToMenu);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert!(shell.in_game() && shell.screens.is_empty());
        assert_eq!(log.borrow().started.len(), 3);
        assert_eq!(log.borrow().started.last(), Some(&Start::OriginalTitle));

        // The game's own Exit leaves for the library.
        log.borrow_mut().next = Some(SessionEvent::Exit);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert!(matches!(shell.screens.as_slice(), [Screen::Library(_)]));
        assert!(!shell.quit);

        // So does "Change game" in the pause menu.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(card.x + 40, card.y + 60)],
        );
        assert!(shell.in_game());
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[InputEvent::KeyDown(Key::Escape)],
        );
        // Not at the game's title: no extras from there.
        let extras = PAUSE_ITEMS.iter().position(|&k| k == "pause.extras");
        assert!(!shell.pause_enabled(extras.unwrap()));
        let change = pause_item("pause.library");
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(change.x + 5, change.y + 5)],
        );
        assert!(matches!(shell.screens.as_slice(), [Screen::Library(_)]));
        assert_eq!(shell.session().title(), "VNRevival");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn interface_and_game_fonts_are_separate() {
        let mut s = Settings::default();
        Setting::GameFont.cycle(&mut s, false);
        // Backwards from the first installed font: the last one, Original.
        assert_eq!(s.game_font, FontChoice::Original);
        assert_eq!(s.font, FontChoice::NotoSansJp);
        Setting::Font.cycle(&mut s, false);
        assert_eq!(s.font, FontChoice::Original);
        assert!(Setting::tab(0).contains(&Setting::Font));
        assert!(Setting::tab(TEXT_TAB).contains(&Setting::GameFont));
    }

    #[test]
    fn extras_open_only_what_was_seen() {
        let Some(font) = font() else {
            eprintln!("no font, skipping");
            return;
        };
        let game = Counter::default();
        let log = game.0.clone();
        let mut shell = Shell::new(Box::new(game), font, ShellOptions::default());
        let mixer = Mixer::new(1);
        let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
        step(&mut shell, &mixer, &mut canvas, &[]);
        let extras = menu_rects()[2];
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(extras.x + 5, extras.y + 5)],
        );
        let Some(Screen::Extras(ex)) = shell.screens.last() else {
            panic!("the extras did not open");
        };
        let items = ex.items();
        let (seen, locked) = (items[0].1, items[1].1);

        // A locked picture does nothing; a seen one opens on its seen
        // variant only.
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(locked.x + 5, locked.y + 5)],
        );
        assert!(matches!(shell.screens.last(), Some(Screen::Extras(_))));
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(seen.x + 5, seen.y + 5)],
        );
        let Some(Screen::Viewer(v)) = shell.screens.last() else {
            panic!("the viewer did not open");
        };
        assert_eq!(v.variants(), [1]);
        step(&mut shell, &mixer, &mut canvas, &[click(5, 5)]);
        assert!(matches!(shell.screens.last(), Some(Screen::Extras(_))));

        // "Unlock all" opens everything.
        let mut settings = shell.settings().clone();
        settings.unlock_all = true;
        shell.set_settings(settings);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(locked.x + 5, locked.y + 5)],
        );
        assert!(matches!(shell.screens.last(), Some(Screen::Viewer(_))));
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[InputEvent::KeyDown(Key::Escape)],
        );

        // A scene plays, and its end goes back to the scene list.
        let scenes = extras::tab_rect(extras::SCENES);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(scenes.x + 5, scenes.y + 5)],
        );
        let Some(Screen::Extras(ex)) = shell.screens.last() else {
            panic!("the extras closed");
        };
        let scene = ex.items()[0].1;
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(scene.x + 5, scene.y + 5)],
        );
        assert!(shell.in_game());
        assert_eq!(log.borrow().started, [Start::Scene("s1".into())]);
        assert!(!shell.can_save());
        log.borrow_mut().next = Some(SessionEvent::ToMenu);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert!(!shell.in_game());
        let Some(Screen::Extras(ex)) = shell.screens.last() else {
            panic!("not back at the scene list");
        };
        assert_eq!(ex.tab(), extras::SCENES);

        // With the game's own title at start, the end of a replay goes
        // back to that title, not to VNRevival's menu.
        let scene = ex.items()[0].1;
        let mut settings = shell.settings().clone();
        settings.start = StartScreen::Original;
        shell.set_settings(settings);
        step(
            &mut shell,
            &mixer,
            &mut canvas,
            &[click(scene.x + 5, scene.y + 5)],
        );
        assert!(shell.in_game());
        log.borrow_mut().next = Some(SessionEvent::ToMenu);
        step(&mut shell, &mixer, &mut canvas, &[]);
        assert_eq!(log.borrow().started.last(), Some(&Start::OriginalTitle));
        let Some(Screen::Extras(ex)) = shell.screens.last() else {
            panic!("not over the title at the scene list");
        };
        assert_eq!(ex.tab(), extras::SCENES);
        assert!(!shell.in_game());
    }

    /// Renders every screen to PNG files in `$VNR_GALLERY`, at 1280 × 720
    /// and 1920 × 1080, to look at the interface:
    /// `VNR_GALLERY=dir cargo test -p vnr-core gallery -- --ignored`.
    #[test]
    #[ignore = "writes pictures; run by hand"]
    fn gallery() {
        let Some(out) = std::env::var_os("VNR_GALLERY").map(PathBuf::from) else {
            return;
        };
        let Some(font) = font() else {
            return;
        };
        std::fs::create_dir_all(&out).unwrap();
        let dir = scratch("gallery");
        let data = dir.join("data");
        let mut library = Library::open(Some(data.clone()));
        for (title, engine) in [
            ("Pure Mail", "adv2"),
            ("Large PonPon", "lpp"),
            ("A game with a rather long title that does not fit", "adv2"),
        ] {
            library.add(&GameInfo {
                engine: if engine == "adv2" { "adv2" } else { "lpp" },
                title: title.into(),
                root: dir.join(title),
                details: Vec::new(),
            });
        }
        let mixer = Mixer::new(1);
        let shoot = |shell: &mut Shell, name: &str, input: &[InputEvent]| {
            for (w, h, tag) in [(ui::WIDTH, ui::HEIGHT, ""), (1920, 1080, "-1080")] {
                let mut canvas = Canvas::new(w, h);
                step(shell, &mixer, &mut canvas, input);
                // Again with no input, so hovering shows.
                step(shell, &mixer, &mut canvas, &[]);
                canvas
                    .save_png(&out.join(format!("{name}{tag}.png")))
                    .unwrap();
            }
        };
        let hover = |r: Rect| InputEvent::MouseMove {
            x: r.x + 8,
            y: r.y + 8,
        };

        let options = ShellOptions {
            data_dir: Some(data.clone()),
            saves: None,
            font_file: None,
        };
        let mut shell = Shell::launcher(Box::new(FakeLauncher(Counter::default())), font, options);
        shoot(&mut shell, "01-library", &[hover(library::card_rect(1))]);
        let about = library::about_rect();
        shoot(&mut shell, "01-about", &[click(about.x + 5, about.y + 5)]);
        let escape = [InputEvent::KeyDown(Key::Escape)];
        step(
            &mut shell,
            &mixer,
            &mut Canvas::new(ui::WIDTH, ui::HEIGHT),
            &escape,
        );
        let add = library::add_rect();
        shoot(&mut shell, "02-picker", &[click(add.x + 5, add.y + 5)]);

        let Some(font) = self::font() else { return };
        let options = ShellOptions {
            data_dir: Some(dir.join("data2")),
            saves: Some(dir.join("saves")),
            font_file: None,
        };
        let game = Counter::default();
        let mut shell = Shell::new(Box::new(game.clone()), font, options);
        shoot(&mut shell, "03-menu", &[hover(menu_rects()[1])]);
        let settings = menu_rects()[3];
        shoot(
            &mut shell,
            "04-settings",
            &[click(settings.x + 5, settings.y + 5)],
        );
        for t in 1..4 {
            let tab = tab_rect(t);
            shoot(
                &mut shell,
                &format!("04-settings-{t}"),
                &[click(tab.x + 5, tab.y + 5), hover(setting_row(1))],
            );
        }
        shoot(&mut shell, "05-menu", &[InputEvent::KeyDown(Key::Escape)]);
        let extras = menu_rects()[2];
        shoot(
            &mut shell,
            "06-extras",
            &[click(extras.x + 5, extras.y + 5)],
        );
        shoot(&mut shell, "07-menu", &[InputEvent::KeyDown(Key::Escape)]);
        let start = menu_rects()[0];
        shoot(&mut shell, "08-game", &[click(start.x + 5, start.y + 5)]);
        let escape = [InputEvent::KeyDown(Key::Escape)];
        // Opens the pause menu, and picks its item `i`.
        let pause = |shell: &mut Shell, i: usize| {
            let mut canvas = Canvas::new(ui::WIDTH, ui::HEIGHT);
            step(
                shell,
                &mixer,
                &mut canvas,
                &[InputEvent::KeyDown(Key::Escape)],
            );
            let r = pause_rects()[i];
            step(shell, &mixer, &mut canvas, &[click(r.x + 5, r.y + 5)]);
        };
        shoot(&mut shell, "09-pause", &escape);
        shoot(&mut shell, "09-pause-hover", &[hover(pause_rects()[1])]);
        shoot(&mut shell, "10-game", &escape);
        pause(&mut shell, 1);
        shoot(&mut shell, "11-save", &[hover(slot_rect(3))]);
        let slot = slot_rect(0);
        shoot(&mut shell, "12-saved", &[click(slot.x + 5, slot.y + 5)]);
        // Saving goes back to the pause menu.
        let load = pause_item("pause.load");
        shoot(&mut shell, "13-load", &[click(load.x + 5, load.y + 5)]);
        shoot(&mut shell, "13-load-hover", &[hover(slot_rect(0))]);
        shoot(&mut shell, "14-pause", &escape);
        shoot(&mut shell, "14-game", &escape);
        pause(&mut shell, 3);
        shoot(&mut shell, "15-history", &[]);
        shoot(&mut shell, "16-game", &escape);
        pause(&mut shell, 4);
        shoot(&mut shell, "17-auto", &[]);
        // A game that goes back, with a quick save.
        game.0.borrow_mut().goes_back = true;
        Slots::new(dir.join("saves"))
            .write(QUICK, &game.save().unwrap())
            .unwrap();
        game.0.borrow_mut().originals = 12;
        shoot(&mut shell, "19-pause", &escape);
        shell.screens.push(Screen::ConfirmChoice { focus: Some(0) });
        shoot(&mut shell, "19-confirm-choice", &[]);
        shell.screens.pop();
        shoot(&mut shell, "19-game", &escape);
        pause(&mut shell, 2);
        shoot(&mut shell, "19-load", &[hover(slot_rect(0))]);
        shoot(&mut shell, "19-load-quick", &[hover(slot_rect(QUICK))]);
        let list = shell.session.original_saves();
        shell.screens.push(Screen::Originals {
            list,
            page: 0,
            focus: Some(2),
            error: None,
        });
        shoot(&mut shell, "19-load-originals", &[]);
        shell.screens.pop();
        shoot(&mut shell, "19-pause-again", &escape);
        shoot(&mut shell, "19-game-again", &escape);
        pause(&mut shell, 3);
        let (x, y) = (HISTORY_PANEL.right() - 60, HISTORY_TOP + 40);
        shoot(&mut shell, "19-history", &[InputEvent::MouseMove { x, y }]);

        // An empty library.
        let Some(font) = self::font() else { return };
        let options = ShellOptions {
            data_dir: Some(dir.join("data3")),
            saves: None,
            font_file: None,
        };
        let mut shell = Shell::launcher(Box::new(FakeLauncher(Counter::default())), font, options);
        shoot(&mut shell, "18-empty-library", &[]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
