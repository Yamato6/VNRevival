//! ＬＯＳＴ－Ｍ (`LOST_M_GAME_DIR`).

use overflow_mainsystem::PackGroup;

use super::*;

fn open_lost_m() -> Option<Game> {
    let dir = std::env::var_os("LOST_M_GAME_DIR");
    if dir.is_none() {
        eprintln!("LOST_M_GAME_DIR not set, skipping");
    }
    Some(Game::new(&PathBuf::from(dir?), String::new()).unwrap())
}

/// The scripts that run: a patch pack's copy before the main pack's.
fn scripts_lost_m(root: &Path) -> Vec<(String, XmlScript)> {
    let mut group = PackGroup::open(pack_dir(root).unwrap(), "SCRIPT").unwrap();
    let names: Vec<String> = group.names().into_iter().map(str::to_owned).collect();
    (names.into_iter())
        .map(|name| {
            let data = group.read(&name).unwrap().unwrap();
            (name, XmlScript::parse(&data).unwrap())
        })
        .collect()
}

/// Every picture and sound the scripts ask for is found, patch packs
/// first, but the effects the game lacks too; a missing one is silent.
#[test]
fn every_file_of_the_scripts_is_there() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    let scripts = scripts_lost_m(&game.root);
    assert_eq!(scripts.len(), 103);
    let (checked, missing, voices) = files_of_the_scripts(&game, scripts);
    println!(
        "{checked} files, {} voices missing: {missing:?}",
        voices.len()
    );
    assert!(checked > 4000, "{checked}");
    // 13 tracks play without an intro.
    let (intros, effects): (BTreeSet<_>, BTreeSet<_>) =
        (missing.iter()).partition(|m| m.starts_with("SOUND/BGM/INTORO/"));
    assert_eq!(intros.len(), 13, "{intros:?}");
    let lacking = [
        "200",
        "LOGO_ALL",
        "LOGO_AYAKO",
        "LOGO_MADOKA",
        "LOGO_MEI",
        "LOGO_MISAKO",
    ];
    let lacking: BTreeSet<_> = lacking.map(|e| format!("SOUND/SE/{e}.ogg")).into();
    assert_eq!(effects, lacking.iter().collect());
    // Those of unvoiced speakers, mostly.
    assert_eq!(voices.len(), 564);
    for effect in ["SE/200", "SE/LOGO_ALL"] {
        assert!(
            game.assets.sound(&effect_path(effect)).is_none(),
            "{effect}"
        );
    }
    // The patch pack's pictures are those read.
    let added = game.assets.picture("GRAPHIC/c25a.CGD").unwrap();
    assert_eq!((added.sprite.width, added.sprite.height), (800, 600));
    let fixed = game.assets.picture("GRAPHIC/ST_SMS08a2.CHR").unwrap();
    assert_eq!(fixed.mouths.len(), 1);
}

/// The heroines' mouths (colour sets 3 to 6) belong to the slot they are
/// loaded in; the two extras in slots 12 and 13 have the mouth of colour
/// set 8, which every minor speaker shares.
#[test]
fn mouths_belong_to_the_slot() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    let scripts = scripts_lost_m(&game.root);
    let slots = slots_of_the_mouths(&mut game, scripts, |slot, character| {
        slot == character && (3..=6).contains(&character) || character == 8 && slot >= 12
    });
    assert!(slots.contains(&("ST_CMA01a".to_string(), 12)), "{slots:?}");
    assert!(slots.len() > 30, "{slots:?}");
}

/// The prologue, a click after each message; pictures go to
/// `SUMMER_RADISH_SHOTS` if set.
#[test]
fn the_prologue_plays() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    no_original_saves(&mut game);
    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    assert_eq!(p.step(&[]), SessionEvent::AskOptions);
    assert_eq!(p.game.mode, Mode::Names);
    p.game.dismissed();
    let mut faces = 0;
    for i in 1..=80 {
        let text = p.message();
        if i == 1 {
            assert!(p.mixer.is_playing(CHANNEL_MUSIC + p.game.music_channel));
        }
        p.shot(&format!("lm-{i:03}"));
        faces += usize::from(!p.game.mouths.is_empty());
        assert!(!text.is_empty());
        p.click();
    }
    assert!(faces > 0);
    let history = p.game.history();
    assert!(history.len() >= 80);
    assert!(history.iter().any(|h| h.voice.is_some()));
    let named: BTreeSet<_> = history.iter().filter_map(|h| h.speaker.clone()).collect();
    println!("{named:?}");
    assert!(named.contains("周平"), "{named:?}");
    assert!(named.iter().all(|n| !n.is_empty()), "{named:?}");
}

/// `QUAKEX 8, 4, 2` (`10MEIKO`): the scene moves through −8, 0, +8, 0
/// four times, one offset a frame, the window in place; a click ends it.
#[test]
fn the_scene_quakes() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    game.stage.load_back("GRAPHIC/BG01_0.BGD".into(), (0, 0));
    game.show_stage();
    let mut still = Canvas::new(stage::WIDTH, stage::HEIGHT);
    game.draw(&mut still);
    let quake = |vertical| Request::Quake {
        vertical,
        pixels: 8,
        times: 4,
        step_ms: 2,
    };
    game.mode = Mode::Running;
    game.frame = 10;
    game.serve(quake(false));
    let mut offsets = Vec::new();
    while matches!(game.mode, Mode::Quake { .. }) {
        offsets.push(game.quake_offset());
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        game.draw(&mut canvas);
        let (x, _) = game.quake_offset();
        if x == 8 {
            assert_eq!(canvas.pixel(0, 300), Color::BLACK);
            assert_eq!(canvas.pixel(100, 300), still.pixel(92, 300));
            shot(&canvas, "quake");
        }
        game.frame += 1;
        game.tick();
    }
    let pattern = [(-8, 0), (0, 0), (8, 0), (0, 0)];
    assert_eq!(offsets, pattern.repeat(4));

    game.mode = Mode::Running;
    game.serve(quake(true));
    assert_eq!(game.quake_offset(), (0, -8));
    game.clicked = true;
    game.tick();
    assert_eq!(game.quake_offset(), (0, 0));
    assert!(!matches!(game.mode, Mode::Quake { .. }));

    // Skipping does not shake.
    game.mode = Mode::Running;
    game.skipping = true;
    game.serve(quake(false));
    assert!(!matches!(game.mode, Mode::Quake { .. }));
}
