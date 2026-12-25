use std::collections::BTreeSet;

use overflow_mainsystem::Pack;
use overflow_mainsystem::xml_script::{Node, Operator, ResourceView, ValueKind, XmlScript};
use vnr_core::app::SAMPLES_PER_FRAME;
use vnr_core::find_ci;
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
    game.stage.load_back("GRAPHIC/BG002_1.BGD".into());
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
    match node {
        Node::Value { kind, text } => match (kind, text.as_str()) {
            (ValueKind::Int, n) => vec![n.parse().unwrap()],
            (ValueKind::Local, "時間") => vec![4096, 4097, 4098],
            (ValueKind::Local, "制服番号") => vec![2, 3, 4],
            (ValueKind::Local, "EV制服") => vec![24, 25, 26],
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
    let mut missing = BTreeSet::new();
    let mut voices = BTreeSet::new();
    let mut checked = 0;
    let mut check = |path: String| {
        checked += 1;
        if !game.assets.has(&path) {
            missing.insert(path);
        }
    };
    for (name, script) in scripts(&game.root) {
        for node in script.walk() {
            if let Some(ResourceView::Message(m)) = node.resource_view() {
                assert!(m.name_plate < SPEAKERS.len() as i32, "{name}: {m:?}");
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
            let suffixes = (args.get(1)).map_or(vec![0], |a| suffixes(&game, a));
            for suffix in suffixes {
                let name = first.to_string();
                check(picture_path(kind, &Picture { name, suffix }));
            }
        }
    }
    println!("{checked} files, {} voices missing", voices.len());
    assert!(missing.is_empty(), "{missing:?}");
    assert!(checked > 4000, "{checked}");
    assert_eq!(voices.len(), 93);
}

/// A sprite's mouths belong to the character whose slot the scripts load
/// it in, which is the colour set of their lines too.
#[test]
fn mouths_belong_to_the_slot() {
    let Some(mut game) = open() else { return };
    let mut slots = BTreeSet::new();
    for (name, script) in scripts(&game.root) {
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
                    assert_eq!(mouth.character, slot, "{name}: {path}");
                }
            }
        }
    }
    assert!(slots.len() > 30, "{slots:?}");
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
    assert_eq!(p.game.history.len(), 1, "one line");
    p.step(&[InputEvent::KeyUp(Key::Control)]);

    p.game.set_auto(true);
    let mut with_voice = 0;
    for _ in 0..60 * 50 {
        let before = p.game.history.len();
        let voice = p.mixer.is_playing(CHANNEL_VOICE);
        p.step(&[]);
        if p.game.history.len() > before && voice {
            with_voice += 1;
        }
    }
    let read = p.game.history.len();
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
        p.game.history.len()
    );
    assert!((read - 1..=read + 1).contains(&p.game.history.len()));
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
    let wipes = [
        (1, 300),
        (2, 1000),
        (3, 1000),
        (4, 1000),
        (0x100, 1000),
        (0x400, 3000),
        (0x8000, 4000),
    ];
    for (i, (kind, ms)) in wipes.into_iter().enumerate() {
        p.game.stage.load_back(paths[i % 2].into());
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
    let wide = (game.font.measure(&items[1].text, 28.0)).ceil() as i32 + 16;
    let mut at = |x, y| (game.window).choice_at(&mut game.font, &items, &game.look, (x, y));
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
}

/// The original scrolls a text of more than four lines; here it goes on
/// on another page. At the default look that is one text at most.
#[test]
fn every_message_fits_the_window() {
    let Some(mut game) = open() else { return };
    let (mut messages, mut long) = (0, Vec::new());
    for (name, script) in scripts(&game.root) {
        for node in script.walk() {
            if let Some(ResourceView::Message(m)) = node.resource_view() {
                messages += 1;
                let text = game.expand(m.text);
                let width = game.window.text_width() as f32;
                if game.font.wrap(&text, game.look.size, width).len() > game.look.lines {
                    long.push(format!("{name}: {text}"));
                }
            }
        }
    }
    println!("{messages} messages, {} long: {long:#?}", long.len());
    assert!(messages > 11_000);
    assert!(long.len() <= 1);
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
    assert!(p.game.history.is_empty());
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
    let mut faces =
        |map, who: i32| (Screen::map(map, &mut game.assets, |_| who, (0, 0)).unwrap()).faces();
    assert_eq!([0, 1, 9, 10, 14].map(|who| faces(0, who)), [0, 0, 5, 0, 5]);
    assert_eq!([faces(1, 3), faces(2, 3)], [9, 5]);
    assert!(Screen::map(3, &mut game.assets, |_| 0, (0, 0)).is_err());

    // Where two faces meet, the one of the first place is on top: the name
    // under 神楽 is whole over the twins, as in the original.
    let who = |place| match PLACES[usize::from(place)] {
        "ロビー" => 3,
        "神楽" => 7,
        _ => 0,
    };
    let screen = Screen::map(1, &mut game.assets, who, (0, 0)).unwrap();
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
    game.stage.load_back("GRAPHIC/BG006_0.BGD".into());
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
