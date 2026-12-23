//! Reaches every ending and after-story headless and checks that every
//! message of the scripts was shown: the side story's routes from
//! `tests/data/routes.txt`, the four characters of the typing game and
//! its lessons, the quiz in every order and to a game over, every pick
//! of the after-stories, the staff room, the extras guide, the greetings
//! and the goodbye. Runs when `PBOX_GAME_DIR` names the install.
//!
//! The walkthrough the routes come from (see `routes.txt`) also gives the
//! typing game's order: 碧 opens 奴隷碧, 奴隷碧 opens 女王碧, a game over
//! opens マジカルリン, and 女王碧 cleared at MANIA leaves a message in the
//! staff room.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use overflow_adv2::pack::Pack;
use overflow_adv2::script::{Opcode, Operand, Script};
use vnr_pbox::game::{Game, Request, Screen};

fn game_dir() -> Option<PathBuf> {
    std::env::var_os("PBOX_GAME_DIR").map(PathBuf::from)
}

/// Start-menu entries (`start.obj`).
const TYPING: i32 = 1;
const QUIZ: i32 = 2;
const SIDE_STORY: i32 = 3;
const AFTER_STORIES: i32 = 4;
const EXTRAS: i32 = 6;
const STAFF_ROOM: i32 = 7;
const QUIT: i32 = 8;

/// The typing game's answer for a word typed, and for one missed
/// (`typing_round::TYPED`, `LOST`).
const TYPED: i32 = 0;
const LOST: i32 = 1;

/// The typing game's MANIA level, and free continues in both minigames
/// ([`vnr_pbox::game::MinigameOptions`]).
const MANIA: i32 = 4;
const FREE: i32 = 10;

/// Global flags: each typing character's epilogue seen (碧, 奴隷碧,
/// 女王碧, マジカルリン), and a typing game over.
const CLEARED: [u16; 4] = [20763, 20764, 20765, 20766];
const GAME_OVER: u16 = 20767;
/// 女王碧 cleared at MANIA, for the staff room.
const MANIA_CLEARED: u16 = 20769;
/// The system flag of variable 20881: `start.obj` has given its first
/// explanation, so it greets by the hour from then on.
const GREETED: usize = 20881 - 20480;
/// The system flag of variable 20768, set by the side story's happy
/// ending.
const STORY_SEEN: usize = 20768 - 20480;

/// The staff room's entry with a message (after [`MANIA_CLEARED`]).
const STAFF_MANIA: i32 = 402;

/// Messages no visit shows. `pbox.obj`'s 強制終了 is said by a library
/// function no script calls. The three of `afterpm2.obj` need a count of
/// heroines met (`$12403`) that no pick reaches: every pick of the
/// toggle menu, alone or after any other in the same run of the game
/// (all 128 × 128 pairs were tried once), leaves them out.
const NEVER_SHOWN: &[(&str, &str)] = &[
    ("pbox.obj", "強制終了"),
    ("afterpm2.obj", "碧から・・・６本のハサミが！"),
    ("afterpm2.obj", "まだ・・・"),
    ("afterpm2.obj", "まだいるのかい！？"),
];

/// A side-story route of `routes.txt`.
#[derive(Debug, Default)]
struct Route {
    name: String,
    picks: Vec<String>,
    ending: String,
    credits: usize,
}

fn routes() -> Vec<Route> {
    let text = include_str!("data/routes.txt");
    let mut routes: Vec<Route> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word == "route" {
            routes.push(Route {
                name: rest.to_string(),
                ..Default::default()
            });
            continue;
        }
        let route = routes.last_mut().expect("a line before the first route");
        match word {
            ">" => route.picks.push(rest.to_string()),
            "ending" => route.ending = rest.to_string(),
            "credits" => route.credits = rest.parse().unwrap(),
            _ => panic!("routes.txt: {line}"),
        }
    }
    routes
}

