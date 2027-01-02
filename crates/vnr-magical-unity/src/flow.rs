//! The game's flow, as `M-UNITY.sdll` runs it: `Game_Run` (`0x10006850`),
//! `Stage_Run` (`0x10004930`) and the quiz battles, without drawing or
//! sound (FORMATS.md, "Flow", "Stage tables", "The quiz in play",
//! "Endings").
//!
//! [`Flow`] is a machine the player drives: [`Flow::next`] takes the
//! [`Reply`] to the last [`Request`] and returns the next one. Requests say
//! what to show or play; replies say how it ended and how many milliseconds
//! it took. The stage clock is the original's wall clock, so every reply's
//! time is spent from it, and the flow checks it where the original does:
//! in timed scenes, boss movies and questions (`Stage_TickTimers`,
//! `0x10003f80`, then a test of the stage clock).

use overflow_mainsystem::GameModule;
use overflow_mainsystem::stages::{Battle, Command, Scene, Stage};

use crate::quiz::{Asked, Draw, MsvcRand};

/// Lives at a new game and after a continue, and the most a player can have.
pub const LIVES: u32 = 5;

/// A scene line lasts at least this long, counted from its start
/// (`Stage_PlayScene`, `0x10004420`).
pub const LINE_MS: u32 = 1000;

/// The enemy's "hurry" voice plays once the question clock shows less than
/// 6 seconds, that is with this many milliseconds left.
pub const HURRY_MS: u32 = 5000;

/// The `Game_Run` states.
pub mod state {
    pub const LOGO: u32 = 1;
    pub const TITLE: u32 = 2;
    pub const CONTINUE: u32 = 3;
    pub const GAME_OVER: u32 = 4;
    pub const QUIT: u32 = 5;
    pub const NEW_GAME: u32 = 6;
    /// Stage `n` is state `STAGE_1 + n - 1`.
    pub const STAGE_1: u32 = 7;
    pub const STAGE_5: u32 = 11;
    pub const STAFF_ROLL: u32 = 12;
    pub const NEXT_STAGE: u32 = 13;
}

/// The command codes kept as the last transition (`Stage + 0x4c`):
/// `Stage_PlayScene` passes 2 for every scene.
mod code {
    pub const SCENE: u32 = 2;
    pub const BATTLE: u32 = 4;
    pub const BOSS_MOVIE: u32 = 6;
}

/// Where a scene comes from in its stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneRef {
    /// The scene of command `n`.
    Command(usize),
    /// The stage's time-over scene.
    TimeOver,
}

/// What the flow asks the player to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// `Game_Logo`: `LOGO.CGD` for 3 s or until a click. Reply: elapsed.
    Logo,
    /// The title screen. Reply: [`Reply::Start`] or [`Reply::Quit`] (a quit
    /// the player confirmed).
    Title,
    /// The continue screen. Reply: [`Reply::Continue`].
    Continue,
    /// `GAMEOVER.CGD` until a click. Reply: elapsed.
    GameOver,
    /// `Game_StaffRoll` with `Fin<ending>`. Reply: elapsed.
    StaffRoll { ending: u32 },
    /// The game is over; the flow asks this again whatever the reply.
    Quit,
    /// Stage `stage` (1 … 5) begins: its background (`Stage::background`)
    /// and the HUD. Reply: elapsed.
    StageBegin { stage: usize },
    /// Code 1: the stage's music (the stage clock starts). Reply: elapsed.
    Music { name: String },
    /// Code 5: fade the music out (500 ms), fade the screen to black if
    /// `fade_screen` (`Stage_FadeMovieLayer`: anything shown since the
    /// stage began or the last fade), then play `MOVIE\<name>.avi` full
    /// screen. Reply: elapsed.
    Movie { name: String, fade_screen: bool },
    /// Code 6: the boss movie of command `command`, centred in front of
    /// everything but the time-over sign (z 100), with its sound. Stop it
    /// after `cut_ms` if it lasts that long (the stage clock ran out).
    /// Reply: elapsed.
    BossMovie { command: usize, cut_ms: u32 },
    /// Code 7: fade the music out (and the screen if `fade_screen`), then
    /// play the voice and wait for it. Reply: elapsed.
    Voice { name: String, fade_screen: bool },
    /// A scene comes in (`Stage_PlayScene`): its sprite, background and
    /// frame through the 1 s mask wipe (`FUN_100033c0`), `ALPMASK/0014`
    /// when `again` (the last transition was a scene's) else `0030`. The
    /// wipe's time is the stage clock's. Reply: elapsed.
    SceneBegin { scene: SceneRef, again: bool },
    /// Show line `line` of a scene (after [`Request::SceneBegin`]) and play
    /// its voice; stop the voice after `cut_ms` if
    /// given (the stage clock ran out). Reply: how long the voice played
    /// (0 without one).
    Line {
        scene: SceneRef,
        line: usize,
        cut_ms: Option<u32>,
    },
    /// The rest of a line's [`LINE_MS`] after its voice: wait `ms`, or stop
    /// after `cut_ms`. Reply: elapsed.
    Rest { ms: u32, cut_ms: u32 },
    /// Code 4: the enemy of command `command` appears: its `MANP` and
    /// shadow, its sound, the 1 s mask wipe (`ALPMASK/0014` when `again`,
    /// the last transition was a battle's, else `0030`), its sequence 0
    /// until it rests, then its "appears" voice, waited for. Reply:
    /// elapsed.
    BattleBegin { command: usize, again: bool },
    /// A question: `asked.order` says which answer each plate shows. The
    /// question clock is `question_ms`; the stage clock has `stage_ms`
    /// left; the "hurry" voice plays `HURRY_MS` before the question clock
    /// ends. Reply: [`Reply::Answer`].
    Ask {
        command: usize,
        asked: Asked,
        question_ms: u32,
        stage_ms: u32,
    },
    /// The answer's outcome: on a right one the enemy is hit (○, SE 001,
    /// its "hit" voice, sequence 3); on a wrong one or a question's
    /// time-out the player is (×, the battle's sound, its "player hit"
    /// voice, sequence 2). Once the voice ends, back to sequence 1 while
    /// both sides have lives and hit points left. Reply: elapsed.
    Hit { command: usize, right: bool },
    /// The player is out of lives: the music fades (1000 ms) and the
    /// enemy's "player out of lives" voice plays. Reply: elapsed.
    BattleLost { command: usize },
    /// The enemy is beaten: sequence 4 at its next rest, then its
    /// "defeated" sound and voice if it has that voice. Reply: elapsed.
    BattleWon { command: usize },
    /// `Stage_TimeOver` with the stage lost: `timeover.CHR`, the music fades
    /// (1000 ms), one second. Reply: elapsed.
    TimeOver,
    /// The stage ends (`Stage_End`): won or lost. `time_over` when its
    /// time-over scene played (`Stage_TimeOver`: the music fades 500 ms
    /// and the screen fades), `fade_screen` when `Game_Run` fades the
    /// screen after the stage (stage 4 won, stage 5); the music stops.
    /// Reply: elapsed.
    StageEnd {
        stage: usize,
        won: bool,
        time_over: bool,
        fade_screen: bool,
    },
}

