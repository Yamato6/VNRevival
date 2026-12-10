//! `OF_ADV3.INI`: the text styles (`CharNN_*`) and the settings the message
//! window uses. Read by `FUN_0041fceb` into the block at `DAT_00bb406a`.

use std::path::Path;

use vnr_core::{Color, FontFamily};

/// One `CharNN_*` group: how a character's text looks.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub name: String,
    pub kind: i32,
    /// `Voice`: this character's voices play.
    pub voice: bool,
    pub family: FontFamily,
    pub bold: bool,
    pub shadow: bool,
    pub color: Color,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: 0,
            voice: true,
            family: FontFamily::Gothic,
            bold: false,
            shadow: true,
            color: Color::rgb(240, 240, 240),
        }
    }
}

/// The settings that matter to this backend.
#[derive(Debug, Clone, PartialEq)]
pub struct Ini {
    pub styles: Vec<Style>,
    /// `MesWin_R/G/B`: the tint of the message window (`WAKUH.CHD`).
    pub window: [i32; 3],
    /// `MessageWait`: milliseconds per glyph (rounded down to 17 ms steps
    /// by `FUN_00427c97`).
    pub message_wait: i32,
    /// `AutoMessageWait`: milliseconds auto mode waits after a message.
    pub auto_wait: u32,
    /// `AutoMessageVoiceEnd`: auto mode also waits for the voice.
    pub auto_voice_end: bool,
    /// `NoReadSkip`: skipping also skips text not read yet.
    pub no_read_skip: bool,
    /// `ReturnMode`, `SpaceMode`: Enter and Space move the text on.
    pub return_mode: bool,
    pub space_mode: bool,
    /// `GrpWipeWait`: milliseconds per transition step (0 turns effects
    /// off, as does `GrpWipeFlag=0`).
    pub wipe_wait: u32,
    /// `GrpWipeFlag`.
    pub wipes: bool,
    /// `BgmWithVoiceVol50p`: music at half volume while a voice plays.
    pub duck_music: bool,
}

impl Default for Ini {
    fn default() -> Self {
        Self::parse(b"")
    }
}

impl Ini {
    /// Reads the install's `OF_ADV3.INI`; defaults when it is missing.
    pub fn load(root: &Path) -> Self {
        vnr_core::find_ci(root, "OF_ADV3.INI")
            .and_then(|p| std::fs::read(p).ok())
            .map(|d| Self::parse(&d))
            .unwrap_or_default()
    }

    /// Parses the file (Shift-JIS, `key=value` lines).
    pub fn parse(data: &[u8]) -> Self {
        let text = encoding_rs::SHIFT_JIS.decode(data).0;
        let mut values = std::collections::HashMap::new();
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                values.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        let get = |k: &str| values.get(&k.to_ascii_lowercase()).map(String::as_str);
        let int = |k: &str, d: i32| get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let mut styles = Vec::new();
        for n in 0..32 {
            let key = |f: &str| format!("Char{n:02}_{f}");
            let Some(name) = get(&key("Name")) else {
                if n >= 20 {
                    break;
                }
                styles.push(Style::default());
                continue;
            };
            let color = get(&key("FontColor"))
                .map(|c| {
                    let v: Vec<u8> = c.split(',').filter_map(|p| p.trim().parse().ok()).collect();
                    match v[..] {
                        [r, g, b] => Color::rgb(r, g, b),
                        _ => Color::rgb(240, 240, 240),
                    }
                })
                .unwrap_or(Color::rgb(240, 240, 240));
            styles.push(Style {
                name: name.to_string(),
                kind: int(&key("Type"), 0),
                voice: int(&key("Voice"), 1) != 0,
                family: if get(&key("FontName")).is_some_and(|f| f.contains('明')) {
                    FontFamily::Mincho
                } else {
                    FontFamily::Gothic
                },
                bold: int(&key("FontBold"), 0) != 0,
                shadow: int(&key("FontShadow"), 1) != 0,
                color,
            });
        }
        Self {
            styles,
            window: [int("MesWin_R", 0), int("MesWin_G", 0), int("MesWin_B", 150)],
            message_wait: int("MessageWait", 80),
            auto_wait: int("AutoMessageWait", 2000).max(0) as u32,
            auto_voice_end: int("AutoMessageVoiceEnd", 1) != 0,
            no_read_skip: int("NoReadSkip", 0) != 0,
            return_mode: int("ReturnMode", 1) != 0,
            space_mode: int("SpaceMode", 1) != 0,
            wipe_wait: int("GrpWipeWait", 15).max(0) as u32,
            wipes: int("GrpWipeFlag", 1) != 0,
            duck_music: int("BgmWithVoiceVol50p", 1) != 0,
        }
    }

    /// The style of text mode `mode` (`sys 05`), by `FUN_00426760`.
    pub fn style_index(mode: i32) -> usize {
        match mode {
            2..=0x13 => mode as usize,
            0x15 => 2,
            0x16 => 4,
            0x17 => 5,
            0x18 => 6,
            0x19 => 7,
            0x1a => 8,
            _ => 0x14,
        }
    }

    /// Style `index`, or the default one when the INI has none.
    pub fn style(&self, index: usize) -> Style {
        self.styles.get(index).cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_styles_and_window() {
        let text = encoding_rs::SHIFT_JIS
            .encode(
                "[0verflowADV3]\nChar02_Name=神楽\nChar02_Voice=1\nChar02_FontName=ＭＳ Ｐ明朝\n\
             Char02_FontBold=1\nChar02_FontColor=1,2,3\nMesWin_B=99\n",
            )
            .0;
        let ini = Ini::parse(&text);
        let s = ini.style(2);
        assert_eq!(s.name, "神楽");
        assert_eq!(s.family, FontFamily::Mincho);
        assert!(s.bold);
        assert_eq!(s.color, Color::rgb(1, 2, 3));
        assert_eq!(ini.window, [0, 0, 99]);
        assert_eq!(Ini::style_index(0x15), 2);
        assert_eq!(Ini::style_index(1), 0x14);
    }
}
