//! サマーラディッシュ２ (`SUMMER_RADISH2_GAME_DIR`).

use overflow_mainsystem::PackGroup;
use overflow_mainsystem::xml_script::SUMMER_RADISH2_PLACES;

use super::*;

fn open2() -> Option<Game> {
    let dir = std::env::var_os("SUMMER_RADISH2_GAME_DIR");
    if dir.is_none() {
        eprintln!("SUMMER_RADISH2_GAME_DIR not set, skipping");
    }
    Some(Game::new(&PathBuf::from(dir?), String::new()).unwrap())
}

/// The scripts that run: a patch pack's copy before the main pack's.
fn scripts2(root: &Path) -> Vec<(String, XmlScript)> {
    let mut group = PackGroup::open(pack_dir(root).unwrap(), "SCRIPT").unwrap();
    let names: Vec<String> = group.names().into_iter().map(str::to_owned).collect();
    (names.into_iter())
        .map(|name| {
            let data = group.read(&name).unwrap().unwrap();
            (name, XmlScript::parse(&data).unwrap())
        })
        .collect()
}

/// Every picture and sound the scripts that run ask for is found, patch
/// packs first, but `SE/111`, which the game lacks too.
#[test]
fn every_file_of_the_scripts_is_there() {
    let Some(game) = open2() else { return };
    let scripts = scripts2(&game.root);
    assert_eq!(scripts.len(), 65);
    let (checked, missing, voices) = files_of_the_scripts(&game, scripts);
    println!("{checked} files, {} voices missing", voices.len());
    // A track without an intro plays alone.
    let lacking = [
        "SOUND/BGM/INTORO/SummerRadish2_Full_Cho.ogg",
        "SOUND/SE/111.ogg",
    ];
    assert_eq!(missing, lacking.map(String::from).into());
    assert!(checked > 8000, "{checked}");
    // Only the heroines are recorded, and 105 of their lines were not.
    assert_eq!(voices.len(), 3145);
    // A missing name is silent, without a word.
    let mut game = game;
    assert!(game.assets.sound(&effect_path("SE/111")).is_none());
    // The patch pack's pictures are those read.
    let patched = game.assets.picture("GRAPHIC/MODE/REPLAY.TEXB").unwrap();
    assert_eq!((patched.sprite.width, patched.sprite.height), (540, 2143));
}

/// Only the four heroines' sprites have mouths, whatever slot holds them
/// (さゆら, 2, stands in slot 3).
#[test]
fn mouths_are_the_heroines() {
    let Some(mut game) = open2() else { return };
    let scripts = scripts2(&game.root);
    let slots = slots_of_the_mouths(&mut game, scripts, |_, c| (1..=4).contains(&c));
    assert!(slots.contains(&("ST_SAY0as".to_string(), 3)), "{slots:?}");
    assert!(slots.len() > 30, "{slots:?}");
}

/// The prologue, a click after each message; pictures go to
/// `SUMMER_RADISH_SHOTS` if set.
#[test]
fn the_prologue_plays() {
    let Some(mut game) = open2() else { return };
    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    let mut faces = 0;
    for i in 1..=80 {
        let text = p.message();
        if i == 1 {
            assert!(p.mixer.is_playing(CHANNEL_MUSIC + p.game.music_channel));
        }
        p.shot(&format!("sr2-{i:03}"));
        faces += usize::from(!p.game.mouths.is_empty());
        assert!(!text.is_empty());
        p.click();
    }
    assert!(faces > 0);
    let history = p.game.history();
    assert!(history.len() >= 80);
    assert!(history.iter().any(|h| h.voice.is_some()));
    // Every speaker has a name, and the first plate is りでる's.
    assert!(history.iter().all(|h| h.speaker.as_deref() != Some("")));
    let named: BTreeSet<_> = history.iter().filter_map(|h| h.speaker.clone()).collect();
    println!("{named:?}");
    assert!(named.contains("りでる"), "{named:?}");
}

/// Random answers reach an ending and the menu.
#[test]
fn games_reach_the_menu() {
    let Some(mut game) = open2() else { return };
    no_original_saves(&mut game);
    for seed in 0..3 {
        let messages = skip_through(&mut game, seed, |_| {});
        println!("seed {seed}: {messages} messages");
        assert!(messages > 500);
        assert_eq!(game.vm.file(), "");
    }
}

