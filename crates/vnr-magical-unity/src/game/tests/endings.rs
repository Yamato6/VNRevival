//! Every ending, played through the session with the keys.

use super::*;

/// How a stage is played.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Plan {
    /// Every answer right at once.
    Win,
    /// Slow right answers until the stage clock runs out in the command
    /// whose time-over has its scene.
    TimeOver,
    /// Every answer wrong, until the continue screen.
    Lose,
}

/// The answer to give now, if any: right or wrong.
fn answer(game: &Game, plan: Plan) -> Option<bool> {
    let Request::Ask {
        command,
        question_ms,
        stage_ms,
        ..
    } = game.request()
    else {
        return None;
    };
    game.asking()?;
    let (question_ms, stage_ms) = (u64::from(*question_ms), u64::from(*stage_ms));
    let late = question_ms.saturating_sub(SECOND_MS);
    match plan {
        Plan::Win => Some(true),
        Plan::Lose => Some(false),
        Plan::TimeOver => {
            let stage = game
                .flow()
                .module()
                .stages
                .get(game.flow().stage().checked_sub(1)?)?;
            if stage.time_over_command == Some(*command) {
                // Keep the boss alive, answering late, until the stage
                // clock can end a question.
                let hit_points = game.flow().battle().map_or(0, |(_, hp)| hp);
                (stage_ms > question_ms && game.elapsed() >= late).then_some(hit_points > 1)
            } else {
                let wait = stage_ms.saturating_sub(50_000).min(late);
                (game.elapsed() >= wait).then_some(true)
            }
        }
    }
}

const SECOND_MS: u64 = 1000;

/// What a game played to its ending went through.
struct Played {
    ending: u32,
    clear_flags: u32,
    /// Stages whose time-over scene played.
    time_overs: BTreeSet<usize>,
    continues: usize,
    record: store::Record,
}

/// A new game, each stage played as `plan` says (given the stage and
/// whether it was lost before), skipping all but the questions, until
/// the staff roll goes back to VNRevival's menu.
fn play(saves: &Path, name: &str, plan: impl Fn(usize, bool) -> Plan) -> Option<Played> {
    let mut game = Game::new(&game_dir()?, String::new()).unwrap();
    game.set_saves_dir(Some(saves.to_path_buf()));
    let mut player = Player::new(game);
    player.game.start(Start::NewGame).unwrap();
    let (mut time_overs, mut continues, mut lost) = (BTreeSet::new(), 0, BTreeSet::new());
    let mut last = Request::Quit;
    let mut held = false;
    let mut playing = 0;
    for _ in 0..1800 * SECOND {
        let request = player.game.request().clone();
        // The continue screen takes the stage number back one.
        if matches!(request, Request::Ask { .. }) {
            playing = player.game.flow().stage();
        }
        if request != last {
            match request {
                Request::Line {
                    scene: SceneRef::TimeOver,
                    ..
                } => {
                    time_overs.insert(player.game.flow().stage());
                }
                Request::Continue => {
                    continues += 1;
                    lost.insert(playing);
                }
                _ => {}
            }
            last = request.clone();
        }
        let mut input = Vec::new();
        if request == Request::Continue && matches!(player.game.doing, Doing::Menu) {
            if held {
                input.push(InputEvent::KeyUp(Key::Control));
                held = false;
            } else if player.game.wipe.is_none() {
                let picked = player.game.menu.as_ref().and_then(|m| m.picked());
                let key = if picked == Some(0) {
                    Key::Enter
                } else {
                    Key::Left
                };
                input.push(InputEvent::KeyDown(key));
            }
        } else {
            let stage = player.game.flow().stage();
            let plan = plan(stage, lost.contains(&stage));
            match answer(&player.game, plan) {
                Some(true) => input.extend(right_answer_key(&player.game)),
                Some(false) => input.extend(wrong_answer_key(&player.game)),
                None => {}
            }
            input.push(InputEvent::KeyDown(Key::Control));
            held = true;
        }
        if player.step(&input) == SessionEvent::ToMenu {
            return Some(Played {
                ending: player.game.flow().ending(),
                clear_flags: player.game.flow().clear_flags(),
                time_overs,
                continues,
                record: player.game.record().clone(),
            });
        }
    }
    panic!(
        "{name} stuck ({continues} continues, lost {lost:?}, time-overs {time_overs:?}) at {:?}, stage {}, battle {:?}, asking {:?}, elapsed {}, doing {:?}",
        player.game.request(),
        player.game.flow().stage(),
        player.game.flow().battle(),
        player.game.asking().map(|q| q.hover),
        player.game.elapsed(),
        std::mem::discriminant(&player.game.doing),
    );
}

/// Each set of clear bits (stages 1, 2 and 4 won before their clock ran
/// out) gives its own ending, played from a new game to its staff roll;
/// one of them loses stage 3 once and continues.
#[test]
fn every_ending_is_reached() {
    if game_dir().is_none() {
        return;
    }
    let played: Vec<(u32, Played)> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..8u32)
            .map(|bits| {
                scope.spawn(move || {
                    let won = |stage: usize| match stage {
                        1 => bits & 1 != 0,
                        2 => bits & 2 != 0,
                        4 => bits & 4 != 0,
                        _ => true,
                    };
                    let saves = std::env::temp_dir()
                        .join(format!("vnr-mu-ending{bits}-{}", std::process::id()));
                    let _ = std::fs::remove_dir_all(&saves);
                    let played = play(
                        &saves,
                        &format!("bits {bits:03b}"),
                        |stage, lost| match stage {
                            3 if bits == 7 && !lost => Plan::Lose,
                            s if won(s) => Plan::Win,
                            _ => Plan::TimeOver,
                        },
                    );
                    let _ = std::fs::remove_dir_all(&saves);
                    (bits, played.unwrap())
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    let mut endings = BTreeSet::new();
    for (bits, played) in played {
        let ending = (bits ^ 4) + 1;
        assert_eq!(played.clear_flags, bits, "bits {bits:03b}");
        assert_eq!(played.ending, ending, "bits {bits:03b}");
        let time_overs: BTreeSet<usize> = [(1, 1), (2, 2), (4, 4)]
            .into_iter()
            .filter(|&(bit, _)| bits & bit == 0)
            .map(|(_, stage)| stage)
            .collect();
        assert_eq!(played.time_overs, time_overs, "bits {bits:03b}");
        assert_eq!(played.continues, usize::from(bits == 7));
        assert_eq!(played.record.endings, BTreeSet::from([ending]));
        let fin = format!("fin{ending}");
        assert!(
            ["", "a", "b"]
                .map(|v| format!("{fin}{v}"))
                .iter()
                .all(|p| played.record.pictures.contains(p)),
            "ending {ending}: {:?}",
            played.record.pictures
        );
        endings.insert(ending);
    }
    assert_eq!(endings, (1..=8).collect());
}
