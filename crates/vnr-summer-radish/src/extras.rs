//! The extras of the title (`EasyOmakeMode.sdll`): the CG, sound and
//! replay modes, as `CGMODE.INI`, `SOUNDMODE.INI` and `REPLAYMODE.INI`
//! describe them.
//!
//! Each is a picture with a click map. The places of the map are "chips":
//! first the slots of the page (thumbnails, tracks or scenes), then the
//! buttons. The mouse lights the one under it once it has moved four
//! pixels or more; the keys go from chip to chip as the file says
//! (`EasySelect.sdll` `0x10002060`).
//!
//! The viewer of the original scrolls a picture larger than the screen;
//! this game has none, so that is left out.

use std::sync::Arc;

use overflow_mainsystem::Cmap;
use overflow_mainsystem::ini::Profile;
use vnr_core::{Canvas, Color, Key, Sprite};
use vnr_mainsystem::message::cut;

use crate::Edition;
use crate::assets::{Assets, Kind, picture_path};
use crate::title::Area;
use crate::vm::{Machine, Picture};

/// Every change of screen is a cross-fade this long (`0x100051d0`).
pub const FADE_MS: u32 = 1000;
/// The mouse has moved from this many pixels on.
const MOVED: i32 = 4;

/// The files that describe the three screens.
#[derive(Debug, Clone)]
pub struct Files {
    pub cg: Profile,
    pub sound: Profile,
    pub replay: Profile,
}

impl Files {
    pub fn load(assets: &mut Assets) -> Result<Self, String> {
        Ok(Self {
            cg: assets.profile("CGMODE")?,
            sound: assets.profile("SOUNDMODE")?,
            replay: assets.profile("REPLAYMODE")?,
        })
    }
}

/// A picture of the CG mode and whether it has been seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shot {
    /// The picture's name, without its suffix.
    pub name: String,
    pub path: String,
    pub seen: bool,
}

/// The pictures behind each thumbnail (`CGModeEntry_Load` `0x100039f0`):
/// one for each value of `MODE`, with the hair the player chose.
pub fn graphics(ini: &Profile, vm: &Machine) -> Vec<Vec<Shot>> {
    (0..ini.int("TOTAL", "CGMAX", 0))
        .map(|i| {
            let section = format!("GRAPHIC{i:03}");
            let text = |key: String| ini.get(&section, &key).unwrap_or_default();
            let mut shots = Vec::new();
            for n in 0..ini.int(&section, "COUNT", 0) {
                // Summer Radish 2's entries 13 and 15 name their first
                // picture twice and their second never: it has no flag
                // either, so it is never seen, and the viewer passes it.
                if text(format!("CG{n:03}")).is_empty() {
                    continue;
                }
                let seen = vm.is_set(text(format!("FLAG{n:03}")));
                let fixed = (text(format!("FIXFLAG{n:03}")).split(','))
                    .fold(0, |all, name| all | vm.prefixed_int(name.trim()));
                let mut modes: Vec<i32> = (text(format!("MODE{n:03}")).split(','))
                    .filter_map(|m| m.trim().parse().ok())
                    .collect();
                if modes.is_empty() {
                    modes.push(0);
                }
                shots.extend(modes.into_iter().map(|mode| {
                    let picture = Picture {
                        name: text(format!("CG{n:03}")).to_string(),
                        suffix: fixed + mode,
                    };
                    Shot {
                        path: picture_path(Kind::Event, &picture),
                        name: picture.name,
                        seen,
                    }
                }));
            }
            shots
        })
        .collect()
}

/// A track of the sound mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tune {
    pub name: String,
    pub looping: bool,
    /// Its title in the sheet.
    area: Area,
}

/// The tracks (`SoundModeEntry_Load` `0x100082d0`); one whose flag is not
/// set is left out and the later ones move up.
pub fn tunes(ini: &Profile, vm: &Machine) -> Vec<Tune> {
    (0..ini.int("TOTAL", "SOUNDMAX", 0))
        .filter_map(|i| {
            let section = format!("SOUND{i:03}");
            let text = |key: &str| ini.get(&section, key).unwrap_or_default();
            let flag = text("FLAG");
            let there = !text("NAME").is_empty() && (flag.is_empty() || vm.is_set(flag));
            there.then(|| Tune {
                name: text("NAME").to_string(),
                looping: text("LOOP").eq_ignore_ascii_case("TRUE"),
                area: Area::read(ini, &section, "AREA"),
            })
        })
        .collect()
}

