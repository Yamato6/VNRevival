//! Plays the start of Snow Radish Vacation without a window. Runs when
//! `ADV3_GAME_DIR` names the install; `VNR_SHOT_DIR` keeps screenshots.

use std::path::PathBuf;

use std::sync::Arc;
use vnr_adv3::game::Game;
use vnr_core::saves::Slots;

use vnr_adv3::game::CHANNEL_VOICE;
use vnr_core::{
    Canvas, Clip, Frame, InputEvent, Key, Mixer, MouseButton, Session, SessionEvent, Settings,
    Start,
};

fn game_dir() -> Option<PathBuf> {
    std::env::var_os("ADV3_GAME_DIR").map(PathBuf::from)
}

struct Player {
    game: Game,
    canvas: Canvas,
    mixer: Mixer,
    frame: u64,
}

impl Player {
    fn step(&mut self, input: &[InputEvent]) -> SessionEvent {
        let mut frame = Frame {
            number: self.frame,
            input,
            canvas: &mut self.canvas,
            mixer: &self.mixer,
        };
        let event = self.game.update(&mut frame);
        self.frame += 1;
        // A frame's worth of sound, so what plays comes to an end.
        let mut out = vec![0i16; 44_100 / 60 * 2];
        self.mixer.mix(&mut out);
        event
    }

    fn idle(&mut self, frames: u64) {
        for _ in 0..frames {
            self.step(&[]);
        }
    }

    fn click(&mut self, x: i32, y: i32) -> SessionEvent {
        let event = self.step(&[
            InputEvent::MouseMove { x, y },
            InputEvent::MouseDown {
                button: MouseButton::Left,
                x,
                y,
            },
        ]);
        self.step(&[InputEvent::MouseUp {
            button: MouseButton::Left,
            x,
            y,
        }]);
        event
    }

    fn shot(&self, name: &str) {
        if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
            let path = PathBuf::from(dir).join(name);
            self.canvas.save_png(&path).unwrap();
        }
    }
}

#[test]
fn plays_the_opening() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let mut game = Game::new(&dir, "Snow Radish Vacation".into()).unwrap();
    game.start(Start::NewGame).unwrap();
    let mut p = Player {
        game,
        canvas: Canvas::new(800, 600),
        mixer: Mixer::new(3),
        frame: 0,
    };
    p.idle(120);
    // The uniform selection: hover the middle one.
    p.step(&[InputEvent::MouseMove { x: 400, y: 300 }]);
    p.idle(2);
    p.shot("01-select.png");
    p.click(400, 300);
    p.idle(120);
    p.shot("02-picked.png");
    // On through the messages.
    let mut saved = None;
    for i in 0..60 {
        if p.game.on_choice() {
            p.step(&[InputEvent::KeyDown(Key::Char('a'))]);
            p.step(&[InputEvent::KeyDown(Key::Enter)]);
        }
        p.click(100, 470);
        p.idle(40);
        if i == 20 {
            p.shot("03-message.png");
            assert!(p.game.can_save(), "no message to save at");
            saved = Some(p.game.save().unwrap());
        }
    }
    p.shot("04-later.png");
    let saved = saved.unwrap();
    p.game.load(&saved).unwrap();
    p.idle(60);
    p.shot("05-loaded.png");
    assert!(p.game.can_save());
    assert!(!p.game.history().is_empty());
}

