//! VNRevival's extras for マジカル★ユニティー. The original has none, so
//! they are VNRevival's own, filled from what the game shows: the
//! gallery holds the staff roll's pictures (`GRAPHIC/EVT`), the music
//! room the stage and screen music (`SOUND/BGM`), and the scene list
//! replays the staff roll of each ending seen and each movie seen.

use overflow_mainsystem::GameModule;
use overflow_mainsystem::stages::Command;

/// The staff roll's pictures before the ending's and after them.
pub const STAFF_PICTURES: u32 = 13;
pub const ENDINGS: u32 = 8;

/// The music, in the order the game first plays it, and whether it loops.
pub const TRACKS: [(&str, bool); 8] = [
    ("opening", true),
    ("1トキメキ", true),
    ("2さかさま", true),
    ("3MagicalGirl", true),
    ("4ホホエミ", true),
    ("continue", true),
    ("gameover", false),
    ("ending_short", false),
];

/// The gallery: each entry's pictures (names in `GRAPHIC/EVT`, lower
/// case), in the staff roll's order: `ED01` … `ED13`, each ending's
/// `Fin<k>`, `Fin<k>a`, `Fin<k>b` as one entry, then `ED14`.
pub fn gallery() -> Vec<Vec<String>> {
    let mut entries: Vec<Vec<String>> = (1..=STAFF_PICTURES)
        .map(|n| vec![format!("ed{n:02}")])
        .collect();
    for k in 1..=ENDINGS {
        entries.push(["", "a", "b"].map(|s| format!("fin{k}{s}")).to_vec());
    }
    entries.push(vec![format!("ed{:02}", STAFF_PICTURES + 1)]);
    entries
}

/// A movie of the stages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageMovie {
    /// Its name in `MOVIE`, as the tables write it.
    pub name: String,
    /// A boss movie: centred over the stage, with this sound.
    pub boss: Option<Option<u32>>,
}

/// Every movie the stage tables play, in play order, once each.
pub fn movies(module: &GameModule) -> Vec<StageMovie> {
    let mut out: Vec<StageMovie> = Vec::new();
    for command in module.stages.iter().flat_map(|s| &s.commands) {
        let movie = match command {
            Command::Movie(name) => StageMovie {
                name: name.clone(),
                boss: None,
            },
            Command::BossMovie { name, sound } => StageMovie {
                name: name.clone(),
                boss: Some(*sound),
            },
            _ => continue,
        };
        if !out.iter().any(|m| m.name.eq_ignore_ascii_case(&movie.name)) {
            out.push(movie);
        }
    }
    out
}

/// A scene of the interface's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Replay {
    /// The staff roll of ending `k`.
    Ending(u32),
    /// A movie, by its name in `MOVIE`.
    Movie(String),
}

const ENDING_ID: &str = "ending";
const MOVIE_ID: &str = "movie:";

impl Replay {
    /// The id [`vnr_core::Start::Scene`] takes.
    pub fn id(&self) -> String {
        match self {
            Self::Ending(k) => format!("{ENDING_ID}{k}"),
            Self::Movie(name) => format!("{MOVIE_ID}{}", name.to_lowercase()),
        }
    }

    /// The reverse of [`Replay::id`]; `None` for an id of no ending or
    /// movie of `module`.
    pub fn from_id(id: &str, module: &GameModule) -> Option<Self> {
        if let Some(name) = id.strip_prefix(MOVIE_ID) {
            let movie = movies(module)
                .into_iter()
                .find(|m| m.name.eq_ignore_ascii_case(name))?;
            return Some(Self::Movie(movie.name));
        }
        let k: u32 = id.strip_prefix(ENDING_ID)?.parse().ok()?;
        (1..=ENDINGS).contains(&k).then_some(Self::Ending(k))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gallery_holds_every_staff_picture_once() {
        let entries = gallery();
        assert_eq!(entries.len(), 22);
        let names: Vec<&String> = entries.iter().flatten().collect();
        assert_eq!(names.len(), 14 + 8 * 3);
        assert_eq!(entries[13], ["fin1", "fin1a", "fin1b"]);
        assert_eq!(entries[21], ["ed14"]);
    }

    #[test]
    fn replay_ids_go_both_ways() {
        let module = GameModule {
            stages: vec![overflow_mainsystem::stages::Stage {
                background: None,
                commands: vec![
                    Command::Movie("prorogue".into()),
                    Command::BossMovie {
                        name: "1bosskaiten1".into(),
                        sound: Some(17),
                    },
                    Command::Movie("prorogue".into()),
                ],
                time_over_command: None,
                time_over_scene: None,
            }],
        };
        let found = movies(&module);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].boss, Some(Some(17)));
        for replay in [
            Replay::Ending(1),
            Replay::Ending(8),
            Replay::Movie("1bosskaiten1".into()),
        ] {
            assert_eq!(Replay::from_id(&replay.id(), &module), Some(replay));
        }
        for id in ["ending0", "ending9", "movie:stage9", "x"] {
            assert_eq!(Replay::from_id(id, &module), None);
        }
    }
}
