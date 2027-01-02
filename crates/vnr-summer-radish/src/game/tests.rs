use std::collections::BTreeSet;

use overflow_mainsystem::Pack;
use overflow_mainsystem::xml_script::{Node, Operator, PLACES, ResourceView, ValueKind, XmlScript};
use vnr_core::app::SAMPLES_PER_FRAME;
use vnr_core::{FontChoice, FontFamily, find_ci};
use vnr_mainsystem::assets::pack_dir;

use super::*;
use crate::assets::{intro_path, music_path};
use crate::stage::Base;
use crate::vm::Picture;

fn game_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("SUMMER_RADISH_GAME_DIR");
    if dir.is_none() {
        eprintln!("SUMMER_RADISH_GAME_DIR not set, skipping");
    }
    dir.map(PathBuf::from)
}

fn open() -> Option<Game> {
    Some(Game::new(&game_dir()?, String::new()).unwrap())
}

/// As in an install where the original has never been played. Only its saves
/// and a mod's scripts are looked for in the folder after opening it.
fn no_original_saves(game: &mut Game) {
    game.root = PathBuf::from("no-such-folder");
}

/// Every script, by member name.
fn scripts(root: &Path) -> Vec<(String, XmlScript)> {
    let path = find_ci(&pack_dir(root).unwrap(), "SCRIPT.cmp").unwrap();
    let mut pack = Pack::open(&path).unwrap();
    (pack.entries().to_vec().into_iter())
        .map(|entry| {
            let data = pack.read(&entry).unwrap();
            (entry.name, XmlScript::parse(&data).unwrap())
        })
        .collect()
}

/// Runs a game frame by frame, with its sound.
struct Player {
    game: Game,
    canvas: Canvas,
    mixer: Mixer,
    audio: Vec<i16>,
    number: u64,
}

impl Player {
    fn new(game: Game) -> Self {
        Self {
            game,
            canvas: Canvas::new(stage::WIDTH, stage::HEIGHT),
            mixer: Mixer::new(8),
            audio: vec![0; SAMPLES_PER_FRAME],
            number: 0,
        }
    }

    fn step(&mut self, input: &[InputEvent]) -> SessionEvent {
        let mut frame = Frame {
            number: self.number,
            input,
            canvas: &mut self.canvas,
            mixer: &self.mixer,
        };
        self.number += 1;
        let event = self.game.update(&mut frame);
        self.mixer.mix(&mut self.audio);
        event
    }

    fn click_at(&mut self, x: i32, y: i32) -> SessionEvent {
        self.step(&[InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        }])
    }

    fn click(&mut self) {
        self.click_at(400, 300);
    }

    /// Lets a new game get to the uniform, with the names as they are.
    fn begin(&mut self) {
        assert_eq!(self.step(&[]), SessionEvent::AskOptions);
        assert_eq!(self.game.mode, Mode::Names);
        self.game.dismissed();
        assert_eq!(self.step(&[]), SessionEvent::Continue);
        assert_eq!(self.game.mode, Mode::Screen);
    }

    /// Lets the fade of a screen end.
    fn faded(&mut self) {
        for _ in 0..70 {
            self.step(&[]);
        }
        assert!(self.game.wipe.is_none());
    }

    fn key(&mut self, key: Key) -> SessionEvent {
        self.step(&[InputEvent::KeyDown(key)])
    }

    fn lit(&self) -> Option<usize> {
        self.game.screen.as_ref().unwrap().lit()
    }

    /// Takes uniform `n` by hand, through はい.
    fn dress(&mut self, n: i32) {
        self.faded();
        let screen = self.game.screen.as_ref().unwrap();
        let at = screen.answers().iter().find(|a| a.0 == n).unwrap().1;
        self.click_at(at.0, at.1);
        self.faded();
        self.click_at(at.0, at.1);
        self.click_at(300, 420);
        self.faded();
        assert!(self.game.screen.is_none());
    }

    /// Goes on until the title waits for the player.
    fn title(&mut self) {
        for _ in 0..60 * 60 {
            self.step(&[]);
            if self.game.mode == Mode::Title && self.game.wipe.is_none() {
                return;
            }
        }
        panic!("no title: {:?}", self.game.mode);
    }

    fn places(&self) -> Vec<(Pick, i32, i32)> {
        self.game.menu.as_ref().unwrap().title.places()
    }

    /// Goes on until a message is written whole.
    fn message(&mut self) -> String {
        for _ in 0..60 * 60 {
            self.step(&[]);
            if let (Mode::Message, Some((m, _))) = (&self.game.mode, &self.game.message)
                && m.state == State::End
            {
                return m.text.clone();
            }
            match self.game.mode {
                Mode::Choice { .. } => self.game.pick(0),
                Mode::Screen => take(&mut self.game, 0),
                _ => {}
            }
        }
        panic!("no message in {}", self.game.script());
    }

    fn shot(&self, name: &str) {
        shot(&self.canvas, name);
    }
}

/// Answers the screen with the result `i` of those the mouse can get.
fn take(game: &mut Game, i: usize) {
    let answers = game.screen.take().unwrap().answers();
    game.wipe = None;
    game.answer(Answer::Number(answers[i % answers.len()].0));
}

/// Writes a picture to `SUMMER_RADISH_SHOTS` if set.
fn shot(canvas: &Canvas, name: &str) {
    if let Some(dir) = std::env::var_os("SUMMER_RADISH_SHOTS") {
        let path = Path::new(&dir).join(format!("{name}.png"));
        canvas.save_png(&path).unwrap();
    }
}

/// A track is its intro, once, and the loop after it; one that does not
/// loop has none.
#[test]
fn music_has_its_intro() {
    let Some(mut game) = open() else { return };
    let name = "01メインテーマ";
    let started = std::time::Instant::now();
    let track = game.assets.music(name, true).unwrap();
    println!("{} frames in {:?}", track.frames(), started.elapsed());
    let intro = game.assets.sound(&intro_path(name)).unwrap();
    let only = game.assets.sound(&music_path(name)).unwrap();
    assert!(track.is_looping());
    assert_eq!(track.frames(), intro.frames() + only.frames());
    let ending = game.assets.music("エンディング", false).unwrap();
    assert!(!ending.is_looping());
}

/// The scene a mouth picture belongs to: 踊子's sprite and its patch.
#[test]
fn an_added_mouth_is_drawn_on_its_sprite() {
    let Some(mut game) = open() else { return };
    let picture = |name: &str| Picture {
        name: name.into(),
        suffix: 0,
    };
    game.stage.load_back("GRAPHIC/BG002_1.BGD".into(), (0, 0));
    let sprite = picture_path(Kind::Character, &picture("ST_YHK3a"));
    game.stage.load_char(4, sprite, -1);
    game.show_stage();
    assert!(game.mouths.is_empty());
    let added = picture_path(Kind::Added, &picture("ST_YHK3a"));
    game.stage.load_added(4, added);
    game.show_stage();
    assert_eq!(game.mouths.len(), 1);
    assert_eq!(game.mouths[0].character, 4);
    let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
    game.draw(&mut canvas);
    shot(&canvas, "added");
}

/// Every value a suffix argument can take.
fn suffixes(game: &Game, node: &Node) -> Vec<i32> {
    let (uniform, event) = game.vm.edition().uniform_bases();
    match node {
        Node::Value { kind, text } => match (kind, text.as_str()) {
            (ValueKind::Int, n) => vec![n.parse().unwrap()],
            (ValueKind::Local, "時間") => vec![4096, 4097, 4098],
            (ValueKind::Local, "制服番号") => (uniform..uniform + 3).collect(),
            (ValueKind::Local, "EV制服") => (event..event + 3).collect(),
            // `kanjyou.XML`: 1 to 10 hearts, the affection + 0x2000.
            (ValueKind::Local, love) if love.starts_with("LOVE") => (0x2001..=0x200a).collect(),
            // Summer Radish 2 sets it to 1 (`S2_000`, `arbeit`) or 2 (`S2_RINN`).
            (ValueKind::Local, "FLAG310") => vec![1, 2],
            (ValueKind::Global, hair) if hair.starts_with("HAIR") => {
                // One of the options of CONFIG.INI.
                assert!(game.vm.globals.variables.contains_key(hair), "{hair}");
                vec![0, 0x1_0000]
            }
            other => panic!("{other:?}"),
        },
        Node::Operator { op, args } => {
            assert_eq!(*op, Operator::Add);
            let right = suffixes(game, &args[1]);
            (suffixes(game, &args[0]).iter())
                .flat_map(|l| right.iter().map(move |r| l + r))
                .collect()
        }
        other => panic!("{other:?}"),
    }
}

/// Every file the scripts ask for is found under the name the game gives
/// it, but for the 93 voices the original lacks too.
#[test]
fn every_file_of_the_scripts_is_there() {
    let Some(game) = open() else { return };
    let (checked, missing, voices) = files_of_the_scripts(&game, scripts(&game.root));
    println!("{checked} files, {} voices missing", voices.len());
    assert!(missing.is_empty(), "{missing:?}");
    assert!(checked > 4000, "{checked}");
    assert_eq!(voices.len(), 93);
}

