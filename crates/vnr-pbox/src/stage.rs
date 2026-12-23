//! What the scripts put on screen and play, as `pleasure.exe` keeps it.
//!
//! The engine builds a [`Scene`] (the original's work buffer, `0x156ea82`)
//! and shows it with a transition (`sys 40`) or at once (`sys 41`); it
//! keeps names and positions, and the interface decodes and draws them.
//! Sound goes out as [`Audio`] cues, in order.

use serde::{Deserialize, Serialize};
use vnr_adv2::character::CharacterState;

/// The music table at `0x449968` (24-byte entries: name, flags at
/// `+0x14`), indexed by the number `sys 70` gives. Bit 1 of the flags:
/// there is a `.midd` version, which `PlayBgm` (`0x4067e0`) plays when
/// MIDI music is selected.
pub const TRACKS: [(&str, u8); 55] = [
    ("mm000", 0),
    ("mm001", 3),
    ("mm002", 3),
    ("mm003", 3),
    ("mm004", 3),
    ("mm005", 0),
    ("mm006", 0),
    ("mm007", 0),
    ("mm008", 3),
    ("mm009", 3),
    ("mm010", 0),
    ("mm011", 3),
    ("mm012", 3),
    ("mm013", 0),
    ("mm014", 3),
    ("mm015", 3),
    ("mm016", 3),
    ("mm017", 3),
    ("mm018", 3),
    ("mm019", 3),
    ("mm020", 3),
    ("mm021", 0),
    ("mm022", 0),
    ("mm023", 0),
    ("mm024", 3),
    ("mm025", 0),
    ("mm026", 0),
    ("mm027", 1),
    ("mm028", 1),
    ("mm029", 0),
    ("mm030", 1),
    ("tm001", 0),
    ("tm002", 3),
    ("tm003", 3),
    ("tm004", 0),
    ("tm005", 3),
    ("tm006", 3),
    ("tm007", 3),
    ("tm008", 3),
    ("tm009", 3),
    ("tm010", 3),
    ("tm011", 3),
    ("tm013", 0),
    ("tm014", 3),
    ("tm015", 0),
    ("tm016", 3),
    ("pt001", 3),
    ("pt002", 3),
    ("pt003", 3),
    ("pt004", 3),
    ("pt006", 3),
    ("pt007", 3),
    ("pt008", 3),
    ("pt100", 1),
    ("pt101", 1),
];

/// Bit of a [`TRACKS`] entry's flags: a `.midd` version exists.
pub(crate) const TRACK_MIDI: u8 = 2;

/// How a pop-up of `sys 33` plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupPlay {
    /// Once, while the script waits (`0x408eb0`): a frame every `ms`
    /// milliseconds, then the last frame stays. With `cut`, a click ends
    /// it with a fade (`0x413c00(1, 0, 0)`); skipping does not. With
    /// `restore`, each frame is drawn on the background alone; without,
    /// over the frames before it.
    Once { cut: bool, restore: bool },
    /// Behind the script, looping (`0x4091b0`, flags 7): `0x4093f0`
    /// steps it while the engine waits, every `ms / 17` turns of 17 ms.
    Behind,
}

/// A picture of `sys 33` (`0x4334a0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupKind {
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    pub ms: u32,
    pub play: PopupPlay,
}

const fn popup(name: &'static str, width: u32, height: u32, ms: u32, play: PopupPlay) -> PopupKind {
    PopupKind {
        name,
        width,
        height,
        ms,
        play,
    }
}

