//! Walks the scripts headless: every message, pause and screen is
//! answered at once by a fixed policy. Runs when `PBOX_GAME_DIR` names the
//! install.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use vnr_pbox::game::{Game, Request, Screen};
use vnr_pbox::stage::Audio;

fn game_dir() -> Option<PathBuf> {
    std::env::var_os("PBOX_GAME_DIR").map(PathBuf::from)
}

/// How a walk went.
#[derive(Default)]
struct Walk {
    /// Requests by kind.
    counts: BTreeMap<String, usize>,
    /// Screens in the order they came, with the answer given.
    screens: Vec<(Screen, Vec<i32>)>,
    staff_rolls: usize,
    /// Sound cues by kind.
    audio: BTreeMap<String, usize>,
    /// Backgrounds that reached the screen.
    backgrounds: BTreeSet<String>,
    /// Whether the oden-stall scene was on screen.
    sanm: bool,
    /// Why the walk stopped.
    end: String,
}

/// Answers requests until `answer` returns `None` for a screen or the
/// game stops; `limit` bounds the number of requests.
fn walk(
    game: &mut Game,
    limit: usize,
    mut answer: impl FnMut(&Screen) -> Option<Vec<i32>>,
) -> Walk {
    let mut out = Walk::default();
    for _ in 0..limit {
        let request = game.run().clone();
        for cue in game.engine.take_audio() {
            let kind = format!("{cue:?}");
            let kind = kind.split(['(', ' ', '{']).next().unwrap_or("").to_string();
            *out.audio.entry(kind).or_default() += 1;
            if let Audio::Music { midi: Some(_), .. } = cue {
                *out.audio.entry("Midi".into()).or_default() += 1;
            }
        }
        let scene = game.engine.scene();
        out.backgrounds.extend(scene.background.clone());
        out.sanm |= scene.sanm.is_some();
        let kind = format!("{request:?}");
        let kind = kind.split(['(', ' ', '{']).next().unwrap_or("").to_string();
        *out.counts.entry(kind).or_default() += 1;
        match request {
            Request::Screen { screen, .. } => {
                let Some(values) = answer(&screen) else {
                    out.end = format!("stopped at {screen:?}");
                    return out;
                };
                out.screens.push((screen, values.clone()));
                game.answer(&values);
            }
            Request::Message(message) => {
                let (speaker, text) = (&message.speaker.1, &message.text);
                assert!(
                    !text.contains('$') && !speaker.contains('$'),
                    "{speaker}: {text}"
                );
            }
            Request::Choice { .. } => game.answer(&[1]),
            Request::StaffRoll { .. } => out.staff_rolls += 1,
            Request::Quit => {
                out.end = "quit".into();
                return out;
            }
            Request::Ended(reason) => {
                out.end = format!("ended: {reason}");
                return out;
            }
            _ => {}
        }
    }
    out.end = "request limit".into();
    out
}

/// Answers the start menu with `entry` once, plays each minigame once
/// (missing every word and question, so the first match is lost) and
/// leaves it the next time its menu comes; the walk stops when the start
/// menu comes back.
fn policy(entry: i32) -> impl FnMut(&Screen) -> Option<Vec<i32>> {
    let mut started = false;
    let mut quiz_titles = 0;
    let mut pc_titles = 0;
    move |screen| {
        Some(match screen {
            // The menu after the greeting: straight to the start menu.
            Screen::StartMenu { current } if *current != 0 => vec![2],
            Screen::StartMenu { .. } if started => return None,
            Screen::StartMenu { .. } => {
                started = true;
                vec![entry]
            }
            Screen::Title { .. } => vec![1],
            Screen::QuizTitle { .. } => {
                quiz_titles += 1;
                vec![if quiz_titles == 1 { 1 } else { 3 }]
            }
            Screen::QuizOpponents { .. } => vec![1],
            Screen::QuizContinue { .. } | Screen::TypingContinue { .. } => vec![2],
            Screen::QuizRound { .. } => vec![1],
            Screen::TypingRound(word) => vec![1, word.gauges.0, word.gauges.1],
            Screen::PcMenu { set: 0, .. } => {
                pc_titles += 1;
                vec![if pc_titles == 1 { 1 } else { 4 }]
            }
            Screen::PcMenu { .. } | Screen::PcSubmenu { .. } => vec![1],
            Screen::CategoryMenu { .. } => vec![0],
            Screen::ToggleMenu { mask } => vec![*mask],
            _ => vec![],
        })
    }
}

