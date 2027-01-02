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

/// `QUAKEX 8, 4, 2` (`10MEIKO`): the frame moves through −8, 0, +8, 0
/// four times, one offset a frame, the window with the scene; a click
/// ends it.
#[test]
fn the_scene_quakes() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    game.stage.load_back("GRAPHIC/BG01_0.BGD".into(), (0, 0));
    game.show_stage();
    game.show_message(Line {
        seen: false,
        text: "……あ。".into(),
        name_plate: 9,
        style: 6,
        voice: None,
        renamed_voice: None,
        also_speaking: Vec::new(),
    });
    game.message.as_mut().unwrap().0.state = State::End;
    game.mark = None;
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
            // The window and its name plate move too.
            assert_ne!(still.pixel(100, 500), still.pixel(92, 500));
            assert_eq!(canvas.pixel(100, 500), still.pixel(92, 500));
            assert_eq!(canvas.pixel(60, 400), still.pixel(52, 400));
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

/// Every `WIPE` kind of the scripts is one `Graphic_StartWipe` knows:
/// 2 (the most used after 1) a cross-fade of 1 000 ms, `0x8000` one of
/// 4 000 ms, and the mask wipes `0x101` to `0x11c` find their mask.
#[test]
fn every_wipe_of_the_scripts_is_known() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    let mut kinds = BTreeSet::new();
    for (_, script) in scripts_lost_m(&game.root) {
        for node in script.walk() {
            if let Node::Function { name, args } = node
                && name == "WIPE"
                && let Some(kind) = args.first().and_then(|a| a.value(ValueKind::Int))
            {
                kinds.insert(kind.parse::<i32>().unwrap());
            }
        }
    }
    let (masks, plain): (Vec<i32>, Vec<i32>) =
        kinds.iter().partition(|k| (0x100..0x700).contains(*k));
    assert_eq!(plain, [0, 1, 2, 3, 5, 0x8000]);
    assert_eq!(masks.len(), 27, "{masks:x?}");
    for kind in &masks {
        let path = format!("GRAPHIC/ALPMASK/{:04}.ALP", kind & 0xff);
        assert!(game.assets.mask(&path).is_some(), "{path}");
    }

    game.stage.load_back("GRAPHIC/BG01_0.BGD".into(), (0, 0));
    game.show_stage();
    for (kind, ms) in [(2, 1000), (0x8000, 4000)] {
        game.wipe = None;
        game.start_wipe(kind);
        let wipe = game.wipe.clone().unwrap();
        assert!(matches!(wipe.kind, WipeKind::Cross), "{kind:x}");
        assert_eq!(wipe.ms, ms, "{kind:x}");
    }
    game.wipe = None;
    game.start_wipe(0x11c);
    let mask = game.wipe.as_ref().unwrap();
    assert!(matches!(mask.kind, WipeKind::Mask(_, 0)));
}

/// The original's fonts, or `None` (and a note) where ＭＳ Ｐゴシック and
/// ＭＳ Ｐ明朝 are not installed.
fn with_original_fonts(game: &mut Game) -> Option<()> {
    let ms = |family| {
        FontChoice::Original.find(family).is_some_and(|(p, _)| {
            p.to_string_lossy()
                .to_lowercase()
                .starts_with("c:\\windows")
        })
    };
    if !(ms(FontFamily::Gothic) && ms(FontFamily::Mincho)) {
        eprintln!("no MS fonts, skipping");
        return None;
    }
    game.apply(&PlayerSettings {
        game_font: FontChoice::Original,
        ..PlayerSettings::default()
    });
    Some(())
}