/// The files the scripts ask for (how many) that are not there, and the
/// voices not there.
fn files_of_the_scripts(
    game: &Game,
    scripts: Vec<(String, XmlScript)>,
) -> (usize, BTreeSet<String>, BTreeSet<String>) {
    let mut missing = BTreeSet::new();
    let mut voices = BTreeSet::new();
    let mut checked = 0;
    let mut check = |path: String| {
        checked += 1;
        if !game.assets.has(&path) {
            missing.insert(path);
        }
    };
    for (name, script) in scripts {
        for node in script.walk() {
            if let Some(ResourceView::Message(m)) = node.resource_view() {
                let speakers = game.window.speakers;
                assert!(m.name_plate < speakers.len() as i32, "{name}: {m:?}");
                assert!(game.config.character(m.style).is_some(), "{name}: {m:?}");
                for voice in m.voice.into_iter().chain(m.renamed_voice) {
                    if !voice.is_empty() && !game.assets.has(&voice_path(voice)) {
                        voices.insert(voice.to_string());
                    }
                }
            }
            let Node::Function { name: f, args } = node else {
                continue;
            };
            let Some(first) = args.first().and_then(|a| a.value(ValueKind::Str)) else {
                continue;
            };
            let kind = match f.as_str() {
                "LOADBACK" => Kind::Background,
                "LOADEVENT" => Kind::Event,
                "LOADCHAR" => Kind::Character,
                "LOADADDCHAR" => Kind::Added,
                "PLAYSE" => {
                    check(effect_path(first));
                    continue;
                }
                "PLAYBGM" => {
                    check(music_path(first));
                    if first != "エンディング" {
                        check(intro_path(first));
                    }
                    continue;
                }
                _ => continue,
            };
            let suffixes = (args.get(1)).map_or(vec![0], |a| suffixes(game, a));
            for suffix in suffixes {
                let name = first.to_string();
                check(picture_path(kind, &Picture { name, suffix }));
            }
        }
    }
    (checked, missing, voices)
}

/// A sprite's mouths belong to the character whose slot the scripts load
/// it in, which is the colour set of their lines too.
#[test]
fn mouths_belong_to_the_slot() {
    let Some(mut game) = open() else { return };
    let scripts = scripts(&game.root);
    let slots = slots_of_the_mouths(&mut game, scripts, |slot, character| slot == character);
    assert!(slots.len() > 30, "{slots:?}");
}

/// Checks `fits(slot, character)` for the mouths of each sprite loaded
/// with a constant name and slot; the (name, slot) pairs.
fn slots_of_the_mouths(
    game: &mut Game,
    scripts: Vec<(String, XmlScript)>,
    fits: impl Fn(i32, i32) -> bool,
) -> BTreeSet<(String, i32)> {
    let mut slots = BTreeSet::new();
    for (name, script) in scripts {
        for node in script.walk() {
            if let Node::Function { name: f, args } = node
                && f == "LOADCHAR"
                && let Some(ValueKind::Int) = args.get(1).and_then(|a| match a {
                    Node::Value { kind, .. } => Some(*kind),
                    _ => None,
                })
            {
                let picture = Picture {
                    name: args[0].value(ValueKind::Str).unwrap().into(),
                    suffix: args[1].value(ValueKind::Int).unwrap().parse().unwrap(),
                };
                let slot: i32 = args[2].value(ValueKind::Int).unwrap().parse().unwrap();
                if !slots.insert((picture.name.clone(), slot)) {
                    continue;
                }
                let path = picture_path(Kind::Character, &picture);
                for mouth in game.assets.picture(&path).unwrap().mouths {
                    let character = mouth.character;
                    assert!(fits(slot, character), "{name}: {path} {slot} {character}");
                }
            }
        }
    }
    slots
}

/// The prologue, a click after each message; pictures go to
/// `SUMMER_RADISH_SHOTS` if set.
#[test]
fn the_prologue_plays() {
    let Some(mut game) = open() else { return };
    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    p.begin();
    p.dress(1);
    let mut faces = 0;
    for i in 1..=60 {
        let text = p.message();
        if i == 1 {
            assert_eq!(text, "えーっと……。");
            assert_eq!(p.game.vm.local_int("制服番号"), 3);
            assert!(p.mixer.is_playing(CHANNEL_MUSIC + p.game.music_channel));
        }
        p.shot(&format!("sr{i:03}"));
        faces += usize::from(!p.game.mouths.is_empty());
        p.click();
    }
    assert!(faces > 0);
    let history = p.game.history();
    assert!(history.len() >= 60);
    assert_eq!(history[0].speaker.as_deref(), Some("瞬"));
    assert!(history.iter().any(|h| h.voice.is_some()));
}

/// Picks numbers from a seed.
fn pick(seed: &mut u64, n: usize) -> usize {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*seed >> 33) as usize % n
}

/// Skips through a game with the choices of a seed; `each` runs at every
/// message.
fn skip_through(game: &mut Game, mut seed: u64, mut each: impl FnMut(&mut Game)) -> usize {
    game.player.skip_unread = true;
    game.start(Start::NewGame).unwrap();
    let mut messages = 0;
    for frame in 0..10_000_000u64 {
        game.frame = frame;
        game.skipping = true;
        match &game.mode {
            Mode::Choice { items, .. } => {
                assert!(!items.is_empty(), "{}", game.script());
                let i = pick(&mut seed, items.len());
                game.pick(i);
            }
            Mode::Screen => {
                let i = pick(&mut seed, 60);
                take(game, i);
            }
            Mode::Message => {
                messages += 1;
                each(game);
            }
            Mode::Names => {
                game.event = None;
                game.dismissed();
            }
            Mode::Ended => {
                assert_eq!(game.event.take(), Some(SessionEvent::ToMenu));
                return messages;
            }
            _ => {}
        }
        game.tick();
        game.run();
    }
    panic!("no end, in {}", game.script());
}

#[test]
fn games_reach_the_menu() {
    let Some(mut game) = open() else { return };
    for seed in 0..4 {
        let messages = skip_through(&mut game, seed, |_| {});
        println!("seed {seed}: {messages} messages");
        assert!(messages > 500);
        assert_eq!(game.vm.file(), "");
    }
}

/// Going back to a recorded step gives the scene and the music that were
/// there.
#[test]
fn a_recorded_step_brings_the_scene_back() {
    let Some(mut game) = open() else { return };
    let mut other = open().unwrap();
    let (mut n, mut checked, mut people) = (0, 0, 0);
    skip_through(&mut game, 7, |game| {
        n += 1;
        if n % 97 != 0 {
            return;
        }
        checked += 1;
        other.go_to(game.vm.history().to_vec()).unwrap();
        other.run();
        let at = format!("{} message {n}", game.script());
        assert_eq!(other.mode, Mode::Message, "{at}");
        let text = |g: &Game| g.message.as_ref().map(|(m, _)| m.text.clone());
        assert_eq!(text(&other), text(game), "{at}");
        assert_eq!(other.music, game.music, "{at}");
        assert_eq!(other.shown.base, game.shown.base, "{at}");
        let who = |g: &Game| -> BTreeSet<(i32, String)> {
            (g.shown.figures.iter())
                .map(|f| (f.slot, f.path.clone()))
                .collect()
        };
        assert_eq!(who(&other), who(game), "{at}");
        people += who(game).len();
        if !who(game).is_empty() {
            let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
            other.draw(&mut canvas);
            shot(&canvas, &format!("step{n:04}"));
        }
    });
    println!("{checked} steps, {people} characters");
    assert!(checked > 10 && people > 0);
}

/// The original's saves open on a scene with its text.
#[test]
fn original_saves_open() {
    let Some(game) = open() else { return };
    let Some(saves) = find_ci(&game.root, "SAVE") else {
        eprintln!("no SAVE folder, skipping");
        return;
    };
    let mut p = Player::new(game);
    for entry in std::fs::read_dir(saves).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_uppercase();
        if !name.starts_with("LOCAL") || !name.ends_with(".DAT") {
            continue;
        }
        let data = std::fs::read(&path).unwrap();
        let data = overflow_mainsystem::xml_save::LocalData::parse(&data).unwrap();
        p.game.go_to(data.records).unwrap();
        for _ in 0..120 {
            p.step(&[]);
        }
        p.shot(&name);
        assert!(
            matches!(
                p.game.mode,
                Mode::Message | Mode::Choice { .. } | Mode::Screen
            ),
            "{name}: {:?}",
            p.game.mode
        );
        assert!(matches!(
            p.game.shown.base,
            Some(Base::Background(_) | Base::Event(_))
        ));
    }
}

/// They are listed with their titles, and go on from the list.
#[test]
fn original_saves_are_listed() {
    let Some(mut game) = open() else { return };
    let saves = game.original_saves();
    assert_eq!(saves.is_empty(), !game.has_saves());
    println!("{saves:#?}");
    for save in saves {
        assert!(!save.summary.chapter.is_empty() && !save.summary.excerpt.is_empty());
        game.load_original(save.id).unwrap();
        game.run();
        assert!(game.can_save(), "{save:?}");
        // The last line of the list is the one the game is at.
        let said = game.history().pop().unwrap().text;
        assert_eq!(said, save.summary.excerpt);
    }
    assert!(game.load_original(9999).is_err());
}

