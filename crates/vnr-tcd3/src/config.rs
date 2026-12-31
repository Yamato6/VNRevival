//! The settings screen (システム設定, `Vm_Frame` state `0x14`, `0x417e90`):
//! ten rows of choices, six sliders, the sound tests and mutes, and the
//! buttons 初期化, ゲーム終了, タイトル and 戻る. The title opens it on
//! `CONF_MAIN2`, where ゲーム終了 and タイトル are off.
//!
//! Positions and pictures are the tables the function reads
//! (`0x45a1f8`–`0x45a8b4`). Every button is a picture shown under the
//! pointer (`0x21c`), the chosen value of each row stays lit (`0x226`) and
//! the row's caption lights while the pointer is on one of its buttons
//! (`CONF_TSEL*`). A slider is `CONF_BAR` cut to the value with the knob
//! `CONF_SLIDE` at its end, 0–200 pixels for 0–100 %.
//!
//! The settings VNRevival also has (screen mode, volumes, text speed, auto
//! mode, window opacity, skipping unread text, waiting for the voice) are
//! VNRevival's; the others are kept in the settings block of the game's
//! system data (see [`Options`]).

use vnr_core::settings::MAX_LEVEL;
use vnr_core::{Canvas, Settings, Sprite};

use crate::assets::Assets;

/// A hit box: x, y, width, height.
type Rect = (i32, i32, u32, u32);

/// The buttons (`0x45a1f8`): 0–20 the choices of the ten rows, 21–26 the
/// sliders, 27 and 28 the effect and voice tests, 29–31 the mutes, 32
/// 初期化, 33 ゲーム終了, 34 タイトル, 35 戻る.
const BUTTONS: [Rect; 36] = [
    (203, 60, 88, 24),
    (335, 60, 54, 24),
    (218, 105, 54, 24),
    (334, 105, 54, 24),
    (218, 149, 54, 24),
    (332, 149, 54, 24),
    (210, 192, 72, 24),
    (333, 192, 54, 24),
    (220, 257, 54, 24),
    (332, 257, 54, 24),
    (645, 61, 54, 24),
    (733, 61, 54, 24),
    (645, 105, 54, 24),
    (735, 105, 54, 24),
    (645, 153, 54, 24),
    (735, 153, 54, 24),
    (645, 208, 54, 24),
    (733, 208, 54, 24),
    (645, 259, 54, 24),
    (733, 259, 54, 24),
    (653, 286, 136, 24),
    (59, 357, 220, 21),
    (59, 426, 220, 21),
    (59, 497, 220, 21),
    (450, 358, 220, 21),
    (450, 428, 220, 21),
    (450, 498, 220, 21),
    (511, 399, 54, 24),
    (511, 469, 54, 24),
    (711, 355, 54, 24),
    (711, 425, 54, 24),
    (711, 494, 54, 24),
    (635, 19, 114, 28),
    (367, 544, 114, 28),
    (501, 544, 114, 28),
    (635, 544, 114, 28),
];

