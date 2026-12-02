//! Mods: translations of the game's text.
//!
//! Each mod is a folder in the game's mods folder
//! ([`vnr_core::mods_dir`], `<user data>/mods/<engine>-<title>/`) with a
//! `mod.json` and the PO files made by `vntools adv2 text export`, either
//! next to it or in a `text/` subfolder:
//!
//! ```json
//! { "name": "Español", "language": "es", "author": "…", "version": "1.0",
//!   "description": "…",
//!   "names": { "surname": "Ogata", "given": "Kei", "handle": "A,W",
//!              "cousin": "Ayumu", "chat_users": ["…"] } }
//! ```
//!
//! Only `name` is required. `names` gives the defaults in the translation's
//! language (see [`NameDefaults`](crate::names::NameDefaults)).

use std::fs;
use std::path::{Path, PathBuf};

use overflow_adv2::text::{Issue, Translation};
use serde::Deserialize;

use crate::names::ModNames;

/// The description file of a mod.
const INFO_FILE: &str = "mod.json";
/// The folder of the PO files, if they are not next to `mod.json`.
const TEXT_DIR: &str = "text";
/// Most problems of a mod printed one by one.
const MAX_REPORTED: usize = 50;

/// What `mod.json` says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ModInfo {
    pub name: String,
    /// Language of the texts (ISO 639-1, such as `es`).
    pub language: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub names: ModNames,
}

/// A mod found in the mods folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModEntry {
    /// Its folder's name, which the options keep.
    pub id: String,
    pub info: ModInfo,
}

impl ModEntry {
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

fn read_info(dir: &Path) -> Result<ModInfo, String> {
    let path = dir.join(INFO_FILE);
    let data = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut info: ModInfo =
        serde_json::from_slice(&data).map_err(|e| format!("{}: {e}", path.display()))?;
    info.name = info.name.trim().to_string();
    if info.name.is_empty() {
        return Err(format!("{}: \"name\" is missing", path.display()));
    }
    Ok(info)
}

/// The mods in `dir`, by name. Folders without a valid `mod.json` are
/// reported and left out.
pub fn list(dir: &Path) -> Vec<ModEntry> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut mods: Vec<ModEntry> = read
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

/// A mod read to be used.
#[derive(Debug, Clone)]
pub struct LoadedMod {
    pub entry: ModEntry,
    pub translation: Translation,
}

/// The folder that holds a mod's PO files.
fn text_dir(dir: &Path) -> PathBuf {
    let text = dir.join(TEXT_DIR);
    if text.is_dir() {
        text
    } else {
        dir.to_path_buf()
    }
}

/// Reads mod `id` of `dir`. Problems in its PO files are printed; the
/// messages that could be read are used.
pub fn load(dir: &Path, id: &str) -> Result<LoadedMod, String> {
    let root = dir.join(id);
    let info = read_info(&root)?;
    let text = text_dir(&root);
    let (translation, issues) =
        Translation::load_dir(&text).map_err(|e| format!("{}: {e}", text.display()))?;
    report(id, &issues);
    if translation.is_empty() {
        eprintln!("mod {id}: no translated text in {}", text.display());
    }
    Ok(LoadedMod {
        entry: ModEntry {
            id: id.to_string(),
            info,
        },
        translation,
    })
}

/// Prints a mod's problems, the first [`MAX_REPORTED`] of them one by
/// one.
pub fn report(id: &str, issues: &[Issue]) {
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

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vnr-mods-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const PO: &str = "msgid \"\"\nmsgstr \"\"\n\"Language: es\\n\"\n\n\
                      msgctxt \"start:3\"\nmsgid \"こんにちは\"\nmsgstr \"Hola\"\n";

    #[test]
    fn lists_and_loads_mods() {
        let dir = scratch("list");
        fs::create_dir_all(dir.join("es/text")).unwrap();
        fs::write(
            dir.join("es/mod.json"),
            r#"{"name": "Español", "version": "1.0", "names": {"given": "Kei"}}"#,
        )
        .unwrap();
        fs::write(dir.join("es/text/start.po"), PO).unwrap();
        fs::create_dir_all(dir.join("en")).unwrap();
        fs::write(dir.join("en/mod.json"), r#"{"name": "English"}"#).unwrap();
        fs::write(dir.join("en/start.po"), PO).unwrap();
        // Left out: no mod.json, no name, not a folder.
        fs::create_dir_all(dir.join("empty")).unwrap();
        fs::create_dir_all(dir.join("nameless")).unwrap();
        fs::write(dir.join("nameless/mod.json"), r#"{"name": " "}"#).unwrap();
        fs::write(dir.join("notes.txt"), "x").unwrap();

        let mods = list(&dir);
        let ids: Vec<&str> = mods.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["en", "es"]);
        assert_eq!(mods[1].label(), "Español 1.0");
        assert_eq!(mods[1].info.names.given.as_deref(), Some("Kei"));

        for id in ["en", "es"] {
            let loaded = load(&dir, id).unwrap();
            assert_eq!(loaded.translation.scripts().collect::<Vec<_>>(), ["start"]);
        }
        assert!(load(&dir, "empty").is_err());
        assert!(list(&dir.join("missing")).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
