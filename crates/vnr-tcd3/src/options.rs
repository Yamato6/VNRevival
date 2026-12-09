//! Options of the game in VNRevival that the original does not have, kept
//! as `options.json` in the game's data folder:
//!
//! * the translation in use (see [`vnr_core::mods`]).
//!
//! The original's own settings live in `system.json` ([`crate::system`]).

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

const FILE: &str = "options.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameOptions {
    /// The id (folder) of the translation mod, `None` for the original
    /// text.
    pub translation: Option<String>,
}

impl GameOptions {
    pub fn load(dir: &Path) -> Self {
        fs::read(dir.join(FILE))
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default()
    }

    pub fn store(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        fs::write(dir.join(FILE), json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_round_trip() {
        let dir = std::env::temp_dir().join(format!("vnr-tcd3-options-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(GameOptions::load(&dir), GameOptions::default());
        let options = GameOptions {
            translation: Some("es".into()),
        };
        options.store(&dir).unwrap();
        assert_eq!(GameOptions::load(&dir), options);
        let _ = fs::remove_dir_all(&dir);
    }
}