/// `SCROLLCG` moves the panorama in a straight line, a click puts it at
/// the end, and skipping does not wait for it.
#[test]
fn the_panorama_scrolls() {
    let Some(mut game) = open2() else { return };
    game.stage.load_event("GRAPHIC/EV10.CGD".into(), (0, 0));
    game.show_stage();
    let wide = game.assets.picture("GRAPHIC/EV10.CGD").unwrap();
    assert_eq!((wide.sprite.width, wide.sprite.height), (1200, 600));
    let right = game.shown_canvas.clone();

    game.frame = 100;
    assert!(game.scroll((-400, 0), 2000));
    game.frame += u64::from(FPS);
    game.tick();
    assert_eq!(game.shown.at, (-200, 0));
    assert!(matches!(game.mode, Mode::Scroll { .. }));
    game.frame += u64::from(FPS);
    game.tick();
    assert_eq!(game.shown.at, (-400, 0));
    assert_eq!(game.stage.at, (-400, 0));
    assert_ne!(game.shown_canvas.rgba(), right.rgba());
    // The right part shows the picture's columns 400 to 1199.
    let mut whole = Canvas::new(1200, 600);
    whole.draw(&wide.sprite, 0, 0, 255);
    for x in [10, 400, 790] {
        assert_eq!(game.shown_canvas.pixel(x, 300), whole.pixel(x + 400, 300));
    }

    // Back, with a click halfway.
    assert!(game.scroll((0, 0), 2000));
    game.frame += 10;
    game.clicked = true;
    game.tick();
    assert_eq!(game.shown.at, (0, 0));
    // Skipping puts it there at once; a background never moves.
    game.skipping = true;
    assert!(!game.scroll((-400, 0), 2000));
    assert_eq!(game.shown.at, (-400, 0));
    game.skipping = false;
    game.stage.load_back("GRAPHIC/BG01.BGD".into(), (0, 0));
    game.show_stage();
    assert!(!game.scroll((-400, 0), 2000));
    assert_eq!(game.shown.at, (0, 0));
}

/// Auto goes on line after line, and skipping stops at text not read.
#[test]
fn auto_goes_on_and_skip_stops_at_new_text() {
    let Some(mut game) = open2() else { return };
    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    p.message();
    p.game.set_auto(true);
    for _ in 0..60 * 50 {
        p.step(&[]);
    }
    let read = p.game.history().len();
    assert!(read > 10, "{read}");
    p.game.set_auto(false);

    p.game.start(Start::NewGame).unwrap();
    // The uniforms first: skipping does not pass a screen.
    while p.game.mode != Mode::Screen {
        p.step(&[]);
    }
    take(&mut p.game, 0);
    p.step(&[InputEvent::KeyDown(Key::Control)]);
    for _ in 0..600 {
        p.step(&[]);
    }
    let line = p.game.message.as_ref().map(|(_, line)| line.clone());
    assert!(line.is_some_and(|l| !l.seen), "{:?}", p.game.mode);
    assert!((read - 1..=read + 1).contains(&p.game.history().len()));
}

/// `ADDVOICEANIMECHAR`: the toast of `S2_002` moves the mouths of the
/// characters added as well as the speaker's.
#[test]
fn more_mouths_move_for_one_message() {
    let Some(mut game) = open2() else { return };
    game.mixer = Some(Mixer::new(8));
    let line = Line {
        seen: false,
        text: "かんぱーい！".into(),
        name_plate: 3,
        style: 8,
        voice: Some("S2_000/194".into()),
        renamed_voice: None,
        also_speaking: vec![1, 3, 4],
    };
    game.show_message(line);
    assert_eq!(game.lip.as_ref().unwrap().characters, [8, 1, 3, 4]);
}