/// Two choices stand where a screenshot of the original has them
/// (`Select_Run` with ＬＯＳＴ－Ｍ's `MESSAGE.INI`): plates 42 high, 8
/// apart, the first at 300 - 50 * 2 / 2 + 4 = 254, from 142 to 656 for
/// these two there (within a few pixels here).
#[test]
fn choices_stand_where_the_original_puts_them_lost_m() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    if with_original_fonts(&mut game).is_none() {
        return;
    }
    let items: Vec<Item> = [
        "わざわざ、返してやることもないか……",
        "どうせヒマだし、手渡してやるか",
    ]
    .iter()
    .zip(0..)
    .map(|(text, number)| Item {
        text: text.to_string(),
        number,
        seen: true,
    })
    .collect();
    let font = &mut game.fonts.main;
    let at =
        |font: &mut vnr_core::Font, x, y| game.window.choice_at(font, &items, &game.look, (x, y));
    for (i, top) in [(0, 254), (1, 304)] {
        assert_eq!(at(font, 400, top - 1), None, "{top}");
        assert_eq!(at(font, 400, top), Some(i));
        assert_eq!(at(font, 400, top + 41), Some(i));
    }
    assert_eq!(at(font, 400, 304 + 42), None);
    let left = (0..400).find(|&x| at(font, x, 270).is_some()).unwrap();
    let right = (400..800)
        .rev()
        .find(|&x| at(font, x, 270).is_some())
        .unwrap();
    println!("plates from {left} to {right}");

    game.stage.load_back("GRAPHIC/BG01_0.BGD".into(), (0, 0));
    game.show_stage();
    game.mode = Mode::Choice { items, hover: None };
    let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
    game.draw(&mut canvas);
    shot(&canvas, "lm-choice");
    // Text widths are VNRevival's own (D39): here 7 px narrower, centred.
    assert!(
        left.abs_diff(142) <= 5 && right.abs_diff(656) <= 5,
        "{left} {right}"
    );
    assert_eq!(left, (800 - (right + 1 - left - 40)) / 2 - 20);
}

/// 美沙子's line is in bold ＭＳ Ｐ明朝 and inks what a screenshot of the
/// original does: 83 to 571 across, 437 to 461 down.
#[test]
fn the_text_lies_where_the_original_writes_it() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    if with_original_fonts(&mut game).is_none() {
        return;
    }
    let line = Line {
        seen: false,
        text: "め～い。食べ物で遊んじゃ、ダメでしょう？".into(),
        name_plate: 9,
        style: 6,
        voice: None,
        renamed_voice: None,
        also_speaking: Vec::new(),
    };
    assert_eq!(
        game.text_look(&line).1,
        Face {
            mincho: true,
            bold: true
        }
    );
    game.show_message(line);
    (game.message.as_mut().unwrap().0).update(Input::default(), None, 16);
    let draw = |game: &mut Game, shown: bool| {
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        game.message.as_mut().unwrap().0.state = if shown { State::End } else { State::Done };
        game.mark = None;
        game.draw(&mut canvas);
        canvas
    };
    let (with, without) = (draw(&mut game, true), draw(&mut game, false));
    shot(&with, "lm-misako");
    let inked: Vec<(u32, u32)> = (0..stage::HEIGHT)
        .flat_map(|y| (0..stage::WIDTH).map(move |x| (x, y)))
        .filter(|&(x, y)| with.pixel(x, y) != without.pixel(x, y))
        .collect();
    let xs = || inked.iter().map(|p| p.0);
    let ys = || inked.iter().map(|p| p.1);
    let bounds = (
        xs().min().unwrap(),
        xs().max().unwrap(),
        ys().min().unwrap(),
        ys().max().unwrap(),
    );
    println!("{bounds:?}");
    let (x0, x1, y0, y1) = bounds;
    assert!(x0.abs_diff(83) <= 2 && x1.abs_diff(571) <= 4, "{bounds:?}");
    assert!(y0.abs_diff(437) <= 2 && y1.abs_diff(461) <= 2, "{bounds:?}");
}

