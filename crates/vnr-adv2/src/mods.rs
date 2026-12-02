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

use std::path::Path;

use overflow_adv2::text::Translation;
pub use vnr_core::mods::report;
use vnr_core::mods::{read_info, text_dir};

use crate::names::ModNames;

/// What a Pure Mail mod's `mod.json` says.
pub type ModInfo = vnr_core::mods::ModInfo<ModNames>;
/// A Pure Mail mod found in the mods folder.
pub type ModEntry = vnr_core::mods::ModEntry<ModNames>;

/// The mods in `dir`, by name (see [`vnr_core::mods::list`]).
pub fn list(dir: &Path) -> Vec<ModEntry> {
    vnr_core::mods::list(dir)
}

/// A mod read to be used.
#[derive(Debug, Clone)]
pub struct LoadedMod {
    pub entry: ModEntry,
    pub translation: Translation,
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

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
