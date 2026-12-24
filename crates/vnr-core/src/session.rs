//! A running game as the universal interface sees it.
//!
//! Backends only play the game: they turn script and data into pictures
//! and sound. Everything around it (the main menu, saving and loading,
//! the history, settings and the extras) belongs to the
//! [`Shell`](crate::shell::Shell), which talks to the game through the
//! [`Session`] trait.

use std::sync::Arc;

use crate::app::Frame;
use crate::audio::{Clip, Stream};
use crate::gfx::Sprite;
use crate::lang::Language;
use crate::settings::Settings;
use crate::ui::Surface;

/// How to begin a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// Straight into a new playthrough, skipping the game's own title.
    NewGame,
    /// The game's own start-up and title screen.
    OriginalTitle,
    /// Replay one scene of the extras, by the id the game gives it.
    Scene(String),
}

/// What the game asks of the interface after a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEvent {
    Continue,
    /// Back to the main menu (the game reached its title screen, or a
    /// replayed scene ended).
    ToMenu,
    /// The game's own title asked for the load screen. If the player
    /// closes it without loading, call [`Session::dismissed`].
    OpenLoad,
    /// The game's own title asked for the extras.
    OpenExtras,
    /// A new game asks for the game's options (see [`Session::options`]),
    /// like the original's name entry. Call [`Session::dismissed`] when
    /// the player is done.
    AskOptions,
    /// The game's own button turned auto mode on or off.
    ToggleAuto,
    /// The game's own button asked for the save screen. If the player
    /// closes it without saving, call [`Session::dismissed`].
    OpenSave,
    /// The game's own button asked for the settings.
    OpenSettings,
    /// The game's own button asked for the history (the interface tries
    /// [`Session::open_history`] first).
    OpenHistory,
    /// The game's own button saves to the quick slot.
    QuickSave,
    /// The game's own button loads the quick slot, if it holds a save.
    QuickLoad,
    /// The game's own Exit (on its title, say): the player leaves the
    /// game. The interface goes back to the library, or quits without
    /// one.
    Exit,
    Quit,
}

/// A saved game as the game sees it; the interface adds the slot, the
/// date and the file.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveData {
    /// Engine-specific state.
    pub payload: serde_json::Value,
    /// Chapter or scene title, for the slot list.
    pub chapter: String,
    /// The text on screen, for the slot list.
    pub excerpt: String,
}

/// One of the game's own options: a text the player types, like the
/// hero's name, or one value out of a list, like the translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameOption {
    /// What [`Session::set_option`] takes.
    pub id: String,
    /// Name shown to the player, in the interface language.
    pub label: String,
    pub value: String,
    /// The game's own default.
    pub default: String,
    /// Most characters it takes.
    pub max_chars: usize,
    /// A note shown while it is being edited.
    pub hint: Option<String>,
    /// The values it can take, as `(value, label)`; empty for a typed
    /// text.
    pub choices: Vec<(String, String)>,
}

/// One entry of the message history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub speaker: Option<String>,
    pub text: String,
    /// Voice to replay with [`Session::play_voice`].
    pub voice: Option<String>,
}

/// A mouse pointer of the game's own: its picture, and the point of it
/// that is where the mouse is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pointer {
    pub sprite: Sprite,
    pub hot: (u32, u32),
}

/// One picture of the gallery (CG), with its variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryEntry {
    /// Whether each variant has been seen.
    pub variants: Vec<bool>,
}

impl GalleryEntry {
    /// Seen at least in one variant.
    pub fn seen(&self) -> bool {
        self.variants.iter().any(|&v| v)
    }
}

/// One music track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub heard: bool,
}

/// One scene that can be replayed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayScene {
    /// What [`Start::Scene`] takes.
    pub id: String,
    pub title: String,
    /// Heading the scene is listed under (a route, a heroine).
    pub group: String,
    pub unlocked: bool,
}

/// A running game.
///
/// The extras (gallery, music, scenes) are optional: a game without them
/// keeps the default methods, and the interface hides what is empty.
pub trait Session {
    /// Window title.
    fn title(&self) -> String;

    /// What the window title shows after the game's title, in brackets
    /// (a chapter), if anything.
    fn caption(&self) -> Option<String> {
        None
    }

    /// Size of the game's own screen.
    fn resolution(&self) -> (u32, u32);

    /// Starts (or restarts) the game. Called before the first frame.
    fn start(&mut self, start: Start) -> Result<(), String>;