/// The picture of each button and where it goes (`0x45a558`, `0x45a438`);
/// the sliders have none. The same pictures mark the chosen values.
const PICTURES: [(Option<&str>, (i32, i32)); 36] = [
    (Some("GD\\SYS\\CONF_SEL01"), (203, 60)),
    (Some("GD\\SYS\\CONF_SEL02"), (335, 60)),
    (Some("GD\\SYS\\CONF_SEL03"), (218, 105)),
    (Some("GD\\SYS\\CONF_SEL04"), (334, 105)),
    (Some("GD\\SYS\\CONF_SEL05"), (218, 149)),
    (Some("GD\\SYS\\CONF_SEL06"), (332, 149)),
    (Some("GD\\SYS\\CONF_SEL07"), (210, 192)),
    (Some("GD\\SYS\\CONF_SEL17"), (333, 192)),
    (Some("GD\\SYS\\CONF_SEL03"), (220, 257)),
    (Some("GD\\SYS\\CONF_SEL04"), (332, 257)),
    (Some("GD\\SYS\\CONF_SEL03"), (645, 61)),
    (Some("GD\\SYS\\CONF_SEL04"), (733, 61)),
    (Some("GD\\SYS\\CONF_SEL08"), (645, 105)),
    (Some("GD\\SYS\\CONF_SEL09"), (735, 105)),
    (Some("GD\\SYS\\CONF_SEL08"), (645, 153)),
    (Some("GD\\SYS\\CONF_SEL09"), (735, 153)),
    (Some("GD\\SYS\\CONF_SEL03"), (645, 208)),
    (Some("GD\\SYS\\CONF_SEL04"), (733, 208)),
    (Some("GD\\SYS\\CONF_SEL03"), (645, 259)),
    (Some("GD\\SYS\\CONF_SEL04"), (733, 259)),
    (Some("GD\\SYS\\CONF_SEL10"), (653, 286)),
    (None, (59, 357)),
    (None, (59, 426)),
    (None, (59, 497)),
    (None, (450, 358)),
    (None, (450, 428)),
    (None, (450, 498)),
    (Some("GD\\SYS\\CONF_SEL12"), (511, 399)),
    (Some("GD\\SYS\\CONF_SEL12"), (511, 469)),
    (Some("GD\\SYS\\CONF_SEL11"), (711, 355)),
    (Some("GD\\SYS\\CONF_SEL11"), (711, 425)),
    (Some("GD\\SYS\\CONF_SEL11"), (711, 494)),
    (Some("GD\\SYS\\CONF_SEL13"), (633, 17)),
    (Some("GD\\SYS\\CONF_SEL14"), (365, 542)),
    (Some("GD\\SYS\\CONF_SEL15"), (499, 542)),
    (Some("GD\\SYS\\CONF_SEL16"), (633, 542)),
];

/// The row captions (`0x45a788`, `0x45a708`).
const CAPTIONS: [(&str, (i32, i32)); 16] = [
    ("GD\\SYS\\CONF_TSEL1", (16, 63)),
    ("GD\\SYS\\CONF_TSEL1", (16, 107)),
    ("GD\\SYS\\CONF_TSEL1", (16, 150)),
    ("GD\\SYS\\CONF_TSEL1", (16, 193)),
    ("GD\\SYS\\CONF_TSEL4", (16, 239)),
    ("GD\\SYS\\CONF_TSEL2", (404, 63)),
    ("GD\\SYS\\CONF_TSEL2", (404, 108)),
    ("GD\\SYS\\CONF_TSEL2", (404, 153)),
    ("GD\\SYS\\CONF_TSEL5", (404, 197)),
    ("GD\\SYS\\CONF_TSEL2", (404, 261)),
    ("GD\\SYS\\CONF_TSEL1", (16, 325)),
    ("GD\\SYS\\CONF_TSEL1", (16, 396)),
    ("GD\\SYS\\CONF_TSEL1", (16, 467)),
    ("GD\\SYS\\CONF_TSEL3", (404, 327)),
    ("GD\\SYS\\CONF_TSEL3", (404, 397)),
    ("GD\\SYS\\CONF_TSEL3", (404, 467)),
];

/// The caption each button lights (`0x45a7c8`).
const CAPTION_OF: [i8; 36] = [
    0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 9, 10, 11, 12, 13, 14, 15, 14, 15,
    13, 14, 15, -1, -1, -1, -1,
];

/// The ten rows of choices: first button, number of choices, setting.
/// スクリーンモード, 画面エフェクト, 文章の表示形式, 早送りモード,
/// 音声再生時にBGM音量を落とす, クリックでの音声停止, 選択肢後の早送り,
/// 選択肢後の自動送り, 自動送り中のクリックで自動送り解除,
/// 自動送り中の音声待機時間.
const ROWS: [(usize, usize, usize); 10] = [
    (0, 2, 7),
    (2, 2, 8),
    (4, 2, 16),
    (6, 2, 14),
    (8, 2, 17),
    (10, 2, 18),
    (12, 2, 19),
    (14, 2, 20),
    (16, 2, 21),
    (18, 3, 22),
];

/// Where the sliders start (`0x45a860`, `0x45a878`): 文章の表示速度,
/// 自動送り待機時間, ウィンドウ透過率, 音楽, 効果音, 音声.
const SLIDERS: [(i32, i32); 6] = [
    (59, 357),
    (59, 426),
    (59, 497),
    (450, 358),
    (450, 428),
    (450, 498),
];
/// A slider's travel, in pixels (twice the percentage).
const TRAVEL: i32 = 200;
/// The knob's width.
const KNOB: i32 = 21;

/// The setting each mute button flips: music, effects, voice (buttons
/// 29–31; settings 4, 6, 5).
const MUTES: [usize; 3] = [4, 6, 5];