/// What a visit from the start menu does.
enum Visit<'a> {
    SideStory(&'a Route),
    /// A typing match with the first character whose epilogue is not
    /// seen, at `level`, losing each opponent's first match.
    Typing {
        level: i32,
    },
    /// The typing lessons from the first, with the answers for the boards
    /// of picture sets 2 (1 romaji, 2 kana) and 4 (two ways on). The
    /// boards after a lesson (set 3: 1 again or practice, 2 the next
    /// lesson) and after the practice (set 5: 1 again, 2 the end) take 1
    /// `again` times in a row, then 2; set 1 takes the entry its pointer
    /// is on.
    Lessons {
        input: i32,
        again: usize,
        split: i32,
    },
    /// The quiz, picking the opponents not beaten in `order` (menu
    /// entries); each opponent's first match is lost and played again.
    /// The ninth opponent comes after seven are beaten.
    Quiz {
        order: &'a [i32],
    },
    /// The quiz without continues, its first match lost.
    QuizOver,
    /// The after-stories with the heroines of `mask` (the toggle menu's
    /// bits).
    AfterStory(i32),
    /// The guide to the extras (wallpapers, screen saver, mail checker);
    /// its wallpaper advice depends on variable 0x15 (`full_screen`).
    Extras {
        full_screen: bool,
    },
    StaffRoom,
}

/// How a visit went.
#[derive(Debug, Default)]
struct Trip {
    scripts: Vec<String>,
    credits: usize,
}

struct Driver {
    game: Game,
}

impl Driver {
    /// The game started for the first time: an explanation, then the
    /// start menu.
    fn new(dir: &Path) -> Self {
        let mut game = Game::new(dir).unwrap();
        game.engine.hour = Some(12);
        let mut driver = Self { game };
        driver.until_start(|_, _| None, |_| 1);
        driver
    }

    /// The game started again at `hour`: the greeting of that time of
    /// day, then the explanation (the first entry of the menu after it).
    /// `story_seen`: the side story's happy ending was seen, which adds
    /// the after-stories to the explanation.
    fn greeted(dir: &Path, hour: u32, story_seen: bool) -> Self {
        let mut game = Game::new(dir).unwrap();
        game.engine.hour = Some(hour);
        game.engine.system.set_flag(GREETED, 1);
        game.engine
            .system
            .set_flag(STORY_SEEN, i32::from(story_seen));
        let mut driver = Self { game };
        driver.until_start(
            |s, _| match s {
                Screen::StartMenu { .. } => Some(vec![1]),
                _ => None,
            },
            |_| 1,
        );
        driver
    }

    /// Closes the game from the start menu, with マヨ's goodbye.
    fn quit(&mut self) {
        self.game.answer(&[QUIT]);
        for _ in 0..10_000 {
            match self.game.run().clone() {
                Request::Quit => return,
                Request::Screen { screen, .. } => self.game.answer(&default_answer(&screen)),
                Request::Choice { .. } => self.game.answer(&[1]),
                Request::Ended(reason) => panic!("{reason}"),
                _ => {}
            }
        }
        panic!("the game does not close");
    }

    /// Adds the messages of `all` this game has shown to `read`.
    fn collect(
        &self,
        all: &BTreeMap<String, Vec<(u16, String)>>,
        read: &mut BTreeSet<(String, u16)>,
    ) {
        for (name, list) in all {
            for (i, _) in list {
                if self.game.engine.read.is_read(name, *i) {
                    read.insert((name.clone(), *i));
                }
            }
        }
    }

    fn flag(&mut self, id: u16) -> bool {
        self.game.vm.variable(&mut self.game.engine, id) != 0
    }

    /// Runs until the start menu asks for an entry, answering screens with
    /// `screen` (`None`: [`default_answer`]) and choices with `choice`.
    fn until_start(
        &mut self,
        mut screen: impl FnMut(&Screen, &Game) -> Option<Vec<i32>>,
        mut choice: impl FnMut(&[String]) -> i32,
    ) -> Trip {
        let first = self.game.engine.visited.len();
        let mut credits = 0;
        for _ in 0..1_000_000 {
            let request = self.game.run().clone();
            match request {
                Request::Screen {
                    screen: Screen::StartMenu { current: 0 },
                    ..
                } => {
                    return Trip {
                        scripts: self.game.engine.visited[first..].to_vec(),
                        credits,
                    };
                }
                Request::Screen { screen: s, .. } => {
                    let values = screen(&s, &self.game).unwrap_or_else(|| default_answer(&s));
                    self.game.answer(&values);
                }
                Request::Choice { options, .. } => {
                    let pick = choice(&options);
                    self.game.answer(&[pick]);
                }
                Request::StaffRoll { .. } => credits += 1,
                Request::Quit | Request::Ended(_) => panic!("{request:?}"),
                _ => {}
            }
        }
        let visited = &self.game.engine.visited;
        let last = &visited[visited.len().saturating_sub(8)..];
        panic!("no start menu in a million requests; last scripts {last:?}");
    }

