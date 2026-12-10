//! Plays the start of Snow Radish Vacation without a window. Runs when
//! `ADV3_GAME_DIR` names the install; `VNR_SHOT_DIR` keeps screenshots.

use std::path::PathBuf;

use vnr_adv3::game::Game;
use vnr_core::saves::Slots;
use vnr_core::{Canvas, Frame, InputEvent, Key, Mixer, MouseButton, Session, SessionEvent, Start};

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

#[test]
fn skipping_stops_at_unread_text() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let saves = std::env::temp_dir().join(format!("vnr-adv3-read-play-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&saves);
    // Nothing read: skipping stops at once.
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