/// The heroines' lines are in bold ＭＳ Ｐ明朝, as wide as in a screenshot of
/// the original's history (19 to 402).
#[test]
fn heroines_have_their_own_font() {
    let Some(mut game) = open() else { return };
    if FontChoice::Original
        .find(FontFamily::Mincho)
        .is_none_or(|(p, _)| !p.ends_with("msmincho.ttc"))
    {
        eprintln!("no MS PMincho, skipping");
        return;
    }
    let settings = PlayerSettings {
        game_font: FontChoice::Original,
        ..PlayerSettings::default()
    };
    game.apply(&settings);
    let mut line = Line {
        seen: false,
        text: "お疲れさま。　あがっていいわよ。".into(),
        name_plate: 12,
        style: 3,
        voice: None,
        renamed_voice: None,
        also_speaking: Vec::new(),
    };
    let heroine = Face {
        mincho: true,
        bold: true,
    };
    assert_eq!(game.text_look(&line).1, heroine);
    let mut widths = Vec::new();
    for style in [3, 0] {
        line.style = style;
        game.show_message(line.clone());
        game.message
            .as_mut()
            .unwrap()
            .0
            .update(Input::default(), None, 16);
        let draw = |game: &mut Game, shown: bool| {
            let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
            game.message.as_mut().unwrap().0.state = if shown { State::End } else { State::Done };
            game.mark = None;
            game.draw(&mut canvas);
            canvas
        };
        let (with, without) = (draw(&mut game, true), draw(&mut game, false));
        shot(&with, &format!("font-{style}"));
        let inked: Vec<u32> = (0..stage::WIDTH)
            .filter(|&x| (0..stage::HEIGHT).any(|y| with.pixel(x, y) != without.pixel(x, y)))
            .collect();
        widths.push(inked[inked.len() - 1] - inked[0]);
    }
    assert!(widths[0].abs_diff(402 - 19) <= 3, "{widths:?}");
    // The overlay writes each line with its own font.
    line.style = 3;
    game.show_message(line);
    game.set_overlay(true);
    game.message
        .as_mut()
        .unwrap()
        .0
        .update(Input::default(), None, 16);
    let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
    game.draw(&mut canvas);
    assert!(game.pen.kept().iter().any(|w| w.mincho && w.style.bold));
}

/// Auto mode moves on by itself, after the voice; skipping stops at text
/// not read yet.
#[test]
fn auto_goes_on_and_skip_stops_at_new_text() {
    let Some(mut game) = open() else { return };
    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    p.begin();
    take(&mut p.game, 0);
    p.message();
    // Not read: Ctrl does nothing.
    let ctrl = [InputEvent::KeyDown(Key::Control)];
    p.step(&ctrl);
    for _ in 0..120 {
        p.step(&[]);
    }
    assert_eq!(p.game.history().len(), 1, "one line");
    p.step(&[InputEvent::KeyUp(Key::Control)]);

    p.game.set_auto(true);
    let mut with_voice = 0;
    for _ in 0..60 * 50 {
        let before = p.game.history().len();
        let voice = p.mixer.is_playing(CHANNEL_VOICE);
        p.step(&[]);
        if p.game.history().len() > before && voice {
            with_voice += 1;
        }
    }
    let read = p.game.history().len();
    assert!(read > 15, "{read}");
    // A line may only take over from a voice that is already over.
    assert_eq!(with_voice, 0);
    p.game.set_auto(false);

    // Again from the start: skipping passes what was read and stops.
    p.game.start(Start::NewGame).unwrap();
    p.begin();
    take(&mut p.game, 0);
    p.step(&ctrl);
    for _ in 0..600 {
        p.step(&[]);
    }
    let line = p.game.message.as_ref().map(|(_, line)| line.clone());
    assert!(
        line.as_ref().is_some_and(|l| !l.seen),
        "{:?} {line:?}, {read} read, {} now",
        p.game.mode,
        p.game.history().len()
    );
    assert!((read - 1..=read + 1).contains(&p.game.history().len()));
}

/// Each wipe takes its time, white and black cover the old screen at
/// once, and the window stays over all of them until a choice.
#[test]
fn wipes_take_their_time_under_the_window() {
    let Some(mut game) = open() else { return };
    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    p.begin();
    take(&mut p.game, 0);
    p.message();
    let window = |c: &Canvas| (0..800).map(|x| c.pixel(x, 595)).collect::<Vec<_>>();
    p.step(&[]);
    let before = window(&p.canvas);
    let paths = ["GRAPHIC/BG002_1.BGD", "GRAPHIC/BG013_0.BGD"];
    let wipes = [(1, 300), (2, 1000), (3, 1000), (4, 1000), (0x8000, 4000)];
    for (i, (kind, ms)) in wipes.into_iter().enumerate() {
        p.game.stage.load_back(paths[i % 2].into(), (0, 0));
        p.game.frame = p.number;
        p.game.start_wipe(kind);
        assert_eq!(p.game.mode, Mode::Wipe);
        let wipe = p.game.wipe.clone().unwrap();
        assert!(!wipe.done(p.number + frames(ms) - 1), "{kind:#x}");
        assert!(wipe.done(p.number + frames(ms)), "{kind:#x}");
        p.game.draw(&mut p.canvas);
        match kind {
            3 => assert_eq!(p.canvas.pixel(400, 100), Color::WHITE),
            4 => assert_eq!(p.canvas.pixel(400, 100), Color::BLACK),
            _ => {}
        }
        p.game.frame += frames(ms) / 2;
        p.game.draw(&mut p.canvas);
        p.shot(&format!("wipe{kind:04x}"));
        // The window is opaque enough there to tell it from no window.
        assert_ne!(window(&p.canvas), window(&p.game.shown_canvas), "{kind:#x}");
    }
    // Ver1.1 has no masks: kinds 0x100 to 0x6ff change the screen at once.
    for kind in [0x100, 0x400] {
        p.game.wipe = None;
        p.game.mode = Mode::Running;
        p.game.start_wipe(kind);
        assert!(p.game.wipe.is_none(), "{kind:#x}");
    }
    assert!(!before.is_empty());
    // Nothing takes time while skipping, nor without a wipe.
    p.game.mode = Mode::Running;
    p.game.start_wipe(0);
    assert_eq!(p.game.mode, Mode::Running);
    p.game.skipping = true;
    p.game.start_wipe(2);
    assert_eq!(p.game.mode, Mode::Running);
    p.game.ask(Vec::new());
    assert!(!p.game.window_shown);
}

/// The choices are where `Select_Run` puts them.
#[test]
fn choices_stand_around_the_middle() {
    let Some(mut game) = open() else { return };
    let item = |text: &str, number, seen| Item {
        text: text.into(),
        number,
        seen,
    };
    let items = vec![item("はい", 0, false), item("いいえ、違います", 1, true)];
    let wide = (game.fonts.main.measure(&items[1].text, 28.0)).ceil() as i32 + 16;
    let mut at = |x, y| (game.window).choice_at(&mut game.fonts.main, &items, &game.look, (x, y));
    // Two of 42 pixels, 8 apart: 254 to 295 and 304 to 345.
    assert_eq!(
        [253, 254, 295, 296].map(|y| at(400, y)),
        [None, Some(0), Some(0), None]
    );
    assert_eq!(
        [303, 304, 345, 346].map(|y| at(400, y)),
        [None, Some(1), Some(1), None]
    );
    let left = (800 - (wide + 64)) / 2;
    assert_eq!([left - 1, left].map(|x| at(x, 260)), [None, Some(0)]);
    game.mode = Mode::Choice {
        items,
        hover: Some(1),
    };
    let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
    game.draw(&mut canvas);
    shot(&canvas, "choices");

    // One too long for the screen is written smaller.
    let long = "A choice that goes on for longer than the screen is wide, in a translation";
    game.mode = Mode::Choice {
        items: vec![item(long, 0, false)],
        hover: None,
    };
    game.draw(&mut canvas);
    shot(&canvas, "choices-long");
}

/// The original scrolls a text of more than four lines; here it goes on
/// on another page. At the default look that is one text at most.
#[test]
fn every_message_fits_the_window() {
    let Some(mut game) = open() else { return };
    let (mut messages, mut long) = (0, Vec::new());
    let mut own = Fonts::load(FontChoice::Original).unwrap();
    for (name, script) in scripts(&game.root) {
        for node in script.walk() {
            if let Some(ResourceView::Message(m)) = node.resource_view() {
                messages += 1;
                let text = game.expand(m.text);
                let width = game.window.text_width() as f32;
                let size = game.look.size;
                let face = (game.config.character(m.style)).map_or(Face::default(), |c| c.face);
                for fonts in [&mut game.fonts, &mut own] {
                    let font = fonts.get(face.mincho);
                    let lines = match face.bold {
                        true => font.wrap_bold(&text, size, width),
                        false => font.wrap(&text, size, width),
                    };
                    if lines.len() > game.look.lines {
                        long.push(format!("{name}: {text}"));
                    }
                }
            }
        }
    }
    println!("{messages} messages, {} long: {long:#?}", long.len());
    assert!(messages > 11_000);
    assert!(long.len() <= 2, "one text, in both fonts");
}

/// Sprites in front of a mouth would be drawn under it.
#[test]
fn no_mouth_is_behind_a_sprite() {
    let Some(mut game) = open() else { return };
    let mut seen = BTreeSet::new();
    let mut covered = BTreeSet::new();
    for seed in [1, 2, 3] {
        skip_through(&mut game, seed, |game| {
            if game.shown.figures.len() < 2 || !seen.insert(format!("{:?}", game.shown.figures)) {
                return;
            }
            covered.extend(game.shown.covered_mouths(&mut game.assets, &game.positions));
        });
    }
    println!("{} groups", seen.len());
    assert!(seen.len() > 50 && covered.is_empty(), "{covered:#?}");
}