    /// Answers the start menu waiting with the visit's entry and plays it
    /// until the start menu comes back.
    fn visit(&mut self, visit: &Visit) -> Trip {
        let options = &mut self.game.engine.options;
        options.typing[2] = FREE;
        options.quiz_continues = FREE;
        match visit {
            Visit::SideStory(route) => self.side_story(route),
            Visit::Typing { level } => self.typing(*level),
            &Visit::Lessons {
                input,
                again,
                split,
            } => {
                self.game.answer(&[TYPING]);
                let mut menus = 0;
                let mut repeated = 0;
                self.until_start(
                    |s, _| match s {
                        Screen::PcMenu { set: 0, .. } => {
                            menus += 1;
                            Some(vec![if menus == 1 { 2 } else { 4 }])
                        }
                        Screen::PcSubmenu { set, current, .. } => Some(vec![match set {
                            // The lessons' board, its pointer on the next.
                            1 => *current,
                            2 => input,
                            3 | 5 if repeated < again => {
                                repeated += 1;
                                1
                            }
                            3 | 5 => {
                                repeated = 0;
                                2
                            }
                            4 => split,
                            _ => panic!("board {set}"),
                        }]),
                        _ => None,
                    },
                    |_| 1,
                )
            }
            Visit::Quiz { order } => self.quiz(order),
            Visit::QuizOver => {
                self.game.engine.options.quiz_continues = 0;
                self.game.answer(&[QUIZ]);
                let mut titles = 0;
                self.until_start(
                    |s, _| match s {
                        Screen::QuizTitle { .. } => {
                            titles += 1;
                            Some(vec![if titles == 1 { 1 } else { 3 }])
                        }
                        Screen::QuizOpponents { .. } => Some(vec![1]),
                        Screen::QuizRound(_) => Some(vec![1]),
                        _ => None,
                    },
                    |_| 1,
                )
            }
            Visit::AfterStory(mask) => {
                self.game.answer(&[AFTER_STORIES]);
                let mask = *mask;
                self.until_start(
                    |s, _| match s {
                        Screen::ToggleMenu { .. } => Some(vec![mask]),
                        _ => None,
                    },
                    |_| 1,
                )
            }
            &Visit::Extras { full_screen } => {
                self.game.engine.wallpaper_setup = i32::from(full_screen);
                self.game.answer(&[EXTRAS]);
                self.until_start(|_, _| None, |_| 1)
            }
            Visit::StaffRoom => {
                self.game.answer(&[STAFF_ROOM]);
                let mut picks = [STAFF_MANIA, 0].into_iter();
                self.until_start(
                    |s, _| match s {
                        Screen::CategoryMenu { .. } => Some(vec![picks.next().unwrap()]),
                        _ => None,
                    },
                    |_| 1,
                )
            }
        }
    }

    fn side_story(&mut self, route: &Route) -> Trip {
        self.game.answer(&[SIDE_STORY]);
        let mut picks = route.picks.iter();
        let name = &route.name;
        let trip = self.until_start(
            |s, _| match s {
                // Start, then back out when the title comes again.
                Screen::Title { how: 0 } => Some(vec![1]),
                Screen::Title { .. } => Some(vec![3]),
                _ => None,
            },
            |options| {
                let want = picks
                    .next()
                    .unwrap_or_else(|| panic!("{name}: no pick for {options:?}"));
                let i = options
                    .iter()
                    .position(|o| o.trim() == want)
                    .unwrap_or_else(|| panic!("{name}: {want} not in {options:?}"));
                i as i32 + 1
            },
        );
        assert!(picks.next().is_none(), "{name}: picks left over");
        trip
    }