/// Wipes `0x100` to `0x6ff` go through `ALPMASK/<low byte>.ALP`, the high
/// byte giving the edge's sharpness; every mask the scripts name is there.
#[test]
fn masks_wipe_the_screen() {
    let Some(mut game) = open2() else { return };
    let mut kinds = BTreeSet::new();
    for (_, script) in scripts2(&game.root) {
        for node in script.walk() {
            if let Node::Function { name, args } = node
                && name == "WIPE"
                && let Some(kind) = args.first().and_then(|a| a.value(ValueKind::Int))
            {
                let kind: i32 = kind.parse().unwrap();
                if (0x100..0x700).contains(&kind) {
                    kinds.insert(kind);
                }
            }
        }
    }
    assert_eq!(kinds.len(), 26, "{kinds:x?}");
    for kind in &kinds {
        let path = format!("GRAPHIC/ALPMASK/{:04}.ALP", kind & 0xff);
        assert!(game.assets.mask(&path).is_some(), "{path}");
    }

    game.stage.load_back("GRAPHIC/bg01_0.BGD".into(), (0, 0));
    game.show_stage();
    let old = game.shown_canvas.clone();
    game.stage.load_back("GRAPHIC/bg02_0.BGD".into(), (0, 0));
    game.frame = 100;
    game.start_wipe(0x315);
    let wipe = game.wipe.clone().unwrap();
    assert!(matches!(wipe.kind, WipeKind::Mask(_, 2)));
    assert_eq!(wipe.ms, 1000);
    assert_eq!(game.mode, Mode::Wipe);
    let new = wipe.new.clone();
    assert_ne!(old.rgba(), new.rgba());
    // Halfway part of the screen has come in and part has not.
    let mut out = Canvas::new(800, 600);
    wipe.draw(&mut out, 100 + u64::from(FPS) / 2);
    let pixels = |c: &Canvas| c.rgba().to_vec();
    let (out, old, new) = (pixels(&out), pixels(&old), pixels(&new));
    let came = (out.chunks(4).zip(new.chunks(4)))
        .filter(|(a, b)| a == b)
        .count();
    let stayed = (out.chunks(4).zip(old.chunks(4)))
        .filter(|(a, b)| a == b)
        .count();
    assert!(came > 10_000 && stayed > 10_000, "{came} {stayed}");

    // A clock (0023) starts at 12 o'clock and turns anticlockwise.
    game.wipe = None;
    game.stage.load_back("GRAPHIC/bg01_0.BGD".into(), (0, 0));
    game.start_wipe(0x317);
    let clock = game.wipe.clone().unwrap();
    let mut out = Canvas::new(800, 600);
    clock.draw(&mut out, 100 + u64::from(FPS) / 3);
    shot(&out, "sr2-clock-wipe");
    let came = |out: &Canvas, x, y| out.pixel(x, y) == clock.new.pixel(x, y);
    assert!(came(&out, 350, 100) && !came(&out, 450, 100));
    assert!(came(&out, 250, 150) && !came(&out, 550, 150));

    // From 0x400 on: 3 000 ms, the high byte less 3.
    game.wipe = None;
    game.start_wipe(0x415);
    let wipe = game.wipe.clone().unwrap();
    assert!(matches!(wipe.kind, WipeKind::Mask(_, 0)));
    assert_eq!(wipe.ms, 3000);
    // Without its mask (there is no 0006) the screen just changes.
    game.wipe = None;
    game.mode = Mode::Running;
    game.start_wipe(0x106);
    assert!(game.wipe.is_none());
    assert_eq!(game.mode, Mode::Running);
}

/// Three choices stand where `Select_Run` puts them: plates 53 high, 8
/// apart, the first at 300 - 61 * 3 / 2 + 4 = 213.
#[test]
fn choices_stand_where_the_original_puts_them() {
    let Some(mut game) = open2() else { return };
    let items: Vec<Item> = ["彼女です！", "幼なじみです！", "友達です！"]
        .iter()
        .zip(0..)
        .map(|(text, number)| Item {
            text: text.to_string(),
            number,
            seen: false,
        })
        .collect();
    let font = &mut game.fonts.main;
    let at =
        |font: &mut vnr_core::Font, x, y| game.window.choice_at(font, &items, &game.look, (x, y));
    for (i, top) in [(0, 213), (1, 274), (2, 335)] {
        assert_eq!(at(font, 400, top - 1), None, "{top}");
        assert_eq!(at(font, 400, top), Some(i));
        assert_eq!(at(font, 400, top + 52), Some(i));
    }
    assert_eq!(at(font, 400, 213 + 53), None);
    // The plates reach as far out each side: Left 30, Right 35.
    let left = (200..400).find(|&x| at(font, x, 300).is_some()).unwrap();
    let right = (400..600)
        .rev()
        .find(|&x| at(font, x, 300).is_some())
        .unwrap();
    let middle = right + 1 - left - 30 - 35;
    assert_eq!(left, (800 - middle) / 2 - 30);
}

/// The warning, the logo and the title's one page: the extras wait for
/// `clear`; つづきから for a save.
#[test]
fn the_title_starts_a_game2() {
    let Some(mut game) = open2() else { return };
    no_original_saves(&mut game);
    game.start(Start::OriginalTitle).unwrap();
    let mut p = Player::new(game);
    let mut seen = BTreeSet::new();
    while p.game.mode != Mode::Title {
        p.step(&[]);
        if let Some(Base::Event(path)) = &p.game.shown.base {
            seen.insert(path.clone());
        }
        assert!(p.number < 60 * 60, "{:?}", p.game.mode);
    }
    println!("{seen:?} after {} frames", p.number);
    p.title();
    p.shot("sr2_title");
    assert_eq!(
        p.game.music.as_ref().unwrap().name,
        "SummerRadish2_Full_Cho"
    );
    println!("{:?}", p.places());

    let Some(mut game) = open2() else { return };
    no_original_saves(&mut game);
    game.started = true;
    (game.vm.globals.variables).insert("clear".into(), Value::Int(1));
    game.start(Start::OriginalTitle).unwrap();
    let mut p = Player::new(game);
    p.title();
    p.shot("sr2_title_clear");
    println!("{:?}", p.places());
}