/// The player's answer to a [`Request`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// The request took this many milliseconds.
    Elapsed(u32),
    /// Title: start a new game.
    Start,
    /// Title: quit (confirmed).
    Quit,
    /// Continue screen: yes or no.
    Continue(bool),
    /// A plate picked (0 … 3) after `ms`, or none: the question ran out.
    Answer { pick: Option<usize>, ms: u32 },
}

/// How a scene is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Code 2: the stage clock runs and may end it.
    Timed,
    /// Code 3.
    Untimed,
    /// The time-over scene.
    TimeOver,
}

/// Where the flow is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pos {
    /// A `Game_Run` state.
    Game(u32),
    /// The stage's next command.
    Command,
    /// A scene's wipe.
    SceneBegin { scene: SceneRef, kind: Kind },
    /// A line of a scene.
    Line {
        scene: SceneRef,
        kind: Kind,
        line: usize,
    },
    /// The rest of a line after its voice.
    Rest {
        scene: SceneRef,
        kind: Kind,
        line: usize,
        ms: u32,
    },
    /// The top of a battle's loop.
    Battle,
    /// The outcome of an answer.
    Hit { right: bool },
    /// `Stage_TimeOver`.
    TimeOver,
    /// After the time-over scene.
    AfterTimeOverScene,
    /// `Stage_Run` returned this state.
    Return { next: u32, time_over: bool },
}

/// What the last request waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    /// Only its time: then go on at `Pos`.
    Elapsed(Pos),
    Title,
    Continue,
    Quit,
    BossMovie,
    Line {
        scene: SceneRef,
        kind: Kind,
        line: usize,
    },
    Rest {
        scene: SceneRef,
        kind: Kind,
        line: usize,
    },
    Ask(Asked),
}

/// What a stage begins with: the state VNRevival saves, from which the
/// stage is played again (the original has no saves).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resume {
    /// 1 … 5.
    pub stage: usize,
    pub lives: u32,
    pub clear_flags: u32,
    /// `rand`'s state.
    pub rand: u32,
    /// The drawn-question flags and the next question.
    pub asked: Vec<bool>,
    pub current: usize,
}

/// The game's flow and state.
#[derive(Debug, Clone)]
pub struct Flow {
    module: GameModule,
    rand: MsvcRand,
    draw: Draw,
    pos: Pos,
    pending: Pending,
    /// `Game_Run`'s state when the last request was made.
    state: u32,
    /// The stage last begun (0 after a new game or a continue of stage 1).
    stage: usize,
    lives: u32,
    clear_flags: u32,
    /// The command index `Stage_Run` moves on (the running command is
    /// `pc - 1`).
    pc: usize,
    /// Stage clock, milliseconds left; `None` when stopped.
    clock: Option<u32>,
    /// The running battle's command and the enemy's hit points.
    battle: Option<(usize, u32)>,
    /// The last transition (`Stage + 0x4c`): the code of the last scene
    /// (2), battle (4) or boss movie (6) since the stage began or the
    /// screen last faded, else 0.
    transition: u32,
    /// The state the running stage began with.
    begun: Option<Resume>,
    warned: bool,
}

impl Flow {
    /// The flow of `module` with a quiz of `questions` questions, `rand`
    /// seeded with `seed` (the original uses `GetTickCount`).
    pub fn new(module: GameModule, questions: usize, seed: u32) -> Self {
        Self {
            module,
            rand: MsvcRand::new(seed),
            draw: Draw::new(questions.max(1)),
            pos: Pos::Game(state::LOGO),
            pending: Pending::Elapsed(Pos::Game(state::LOGO)),
            state: state::LOGO,
            stage: 0,
            lives: LIVES,
            clear_flags: 0,
            pc: 0,
            clock: None,
            battle: None,
            transition: 0,
            begun: None,
            warned: false,
        }
    }

    /// The flow of `module` at the start of a saved stage: its
    /// [`Request::StageBegin`] comes first. An error when the save is not
    /// of this game.
    pub fn resume(module: GameModule, questions: usize, resume: &Resume) -> Result<Self, String> {
        if !(1..=module.stages.len()).contains(&resume.stage) {
            return Err(format!("there is no stage {}", resume.stage));
        }
        let mut flow = Self::new(module, questions, resume.rand);
        if !flow.draw.restore(resume.asked.clone(), resume.current) {
            return Err(format!(
                "the save is for a quiz of {} questions, this one has {questions}",
                resume.asked.len()
            ));
        }
        flow.lives = resume.lives.min(LIVES);
        flow.clear_flags = resume.clear_flags;
        let at = Pos::Game(state::STAGE_1 + resume.stage as u32 - 1);
        flow.pos = at;
        flow.pending = Pending::Elapsed(at);
        Ok(flow)
    }

