//! Mods: translations of the game's text, as in Pure Mail
//! ([`vnr_adv2::mods`]).
//!
//! Each mod is a folder in the game's mods folder
//! ([`vnr_core::mods_dir`], `<user data>/mods/pbox-<title>/`) with a
//! `mod.json` and the PO files made by `vntools adv2 text export`, either
//! next to it or in a `text/` subfolder. Those cover the messages, the
//! choices, the quiz (its questions and answers) and the typing game's
//! words (their `<漢字:かな>` readings are what the player types, so a
//! translation keeps that markup or gives plain words):
//!
//! ```json
//! { "name": "Español", "language": "es", "author": "…", "version": "1.0",
//!   "names": { "surname": "Furuya", "given": "Shō",
//!              "pure_mail": { "surname": "Ogata", "given": "Kei",
//!                             "chat_users": ["…"] } } }
//! ```
//!
//! Only `name` is required. `names` gives the names in the translation's
//! language (see [`ModNames`]).

use std::path::Path;

use overflow_adv2::text::Translation;
use vnr_core::mods::{read_info, report, text_dir};

use crate::names::ModNames;

/// What a ぷれじゃ〜ボックス mod's `mod.json` says.
pub type ModInfo = vnr_core::mods::ModInfo<ModNames>;
/// A ぷれじゃ〜ボックス mod found in the mods folder.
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

    use super::*;

    #[test]
    fn reads_the_names_of_a_mod() {
        let dir = std::env::temp_dir().join(format!("vnr-pbox-mods-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("es/text")).unwrap();
        fs::write(
            dir.join("es/mod.json"),
            r#"{"name": "Español", "version": "0.1",
                "names": {"given": "Shō", "pure_mail": {"given": "Kei"}}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("es/text/start.po"),
            "msgid \"\"\nmsgstr \"\"\n\"Language: es\\n\"\n\n\
             msgctxt \"start:3\"\nmsgid \"こんにちは\"\nmsgstr \"Hola\"\n",
        )
        .unwrap();
        let mods = list(&dir);
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].label(), "Español 0.1");
        let loaded = load(&dir, "es").unwrap();
        let names = &loaded.entry.info.names;
        assert_eq!(names.given.as_deref(), Some("Shō"));
        assert_eq!(names.pure_mail.given.as_deref(), Some("Kei"));
        assert_eq!(loaded.translation.scripts().collect::<Vec<_>>(), ["start"]);
        fs::remove_dir_all(dir).unwrap();
    }
}