/// The test sounds (`0x45a890`, `0x45a894`).
pub const TEST_EFFECT: &str = "SE\\SE_03";
pub const TEST_VOICES: [&str; 5] = [
    "VO\\AI_VP01",
    "VO\\ASU_VP01",
    "VO\\YUU_VP01",
    "VO\\AMA_VP01",
    "VO\\FUM_SV04",
];

/// The confirmations (`0x45a8a8`), and where they and their buttons are.
const CONFIRMS: [&str; 3] = [
    "GD\\SYS\\KAKUNIN_SHIORI_BASE",
    "GD\\SYS\\KAKUNIN_EXIT_BASE",
    "GD\\SYS\\KAKUNIN_SHOKIKA_BASE",
];
const CONFIRM_AT: (i32, i32) = (0x128, 0xf6);
const CONFIRM_BUTTONS: [(&str, (i32, i32), Rect); 2] = [
    ("GD\\SYS\\KAKUNIN_YES_ON", (313, 315), (313, 315, 82, 25)),
    ("GD\\SYS\\KAKUNIN_NO_ON", (407, 315), (405, 315, 82, 25)),
];

/// The settings block's defaults (`Config_Defaults`, `0x417ca0`).
pub fn defaults(settings: &mut [u32]) {
    let values: [(usize, u32); 22] = [
        (1, 100),
        (2, 100),
        (3, 100),
        (4, 0),
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 30),
        (10, 50),
        (11, 70),
        (12, 0),
        (13, 0),
        (14, 0),
        (15, 0),
        (16, 0),
        (17, 1),
        (18, 0),
        (19, 1),
        (20, 1),
        (21, 0),
        (22, 0),
    ];
    for (i, v) in values {
        if let Some(s) = settings.get_mut(i) {
            *s = v;
        }
    }
}

/// The engine's own settings, from the settings block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    /// Music, voice and effects muted (settings 4, 5, 6).
    pub mute: [bool; 3],
    /// 画面エフェクト なし (setting 8): transitions are cuts.
    pub no_effects: bool,
    /// Vertical writing (setting 16).
    pub vertical: bool,
    /// The music and effects drop to 70 % under a voice (setting 17 = 0,
    /// `0x42baf0`).
    pub duck: bool,
    /// Skipping goes on after a choice (setting 19 = 1).
    pub skip_after_choice: bool,
    /// Auto mode goes on after a choice (setting 20 = 1).
    pub auto_after_choice: bool,
    /// A click ends auto mode (setting 21 = 0).
    pub click_ends_auto: bool,
}

impl Options {
    pub fn read(settings: &[u32]) -> Self {
        let at = |i: usize| settings.get(i).copied().unwrap_or(0);
        Self {
            mute: [at(4) != 0, at(5) != 0, at(6) != 0],
            no_effects: at(8) != 0,
            vertical: at(16) != 0,
            duck: at(17) == 0,
            skip_after_choice: at(19) != 0,
            auto_after_choice: at(20) != 0,
            click_ends_auto: at(21) == 0,
        }
    }
}

/// What the screen asks of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// The settings changed: take [`Config::values`] and [`Config::player`].
    Changed,
    TestEffect,
    TestVoice,
    Close,
    /// タイトル, confirmed.
    ToTitle,
    /// ゲーム終了, confirmed.
    Quit,
}

/// What the player did this frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Input {
    pub pointer: Option<(i32, i32)>,
    /// The left button went down.
    pub press: bool,
    /// The left button went up.
    pub release: bool,
    /// Right click or Escape.
    pub back: bool,
    /// Wheel steps, up positive.
    pub wheel: i32,
}

fn contains((x, y, w, h): Rect, (px, py): (i32, i32)) -> bool {
    px >= x && py >= y && px < x + w as i32 && py < y + h as i32
}

/// The left `width` pixels of `sprite`.
fn crop(sprite: &Sprite, width: u32) -> Sprite {
    let width = width.min(sprite.width);
    let row = sprite.width as usize * 4;
    let pixels = sprite
        .pixels
        .chunks_exact(row)
        .flat_map(|r| &r[..width as usize * 4])
        .copied()
        .collect();
    Sprite::from_rgba(width, sprite.height, pixels)
}

fn level_of(px: i32) -> u8 {
    ((px.clamp(0, TRAVEL) + 10) / 20) as u8
}