/// The first start shows the warning and the logo, then the title; the
/// next ones only the title. Its buttons stand where `EasyTitle_Load`
/// puts them and do what they say.
#[test]
fn the_title_starts_a_game() {
    let Some(mut game) = open() else { return };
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
    assert_eq!(seen.len(), 2, "{seen:?}");
    // The warning's 5 s, the logo's 3 s and their four wipes.
    assert!(p.number >= 12 * 60, "{} frames", p.number);
    assert!(p.game.at_title());
    p.title();
    p.shot("title");
    assert_eq!(p.game.music.as_ref().unwrap().name, "01メインテーマ");
    // Without saves nor an ending: three buttons of 40 in 342 to 533.
    let name = |n: &str| Pick::Name(n.into());
    assert_eq!(
        p.places(),
        [
            (name("START"), 285, 382),
            (Pick::Config, 285, 422),
            (Pick::Exit, 285, 462)
        ]
    );
    assert_eq!(p.click_at(300, 430), SessionEvent::OpenSettings);
    p.shot("title_lit");
    assert_eq!(p.game.mode, Mode::Title);
    // Off the buttons nothing happens.
    assert_eq!(p.click_at(300, 415), SessionEvent::Continue);
    assert!(p.game.wipe.is_none());

    // The keys go around the column.
    let key = |k| [InputEvent::KeyDown(k)];
    p.step(&key(Key::Up));
    p.step(&key(Key::Down));
    p.step(&key(Key::Enter));
    assert!(p.game.wipe.is_some(), "it fades out");
    let mut event = SessionEvent::Continue;
    for _ in 0..40 {
        event = p.step(&[]);
        if event != SessionEvent::Continue {
            break;
        }
    }
    assert_eq!(event, SessionEvent::AskOptions);
    p.shot("names");
    p.game.set_option("ChangeName01", "太郎").unwrap();
    p.game.dismissed();
    assert!(p.game.renamed(RENAMED) && !p.game.renamed(READ_OTHERWISE));
    assert_eq!(p.game.name(1), "太郎");
    for _ in 0..60 * 10 {
        p.step(&[]);
    }
    assert_eq!(p.game.mode, Mode::Screen, "the uniforms");

    // Back to the title: no warning nor logo any more.
    p.game.start(Start::OriginalTitle).unwrap();
    let from = p.number;
    p.title();
    assert!(p.number - from < 60, "{} frames", p.number - from);
    p.click_at(300, 470);
    let events: Vec<_> = (0..40).map(|_| p.step(&[])).collect();
    assert!(events.contains(&SessionEvent::Exit));
}

/// Once the game has been finished the title has its second page, and
/// つづきから comes back to it when nothing is loaded.
#[test]
fn the_title_opens_its_extras() {
    let Some(mut game) = open() else { return };
    no_original_saves(&mut game);
    game.started = true;
    (game.vm.globals.variables).insert("clear".into(), Value::Int(1));
    game.start(Start::OriginalTitle).unwrap();
    let mut p = Player::new(game);
    p.title();
    let picks = |p: &Player| p.places().into_iter().map(|b| b.0).collect::<Vec<_>>();
    assert_eq!(
        p.places(),
        [
            (Pick::Name("START".into()), 285, 362),
            (Pick::Config, 285, 402),
            (Pick::Page(1), 285, 442),
            (Pick::Exit, 285, 482)
        ]
    );
    p.click_at(300, 450);
    p.click();
    assert!(p.game.wipe.is_none(), "a click ends the fade");
    p.shot("title_extras");
    let name = |n: &str| Pick::Name(n.into());
    assert_eq!(
        picks(&p),
        [name("_CG"), name("_SOUND"), name("_REPLAY"), Pick::Page(0)]
    );
    p.game.pick_title(Pick::Load);
    let events: Vec<_> = (0..40).map(|_| p.step(&[])).collect();
    assert!(events.contains(&SessionEvent::OpenLoad));
    assert_eq!(p.canvas.pixel(400, 300), Color::BLACK);
    p.game.dismissed();
    p.title();
    assert_eq!(picks(&p).len(), 4);
}

/// The credits end where the original does: at the logo the ending chose
/// and the title, or in the interface's menu.
#[test]
fn the_credits_go_back_to_the_title() {
    let Some(mut game) = open() else { return };
    game.start(Start::OriginalTitle).unwrap();
    game.vm.set_local(NEXT_LOGO, Value::Int(4));
    game.quit(QUIT_RESTART);
    assert_eq!(game.event, None);
    let global = |g: &Game, name: &str| g.vm.globals.variables.get(name).cloned();
    assert_eq!(global(&game, FIRST_START), Some(Value::Int(-1)));
    assert_eq!(global(&game, LOGO), Some(Value::Int(4)));
    let mut p = Player::new(game);
    p.title();
    assert!(p.number > 5 * 60, "the logo is shown: {}", p.number);
    p.game.original = false;
    p.game.quit(QUIT_RESTART);
    assert_eq!(p.game.event, Some(SessionEvent::ToMenu));
}

/// The opening movie follows its sound, holds while the interface is
/// open, and a click ends it after its first second.
#[test]
fn the_opening_movie_plays() {
    let Some(mut game) = open() else { return };
    let mut p = {
        game.mode = Mode::Running;
        Player::new(game)
    };
    p.game.mixer = Some(p.mixer.clone());
    assert!(!p.game.play_movie(""));
    assert!(p.game.play_movie("summer_op.mpg"));
    for _ in 0..30 {
        p.step(&[]);
    }
    assert!(p.mixer.is_playing(CHANNEL_MOVIE) && p.game.hides_pointer());
    p.click();
    assert_eq!(p.game.mode, Mode::Movie, "too early");
    for _ in 0..60 * 8 {
        p.step(&[]);
    }
    p.shot("movie");
    let mut colors = BTreeSet::new();
    for y in (0..600).step_by(20) {
        for x in (0..800).step_by(20) {
            let c = p.canvas.pixel(x, y);
            colors.insert((c.r, c.g, c.b));
        }
    }
    assert!(colors.len() > 50, "{} colours", colors.len());
    p.game.freeze(true);
    let at = p.mixer.position(CHANNEL_MOVIE);
    p.mixer.mix(&mut p.audio);
    assert_eq!(p.mixer.position(CHANNEL_MOVIE), at);
    p.game.freeze(false);
    p.game.clicked = true;
    p.game.frame = p.number;
    p.game.tick();
    assert!(p.game.movie.is_none() && !p.mixer.is_playing(CHANNEL_MOVIE));
    assert_eq!(p.game.mode, Mode::Running);

    // Skipping passes over it.
    p.game.skipping = true;
    assert!(!p.game.play_movie("summer_op.mpg"));
}

/// The interface's scene list has the opening movie first, under the
/// title's picture; its end goes back to the list.
#[test]
fn the_opening_movie_is_a_scene() {
    let Some(mut game) = open() else { return };
    let scenes = game.scenes();
    assert_eq!(scenes[0].id, MOVIE_SCENE);
    assert!(scenes[0].unlocked && scenes[0].title.is_empty());
    let cover = game.scene_thumbnail(0).unwrap();
    assert_eq!((cover.width, cover.height), (stage::WIDTH, stage::HEIGHT));
    game.start(Start::Scene(MOVIE_SCENE.into())).unwrap();
    let mut p = Player::new(game);
    for _ in 0..30 {
        assert_eq!(p.step(&[]), SessionEvent::Continue);
    }
    assert_eq!(p.game.mode, Mode::Movie);
    assert!(p.mixer.is_playing(CHANNEL_MOVIE) && p.game.hides_pointer());
    for _ in 0..60 * 2 {
        p.step(&[]);
    }
    let event = p.click_at(400, 300);
    let event = if event == SessionEvent::Continue {
        p.step(&[])
    } else {
        event
    };
    assert_eq!(event, SessionEvent::ToMenu);
    assert_eq!(p.game.mode, Mode::Ended);
    assert!(p.game.movie.is_none() && !p.mixer.is_playing(CHANNEL_MOVIE));
}