/// The pictures of `sys 33`. Kinds 0–18 are Pure Mail's table; 19–21 are
/// new and play behind the script. None plays when the INI's
/// `EffectAnime` is 0.
pub const POPUPS: [PopupKind; 22] = [
    popup(
        "osboot",
        320,
        240,
        54,
        PopupPlay::Once {
            cut: true,
            restore: false,
        },
    ),
    popup(
        "ikari",
        67,
        87,
        125,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "jitoase",
        27,
        97,
        125,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "ase",
        80,
        131,
        125,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "aser",
        95,
        120,
        125,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "mouse",
        40,
        64,
        160,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "ok",
        98,
        28,
        200,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "error",
        98,
        28,
        200,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass_o",
        98,
        28,
        200,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass_c",
        98,
        28,
        200,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass0103",
        180,
        12,
        180,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass0104",
        180,
        12,
        180,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass0105",
        180,
        12,
        180,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass0106",
        180,
        12,
        180,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass0107",
        180,
        12,
        180,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass0108",
        180,
        12,
        180,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass0109",
        180,
        12,
        180,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass0110",
        180,
        12,
        180,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup(
        "pass0111",
        180,
        12,
        180,
        PopupPlay::Once {
            cut: false,
            restore: true,
        },
    ),
    popup("vs", 180, 180, 68, PopupPlay::Behind),
    popup("mayo2", 216, 200, 68, PopupPlay::Behind),
    popup("mayo300", 264, 300, 68, PopupPlay::Behind),
];

/// Picture shown in place of a missing background (`0x408460`; the
/// engine alternates it with `dummy2`).
pub const MISSING_BACKGROUND: &str = "dummy";

/// The typing board `sys 98 0` puts in place of the background: the
/// keyboard on the blackboard, `pmt01.crgb`, under the half-black veil
/// `pcblack.char` (built at start by `0x40a1b0` into `0x93c19c`).
pub const BOARD: (&str, &str) = ("pmt01", "pcblack");

/// Background of the oden-stall scene (`LoadSanmScene`, `0x401950`).
pub const SANM_BACKGROUND: &str = "bg0001";
/// The transition `sys 79 0` runs (`FUN_00413c00(10, 0, 2)`).
pub const SANM_TRANSITION: (i32, i32, i32) = (10, 0, 2);
/// Tracks switched on when the scene starts.
const SANM_START_TRACKS: [i32; 5] = [0, 4, 5, 6, 7];

/// Text placed with `sys 34` (`SysLabel` `0x433100`, laid out by
/// `0x43e5d0`): the text and seven numbers, the first six as in Pure Mail
/// (`x, y, w, h`, size, gap); the seventh is a set of [`Label`] flags.
/// Rows wrap at `w`, at most 10, each `size + gap` below the last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub text: String,
    pub values: [i32; 7],
}

impl Label {
    /// Flag: the rows move right by half of what the widest leaves of `w`.
    pub const CENTRE_X: i32 = 1;
    /// Flag: the rows move down by half of what they leave of `h`.
    pub const CENTRE_Y: i32 = 2;
    /// Flag: font slot 47, ＭＳ Ｐ明朝 in bold, in place of slot 50,
    /// ＭＳ Ｐゴシック (both black, no shadow; `0x43e890`, `0x41be60`). The
    /// narration cards of the PC episodes (script function 85) use it.
    pub const MINCHO_BOLD: i32 = 4;

    /// `x, y, w, h`.
    pub fn rect(&self) -> (i32, i32, i32, i32) {
        let v = &self.values;
        (v[0], v[1], v[2], v[3])
    }

    /// Character size and the gap between rows.
    pub fn size_gap(&self) -> (f32, f32) {
        (self.values[4].max(1) as f32, self.values[5] as f32)
    }

    pub fn has(&self, flag: i32) -> bool {
        self.values[6] & flag != 0
    }
}

/// A pop-up animation (`sys 33`, see [`POPUPS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Popup {
    pub kind: usize,
    pub x: i32,
    pub y: i32,
}

impl Popup {
    pub fn info(&self) -> &'static PopupKind {
        &POPUPS[self.kind]
    }

    pub fn name(&self) -> &'static str {
        self.info().name
    }

    /// Whether the script waits for the animation to end.
    pub fn waits(&self) -> bool {
        matches!(self.info().play, PopupPlay::Once { .. })
    }
}

/// The oden-stall scene (`sys 79`, `SanmSceneCommand` `0x401850`): its
/// switches. Tracks 0–9 run the animations of `.sanm` patches
/// ([`crate::sanm`]); `0x14..=0x21` and `0x28..=0x35` show the two
/// panels' pictures.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sanm {
    /// Track number and value, for every track set so far.
    pub tracks: Vec<(i32, i32)>,
    /// How often each animation track was set: an animation that played
    /// to its end switches itself off, and setting it again (even to the
    /// same value) starts it over.
    pub writes: [u32; 10],
}

impl Sanm {
    fn started() -> Self {
        let mut sanm = Self::default();
        for track in SANM_START_TRACKS {
            sanm.set(track, 1);
        }
        sanm
    }

    fn set(&mut self, track: i32, value: i32) {
        if let Some(writes) = usize::try_from(track)
            .ok()
            .and_then(|t| self.writes.get_mut(t))
        {
            *writes += 1;
        }
        match self.tracks.iter_mut().find(|(t, _)| *t == track) {
            Some(entry) => entry.1 = value,
            None => self.tracks.push((track, value)),
        }
    }

    /// The value of `track` (0 when never set).
    pub fn track(&self, track: i32) -> i32 {
        self.tracks
            .iter()
            .find(|(t, _)| *t == track)
            .map_or(0, |&(_, v)| v)
    }
}