/// The warning, the logo and the title's one page of buttons where
/// `EASYTITLE.INI` puts them (`ABSOLUTE`): five wait for `clear` (LOAD
/// for a save), the others keep their places; START goes to the name
/// entry.
#[test]
fn the_title_starts_a_game_lost_m() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    no_original_saves(&mut game);
    game.start(Start::OriginalTitle).unwrap();
    let mut p = Player::new(game);
    let mut seen = Vec::new();
    while p.game.mode != Mode::Title {
        p.step(&[]);
        if let Some(Base::Event(path)) = &p.game.shown.base
            && seen.last() != Some(path)
        {
            seen.push(path.clone());
        }
        assert!(p.number < 60 * 60, "{:?}", p.game.mode);
    }
    assert_eq!(
        seen,
        ["GRAPHIC/TITLE/WARNING.CGD", "GRAPHIC/TITLE/OverFlow.CGD"]
    );
    p.title();
    p.shot("lm_title");
    let music = p.game.music.as_ref().unwrap().name.clone();
    assert_eq!(music, "SleepInMyLove_Full_Orch");
    let places = p.places();
    assert_eq!(
        places,
        [
            (Pick::Name("START".into()), 0, 37),
            (Pick::Config, 0, 163),
            (Pick::Exit, 0, 479),
        ]
    );
    p.game.pick_title(Pick::Name("START".into()));
    for _ in 0..60 * 5 {
        if p.step(&[]) == SessionEvent::AskOptions {
            break;
        }
    }
    assert_eq!(p.game.mode, Mode::Names);

    let Some(mut game) = open_lost_m() else {
        return;
    };
    no_original_saves(&mut game);
    game.started = true;
    (game.vm.globals.variables).insert("clear".into(), Value::Int(1));
    game.start(Start::OriginalTitle).unwrap();
    let mut p = Player::new(game);
    p.title();
    p.shot("lm_title_clear");
    let names: Vec<_> = p
        .places()
        .into_iter()
        .map(|(pick, _, y)| (pick, y))
        .collect();
    let name = |n: &str| Pick::Name(n.into());
    assert_eq!(
        names,
        [
            (name("START"), 37),
            (Pick::Config, 163),
            (name("_CG"), 226),
            (name("_REPLAY"), 289),
            (name("_SOUND"), 352),
            (name("_SPMOVIE"), 415),
            (Pick::Exit, 479),
        ]
    );
}

/// The interface's first scene is `opening.mpg`, its last `spmovie.mpg`,
/// which the title's extras play too.
#[test]
fn the_movies_are_scenes_lost_m() {
    for id in [MOVIE_SCENE, EXTRA_MOVIE_SCENE] {
        let Some(mut game) = open_lost_m() else {
            return;
        };
        game.start(Start::Scene(id.into())).unwrap();
        let mut p = Player::new(game);
        for _ in 0..60 * 4 {
            p.step(&[]);
        }
        assert_eq!(p.game.mode, Mode::Movie, "{id}");
        assert!(p.mixer.is_playing(CHANNEL_MOVIE), "{id}");
        p.shot(&format!("lm_movie_{id}"));
    }
    let Some(mut p) = open_extra_lost_m("_SPMOVIE", &[]) else {
        return;
    };
    assert_eq!(p.game.mode, Mode::Movie);
    assert!(p.game.music.is_none());
    while p.game.mode == Mode::Movie {
        p.click();
    }
    p.title();
}

/// The title with `clear` and `flags` set, after picking `name`.
fn open_extra_lost_m(name: &str, flags: &[&str]) -> Option<Player> {
    let mut game = open_lost_m()?;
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
    if p.game.mode == Mode::Extras {
        p.faded();
    }
    Some(p)
}

/// The CG mode: five pages of twelve, 53 entries and 125 pictures; the
/// seen ones one after the other.
#[test]
fn the_cg_mode_shows_what_was_seen_lost_m() {
    let flags = ["CG0001", "CG0002", "CG0018"];
    let Some(mut p) = open_extra_lost_m("_CG", &flags) else {
        return;
    };
    assert_eq!(p.game.mode, Mode::Extras);
    p.shot("lm_cg_mode");
    assert_eq!(p.extras().chips(), 15);
    let shots = extras::graphics(&p.game.files.cg, &p.game.vm);
    assert_eq!(shots.len(), 53);
    assert_eq!(shots.iter().flatten().count(), 125);
    assert!(shots.iter().flatten().all(|s| !s.name.is_empty()));
    let seen: Vec<_> = (shots.iter().flatten())
        .filter(|s| s.seen)
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(seen, ["c02", "c02b", "c15"], "{seen:?}");
    // Entry 1 has two pictures.
    p.click_chip(1);
    assert!(p.extras().viewing());
    p.faded();
    p.shot("lm_cg_view");
    p.click();
    assert!(p.extras().viewing());
    p.faded();
    p.click();
    assert!(!p.extras().viewing());
    p.faded();
    p.click_chip(13);
    p.shot("lm_cg_mode_2");
    p.leave_extras(14);
}