/// The title of a track, as written in the sound mode.
pub fn tune_title(edition: Edition, name: &str) -> &str {
    if edition == Edition::LostM {
        return match name {
            "LM01" => "pessimistic rage",
            "LM02" => "高潔",
            "LM03" => "母性",
            "LM04" => "純真",
            "LM05" => "夢想",
            "LM06" => "逃避",
            "LM07" => "憧憬",
            "LM08" => "平穏",
            "LM09" => "激昂",
            "LM10" => "悲観",
            "LM11" => "虚無",
            "LM12" => "静寂",
            "LM13" => "緊迫",
            "LM14" => "恐怖",
            "LM15" => "懐古",
            "LM16" => "純愛",
            "LM17" => "陵辱",
            "SleepInMyLove_Full" => "Sleep in my Love",
            _ => name,
        };
    }
    if edition == Edition::Two {
        return match name {
            "M1" => "Sunshine",
            "M2" => "Pop&Pop",
            "M3" => "Seeker",
            "M4" => "Sister Principal",
            "M5" => "Cordial Smile",
            "M6" => "Firecracker",
            "M7" => "Calm Air",
            "M8" => "Lonely Cloud",
            "M9" => "Eyes to Eyes",
            "M10" => "One Sided Love",
            "M11" => "Stabbing",
            "M12" => "Confession",
            "M13" => "Your Warmth",
            "M14" => "Dissoluteness",
            "M15" => "Memories",
            _ => name,
        };
    }
    match name {
        "01メインテーマ" => "Beach's Wind",
        "03神楽のテーマ" => "Mother",
        "04舞のテーマ" => "Girly Style",
        "05踊子のテーマ" => "Qutie Girl Friend",
        "06若葉のテーマ" => "First Flush",
        "08止のテーマ" => "Guarana",
        "09ハプニング" => "Happening",
        "11ラブアフェア" => "Fold of Sheet",
        "12レイプ" => "Cold Ground",
        "14マップチョイス" => "Choose a Way",
        "15店内" => "Salty Diner",
        "16海辺" => "Sandy Beach",
        "オープニング" => "サマーバケーション！",
        "エンディング" => "夏のあしあと",
        _ => name,
    }
}

/// The scripts of the replay mode and whether each is open
/// (`ReplayEntry_Load` `0x10006270`).
pub fn scenes(ini: &Profile, vm: &Machine) -> Vec<(String, bool)> {
    (0..ini.int("TOTAL", "REPLAYMAX", 0))
        .map(|i| {
            let section = format!("REPLAY{i:03}");
            let text = |key: &str| ini.get(&section, key).unwrap_or_default();
            (text("SCRIPT").to_string(), vm.is_set(text("FLAG")))
        })
        .collect()
}

/// The scripts of the replay mode: whose scene each is and its number, as
/// written on its button (the videos' buttons say ビデオ and a number, the
/// harem's only ハーレム), and the event picture that stands for it. The
/// original's buttons have no picture; this is one the scene shows (若葉's
/// second and third scenes share their pictures and differ in the end).
const SCENES: &[(&str, &str, &str, &str)] = &[
    ("HREP_KGR1", "神楽", "SCENE 1", "EV_KG1a"),
    ("HREP_KGR2", "神楽", "SCENE 2", "EV_KG3a"),
    ("HREP_KGR3", "神楽", "SCENE 3", "EV_KG6"),
    ("HREP_MAI1", "舞", "SCENE 1", "EV_MA3a"),
    ("HREP_MAI2", "舞", "SCENE 2", "EV_MA5"),
    ("HREP_YHK1", "踊子", "SCENE 1", "EV_YH3a"),
    ("HREP_YHK2", "踊子", "SCENE 2", "EV_YH4a"),
    ("HREP_YHK3", "踊子", "SCENE 3", "EV_YH5"),
    ("HREP_WKB1", "若葉", "SCENE 1", "EV_WK1a"),
    ("HREP_WKB2", "若葉", "SCENE 2", "EV_WK4a"),
    ("HREP_WKB3", "若葉", "SCENE 3", "EV_WK4c"),
    ("HREP_WKB6", "若葉", "SCENE 4", "EV_WK6"),
    ("HREP_V1", "ビデオ", "1", "doujin01"),
    ("HREP_V2", "ビデオ", "2", "doujin02"),
    ("HREP_V3", "ビデオ", "3", "doujin03"),
    ("HREP_V4", "ビデオ", "4", "doujin04"),
    ("HREP_LDAY", "ハーレム", "", "ED_SYN"),
    ("HREP_NTHI", "夏日", "SCENE 1", "EV_NA4"),
    ("HREP_NTH2", "夏日", "SCENE 2", "EV_NA3"),
];