/// What is on screen, or being built for it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    /// A plain colour (`sys 45`), under everything.
    pub fill: Option<[u8; 3]>,
    /// The background picture (`stem.crgb`).
    pub background: Option<String>,
    /// A `.char` picture drawn over the background as part of it (the
    /// typing board's veil, [`BOARD`]).
    pub veil: Option<String>,
    /// Characters in drawing order; a new one with the same id replaces
    /// the old and goes on top (`0x4088e0`).
    pub characters: Vec<CharacterState>,
    /// Up to 10 labels (`0x157081e`).
    pub labels: Vec<Label>,
    /// The PC clock (`sys 36`, digits drawn by `0x41b290`).
    pub clock: Option<String>,
    pub popups: Vec<Popup>,
    pub sanm: Option<Sanm>,
    /// The typing game's VS pictures drawn into it (`sys 95`): the two
    /// players and their names ([`crate::screens::typing`]).
    pub versus: Option<[String; 4]>,
    /// The typing game's gauges drawn on the screen (`sys 93`), as (x,
    /// value), oldest first; only the scene on screen has them, so the
    /// next scene shown drops them.
    pub gauges: Vec<(i32, i32)>,
}

/// Most labels a scene holds.
const LABELS: usize = 10;
/// Most pop-ups on screen (`0x15707f2`).
const POPUPS_SHOWN: usize = 5;
/// Gauges kept at each place: the script draws the empty frame, then the
/// value over it.
const GAUGES_KEPT: usize = 2;

impl Scene {
    /// What a new background or fill clears (`0x433220`, `0x408890`):
    /// the labels, the clock, the pop-ups and the characters; what else
    /// was drawn into the scene (the VS pictures) goes with the picture.
    pub fn clear_layers(&mut self) {
        self.characters.clear();
        self.labels.clear();
        self.clock = None;
        self.popups.clear();
        self.versus = None;
    }

    /// `sys 93`: a gauge drawn at `x`. Each place keeps its last two,
    /// which is what the script's frame-then-value leaves on screen.
    pub fn add_gauge(&mut self, x: i32, value: i32) {
        self.gauges.push((x, value));
        while self.gauges.iter().filter(|g| g.0 == x).count() > GAUGES_KEPT {
            let oldest = self.gauges.iter().position(|g| g.0 == x);
            if let Some(i) = oldest {
                self.gauges.remove(i);
            }
        }
    }

    pub fn set_background(&mut self, name: String) {
        self.clear_layers();
        self.fill = None;
        self.veil = None;
        self.background = Some(name);
    }

    /// `sys 98 0`: the typing board replaces the background picture;
    /// unlike a background, it keeps the layers.
    pub fn set_board(&mut self, background: String, veil: String) {
        self.fill = None;
        self.background = Some(background);
        self.veil = Some(veil);
    }

    pub fn set_fill(&mut self, rgb: [u8; 3]) {
        self.clear_layers();
        self.background = None;
        self.veil = None;
        self.fill = Some(rgb);
    }

    /// `sys 42`: the work buffer is cleared to black.
    pub fn clear(&mut self) {
        *self = Self {
            fill: Some([0; 3]),
            sanm: self.sanm.take(),
            ..Self::default()
        };
    }

    pub fn show_character(&mut self, character: CharacterState) {
        self.characters.retain(|c| c.id != character.id);
        self.characters.push(character);
    }

    /// Adds a pop-up; false when five are up already (`0x4091b0`).
    pub fn add_popup(&mut self, popup: Popup) -> bool {
        let room = self.popups.len() < POPUPS_SHOWN;
        if room {
            self.popups.push(popup);
        }
        room
    }

    pub fn add_label(&mut self, label: Label) {
        if self.labels.len() < LABELS {
            self.labels.push(label);
        }
    }

    /// `sys 79`: the oden-stall scene. Returns the transition to run when
    /// the command starts it.
    pub fn sanm_command(&mut self, command: i32, value: i32) -> Option<(i32, i32, i32)> {
        match command {
            0 => {
                self.sanm = Some(Sanm::started());
                self.fill = None;
                self.veil = None;
                self.background = Some(SANM_BACKGROUND.to_string());
                return Some(SANM_TRANSITION);
            }
            // Written while the scene is off, they are lost when it
            // starts (`LoadSanmScene` resets them).
            1..=10 => {
                if let Some(sanm) = &mut self.sanm {
                    sanm.set(command - 1, value);
                }
            }
            0x14..=0x21 | 0x28..=0x35 => {
                if let Some(sanm) = &mut self.sanm {
                    sanm.set(command, value);
                }
            }
            0xff => self.sanm = None,
            _ => {}
        }
        None
    }
}