    /// Puts in the same stage tables with other texts (a translation).
    pub fn set_module(&mut self, module: GameModule) {
        self.module = module;
    }

    /// The state the running stage began with; `None` out of a stage.
    pub fn begun(&self) -> Option<&Resume> {
        self.begun.as_ref()
    }

    /// The stage tables.
    pub fn module(&self) -> &GameModule {
        &self.module
    }

    /// `Game_Run`'s state.
    pub fn state(&self) -> u32 {
        self.state
    }

    /// The stage last begun, 1 … 5 (0 before the first).
    pub fn stage(&self) -> usize {
        self.stage
    }

    /// Lives left.
    pub fn lives(&self) -> u32 {
        self.lives
    }

    /// Bits 0, 1, 2: stages 1, 2, 4 won without their time-over.
    pub fn clear_flags(&self) -> u32 {
        self.clear_flags
    }

    /// The staff roll's ending, 1 … 8.
    pub fn ending(&self) -> u32 {
        (self.clear_flags ^ 4) + 1
    }

    /// Milliseconds left on the stage clock, `None` when it is stopped.
    pub fn clock_ms(&self) -> Option<u32> {
        self.clock
    }

    /// The stage clock as the HUD shows it, in seconds.
    pub fn clock_seconds(&self) -> Option<u32> {
        self.clock.map(|ms| ms.div_ceil(1000))
    }

    /// The running battle's command and the enemy's hit points left.
    pub fn battle(&self) -> Option<(usize, u32)> {
        self.battle
    }

    /// The command running, if a stage is.
    pub fn command(&self) -> Option<usize> {
        self.pc.checked_sub(1)
    }

    /// The scene of `scene` in the stage being played.
    pub fn scene(&self, scene: SceneRef) -> Option<&Scene> {
        let stage = self.current_stage()?;
        match scene {
            SceneRef::Command(i) => match stage.commands.get(i)? {
                Command::Scene { scene, .. } => Some(scene),
                _ => None,
            },
            SceneRef::TimeOver => stage.time_over_scene.as_ref(),
        }
    }

    /// The battle of command `command` in the stage being played.
    pub fn battle_of(&self, command: usize) -> Option<&Battle> {
        match self.current_stage()?.commands.get(command)? {
            Command::Battle(b) => Some(b),
            _ => None,
        }
    }

    fn current_stage(&self) -> Option<&Stage> {
        self.stage
            .checked_sub(1)
            .and_then(|i| self.module.stages.get(i))
    }

    /// Takes the reply to the last request and returns the next request.
    /// The first call's reply is ignored (give `Reply::Elapsed(0)`).
    pub fn next(&mut self, reply: Reply) -> Request {
        self.take(reply);
        loop {
            if let Some(request) = self.step() {
                return request;
            }
        }
    }

    fn warn(&mut self, what: &str) {
        if !self.warned {
            eprintln!("マジカル★ユニティー: {what}");
            self.warned = true;
        }
    }

    /// Time passes on the stage clock.
    fn spend(&mut self, ms: u32) {
        if let Some(left) = &mut self.clock {
            *left = left.saturating_sub(ms);
        }
    }

    /// `Stage + 0x8c < 1`: the stage clock ran out or is stopped.
    fn expired(&self) -> bool {
        self.clock.is_none_or(|left| left == 0)
    }

    /// How long until a check finds the stage clock out.
    fn cut(&self) -> u32 {
        self.clock.unwrap_or(0)
    }

    fn elapsed(&mut self, reply: Reply) -> u32 {
        match reply {
            Reply::Elapsed(ms) => ms,
            Reply::Answer { ms, .. } => ms,
            other => {
                self.warn(&format!("unexpected reply {other:?}"));
                0
            }
        }
    }

    fn take(&mut self, reply: Reply) {
        match self.pending {
            Pending::Elapsed(pos) => {
                let ms = self.elapsed(reply);
                self.spend(ms);
                self.pos = pos;
            }
            Pending::Title => {
                self.pos = Pos::Game(match reply {
                    Reply::Quit => state::QUIT,
                    Reply::Start => state::NEW_GAME,
                    other => {
                        self.warn(&format!("unexpected reply {other:?} to the title"));
                        state::NEW_GAME
                    }
                });
            }
            Pending::Continue => {
                self.pos = Pos::Game(match reply {
                    Reply::Continue(true) => state::NEXT_STAGE,
                    Reply::Continue(false) => state::GAME_OVER,
                    other => {
                        self.warn(&format!("unexpected reply {other:?} to the continue"));
                        state::GAME_OVER
                    }
                });
            }
            Pending::Quit => self.pos = Pos::Game(state::QUIT),
            Pending::BossMovie => {
                let ms = self.elapsed(reply);
                self.spend(ms);
                self.pos = if self.expired() {
                    Pos::TimeOver
                } else {
                    Pos::Command
                };
            }
            Pending::Line { scene, kind, line } => {
                let voice = self.elapsed(reply);
                self.spend(voice);
                if kind == Kind::Timed && self.expired() {
                    self.pos = self.scene_done(kind, true);
                } else if voice < LINE_MS {
                    // The rest of the line checks the clock whatever the
                    // scene: stopped, it ends the scene at once.
                    self.pos = if self.expired() {
                        self.scene_done(kind, true)
                    } else {
                        Pos::Rest {
                            scene,
                            kind,
                            line,
                            ms: LINE_MS - voice,
                        }
                    };
                } else {
                    self.pos = Pos::Line {
                        scene,
                        kind,
                        line: line + 1,
                    };
                }
            }
            Pending::Rest { scene, kind, line } => {
                let ms = self.elapsed(reply);
                self.spend(ms);
                self.pos = if self.expired() {
                    self.scene_done(kind, true)
                } else {
                    Pos::Line {
                        scene,
                        kind,
                        line: line + 1,
                    }
                };
            }
            Pending::Ask(asked) => {
                let (pick, ms) = match reply {
                    Reply::Answer { pick, ms } => (pick, ms),
                    other => {
                        self.warn(&format!("unexpected reply {other:?} to a question"));
                        (None, u32::MAX)
                    }
                };
                let Some((command, hp)) = self.battle else {
                    self.pos = Pos::Command;
                    return;
                };
                let question_ms = self
                    .battle_of(command)
                    .map_or(0, |b| b.seconds_per_question * 1000);
                let limit = question_ms.min(self.cut());
                let (right, spent) = match pick {
                    Some(plate) if ms < limit => (asked.is_right(plate), ms),
                    _ => (false, limit),
                };
                self.spend(spent);
                if right {
                    self.battle = Some((command, hp.saturating_sub(1)));
                    self.pos = Pos::Hit { right: true };
                } else if self.expired() {
                    // The stage clock ended the question: no life lost.
                    self.pos = Pos::TimeOver;
                } else {
                    self.lives = self.lives.saturating_sub(1);
                    self.pos = Pos::Hit { right: false };
                }
            }
        }
    }