#[test]
fn reaches_the_map() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let mut game = Game::new(&dir, "Snow Radish Vacation".into()).unwrap();
    // Nothing is read in this game: skip it all.
    game.apply(&vnr_core::Settings {
        skip_unread: true,
        ..Default::default()
    });
    game.start(Start::NewGame).unwrap();
    let mut p = Player {
        game,
        canvas: Canvas::new(800, 600),
        mixer: Mixer::new(3),
        frame: 0,
    };
    p.idle(120);
    p.click(400, 300);
    // Skip on, taking the first item of any choice, to the map.
    p.step(&[InputEvent::KeyDown(Key::Control)]);
    let mut frames = 0;
    let mut choices = 0;
    while !p.game.on_map() {
        assert!(frames < 60 * 600, "no map in ten minutes");
        if p.game.on_choice() {
            p.step(&[InputEvent::KeyDown(Key::Char('a'))]);
            if choices == 0 {
                p.shot("09-choice.png");
            }
            choices += 1;
            p.step(&[InputEvent::KeyDown(Key::Enter)]);
        }
        p.click(100, 470);
        p.idle(8);
        frames += 10;
    }
    p.step(&[InputEvent::KeyUp(Key::Control)]);
    p.idle(90);
    p.shot("10-map.png");
    p.step(&[InputEvent::KeyDown(Key::Right)]);
    p.idle(2);
    p.shot("11-map-lit.png");
    p.step(&[InputEvent::KeyDown(Key::Enter)]);
    p.idle(2);
    assert!(!p.game.on_map());
    p.idle(120);
    p.shot("12-after-map.png");
}

fn player(game: Game) -> Player {
    Player {
        game,
        canvas: Canvas::new(800, 600),
        mixer: Mixer::new(3),
        frame: 0,
    }
}

/// Starts at the original title and waits for its menu.
fn title(dir: &std::path::Path, saves: Option<PathBuf>) -> Player {
    let mut game = Game::new(dir, "Snow Radish Vacation".into()).unwrap();
    game.set_saves_dir(saves);
    game.start(Start::OriginalTitle).unwrap();
    let mut p = player(game);
    let mut frames = 0;
    while !p.game.on_title() {
        assert!(frames < 60 * 120, "no title in two minutes");
        p.idle(1);
        frames += 1;
    }
    // The fade (about two seconds) and the half second after it.
    p.idle(180);
    p
}

#[test]
fn shows_the_title() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    // No saves: Start and Exit.
    let mut p = title(&dir, None);
    p.shot("20-title.png");
    p.step(&[InputEvent::MouseMove {
        x: 400,
        y: 0x1b5 + 20,
    }]);
    p.idle(1);
    p.shot("21-title-exit.png");
    assert_eq!(p.click(400, 0x170 + 20), SessionEvent::Continue);
    p.idle(2);
    assert!(!p.game.on_title(), "Start left the title");

    // A save: Start, Load and Exit; Load asks for the load screen.
    let saves = std::env::temp_dir().join(format!("vnr-adv3-title-{}", std::process::id()));
    let mut g = Game::new(&dir, "Snow Radish Vacation".into()).unwrap();
    g.start(Start::NewGame).unwrap();
    let mut q = player(g);
    q.idle(120);
    q.click(400, 300);
    q.idle(120);
    while !q.game.can_save() {
        q.click(100, 470);
        q.idle(10);
    }
    Slots::new(saves.clone())
        .write(0, &q.game.save().unwrap())
        .unwrap();
    let mut p = title(&dir, Some(saves.clone()));
    p.step(&[InputEvent::MouseMove {
        x: 400,
        y: 0x19f + 20,
    }]);
    p.idle(1);
    p.shot("22-title-load.png");
    let mut event = p.click(400, 0x19f + 20);
    for _ in 0..10 {
        if event != SessionEvent::Continue {
            break;
        }
        event = p.step(&[]);
    }
    assert_eq!(event, SessionEvent::OpenLoad);
    let _ = std::fs::remove_dir_all(&saves);
}

/// A new game with its data in `saves`, past the uniform.
fn new_game(dir: &std::path::Path, saves: &std::path::Path) -> Player {
    let mut game = Game::new(dir, "Snow Radish Vacation".into()).unwrap();
    game.set_saves_dir(Some(saves.to_path_buf()));
    game.start(Start::NewGame).unwrap();
    let mut p = player(game);
    p.idle(120);
    p.click(400, 300);
    p.idle(120);
    p
}