/// Summer Radish 2's: its buttons show a picture, but have no words. The
/// picture is one of the CG mode the scene shows, in the first uniform
/// (`rep013` starts on `ev14a`, which the CG mode never shows).
const SCENES2: &[(&str, &str, &str, &str)] = &[
    ("rep000", "りでる", "SCENE 1", "ev18x"),
    ("rep001", "りでる", "SCENE 2", "ev19ax"),
    ("rep003", "りでる", "SCENE 3", "ev22x"),
    ("rep004", "りでる", "SCENE 4", "ev23ax"),
    ("rep005", "りでる", "SCENE 5", "ev24ax"),
    ("rep006", "りでる", "SCENE 6", "ev25x"),
    ("rep007", "りでる", "SCENE 7", "ev26ax"),
    ("rep008", "りでる", "SCENE 8", "ev27ax"),
    ("rep009", "りでる", "SCENE 9", "ev28ax"),
    ("rep010", "りでる", "SCENE 10", "ev33x"),
    ("rep010b", "りでる", "SCENE 11", "ev33y"),
    ("rep011", "りん", "SCENE 1", "ev29ax"),
    ("rep012", "りん", "SCENE 2", "ev31a"),
    ("rep013", "さゆら", "SCENE 1", "ev14b"),
    ("rep014", "理香", "SCENE 1", "ev02a"),
    ("rep015", "理香", "SCENE 2", "ev03a"),
    ("rep016", "理香", "SCENE 3", "ev04a"),
];

/// ＬＯＳＴ－Ｍ's: pictures without words, in four runs of one woman each
/// (the scenes of 美沙子's route first). The picture is the first the scene
/// shows, but `rep023`'s, which begins as `rep022`.
const SCENES_LOST_M: &[(&str, &str, &str, &str)] = &[
    ("rep000", "美沙子", "SCENE 1", "c15"),
    ("rep001", "美沙子", "SCENE 2", "c43"),
    ("rep002", "美沙子", "SCENE 3", "c18"),
    ("rep003", "美沙子", "SCENE 4", "c45"),
    ("rep004", "美沙子", "SCENE 5", "c51"),
    ("rep005", "美沙子", "SCENE 6", "c23"),
    ("rep006", "美沙子", "SCENE 7", "c30"),
    ("rep007", "美沙子", "SCENE 8", "c53"),
    ("rep008", "操子", "SCENE 1", "c49b"),
    ("rep009", "操子", "SCENE 2", "c41"),
    ("rep010", "操子", "SCENE 3", "c26"),
    ("rep011", "操子", "SCENE 4", "c31"),
    ("rep012", "操子", "SCENE 5", "c08"),
    ("rep013", "操子", "SCENE 6", "c56"),
    ("rep014", "円", "SCENE 1", "c14"),
    ("rep015", "円", "SCENE 2", "c20"),
    ("rep016", "円", "SCENE 3", "c11"),
    ("rep017", "円", "SCENE 4", "c35"),
    ("rep018", "芽衣子", "SCENE 1", "c58"),
    ("rep019", "芽衣子", "SCENE 2", "c59"),
    ("rep020", "芽衣子", "SCENE 3", "c59e"),
    ("rep021", "芽衣子", "SCENE 4", "c63"),
    ("rep022", "芽衣子", "SCENE 5", "c60d"),
    ("rep023", "芽衣子", "SCENE 6", "c60"),
];

fn scene(
    edition: Edition,
    script: &str,
) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    let scenes = match edition {
        Edition::Vacation => SCENES,
        Edition::Two => SCENES2,
        Edition::LostM => SCENES_LOST_M,
    };
    scenes.iter().find(|s| s.0 == script)
}