/// The settings screen.
#[derive(Debug, Clone)]
pub struct Config {
    /// Opened from the title (`CONF_MAIN2`).
    pub title: bool,
    /// The settings block as shown.
    pub values: Vec<u32>,
    /// VNRevival's settings as shown.
    pub player: Settings,
    /// Each slider's knob, 0–200.
    knobs: [i32; 6],
    hover: Option<usize>,
    /// The slider dragged, and where on the knob it was taken.
    drag: Option<(usize, i32)>,
    /// The confirmation open (0 title, 1 quit, 2 defaults) and its button
    /// under the pointer.
    confirm: Option<(usize, Option<usize>)>,
}

impl Config {
    pub fn new(title: bool, values: &[u32], player: &Settings) -> Self {
        let mut config = Self {
            title,
            values: values.to_vec(),
            player: player.clone(),
            knobs: [0; 6],
            hover: None,
            drag: None,
            confirm: None,
        };
        config.values.resize(100, 0);
        config.sync();
        config
    }

    /// Brings the shown settings in line with VNRevival's.
    fn sync(&mut self) {
        let p = &self.player;
        let v = &mut self.values;
        v[7] = u32::from(p.fullscreen);
        v[14] = u32::from(p.skip_unread);
        v[18] = u32::from(p.keep_voice);
        if p.wait_voice {
            v[22] = 0;
        } else if v[22] == 0 {
            v[22] = 1;
        }
        let px = |level: u8| i32::from(level.min(MAX_LEVEL)) * 20;
        self.knobs = [
            px(p.text_speed),
            px(MAX_LEVEL - p.auto_speed.min(MAX_LEVEL)),
            px(p.window),
            px(p.music),
            px(p.sound),
            px(p.voice),
        ];
        self.knobs_to_values();
    }

    fn knobs_to_values(&mut self) {
        let pc = |px: i32| (px.clamp(0, TRAVEL) / 2) as u32;
        let k = self.knobs;
        let v = &mut self.values;
        v[9] = 100 - pc(k[0]);
        v[10] = pc(k[1]);
        v[11] = pc(k[2]);
        v[1] = pc(k[3]);
        v[3] = pc(k[4]);
        v[2] = pc(k[5]);
    }

    /// Takes a slider's knob into VNRevival's settings.
    fn slide(&mut self, slider: usize, px: i32) {
        let px = px.clamp(0, TRAVEL);
        self.knobs[slider] = px;
        let level = level_of(px);
        let p = &mut self.player;
        match slider {
            0 => p.text_speed = level,
            1 => p.auto_speed = MAX_LEVEL - level,
            2 => p.window = level,
            3 => p.music = level,
            4 => p.sound = level,
            _ => p.voice = level,
        }
        self.knobs_to_values();
    }

    /// Back to the defaults (`Config_Defaults`): the block's, and
    /// VNRevival's settings that match them.
    fn reset(&mut self) {
        defaults(&mut self.values);
        let p = &mut self.player;
        p.fullscreen = false;
        p.skip_unread = false;
        p.keep_voice = false;
        p.wait_voice = true;
        p.text_speed = 7;
        p.auto_speed = 5;
        p.window = 7;
        p.music = MAX_LEVEL;
        p.sound = MAX_LEVEL;
        p.voice = MAX_LEVEL;
        self.sync();
    }

    /// Whether button `i` can be used.
    fn enabled(&self, i: usize) -> bool {
        !(self.title && (i == 33 || i == 34))
    }

    /// The row of choice button `i`, and which choice it is.
    fn row_of(i: usize) -> Option<(usize, usize)> {
        ROWS.iter()
            .position(|&(first, n, _)| (first..first + n).contains(&i))
            .map(|r| (r, i - ROWS[r].0))
    }

    /// Whether button `i` shows a value now in force (lit for good).
    fn chosen(&self, i: usize) -> bool {
        match i {
            0..=20 => {
                Self::row_of(i).is_some_and(|(r, choice)| self.values[ROWS[r].2] == choice as u32)
            }
            29..=31 => self.values[MUTES[i - 29]] != 0,
            _ => false,
        }
    }

    fn at(&self, p: (i32, i32)) -> Option<usize> {
        (0..BUTTONS.len()).find(|&i| self.enabled(i) && contains(BUTTONS[i], p))
    }

