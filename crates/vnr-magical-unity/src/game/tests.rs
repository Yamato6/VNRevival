use std::collections::BTreeSet;

use overflow_mainsystem::Pack;
use vnr_core::app::SAMPLES_PER_FRAME;
use vnr_core::find_ci;
use vnr_mainsystem::assets::pack_dir;

use super::*;

fn game_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("MAGICAL_UNITY_GAME_DIR");
    if dir.is_none() {
        eprintln!("MAGICAL_UNITY_GAME_DIR not set, skipping");
    }
    dir.map(PathBuf::from)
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
            canvas: Canvas::new(WIDTH, HEIGHT),
            mixer: Mixer::new(8),
            audio: vec![0; SAMPLES_PER_FRAME],
            number: 0,
        }
    }

    fn open() -> Option<Self> {
        let mut player = Self::new(Game::new(&game_dir()?, String::new()).unwrap());
        player.game.start(Start::NewGame).unwrap();
        Some(player)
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

    /// Steps until `done`, at most `frames` frames; whether it came.
    fn until(&mut self, frames: u64, input: &[InputEvent], done: impl Fn(&Game) -> bool) -> bool {
        for _ in 0..frames {
            if done(&self.game) {
                return true;
            }
            self.step(input);
        }
        done(&self.game)
    }

    fn shoot(&self, name: &str) {
        if let Some(dir) = std::env::var_os("VNR_SHOT_DIR") {
            let path = Path::new(&dir).join(format!("magical-unity-{name}.png"));
            self.canvas.save_png(&path).unwrap();
        }
    }
}

const SECOND: u64 = FPS as u64;

fn in_line(game: &Game, line: usize) -> bool {
    matches!(game.request(), Request::Line { line: l, .. } if *l == line)
        && !game.text_lines().is_empty()
}

/// A new game opens on the prologue movie, then stage 1's music and its
/// first scene, line by line, each waiting for its voice.
#[test]
fn the_prologue_plays() {
    let Some(mut player) = Player::open() else {
        return;
    };
    // Without a boss movie layer to fade, the movie starts at once.
    assert!(player.until(3, &[], |g| g.movie.is_some()));
    assert_eq!(
        player.game.request(),
        &Request::Movie {
            name: "prorogue".into(),
            fade_movie_layer: false
        }
    );
    player.until(3 * SECOND, &[], |_| false);
    assert!(player.game.movie.is_some(), "the movie plays on");
    player.shoot("prologue-movie");
    // Skipping ends the movie.
    assert!(player.until(5, &[InputEvent::KeyDown(Key::Control)], |g| {
        g.movie.is_none()
    }));
    player.step(&[InputEvent::KeyUp(Key::Control)]);
    assert!(player.until(5 * SECOND, &[], |g| in_line(g, 0)));
    assert_eq!(player.game.flow().stage(), 1);
    assert_eq!(player.game.music.as_deref(), Some("1トキメキ"));
    assert_eq!(player.game.text_lines(), ["【ダイナ】", "行くニャー！"]);
    assert!(player.game.playing(CHANNEL_VOICE));
    assert!(player.game.sprite.is_some(), "Daina is shown");
    player.until(SECOND / 4, &[], |_| false);
    player.shoot("prologue-scene");
    // The voice is waited for, then the next line.
    assert!(player.until(10 * SECOND, &[], |g| in_line(g, 1)));
    assert_eq!(
        player.game.text_lines(),
        ["【クリス】", "よぉーし！　行くよ！"]
    );
    // The battles stand in; the next scene is the boss's.
    assert!(player.until(30 * SECOND, &[], |g| {
        g.flow().command() == Some(5) && in_line(g, 0)
    }));
    assert!(player.game.text_lines()[0].contains("フィオナ"));
}

/// Holding the skip key runs a whole game through to the staff roll and
/// back to the menu in a few seconds of game time.
#[test]
fn skipping_runs_through_the_game() {
    let Some(mut player) = Player::open() else {
        return;
    };
    let held = [InputEvent::KeyDown(Key::Control)];
    let mut stages = BTreeSet::new();
    let done = (0..60 * SECOND).any(|_| {
        let event = player.step(&held);
        stages.insert(player.game.flow().stage());
        event == SessionEvent::ToMenu
    });
    assert!(done, "stuck at {:?}", player.game.request());
    assert_eq!(stages, BTreeSet::from([1, 2, 3, 4, 5]));
    // Every stage won without a time-over: all three clear bits.
    assert_eq!(player.game.flow().clear_flags(), 7);
}

