//! The game's own screens: logo, title, quit dialog, continue, game over
//! and the staff roll.

use super::*;

/// A player on the original start-up (logo, then title).
fn open_original() -> Option<Player> {
    let mut player = Player::new(Game::new(&game_dir()?, String::new()).unwrap());
    player.game.start(Start::OriginalTitle).unwrap();
    Some(player)
}

fn at_title(game: &Game) -> bool {
    game.at_title() && game.wipe.is_none()
}

/// A point of the screen on menu button `b`.
fn on_button(game: &Game, b: usize) -> (i32, i32) {
    let menu = game.menu.as_ref().unwrap();
    (0..HEIGHT as i32)
        .step_by(4)
        .flat_map(|y| (0..WIDTH as i32).step_by(4).map(move |x| (x, y)))
        .find(|&p| menu.button_at(p) == Some(b))
        .unwrap()
}

fn picked(game: &Game) -> Option<usize> {
    game.menu.as_ref().and_then(|m| m.picked())
}

/// The key that takes the light to a wrong plate and picks it.
fn wrong_answer_key(game: &Game) -> Option<InputEvent> {
    let quiz = game.asking()?;
    let wrong = quiz.asked.right_plate() ^ 1;
    let key = match quiz.hover {
        None => Key::Down,
        Some(p) if p == wrong => Key::Enter,
        Some(p) if (p ^ wrong) & 1 != 0 => Key::Right,
        Some(_) => Key::Down,
    };
    Some(InputEvent::KeyDown(key))
}

/// The logo comes in from black and stays 3 s, then the title comes with
/// its music; nothing is picked with the pointer off the buttons.
#[test]
fn the_logo_then_the_title() {
    let Some(mut player) = open_original() else {
        return;
    };
    assert_eq!(player.game.request(), &Request::Logo);
    player.until(SECOND, &[], |_| false);
    assert!(player.game.full.is_some(), "LOGO.CGD");
    player.shoot("logo");
    // 0.5 s in, 3 s, 0.5 s out, 0.5 s in: not before 4 s.
    assert!(!player.until(3 * SECOND, &[], at_title));
    assert!(player.until(2 * SECOND, &[], at_title));
    assert_eq!(player.game.music.as_deref(), Some("opening"));
    assert_eq!(picked(&player.game), None);
    player.shoot("title");
}

/// A click ends the logo at once.
#[test]
fn a_click_ends_the_logo() {
    let Some(mut player) = open_original() else {
        return;
    };
    let click = [InputEvent::MouseDown {
        button: MouseButton::Left,
        x: 10,
        y: 10,
    }];
    player.until(SECOND, &[], |_| false);
    player.step(&click);
    assert!(player.until(2 * SECOND, &[], at_title));
}

/// The pointer picks the button under it with SE 031; a click on it takes
/// it with SE 032: the title fades out and stage 1 begins.
#[test]
fn the_title_starts_a_new_game() {
    let Some(mut player) = open_original() else {
        return;
    };
    assert!(player.until(6 * SECOND, &[], at_title));
    let (x, y) = on_button(&player.game, 0);
    player.step(&[InputEvent::MouseMove { x, y }]);
    assert_eq!(picked(&player.game), Some(0));
    assert!(player.game.playing(CHANNEL_SE0), "SE 031");
    player.shoot("title-start");
    player.step(&[InputEvent::MouseDown {
        button: MouseButton::Left,
        x,
        y,
    }]);
    assert!(player.game.playing(CHANNEL_SE1), "SE 032");
    assert!(!player.game.at_title());
    assert!(player.until(2 * SECOND, &[], |g| {
        matches!(
            g.request(),
            Request::StageBegin { stage: 1 } | Request::Movie { .. }
        )
    }));
}

/// The keys move the pick round the two buttons; Enter on the second
/// opens the quit dialog, which takes the input: Escape cancels it, Enter
/// quits (終了 has the focus) and the game exits.
#[test]
fn the_quit_dialog_asks_first() {
    let Some(mut player) = open_original() else {
        return;
    };
    assert!(player.until(6 * SECOND, &[], at_title));
    let key = |k| [InputEvent::KeyDown(k)];
    player.step(&key(Key::Down));
    assert_eq!(
        picked(&player.game),
        Some(0),
        "from none, down picks the first"
    );
    player.step(&key(Key::Down));
    assert_eq!(picked(&player.game), Some(1));
    player.step(&key(Key::Down));
    assert_eq!(picked(&player.game), Some(0), "round again");
    player.step(&key(Key::Up));
    assert_eq!(picked(&player.game), Some(1));
    player.step(&key(Key::Enter));
    assert!(player.game.own_screen(), "the dialog is up");
    player.step(&[]);
    player.shoot("quit");
    player.step(&key(Key::Escape));
    assert!(!player.game.own_screen());
    assert!(player.game.at_title());
    player.step(&key(Key::Enter));
    assert!(player.game.own_screen());
    // A click on キャンセル cancels too.
    let (x, y, w, h) = QuitDialog::button_rect(1);
    let (x, y) = (x + w / 2, y + h / 2);
    player.step(&[InputEvent::MouseDown {
        button: MouseButton::Left,
        x,
        y,
    }]);
    player.step(&[InputEvent::MouseUp {
        button: MouseButton::Left,
        x,
        y,
    }]);
    assert!(!player.game.own_screen());
    player.step(&key(Key::Enter));
    player.step(&key(Key::Enter));
    let exit = (0..2 * SECOND).any(|_| player.step(&[]) == SessionEvent::Exit);
    assert!(exit);
}