/// Whose scene a script of the replay mode is, and its number.
pub fn scene_title(edition: Edition, script: &str) -> (&'static str, &'static str) {
    scene(edition, script).map_or(("", ""), |s| (s.1, s.2))
}

/// The picture that stands for a scene of the replay mode, with the hair
/// and uniform the CG mode shows it with.
pub fn scene_picture(script: &str, cg: &Profile, vm: &Machine) -> Option<String> {
    let name = scene(vm.edition(), script)?.3;
    (graphics(cg, vm).into_iter().flatten())
        .find(|shot| shot.name == name)
        .map(|shot| shot.path)
}

/// The unlocked thumbnail of entry `index` of the CG mode.
pub fn thumbnail(ini: &Profile, assets: &mut Assets, index: usize) -> Option<Sprite> {
    let sheet = assets.sprite(ini.get("TOTAL", "TEXNAME")?)?;
    let size = |key| ini.int("TOTAL", key, 0);
    let (w, h) = (size("CGWIDTH"), size("CGHEIGHT"));
    let y = size("CGSTART") + h * index as i32;
    Some(part(&sheet, Area { x: w, y, w, h }))
}

/// What the player's input leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cue {
    /// Something else is shown: it fades in.
    Turn,
    Play(Tune),
    Stop,
    /// Runs the scene of this script.
    Scene(String),
    Close,
}

/// A picture and where it goes.
type Piece = (Sprite, (i32, i32));

/// A place of the click map.
#[derive(Debug, Clone)]
struct Chip {
    /// What lights it; the slots have pictures of their own.
    lit: Option<Piece>,
    /// The chips up, down, left and right of this one.
    keys: [usize; 4],
}

/// Pages of thumbnails or scenes.
#[derive(Debug, Clone)]
struct Pages {
    /// Where each slot is and its picture when nothing is in it.
    slots: Vec<((i32, i32), Area)>,
    /// The first row of the sheet; its columns are locked, plain and lit.
    rows: Area,
    /// Around the lit slot.
    frame: Piece,
    /// The number of the page and of how many, each after a blank.
    number: (Area, (i32, i32)),
    total: (Area, (i32, i32)),
    /// Whether each entry is open.
    open: Vec<bool>,
    page: usize,
}

impl Pages {
    fn count(&self) -> usize {
        self.open.len().div_ceil(self.slots.len()).max(1)
    }
}

#[derive(Debug, Clone)]
struct Sound {
    slots: Vec<(i32, i32)>,
    tunes: Vec<Tune>,
    /// The track picked last, and since when one has been playing.
    current: Option<usize>,
    since: Option<u64>,
    frames: Vec<Sprite>,
    frames_at: (i32, i32),
    frame_ms: u64,
}

#[derive(Debug, Clone)]
enum What {
    Graphics(Pages, Vec<Vec<Shot>>),
    Sound(Sound),
    Scenes(Pages, Vec<String>),
}

/// The picture being looked at, and the ones after it.
#[derive(Debug, Clone)]
struct View {
    picture: Arc<Sprite>,
    left: Vec<String>,
}

/// One of the three screens.
#[derive(Debug, Clone)]
pub struct Extras {
    base: Arc<Sprite>,
    sheet: Arc<Sprite>,
    areas: Cmap,
    chips: Vec<Chip>,
    previous: usize,
    next: usize,
    exit: usize,
    play: usize,
    stop: usize,
    what: What,
    view: Option<View>,
    lit: Option<usize>,
    /// Where the mouse was when it last counted as moved.
    pointer: (i32, i32),
    /// Milliseconds, for the picture that moves while a track plays.
    now: u64,
}

fn part(sheet: &Sprite, area: Area) -> Sprite {
    let n = |n: i32| n.max(0) as u32;
    cut(sheet, n(area.x), n(area.y), n(area.w), n(area.h))
}

/// `area` moved `n` times its width to the right.
fn column(area: Area, n: usize) -> Area {
    Area {
        x: area.x + area.w * n as i32,
        ..area
    }
}

fn place(ini: &Profile, section: &str, key: &str) -> (i32, i32) {
    let at = Area::read(ini, section, key);
    (at.x, at.y)
}

