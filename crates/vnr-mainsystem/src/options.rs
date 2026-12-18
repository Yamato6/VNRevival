//! The original's own settings that VNRevival's do not cover, offered in
//! *Settings → Game*: the switches of its option screen, kept as the
//! `GAME.INI` keys they are (`ini`). The game's own `GAME.INI` gives the
//! values to start from and is never written; what the player changes
//! is kept in VNRevival's `options.json`.

use vnr_core::{GameOption, Language};

use crate::ini::Ini;

/// The switches: key, then the label and hint in English, Spanish and
/// Japanese.
const SWITCHES: [(&str, [&str; 3], [&str; 3]); 4] = [
    (
        "CGHAIR",
        ["Hair down", "Pelo suelto", "髪をおろした絵"],
        [
            "Shows the event pictures that have one in their version with the hair down.",
            "Muestra las imágenes de eventos que la tienen en su versión con el pelo suelto.",
            "イベントＣＧを髪をおろした版で表示します（ある場合）。",
        ],
    ),
    (
        "MANPU",
        ["Manga symbols", "Símbolos manga", "漫符"],
        [
            "The sweat drops, anger marks and the like over the characters.",
            "Las gotas de sudor, marcas de enfado y demás sobre los personajes.",
            "キャラクターの上に出る汗や怒りマークなどの記号です。",
        ],
    ),
    (
        "VOICE_BGMH",
        [
            "Lower music under voices",
            "Bajar la música con las voces",
            "音声再生時にBGMを下げる",
        ],
        ["", "", ""],
    ),
    (
        "CGWIPESKIP",
        [
            "No transitions while skipping",
            "Sin transiciones al saltar",
            "スキップ中は画面効果を省略",
        ],
        ["", "", ""],
    ),
];

/// The characters whose voice can be turned off (`VOICE_ONnn`), by their
/// number in `chr_set`; 19 is everyone else.
const VOICES: [(u8, &str); 16] = [
    (1, "麻由夏"),
    (2, "冬乃"),
    (3, "春瑠"),
    (4, "秋帆"),
    (5, "美織"),
    (6, "かづき"),
    (7, "星夏"),
    (8, "リコ"),
    (9, "エナ"),
    (10, "ニナ"),
    (11, "ユマ"),
    (12, "謙吾"),
    (13, "純一"),
    (14, "郁子"),
    (15, "父"),
    (17, "きのみ"),
];
const OTHERS: u8 = 19;

fn pick(language: Language, words: &[&str; 3]) -> String {
    match language {
        Language::English => words[0],
        Language::Spanish => words[1],
        Language::Japanese => words[2],
    }
    .to_string()
}

fn on_off(language: Language) -> Vec<(String, String)> {
    let words = pick(language, &["On|Off", "Sí|No", "ON|OFF"]);
    let (on, off) = words.split_once('|').unwrap_or(("1", "0"));
    vec![("1".into(), on.into()), ("0".into(), off.into())]
}

fn voice_key(n: u8) -> String {
    format!("VOICE_ON{n:02}")
}

/// Whether `id` is one of these settings.
pub fn is_setting(id: &str) -> bool {
    SWITCHES.iter().any(|s| s.0 == id)
        || VOICES.iter().any(|v| voice_key(v.0) == id)
        || voice_key(OTHERS) == id
}

/// The value `id` takes from `value`, if it is one of these settings.
pub fn parse(id: &str, value: &str) -> Result<i32, String> {
    if !is_setting(id) {
        return Err(format!("no option {id}"));
    }
    match value {
        "1" => Ok(1),
        "0" => Ok(0),
        _ => Err(format!("{id} is 0 or 1, not {value}")),
    }
}

/// The settings as `ini` has them.
pub fn fields(ini: &Ini, language: Language) -> Vec<GameOption> {
    let shipped = Ini::default();
    let field = |id: String, label: String, hint: String| GameOption {
        value: ini.get(&id).unwrap_or(1).to_string(),
        default: shipped.get(&id).unwrap_or(1).to_string(),
        id,
        label,
        max_chars: 0,
        hint: (!hint.is_empty()).then_some(hint),
        choices: on_off(language),
    };
    let mut fields: Vec<GameOption> = SWITCHES
        .iter()
        .map(|(key, label, hint)| {
            field(key.to_string(), pick(language, label), pick(language, hint))
        })
        .collect();
    let voice = pick(language, &["Voice", "Voz", "音声"]);
    for (n, name) in VOICES {
        fields.push(field(
            voice_key(n),
            format!("{voice}: {name}"),
            String::new(),
        ));
    }
    let others = pick(language, &["others", "otros", "その他"]);
    fields.push(field(
        voice_key(OTHERS),
        format!("{voice}: {others}"),
        String::new(),
    ));
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_switches_of_the_ini() {
        let mut ini = Ini::parse("[INTEGER]\nMANPU=0\n");
        let fields = fields(&ini, Language::Spanish);
        assert_eq!(fields.len(), SWITCHES.len() + VOICES.len() + 1);
        let manpu = fields.iter().find(|f| f.id == "MANPU").unwrap();
        assert_eq!((manpu.value.as_str(), manpu.default.as_str()), ("0", "1"));
        assert_eq!(parse("VOICE_ON04", "0"), Ok(0));
        assert!(parse("VOICE_ON00", "0").is_err());
        assert!(parse("MANPU", "2").is_err());
        ini.set("VOICE_ON04", 0);
        assert!(!ini.voice_on(4));
        let wipe = fields.iter().find(|f| f.id == "CGWIPESKIP").unwrap();
        assert_eq!(wipe.default, "0");
    }
}