    fn typing(&mut self, level: i32) -> Trip {
        self.game.engine.options.typing[1] = level;
        self.game.answer(&[TYPING]);
        let characters = self.characters();
        let cleared = CLEARED.map(|v| self.flag(v));
        let pick = characters
            .iter()
            .position(|&c| !cleared[c - 1])
            .map_or(1, |i| i as i32 + 1);
        let mut menus = 0;
        // The opponents (scripts) whose match was lost.
        let mut lost = BTreeSet::new();
        let mut current = String::new();
        self.until_start(
            |s, game| match s {
                Screen::PcMenu { set: 0, .. } => {
                    menus += 1;
                    Some(vec![if menus == 1 { 1 } else { 4 }])
                }
                Screen::PcMenu { .. } => Some(vec![pick]),
                Screen::TypingRound(word) => {
                    current = game.engine.visited.last().cloned().unwrap_or_default();
                    let result = if lost.contains(&current) { TYPED } else { LOST };
                    Some(vec![result, word.gauges.0, word.gauges.1])
                }
                Screen::TypingContinue { .. } => {
                    lost.insert(current.clone());
                    Some(vec![1])
                }
                _ => None,
            },
            |_| 1,
        )
    }

    fn quiz(&mut self, order: &[i32]) -> Trip {
        self.game.answer(&[QUIZ]);
        let mut lost = BTreeSet::new();
        let mut current = String::new();
        self.until_start(
            |s, game| match s {
                Screen::QuizTitle { .. } => Some(vec![1]),
                Screen::QuizOpponents { mask, .. } => {
                    let next = order.iter().find(|&&n| mask & (1 << (n - 1)) == 0);
                    Some(vec![*next.unwrap_or(&10)])
                }
                // 0 right, 1 wrong.
                Screen::QuizRound(_) => {
                    current = game.engine.visited.last().cloned().unwrap_or_default();
                    Some(vec![i32::from(!lost.contains(&current))])
                }
                Screen::QuizContinue { .. } => {
                    lost.insert(current.clone());
                    Some(vec![1])
                }
                _ => None,
            },
            |_| 1,
        )
    }

    /// The typing game's characters on its menu (1 碧, 2 奴隷碧, 3 女王碧,
    /// 4 マジカルリン), as `pc_start.obj` offers them.
    fn characters(&mut self) -> Vec<usize> {
        let first = self.flag(CLEARED[0]);
        let second = self.flag(CLEARED[1]);
        let rin = self.flag(GAME_OVER);
        match (first, second, rin) {
            (true, true, true) => vec![1, 2, 3, 4],
            (true, true, false) => vec![1, 2, 3],
            (true, false, true) => vec![1, 2, 4],
            (true, false, false) => vec![1, 2],
            (false, _, true) => vec![1, 4],
            (false, _, false) => vec![1],
        }
    }
}

/// The answer for screens a visit leaves alone.
fn default_answer(screen: &Screen) -> Vec<i32> {
    match screen {
        // The menu after the greeting: on to the start menu.
        Screen::StartMenu { .. } => vec![2],
        Screen::CategoryMenu { .. } => vec![0],
        Screen::ToggleMenu { mask } => vec![*mask],
        Screen::PcMenu { .. } | Screen::PcSubmenu { .. } => vec![1],
        Screen::QuizContinue { .. } | Screen::TypingContinue { .. } => vec![2],
        Screen::TypingRound(word) => vec![TYPED, word.gauges.0, word.gauges.1],
        _ => vec![],
    }
}