impl Extras {
    fn load(
        ini: &Profile,
        assets: &mut Assets,
        pointer: (i32, i32),
        what: impl FnOnce(&Sprite) -> What,
    ) -> Result<Self, String> {
        let name = |key: &str| ini.get("TOTAL", key).unwrap_or_default();
        let missing = |key: &str| format!("no {}", name(key));
        let sheet = (assets.sprite(name("TEXNAME"))).ok_or_else(|| missing("TEXNAME"))?;
        let chips = (0..ini.int("CHIPS", "CHIPMAX", 0))
            .map(|i| {
                let section = format!("CHIP{i:03}");
                let area = Area::read(ini, &section, "AREA");
                Chip {
                    lit: (area.w > 0).then(|| (part(&sheet, area), place(ini, &section, "POS"))),
                    keys: ["KEYUP", "KEYDOWN", "KEYLEFT", "KEYRIGHT"]
                        .map(|key| ini.int(&section, key, 0).max(0) as usize),
                }
            })
            .collect();
        // A button the screen does not have is no chip.
        let button = |key: &str| usize::try_from(ini.int("TOTAL", key, -1)).unwrap_or(usize::MAX);
        let either = |a: &str, b: &str| button(a).min(button(b));
        let mut extras = Self {
            base: (assets.sprite(name("BASENAME"))).ok_or_else(|| missing("BASENAME"))?,
            areas: (assets.click_map(name("MAPNAME"))).ok_or_else(|| missing("MAPNAME"))?,
            chips,
            previous: either("PREVPAGENO", "PREVNO"),
            next: either("NEXTPAGENO", "NEXTNO"),
            exit: button("EXITNO"),
            play: button("PLAYNO"),
            stop: button("STOPNO"),
            what: what(&sheet),
            sheet,
            view: None,
            lit: None,
            pointer,
            now: 0,
        };
        extras.lit = extras.at(pointer);
        Ok(extras)
    }

    /// `EASYCGMODE` (`Fn_EASYCGMODE` `0x10005390`).
    pub fn graphics(
        ini: &Profile,
        assets: &mut Assets,
        vm: &Machine,
        pointer: (i32, i32),
    ) -> Result<Self, String> {
        let entries = graphics(ini, vm);
        let open = (entries.iter())
            .map(|shots| shots.iter().any(|s| s.seen))
            .collect();
        Self::load(ini, assets, pointer, |sheet| {
            What::Graphics(Pages::read(ini, sheet, open), entries)
        })
    }

    /// `EASYSOUNDMODE` (`SoundMode_Load` `0x10008fe0`).
    pub fn sound(
        ini: &Profile,
        assets: &mut Assets,
        vm: &Machine,
        pointer: (i32, i32),
    ) -> Result<Self, String> {
        Self::load(ini, assets, pointer, |sheet| {
            let area = Area::read(ini, "TOTAL", "ANIMEAREA");
            What::Sound(Sound {
                slots: (0..ini.int("TOTAL", "TITLEMAX", 0))
                    .map(|i| place(ini, &format!("TITLE{i:03}"), "POS"))
                    .collect(),
                tunes: tunes(ini, vm),
                current: None,
                since: None,
                frames: (0..ini.int("TOTAL", "ANIMEMAX", 0).max(0) as usize)
                    .map(|n| part(sheet, column(area, n)))
                    .collect(),
                frames_at: place(ini, "TOTAL", "ANIMEPOS"),
                frame_ms: ini.int("TOTAL", "ANIMETIMING", 0x10000).max(1) as u64,
            })
        })
    }

    /// `EASYREPLAYMODE` (`Fn_EASYREPLAYMODE` `0x100054a0`).
    pub fn scenes(
        ini: &Profile,
        assets: &mut Assets,
        vm: &Machine,
        pointer: (i32, i32),
    ) -> Result<Self, String> {
        let (scripts, open) = scenes(ini, vm).into_iter().unzip();
        Self::load(ini, assets, pointer, |sheet| {
            What::Scenes(Pages::read(ini, sheet, open), scripts)
        })
    }

    pub fn is_sound(&self) -> bool {
        matches!(self.what, What::Sound(_))
    }

