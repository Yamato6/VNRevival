//! Options of ぷれじゃ〜ボックス itself, kept as `options.json` in the
//! game's data folder: whether the music plays from the recordings or as
//! MIDI (the original's `BgmType`, in its settings dialog), and the
//! minigames' options as their own screens last set them (the original
//! writes those back to its INI when it closes), and the translation in
//! use (see [`crate::mods`]).

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use vnr_core::{GameOption, Language};

use crate::game::MinigameOptions;

const FILE: &str = "options.json";
/// The option's id, and its values.
pub const MUSIC: &str = "music";
const RECORDED: &str = "pcm";
const MIDI: &str = "midi";

/// The game's options.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameOptions {
    /// Music as MIDI; `None` follows the game's INI.
    pub midi_music: Option<bool>,
    /// The minigames' options; `None` follows the game's INI.
    pub minigames: Option<MinigameOptions>,
    /// The mod whose translation is used (its folder name); `None` shows
    /// the original text.
    pub translation: Option<String>,
}

impl GameOptions {
    /// Reads the options from `dir`; defaults if there are none.
    pub fn load(dir: &Path) -> Self {
        (fs::read(dir.join(FILE)).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub fn store(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        fs::write(dir.join(FILE), json)
    }

    /// The options as the interface shows them; `ini_midi` is the INI's
    /// choice of music.
    pub fn fields(&self, language: Language, ini_midi: bool) -> Vec<GameOption> {
        let (label, recorded, midi, hint) = match language {
            Language::English => (
                "Music",
                "Recorded",
                "MIDI",
                "Tracks without a MIDI version play recorded.",
            ),
            Language::Spanish => (
                "Música",
                "Grabada",
                "MIDI",
                "Las pistas sin versión MIDI suenan grabadas.",
            ),
            Language::Japanese => (
                "ＢＧＭ",
                "ＰＣＭ",
                "ＭＩＤＩ",
                "ＭＩＤＩ版のない曲はＰＣＭで再生します。",
            ),
        };
        let value = |midi| if midi { MIDI } else { RECORDED }.to_string();
        vec![GameOption {
            id: MUSIC.into(),
            label: label.into(),
            value: value(self.midi_music.unwrap_or(ini_midi)),
            default: value(ini_midi),
            max_chars: 0,
            hint: Some(hint.into()),
            choices: vec![
                (RECORDED.into(), recorded.into()),
                (MIDI.into(), midi.into()),
            ],
        }]
    }

    /// Changes option `id`.
    pub fn set(&mut self, id: &str, value: &str) -> Result<(), String> {
        self.midi_music = Some(match (id, value) {
            (MUSIC, MIDI) => true,
            (MUSIC, RECORDED) => false,
            (MUSIC, _) => return Err(format!("unknown value {value}")),
            _ => return Err(format!("unknown option {id}")),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_music_follows_the_ini_until_it_is_chosen() {
        let dir = std::env::temp_dir().join(format!("vnr-pbox-options-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut options = GameOptions::load(&dir);
        let value = |o: &GameOptions, ini| o.fields(Language::English, ini)[0].value.clone();
        assert_eq!(
            (value(&options, false), value(&options, true)),
            (RECORDED.into(), MIDI.into())
        );
        options.set(MUSIC, MIDI).unwrap();
        options.minigames = Some(MinigameOptions {
            quiz_level: 2,
            typing: [1, 4, 10],
            ..Default::default()
        });
        options.translation = Some("es".into());
        assert!(options.set(MUSIC, "cd").is_err() && options.set("nope", MIDI).is_err());
        options.store(&dir).unwrap();
        assert_eq!(GameOptions::load(&dir), options);
        assert_eq!(value(&options, false), MIDI);
        fs::remove_dir_all(dir).unwrap();
    }
}