    /// Where a scene goes once it ends (`aborted`: the clock cut it).
    fn scene_done(&self, kind: Kind, aborted: bool) -> Pos {
        match kind {
            Kind::Timed if aborted => Pos::TimeOver,
            Kind::Timed | Kind::Untimed => Pos::Command,
            Kind::TimeOver => Pos::AfterTimeOverScene,
        }
    }

    /// Moves on from `self.pos`: a request to make, or `None` when the flow
    /// only moved.
    fn step(&mut self) -> Option<Request> {
        match self.pos {
            Pos::Game(s) => self.game(s),
            Pos::Command => self.run_command(),
            Pos::SceneBegin { scene, kind } => {
                let again = self.transition == code::SCENE;
                self.transition = code::SCENE;
                self.pending = Pending::Elapsed(Pos::Line {
                    scene,
                    kind,
                    line: 0,
                });
                Some(Request::SceneBegin { scene, again })
            }
            Pos::Line { scene, kind, line } => {
                let lines = self.scene(scene).map_or(0, |s| s.lines.len());
                if line >= lines {
                    self.pos = self.scene_done(kind, false);
                    return None;
                }
                let cut_ms = (kind == Kind::Timed).then(|| self.cut());
                self.pending = Pending::Line { scene, kind, line };
                Some(Request::Line {
                    scene,
                    line,
                    cut_ms,
                })
            }
            Pos::Rest {
                scene,
                kind,
                line,
                ms,
            } => {
                self.pending = Pending::Rest { scene, kind, line };
                Some(Request::Rest {
                    ms,
                    cut_ms: self.cut(),
                })
            }
            Pos::Battle => self.battle_step(),
            Pos::Hit { right } => {
                let command = self.battle.map_or(0, |(c, _)| c);
                self.pending = Pending::Elapsed(Pos::Battle);
                Some(Request::Hit { command, right })
            }
            Pos::TimeOver => {
                // `Stage_TimeOver`: the command the table names plays the
                // time-over scene; anything else loses the stage.
                let named = self.current_stage().and_then(|s| s.time_over_command);
                if named.is_some() && named == self.command() {
                    self.clock = None;
                    self.battle = None;
                    self.pos = Pos::SceneBegin {
                        scene: SceneRef::TimeOver,
                        kind: Kind::TimeOver,
                    };
                    return None;
                }
                Some(self.time_over_lost())
            }
            Pos::AfterTimeOverScene => {
                if self.stage == 3 {
                    return Some(self.time_over_lost());
                }
                // The music fades and the screen with it.
                self.transition = 0;
                self.pos = Pos::Return {
                    next: state::NEXT_STAGE,
                    time_over: true,
                };
                None
            }
            Pos::Return { next, time_over } => {
                // `Game_Run` after `Stage_Run`: stage 4 won and stage 5 fade
                // the screen (`Stage_FadeMovieLayer`); every stage stops its
                // music and closes (`Stage_End`).
                let won = next == state::NEXT_STAGE;
                let fade_screen = (self.stage == 4 && won) || self.stage == 5;
                self.battle = None;
                self.clock = None;
                self.pending = Pending::Elapsed(Pos::Game(next));
                Some(Request::StageEnd {
                    stage: self.stage,
                    won,
                    time_over,
                    fade_screen,
                })
            }
        }
    }

    fn time_over_lost(&mut self) -> Request {
        self.clock = None;
        self.battle = None;
        self.pending = Pending::Elapsed(Pos::Return {
            next: state::CONTINUE,
            time_over: false,
        });
        Request::TimeOver
    }

    /// One `Game_Run` state.
    fn game(&mut self, s: u32) -> Option<Request> {
        self.state = s;
        if !(state::STAGE_1..=state::STAGE_5).contains(&s) {
            self.begun = None;
        }
        match s {
            state::LOGO => {
                self.pending = Pending::Elapsed(Pos::Game(state::TITLE));
                Some(Request::Logo)
            }
            state::TITLE => {
                self.pending = Pending::Title;
                Some(Request::Title)
            }
            state::CONTINUE => {
                // `Stage_NewGame`, then the stage number goes back one.
                self.new_game();
                self.stage = self.stage.saturating_sub(1);
                self.pending = Pending::Continue;
                Some(Request::Continue)
            }
            state::GAME_OVER => {
                self.pending = Pending::Elapsed(Pos::Game(state::TITLE));
                Some(Request::GameOver)
            }
            state::QUIT => {
                self.pending = Pending::Quit;
                Some(Request::Quit)
            }
            state::NEW_GAME => {
                self.clear_flags = 0;
                self.new_game();
                self.stage = 0;
                self.pos = Pos::Game(state::STAGE_1);
                None
            }
            state::STAGE_1..=state::STAGE_5 => {
                // `Stage_Begin`: every clock stopped, no boss movie.
                self.stage = (s - state::STAGE_1) as usize + 1;
                self.pc = 0;
                self.clock = None;
                self.battle = None;
                self.transition = 0;
                self.begun = Some(Resume {
                    stage: self.stage,
                    lives: self.lives,
                    clear_flags: self.clear_flags,
                    rand: self.rand.state(),
                    asked: self.draw.asked().to_vec(),
                    current: self.draw.current(),
                });
                self.pending = Pending::Elapsed(Pos::Command);
                Some(Request::StageBegin { stage: self.stage })
            }
            state::STAFF_ROLL => {
                self.pending = Pending::Elapsed(Pos::Game(state::LOGO));
                Some(Request::StaffRoll {
                    ending: self.ending(),
                })
            }
            state::NEXT_STAGE => {
                self.pos = Pos::Game(if self.stage < 5 {
                    state::STAGE_1 + self.stage as u32
                } else {
                    state::STAFF_ROLL
                });
                None
            }
            _ => {
                self.warn(&format!("unknown state {s}"));
                self.pos = Pos::Game(state::TITLE);
                None
            }
        }
    }