impl Player {
    /// Takes the first item of a choice on screen.
    fn first_item(&mut self) {
        if self.game.on_choice() {
            self.step(&[InputEvent::KeyDown(Key::Char('a'))]);
            self.step(&[InputEvent::KeyDown(Key::Enter)]);
        }
    }

    /// Holds Ctrl for `frames` frames, taking the first item of choices.
    fn skip(&mut self, frames: u64) {
        self.step(&[InputEvent::KeyDown(Key::Control)]);
        for _ in 0..frames {
            self.first_item();
            self.step(&[]);
        }
        self.step(&[InputEvent::KeyUp(Key::Control)]);
    }
}

impl Player {
    /// Plays on, without input but taking the first item of choices,
    /// until the history has more than `entries` lines or `frames` pass;
    /// returns whether it grew.
    fn wait_for_history(&mut self, entries: usize, frames: u64) -> bool {
        for _ in 0..frames {
            if self.game.history().len() > entries {
                return true;
            }
            self.first_item();
            self.step(&[]);
        }
        self.game.history().len() > entries
    }
}

#[test]
fn auto_mode_advances_messages() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let saves = std::env::temp_dir().join(format!("vnr-adv3-auto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&saves);
    let mut p = new_game(&dir, &saves);
    // To the first message, and well past the end of its text.
    while p.game.history().is_empty() {
        assert!(p.frame < 60 * 120, "no message in two minutes");
        p.first_item();
        p.click(100, 470);
        p.idle(10);
    }
    p.idle(300);
    let entries = p.game.history().len();
    // Without auto the message stays.
    assert!(!p.wait_for_history(entries, 600), "moved on without auto");

    // Auto, not waiting for voices: on through several messages.
    p.game.apply(&Settings {
        wait_voice: false,
        ..Settings::default()
    });
    p.game.set_auto(true);
    for n in 1..=3 {
        // The slowest wait for a long message is well under 10 seconds.
        assert!(
            p.wait_for_history(entries + n - 1, 600),
            "auto mode stopped after {} messages",
            n - 1
        );
    }

    // Off again: the next message stays.
    p.game.set_auto(false);
    let entries = p.game.history().len();
    p.wait_for_history(entries, 600);
    let entries = p.game.history().len();
    p.idle(300);
    assert!(!p.wait_for_history(entries, 600), "moved on after auto");

    // Waiting for the voice: nothing happens while it plays.
    p.game.apply(&Settings::default());
    p.mixer.play(
        CHANNEL_VOICE,
        Arc::new(Clip::mono(&[0; 4]).looping_from(0)),
        256,
    );
    p.game.set_auto(true);
    assert!(
        !p.wait_for_history(entries, 900),
        "auto did not wait for the voice"
    );
    p.mixer.stop(CHANNEL_VOICE);
    assert!(
        p.wait_for_history(entries, 600),
        "auto did not go on after the voice"
    );
    let _ = std::fs::remove_dir_all(&saves);
}

#[test]
fn skipping_stops_at_unread_text() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let saves = std::env::temp_dir().join(format!("vnr-adv3-read-play-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&saves);
    // Nothing read, whatever the install's SAVE folder has: skipping
    // stops at once.
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("read.json"), "[]").unwrap();
    let mut p = new_game(&dir, &saves);
    p.skip(600);
    let first = p.game.history().len();
    assert!(first <= 2, "skipped {first} unread messages");
    // Read 30 messages, then a new game skips through them.
    for _ in 0..30 {
        p.first_item();
        p.click(100, 470);
        p.idle(30);
    }
    let read = p.game.history().len();
    drop(p);
    let mut p = new_game(&dir, &saves);
    p.skip(600);
    let skipped = p.game.history().len();
    assert!(
        skipped + 2 >= read,
        "skipped {skipped} of {read} messages read"
    );
    assert!(saves.join("read.json").exists());
    let _ = std::fs::remove_dir_all(&saves);
}

#[test]
fn reads_the_mouths() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let mut assets = vnr_adv3::assets::Assets::open(&dir).unwrap();
    for name in ["STALC1a.ANM", "EV02NNa.ANM"] {
        let overlay = assets.overlay(name).expect(name);
        let tracks: Vec<_> = overlay
            .tracks
            .iter()
            .map(|t| {
                let f = t.frames.iter().flatten().next();
                (
                    t.id,
                    t.frames.iter().flatten().count(),
                    f.map(|p| (p.x, p.y)),
                )
            })
            .collect();
        eprintln!("{name}: {tracks:?}");
        assert!(
            overlay
                .tracks
                .iter()
                .any(|t| t.frames.iter().all(Option::is_some))
        );
    }
    // A sprite with each mouth frame, side by side in the screenshots.
    let mut stage = vnr_adv3::stage::Stage::default();
    stage.sprite("STALC1a", 0, 0, 0, vnr_adv3::stage::NO_TINT);
    let mut canvas = Canvas::new(800, 600);
    stage.paint(&mut canvas, &mut assets);
    let mouths = stage.mouths(&mut assets);
    assert_eq!(mouths.len(), 1);
    let id = mouths[0].overlay.tracks[0].id as i32;
    for m in 0..3 {
        let mut c = canvas.clone();
        mouths[0].draw(&mut c, id, m);
        if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
            c.save_png(&PathBuf::from(dir).join(format!("mouth{m}.png")))
                .unwrap();
        }
    }
}

