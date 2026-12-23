//! The game state in a player's save.
//!
//! `pleasure.exe` keeps save slots (`SAVE\SAVESY%02d.SAV`, written by the
//! `IDD_DATASAVE` dialog `0x438050`). What it writes is the last **save
//! point**, not the moment the dialog opens: `0x437d90` takes one at the
//! start of every message (`ShowMessage` `0x431e31`) and choice
//! (`RunChoiceMenu` `0x43256c`) and at `sys 13`; `sys 14` drops it. While
//! the save mode (`sys d8`, `0xe2b2f0`) is not 0 messages take none, and
//! with 1 the save and load entries are off (`0x437c10`, `0x437c80`):
//! `start.obj` sets 1 for its menus and minigames, the stories go back to
//! 0 through `sys 11` or `d5`. So a save is taken here only while a
//! message or a choice waits and the mode is not 1, which is that save
//! point.
//!
//! A save holds the script machine and what the engine shows and plays,
//! with pictures and scripts by name. The flags, the read and choice
//! records and the settings (voices, picture switches, minigame options)
//! are not in it: they are global, as in the original. The original's
//! slot files are not read or written; the interface keeps its own slots
//! (see `vnr_core::saves`).

use serde::{Deserialize, Serialize};
use vnr_adv2::vm::{Machine, Snapshot};

use crate::game::{Game, LIBRARIES, Message, Request, Spoken};
use crate::stage::{Audio, Scene};

/// Format version written to every save.
pub const VERSION: u32 = 1;

/// One saved game.
#[derive(Clone, Serialize, Deserialize)]
pub struct SaveFile {
    pub version: u32,
    /// Scripts the machine state needs, as `(id, name)`.
    pub scripts: Vec<(u16, String)>,
    pub machine: Snapshot,
    pub engine: EngineState,
    /// Glyph size and line gap of the window style before the one waiting
    /// (styles 1 and 6 size their window from them).
    pub window_glyphs: (i32, i32),
}

/// The engine side of a save.
#[derive(Clone, Serialize, Deserialize)]
pub struct EngineState {
    /// The scene on screen and the one being built.
    pub shown: Scene,
    pub staged: Scene,
    /// Music track playing and whether it plays once.
    pub music: Option<(i32, bool)>,
    /// Sound effect looping.
    pub sound: Option<String>,
    pub speaker: (i32, String),
    #[serde(default)]
    pub speaker_translated: bool,
    pub window_visible: bool,
    pub date: String,
    pub chapter: String,
    pub history: Vec<Spoken>,
    pub history_mode: i32,
    pub auto_advance: i32,
    /// The message waiting was read before (skipping goes on past it).
    pub read: bool,
    pub waiting: Waiting,
}

/// What the game waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Waiting {
    Message(Message),
    Choice {
        style: u8,
        options: Vec<String>,
        #[serde(default)]
        translated: Vec<bool>,
        refs: Vec<(u16, u16)>,
        variable: Option<u16>,
        current: i32,
    },
}

impl Waiting {
    /// The text for the slot list.
    pub fn excerpt(&self) -> String {
        match self {
            Self::Message(m) => crate::window::plain(&m.text, m.translated),
            Self::Choice { options, .. } => options.join(" / "),
        }
    }

    fn request(&self) -> (Request, Vec<u16>) {
        match self.clone() {
            Self::Message(m) => (Request::Message(m), Vec::new()),
            Self::Choice {
                style,
                options,
                translated,
                refs,
                variable,
                current,
            } => (
                Request::Choice {
                    style,
                    options,
                    translated,
                    refs,
                    variable,
                    current,
                },
                variable.into_iter().collect(),
            ),
        }
    }
}

impl Game {
    /// Whether the game waits where it can be saved: a message or a
    /// choice, with saving allowed.
    pub fn can_save(&self) -> bool {
        self.engine.saves_allowed()
            && matches!(
                self.engine.request,
                Some(Request::Message(_) | Request::Choice { .. })
            )
    }