/// Out of lives, the continue screen fades in over the stage with its
/// music; Right picks いいえ and it goes to the game over, which waits for
/// a click and goes back to the title (here VNRevival's menu).
#[test]
fn giving_up_ends_the_game() {
    let Some(mut player) = at_continue_by_wrong_answers() else {
        return;
    };
    assert_eq!(player.game.request(), &Request::Continue);
    assert_eq!(player.game.music.as_deref(), Some("continue"));
    player.shoot("continue");
    player.step(&[InputEvent::KeyDown(Key::Right)]);
    assert_eq!(
        picked(&player.game),
        Some(0),
        "from none, right picks the first"
    );
    player.step(&[InputEvent::KeyDown(Key::Right)]);
    assert_eq!(picked(&player.game), Some(1));
    player.step(&[InputEvent::KeyDown(Key::Enter)]);
    assert!(player.until(2 * SECOND, &[], |g| *g.request() == Request::GameOver));
    assert!(!player.until(3 * SECOND, &[], |g| *g.request() != Request::GameOver));
    assert_eq!(player.game.music.as_deref(), Some("gameover"));
    player.shoot("game-over");
    player.step(&[InputEvent::MouseDown {
        button: MouseButton::Left,
        x: 10,
        y: 10,
    }]);
    let to_menu = (0..2 * SECOND).any(|_| player.step(&[]) == SessionEvent::ToMenu);
    assert!(to_menu);
}

/// はい plays the lost stage again, with five lives.
#[test]
fn continuing_plays_the_stage_again() {
    let Some(mut player) = at_continue_by_wrong_answers() else {
        return;
    };
    player.step(&[InputEvent::KeyDown(Key::Left)]);
    assert_eq!(
        picked(&player.game),
        Some(1),
        "from none, left picks the last"
    );
    player.step(&[InputEvent::KeyDown(Key::Left)]);
    assert_eq!(picked(&player.game), Some(0));
    player.step(&[InputEvent::KeyDown(Key::Enter)]);
    // `StageBegin` is answered in the frame it comes.
    assert!(player.until(2 * SECOND, &[], |g| *g.request() != Request::Continue));
    assert!(
        !matches!(player.game.request(), Request::GameOver),
        "{:?}",
        player.game.request()
    );
    assert_eq!(player.game.flow().stage(), 1);
    assert_eq!(player.game.flow().lives(), 5);
}

/// A player at the continue screen: stage 1 lost by wrong answers,
/// skipping all but the questions.
fn at_continue_by_wrong_answers() -> Option<Player> {
    let mut player = Player::open()?;
    for _ in 0..600 * SECOND {
        let mut input: Vec<InputEvent> = wrong_answer_key(&player.game).into_iter().collect();
        if player.game.asking().is_none() {
            input.push(InputEvent::KeyDown(Key::Control));
        }
        player.step(&input);
        if matches!(player.game.doing, Doing::Menu) && player.game.wipe.is_none() {
            player.step(&[InputEvent::KeyUp(Key::Control)]);
            return Some(player);
        }
    }
    panic!("stuck at {:?}", player.game.request());
}

/// `Game_StaffRoll` for every ending: the pictures it shows exist.
#[test]
fn every_staff_roll_has_its_pictures() {
    let Some(mut player) = Player::open() else {
        return;
    };
    for k in 1..=8 {
        player.game.staff_roll(k);
        let shown: Vec<String> = (player.game.acts.iter())
            .filter_map(|a| match a {
                Act::Show(path, _) => Some(path.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(shown.len(), 13 + 3 + 2);
        assert!(shown.contains(&format!("GRAPHIC/EVT/Fin{k}b.CGD")));
        for path in shown {
            assert!(player.game.assets.has(&path), "{path}");
        }
    }
}

/// The staff roll runs 108 s: 18 fades of 1 s, 16 pictures of 5.5 s and
/// one of 2 s; then back to the logo.
#[test]
fn the_staff_roll_runs_to_its_end() {
    let Some(mut player) = Player::open() else {
        return;
    };
    player.game.request = Request::StaffRoll { ending: 1 };
    player.game.since = player.game.frame;
    player.game.serve();
    let staff = |g: &Game| matches!(g.request(), Request::StaffRoll { .. });
    player.until(2 * SECOND, &[], |_| false);
    player.shoot("staff-roll");
    assert!(!player.until(104 * SECOND, &[], |g| !staff(g)));
    assert!(player.until(6 * SECOND, &[], |g| !staff(g)));
}