#[test]
fn replays_every_scene() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let saves = std::env::temp_dir().join(format!("vnr-adv3-scenes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&saves);
    let mut game = Game::new(&dir, "Snow Radish Vacation".into()).unwrap();
    game.set_saves_dir(Some(saves.clone()));
    game.apply(&vnr_core::Settings {
        skip_unread: true,
        ..Default::default()
    });
    let mut p = player(game);
    let scenes = p.game.scenes();
    assert_eq!(scenes.len(), 24);
    assert_eq!(scenes[0].id, "opening");
    assert_eq!(scenes[23].id, "ending");
    let scenes = &scenes[1..23];
    let open = scenes.iter().filter(|s| s.unlocked).count();
    eprintln!("{open} scenes unlocked by the original's read marks");
    for scene in scenes {
        p.game.start(Start::Scene(scene.id.clone())).unwrap();
        p.idle(30);
        p.shot(&format!("10-{}.png", scene.id));
        p.step(&[InputEvent::KeyDown(Key::Control)]);
        let mut ended = None;
        for frame in 0..30_000 {
            if p.game.on_choice() {
                p.step(&[InputEvent::KeyDown(Key::Char('a'))]);
                p.step(&[InputEvent::KeyDown(Key::Enter)]);
            }
            if p.step(&[]) == SessionEvent::ToMenu {
                ended = Some(frame);
                break;
            }
        }
        p.step(&[InputEvent::KeyUp(Key::Control)]);
        let lines = p.game.history().len();
        eprintln!(
            "{} {} {}: {lines} lines, {ended:?}",
            scene.id, scene.group, scene.title
        );
        assert!(ended.is_some(), "{} did not end", scene.id);
        assert!(lines > 10, "{} is too short", scene.id);
    }
    // Replayed means read.
    assert!(p.game.scenes()[..23].iter().all(|s| s.unlocked));
    // The replays showed pictures and played music for the extras.
    let gallery = p.game.gallery();
    let seen = gallery.iter().filter(|g| g.seen()).count();
    eprintln!("gallery: {} pictures, {seen} seen", gallery.len());
    assert_eq!(gallery.len(), 24);
    assert!(seen > 10);
    let picture = p.game.gallery_picture(0, 0).unwrap();
    assert_eq!((picture.width, picture.height), (800, 600));
    let tracks = p.game.tracks();
    assert_eq!(tracks.len(), 10);
    assert!(tracks.iter().any(|t| t.heard));
    assert!(p.game.track(0).is_some());
    // A new game after the replays starts clean.
    p.game.start(Start::NewGame).unwrap();
    p.idle(10);
    assert!(p.game.history().is_empty());
    drop(p);
    let _ = std::fs::remove_dir_all(&saves);
}

#[test]
fn replays_the_opening() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let game = Game::new(&dir, "Snow Radish Vacation".into()).unwrap();
    let mut p = player(game);
    p.game.start(Start::Scene("opening".into())).unwrap();
    // The snow lasts 600 ticks of 48 ms; the fade to the logo begins at
    // tick 300 (17.3 s) and the logo stays from 360 to 450.
    let mut ended = None;
    for frame in 0..60 * 40 {
        if [600, 1200, 1400, 1800].contains(&frame) {
            p.shot(&format!("20-opening-{frame}.png"));
        }
        if p.step(&[]) == SessionEvent::ToMenu {
            ended = Some(frame);
            break;
        }
    }
    let ended = ended.expect("the opening did not end");
    assert!(ended > 60 * 28, "the snow ended after {ended} frames");
    // A click ends the snow at once.
    p.game.start(Start::Scene("opening".into())).unwrap();
    p.idle(400);
    p.click(400, 300);
    let mut left = false;
    for _ in 0..600 {
        if p.step(&[]) == SessionEvent::ToMenu {
            left = true;
            break;
        }
    }
    assert!(left, "a click did not end the snow");
}