/// The interface's first scene is `opening.mpg`.
#[test]
fn the_opening_movie_is_a_scene2() {
    let Some(mut game) = open2() else { return };
    game.start(Start::Scene(MOVIE_SCENE.into())).unwrap();
    let mut p = Player::new(game);
    for _ in 0..60 * 8 {
        p.step(&[]);
    }
    assert_eq!(p.game.mode, Mode::Movie);
    assert!(p.mixer.is_playing(CHANNEL_MOVIE));
    p.shot("sr2_movie");
}

/// A new game opens on the uniforms, the first in the middle; each is
/// shown whole with its own sound, and はい takes it.
#[test]
fn the_uniform_is_chosen2() {
    let Some(mut game) = open2() else { return };
    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    for _ in 0..60 * 10 {
        p.step(&[]);
        if p.game.mode == Mode::Screen {
            break;
        }
    }
    assert_eq!(p.game.mode, Mode::Screen);
    assert!(p.mixer.is_playing(CHANNEL_SOUND));
    p.faded();
    assert_eq!(p.lit(), Some(0));
    p.shot("sr2_uniform");
    let screen = p.game.screen.clone().unwrap();
    println!("{:?}", screen.answers());
    let order: Vec<_> = (0..3)
        .map(|_| {
            p.key(Key::Right);
            p.lit()
        })
        .collect();
    assert_eq!(order, [Some(2), Some(1), Some(0)]);
    p.key(Key::Enter);
    p.faded();
    p.shot("sr2_uniform_shown");
    p.key(Key::Enter);
    p.step(&[InputEvent::MouseMove { x: 300, y: 425 }]);
    assert_eq!(p.lit(), Some(0), "はい");
    p.shot("sr2_uniform_sure");
    p.step(&[InputEvent::MouseMove { x: 480, y: 425 }]);
    assert_eq!(p.lit(), Some(1), "いいえ");
    p.click_at(480, 425);
    p.faded();
    assert_eq!(p.lit(), Some(0), "back at the same uniform");

    p.key(Key::Left);
    p.key(Key::Enter);
    p.faded();
    p.key(Key::Enter);
    assert_eq!(p.lit(), Some(1), "the mouse is on いいえ");
    p.key(Key::Left);
    assert_eq!(p.lit(), Some(0));
    p.key(Key::Enter);
    p.faded();
    assert!(p.game.screen.is_none());
    assert_eq!(p.game.vm.local_int("制服番号"), 25);
    assert_eq!(p.game.vm.local_int("EV制服"), 25);
}

/// The four maps: the day, the time, every place by mouse and keys, the
/// faces of who is there and the lit place's name.
#[test]
fn the_maps_take_the_player_to_every_place2() {
    let Some(mut game) = open2() else { return };
    game.mode = Mode::Running;
    let mut p = Player::new(game);
    p.game.mixer = Some(p.mixer.clone());
    let who = [1, 2, 0, 3, 4, 5, 10, 0, 1, 2, 3];
    for (name, v) in SUMMER_RADISH2_PLACES.iter().zip(who) {
        p.game.vm.set_local(&format!("CHAR_{name}"), Value::Int(v));
    }
    p.game.vm.set_local("DATE", Value::Int(805));
    for map in 0..4 {
        p.game.pointer = (0, 0);
        p.game.open_screen(Some(map));
        p.step(&[]);
        assert!(p.mixer.is_playing(CHANNEL_SOUND));
        p.faded();
        let screen = p.game.screen.clone().unwrap();
        assert!(screen.is_map() && screen.lit().is_none());
        assert_eq!(screen.faces(), 9);
        p.shot(&format!("sr2_map{map}"));
        let answers = screen.answers();
        assert_eq!(
            answers.iter().map(|a| a.0).collect::<Vec<_>>(),
            (0..11).collect::<Vec<_>>()
        );
        // The first area also takes the shop's corner under the second's
        // light, which its own light does not cover; the back of the shop
        // reaches the last column, its light the one before.
        for (area, light) in screen.boxes().into_iter().skip(1) {
            assert!(
                light[0] <= area[0]
                    && light[1] <= area[1]
                    && light[2] >= area[2].min(stage::WIDTH as i32 - 2)
                    && light[3] >= area[3],
                "map {map}: {area:?} in {light:?}"
            );
        }
        let sides = [Key::Up, Key::Down, Key::Left, Key::Right];
        let mut reached = BTreeSet::new();
        let mut from: Vec<Screen> = vec![screen.clone()];
        while let Some(screen) = from.pop() {
            for side in sides {
                let mut next = screen.clone();
                next.key(side);
                if reached.insert(next.lit().unwrap()) {
                    from.push(next);
                }
            }
        }
        assert_eq!(reached.len(), 11, "map {map}: {reached:?}");
        for (i, &(place, (x, y))) in answers.iter().enumerate() {
            if i > 0 {
                p.game.pointer = (0, 0);
                p.game.open_screen(Some(map));
                p.faded();
            }
            p.step(&[InputEvent::MouseMove { x, y }]);
            assert!(p.lit().is_some());
            if map == 1 && i == 2 {
                p.shot("sr2_map1_lit");
            }
            p.click_at(x, y);
            assert_eq!(p.game.result, Some(place));
            p.game.result = None;
            p.faded();
        }
    }
}

