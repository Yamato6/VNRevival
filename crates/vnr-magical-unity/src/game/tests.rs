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

    /// [`Player::until`], answering every question right with the keys
    /// and holding the skip key if `skip`.
    fn answering(&mut self, frames: u64, skip: bool, done: impl Fn(&Game) -> bool) -> bool {
        for _ in 0..frames {
            if done(&self.game) {
                return true;
            }
            let mut input: Vec<InputEvent> = right_answer_key(&self.game).into_iter().collect();
            if skip {
                input.push(InputEvent::KeyDown(Key::Control));
            }
            self.step(&input);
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

/// The next key that takes the light to plate `to` and picks it: down
/// lights plate 0, right and down move across and down.
fn plate_key(game: &Game, to: impl Fn(usize) -> usize) -> Option<InputEvent> {
    let quiz = game.asking()?;
    let plate = to(quiz.asked.right_plate());
    let key = match quiz.hover {
        None => Key::Down,
        Some(p) if p == plate => Key::Enter,
        Some(p) if (p ^ plate) & 1 != 0 => Key::Right,
        Some(_) => Key::Down,
    };
    Some(InputEvent::KeyDown(key))
}

/// The next key towards the right answer.
fn right_answer_key(game: &Game) -> Option<InputEvent> {
    plate_key(game, |right| right)
}

/// The next key towards a wrong answer.
fn wrong_answer_key(game: &Game) -> Option<InputEvent> {
    plate_key(game, |right| right ^ 1)
}

fn asking(game: &Game) -> bool {
    matches!(game.doing, Doing::Ask { .. }) && game.asking().is_some()
}

/// A player at the first question, skipping there.
fn at_first_question() -> Option<Player> {
    let mut player = Player::open()?;
    let held = [InputEvent::KeyDown(Key::Control)];
    assert!(player.until(60 * SECOND, &held, asking));
    player.step(&[InputEvent::KeyUp(Key::Control)]);
    Some(player)
}

/// The middle of plate `i`'s rectangle.
fn plate_middle(i: usize) -> (i32, i32) {
    let x = if i & 1 == 0 { 0x71 } else { 0x192 } + 0x11d / 2;
    let y = if i & 2 == 0 { 0x200 } else { 0x225 } + 0x21 / 2;
    (x, y)
}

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
            fade_screen: false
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
    // Through the two battles, answered right, to the boss's scene.
    assert!(player.answering(90 * SECOND, false, |g| {
        g.flow().command() == Some(5) && in_line(g, 0)
    }));
    assert!(player.game.text_lines()[0].contains("フィオナ"));
}

/// Holding the skip key (and answering right) runs a whole game through to
/// the staff roll and back to the menu.
#[test]
fn skipping_runs_through_the_game() {
    let Some(mut player) = Player::open() else {
        return;
    };
    let mut stages = BTreeSet::new();
    let done = (0..120 * SECOND).any(|_| {
        let mut input = vec![InputEvent::KeyDown(Key::Control)];
        input.extend(right_answer_key(&player.game));
        let event = player.step(&input);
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

/// A question shows its three lines and the four answers in the plates'
/// order; the keys move the light (down lights plate 0) and Enter picks:
/// right, the ○ shows with SE 001 until the enemy's voice ends.
#[test]
fn a_question_is_answered_with_the_keys() {
    let Some(mut player) = at_first_question() else {
        return;
    };
    let quiz = player.game.asking().unwrap();
    let asked = quiz.asked;
    let question = player.game.quiz.questions[asked.question].clone();
    let mut text = question.lines.to_vec();
    text.extend(
        asked
            .order
            .map(|a| question.answers[usize::from(a)].clone()),
    );
    assert_eq!(quiz.text(), text);
    assert_eq!(quiz.hover, None, "the pointer is on no plate");
    assert!(player.game.hud_shown, "stage 1 has the TOPBAR");
    player.until(SECOND / 2, &[], |_| false);
    player.shoot("quiz");
    let lives = player.game.flow().lives();
    let hp = player.game.flow().battle().unwrap().1;
    player.step(&[InputEvent::KeyDown(Key::Down)]);
    assert_eq!(player.game.asking().unwrap().hover, Some(0));
    player.step(&[InputEvent::KeyDown(Key::Right)]);
    assert_eq!(player.game.asking().unwrap().hover, Some(1));
    player.step(&[InputEvent::KeyDown(Key::Down)]);
    assert_eq!(player.game.asking().unwrap().hover, Some(3));
    assert!(player.answering(10, false, |g| g.mark.is_some()));
    assert_eq!(player.game.mark, Some(true));
    assert!(player.game.asking().is_none(), "the quiz goes");
    assert_eq!(player.game.flow().battle().unwrap().1, hp - 1);
    assert_eq!(player.game.flow().lives(), lives);
    assert!(player.game.playing(CHANNEL_SE0), "SE 001");
    player.shoot("quiz-right");
    assert!(player.until(10 * SECOND, &[], |g| g.mark.is_none()));
}

/// A pointer moved onto a plate lights it, a click on it picks it: wrong,
/// the × shows and a life goes.
#[test]
fn a_question_is_answered_with_a_click() {
    let Some(mut player) = at_first_question() else {
        return;
    };
    let asked = player.game.asking().unwrap().asked;
    let wrong = (0..4).find(|&p| !asked.is_right(p)).unwrap();
    let (x, y) = plate_middle(wrong);
    // A click on a plate not lit yet only lights it.
    player.step(&[InputEvent::MouseDown {
        button: MouseButton::Left,
        x,
        y,
    }]);
    assert_eq!(player.game.asking().unwrap().hover, Some(wrong));
    // Under 4 pixels the light does not follow the pointer.
    player.step(&[InputEvent::MouseMove { x: x + 2, y: y + 1 }]);
    assert_eq!(player.game.asking().unwrap().hover, Some(wrong));
    let lives = player.game.flow().lives();
    player.step(&[InputEvent::MouseDown {
        button: MouseButton::Left,
        x,
        y,
    }]);
    assert_eq!(player.game.mark, Some(false));
    assert_eq!(player.game.flow().lives(), lives - 1);
    player.shoot("quiz-wrong");
    // Off the plates the light goes.
    assert!(player.until(10 * SECOND, &[], asking));
    player.step(&[InputEvent::MouseMove { x: 10, y: 10 }]);
    assert_eq!(player.game.asking().unwrap().hover, None);
}

/// A question not answered in time costs a life; the clock on the screen
/// counts the seconds left, rounded up, and the "hurry" voice comes 5 s
/// before the end.
#[test]
fn a_question_runs_out() {
    let Some(mut player) = at_first_question() else {
        return;
    };
    let Request::Ask { question_ms, .. } = *player.game.request() else {
        unreachable!()
    };
    assert_eq!(player.game.question_seconds(), question_ms / 1000);
    let lives = player.game.flow().lives();
    let Doing::Ask { hurry_at, .. } = player.game.doing else {
        unreachable!()
    };
    assert_eq!(hurry_at, u64::from(question_ms - HURRY_MS));
    assert!(
        player.until(u64::from(question_ms) * SECOND / 1000 + SECOND, &[], |g| {
            g.mark.is_some()
        })
    );
    assert_eq!(player.game.mark, Some(false));
    assert_eq!(player.game.flow().lives(), lives - 1);
}

/// The click map's regions 1 to 4 are the plates' rectangles.
#[test]
fn the_plates_are_the_click_map() {
    let Some(dir) = game_dir() else {
        return;
    };
    let game = Game::new(&dir, String::new()).unwrap();
    for plate in 0..4 {
        assert_eq!(game.pictures.plate_at(plate_middle(plate)), Some(plate));
    }
    assert_eq!(game.pictures.plate_at((400, 100)), None);
}

/// With the original fonts every answer fits its text object, and every
/// question's line but one.
#[test]
fn every_question_fits_its_box() {
    let Some(dir) = game_dir() else {
        return;
    };
    let game = Game::new(&dir, String::new()).unwrap();
    let Some(mut mono) = mono_font(FontChoice::Original) else {
        eprintln!("no ＭＳ ゴシック, skipping");
        return;
    };
    let mut pgothic = FontChoice::Original.load(FontFamily::Gothic).unwrap();
    let size = hud::text_style().size;
    let mut widest = (0.0f32, 0.0f32);
    let mut over = Vec::new();
    for q in &game.quiz.questions {
        for line in &q.lines {
            let w = mono.measure_bold(line, size);
            if w > hud::QUESTION_WIDTH as f32 {
                over.push(line.clone());
            }
            widest.0 = widest.0.max(w);
        }
        for answer in &q.answers {
            let w = pgothic.measure_bold(answer, size);
            assert!(w <= hud::ANSWER_WIDTH as f32, "{answer}: {w}");
            widest.1 = widest.1.max(w);
        }
    }
    eprintln!("widest question line {}, answer {}", widest.0, widest.1);
    // One line is 18 full-width characters, 432 pixels: its text object
    // cuts the last 10.
    assert_eq!(over, ["『ホースラディッシュ』って何のこと？"]);
}

/// The enemy's sequence running, if any.
fn enemy_sequence(game: &Game) -> Option<i32> {
    game.enemy.as_ref().and_then(|e| e.kept().sequence)
}

/// Every enemy the tables name loads, with the five sequences `Stage_Run`
/// plays.
#[test]
fn every_enemy_has_its_sequences() {
    let Some(dir) = game_dir() else {
        return;
    };
    let mut game = Game::new(&dir, String::new()).unwrap();
    let module = game.flow().module().clone();
    let mut enemies = BTreeSet::new();
    for stage in &module.stages {
        for command in &stage.commands {
            if let Command::Battle(b) = command {
                enemies.insert(b.enemy.clone());
            }
        }
    }
    for name in &enemies {
        let file = format!("GRAPHIC/MANPU/{name}.MANP");
        let anim = Anim::load_file(&mut game.assets, &file, name).unwrap();
        for sequence in SEQ_APPEAR..=SEQ_BEATEN {
            assert!(
                anim.has_sequence(sequence),
                "{name} has no sequence {sequence}"
            );
        }
    }
    assert_eq!(enemies.len(), 25);
}

/// Stage 1's first battle: the enemy and its shadow come in through the
/// wipe and settle on sequence 1; each right answer plays sequence 3 and
/// back to 1; the last one beats it (sequence 4) and gives a life back.
#[test]
fn a_battle_runs_from_entrance_to_defeat() {
    let Some(mut player) = Player::open() else {
        return;
    };
    // Skip to the last line of the opening scene, then play on.
    let held = [InputEvent::KeyDown(Key::Control)];
    assert!(player.until(60 * SECOND, &held, |g| in_line(g, 1)));
    player.step(&[InputEvent::KeyUp(Key::Control)]);
    assert!(player.until(10 * SECOND, &[], |g| {
        matches!(g.request(), Request::BattleBegin { .. })
    }));
    assert_eq!(
        player.game.request(),
        &Request::BattleBegin {
            command: 3,
            again: false
        }
    );
    assert!(player.game.wipe.is_some(), "the 0030 wipe");
    assert!(player.game.sprite.is_none(), "the scene went");
    let (shadow, x, y) = player.game.shadow.as_ref().unwrap();
    assert_eq!((*x, *y), (-15, 0), "kagezako, placed by the table");
    assert!(shadow.sprite.width > 0);
    assert_eq!(enemy_sequence(&player.game), Some(SEQ_APPEAR));
    player.until(SECOND / 2, &[], |_| false);
    player.shoot("battle-wipe");
    // Sequence 0 rests, then 1 and the "appears" voice.
    assert!(player.until(10 * SECOND, &[], |g| {
        enemy_sequence(g) == Some(SEQ_IDLE)
    }));
    assert!(player.game.playing(CHANNEL_VOICE), "羽玉_000");
    assert!(player.until(10 * SECOND, &[], asking));
    player.until(SECOND, &[], |_| false);
    player.shoot("battle");
    // A right answer: sequence 3, then 1 again.
    assert!(player.answering(10, false, |g| g.mark.is_some()));
    assert!(player.until(5 * SECOND, &[], |g| {
        enemy_sequence(g) == Some(SEQ_ENEMY_HIT)
    }));
    player.until(SECOND / 4, &[], |_| false);
    player.shoot("battle-hit");
    assert!(player.until(10 * SECOND, &[], asking));
    assert_eq!(enemy_sequence(&player.game), Some(SEQ_IDLE));
    // The last hit point: no way back to 1, but sequence 4.
    let lives = player.game.flow().lives();
    assert!(player.answering(10, false, |g| g.mark.is_some()));
    assert!(player.until(10 * SECOND, &[], |g| {
        matches!(g.request(), Request::BattleWon { command: 3 })
    }));
    assert_eq!(enemy_sequence(&player.game), Some(SEQ_ENEMY_HIT));
    assert!(player.game.mark.is_none(), "the ○ went");
    assert!(player.until(5 * SECOND, &[], |g| {
        enemy_sequence(g) == Some(SEQ_BEATEN)
    }));
    assert_eq!(player.game.flow().lives(), (lives + 1).min(5));
    // The next enemy comes in through the 0014 wipe.
    assert!(player.until(20 * SECOND, &[], |g| {
        matches!(g.request(), Request::BattleBegin { .. })
    }));
    assert_eq!(
        player.game.request(),
        &Request::BattleBegin {
            command: 4,
            again: true
        }
    );
}

/// Stage 1's first boss movie plays centred, in front of the HUD, to its
/// end, with the music going on.
#[test]
fn the_boss_movie_plays_centred() {
    let Some(mut player) = Player::open() else {
        return;
    };
    let boss_movie = |g: &Game| matches!(g.request(), Request::BossMovie { .. });
    assert!(player.answering(120 * SECOND, true, boss_movie));
    player.step(&[InputEvent::KeyUp(Key::Control)]);
    assert!(player.game.boss_movie.is_some());
    assert_eq!(player.game.music.as_deref(), Some("1トキメキ"));
    // 1bosskaiten1: 8 frames at 12 a second.
    player.until(SECOND / 3, &[], |_| false);
    assert!(player.game.boss_movie.is_some(), "it plays on");
    player.shoot("boss-movie");
    assert!(player.until(SECOND, &[], |g| g.boss_movie.is_none()));
    assert!(!boss_movie(&player.game), "then the flow goes on");
}

mod screens;

mod extras;

mod endings;

mod text;