/// The sound mode plays its eighteen tracks, each with a title, and the
/// title's music comes back.
#[test]
fn the_sound_mode_plays_every_track_lost_m() {
    let Some(mut p) = open_extra_lost_m("_SOUND", &[]) else {
        return;
    };
    assert_eq!(p.game.mode, Mode::Extras);
    p.shot("lm_sound_mode");
    let name = |p: &Player| p.game.music.as_ref().map(|t| t.name.clone());
    assert_eq!(name(&p), None, "it opens in silence");
    let tunes = extras::tunes(&p.game.files.sound, &p.game.vm);
    assert_eq!(tunes.len(), 18);
    for tune in &tunes {
        let title = extras::tune_title(Edition::LostM, &tune.name);
        assert_ne!(title, tune.name);
        assert!(
            p.game.assets.music(&tune.name, tune.looping).is_some(),
            "{}",
            tune.name
        );
    }
    p.click_chip(3);
    assert_eq!(name(&p).as_deref(), Some("LM04"));
    p.shot("lm_sound_playing");
    p.click_chip(17);
    assert_eq!(name(&p).as_deref(), Some("SleepInMyLove_Full"));
    let exit = usize::try_from(p.game.files.sound.int("TOTAL", "EXITNO", -1)).unwrap();
    p.leave_extras(exit);
    assert_eq!(name(&p).as_deref(), Some("SleepInMyLove_Full_Orch"));
}

/// A scene picked in the replay mode comes back to it, with `LM01`.
#[test]
fn the_replay_mode_comes_back_after_a_scene_lost_m() {
    let Some(mut p) = open_extra_lost_m("_REPLAY", &["rep000", "rep013"]) else {
        return;
    };
    assert_eq!(p.game.mode, Mode::Extras);
    p.shot("lm_replay_mode");
    assert_eq!(p.extras().chips(), 15);
    assert_eq!(p.game.music.as_ref().unwrap().name, "LM01");
    p.click_chip(1);
    assert!(p.game.wipe.is_none(), "a locked one");
    // Entry 13, the second of the second page.
    p.click_chip(13);
    p.click_chip(1);
    p.message();
    assert!(p.game.extras.is_none());
    p.shot("lm_replay_scene");
    let messages = skip_until(&mut p.game, 1, |g| g.mode == Mode::Extras);
    assert!(messages > 0);
    p.number = p.game.frame + 1;
    p.faded();
    assert_eq!(p.game.music.as_ref().unwrap().name, "LM01");
    assert_eq!(p.extras().lit(), Some(1));
    p.leave_extras(14);
}

/// The credits are nine pictures, and end the game.
#[test]
fn the_staff_roll_plays_lost_m() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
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
            pictures.push(path.clone());
        }
        game.tick();
        game.run();
        assert!(game.frame - start < 60 * 60 * 5, "it does not end");
    }
    assert_eq!(game.event.take(), Some(SessionEvent::ToMenu));
    let expected: Vec<_> = (1..=9).map(|n| format!("GRAPHIC/ENDING/{n}.CGD")).collect();
    assert_eq!(pictures, expected);
    let seconds = (game.frame - start) / u64::from(FPS);
    println!("{seconds} s");
    assert!(seconds >= 80, "{seconds} s");
}

/// The interface's list has the opening, every scene of the replay mode,
/// each with a picture of its own, and the extras' movie; each scene plays
/// to its end.
#[test]
fn every_scene_plays_to_its_end_lost_m() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    let mut scenes = game.scenes();
    assert_eq!(scenes.remove(0).id, MOVIE_SCENE);
    let extra = scenes.pop().unwrap();
    assert_eq!(extra.id, EXTRA_MOVIE_SCENE);
    assert!(game.scene_thumbnail(scenes.len() + 1).is_some());
    assert!(game.scene_thumbnail(scenes.len() + 2).is_none());
    assert_eq!(scenes.len(), 24);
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

/// The gallery has every entry of the CG mode, of the size of the screen,
/// and the music room every track with its title.
#[test]
fn the_gallery_and_the_music_are_complete_lost_m() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    let gallery = game.gallery();
    assert_eq!(gallery.len(), 53);
    let shots = extras::graphics(&game.files.cg, &game.vm);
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
    assert_eq!(tracks.len(), 18);
    assert_eq!(tracks[0].title, "pessimistic rage");
    assert_eq!(tracks[17].title, "Sleep in my Love");
    for i in 0..18 {
        assert!(game.track(i).is_some(), "{i}");
    }
}