fn open_extra2(name: &str, flags: &[&str]) -> Option<Player> {
    let mut game = open2()?;
    game.started = true;
    for flag in flags.iter().chain(&["clear"]) {
        (game.vm.globals.variables).insert(flag.to_string(), Value::Int(1));
    }
    game.start(Start::OriginalTitle).unwrap();
    let mut p = Player::new(game);
    p.title();
    p.game.pick_title(Pick::Name(name.into()));
    for _ in 0..35 {
        p.step(&[]);
    }
    assert_eq!(p.game.mode, Mode::Extras);
    p.faded();
    Some(p)
}

/// The CG mode: three pages of twelve, the seen pictures one after the
/// other; the entries that name a picture twice have one.
#[test]
fn the_cg_mode_shows_what_was_seen2() {
    let flags = ["CG0001", "CG0014", "CG0031", "CG0034"];
    let Some(mut p) = open_extra2("_CG", &flags) else {
        return;
    };
    p.shot("sr2_cg_mode");
    assert_eq!(p.extras().chips(), 15);
    let shots = extras::graphics(&p.game.files.cg, &p.game.vm);
    assert_eq!(shots.len(), 36);
    assert_eq!(shots[13].len(), 1);
    assert_eq!(shots[15].len(), 1);
    assert!(shots.iter().flatten().all(|s| !s.name.is_empty()));
    let seen: Vec<_> = (shots.iter().flatten())
        .filter(|s| s.seen)
        .map(|s| s.name.as_str())
        .collect();
    println!("{seen:?}");
    p.click_chip(0);
    assert!(p.extras().viewing());
    p.faded();
    p.shot("sr2_cg_view");
    p.click();
    assert!(!p.extras().viewing());
    p.faded();
    // The second page: 13 has one picture, 15 one.
    p.click_chip(13);
    p.shot("sr2_cg_mode_2");
    p.click_chip(1);
    assert!(p.extras().viewing());
    p.faded();
    p.click();
    assert!(!p.extras().viewing());
    p.faded();
    p.leave_extras(14);
}

/// The sound mode plays its fifteen tracks, each with a title.
#[test]
fn the_sound_mode_plays_every_track2() {
    let Some(mut p) = open_extra2("_SOUND", &[]) else {
        return;
    };
    let name = |p: &Player| p.game.music.as_ref().map(|t| t.name.clone());
    assert_eq!(name(&p), None, "it opens in silence");
    let tunes = extras::tunes(&p.game.files.sound, &p.game.vm);
    assert_eq!(tunes.len(), 15);
    p.click_chip(3);
    assert_eq!(name(&p).as_deref(), Some("M4"));
    p.click_chip(18);
    assert_eq!(name(&p).as_deref(), Some("M5"));
    p.click_chip(16);
    assert_eq!(name(&p), None);
    p.leave_extras(19);
    assert_eq!(name(&p).as_deref(), Some("SummerRadish2_Full_Cho"));
}

/// A scene picked in the replay mode comes back to it.
#[test]
fn the_replay_mode_comes_back_after_a_scene2() {
    let Some(mut p) = open_extra2("_REPLAY", &["rep000", "rep013"]) else {
        return;
    };
    p.shot("sr2_replay_mode");
    assert_eq!(p.extras().chips(), 15);
    // `START` ands the replay flags, unset ones as 0.
    let base = p.game.vm.globals.variables.get("baseOMAKE").cloned();
    assert_eq!(base, Some(Value::Int(0)));
    // The script's name for the replay mode's own `M10`.
    assert_eq!(p.game.music.as_ref().unwrap().name, "m10");
    p.click_chip(1);
    assert!(p.game.wipe.is_none(), "a locked one");
    // Entry 13, the second of the second page.
    p.click_chip(13);
    p.click_chip(1);
    p.message();
    assert!(p.game.extras.is_none());
    p.shot("sr2_replay_scene");
    let messages = skip_until(&mut p.game, 1, |g| g.mode == Mode::Extras);
    assert!(messages > 0);
    p.number = p.game.frame + 1;
    p.faded();
    let music = p.game.music.as_ref().unwrap().name.clone();
    assert!(music.eq_ignore_ascii_case("M10"), "{music}");
    assert_eq!(p.extras().lit(), Some(1));
    p.leave_extras(14);
}