/// The uniforms come out of black with the first one lit, are shown whole
/// and asked about; いいえ, a click off the answers and the right button
/// go back.
#[test]
fn the_uniform_is_chosen_and_confirmed() {
    let Some(mut game) = open() else { return };
    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    p.begin();
    assert_eq!(p.canvas.pixel(400, 300), Color::BLACK);
    assert!(p.mixer.is_playing(CHANNEL_SOUND));
    assert_eq!(p.game.music.as_ref().unwrap().name, "01メインテーマ");
    p.faded();
    assert_eq!(p.lit(), Some(0));
    p.shot("uniform");
    // Left to right they are 1, 0 and 2, and the keys go around them.
    let order: Vec<_> = (0..3)
        .map(|_| {
            p.key(Key::Right);
            p.lit()
        })
        .collect();
    assert_eq!(order, [Some(2), Some(1), Some(0)]);
    p.key(Key::Left);
    p.key(Key::Up);
    assert_eq!(p.lit(), Some(1));
    // The mouse is still where it was: the click is not on the lit one.
    p.click_at(2, 2);
    assert!(p.game.wipe.is_none());

    p.key(Key::Enter);
    assert!(p.game.wipe.is_some(), "it cross-fades");
    p.click_at(2, 2);
    assert!(p.game.wipe.is_none(), "a click only ends the fade");
    p.step(&[]);
    p.shot("uniform_shown");
    p.click_at(2, 2);
    assert_eq!((p.lit(), p.game.wipe.is_none()), (None, true));
    p.step(&[InputEvent::MouseMove { x: 460, y: 425 }]);
    assert_eq!(p.lit(), Some(1), "いいえ");
    p.shot("uniform_sure");
    p.click_at(460, 425);
    assert_eq!(p.lit(), Some(1), "back at the same uniform");
    p.click_at(460, 425);

    // Off the answers, and with the right button.
    let right = [InputEvent::MouseDown {
        button: MouseButton::Right,
        x: 2,
        y: 2,
    }];
    for ask in [true, false] {
        p.faded();
        p.key(Key::Right);
        p.key(Key::Enter);
        p.faded();
        if ask {
            p.key(Key::Enter);
            p.click_at(2, 2);
        } else {
            p.step(&right);
        }
        assert!(p.game.wipe.is_some());
    }
    p.faded();
    p.step(&right);
    assert_eq!(p.game.mode, Mode::Screen, "nothing to go back to");

    let lit = p.lit().unwrap() as i32;
    p.key(Key::Enter);
    p.faded();
    p.key(Key::Enter);
    p.key(Key::Right);
    p.key(Key::Left);
    p.key(Key::Left);
    assert_eq!(p.lit(), Some(0), "はい");
    p.key(Key::Enter);
    p.faded();
    assert!(p.game.screen.is_none());
    assert_eq!(p.game.vm.local_int("制服番号"), lit + 2);
    assert_eq!(p.game.vm.local_int("EV制服"), lit + 24);
    assert!(p.game.history().is_empty());
}

/// The lit pictures cover the areas of the click maps, the keys reach
/// every place the mouse does and no other, and a click answers with the
/// place's number.
#[test]
fn the_maps_take_the_player_to_every_place() {
    let Some(mut game) = open() else { return };
    game.mode = Mode::Running;
    let mut p = Player::new(game);
    for (map, places) in [
        (0, vec![0, 1, 2, 3, 4]),
        (1, vec![1, 2, 3, 4, 5, 7, 8, 9]),
        (2, vec![11, 10, 12, 13, 14]),
    ] {
        let who = [2, 3, 0, 14, 9, 10, 0, 4, 5, 6];
        for (name, v) in PLACES.iter().zip(who.iter().cycle()) {
            p.game.vm.set_local(&format!("CHAR_{name}"), Value::Int(*v));
        }
        p.game.pointer = (0, 0);
        p.game.open_screen(Some(map));
        p.faded();
        let screen = p.game.screen.clone().unwrap();
        assert!(screen.is_map() && screen.lit().is_none());
        p.shot(&format!("map{map}"));
        let answers = screen.answers();
        assert_eq!(answers.iter().map(|a| a.0).collect::<Vec<_>>(), places);
        for (area, light) in screen.boxes().into_iter().filter(|(a, _)| a[2] >= 0) {
            assert!(
                light[0] <= area[0]
                    && light[1] <= area[1]
                    && light[2] >= area[2]
                    && light[3] >= area[3],
                "map {map}: {area:?} in {light:?}"
            );
        }

        // From the first place the keys light, on and on.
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
        assert_eq!(reached.len(), places.len(), "map {map}: {reached:?}");

        for (i, &(place, (x, y))) in answers.iter().enumerate() {
            if i > 0 {
                p.game.pointer = (0, 0);
                p.game.open_screen(Some(map));
                p.faded();
            }
            p.step(&[InputEvent::MouseMove { x, y }]);
            assert!(p.lit().is_some());
            if i == 1 {
                p.shot(&format!("map{map}_lit"));
            }
            // Nothing asks the machine for a place here, so the answer is
            // only looked at.
            p.click_at(x, y);
            assert_eq!(p.game.result, Some(place));
            p.game.result = None;
            p.faded();
        }
    }
}

/// Faces stand where the scripts put someone, but for the first place at
/// night.
#[test]
fn maps_show_who_is_there() {
    let Some(mut game) = open() else { return };
    let ed = Edition::Vacation;
    let mut faces = |map, who: i32| {
        let screen = Screen::map(ed, map, &mut game.assets, |_| who, (0, 0)).unwrap();
        assert_eq!(screen.1, None);
        screen.0.faces()
    };
    assert_eq!([0, 1, 9, 10, 14].map(|who| faces(0, who)), [0, 0, 5, 0, 5]);
    assert_eq!([faces(1, 3), faces(2, 3)], [9, 5]);
    assert!(Screen::map(ed, 3, &mut game.assets, |_| 0, (0, 0)).is_err());

    // Where two faces meet, the one of the first place is on top: the name
    // under 神楽 is whole over the twins, as in the original.
    let who = |name: &str| match name {
        "CHAR_ロビー" => 3,
        "CHAR_神楽" => 7,
        _ => 0,
    };
    let screen = Screen::map(ed, 1, &mut game.assets, who, (0, 0)).unwrap().0;
    let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
    screen.draw(&mut canvas);
    let label = canvas.pixel(490, 427);
    assert_eq!((label.r, label.g, label.b), (244, 0, 163));
    assert_eq!(canvas.pixel(493, 426), Color::WHITE);
}

/// The picture of the place worked at shows for two seconds or until
/// input, and only for places of the shop.
#[test]
fn the_shop_shows_the_job() {
    let Some(mut game) = open() else { return };
    game.mode = Mode::Running;
    assert!(!game.show_byte_view(9) && !game.show_byte_view(15));
    game.stage.load_back("GRAPHIC/BG006_0.BGD".into(), (0, 0));
    game.show_stage();
    let before = game.shown_canvas.pixel(216, 161);
    for place in 10..15 {
        assert!(game.show_byte_view(place));
        let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
        game.draw(&mut canvas);
        shot(&canvas, &format!("job{place}"));
        assert_ne!(canvas.pixel(216, 161), before);
        assert_eq!(canvas.pixel(215, 161), game.shown_canvas.pixel(215, 161));
        let sprite = game.byte_view.clone().unwrap();
        assert_eq!((sprite.width, sprite.height), (368, 278));
    }
    let Mode::Wait { until, .. } = game.mode else {
        panic!("{:?}", game.mode);
    };
    assert_eq!(until, Some(game.frame + 120));
    game.clicked = true;
    game.tick();
    assert!(game.byte_view.is_none() && game.mode == Mode::Running);
}

/// Opens an extra from the title, with `flags` set.
fn open_extra(name: &str, flags: &[&str]) -> Option<Player> {
    let mut game = open()?;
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
    assert!(p.game.wipe.is_some(), "it fades in");
    p.faded();
    Some(p)
}

impl Player {
    fn extras(&self) -> &Extras {
        self.game.extras.as_ref().unwrap()
    }

    /// Clicks a place of the click map.
    fn click_chip(&mut self, chip: usize) {
        let (x, y) = self.extras().point_of(chip).unwrap();
        self.click_at(x, y);
    }

    /// Leaves the extras with their button: the title again.
    fn leave_extras(&mut self, exit: usize) {
        self.click_chip(exit);
        self.title();
        assert!(self.game.extras.is_none());
    }
}

/// The CG mode shows the pictures seen, one after the other, and passes
/// over the others.
#[test]
fn the_cg_mode_shows_what_was_seen() {
    let flags = ["CG0065", "CG0067", "CG0100"];
    let Some(mut p) = open_extra("_CG", &flags) else {
        return;
    };
    p.shot("cg_mode");
    assert_eq!(p.extras().chips(), 15);
    // Every place of the click map is there.
    for chip in 0..15 {
        assert!(p.extras().point_of(chip).is_some(), "{chip}");
    }
    // The first entry has not been seen.
    p.click_chip(0);
    assert_eq!(p.extras().lit(), Some(0));
    assert!(p.game.wipe.is_none());
    p.key(Key::Down);
    p.key(Key::Right);
    assert_eq!(p.extras().lit(), Some(5));

    // Back from the first page is the last, where the pin-up is.
    p.click_chip(12);
    p.shot("cg_mode_last");
    p.click_chip(5);
    assert!(p.extras().viewing());
    p.faded();
    p.click();
    assert!(!p.extras().viewing(), "it has one picture");
    p.faded();
    p.click_chip(14);
    p.click_chip(14);

    // Entry 12: two of its four pictures, with three uniforms each.
    p.click_chip(0);
    for n in 0..6 {
        assert!(p.extras().viewing(), "{n}");
        p.click();
        assert!(p.game.wipe.is_none(), "a click ends the fade");
        p.key(Key::Enter);
        assert!(p.game.wipe.is_some(), "the next fades in");
    }
    assert!(!p.extras().viewing());
    p.faded();
    // The right button leaves the pictures.
    p.click_chip(0);
    p.faded();
    p.step(&[InputEvent::MouseDown {
        button: MouseButton::Right,
        x: 1,
        y: 1,
    }]);
    assert!(!p.extras().viewing());
    p.faded();
    p.leave_extras(13);
}

