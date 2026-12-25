//! The hero's names as options of the game.
//!
//! The original asks for them in a dialog at every new game
//! (`Fn_NAMEENTRY` `0x100019b0` of `NameEntry.sdll`): family and given
//! name, and how each is read. VNRevival asks through the interface, and
//! they can be changed in *Settings → Game* too. What was typed last is
//! kept across games in the globals `ChangeName0n`, as in the original.

use overflow_mainsystem::xml_save::Value;
use vnr_core::{GameOption, Language};

use crate::config::NAMES;
use crate::vm::Variables;

/// Most characters of a name.
const MAX_CHARS: usize = 6;

/// The names in the order of their variables: English, Spanish, Japanese.
const LABELS: [[&str; 3]; NAMES] = [
    ["Surname", "Apellido", "姓"],
    ["Given name", "Nombre", "名"],
    ["Surname (reading)", "Apellido (lectura)", "姓（よみ）"],
    ["Given name (reading)", "Nombre (lectura)", "名（よみ）"],
];

const HINT: [&str; 3] = [
    "Voices say the hero's name only while both readings are the original ones.",
    "Las voces dicen el nombre del protagonista solo si las dos lecturas son las originales.",
    "よみが両方とも初期値のときだけ、ボイスが主人公の名前を呼びます。",
];

fn word(words: [&str; 3], language: Language) -> String {
    match language {
        Language::English => words[0],
        Language::Spanish => words[1],
        Language::Japanese => words[2],
    }
    .to_string()
}

fn variable(i: usize) -> String {
    format!("ChangeName{i:02}")
}

/// Name `i` as typed last, if ever.
pub fn typed(globals: &Variables, i: usize) -> Option<&str> {
    match globals.get(&variable(i)) {
        Some(Value::Str(name)) if !name.is_empty() => Some(name),
        _ => None,
    }
}

/// The fields of the interface; `own` are the game's names.
pub fn fields(globals: &Variables, own: &[String; NAMES], language: Language) -> Vec<GameOption> {
    (0..NAMES)
        .map(|i| GameOption {
            id: variable(i),
            label: word(LABELS[i], language),
            value: typed(globals, i).unwrap_or(&own[i]).to_string(),
            default: own[i].clone(),
            max_chars: MAX_CHARS,
            // The readings pick the voices.
            hint: (i >= 2).then(|| word(HINT, language)),
            choices: Vec::new(),
        })
        .collect()
}

/// Keeps a name; an error says why it cannot be.
pub fn set(globals: &mut Variables, id: &str, value: &str) -> Result<(), String> {
    if !(0..NAMES).any(|i| variable(i) == id) {
        return Err(format!("unknown option {id}"));
    }
    if value.is_empty() {
        return Err("it cannot be empty".into());
    }
    if value.chars().count() > MAX_CHARS {
        return Err(format!("at most {MAX_CHARS} characters"));
    }
    // `NameEntry_MaskPrivateUse` (`0x10001080`): those stand for the
    // names in the texts.
    let name = value.replace(|c| ('\u{e000}'..='\u{f8ff}').contains(&c), "?");
    globals.insert(id.to_string(), Value::Str(name));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_names_are_checked_and_kept() {
        let own = ["間", "瞬", "はざま", "しゅん"].map(String::from);
        let mut globals = Variables::new();
        let values = |globals: &Variables| {
            (fields(globals, &own, Language::English).into_iter())
                .map(|f| f.value)
                .collect::<Vec<_>>()
        };
        assert_eq!(values(&globals), own);
        set(&mut globals, "ChangeName01", "太郎\u{f8f0}").unwrap();
        assert_eq!(values(&globals), ["間", "太郎?", "はざま", "しゅん"]);
        assert!(set(&mut globals, "ChangeName01", "").is_err());
        assert!(set(&mut globals, "ChangeName01", "あいうえおかき").is_err());
        assert!(set(&mut globals, "ChangeName04", "あ").is_err());
        assert_eq!(typed(&globals, 1), Some("太郎?"));
        assert_eq!(typed(&globals, 0), None);
    }
}