/// The credits are eight pictures over `m15`, and end the game.
#[test]
fn the_staff_roll_plays2() {
    let Some(mut game) = open2() else { return };
    game.reset();
    game.vm.start("ending").unwrap();
    let mut pictures = Vec::new();
    let start = game.frame;
    while game.mode != Mode::Ended {
        game.frame += 1;
        if let Some(Base::Event(path)) = &game.stage.base
            && pictures.last() != Some(path)
        {
            assert!(!game.window_shown);
            assert_eq!(game.music.as_ref().unwrap().name, "m15");
            pictures.push(path.clone());
        }
        game.tick();
        game.run();
        assert!(game.frame - start < 60 * 60 * 5, "it does not end");
    }
    assert_eq!(game.event.take(), Some(SessionEvent::ToMenu));
    assert_eq!(
        pictures,
        (1..=8)
            .map(|n| format!("GRAPHIC/ENDING/{n}.CGD"))
            .collect::<Vec<_>>()
    );
    let seconds = (game.frame - start) / u64::from(FPS);
    println!("{seconds} s");
    assert!(seconds >= 70, "{seconds} s");
}

/// The interface's list has every scene, each with a picture, and plays
/// each to its end.
#[test]
fn every_scene_plays_to_its_end2() {
    let Some(mut game) = open2() else { return };
    let mut scenes = game.scenes();
    assert_eq!(scenes.remove(0).id, MOVIE_SCENE);
    assert_eq!(scenes.len(), 17);
    let mut pictures = BTreeSet::new();
    for (i, scene) in scenes.iter().enumerate() {
        assert!(!scene.group.is_empty() && !scene.title.is_empty());
        let picture = extras::scene_picture(&scene.id, &game.files.cg, &game.vm).unwrap();
        assert!(pictures.insert(picture), "{}", scene.id);
        let thumbnail = game.scene_thumbnail(i + 1).unwrap();
        assert_eq!(
            (thumbnail.width, thumbnail.height),
            (stage::WIDTH, stage::HEIGHT)
        );
    }
    for scene in scenes {
        for seed in 0..2 {
            game.start(Start::Scene(scene.id.clone())).unwrap();
            let messages = skip_until(&mut game, seed, |g| g.mode == Mode::Ended);
            assert!(messages > 0, "{}", scene.id);
            assert_eq!(game.event.take(), Some(SessionEvent::ToMenu));
        }
    }
}

/// The gallery has every picture of the CG mode, of the size of the
/// screen, and the music room every track with its title.
#[test]
fn the_gallery_and_the_music_are_complete2() {
    let Some(mut game) = open2() else { return };
    let gallery = game.gallery();
    assert_eq!(gallery.len(), 36);
    let shots = extras::graphics(&game.files.cg, &game.vm);
    let count = shots.iter().flatten().count();
    println!("{count} pictures");
    for (i, shots) in shots.iter().enumerate() {
        for v in 0..shots.len() {
            let p = game.gallery_picture(i, v).unwrap();
            assert!(
                p.width >= stage::WIDTH && p.height == stage::HEIGHT,
                "{i} {v}"
            );
        }
        let small = game.gallery_thumbnail(i).unwrap();
        assert_eq!((small.width, small.height), (150, 113));
    }
    let tracks = game.tracks();
    assert_eq!(tracks.len(), 15);
    assert_eq!(tracks[0].title, "Sunshine");
    assert_eq!(tracks[14].title, "Memories");
    for i in 0..15 {
        assert!(game.track(i).is_some(), "{i}");
    }
}

/// The original's saves are listed with the date of their title and the
/// comment `EasySaveLoad.sdll` kept, which is the one taken here from
/// their steps; each goes on from the list.
#[test]
fn original_saves_are_listed2() {
    let Some(mut game) = open2() else { return };
    let saves = game.original_saves();
    if saves.is_empty() {
        eprintln!("no saves of the original, skipping");
        return;
    }
    println!("{saves:#?}");
    for save in saves {
        let summary = &save.summary;
        assert_eq!(summary.saved_at.len(), "2026-12-30 21:58".len(), "{save:?}");
        assert!(summary.chapter.is_empty() && !summary.excerpt.is_empty());
        let steps = originals::read(&game.root, save.id).unwrap();
        let taken = game.vm.comment_in(&steps).map(|c| comment_text(&c));
        assert_eq!(taken.as_ref(), Some(&summary.excerpt), "{save:?}");
        game.load_original(save.id).unwrap();
        game.run();
        // A wipe may come first.
        for _ in 0..600 {
            if game.can_save() {
                break;
            }
            game.frame += 1;
            game.tick();
            game.run();
        }
        assert!(
            game.can_save(),
            "{save:?} {:?} {}",
            game.mode,
            game.script()
        );
        assert!(matches!(
            game.shown.base,
            Some(Base::Background(_) | Base::Event(_))
        ));
        assert_eq!(game.save().unwrap().excerpt, summary.excerpt);
    }
}