/// The original's saves are listed with the date of their title and the
/// comment `EasySaveLoad.sdll` kept (`SAVE\LOAST-M.INI`, the game's own
/// spelling), which is the one taken here from their steps; each goes on
/// from the list with the names it was saved with.
#[test]
fn original_saves_are_listed_lost_m() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    assert_eq!(game.shipped.profile.as_deref(), Some("SAVE/LOAST-M.INI"));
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

/// A save brings the game back, at messages and at choices, with the
/// names typed; its title has no progress and its comment is the text on
/// screen, or the first choice, at most 31 units long.
#[test]
fn saves_and_loads_lost_m() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    let mut other = open_lost_m().unwrap();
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
        assert_eq!(other.name(1), game.name(1));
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
            Mode::Names => {
                game.event = None;
                game.dismissed();
            }
            Mode::Message => {
                n += 1;
                if n == 100 {
                    game.set_option("ChangeName01", "太郎").unwrap();
                }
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
    assert_eq!(other.name(1), "太郎");
}

/// What was read, the hero's names and the hair switches are there the
/// next time; the first time they come from the original's `SAVE`, which
/// is not touched.
#[test]
fn globals_and_options_are_kept_lost_m() {
    let Some(mut game) = open_lost_m() else {
        return;
    };
    let dir = scratch("globals-lost-m");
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
    let names: Vec<_> = (0..4)
        .map(
            |i| match &game.vm.globals.variables[&format!("PlayerName{i:02}")] {
                Value::Str(name) => name.clone(),
                v => panic!("{v:?}"),
            },
        )
        .collect();
    assert_eq!(names, ["遠野", "周平", "とおの", "しゅうへい"]);
    let fields = game.options(Language::English);
    assert_eq!(fields[4].id, "translation");
    game.set_option("ChangeName00", "山田").unwrap();
    let hair: Vec<_> = (fields.iter())
        .filter(|f| f.id.ends_with("CgFlag"))
        .map(|f| f.label.clone())
        .collect();
    assert_eq!(
        hair,
        ["Body hair: 円", "Body hair: 操子", "Body hair: 美沙子"]
    );
    let id = &fields
        .iter()
        .find(|f| f.label == "Body hair: 円")
        .unwrap()
        .id;
    let value = |g: &mut Game| {
        let fields = g.options(Language::English);
        fields.into_iter().find(|f| f.id == *id).unwrap().value
    };
    let turned = if value(&mut game) == "1" { "0" } else { "1" };
    game.set_option(id, turned).unwrap();
    assert!(game.set_option(id, "2").is_err());
    let globals = game.vm.globals.clone();
    assert_eq!(globals.variables["HAIR円"] == Value::Int(0), turned == "0");
    game.vm.globals.set("REP000", 1);
    let globals = game.vm.globals.clone();
    drop(game);

    let mut game = open_lost_m().unwrap();
    game.set_saves_dir(Some(dir.clone()));
    assert_eq!(game.vm.globals, globals);
    assert_eq!(value(&mut game), turned);
    assert_eq!(game.options(Language::English)[0].value, "山田");
    drop(game);
    let after = original.as_ref().map(|p| std::fs::read(p).unwrap());
    assert!(after == before, "the original's file changed");
    let _ = std::fs::remove_dir_all(dir);
}