    pub fn input(&mut self, input: Input) -> Vec<Reply> {
        let mut replies = Vec::new();
        if let Some((kind, hover)) = &mut self.confirm {
            if let Some(p) = input.pointer {
                *hover = CONFIRM_BUTTONS.iter().position(|b| contains(b.2, p));
            }
            if input.back {
                self.confirm = None;
            } else if input.press {
                let kind = *kind;
                match *hover {
                    Some(0) => {
                        self.confirm = None;
                        match kind {
                            0 => replies.push(Reply::ToTitle),
                            1 => replies.push(Reply::Quit),
                            _ => {
                                self.reset();
                                replies.push(Reply::Changed);
                            }
                        }
                    }
                    Some(_) => self.confirm = None,
                    None => {}
                }
            }
            return replies;
        }
        if let Some((slider, grip)) = self.drag {
            if let Some((x, _)) = input.pointer {
                self.slide(slider, x - SLIDERS[slider].0 - grip);
                replies.push(Reply::Changed);
            }
            if input.release {
                self.drag = None;
                // The knob settles on the level it gave.
                self.knobs[slider] = i32::from(level_of(self.knobs[slider])) * 20;
            }
            return replies;
        }
        if let Some(p) = input.pointer {
            self.hover = self.at(p);
        }
        if input.back {
            replies.push(Reply::Close);
            return replies;
        }
        if input.wheel != 0
            && let Some(i @ 21..=26) = self.hover
        {
            let slider = i - 21;
            let level = i32::from(level_of(self.knobs[slider])) + input.wheel.signum();
            self.slide(slider, level.clamp(0, 10) * 20);
            replies.push(Reply::Changed);
        }
        if !input.press {
            return replies;
        }
        let Some(i) = self.hover else {
            return replies;
        };
        match i {
            0..=20 => {
                if let Some((r, choice)) = Self::row_of(i) {
                    let (_, _, setting) = ROWS[r];
                    if self.values[setting] != choice as u32 {
                        self.values[setting] = choice as u32;
                        let on = choice != 0;
                        match setting {
                            7 => self.player.fullscreen = on,
                            14 => self.player.skip_unread = on,
                            18 => self.player.keep_voice = on,
                            22 => self.player.wait_voice = !on,
                            _ => {}
                        }
                        replies.push(Reply::Changed);
                    }
                }
            }
            21..=26 => {
                let slider = i - 21;
                let (x, _) = SLIDERS[slider];
                let px = input.pointer.map_or(x, |p| p.0) - x;
                let knob = self.knobs[slider];
                // Taken by the knob, or the knob jumps under the pointer.
                let grip = if px >= knob && px < knob + KNOB {
                    px - knob
                } else {
                    self.slide(slider, px - 10);
                    replies.push(Reply::Changed);
                    10
                };
                self.drag = Some((slider, grip));
            }
            27 => replies.push(Reply::TestEffect),
            28 => replies.push(Reply::TestVoice),
            29..=31 => {
                let s = MUTES[i - 29];
                self.values[s] ^= 1;
                replies.push(Reply::Changed);
            }
            32 => self.confirm = Some((2, None)),
            33 => self.confirm = Some((1, None)),
            34 => self.confirm = Some((0, None)),
            _ => replies.push(Reply::Close),
        }
        replies
    }