    /// The chip at `point`.
    fn at(&self, (x, y): (i32, i32)) -> Option<usize> {
        usize::from(self.areas.region_at(x, y))
            .checked_sub(1)
            .filter(|&chip| chip < self.chips.len())
    }

    /// The mouse is at `point`.
    pub fn point(&mut self, point: (i32, i32)) {
        let (dx, dy) = (point.0 - self.pointer.0, point.1 - self.pointer.1);
        if self.view.is_none() && (dx.abs() >= MOVED || dy.abs() >= MOVED) {
            self.pointer = point;
            self.lit = self.at(point);
        }
    }

    /// An arrow key.
    pub fn key(&mut self, key: Key) {
        let side = [Key::Up, Key::Down, Key::Left, Key::Right]
            .iter()
            .position(|&k| k == key);
        if let (Some(side), None) = (side, &self.view) {
            let to = self.lit.map_or(0, |lit| self.chips[lit].keys[side]);
            self.lit = (to < self.chips.len()).then_some(to);
        }
    }

    /// A click at `point`: it takes the lit chip if it is there.
    pub fn click(&mut self, assets: &mut Assets, point: (i32, i32)) -> Option<Cue> {
        if self.view.is_none() {
            self.point(point);
            if self.lit != self.at(point) {
                return None;
            }
        }
        self.enter(assets)
    }

    /// The right button or Escape: away from the picture.
    pub fn cancel(&mut self) -> Option<Cue> {
        self.view.take().map(|_| Cue::Turn)
    }

    /// Takes the lit chip, or goes on to the next picture.
    pub fn enter(&mut self, assets: &mut Assets) -> Option<Cue> {
        if let Some(view) = self.view.take() {
            self.view = View::first(assets, view.left);
            return Some(Cue::Turn);
        }
        let chip = self.lit?;
        if chip == self.exit {
            return Some(Cue::Close);
        }
        let step = match chip {
            c if c == self.previous => Some(-1),
            c if c == self.next => Some(1),
            _ => None,
        };
        match &mut self.what {
            What::Sound(sound) => {
                // Without a track yet, back goes to the last one.
                let count = sound.tunes.len() as i32;
                let at = sound.current.map_or(-1, |n| n as i32);
                let pick = match step {
                    Some(d) if at + d < 0 => count - 1,
                    Some(d) if at + d >= count => 0,
                    Some(d) => at + d,
                    None if chip == self.play && sound.since.is_none() => at,
                    None if chip == self.stop => {
                        sound.since = None;
                        return Some(Cue::Stop);
                    }
                    None if chip < sound.slots.len() => chip as i32,
                    None => return None,
                };
                let pick = usize::try_from(pick).ok()?;
                let tune = sound.tunes.get(pick)?.clone();
                sound.current = Some(pick);
                sound.since.get_or_insert(self.now);
                Some(Cue::Play(tune))
            }
            What::Graphics(pages, _) | What::Scenes(pages, _) if step.is_some() => {
                let count = pages.count();
                pages.page = match step {
                    Some(1) => (pages.page + 1) % count,
                    _ => (pages.page + count - 1) % count,
                };
                None
            }
            What::Graphics(pages, entries) => {
                let left = (entries[pages.entry(chip)?].iter())
                    .filter(|s| s.seen)
                    .map(|s| s.path.clone())
                    .collect();
                self.view = View::first(assets, left);
                self.view.is_some().then_some(Cue::Turn)
            }
            What::Scenes(pages, scripts) => Some(Cue::Scene(scripts[pages.entry(chip)?].clone())),
        }
    }

