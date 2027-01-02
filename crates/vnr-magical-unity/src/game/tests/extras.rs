//! VNRevival's own: saves, the record of the extras and their replays,
//! translations.

use overflow_mainsystem::unity_text::{export_module, export_quiz};

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vnr-mu-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A game keeping its record in `saves`, not started.
fn open_in(saves: &Path) -> Option<Player> {
    let mut game = Game::new(&game_dir()?, String::new()).unwrap();
    game.set_saves_dir(Some(saves.to_path_buf()));
    Some(Player::new(game))
}

fn skipping(player: &mut Player) -> SessionEvent {
    let mut input = vec![InputEvent::KeyDown(Key::Control)];
    input.extend(right_answer_key(&player.game));
    player.step(&input)
}

/// A save made anywhere in a stage plays that stage again from its
/// start, with the lives, clear bits and draw it began with.
#[test]
fn saves_and_loads() {
    let Some(mut player) = Player::open() else {
        return;
    };
    let in_stage_2 = |g: &Game| g.flow().stage() == 2 && asking(g);
    assert!(player.answering(120 * SECOND, true, in_stage_2));
    assert!(player.game.can_save());
    let begun = player.game.flow().begun().cloned().unwrap();
    assert_eq!((begun.stage, begun.clear_flags), (2, 1));
    let saved = player.game.save().unwrap();
    assert_eq!(saved.chapter, "ステージ2");
    assert_eq!(saved.excerpt, format!("ライフ {}", begun.lives));

    // On into stage 3, then back.
    assert!(player.answering(120 * SECOND, true, |g| g.flow().stage() == 3));
    player.game.load(&saved).unwrap();
    assert_eq!(player.game.flow().stage(), 2);
    assert_eq!(player.game.flow().begun(), Some(&begun));
    assert_eq!(player.game.flow().lives(), begun.lives);
    assert_eq!(player.game.save().unwrap().payload, saved.payload);
    assert!(player.game.hud_shown && player.game.asking().is_none());
    // The stage plays on from its start: the same first question.
    let first = |p: &mut Player| {
        assert!(p.answering(60 * SECOND, true, asking));
        p.game.asking().unwrap().asked
    };
    let asked = first(&mut player);
    player.game.load(&saved).unwrap();
    assert_eq!(first(&mut player), asked);
    assert!(player.answering(120 * SECOND, true, |g| g.flow().stage() == 3));

    // Not on the game's own screens.
    let mut other = Player::open().unwrap();
    other.game.start(Start::OriginalTitle).unwrap();
    assert!(
        other.until(10 * SECOND, &[InputEvent::KeyDown(Key::Control)], |g| {
            matches!(g.doing, Doing::Menu)
        })
    );
    assert!(!other.game.can_save());
    assert!(other.game.save().is_err());
}

/// A whole game fills the record of the extras: the staff pictures of its
/// ending, its music, the ending and every movie; another session reads
/// the same record.
#[test]
fn the_extras_fill_as_the_game_plays() {
    let saves = scratch("record");
    let Some(mut player) = open_in(&saves) else {
        return;
    };
    player.game.start(Start::NewGame).unwrap();
    assert!(player.game.gallery().iter().all(|e| !e.seen()));
    assert!(player.game.scenes().iter().all(|s| !s.unlocked));
    let over = (0..150 * SECOND).any(|_| skipping(&mut player) == SessionEvent::ToMenu);
    assert!(over, "stuck at {:?}", player.game.request());
    assert_eq!(player.game.flow().ending(), 4);

    let record = player.game.record().clone();
    assert_eq!(record.endings, BTreeSet::from([4]));
    assert_eq!(record.movies.len(), 10);
    for track in [
        "1トキメキ",
        "2さかさま",
        "3MagicalGirl",
        "4ホホエミ",
        "ending_short",
    ] {
        assert!(record.tracks.contains(track), "{track} not heard");
    }
    assert!(!record.tracks.contains("opening"), "the title was skipped");
    let gallery = player.game.gallery();
    assert_eq!(gallery.len(), 22);
    let seen: Vec<usize> = (0..gallery.len()).filter(|&i| gallery[i].seen()).collect();
    let mut expected: Vec<usize> = (0..13).collect();
    expected.extend([13 + 3, 21]);
    assert_eq!(seen, expected);
    assert_eq!(gallery[16].variants, [true, true, true]);
    let scenes = player.game.scenes();
    let unlocked: Vec<&str> = (scenes.iter().filter(|s| s.unlocked))
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(unlocked.len(), 11);
    assert_eq!(unlocked[0], "ending4");
    assert_eq!(unlocked[1], "movie:prorogue");

    // Every picture, track and thumbnail is there.
    for (i, entry) in gallery.iter().enumerate() {
        assert!(player.game.gallery_thumbnail(i).is_some());
        for v in 0..entry.variants.len() {
            assert!(player.game.gallery_picture(i, v).is_some(), "{i} {v}");
        }
    }
    for i in 0..player.game.tracks().len() {
        assert!(player.game.track(i).is_some(), "track {i}");
    }
    for (i, scene) in scenes.iter().enumerate() {
        let thumb = player.game.scene_thumbnail(i);
        assert!(thumb.is_some_and(|t| t.width > 0), "{}", scene.id);
    }

    let again = open_in(&saves).unwrap();
    assert_eq!(again.game.record(), &record);
    let _ = std::fs::remove_dir_all(&saves);
}

