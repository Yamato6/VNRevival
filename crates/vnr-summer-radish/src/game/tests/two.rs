//! サマーラディッシュ２ (`SUMMER_RADISH2_GAME_DIR`).

use overflow_mainsystem::PackGroup;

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