/// The sound mode plays its tracks, goes around them and stops them; the
/// title's music comes back after it.
#[test]
fn the_sound_mode_plays_every_track() {
    let Some(mut p) = open_extra("_SOUND", &[]) else {
        return;
    };
    let name = |p: &Player| p.game.music.as_ref().map(|t| t.name.clone());
    assert_eq!(name(&p), None, "it opens in silence");
    let tunes = extras::tunes(&p.game.files.sound, &p.game.vm);
    assert_eq!(tunes.len(), 14);
    // Without a track the play button does nothing, and back is the last.
    p.click_chip(14);
    assert_eq!(name(&p), None);
    p.click_chip(16);
    assert_eq!(name(&p).as_ref(), Some(&tunes[13].name));
    p.click_chip(17);
    assert_eq!(name(&p).as_ref(), Some(&tunes[0].name));
    p.click_chip(3);
    assert_eq!(name(&p).as_ref(), Some(&tunes[3].name));
    p.shot("sound_mode");
    let before = p.canvas.clone();
    for _ in 0..31 {
        p.step(&[]);
    }
    assert!(before.rgba() != p.canvas.rgba(), "its picture moves");
    p.click_chip(15);
    assert_eq!(name(&p), None);
    p.click_chip(14);
    assert_eq!(name(&p).as_ref(), Some(&tunes[3].name));

    // The end of a track that does not loop.
    p.click_chip(12);
    assert!(!tunes[12].looping);
    p.step(&[]);
    assert!(name(&p).is_some());
    p.mixer.stop(CHANNEL_MUSIC + p.game.music_channel);
    p.step(&[]);
    assert_eq!(name(&p), None);
    p.leave_extras(18);
    assert_eq!(name(&p).as_deref(), Some("01メインテーマ"));
}

/// Plays what is under way with the choices of a seed until `over`.
fn skip_until(game: &mut Game, mut seed: u64, over: impl Fn(&Game) -> bool) -> usize {
    game.player.skip_unread = true;
    let mut messages = 0;
    for _ in 0..1_000_000 {
        if over(game) {
            return messages;
        }
        game.frame += 1;
        game.skipping = true;
        match &game.mode {
            Mode::Choice { items, .. } => {
                let i = pick(&mut seed, items.len());
                game.pick(i);
            }
            Mode::Screen => take(game, 0),
            Mode::Names => {
                game.event = None;
                game.dismissed();
            }
            Mode::Message => messages += 1,
            _ => {}
        }
        game.tick();
        game.run();
    }
    panic!("no end, in {}", game.script());
}

/// A scene picked in the replay mode comes back to it, with its music.
#[test]
fn the_replay_mode_comes_back_after_a_scene() {
    let Some(mut p) = open_extra("_REPLAY", &["HREP_NTHI"]) else {
        return;
    };
    p.shot("replay_mode");
    assert_eq!(p.extras().chips(), 13);
    p.click_chip(0);
    assert!(p.game.wipe.is_none(), "a locked one");
    p.click_chip(11);
    p.shot("replay_mode_2");
    // Entry 17, the eighth of the second page.
    p.click_chip(7);
    p.message();
    assert!(p.game.extras.is_none());
    p.shot("replay_scene");
    let messages = skip_until(&mut p.game, 1, |g| g.mode == Mode::Extras);
    assert!(messages > 0);
    p.number = p.game.frame + 1;
    assert!(p.game.history().is_empty() && p.game.message.is_none());
    p.faded();
    assert_eq!(p.game.music.as_ref().unwrap().name, "01メインテーマ");
    assert_eq!(p.extras().lit(), Some(7));

    // Left halfway, from the pause menu.
    assert!(!p.game.in_scene() && !p.game.own_screen());
    p.click_chip(7);
    p.message();
    assert!(p.game.in_scene() && !p.game.history().is_empty());
    p.game.leave_scene();
    assert!(!p.game.in_scene() && p.game.history().is_empty());
    p.faded();
    assert_eq!(p.game.mode, Mode::Extras);
    assert_eq!(p.game.music.as_ref().unwrap().name, "01メインテーマ");
    assert_eq!(p.extras().lit(), Some(7));
    p.leave_extras(12);
}

/// The credits are seven pictures, the last one longer, over their music
/// and without the window; a click passes one, and they end the game.
#[test]
fn the_staff_roll_plays() {
    let Some(mut game) = open() else { return };
    let song = game.assets.music("エンディング", false).unwrap().frames();
    let song = song as u64 / u64::from(vnr_core::audio::SAMPLE_RATE);
    let mut length = |click: bool| {
        game.reset();
        game.vm.start("ENDING").unwrap();
        let mut waits = Vec::new();
        let mut waiting = false;
        let start = game.frame;
        while game.mode != Mode::Ended {
            game.frame += 1;
            let now = matches!(game.mode, Mode::Wait { .. });
            if now && !waiting {
                assert!(!game.window_shown);
                assert_eq!(game.music.as_ref().unwrap().name, "エンディング");
                let Some(Base::Event(path)) = &game.stage.base else {
                    panic!("no picture");
                };
                let sprite = game.assets.sprite(path).unwrap();
                assert_eq!((sprite.width, sprite.height), (800, 600));
                waits.push(path.clone());
            }
            waiting = now;
            game.clicked = click && now;
            game.tick();
            game.run();
            assert!(game.frame - start < 60 * 60 * 5, "it does not end");
        }
        assert_eq!(game.event.take(), Some(SessionEvent::ToMenu));
        assert_eq!(
            waits,
            [1, 2, 3, 4, 5, 6, 7].map(|n| format!("GRAPHIC/END/END{n}.CGD"))
        );
        (game.frame - start) / u64::from(FPS)
    };
    // 6 × 26 s and 36 s of pictures, and 8 fades of 4 s.
    let whole = length(false);
    assert!((224..226).contains(&whole), "{whole} s");
    assert!(song <= whole, "the song is cut: {song} s");
    let passed = length(true);
    assert!((32..34).contains(&passed), "only the fades: {passed} s");
}

/// The interface's own list plays every scene to its end.
#[test]
fn every_scene_plays_to_its_end() {
    let Some(mut game) = open() else { return };
    let mut scenes = game.scenes();
    assert_eq!(scenes.remove(0).id, MOVIE_SCENE);
    assert_eq!(scenes.len(), 19);
    assert!(game.start(Start::Scene("PRORO".into())).is_err());
    let mut pictures = BTreeSet::new();
    for (i, scene) in scenes.iter().enumerate() {
        let picture = extras::scene_picture(&scene.id, &game.files.cg, &game.vm).unwrap();
        assert!(pictures.insert(picture), "{}", scene.id);
        let thumbnail = game.scene_thumbnail(i + 1).unwrap();
        assert_eq!(
            (thumbnail.width, thumbnail.height),
            (stage::WIDTH, stage::HEIGHT)
        );
    }
    assert!(game.scene_thumbnail(20).is_none());
    for scene in scenes {
        // Only the harem's button has no number.
        assert!(!scene.group.is_empty());
        assert_eq!(scene.title.is_empty(), scene.id == "HREP_LDAY");
        assert!(!scene.unlocked, "{}", scene.id);
        for seed in 0..3 {
            game.start(Start::Scene(scene.id.clone())).unwrap();
            let messages = skip_until(&mut game, seed, |g| g.mode == Mode::Ended);
            assert!(messages > 0, "{}", scene.id);
            assert_eq!(game.event.take(), Some(SessionEvent::ToMenu));
        }
    }
}

