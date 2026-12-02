//! Mods: translations of a game's text, the part every engine shares.
//!
//! Each mod is a folder in the game's mods folder ([`crate::mods_dir`],
//! `<user data>/mods/<engine>-<title>/`) with a `mod.json` and the PO files
//! made by `vntools`, either next to it or in a `text/` subfolder:
//!
//! ```json
//! { "name": "Español", "language": "es", "author": "…", "version": "1.0",
//!   "description": "…", "names": { … } }
//! ```
//!
//! Only `name` is required. `names` holds the default names in the
//! translation's language; what it contains depends on the game, so it is
//! the type parameter `N`. Reading the PO files is up to each backend.

use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::DeserializeOwned;

/// The description file of a mod.
pub const INFO_FILE: &str = "mod.json";
/// The folder of the PO files, if they are not next to `mod.json`.
pub const TEXT_DIR: &str = "text";
/// Most problems of a mod printed one by one.
const MAX_REPORTED: usize = 50;

/// What `mod.json` says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ModInfo<N> {
    pub name: String,
    /// Language of the texts (ISO 639-1, such as `es`).
    pub language: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub names: N,
}

/// A mod found in the mods folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModEntry<N> {
    /// Its folder's name, which the options keep.
    pub id: String,
    pub info: ModInfo<N>,
}

impl<N> ModEntry<N> {
    /// The name shown in the interface: its name and version.
    pub fn label(&self) -> String {
        match &self.info.version {
            Some(version) if !version.trim().is_empty() => {
                format!("{} {}", self.info.name, version.trim())
            }
            _ => self.info.name.clone(),
        }
    }
}

/// Reads the `mod.json` of the mod in `dir`.
pub fn read_info<N: DeserializeOwned + Default>(dir: &Path) -> Result<ModInfo<N>, String> {
    let path = dir.join(INFO_FILE);
    let data = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut info: ModInfo<N> =
        serde_json::from_slice(&data).map_err(|e| format!("{}: {e}", path.display()))?;
    info.name = info.name.trim().to_string();
    if info.name.is_empty() {
        return Err(format!("{}: \"name\" is missing", path.display()));
    }
    Ok(info)
}

/// The mods in `dir`, by name. Folders without a valid `mod.json` are
/// reported and left out.
pub fn list<N: DeserializeOwned + Default>(dir: &Path) -> Vec<ModEntry<N>> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut mods: Vec<ModEntry<N>> = read
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let id = e.file_name().to_str()?.to_string();
            match read_info(&e.path()) {
                Ok(info) => Some(ModEntry { id, info }),
                Err(error) => {
                    eprintln!("mod {id} left out: {error}");
                    None
                }
            }
        })
        .collect();
    mods.sort_by_cached_key(|m| (m.info.name.to_lowercase(), m.id.clone()));
    mods
}

/// The folder that holds the PO files of the mod in `dir`.
pub fn text_dir(dir: &Path) -> PathBuf {
    let text = dir.join(TEXT_DIR);
    if text.is_dir() {
        text
    } else {
        dir.to_path_buf()
    }
}

/// Prints a mod's problems, the first [`MAX_REPORTED`] of them one by
/// one.
pub fn report(id: &str, issues: &[impl Display]) {
    for issue in issues.iter().take(MAX_REPORTED) {
        eprintln!("mod {id}: {issue}");
    }
    if issues.len() > MAX_REPORTED {
        eprintln!(
            "mod {id}: … and {} more problems",
            issues.len() - MAX_REPORTED
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, Deserialize, PartialEq, Eq)]
    #[serde(default)]
    struct Names {
        given: Option<String>,
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vnr-core-mods-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_mods_by_name() {
        let dir = scratch("list");
        fs::create_dir_all(dir.join("es/text")).unwrap();
        fs::write(
            dir.join("es/mod.json"),
            r#"{"name": "Español", "version": "1.0", "names": {"given": "Kei"}}"#,
        )
        .unwrap();
        fs::create_dir_all(dir.join("en")).unwrap();
        fs::write(dir.join("en/mod.json"), r#"{"name": "English"}"#).unwrap();
        // Left out: no mod.json, no name, not a folder.
        fs::create_dir_all(dir.join("empty")).unwrap();
        fs::create_dir_all(dir.join("nameless")).unwrap();
        fs::write(dir.join("nameless/mod.json"), r#"{"name": " "}"#).unwrap();
        fs::write(dir.join("notes.txt"), "x").unwrap();

        let mods: Vec<ModEntry<Names>> = list(&dir);
        let ids: Vec<&str> = mods.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["en", "es"]);
        assert_eq!(mods[1].label(), "Español 1.0");
        assert_eq!(mods[1].info.names.given.as_deref(), Some("Kei"));
        assert_eq!(mods[0].info.names, Names::default());
        assert_eq!(text_dir(&dir.join("es")), dir.join("es/text"));
        assert_eq!(text_dir(&dir.join("en")), dir.join("en"));
        assert!(list::<Names>(&dir.join("missing")).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