    /// `Stage_NewGame`: lives back to 5, the drawn-question flags cleared,
    /// the first question drawn.
    fn new_game(&mut self) {
        self.lives = LIVES;
        self.draw.new_game(&mut self.rand);
    }

    /// `Game_SetClearFlag`: stages 1, 2 and 4 set bits 0, 1 and 2.
    fn set_clear_flag(&mut self) {
        self.clear_flags |= match self.stage {
            1 => 1,
            2 => 2,
            4 => 4,
            _ => 0,
        };
    }

    /// The next command of `Stage_Run`.
    fn run_command(&mut self) -> Option<Request> {
        let Some(command) = self
            .current_stage()
            .and_then(|s| s.commands.get(self.pc))
            .cloned()
        else {
            // Every command ran: the stage is won.
            self.set_clear_flag();
            self.pos = Pos::Return {
                next: state::NEXT_STAGE,
                time_over: false,
            };
            return None;
        };
        let index = self.pc;
        self.pc += 1;
        match command {
            Command::Music { name, seconds } => {
                self.clock = Some(seconds * 1000);
                self.pending = Pending::Elapsed(Pos::Command);
                Some(Request::Music { name })
            }
            Command::Scene { timed, .. } => {
                if !timed {
                    self.clock = None;
                }
                self.pos = Pos::SceneBegin {
                    scene: SceneRef::Command(index),
                    kind: if timed { Kind::Timed } else { Kind::Untimed },
                };
                None
            }
            Command::Battle(battle) => {
                self.battle = Some((index, battle.hit_points));
                let again = self.transition == code::BATTLE;
                self.transition = code::BATTLE;
                self.pending = Pending::Elapsed(Pos::Battle);
                Some(Request::BattleBegin {
                    command: index,
                    again,
                })
            }
            Command::Movie(name) => {
                let fade_screen = std::mem::take(&mut self.transition) != 0;
                self.pending = Pending::Elapsed(Pos::Command);
                Some(Request::Movie { name, fade_screen })
            }
            Command::BossMovie { .. } => {
                self.transition = code::BOSS_MOVIE;
                self.pending = Pending::BossMovie;
                Some(Request::BossMovie {
                    command: index,
                    cut_ms: self.cut(),
                })
            }
            Command::Voice(name) => {
                let fade_screen = std::mem::take(&mut self.transition) != 0;
                self.pending = Pending::Elapsed(Pos::Command);
                Some(Request::Voice { name, fade_screen })
            }
        }
    }