/// A mod made from the text export of the scripts that run, patch packs
/// first, is shown with its names; saves go from one language to the
/// other.
#[test]
fn plays_a_translation_lost_m() {
    use overflow_mainsystem::text::{analyze_xml, export_xml};
    let Some(mut game) = open_lost_m() else {
        return;
    };
    let mods = scratch("mods-lost-m");
    let text = mods.join("en/text");
    std::fs::create_dir_all(&text).unwrap();
    std::fs::write(
        mods.join("en/mod.json"),
        r#"{ "name": "English", "names": { "surname": "Tohno", "given": "Shuuhei" } }"#,
    )
    .unwrap();
    let mut translated = 0;
    let mut named = 0;
    for (name, script) in scripts_lost_m(&game.root) {
        if analyze_xml(&script).is_empty() {
            continue;
        }
        let mut catalog = export_xml(&name, &script, "en");
        for m in &mut catalog.messages {
            let names: String = (0..4)
                .map(|n| format!("*{n}"))
                .filter(|n| m.id.contains(n))
                .collect();
            named += usize::from(!names.is_empty());
            m.string =
                format!("Some words of a line long enough to be wrapped, {translated}{names}");
            translated += 1;
        }
        let file = name.rsplit('/').next().unwrap().replace(".xml", "");
        std::fs::write(text.join(format!("{file}.po")), catalog.write()).unwrap();
    }
    println!("{translated} entries, {named} with a name");
    assert!(translated > 10_000 && named > 0);

    let saves = scratch("mod-saves-lost-m");
    game.set_saves_dir(Some(saves.clone()));
    game.set_mods_dir(Some(mods.clone()));
    game.vm
        .globals
        .variables
        .retain(|name, _| !name.starts_with("ChangeName"));
    game.set_option("translation", "en").unwrap();
    assert_eq!(game.options(Language::English)[1].value, "Shuuhei");
    game.start(Start::NewGame).unwrap();
    // Past the name entry, to the first line that names the hero.
    let text = |g: &Game| (g.message.as_ref()).map(|(_, line)| line.text.clone());
    skip_until(&mut game, 5, |g| g.mode == Mode::Message);
    let first = text(&game).unwrap();
    assert!(first.starts_with("Some words"), "{first}");
    skip_until(&mut game, 5, |g| {
        let said = || {
            g.history()
                .pop()
                .is_some_and(|h| h.text.contains("Shuuhei"))
        };
        g.mode == Mode::Message && said()
    });
    let mut p = Player::new(game);
    for _ in 0..30 {
        p.click();
        let said = p.message();
        assert!(said.starts_with("Some words"), "{said}");
    }
    let history = p.game.history();
    assert!(
        history
            .iter()
            .any(|h| h.speaker.as_deref() == Some("Shuuhei"))
    );
    let save = p.game.save().unwrap();
    assert!(save.excerpt.starts_with("Some words"));
    drop(p);

    let mut game = open_lost_m().unwrap();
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
fn routes_of_the_scripts_lost_m() {
    if open_lost_m().is_none() {
        return;
    }
    let routes = routes(include_str!("../../../tests/data/routes_lost_m.txt"));
    let mut endings = BTreeSet::new();
    let mut opened = BTreeSet::new();
    let mut unseen: Option<BTreeSet<String>> = None;
    let mut every = BTreeSet::new();
    std::thread::scope(|s| {
        let runs: Vec<_> = (routes.iter())
            .map(|route| {
                s.spawn(move || {
                    let mut game = open_lost_m().unwrap();
                    let end = play_route(&mut game, route);
                    let extra = |id: &str| id == MOVIE_SCENE || id == EXTRA_MOVIE_SCENE;
                    let scenes: BTreeSet<_> = (game.scenes().into_iter())
                        .filter(|s| s.unlocked && !extra(&s.id))
                        .map(|s| s.id)
                        .collect();
                    let shots = extras::graphics(&game.files.cg, &game.vm);
                    let unseen: BTreeSet<String> = (shots.iter().flatten())
                        .filter(|s| !s.seen)
                        .map(|s| s.path.clone())
                        .collect();
                    let ids: BTreeSet<_> = (game.scenes().into_iter())
                        .filter(|s| !extra(&s.id))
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
            endings.insert((route.ending, route.last.clone()));
            opened.extend(scenes);
            every = ids;
            unseen = Some(match unseen.take() {
                None => left,
                Some(u) => u.intersection(&left).cloned().collect(),
            });
        }
    });
    // Eight endings: 美沙子's, 操子's and 芽衣子's with their bad ones (two
    // for 芽衣子), and 円's.
    assert_eq!(endings.len(), 8, "{endings:?}");
    assert_eq!(opened, every);
    let unseen: Vec<_> = unseen.unwrap().into_iter().collect();
    let names: Vec<_> = (unseen.iter())
        .map(|p| p.trim_start_matches("GRAPHIC/").trim_end_matches(".CGD"))
        .collect();
    // The eight pictures of `CGMODE.INI` that no script shows or flags.
    assert_eq!(
        names,
        [
            "c27a", "c32a", "c59c", "c59d", "c59f", "c60f", "c62", "c63b"
        ]
    );
}