/// A save brings the game back, at messages and at choices; its title
/// has no progress and its comment is the text on screen, or the first
/// choice, at most 31 units long.
#[test]
fn saves_and_loads2() {
    let Some(mut game) = open2() else { return };
    let mut other = open2().unwrap();
    let (mut n, mut saved, mut at_choices) = (0, 0, 0);
    let mut check = |game: &mut Game| {
        let save = game.save().unwrap();
        assert!(save.chapter.is_empty());
        assert!((1..=31).contains(&save.excerpt.encode_utf16().count()));
        let shown = match &game.mode {
            Mode::Choice { items, .. } => items[0].text.clone(),
            _ => game.message.as_ref().unwrap().1.text.clone(),
        };
        assert!(
            shown.starts_with(&save.excerpt),
            "{shown} / {}",
            save.excerpt
        );
        let payload = serde_json::from_str(&save.payload.to_string()).unwrap();
        load(&mut other, &SaveData { payload, ..save });
        assert_eq!(state(&other), state(game));
        assert!(other.can_save());
    };
    game.player.skip_unread = true;
    game.start(Start::NewGame).unwrap();
    let mut seed = 5;
    for frame in 0..10_000_000u64 {
        game.frame = frame;
        game.skipping = true;
        match &game.mode {
            Mode::Choice { items, .. } => {
                let n = items.len();
                if at_choices < 3 {
                    at_choices += 1;
                    check(&mut game);
                }
                let i = pick(&mut seed, n);
                game.pick(i);
            }
            Mode::Screen => take(&mut game, pick(&mut seed, 60)),
            Mode::Message => {
                n += 1;
                if n % 151 == 0 && saved < 8 {
                    saved += 1;
                    check(&mut game);
                }
            }
            Mode::Ended => break,
            _ => {}
        }
        if saved == 8 && at_choices == 3 {
            break;
        }
        game.tick();
        game.run();
    }
    assert_eq!((saved, at_choices), (8, 3));
}

/// What was read and the hair switches are there the next time; the
/// first time they come from the original's `SAVE`, which is not
/// touched. The hero has no names to ask for.
#[test]
fn globals_and_options_are_kept2() {
    let Some(mut game) = open2() else { return };
    let dir = scratch("globals2");
    let original = vnr_core::resolve_ci(&game.root, "SAVE/GLOBAL.DAT");
    let before = original.as_ref().map(|p| std::fs::read(p).unwrap());
    game.set_saves_dir(Some(dir.clone()));
    if let Some(data) = &before {
        let data = overflow_mainsystem::xml_save::GlobalData::parse(data).unwrap();
        let read = |g: &Game| g.vm.globals.flags.values().map(|f| f.len()).sum::<usize>();
        let all: usize = data.tables.iter().map(|t| t.flags.len()).sum();
        assert!(all > 0);
        assert_eq!(read(&game), all, "every flag is of this version");
    }
    assert!(
        !game
            .vm
            .globals
            .variables
            .keys()
            .any(|k| k.starts_with("PlayerName"))
    );
    let fields = game.options(Language::English);
    assert_eq!(fields[0].id, "translation");
    assert!(game.set_option("ChangeName00", "山田").is_err());
    let hair: Vec<_> = (fields.iter())
        .filter(|f| f.id.ends_with("CgFlag"))
        .map(|f| f.label.clone())
        .collect();
    assert_eq!(
        hair,
        ["Body hair: りでる", "Body hair: さゆら", "Body hair: りん"]
    );
    let id = &fields
        .iter()
        .find(|f| f.label == "Body hair: りん")
        .unwrap()
        .id;
    let value = |g: &mut Game| {
        let fields = g.options(Language::English);
        fields.into_iter().find(|f| f.id == *id).unwrap().value
    };
    let turned = if value(&mut game) == "1" { "0" } else { "1" };
    game.set_option(id, turned).unwrap();
    let globals = game.vm.globals.clone();
    assert_eq!(
        globals.variables["HAIRりん"] == Value::Int(0),
        turned == "0"
    );
    game.vm.globals.set("S2_000", 1);
    let globals = game.vm.globals.clone();
    drop(game);

    let mut game = open2().unwrap();
    game.set_saves_dir(Some(dir.clone()));
    assert_eq!(game.vm.globals, globals);
    assert_eq!(value(&mut game), turned);
    drop(game);
    let after = original.as_ref().map(|p| std::fs::read(p).unwrap());
    assert!(after == before, "the original's file changed");
    let _ = std::fs::remove_dir_all(dir);
}