/// The gallery has every picture of the CG mode, all of the size of the
/// screen, and the music room every track.
#[test]
fn the_gallery_and_the_music_are_complete() {
    let Some(mut game) = open() else { return };
    let gallery = game.gallery();
    assert_eq!(gallery.len(), 31);
    assert!(gallery.iter().all(|e| !e.seen()));
    // Those of either hair: 34 of the 87 have both.
    let mut pictures = BTreeSet::new();
    for hair in [0, 0x1_0000] {
        for (name, value) in &mut game.vm.globals.variables {
            if name.starts_with("HAIR") {
                *value = Value::Int(hair);
            }
        }
        let shots = extras::graphics(&game.files.cg, &game.vm);
        assert_eq!(shots.iter().flatten().count(), 87);
        for (i, shots) in shots.iter().enumerate() {
            for (v, shot) in shots.iter().enumerate() {
                if pictures.insert(shot.path.clone()) {
                    let p = game.gallery_picture(i, v).unwrap();
                    assert_eq!((p.width, p.height), (stage::WIDTH, stage::HEIGHT));
                }
            }
        }
    }
    assert_eq!(pictures.len(), 121);
    for i in 0..31 {
        let small = game.gallery_thumbnail(i).unwrap();
        assert_eq!((small.width, small.height), (160, 120));
    }
    assert!(game.gallery_picture(31, 0).is_none());

    // A flag opens its pictures, and the hair changes which they are.
    let globals = &mut game.vm.globals.variables;
    globals.insert("CG0020".into(), Value::Int(1));
    globals.insert("HAIR神楽".into(), Value::Int(0x1_0000));
    assert_eq!(game.gallery()[0].variants, [true, false, false]);
    let shots = extras::graphics(&game.files.cg, &game.vm);
    assert_eq!(shots[0][0].path, "GRAPHIC/EV_KG1a_H.CGD");
    assert!(game.gallery_picture(0, 0).is_some());

    let tracks = game.tracks();
    assert_eq!(tracks.len(), 14);
    assert!(tracks.iter().all(|t| !t.heard));
    let tunes = extras::tunes(&game.files.sound, &game.vm);
    for (track, tune) in tracks.iter().zip(&tunes) {
        assert_ne!(track.title, tune.name, "it has a title");
    }
    (game.vm.globals.variables).insert("clear".into(), Value::Int(1));
    assert!(game.tracks().iter().all(|t| t.heard));
    for i in 0..14 {
        assert!(game.track(i).is_some(), "{i}");
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vnr-sr-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What a loaded game must have as it was. A choice taken since is marked,
/// and one loaded has no message behind.
fn state(game: &Game) -> impl PartialEq + std::fmt::Debug + use<> {
    let mut mode = game.mode.clone();
    if let Mode::Choice { items, .. } = &mut mode {
        items.iter_mut().for_each(|i| i.seen = false);
    }
    let message = (game.message.as_ref()).filter(|_| mode == Mode::Message);
    (
        mode.clone(),
        message.map(|(m, _)| m.text.clone()),
        game.vm.locals.clone(),
        game.vm.history().to_vec(),
        game.music.clone(),
        game.shown.base.clone(),
        game.history(),
    )
}

fn load(game: &mut Game, save: &SaveData) {
    game.load(save).unwrap();
    game.run();
}

/// A save brings back the text, the scene, the music, the variables and
/// the history, at messages and at choices. The names typed go with it.
#[test]
fn saves_and_loads() {
    let Some(mut game) = open() else { return };
    let mut other = open().unwrap();
    game.start(Start::NewGame).unwrap();
    assert!(!game.can_save());
    let (mut n, mut saved) = (0, 0);
    skip_through(&mut game, 11, |game| {
        n += 1;
        if n == 100 {
            game.set_option("ChangeName01", "太郎").unwrap();
        }
        // The line on screen keeps the name it was shown with.
        if n % 151 != 0 {
            return;
        }
        saved += 1;
        assert!(game.can_save());
        let save = game.save().unwrap();
        assert!(!save.chapter.is_empty() && !save.excerpt.is_empty());
        // Through the text of the file, as the interface does.
        let payload = serde_json::from_str(&save.payload.to_string()).unwrap();
        load(&mut other, &SaveData { payload, ..save });
        assert_eq!(state(&other), state(game), "message {n}");
        assert!(other.can_save());
        assert_eq!(n > 100, other.name(1) == "太郎");
    });
    assert!(saved > 5, "{saved}");

    let bad = SaveData {
        payload: serde_json::json!({ "version": 9, "steps": "" }),
        chapter: String::new(),
        excerpt: String::new(),
    };
    let before = other.vm.history().len();
    assert!(other.load(&bad).is_err());
    assert_eq!(other.vm.history().len(), before, "the game goes on");
}

/// The way back to the last choice, and on from a line of the history.
#[test]
fn the_player_goes_back() {
    let Some(mut game) = open() else { return };
    game.player.skip_unread = true;
    game.start(Start::NewGame).unwrap();
    let choosing = |g: &Game| matches!(g.mode, Mode::Choice { .. });
    skip_until(&mut game, 3, choosing);
    let mut choice = state(&game);
    assert!(!game.can_choose_again(), "none was taken yet");
    // Back from right after a choice, and from the next one.
    for _ in 0..2 {
        game.pick(0);
        assert!(game.history().last().unwrap().text.starts_with('→'));
        game.run();
        skip_until(&mut game, 3, |g| choosing(g) || g.mode == Mode::Message);
        assert!(game.can_choose_again());
        game.choose_again().unwrap();
        game.run();
        assert_eq!(state(&game), choice);
        game.pick(0);
        game.run();
        skip_until(&mut game, 3, choosing);
        let next = state(&game);
        game.choose_again().unwrap();
        game.run();
        assert_eq!(state(&game), choice);
        game.pick(0);
        game.run();
        skip_until(&mut game, 3, choosing);
        choice = next;
        assert_eq!(state(&game), choice);
    }
    // From a line, and from the choice itself.
    let history = game.history();
    let line = history.iter().rposition(|h| h.voice.is_some()).unwrap();
    let taken = history
        .iter()
        .rposition(|h| h.text.starts_with('→'))
        .unwrap();
    assert!(game.can_resume());
    game.resume_from(line.max(taken)).unwrap();
    game.run();
    game.resume_from(line.min(taken)).unwrap();
    game.run();
    let left = game.history();
    let at = line.min(taken);
    if choosing(&game) {
        assert_eq!(left[..], history[..at]);
    } else {
        assert_eq!(left[..], history[..=at]);
    }
}

/// What was read, the names and the switches are there the next time; the
/// first time they come from the original's `SAVE`, which is not touched.
#[test]
fn globals_and_options_are_kept() {
    let Some(mut game) = open() else { return };
    let dir = scratch("globals");
    let original = vnr_core::resolve_ci(&game.root, "SAVE/GLOBAL.DAT");
    let before = original.as_ref().map(|p| std::fs::read(p).unwrap());
    game.set_saves_dir(Some(dir.clone()));
    assert!(!game.store.has_saves());
    if let Some(data) = &before {
        let data = overflow_mainsystem::xml_save::GlobalData::parse(data).unwrap();
        assert!(data.tables.iter().any(|t| !t.flags.is_empty()));
        let read = |g: &Game| g.vm.globals.flags.values().map(|f| f.len()).sum::<usize>();
        let all: usize = data.tables.iter().map(|t| t.flags.len()).sum();
        assert_eq!(read(&game), all, "every flag is of this version");
    }
    game.set_option("ChangeName00", "山田").unwrap();
    let hair = |g: &mut Game| {
        let fields = g.options(Language::English);
        let field = fields.iter().find(|f| f.id == "CHR003CgFlag").unwrap();
        field.value.clone()
    };
    let turned = if hair(&mut game) == "1" { "0" } else { "1" };
    game.set_option("CHR003CgFlag", turned).unwrap();
    assert!(game.set_option("CHR003CgFlag", "2").is_err());
    assert!(game.set_option("CHR000CgFlag", "1").is_err());
    game.vm.globals.set("PRORO", 1);
    let globals = game.vm.globals.clone();
    assert_eq!(
        globals.variables["HAIR神楽"] == Value::Int(0),
        turned == "0"
    );
    drop(game);

    let mut game = open().unwrap();
    game.set_saves_dir(Some(dir.clone()));
    assert_eq!(game.vm.globals, globals);
    assert_eq!(hair(&mut game), turned);
    assert_eq!(game.options(Language::English)[0].value, "山田");
    // A character whose voice is off says nothing.
    let mut line = Line {
        seen: false,
        text: String::new(),
        name_plate: 12,
        style: 3,
        voice: Some("a".into()),
        renamed_voice: None,
        also_speaking: Vec::new(),
    };
    assert!(game.voice(&line).is_some());
    game.set_option("CHR003VoiceFlag", "0").unwrap();
    assert!(game.voice(&line).is_none());
    line.style = 4;
    assert!(game.voice(&line).is_some());
    drop(game);
    let after = original.as_ref().map(|p| std::fs::read(p).unwrap());
    assert!(after == before, "the original's file changed");
    let _ = std::fs::remove_dir_all(dir);
}

/// A mod's texts and names are shown, in the history too, and saves go
/// from one language to the other.
#[test]
fn plays_a_translation() {
    use overflow_mainsystem::text::{analyze_xml, export_xml};
    let Some(mut game) = open() else { return };
    let mods = scratch("mods");
    let text = mods.join("en/text");
    std::fs::create_dir_all(&text).unwrap();
    std::fs::write(
        mods.join("en/mod.json"),
        r#"{ "name": "English", "names": { "surname": "Hazama", "given": "Shun" } }"#,
    )
    .unwrap();
    let mut translated = 0;
    for (name, script) in scripts(&game.root) {
        if analyze_xml(&script).is_empty() {
            continue;
        }
        let mut catalog = export_xml(&name, &script, "en");
        for m in &mut catalog.messages {
            let names: String = (0..8)
                .map(|n| format!("*{n}"))
                .filter(|n| m.id.contains(n))
                .collect();
            m.string =
                format!("Some words of a line long enough to be wrapped, {translated}{names}");
            translated += 1;
        }
        let file = name.rsplit('/').next().unwrap().replace(".xml", "");
        std::fs::write(text.join(format!("{file}.po")), catalog.write()).unwrap();
    }
    assert!(translated > 11_000);

    let saves = scratch("mod-saves");
    game.set_saves_dir(Some(saves.clone()));
    game.set_mods_dir(Some(mods.clone()));
    game.vm
        .globals
        .variables
        .retain(|name, _| !name.starts_with("ChangeName"));
    assert!(game.set_option("translation", "fr").is_err());
    let started = std::time::Instant::now();
    game.set_option("translation", "en").unwrap();
    println!("translated in {:?}", started.elapsed());
    assert_eq!(game.options(Language::English)[1].value, "Shun");
    // The name shown for the game's own one keeps the voices that say it.
    game.set_option("ChangeName01", "Shun").unwrap();
    assert_eq!(names::typed(&game.vm.globals.variables, 1), Some("瞬"));

    game.start(Start::NewGame).unwrap();
    let mut p = Player::new(game);
    p.begin();
    p.dress(0);
    let first = p.message();
    assert!(first.starts_with("Some words"), "{first}");
    p.shot("translated");
    for _ in 0..30 {
        p.click();
        assert!(p.message().starts_with("Some words"));
    }
    let history = p.game.history();
    assert_eq!(history[0].speaker.as_deref(), Some("Shun"));
    assert!(!p.game.renamed(RENAMED));
    let save = p.game.save().unwrap();

    // The choice of the mod is kept; without it the same save is Japanese.
    drop(p);
    let mut game = open().unwrap();
    game.set_saves_dir(Some(saves.clone()));
    game.set_mods_dir(Some(mods.clone()));
    load(&mut game, &save);
    assert_eq!(game.history(), history);
    game.set_option("translation", "").unwrap();
    let japanese = game.history();
    assert_eq!(japanese.len(), history.len());
    assert_eq!(japanese[0].text, "えーっと……。");
    assert_eq!(japanese[0].speaker.as_deref(), Some("瞬"));
    load(&mut game, &save);
    assert_eq!(game.history(), japanese);
    // And a choice in the other language.
    game.set_option("translation", "en").unwrap();
    game.player.skip_unread = true;
    skip_until(&mut game, 5, |g| matches!(g.mode, Mode::Choice { .. }));
    let Mode::Choice { items, .. } = &game.mode else {
        unreachable!()
    };
    assert!(items.iter().all(|i| i.text.starts_with("Some words")));
    let mut canvas = Canvas::new(stage::WIDTH, stage::HEIGHT);
    game.draw(&mut canvas);
    shot(&canvas, "translated-choice");
    drop(game);
    let _ = std::fs::remove_dir_all(mods);
    let _ = std::fs::remove_dir_all(saves);
}

/// A route of `tests/data/routes.txt` (`routes2.txt` for サマーラディッシュ２,
/// `routes_lost_m.txt` for ＬＯＳＴ－Ｍ).
#[derive(Debug, Default)]
struct Route {
    name: String,
    /// The number the ending leaves for the logo.
    ending: Option<i32>,
    /// The script that jumps to the ending (upper case), where two endings
    /// leave the same number.
    last: Option<String>,
    /// The scenes it opens in the replay mode.
    scenes: Vec<String>,
    steps: Vec<Step>,
}

#[derive(Debug)]
enum Step {
    Choice(String),
    /// A place of a map, and who stands there.
    Place(String, String),
}

fn routes(text: &str) -> Vec<Route> {
    let mut routes: Vec<Route> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word == "route" {
            routes.push(Route {
                name: rest.to_string(),
                ..Route::default()
            });
            continue;
        }
        let route = routes.last_mut().expect("a line before the first route");
        match word {
            "ending" => route.ending = Some(rest.parse().unwrap()),
            "last" => route.last = Some(rest.to_string()),
            "scenes" => route.scenes = rest.split(' ').map(str::to_string).collect(),
            "@" => {
                let (place, who) = rest.split_once(' ').unwrap_or((rest, ""));
                (route.steps).push(Step::Place(place.to_string(), who.to_string()));
            }
            _ => route.steps.push(Step::Choice(line.to_string())),
        }
    }
    routes
}

/// Who a `CHAR_<place>` puts there.
fn who(edition: Edition, n: i32) -> &'static str {
    match (edition, n) {
        (Edition::Vacation, 2) => "止",
        (Edition::Vacation, 3) => "神楽",
        (Edition::Vacation, 4) => "踊子",
        (Edition::Vacation, 5) => "舞",
        (Edition::Vacation, 6) => "若葉",
        (Edition::Vacation, 8) => "理奈・理央",
        (Edition::Vacation, 14) => "夏日",
        // `selmap::GETCHR`; from 10 on, the shop's guests.
        (Edition::Two, 1) => "さゆら",
        (Edition::Two, 2) => "りん",
        (Edition::Two, 3) => "理香",
        (Edition::Two, 4) => "空",
        (Edition::Two, 5) => "止",
        (Edition::Two, 10..) => "客",
        _ => "",
    }
}