/// An ending's staff roll replays alone and goes back to the list; a
/// movie does too, and the pause menu can leave it.
#[test]
fn scenes_replay_alone() {
    let saves = scratch("replay");
    let Some(mut player) = open_in(&saves) else {
        return;
    };
    assert!(player.game.start(Start::Scene("ending9".into())).is_err());
    player.game.start(Start::Scene("ending2".into())).unwrap();
    assert!(player.game.in_scene() && !player.game.can_save());
    assert!(player.until(3 * SECOND, &[], |g| g.full.is_some()));
    assert_eq!(player.game.music.as_deref(), Some(STAFF_MUSIC));
    let over = (0..30 * SECOND)
        .any(|_| player.step(&[InputEvent::KeyDown(Key::Control)]) == SessionEvent::ToMenu);
    assert!(over);
    player.step(&[InputEvent::KeyUp(Key::Control)]);
    assert!(!player.game.in_scene());
    assert!(player.game.record().pictures.contains("fin2b"));
    assert_eq!(player.game.flow().stage(), 0, "the game did not move");

    player
        .game
        .start(Start::Scene("movie:stage2".into()))
        .unwrap();
    assert!(player.until(3, &[], |g| g.movie.is_some()));
    player.until(SECOND, &[], |_| false);
    player.shoot("replay-movie");
    player.game.leave_scene();
    assert_eq!(player.step(&[]), SessionEvent::ToMenu);
    assert!(player.game.movie.is_none() && !player.game.in_scene());

    // A boss movie centred over black, with its sound, to its end.
    player
        .game
        .start(Start::Scene("movie:2bos2".into()))
        .unwrap();
    assert!(player.until(3, &[], |g| g.boss_movie.is_some()));
    player.until(SECOND, &[], |_| false);
    player.shoot("replay-boss-movie");
    let over = (0..60 * SECOND).any(|_| player.step(&[]) == SessionEvent::ToMenu);
    assert!(over);
    let _ = std::fs::remove_dir_all(&saves);
}

/// A mod's `data.po` and `m-unity.po` replace the quiz and the scenes'
/// lines and names; the choice is kept for the next session.
#[test]
fn plays_a_translation() {
    let Some(mut player) = Player::open() else {
        return;
    };
    let mods = scratch("mods");
    let text = mods.join("en/text");
    std::fs::create_dir_all(&text).unwrap();
    std::fs::write(mods.join("en/mod.json"), r#"{ "name": "English" }"#).unwrap();
    let mut quiz = export_quiz(&player.game.original_quiz, "en");
    for (n, m) in quiz.messages.iter_mut().enumerate() {
        m.string = format!("Quiz text {n}");
    }
    std::fs::write(text.join("data.po"), quiz.write()).unwrap();
    let mut module = export_module(&player.game.original_module, "en");
    for (n, m) in module.messages.iter_mut().enumerate() {
        m.string = if m.extracted_comments[0].starts_with("speaker") {
            format!("Name {n}")
        } else {
            format!("Line {n}")
        };
    }
    std::fs::write(text.join("m-unity.po"), module.write()).unwrap();

    let saves = scratch("mod-saves");
    player.game.set_saves_dir(Some(saves.clone()));
    player.game.set_mods_dir(Some(mods.clone()));
    let option = &player.game.options(Language::English)[0];
    assert_eq!((option.value.as_str(), option.choices.len()), ("", 2));
    assert!(player.game.set_option("translation", "fr").is_err());
    player.game.set_option("translation", "en").unwrap();
    assert_eq!(player.game.options(Language::English)[0].value, "en");

    player.game.start(Start::NewGame).unwrap();
    let held = [InputEvent::KeyDown(Key::Control)];
    assert!(player.until(10 * SECOND, &held, |g| in_line(g, 0)));
    let lines = player.game.text_lines();
    assert!(
        lines[0].starts_with("Name ") && lines[1].starts_with("Line "),
        "{lines:?}"
    );
    assert!(player.answering(60 * SECOND, true, asking));
    let asked = player.game.asking().unwrap().asked;
    let question = &player.game.quiz.questions[asked.question];
    assert!(question.lines[0].starts_with("Quiz text "));
    assert!(question.answers.iter().all(|a| a.starts_with("Quiz text ")));

    // The next session uses it too; the original comes back.
    let mut again = Game::new(&game_dir().unwrap(), String::new()).unwrap();
    again.set_saves_dir(Some(saves.clone()));
    again.set_mods_dir(Some(mods.clone()));
    assert!(again.quiz.questions[0].lines[0].starts_with("Quiz text "));
    again.set_option("translation", "").unwrap();
    assert_eq!(again.quiz.questions[0], again.original_quiz.questions[0]);
    let _ = std::fs::remove_dir_all(&mods);
    let _ = std::fs::remove_dir_all(&saves);
}
