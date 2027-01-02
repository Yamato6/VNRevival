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