#[test]
fn replays_the_staff_roll() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let game = Game::new(&dir, "Snow Radish Vacation".into()).unwrap();
    let mut p = player(game);
    p.game.start(Start::Scene("ending".into())).unwrap();
    // 60 periods of 30 ticks of 52 ms: 93.6 s; each credit fades in over
    // 25 ticks and stays from tick 25 to 90 of its 120.
    let mut ended = None;
    for frame in 0..60 * 110 {
        if [600, 1000, 3000].contains(&frame) {
            p.shot(&format!("30-staff-{frame}.png"));
        }
        if p.step(&[]) == SessionEvent::ToMenu {
            ended = Some(frame);
            break;
        }
    }
    let ended = ended.expect("the staff roll did not end");
    assert!(ended > 60 * 93, "the staff roll ended after {ended} frames");
}

#[test]
fn shows_the_games_own_history() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let mut game = Game::new(&dir, "Snow Radish Vacation".into()).unwrap();
    game.start(Start::NewGame).unwrap();
    let mut p = player(game);
    p.idle(120);
    p.click(400, 300);
    p.idle(120);
    for _ in 0..25 {
        if p.game.on_choice() {
            p.step(&[InputEvent::KeyDown(Key::Char('a'))]);
            p.step(&[InputEvent::KeyDown(Key::Enter)]);
        }
        p.click(100, 470);
        p.idle(40);
    }
    let lines = p.game.history().len();
    assert!(lines > 10);
    assert!(p.game.open_history());
    p.step(&[InputEvent::MouseMove { x: 772, y: 192 }]);
    p.shot("40-history.png");
    for _ in 0..3 {
        p.step(&[InputEvent::KeyDown(Key::Up)]);
    }
    p.step(&[]);
    p.shot("41-history-back.png");
    // On past the last entry closes it; the game goes on.
    for _ in 0..5 {
        p.step(&[InputEvent::KeyDown(Key::Down)]);
    }
    p.idle(2);
    p.click(100, 470);
    p.idle(60);
    assert!(p.game.history().len() > lines, "the game did not go on");
}