/// The number an ending leaves for the logo: `次回ロゴ` in Ver1.1, the
/// global `ロゴ表示` itself in Summer Radish 2, which the bad ending leaves
/// at -1.
fn ending_logo(game: &Game) -> i32 {
    match game.vm.edition() {
        Edition::Vacation => game.vm.local_int(NEXT_LOGO),
        Edition::Two | Edition::LostM => match game.vm.globals.variables.get(LOGO) {
            Some(Value::Int(n)) => *n,
            _ => -1,
        },
    }
}

/// Plays a route with skip held, making its choices. Returns the number of
/// its ending, or none if the choices are over before one.
fn play_route(game: &mut Game, route: &Route) -> Result<Option<i32>, String> {
    game.player.skip_unread = true;
    game.start(Start::NewGame).unwrap();
    let mut steps = route.steps.iter();
    let mut made = 0;
    let mut last = String::new();
    for _ in 0..2_000_000u64 {
        game.frame += 1;
        game.skipping = true;
        let script = game.script().to_uppercase();
        if !["", "ENDING", "DATE", "START"].contains(&script.as_str()) {
            last = script;
        }
        let place = |game: &Game| format!("step {made}, in {}", game.script());
        match &game.mode {
            Mode::Choice { items, .. } => {
                let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
                let i = match steps.next() {
                    None if route.ending.is_none() => return Ok(None),
                    Some(Step::Choice(wanted)) => texts.iter().position(|t| t == wanted),
                    _ => None,
                };
                let Some(i) = i else {
                    let wanted = &route.steps.get(made);
                    return Err(format!("{}: {wanted:?} in {texts:?}", place(game)));
                };
                game.pick(i);
                made += 1;
            }
            Mode::Screen if !game.screen.as_ref().unwrap().is_map() => take(game, 0),
            Mode::Screen => {
                let screen = game.screen.as_ref().unwrap();
                let edition = game.vm.edition();
                let at = |n: i32| {
                    let name = edition.places()[n as usize];
                    (
                        name,
                        who(edition, game.vm.local_int(&format!("CHAR_{name}"))),
                    )
                };
                let places: Vec<_> = screen.answers().iter().map(|a| at(a.0)).collect();
                let i = match steps.next() {
                    None if route.ending.is_none() => return Ok(None),
                    Some(Step::Place(place, who)) => places
                        .iter()
                        .position(|p| p == &(place.as_str(), who.as_str())),
                    _ => None,
                };
                let Some(i) = i else {
                    let wanted = &route.steps.get(made);
                    return Err(format!("{}: {wanted:?} in {places:?}", place(game)));
                };
                take(game, i);
                made += 1;
            }
            Mode::Names => {
                game.event = None;
                game.dismissed();
            }
            Mode::Ended => {
                game.event = None;
                if made != route.steps.len() {
                    return Err(format!("ended after {made} of {}", route.steps.len()));
                }
                if !game.vm.reported().is_empty() {
                    return Err(format!("the machine reported {:?}", game.vm.reported()));
                }
                if route.last.as_ref().is_some_and(|l| *l != last) {
                    return Err(format!("ended from {last}"));
                }
                return Ok(Some(ending_logo(game)));
            }
            _ => {}
        }
        game.tick();
        game.run();
    }
    Err(format!("no end at step {made}, in {}", game.script()))
}

/// Every ending is reached, and together the routes open every scene and
/// every picture. Each is a game of its own, so they are played at once.
#[test]
fn routes_of_the_walkthrough() {
    if game_dir().is_none() {
        return;
    }
    let routes = routes(include_str!("../../tests/data/routes.txt"));
    let mut endings = BTreeSet::new();
    let mut opened = BTreeSet::new();
    let mut shots: Vec<Vec<bool>> = Vec::new();
    std::thread::scope(|s| {
        let runs: Vec<_> = (routes.iter())
            .map(|route| {
                s.spawn(move || {
                    let mut game = open().unwrap();
                    let end = play_route(&mut game, route);
                    let scenes: BTreeSet<_> = (game.scenes().into_iter())
                        .filter(|s| s.unlocked && s.id != MOVIE_SCENE)
                        .map(|s| s.id)
                        .collect();
                    let shots: Vec<_> = game.gallery().into_iter().map(|e| e.variants).collect();
                    (end, scenes, shots)
                })
            })
            .collect();
        for (route, run) in routes.iter().zip(runs) {
            let name = &route.name;
            let (end, scenes, seen) = run.join().unwrap();
            assert_eq!(end, Ok(route.ending), "{name}");
            assert_eq!(scenes, route.scenes.iter().cloned().collect(), "{name}");
            endings.extend(route.ending);
            opened.extend(scenes);
            shots.resize(seen.len(), Vec::new());
            for (all, seen) in shots.iter_mut().zip(seen) {
                all.resize(seen.len(), false);
                all.iter_mut().zip(seen).for_each(|(a, s)| *a |= s);
            }
        }
    });
    assert_eq!(endings, (0..8).collect());
    assert_eq!(opened.len(), 19);
    assert!(shots.iter().flatten().all(|&s| s), "{shots:?}");
}

/// サマーラディッシュ２ on the same game.
mod two;

/// ＬＯＳＴ－Ｍ on the same game.
mod lost_m;