/// A mod made from the text export of the scripts that run, patch packs
/// first, is shown; saves go from one language to the other.
#[test]
fn plays_a_translation2() {
    use overflow_mainsystem::text::{analyze_xml, export_xml};
    let Some(mut game) = open2() else { return };
    let mods = scratch("mods2");
    let text = mods.join("en/text");
    std::fs::create_dir_all(&text).unwrap();
    std::fs::write(mods.join("en/mod.json"), r#"{ "name": "English" }"#).unwrap();
    let mut translated = 0;
    for (name, script) in scripts2(&game.root) {
        if analyze_xml(&script).is_empty() {
            continue;
        }
        let mut catalog = export_xml(&name, &script, "en");
        for m in &mut catalog.messages {
            m.string = format!("Some words of a line long enough to be wrapped, {translated}");
            translated += 1;
        }
        let file = name.rsplit('/').next().unwrap().replace(".xml", "");
        std::fs::write(text.join(format!("{file}.po")), catalog.write()).unwrap();
    }
    assert_eq!(translated, 10_574 + 92);

    let saves = scratch("mod-saves2");
    game.set_saves_dir(Some(saves.clone()));
    game.set_mods_dir(Some(mods.clone()));
    game.set_option("translation", "en").unwrap();
    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    let first = p.message();
    assert!(first.starts_with("Some words"), "{first}");
    for _ in 0..30 {
        p.click();
        assert!(p.message().starts_with("Some words"));
    }
    let history = p.game.history();
    let save = p.game.save().unwrap();
    assert!(save.excerpt.starts_with("Some words"));
    drop(p);

    let mut game = open2().unwrap();
    game.set_saves_dir(Some(saves.clone()));
    game.set_mods_dir(Some(mods.clone()));
    load(&mut game, &save);
    assert_eq!(game.history(), history);
    game.set_option("translation", "").unwrap();
    let japanese = game.history();
    assert_eq!(japanese.len(), history.len());
    assert!(!japanese[0].text.starts_with("Some words"));
    load(&mut game, &save);
    assert_eq!(game.history(), japanese);
    drop(game);
    let _ = std::fs::remove_dir_all(mods);
    let _ = std::fs::remove_dir_all(saves);
}

/// Every ending is reached, and together the routes open every scene and
/// every picture the scripts can reach. Each is a game of its own, so they
/// are played at once.
#[test]
fn routes_of_the_walkthrough2() {
    if open2().is_none() {
        return;
    }
    let routes = routes(include_str!("../../../tests/data/routes2.txt"));
    let mut endings = BTreeSet::new();
    let mut opened = BTreeSet::new();
    let mut unseen: Option<BTreeSet<String>> = None;
    let mut every = BTreeSet::new();
    std::thread::scope(|s| {
        let runs: Vec<_> = (routes.iter())
            .map(|route| {
                s.spawn(move || {
                    let mut game = open2().unwrap();
                    let end = play_route(&mut game, route);
                    let scenes: BTreeSet<_> = (game.scenes().into_iter())
                        .filter(|s| s.unlocked && s.id != MOVIE_SCENE)
                        .map(|s| s.id)
                        .collect();
                    let shots = extras::graphics(&game.files.cg, &game.vm);
                    let unseen: BTreeSet<String> = (shots.iter().flatten())
                        .filter(|s| !s.seen)
                        .map(|s| s.path.clone())
                        .collect();
                    let ids: BTreeSet<_> = (game.scenes().into_iter())
                        .filter(|s| s.id != MOVIE_SCENE)
                        .map(|s| s.id)
                        .collect();
                    (end, scenes, unseen, ids)
                })
            })
            .collect();
        for (route, run) in routes.iter().zip(runs) {
            let name = &route.name;
            let (end, scenes, left, ids) = run.join().unwrap();
            assert_eq!(end, Ok(route.ending), "{name}");
            assert_eq!(scenes, route.scenes.iter().cloned().collect(), "{name}");
            endings.extend(route.ending);
            opened.extend(scenes);
            every = ids;
            unseen = Some(match unseen.take() {
                None => left,
                Some(u) => u.intersection(&left).cloned().collect(),
            });
        }
    });
    assert_eq!(endings, (-1..5).collect());
    // `S2_END2::Ｃ５`, the only one to set `rep010`, needs `FLAG003` under 8
    // at the end, but it grows by one each of the 14 nights and the choices
    // take at most 4 off.
    let missed: Vec<_> = every.difference(&opened).collect();
    assert_eq!(missed, ["rep010"]);
    // No script sets `CG0025`, `CG0045` or `CG0075`; `CG0077` wants
    // `FLAG464`, which nothing sets either; `CG0079` (理香's ending with
    // `FLAG003` at 12 or less) cannot be, as her route goes through
    // `S2_RIKA::0806_n_floor`, which wants `FLAG003` at 4 or more on the
    // sixth night.
    let unseen: Vec<_> = unseen.unwrap().into_iter().collect();
    let names: Vec<_> = (unseen.iter())
        .map(|p| p.trim_start_matches("GRAPHIC/").trim_end_matches(".CGD"))
        .collect();
    assert_eq!(
        names,
        [
            "ev11b", "ev21cx", "ev21cx_h", "ev21cy", "ev21cy_h", "ev21cz", "ev21cz_h", "ev34d",
            "ev35b", "ev36b"
        ]
    );
}