    /// The top of the battle loop in `Stage_Run`, then `Quiz_Run`.
    fn battle_step(&mut self) -> Option<Request> {
        let Some((command, hp)) = self.battle else {
            self.pos = Pos::Command;
            return None;
        };
        if hp == 0 {
            self.lives = (self.lives + 1).min(LIVES);
            self.battle = None;
            self.pending = Pending::Elapsed(Pos::Command);
            return Some(Request::BattleWon { command });
        }
        if self.lives == 0 {
            self.battle = None;
            self.pending = Pending::Elapsed(Pos::Return {
                next: state::CONTINUE,
                time_over: false,
            });
            return Some(Request::BattleLost { command });
        }
        let asked = self.draw.ask(&mut self.rand);
        if self.expired() {
            // `Quiz_Run`'s first tick finds the stage clock out.
            self.pos = Pos::TimeOver;
            return None;
        }
        let question_ms = self
            .battle_of(command)
            .map_or(0, |b| b.seconds_per_question * 1000);
        self.pending = Pending::Ask(asked);
        Some(Request::Ask {
            command,
            asked,
            question_ms,
            stage_ms: self.cut(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overflow_mainsystem::stages::Line;

    fn line() -> Line {
        Line {
            speaker: "A".into(),
            text: "t".into(),
            speaker_address: 0,
            text_address: 0,
            voice: Some("v".into()),
            lip_sync: false,
            sound: None,
        }
    }

    fn scene(lines: usize) -> Scene {
        Scene {
            sprite: None,
            background: None,
            lines: (0..lines).map(|_| line()).collect(),
        }
    }

    fn battle(hit_points: u32, seconds_per_question: u32) -> Command {
        Command::Battle(Battle {
            enemy: "e".into(),
            shadow: -1,
            shadow_x: 0,
            shadow_y: 0,
            hit_points,
            seconds_per_question,
            voices: Default::default(),
            sounds: [None; 3],
        })
    }

    /// Five stages shaped like the game's: music, a timed scene, eight
    /// battles, a boss movie, the boss (command [`BOSS`], whose time-over has
    /// its scene), an untimed scene, a movie; stage 5 a voice and an untimed
    /// scene.
    fn synthetic() -> GameModule {
        let mut stages: Vec<Stage> = (1..=4)
            .map(|n| {
                let mut commands = vec![
                    Command::Music {
                        name: "m".into(),
                        seconds: 240,
                    },
                    Command::Scene {
                        timed: true,
                        scene: scene(2),
                    },
                ];
                commands.extend((0..8).map(|_| battle(2, 15)));
                commands.push(Command::BossMovie {
                    name: "b".into(),
                    sound: None,
                });
                commands.push(battle(4, if n == 4 { 10 } else { 15 }));
                commands.push(Command::Scene {
                    timed: false,
                    scene: scene(2),
                });
                commands.push(Command::Movie(format!("stage{n}")));
                Stage {
                    background: Some(n.to_string()),
                    commands,
                    time_over_command: Some(BOSS),
                    time_over_scene: Some(scene(2)),
                }
            })
            .collect();
        stages.push(Stage {
            background: None,
            commands: vec![
                Command::Voice("000".into()),
                Command::Scene {
                    timed: false,
                    scene: scene(2),
                },
            ],
            time_over_command: None,
            time_over_scene: None,
        });
        GameModule { stages }
    }

    /// The boss's command in [`synthetic`] stages; the untimed scene follows.
    const BOSS: usize = 11;

    /// How a test player plays a stage.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Plan {
        /// Every answer right at once.
        Win,
        /// Slow right answers, then the stage clock runs out during the
        /// command whose time-over has its scene.
        TimeOver,
        /// Every answer wrong.
        Lose,
        /// The first enemy's entrance outlasts the stage clock.
        Stall,
    }

    /// Plays from the logo until `Request::Quit` (or `limit` requests):
    /// `plan` per stage, `continues` answers the continue screens, and the
    /// title quits after one game. Returns every request.
    fn play(
        flow: &mut Flow,
        plan: impl Fn(usize) -> Plan,
        mut continues: impl FnMut() -> bool,
    ) -> Vec<Request> {
        let mut log = Vec::new();
        let mut reply = Reply::Elapsed(0);
        let mut games = 0;
        for _ in 0..100_000 {
            let request = flow.next(reply);
            log.push(request.clone());
            reply = match &request {
                Request::Quit => return log,
                Request::Title => {
                    games += 1;
                    if games > 1 { Reply::Quit } else { Reply::Start }
                }
                Request::Continue => Reply::Continue(continues()),
                Request::Line { cut_ms, .. } => {
                    Reply::Elapsed(cut_ms.map_or(1500, |c| c.min(1500)))
                }
                Request::Rest { ms, cut_ms } => Reply::Elapsed((*ms).min(*cut_ms)),
                Request::BattleBegin { .. } if plan(flow.stage()) == Plan::Stall => {
                    Reply::Elapsed(u32::MAX)
                }
                Request::Ask {
                    command,
                    asked,
                    question_ms,
                    stage_ms,
                } => {
                    let right = asked.right_plate();
                    let wrong = (right + 1) % 4;
                    let hp = flow.battle().map_or(0, |(_, hp)| hp);
                    match plan(flow.stage()) {
                        Plan::Win | Plan::Stall => Reply::Answer {
                            pick: Some(right),
                            ms: 0,
                        },
                        Plan::Lose => Reply::Answer {
                            pick: Some(wrong),
                            ms: 0,
                        },
                        Plan::TimeOver => {
                            let named = flow
                                .module()
                                .stages
                                .get(flow.stage() - 1)
                                .and_then(|s| s.time_over_command);
                            if named == Some(*command) {
                                if stage_ms <= question_ms {
                                    Reply::Answer {
                                        pick: None,
                                        ms: *stage_ms,
                                    }
                                } else if hp > 1 {
                                    Reply::Answer {
                                        pick: Some(right),
                                        ms: question_ms - 1,
                                    }
                                } else {
                                    Reply::Answer {
                                        pick: Some(wrong),
                                        ms: question_ms - 1,
                                    }
                                }
                            } else {
                                let spare = stage_ms.saturating_sub(50_000);
                                Reply::Answer {
                                    pick: Some(right),
                                    ms: spare.min(question_ms - 1),
                                }
                            }
                        }
                    }
                }
                _ => Reply::Elapsed(0),
            };
        }
        panic!(
            "no end after 100 000 requests: {:?}",
            &log[log.len() - 20..]
        );
    }

    fn stage_ends(log: &[Request]) -> Vec<(usize, bool, bool)> {
        log.iter()
            .filter_map(|r| match r {
                Request::StageEnd {
                    stage,
                    won,
                    time_over,
                    ..
                } => Some((*stage, *won, *time_over)),
                _ => None,
            })
            .collect()
    }

    fn endings(log: &[Request]) -> Vec<u32> {
        log.iter()
            .filter_map(|r| match r {
                Request::StaffRoll { ending } => Some(*ending),
                _ => None,
            })
            .collect()
    }

    /// Every set of clear bits gives its own ending, each played from a new
    /// game to the staff roll.
    fn every_ending_in(module: &GameModule, questions: usize) {
        let mut seen = Vec::new();
        for bits in 0..8u32 {
            let won = |stage: usize| match stage {
                1 => bits & 1 != 0,
                2 => bits & 2 != 0,
                4 => bits & 4 != 0,
                _ => true,
            };
            let mut flow = Flow::new(module.clone(), questions, 0x1234 + bits);
            let log = play(
                &mut flow,
                |s| if won(s) { Plan::Win } else { Plan::TimeOver },
                || panic!("no stage should be lost"),
            );
            let ends = stage_ends(&log);
            let expected: Vec<_> = (1..=5).map(|s| (s, true, !won(s))).collect();
            assert_eq!(ends, expected, "clear bits {bits:03b}");
            assert_eq!(flow.clear_flags(), bits);
            assert_eq!(endings(&log), [(bits ^ 4) + 1]);
            // A stage won by its time-over skips what follows the boss.
            for s in [1, 2, 4] {
                let movie = format!("stage{s}");
                let played = log
                    .iter()
                    .any(|r| matches!(r, Request::Movie { name, .. } if name.eq_ignore_ascii_case(&movie)));
                let has_movie = module.stages[s - 1]
                    .commands
                    .iter()
                    .any(|c| matches!(c, Command::Movie(n) if n.eq_ignore_ascii_case(&movie)));
                assert_eq!(played, has_movie && won(s), "stage {s}, bits {bits:03b}");
            }
            seen.push((bits ^ 4) + 1);
        }
        seen.sort();
        assert_eq!(seen, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn every_ending_is_reached() {
        every_ending_in(&synthetic(), 499);
    }

    /// The same on the game's own stage tables.
    #[test]
    fn every_ending_is_reached_in_the_game() {
        let Some(dir) = std::env::var_os("MAGICAL_UNITY_GAME_DIR") else {
            eprintln!("MAGICAL_UNITY_GAME_DIR not set, skipping");
            return;
        };
        let path =
            vnr_core::resolve_ci(std::path::Path::new(&dir), crate::MODULE).expect("no module");
        let module = GameModule::read(&std::fs::read(path).unwrap()).unwrap();
        every_ending_in(&module, 499);
    }

    #[test]
    fn stage_3_is_lost_at_its_time_over_then_continued() {
        let mut flow = Flow::new(synthetic(), 499, 1);
        let continues = std::cell::Cell::new(0);
        let log = play(
            &mut flow,
            |s| match s {
                3 if continues.get() == 0 => Plan::TimeOver,
                _ => Plan::Win,
            },
            || {
                continues.set(continues.get() + 1);
                true
            },
        );
        assert_eq!(continues.get(), 1);
        let ends = stage_ends(&log);
        assert_eq!(ends[2], (3, false, false));
        // Time-over scene lines, then timeover.CHR.
        let t = log.iter().position(|r| *r == Request::TimeOver).unwrap();
        assert!(matches!(
            log[t - 2],
            Request::Line {
                scene: SceneRef::TimeOver,
                ..
            } | Request::Rest { .. }
        ));
        // The continue plays stage 3 again with five lives.
        let c = log.iter().position(|r| *r == Request::Continue).unwrap();
        assert_eq!(log[c + 1], Request::StageBegin { stage: 3 });
        assert_eq!(flow.lives(), LIVES);
    }

    #[test]
    fn out_of_lives_continues_or_ends_the_game() {
        // Lose stage 2 twice: continue once, then refuse.
        let mut flow = Flow::new(synthetic(), 499, 9);
        let mut answers = vec![false, true];
        let log = play(
            &mut flow,
            |s| if s == 2 { Plan::Lose } else { Plan::Win },
            || answers.pop().unwrap(),
        );
        let lost = log
            .iter()
            .filter(|r| matches!(r, Request::BattleLost { .. }))
            .count();
        assert_eq!(lost, 2);
        let wrong = log
            .iter()
            .filter(|r| matches!(r, Request::Hit { right: false, .. }))
            .count();
        assert_eq!(wrong, 10, "five lives, twice");
        let stages: Vec<usize> = log
            .iter()
            .filter_map(|r| match r {
                Request::StageBegin { stage } => Some(*stage),
                _ => None,
            })
            .collect();
        assert_eq!(stages, [1, 2, 2]);
        let tail: Vec<&Request> = log.iter().rev().take(4).collect();
        assert_eq!(
            tail,
            [
                &Request::Quit,
                &Request::Title,
                &Request::GameOver,
                &Request::Continue
            ]
        );
        assert!(endings(&log).is_empty());
    }

    #[test]
    fn the_clock_running_out_elsewhere_loses_the_stage() {
        let mut flow = Flow::new(synthetic(), 499, 3);
        let lost = std::cell::Cell::new(false);
        let log = play(
            &mut flow,
            |s| {
                if s == 1 && !lost.get() {
                    Plan::Stall
                } else {
                    Plan::Win
                }
            },
            || {
                lost.set(true);
                true
            },
        );
        let ends = stage_ends(&log);
        assert_eq!(ends[0], (1, false, false));
        let t = log.iter().position(|r| *r == Request::TimeOver).unwrap();
        assert!(matches!(
            log[t - 1],
            Request::BattleBegin { command: 2, .. }
        ));
    }

    #[test]
    fn a_timed_scene_is_cut_by_the_clock() {
        let mut flow = Flow::new(synthetic(), 499, 3);
        let mut reply = Reply::Elapsed(0);
        loop {
            match flow.next(reply) {
                Request::Title => reply = Reply::Start,
                Request::Line { cut_ms, .. } => {
                    assert_eq!(cut_ms, Some(240_000));
                    reply = Reply::Elapsed(240_000);
                    break;
                }
                _ => reply = Reply::Elapsed(0),
            }
        }
        assert_eq!(flow.next(reply), Request::TimeOver);
        assert!(matches!(
            flow.next(Reply::Elapsed(0)),
            Request::StageEnd {
                stage: 1,
                won: false,
                ..
            }
        ));
        assert_eq!(flow.next(Reply::Elapsed(0)), Request::Continue);
    }

    #[test]
    fn a_short_voice_ends_an_untimed_scene() {
        // The rest of a line checks the stopped clock: a voice under a second
        // ends an untimed scene; a longer one goes on to the next line.
        for (voice, lines) in [(500, 1), (1000, 2)] {
            let mut flow = Flow::new(synthetic(), 499, 3);
            let mut reply = Reply::Elapsed(0);
            let mut untimed = 0;
            loop {
                let request = flow.next(reply);
                reply = match request {
                    Request::Title => Reply::Start,
                    Request::Line {
                        scene: SceneRef::Command(i),
                        cut_ms: None,
                        ..
                    } if i == BOSS + 1 => {
                        untimed += 1;
                        Reply::Elapsed(voice)
                    }
                    Request::Line { .. } => Reply::Elapsed(1500),
                    Request::Ask { asked, .. } => Reply::Answer {
                        pick: Some(asked.right_plate()),
                        ms: 0,
                    },
                    Request::Movie { .. } => break,
                    _ => Reply::Elapsed(0),
                };
            }
            assert_eq!(untimed, lines, "voice of {voice} ms");
        }
    }

    #[test]
    fn a_question_running_out_costs_a_life_and_a_win_gives_one_back() {
        let mut flow = Flow::new(synthetic(), 499, 3);
        let mut reply = Reply::Elapsed(0);
        let mut asks = 0;
        let mut seen = Vec::new();
        loop {
            let request = flow.next(reply);
            reply = match request {
                Request::Title => Reply::Start,
                Request::Ask {
                    asked,
                    question_ms,
                    stage_ms,
                    ..
                } => {
                    asks += 1;
                    assert_eq!(question_ms, 15_000);
                    assert!(stage_ms > question_ms);
                    if asks == 1 {
                        // Too late: a pick at the limit is a time-out.
                        Reply::Answer {
                            pick: Some(asked.right_plate()),
                            ms: question_ms,
                        }
                    } else {
                        Reply::Answer {
                            pick: Some(asked.right_plate()),
                            ms: 0,
                        }
                    }
                }
                Request::Hit { right, .. } => {
                    seen.push((right, flow.lives()));
                    Reply::Elapsed(0)
                }
                Request::BattleWon { .. } => break,
                _ => Reply::Elapsed(0),
            };
        }
        assert_eq!(seen, [(false, 4), (true, 4), (true, 4)]);
        // Rests replied at once: only the question's time-out counts.
        assert_eq!(flow.clock_ms(), Some(240_000 - 15_000));
        flow.next(Reply::Elapsed(0));
        assert_eq!(flow.lives(), 5);
    }

    #[test]
    fn questions_follow_the_draw() {
        let mut flow = Flow::new(synthetic(), 499, 77);
        let mut draw = Draw::new(499);
        let mut rand = MsvcRand::new(77);
        draw.new_game(&mut rand);
        let mut reply = Reply::Elapsed(0);
        let mut asked = Vec::new();
        while asked.len() < 20 {
            reply = match flow.next(reply) {
                Request::Title => Reply::Start,
                Request::Ask { asked: a, .. } => {
                    asked.push(a);
                    Reply::Answer {
                        pick: Some(a.right_plate()),
                        ms: 0,
                    }
                }
                _ => Reply::Elapsed(0),
            };
        }
        let expected: Vec<Asked> = (0..20).map(|_| draw.ask(&mut rand)).collect();
        assert_eq!(asked, expected);
    }

    #[test]
    fn the_hud_clock_shows_whole_seconds_rounded_up() {
        let mut flow = Flow::new(synthetic(), 499, 3);
        flow.clock = Some(240_000);
        assert_eq!(flow.clock_seconds(), Some(240));
        flow.clock = Some(239_001);
        assert_eq!(flow.clock_seconds(), Some(240));
        flow.clock = Some(1);
        assert_eq!(flow.clock_seconds(), Some(1));
        flow.clock = Some(0);
        assert_eq!(flow.clock_seconds(), Some(0));
    }

    /// A reply that wins every battle and quits at the title.
    fn winning(request: &Request) -> Reply {
        match request {
            Request::Title => Reply::Quit,
            Request::Ask { asked, .. } => Reply::Answer {
                pick: Some(asked.right_plate()),
                ms: 700,
            },
            Request::Line { .. } => Reply::Elapsed(1200),
            Request::Rest { ms, .. } => Reply::Elapsed(*ms),
            _ => Reply::Elapsed(300),
        }
    }

    #[test]
    fn a_stage_plays_again_from_what_it_began_with() {
        let mut flow = Flow::new(synthetic(), 499, 5);
        let mut reply = Reply::Start;
        assert_eq!(flow.next(Reply::Elapsed(0)), Request::Logo);
        assert_eq!(flow.next(Reply::Elapsed(0)), Request::Title);
        assert_eq!(flow.begun(), None);
        // Stage 1 lost once: its continue clears the draw again.
        let mut lost = false;
        loop {
            let request = flow.next(reply);
            match &request {
                Request::StageBegin { stage: 3 } => break,
                Request::Ask { asked, .. } if flow.stage() == 1 && !lost => {
                    reply = Reply::Answer {
                        pick: Some((asked.right_plate() + 1) % 4),
                        ms: 0,
                    };
                    continue;
                }
                Request::Continue => {
                    lost = true;
                    reply = Reply::Continue(true);
                    continue;
                }
                _ => {}
            }
            reply = winning(&request);
        }
        assert!(lost);
        let saved = flow.begun().cloned().unwrap();
        assert_eq!((saved.stage, saved.lives, saved.clear_flags), (3, 5, 3));
        assert!(saved.asked.iter().any(|&a| a));

        let mut again = Flow::resume(synthetic(), 499, &saved).unwrap();
        assert_eq!(
            again.next(Reply::Elapsed(0)),
            Request::StageBegin { stage: 3 }
        );
        assert_eq!(again.begun(), Some(&saved));
        let mut reply = Reply::Elapsed(0);
        for _ in 0..5_000 {
            let request = flow.next(reply);
            assert_eq!(again.next(reply), request);
            assert_eq!(
                (again.lives(), again.clear_flags()),
                (flow.lives(), flow.clear_flags())
            );
            if request == Request::Quit {
                assert_eq!(again.begun(), None);
                return;
            }
            reply = winning(&request);
        }
        panic!("the game did not end");
    }

    #[test]
    fn a_save_of_another_quiz_or_stage_is_refused() {
        let saved = Resume {
            stage: 2,
            lives: 5,
            clear_flags: 1,
            rand: 1,
            asked: vec![false; 10],
            current: 3,
        };
        assert!(Flow::resume(synthetic(), 10, &saved).is_ok());
        assert!(Flow::resume(synthetic(), 11, &saved).is_err());
        let stage = |stage| Resume {
            stage,
            ..saved.clone()
        };
        assert!(Flow::resume(synthetic(), 10, &stage(0)).is_err());
        assert!(Flow::resume(synthetic(), 10, &stage(6)).is_err());
    }
}