fn walk_entry(dir: &std::path::Path, entry: i32) -> (Game, Walk) {
    let mut game = Game::new(dir).unwrap();
    game.engine.hour = Some(12);
    let w = walk(&mut game, 100_000, policy(entry));
    (game, w)
}

#[test]
fn side_story_reaches_its_ending() {
    let Some(dir) = game_dir() else {
        eprintln!("PBOX_GAME_DIR not set, skipping");
        return;
    };
    let (game, w) = walk_entry(&dir, 3);
    eprintln!("{:?}", w.counts);
    assert!(w.end.starts_with("stopped at StartMenu"), "{}", w.end);
    assert_eq!(w.staff_rolls, 1);
    assert!(
        game.engine.unknown().is_empty(),
        "{:?}",
        game.engine.unknown()
    );
    let visited = &game.engine.visited;
    for script in ["gaiden.obj", "pm0831g.obj", "pm0926ga.obj"] {
        assert!(visited.iter().any(|s| s == script), "never loaded {script}");
    }
    assert_eq!(visited.last().map(String::as_str), Some("start.obj"));
}

#[test]
fn every_start_menu_entry_comes_back() {
    let Some(dir) = game_dir() else {
        eprintln!("PBOX_GAME_DIR not set, skipping");
        return;
    };
    // Entry 6 (the extras guide) stays in start.obj.
    let scripts = [
        (1, Some("pc1_ai.obj")),
        (2, Some("qp_btl.obj")),
        (4, Some("afterpm1.obj")),
        (5, Some("movie.obj")),
        (6, None),
        (7, Some("staff.obj")),
    ];
    for (entry, script) in scripts {
        let (game, w) = walk_entry(&dir, entry);
        eprintln!("entry {entry}: {:?}", w.counts);
        assert!(
            w.end.starts_with("stopped at StartMenu"),
            "entry {entry}: {}",
            w.end
        );
        assert!(
            game.engine.unknown().is_empty(),
            "{:?}",
            game.engine.unknown()
        );
        if let Some(script) = script {
            let visited = &game.engine.visited;
            assert!(
                visited.iter().any(|s| s == script),
                "entry {entry} never loaded {script}"
            );
        }
    }
    // The last entry closes the game.
    let (_, w) = walk_entry(&dir, 8);
    assert_eq!(w.end, "quit");
}

#[test]
fn every_file_the_walks_ask_for_exists() {
    let Some(dir) = game_dir() else {
        eprintln!("PBOX_GAME_DIR not set, skipping");
        return;
    };
    let mut total = Walk::default();
    for entry in 1..=7 {
        let (game, w) = walk_entry(&dir, entry);
        assert!(
            game.engine.missing().is_empty(),
            "entry {entry}: {:?}",
            game.engine.missing()
        );
        for (kind, n) in w.audio {
            *total.audio.entry(kind).or_default() += n;
        }
        total.backgrounds.extend(w.backgrounds);
        total.sanm |= w.sanm;
    }
    eprintln!(
        "{} backgrounds, sound: {:?}",
        total.backgrounds.len(),
        total.audio
    );
    for kind in [
        "Music",
        "Midi",
        "Sound",
        "StopMusic",
        "FadeMusic",
        "StopVoice",
    ] {
        assert!(total.audio.contains_key(kind), "no {kind} cue");
    }
    assert!(total.sanm, "the oden-stall scene never came");
    assert!(!total.backgrounds.contains("dummy"));
}