/// A scene's line breaks the speaker from the text, and the text wraps in
/// the box, which holds every line of the game.
#[test]
fn lines_show_speaker_then_text() {
    let Some(dir) = game_dir() else {
        return;
    };
    let mut game = Game::new(&dir, String::new()).unwrap();
    let module = game.flow().module().clone();
    let mut longest = 0;
    for scene in module.scenes() {
        for line in 0..scene.lines.len() {
            game.show_line(scene, line);
            let lines = game.text_lines();
            assert_eq!(lines[0], scene.lines[line].speaker);
            assert!(lines.len() <= TEXT_LINES, "{lines:?}");
            longest = longest.max(lines.len());
        }
    }
    // Eight lines wrap to the box's third row.
    assert_eq!(longest, TEXT_LINES);
}

/// Every member of every pack, as `PACK/name`.
fn members(root: &Path) -> BTreeSet<String> {
    let dir = pack_dir(root).unwrap();
    let mut out = BTreeSet::new();
    for pack in PACKS {
        let pack_file = Pack::open(find_ci(&dir, &format!("{pack}.cmp")).unwrap()).unwrap();
        for entry in pack_file.entries() {
            out.insert(format!("{pack}/{}", entry.name).to_uppercase());
        }
    }
    out
}

/// Every name the game asks for is there, and what it never asks for is
/// exactly FORMATS' list of unnamed members.
#[test]
fn every_named_file_exists() {
    let Some(dir) = game_dir() else {
        return;
    };
    let game = Game::new(&dir, String::new()).unwrap();
    let members = members(&dir);
    let mut named = BTreeSet::new();
    for name in code_names()
        .into_iter()
        .chain(named_files(game.flow().module()))
    {
        if let Some(movie) = name.strip_prefix(&format!("{MOVIES}/")) {
            let path = vnr_core::resolve_ci(&dir, &format!("{MOVIES}/{movie}"));
            assert!(path.is_some(), "{name} is missing");
            continue;
        }
        let upper = name.to_uppercase();
        assert!(members.contains(&upper), "{name} is missing");
        if let Some(track) = upper.strip_prefix("SOUND/BGM/") {
            named.insert(format!("SOUND/BGM/INTORO/{track}"));
        }
        named.insert(upper);
    }
    let unnamed: Vec<&String> = members.difference(&named).collect();
    let mut expected: Vec<String> = Vec::new();
    for m in &members {
        let alpmask = m.starts_with("GRAPHIC/ALPMASK/")
            && !m.ends_with("/0014.ALP")
            && !m.ends_with("/0030.ALP");
        let voice = m.starts_with("SOUND/VOICE/ダイナＢ_")
            || m.starts_with("SOUND/VOICE/ダイナＣ_")
            || m.starts_with("SOUND/VOICE/ワーニング_");
        let other = [
            "GRAPHIC/BG/4.BGD",
            "GRAPHIC/MANPU/BOSS301.MANP",
            "GRAPHIC/MANPU/BOSS301A.MANP",
            "GRAPHIC/MANPU/DAINA2.MANP",
            "GRAPHIC/MANPU/DAINA3.MANP",
            "GRAPHIC/MANPU/HANEDAMA6.MANP",
            "SOUND/SE/000.OGG",
            "SOUND/SE/025.OGG",
            "SOUND/SE/100.OGG",
            "SOUND/SE/101.OGG",
            "SOUND/SE/102.OGG",
        ]
        .contains(&m.as_str());
        if alpmask || voice || other {
            expected.push(m.clone());
        }
    }
    assert_eq!(unnamed, expected.iter().collect::<Vec<_>>());
    assert_eq!(
        expected.iter().filter(|m| m.contains("ALPMASK")).count(),
        27
    );
    assert_eq!(
        expected.iter().filter(|m| m.contains("ワーニング")).count(),
        65
    );
}