    /// The current state as a save.
    pub fn save_state(&self) -> Result<SaveFile, String> {
        let e = &self.engine;
        if !e.saves_allowed() {
            return Err("this part of the game cannot be saved".into());
        }
        let waiting = match &e.request {
            Some(Request::Message(m)) => Waiting::Message(m.clone()),
            Some(Request::Choice {
                style,
                options,
                translated,
                refs,
                variable,
                current,
            }) => Waiting::Choice {
                style: *style,
                options: options.clone(),
                translated: translated.clone(),
                refs: refs.clone(),
                variable: *variable,
                current: *current,
            },
            _ => return Err("the game can only be saved while it waits for you".into()),
        };
        let machine = self.vm.snapshot();
        let scripts = (Machine::scripts_used(&machine).into_iter())
            .map(|id| {
                (e.script_names.get(&id))
                    .map(|name| (id, name.clone()))
                    .ok_or_else(|| format!("script {id} has no known name"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(SaveFile {
            version: VERSION,
            scripts,
            machine,
            engine: EngineState {
                shown: e.shown.clone(),
                staged: e.staged.clone(),
                music: e.music,
                sound: e.looped_sound.clone(),
                speaker: e.speaker.clone(),
                speaker_translated: e.speaker_translated,
                window_visible: e.window_visible,
                date: e.date.clone(),
                chapter: e.chapter.clone(),
                history: e.history.clone(),
                history_mode: e.history_mode,
                auto_advance: e.auto_advance,
                read: e.on_read,
                waiting,
            },
            window_glyphs: (0, 0),
        })
    }

    /// Continues from a save: the machine and the engine as saved, the
    /// sound stopped and the saved music and loop cued, and the saved
    /// request waiting again. A save that cannot be read changes nothing.
    pub fn restore(&mut self, save: &SaveFile) -> Result<Request, String> {
        if save.version != VERSION {
            return Err(format!(
                "save format {} is not supported (expected {VERSION})",
                save.version
            ));
        }
        let e = &mut self.engine;
        let mut vm = Machine::new();
        let mut loaded = Vec::new();
        for name in LIBRARIES {
            let script = e.assets().script(name).map_err(|e| e.to_string())?;
            loaded.push((script.id, name.to_string()));
            vm.load_library(script);
        }
        for (id, name) in &save.scripts {
            if loaded.iter().any(|(i, _)| i == id) {
                continue;
            }
            let script = e.assets().script(name).map_err(|e| e.to_string())?;
            if script.id != *id {
                return Err(format!(
                    "{name} is script {}, the save expects {id}",
                    script.id
                ));
            }
            loaded.push((*id, name.clone()));
            vm.load_library(script);
        }
        vm.restore(&save.machine)?;
        self.vm = vm;
        for (id, name) in &loaded {
            e.loaded(*id, name);
        }

        let state = save.engine.clone();
        e.shown = state.shown;
        e.staged = state.staged;
        e.take_audio();
        for cue in [Audio::StopVoice, Audio::StopSound, Audio::StopMusic] {
            e.cue(cue);
        }
        if let Some((track, once)) = state.music
            && let Some(music) = Audio::music(track, once)
        {
            e.cue(music);
        }
        if let Some(name) = state.sound {
            e.cue(Audio::Sound {
                name,
                looping: true,
            });
        }
        e.speaker = state.speaker;
        e.speaker_translated = state.speaker_translated;
        e.window_visible = state.window_visible;
        e.date = state.date;
        e.chapter = state.chapter;
        e.history = state.history;
        e.history_mode = state.history_mode;
        e.auto_advance = state.auto_advance;
        e.on_read = state.read;
        e.skipping = false;
        e.update_skipping();
        let (request, pending) = state.waiting.request();
        e.request = Some(request.clone());
        e.pending = pending;
        Ok(request)
    }
}