/// For each script of `SCRIPT.DAT`, the messages the engine records as
/// read: the pool entry of the first text logged before each message
/// call, with the text, when it is not empty.
fn messages(dir: &Path) -> BTreeMap<String, Vec<(u16, String)>> {
    let path = vnr_core::resolve_ci(dir, "PACK/SCRIPT.DAT").unwrap();
    let mut pack = Pack::open(&path).unwrap();
    let mut out = BTreeMap::new();
    for entry in pack.entries().to_vec() {
        let name = entry.name.to_ascii_lowercase();
        if !name.ends_with(".obj") {
            continue;
        }
        let script = Script::parse(&pack.read(&entry).unwrap()).unwrap();
        let mut found = Vec::new();
        let mut loaded = None;
        let mut first = None;
        for ins in &script.code {
            match (ins.op(), ins.operand()) {
                (Some(Opcode::Load), Operand::Pool(i)) => loaded = Some(i),
                (Some(Opcode::Load), _) => loaded = None,
                (Some(Opcode::Text), _) => first = first.or(loaded),
                // The message calls (`Engine::sys`).
                (
                    Some(Opcode::Sys),
                    Operand::Pair(0x01 | 0xe8 | 0xea | 0xb4..=0xb6 | 0xec..=0xef, _),
                ) => {
                    if let Some(i) = first.take() {
                        let text = script.text(i).unwrap_or_default();
                        if !text.trim().is_empty() {
                            found.push((i, text));
                        }
                    }
                }
                (Some(Opcode::Sys | Opcode::ClearText), _) => first = None,
                _ => {}
            }
        }
        if !found.is_empty() {
            out.insert(name, found);
        }
    }
    out
}

#[test]
fn every_ending_is_reached() {
    let Some(dir) = game_dir() else {
        eprintln!("PBOX_GAME_DIR not set, skipping");
        return;
    };
    let mut d = Driver::new(&dir);

    for route in &routes() {
        let trip = d.visit(&Visit::SideStory(route));
        let story: Vec<_> = trip.scripts.iter().filter(|s| *s != "start.obj").collect();
        assert_eq!(
            story.last().map(|s| s.as_str()),
            Some(route.ending.as_str()),
            "{}: {story:?}",
            route.name
        );
        assert_eq!(trip.credits, route.credits, "{}", route.name);
    }

    // 碧, 奴隷碧, 女王碧 at MANIA, マジカルリン: each match ends in the
    // character's epilogue.
    for (i, level) in [0, 0, MANIA, 0].into_iter().enumerate() {
        let trip = d.visit(&Visit::Typing { level });
        let epilogue = format!("pc{}_epi.obj", i + 1);
        assert!(trip.scripts.contains(&epilogue), "{:?}", trip.scripts);
        assert!(d.flag(CLEARED[i]), "{epilogue}");
    }
    for (input, again, split) in [(1, 0, 1), (2, 0, 2), (1, 8, 2)] {
        let trip = d.visit(&Visit::Lessons {
            input,
            again,
            split,
        });
        assert!(trip.scripts.contains(&"pc_tut.obj".into()));
    }

    // Each opponent has lines for coming first, last or in between.
    for first in 1..=8 {
        let order: Vec<i32> = (0..8).map(|i| (first - 1 + i) % 8 + 1).collect();
        let trip = d.visit(&Visit::Quiz { order: &order });
        assert!(
            trip.scripts.contains(&"qp_epi.obj".into()),
            "{:?}",
            trip.scripts
        );
    }
    d.visit(&Visit::QuizOver);

    for mask in 0..128 {
        let trip = d.visit(&Visit::AfterStory(mask));
        assert!(trip.scripts.contains(&"afterpm1.obj".into()), "{mask:#x}");
    }
    assert!(d.flag(MANIA_CLEARED));
    d.visit(&Visit::StaffRoom);
    d.visit(&Visit::Extras { full_screen: false });
    d.visit(&Visit::Extras { full_screen: true });
    d.quit();

    let all = messages(&dir);
    let mut read = BTreeSet::new();
    d.collect(&all, &mut read);
    drop(d);
    // Night, morning, afternoon and evening, the explanation with and
    // without the after-stories.
    for (hour, story_seen) in [(2, false), (6, true), (12, false), (18, true)] {
        Driver::greeted(&dir, hour, story_seen).collect(&all, &mut read);
    }

    let mut unread = Vec::new();
    for (name, list) in &all {
        for (i, text) in list {
            if !read.contains(&(name.clone(), *i))
                && !NEVER_SHOWN.contains(&(name.as_str(), text.as_str()))
            {
                unread.push(format!("{name} {i} {text}"));
            }
        }
    }
    assert!(
        unread.is_empty(),
        "{} messages never shown:\n{}",
        unread.len(),
        unread.join("\n")
    );
}