/// Changes the player's settings while a message, a choice and the history
/// are on screen: VNRevival's defaults keep the original's look, and the
/// text size, line spacing, edge, window opacity and high contrast change
/// it at once. The middle button drags the history.
#[test]
fn applies_the_text_settings() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let scratch = std::env::temp_dir().join(format!("vnr-adv3-look-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let mut p = new_game(&dir, &scratch);
    let defaults = Settings::default();
    let large = Settings {
        text_size: 4,
        line_spacing: 4,
        outline: vnr_core::Outline::Outline,
        ..Settings::default()
    };
    // A message, shown whole.
    while p.game.history().is_empty() {
        assert!(p.frame < 60 * 120, "no message in two minutes");
        p.first_item();
        p.click(100, 470);
        p.idle(10);
    }
    p.idle(300);
    p.step(&[]);
    let original = p.canvas.rgba().to_vec();
    p.shot("50-look-default.png");
    let mut looks = Vec::new();
    for (name, settings) in [
        ("51-look-large.png", large.clone()),
        (
            "52-look-small-clear.png",
            Settings {
                text_size: 0,
                line_spacing: 0,
                outline: vnr_core::Outline::Off,
                window: 0,
                ..Settings::default()
            },
        ),
        (
            "53-look-solid.png",
            Settings {
                window: vnr_core::settings::MAX_LEVEL,
                ..Settings::default()
            },
        ),
        (
            "54-look-contrast.png",
            Settings {
                high_contrast: true,
                ..Settings::default()
            },
        ),
    ] {
        p.game.apply(&settings);
        p.step(&[]);
        p.shot(name);
        let shown = p.canvas.rgba().to_vec();
        assert_ne!(shown, original, "{name} looks as the default");
        assert!(!looks.contains(&shown), "{name} looks as another");
        looks.push(shown);
    }
    p.game.apply(&defaults);
    p.step(&[]);
    assert_eq!(
        p.canvas.rgba(),
        &original[..],
        "the defaults look as before"
    );

    // Large text, skipping on to the first choice, then the history.
    p.game.apply(&Settings {
        skip_unread: true,
        ..large.clone()
    });
    p.step(&[InputEvent::KeyDown(Key::Control)]);
    let mut frames = 0;
    while !p.game.on_choice() {
        assert!(frames < 60 * 600, "no choice in ten minutes");
        p.click(100, 470);
        p.idle(8);
        frames += 10;
    }
    p.step(&[InputEvent::KeyUp(Key::Control)]);
    p.game.apply(&large);
    p.idle(30);
    p.shot("55-look-large-choice.png");
    assert!(p.game.open_history());
    let (last, _) = p.game.history_at().unwrap();
    p.step(&[]);
    p.shot("56-look-large-history.png");
    // The middle button drags: 100 pixels up moves four entries at once,
    // then again a moment later; a click ends it, doing nothing else.
    let (x, y) = (400, 300);
    p.step(&[InputEvent::MouseDown {
        button: MouseButton::Middle,
        x,
        y,
    }]);
    p.step(&[InputEvent::MouseUp {
        button: MouseButton::Middle,
        x,
        y,
    }]);
    assert_eq!(p.game.history_at(), Some((last, true)));
    p.step(&[InputEvent::MouseMove { x, y: y - 20 }]);
    assert_eq!(p.game.history_at(), Some((last, true)), "too near to move");
    p.step(&[InputEvent::MouseMove { x, y: y - 100 }]);
    p.shot("57-look-history-drag.png");
    assert_eq!(p.game.history_at(), Some((last.saturating_sub(4), true)));
    // 100 ms: seven frames of 16.
    p.idle(5);
    assert_eq!(p.game.history_at(), Some((last.saturating_sub(4), true)));
    p.idle(2);
    assert_eq!(p.game.history_at(), Some((last.saturating_sub(8), true)));
    p.step(&[InputEvent::MouseDown {
        button: MouseButton::Right,
        x,
        y,
    }]);
    let (at, dragging) = p.game.history_at().expect("still open");
    assert!(!dragging && at == last.saturating_sub(8));
    let _ = std::fs::remove_dir_all(&scratch);
}

/// Quotes a text for a PO file.
fn po_quote(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    format!("\"{escaped}\"")
}

/// A translation mod made from the scripts themselves: every line of
/// dialogue becomes `Line <index> of <script>`, every speaker `Kagura`,
/// every title `Title <index>`.
#[test]
fn plays_a_translation() {
    use overflow_adv3::text::{Library as Functions, Role, analyze};

    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let scratch = std::env::temp_dir().join(format!("vnr-adv3-mod-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let text_dir = scratch.join("mods").join("en").join("text");
    std::fs::create_dir_all(&text_dir).unwrap();
    std::fs::write(
        scratch.join("mods").join("en").join("mod.json"),
        r#"{ "name": "English test", "language": "en" }"#,
    )
    .unwrap();
    let library = vnr_adv3::load_library(&dir).unwrap();
    let names: Vec<String> = library.names().map(str::to_string).collect();
    let scripts: Vec<_> = names.iter().map(|n| library.get(n).unwrap()).collect();
    let functions = Functions::from_scripts(scripts.iter().map(|s| s.as_ref()));
    for (name, script) in names.iter().zip(&scripts) {
        let key = name.to_ascii_lowercase().replace(".obj", "");
        let mut po = String::from("msgid \"\"\nmsgstr \"\"\n\"Language: en\\n\"\n\n");
        for entry in analyze(script, &functions) {
            let original = script.original_text(entry.index).unwrap();
            let translated = if entry.roles.contains(&Role::Dialogue) {
                format!(
                    "Line {} of {key}, a long one to wrap the words",
                    entry.index
                )
            } else if entry.roles.contains(&Role::Speaker) {
                "【Kagura】".to_string()
            } else if entry.roles.contains(&Role::Title) {
                format!("Title {}", entry.index)
            } else {
                continue;
            };
            po.push_str(&format!(
                "msgctxt \"{key}:{}\"\nmsgid {}\nmsgstr {}\n\n",
                entry.index,
                po_quote(&original),
                po_quote(&translated)
            ));
        }
        std::fs::write(text_dir.join(format!("{key}.po")), po).unwrap();
    }

    let mut game = Game::new(&dir, "Snow Radish Vacation".into()).unwrap();
    game.set_saves_dir(Some(scratch.join("saves")));
    game.set_mods_dir(Some(scratch.join("mods")));
    let options = game.options(vnr_core::Language::English);
    assert!(options[0].choices.iter().any(|(id, _)| id == "en"));
    game.set_option("translation", "en").unwrap();
    game.start(Start::NewGame).unwrap();
    let mut p = Player {
        game,
        canvas: Canvas::new(800, 600),
        mixer: Mixer::new(3),
        frame: 0,
    };
    p.idle(120);
    p.click(400, 300);
    p.idle(120);
    for _ in 0..30 {
        if p.game.on_choice() {
            p.step(&[InputEvent::KeyDown(Key::Char('a'))]);
            p.step(&[InputEvent::KeyDown(Key::Enter)]);
        }
        p.click(100, 470);
        p.idle(40);
    }
    p.shot("30-translated.png");
    let history = p.game.history();
    assert!(!history.is_empty());
    assert!(
        history.iter().all(|h| h.text.starts_with("Line ")),
        "{:?}",
        history.first()
    );
    assert!(
        history
            .iter()
            .any(|h| h.speaker.as_deref() == Some("Kagura"))
    );
    // The scenes the original saved itself (sys e4) are listed translated.
    let titled = p
        .game
        .scenes()
        .iter()
        .filter(|s| s.title.starts_with("Title "))
        .count();
    assert_eq!(titled, 20);
    // Back to the original text: the next lines are Japanese.
    p.game.set_option("translation", "").unwrap();
    for _ in 0..10 {
        p.click(100, 470);
        p.idle(40);
    }
    let last = p.game.history().pop().unwrap();
    assert!(!last.text.starts_with("Line "), "{last:?}");
    let _ = std::fs::remove_dir_all(&scratch);
}