/// A sound cue, for the interface to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Audio {
    /// `sys 70`: a [`TRACKS`] entry; `midi` names its `.midd` version.
    /// `once` is the second argument (not 0: no loop).
    Music {
        track: i32,
        name: String,
        midi: Option<String>,
        once: bool,
    },
    StopMusic,
    /// Fade-out with a time code (`sys 74`).
    FadeMusic(i32),
    /// A sound effect (`sys 60`, `89`).
    Sound {
        name: String,
        looping: bool,
    },
    StopSound,
    FadeSound(i32),
    Voice(String),
    StopVoice,
}

impl Audio {
    /// The cue `sys 70` gives for `track`, or `None` past the table.
    pub fn music(track: i32, once: bool) -> Option<Self> {
        let &(name, flags) = TRACKS.get(usize::try_from(track).ok()?)?;
        Some(Self::Music {
            track,
            name: name.to_string(),
            midi: (flags & TRACK_MIDI != 0).then(|| format!("{name}.MIDD")),
            once,
        })
    }
}

/// The voice of `sys 89` (`0x433d50`): character `who` saying date `day`
/// (`MMDD`, June 13 to July 22), as `V<c><kind><c>00<nn>`. Characters
/// 0–2 have kinds 51, 53, 55; 3–20 speak for themselves with kind 51;
/// 21 is character 3 with kind 55 and 22 character 9 with kind 51. Also
/// returns the character whose voice switch decides.
pub fn calendar_voice(who: i32, day: i32) -> Option<(usize, String)> {
    let n = match day {
        613..=630 => day - 612,
        701..=722 => day - 682,
        _ => 0,
    };
    let (c, kind) = match who {
        0 => (0, 51),
        1 => (1, 53),
        2 => (2, 55),
        3..=20 => (who, 51),
        21 => (3, 55),
        22 => (9, 51),
        _ => return None,
    };
    Some((c as usize, format!("V{c}{kind}{c}00{n:02}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_voices_follow_the_table() {
        assert_eq!(calendar_voice(3, 613), Some((3, "V35130001".into())));
        assert_eq!(calendar_voice(1, 722), Some((1, "V15310040".into())));
        assert_eq!(calendar_voice(21, 701), Some((3, "V35530019".into())));
        assert_eq!(calendar_voice(22, 630), Some((9, "V95190018".into())));
        assert_eq!(calendar_voice(23, 630), None);
    }

    #[test]
    fn music_follows_the_table() {
        let Some(Audio::Music { name, midi, .. }) = Audio::music(1, false) else {
            panic!()
        };
        assert_eq!(
            (name.as_str(), midi.as_deref()),
            ("mm001", Some("mm001.MIDD"))
        );
        let Some(Audio::Music { name, midi, .. }) = Audio::music(42, false) else {
            panic!()
        };
        assert_eq!((name.as_str(), midi), ("tm013", None));
        assert_eq!(Audio::music(55, false), None);
    }

    #[test]
    fn the_typing_board_keeps_the_layers() {
        let mut scene = Scene::default();
        scene.set_fill([255; 3]);
        scene.add_label(Label {
            text: "a".into(),
            values: [0; 7],
        });
        let (background, veil) = BOARD;
        scene.set_board(background.into(), veil.into());
        assert_eq!(scene.fill, None);
        assert_eq!(scene.labels.len(), 1);
        assert_eq!(
            (scene.background.as_deref(), scene.veil.as_deref()),
            (Some("pmt01"), Some("pcblack"))
        );
        // A background takes the veil away with the layers.
        scene.set_background("tut02".into());
        assert_eq!((scene.veil, scene.labels.len()), (None, 0));
    }

    #[test]
    fn the_sanm_scene_switches_tracks() {
        let mut scene = Scene::default();
        assert_eq!(scene.sanm_command(0, 0), Some(SANM_TRANSITION));
        let sanm = scene.sanm.as_ref().unwrap();
        assert_eq!((sanm.track(0), sanm.track(4), sanm.track(1)), (1, 1, 0));
        scene.sanm_command(2, 1);
        scene.sanm_command(0x15, 1);
        scene.sanm_command(2, 1);
        let sanm = scene.sanm.as_ref().unwrap();
        assert_eq!((sanm.track(1), sanm.track(0x15)), (1, 1));
        assert_eq!((sanm.writes[0], sanm.writes[1], sanm.writes[2]), (1, 2, 0));
        scene.clear();
        assert!(
            scene.sanm.is_some(),
            "clearing the buffer keeps the scene running"
        );
        scene.sanm_command(0xff, 0);
        assert!(scene.sanm.is_none());
    }
}