    /// Time goes on; `playing` says whether there is music. `true` once
    /// the track has ended (`SoundMode_Animate` `0x10007ec0`).
    pub fn tick(&mut self, now: u64, playing: bool) -> bool {
        self.now = now;
        match &mut self.what {
            What::Sound(sound) if !playing => sound.since.take().is_some(),
            _ => false,
        }
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        if let Some(view) = &self.view {
            canvas.clear(Color::BLACK);
            let half = |screen: u32, size: u32| (screen as i32 - size as i32) / 2;
            let x = half(canvas.width(), view.picture.width);
            let y = half(canvas.height(), view.picture.height);
            return canvas.draw(&view.picture, x, y, 255);
        }
        canvas.draw(&self.base, 0, 0, 255);
        let mut show = |area: Area, (x, y): (i32, i32)| {
            canvas.draw(&part(&self.sheet, area), x, y, 255);
        };
        match &self.what {
            What::Graphics(pages, _) | What::Scenes(pages, _) => {
                let first = pages.page * pages.slots.len();
                for (i, &(at, empty)) in pages.slots.iter().enumerate() {
                    let lit = self.lit == Some(i);
                    let area = match pages.open.get(first + i) {
                        None => empty,
                        Some(open) => Area {
                            y: pages.rows.y + pages.rows.h * (first + i) as i32,
                            ..column(pages.rows, if *open { 1 + usize::from(lit) } else { 0 })
                        },
                    };
                    show(area, at);
                }
                show(column(pages.number.0, pages.page + 1), pages.number.1);
                show(column(pages.total.0, pages.count()), pages.total.1);
                if let Some((at, _)) = self.lit.and_then(|lit| pages.slots.get(lit)) {
                    let (frame, (x, y)) = &pages.frame;
                    canvas.draw(frame, at.0 + x, at.1 + y, 255);
                }
            }
            What::Sound(sound) => {
                for (i, (tune, &at)) in sound.tunes.iter().zip(&sound.slots).enumerate() {
                    let lit = usize::from(self.lit == Some(i));
                    let picked = if sound.current == Some(i) { 2 } else { 0 };
                    show(column(tune.area, picked + lit), at);
                }
                if let (Some(since), false) = (sound.since, sound.frames.is_empty()) {
                    let n = self.now.saturating_sub(since) / sound.frame_ms;
                    let (x, y) = sound.frames_at;
                    let frame = &sound.frames[n as usize % sound.frames.len()];
                    canvas.draw(frame, x, y, 255);
                }
            }
        }
        if let Some((sprite, (x, y))) = self.lit.and_then(|lit| self.chips[lit].lit.as_ref()) {
            canvas.draw(sprite, *x, *y, 255);
        }
    }

    #[cfg(test)]
    pub fn lit(&self) -> Option<usize> {
        self.lit
    }

    /// Whether a picture is being looked at.
    pub fn viewing(&self) -> bool {
        self.view.is_some()
    }

    #[cfg(test)]
    pub fn chips(&self) -> usize {
        self.chips.len()
    }

    /// A point of the click map on a chip.
    #[cfg(test)]
    pub fn point_of(&self, chip: usize) -> Option<(i32, i32)> {
        let i = (self.areas.ids.iter()).position(|&id| usize::from(id) == chip + 1)?;
        let width = self.areas.width as usize;
        Some(((i % width) as i32, (i / width) as i32))
    }
}

impl Pages {
    fn read(ini: &Profile, sheet: &Sprite, open: Vec<bool>) -> Self {
        let size = |key| ini.int("TOTAL", key, 0);
        let page = |n: u8| {
            let area = Area::read(ini, "TOTAL", &format!("PAGE{n}AREA"));
            (area, place(ini, "TOTAL", &format!("PAGE{n}POS")))
        };
        Self {
            slots: (0..size("INDEXMAX").max(1))
                .map(|i| format!("INDEX{i:03}"))
                .map(|s| (place(ini, &s, "POS"), Area::read(ini, &s, "NOAREA")))
                .collect(),
            rows: Area {
                x: 0,
                y: size("CGSTART"),
                w: size("CGWIDTH"),
                h: size("CGHEIGHT"),
            },
            frame: (
                part(sheet, Area::read(ini, "TOTAL", "SELECTAREA")),
                place(ini, "TOTAL", "SELECTPOS"),
            ),
            number: page(0),
            total: page(1),
            open,
            page: 0,
        }
    }

    /// The entry of a chip, if it is an open one.
    fn entry(&self, chip: usize) -> Option<usize> {
        let n = self.page * self.slots.len() + chip;
        (chip < self.slots.len() && *self.open.get(n)?).then_some(n)
    }
}

impl View {
    /// The first picture of `left` that is there.
    fn first(assets: &mut Assets, mut left: Vec<String>) -> Option<Self> {
        while !left.is_empty() {
            let path = left.remove(0);
            if let Some(picture) = assets.sprite(&path) {
                return Some(Self { picture, left });
            }
        }
        None
    }
}