    pub fn draw(&self, canvas: &mut Canvas, assets: &mut Assets) {
        let mut put = |canvas: &mut Canvas, name: &str, (x, y): (i32, i32)| {
            if let Some(sprite) = assets.picture(name) {
                canvas.draw(&sprite, x, y, 255);
            }
        };
        let base = if self.title {
            "GD\\SYS\\CONF_MAIN2"
        } else {
            "GD\\SYS\\CONF_MAIN"
        };
        put(canvas, base, (0, 0));
        let hover = if self.confirm.is_some() {
            None
        } else {
            self.drag.map(|(s, _)| 21 + s).or(self.hover)
        };
        if let Some(i) = hover
            && let Ok(c) = usize::try_from(CAPTION_OF[i])
        {
            put(canvas, CAPTIONS[c].0, CAPTIONS[c].1);
        }
        for (i, (picture, at)) in PICTURES.iter().enumerate() {
            if let Some(picture) = picture
                && (self.chosen(i) || hover == Some(i))
            {
                put(canvas, picture, *at);
            }
        }
        for (slider, &(x, y)) in SLIDERS.iter().enumerate() {
            let knob = self.knobs[slider];
            if let Some(bar) = assets.picture("GD\\SYS\\CONF_BAR")
                && knob > 0
            {
                canvas.draw(&crop(&bar, knob as u32), x + 10, y + 7, 255);
            }
            if let Some(sprite) = assets.picture("GD\\SYS\\CONF_SLIDE") {
                canvas.draw(&sprite, x + knob, y, 255);
            }
        }
        if let Some((kind, hover)) = self.confirm {
            let mut put = |name: &str, (x, y): (i32, i32)| {
                if let Some(sprite) = assets.picture(name) {
                    canvas.draw(&sprite, x, y, 255);
                }
            };
            put(CONFIRMS[kind], CONFIRM_AT);
            if let Some(b) = hover {
                put(CONFIRM_BUTTONS[b].0, CONFIRM_BUTTONS[b].1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(config: &mut Config, (x, y, w, h): Rect) -> Vec<Reply> {
        let p = (x + w as i32 / 2, y + h as i32 / 2);
        config.input(Input {
            pointer: Some(p),
            ..Input::default()
        });
        config.input(Input {
            pointer: Some(p),
            press: true,
            ..Input::default()
        })
    }

    #[test]
    fn choices_sliders_and_mutes_change_the_settings() {
        let mut values = vec![0; 100];
        defaults(&mut values);
        let mut config = Config::new(false, &values, &Settings::default());
        // 縦書き.
        assert_eq!(press(&mut config, BUTTONS[5]), vec![Reply::Changed]);
        assert_eq!(config.values[16], 1);
        assert!(Options::read(&config.values).vertical);
        // Choosing it again changes nothing.
        assert!(press(&mut config, BUTTONS[5]).is_empty());
        // フル: VNRevival's full screen.
        press(&mut config, BUTTONS[1]);
        assert!(config.player.fullscreen);
        // 全て: skipping unread text.
        press(&mut config, BUTTONS[7]);
        assert!(config.player.skip_unread);
        // 次の台詞まで再生: no waiting for the voice.
        press(&mut config, BUTTONS[20]);
        assert_eq!(config.values[22], 2);
        assert!(!config.player.wait_voice);
        // Music muted.
        press(&mut config, BUTTONS[29]);
        assert!(Options::read(&config.values).mute[0]);
        // The music slider, taken at its left end, then dragged.
        let (x, y) = SLIDERS[3];
        config.input(Input {
            pointer: Some((x + 1, y + 5)),
            press: true,
            ..Input::default()
        });
        assert_eq!(config.player.music, 0);
        config.input(Input {
            pointer: Some((x + 110, y + 5)),
            ..Input::default()
        });
        config.input(Input {
            pointer: Some((x + 110, y + 5)),
            release: true,
            ..Input::default()
        });
        assert_eq!(config.player.music, 5);
        assert_eq!(config.values[1], 50);
        // The text speed slider shows the delay the other way round.
        let (x, y) = SLIDERS[0];
        config.input(Input {
            pointer: Some((x + 10 + 200, y + 5)),
            press: true,
            ..Input::default()
        });
        assert_eq!(config.player.text_speed, MAX_LEVEL);
        assert_eq!(config.values[9], 0);
        config.input(Input {
            release: true,
            ..Input::default()
        });
        // 初期化, confirmed.
        press(&mut config, BUTTONS[32]);
        let yes = press(&mut config, CONFIRM_BUTTONS[0].2);
        assert_eq!(yes, vec![Reply::Changed]);
        assert_eq!(config.values[16], 0);
        assert_eq!(config.values[9], 30);
        assert!(!config.player.fullscreen);
        assert_eq!(config.player.music, MAX_LEVEL);
        assert!(!Options::read(&config.values).mute[0]);
        // 戻る.
        assert_eq!(press(&mut config, BUTTONS[35]), vec![Reply::Close]);
    }

    #[test]
    fn the_title_leaves_out_quit_and_title() {
        let mut config = Config::new(true, &[0; 100], &Settings::default());
        assert!(press(&mut config, BUTTONS[33]).is_empty());
        assert!(config.confirm.is_none());
        let mut config = Config::new(false, &[0; 100], &Settings::default());
        press(&mut config, BUTTONS[34]);
        assert_eq!(
            press(&mut config, CONFIRM_BUTTONS[0].2),
            vec![Reply::ToTitle]
        );
    }
}