    /// Advances the game one frame and draws it on `frame.canvas` (the
    /// game's resolution). Input coordinates are in game pixels.
    fn update(&mut self, frame: &mut Frame<'_>) -> SessionEvent;

    /// Asks the game to leave its text (messages, names, choices) out of
    /// `frame.canvas` and draw it with [`Session::draw_overlay`]
    /// instead, so that it can be drawn sharp at the window's resolution.
    /// Games without text of their own can ignore it.
    fn set_overlay(&mut self, _on: bool) {}

    /// Draws the text left out of the game's screen (see
    /// [`Session::set_overlay`]) on `surface`, in game pixels, over the
    /// screen as last drawn.
    fn draw_overlay(&mut self, _surface: &mut Surface) {}

    /// Whether the game is at a point where it can be saved.
    fn can_save(&self) -> bool;

    /// The current state.
    fn save(&self) -> Result<SaveData, String>;

    /// Continues from a saved state.
    fn load(&mut self, data: &SaveData) -> Result<(), String>;

    /// The player closed a screen the game asked for (see
    /// [`SessionEvent::OpenLoad`]) without using it.
    fn dismissed(&mut self) {}

    /// The message history, oldest first.
    fn history(&self) -> Vec<HistoryEntry> {
        Vec::new()
    }

    /// Plays a voice from the history.
    fn play_voice(&mut self, _voice: &str) {}

    /// Shows the game's own history screen in place of the interface's,
    /// if it has one it can show now; `false` lets the interface show
    /// its own.
    fn open_history(&mut self) -> bool {
        false
    }

    /// Whether the game's own title waits for the player, so that the
    /// interface can offer the extras over it.
    fn at_title(&self) -> bool {
        false
    }

    /// Whether a screen of the game's own (its history) is open. It takes
    /// every input meanwhile, so the interface's shortcuts wait.
    fn own_screen(&self) -> bool {
        false
    }

    /// The mouse pointer the game shows over its screen now; `None` for
    /// the system's. A game gives the same `Arc` while it does not
    /// change, so the frontend makes it only once.
    fn pointer(&self) -> Option<Arc<Pointer>> {
        None
    }

    /// Whether the game hides the mouse pointer now (some originals hide
    /// it while a movie plays).
    fn hides_pointer(&self) -> bool {
        false
    }

    /// Applies the player's settings (text speed, volumes, window).
    fn apply(&mut self, _settings: &Settings) {}

    /// Settings the player changed on a settings screen of the game's
    /// own since the last call, for the interface to keep and apply.
    fn changed_settings(&mut self) -> Option<Settings> {
        None
    }

    /// Stops all sound (when leaving the game for the menu).
    fn silence(&mut self) {}

    /// A picture for the game's card in the library (its title screen,
    /// for example).
    fn cover(&mut self) -> Option<Arc<Sprite>> {
        None
    }

    /// The game's own options, with labels in `language`; empty for a
    /// game without any.
    fn options(&mut self, _language: Language) -> Vec<GameOption> {
        Vec::new()
    }

    /// Changes one of the game's options (and keeps it); an error says
    /// why the value is not accepted.
    fn set_option(&mut self, _id: &str, _value: &str) -> Result<(), String> {
        Err("this game has no options".into())
    }

    /// Auto mode: messages move on by themselves once read (see
    /// [`Settings::auto_wait`](crate::settings::Settings::auto_wait)).
    fn set_auto(&mut self, _auto: bool) {}

    /// The game is hidden behind a screen of the interface (`true`) and
    /// does not run, or runs again. Sound that follows the game's clock,
    /// like a movie's, should hold meanwhile.
    fn freeze(&mut self, _frozen: bool) {}

    /// The gallery.
    fn gallery(&mut self) -> Vec<GalleryEntry> {
        Vec::new()
    }

    /// A small picture for gallery entry `index`.
    fn gallery_thumbnail(&mut self, _index: usize) -> Option<Arc<Sprite>> {
        None
    }

    /// Variant `variant` of gallery entry `index`, at the game's
    /// resolution.
    fn gallery_picture(&mut self, _index: usize, _variant: usize) -> Option<Arc<Sprite>> {
        None
    }

    /// The music tracks.
    fn tracks(&mut self) -> Vec<Track> {
        Vec::new()
    }

    /// Track `index`, to be played by the interface.
    fn track(&mut self, _index: usize) -> Option<Arc<Clip>> {
        None
    }

    /// Track `index` as a stream (MIDI music), for games whose tracks
    /// are not clips; used when [`Session::track`] gives none.
    fn track_stream(&mut self, _index: usize) -> Option<Box<dyn Stream>> {
        None
    }

    /// The scenes that can be replayed with [`Start::Scene`]. A replayed
    /// scene ends with [`SessionEvent::ToMenu`].
    fn scenes(&mut self) -> Vec<ReplayScene> {
        Vec::new()
    }

    /// A small picture for scene `index`.
    fn scene_thumbnail(&mut self, _index: usize) -> Option<Arc<Sprite>> {
        None
    }
}
