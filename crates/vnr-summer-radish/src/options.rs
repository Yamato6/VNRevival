//! The original's settings that VNRevival's do not cover, offered in
//! *Settings → Game*: the pages ボイス and ヘア of `環境設定`
//! (`Config.sdll`), a switch for each character that has it.
//!
//! `CONFIG.INI` and the original's `SAVE\SMRADISH.INI` give the values to
//! start from; what the player changes is kept in VNRevival's
//! `options.json`.

use vnr_core::{GameOption, Language};

use crate::config::{Character, Config};

fn pick(language: Language, words: [&'static str; 3]) -> &'static str {
    match language {
        Language::English => words[0],
        Language::Spanish => words[1],
        Language::Japanese => words[2],
    }
}

fn voice_key(i: usize) -> String {
    format!("CHR{i:03}VoiceFlag")
}

fn hair_key(i: usize) -> String {
    format!("CHR{i:03}CgFlag")
}

/// The switches of `config`; `shipped` has the game's own values.
pub fn fields(config: &Config, shipped: &Config, language: Language) -> Vec<GameOption> {
    let number = |on: bool| if on { "1" } else { "0" }.to_string();
    let choices = vec![
        ("1".to_string(), pick(language, ["On", "Sí", "あり"]).into()),
        (
            "0".to_string(),
            pick(language, ["Off", "No", "なし"]).into(),
        ),
    ];
    let page = |what: &str,
                key: fn(usize) -> String,
                value: fn(&Character) -> Option<bool>|
     -> Vec<GameOption> {
        (config.characters.iter().zip(&shipped.characters))
            .enumerate()
            .filter_map(|(i, (now, own))| {
                Some(GameOption {
                    id: key(i),
                    label: format!("{what}: {}", now.name),
                    value: number(value(now)?),
                    default: number(value(own)?),
                    max_chars: 0,
                    hint: None,
                    choices: choices.clone(),
                })
            })
            .collect()
    };
    let voice = pick(language, ["Voice", "Voz", "音声"]);
    let hair = pick(language, ["Body hair", "Vello", "アンダーヘア"]);
    let mut fields = page(voice, voice_key, |c| c.voice);
    fields.extend(page(hair, hair_key, |c| c.hair));
    fields
}

/// The value of a switch as the interface gives it.
pub fn parse(value: &str) -> Result<bool, String> {
    match value {
        "1" => Ok(true),
        "0" => Ok(false),
        _ => Err(format!("a switch is 0 or 1, not {value}")),
    }
}

/// Changes a switch of `config`; `false` if there is none called `id`.
pub fn set(config: &mut Config, id: &str, on: bool) -> bool {
    for (i, c) in config.characters.iter_mut().enumerate() {
        let switch = if id == voice_key(i) {
            &mut c.voice
        } else if id == hair_key(i) {
            &mut c.hair
        } else {
            continue;
        };
        if switch.is_some() {
            *switch = Some(on);
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use vnr_core::Color;

    #[test]
    fn only_characters_with_the_option_have_a_switch() {
        let character = |name: &str, voice, hair| Character {
            name: name.into(),
            color: Color::WHITE,
            face: Default::default(),
            size: 28,
            voice,
            hair,
        };
        let shipped = Config {
            names: Default::default(),
            player: true,
            profile: None,
            characters: vec![
                character("瞬", None, None),
                character("神楽", Some(true), Some(true)),
                character("藍", Some(true), None),
            ],
        };
        let mut config = shipped.clone();
        assert!(set(&mut config, "CHR001CgFlag", false));
        assert!(!set(&mut config, "CHR000VoiceFlag", false));
        assert!(!set(&mut config, "CHR002CgFlag", false));
        let fields = fields(&config, &shipped, Language::Spanish);
        let shown: Vec<_> = (fields.iter())
            .map(|f| (f.label.as_str(), f.value.as_str(), f.default.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Voz: 神楽", "1", "1"),
                ("Voz: 藍", "1", "1"),
                ("Vello: 神楽", "0", "1")
            ]
        );
        assert!(parse("2").is_err());
    }
}
