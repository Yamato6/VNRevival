//! The script machine of `SCRIPT.mod`. Notes in VNTools-rs
//! `overflow-mainsystem/FORMATS.md`, "XML scripts" and "Saves".
//!
//! In the original the scripts run on a thread of their own and a module's
//! function returns once it is done: a `MESSAGE` when it was clicked, a
//! `WIPE` when the transition is over. Here [`Machine::run`] stops with a
//! [`Request`] at every function a module carries out, and
//! [`Machine::answer`] lets the script go on.
//!
//! The machine records the steps of the game as the original does
//! ([`Record`]): the resources that ran, the choices, the calls and
//! returns, and a checkpoint each time a file starts. A save is that list.
//! [`Machine::replay_to`] goes back to a step by running the script again
//! from the last checkpoint with the recorded choices, showing nothing
//! ([`Machine::replaying`], the original's mode `0x8000`).
//!
//! A checkpoint keeps only the locals that changed since the one before
//! (`0x100074f0` compares them with a copy); going back applies every
//! checkpoint up to the step in order (`History_ReplayTo` `0x10004930`).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use overflow_mainsystem::PackGroup;
use overflow_mainsystem::text::{Issue, Translation};
use overflow_mainsystem::xml_save::{Place, Record, Value};
use overflow_mainsystem::xml_script::{
    Message as MessageView, Node, Operator, ResourceView, TOPLADY_RESULTS, Target, ValueKind,
    XmlScript,
};

use crate::Edition;

/// The version of a script that is in no pack; a packed one has its own
/// (`ScriptFile_SetName`).
const VERSION: u32 = 0x0200_0000;
/// The script a game starts from.
pub const START: &str = "START";
/// The script the replay screen runs.
pub const REPLAY: &str = "REPLAY";

/// One step of a compiled script.
#[derive(Debug, Clone)]
enum Op {
    /// A statement other than `IFBLOCK`.
    Run(Node),
    /// Goes to the step unless the condition holds.
    Unless(Node, usize),
    Goto(usize),
}

/// A script file as a flat list of steps. Blocks follow each other: one
/// that ends without a `JUMP` or `RETURN` runs into the next
/// (`0x100130c0`). Statements outside any block (`Block::bare`) take their
/// place among them, in file order.
#[derive(Debug, Clone, Default)]
pub struct Program {
    name: String,
    /// Written into the saves with the name.
    version: u32,
    ops: Vec<Op>,
    labels: HashMap<String, usize>,
    /// Values of each `RESOURCE`, by number.
    resources: HashMap<u16, Node>,
}

impl Program {
    pub fn compile(name: &str, script: &XmlScript) -> Self {
        let mut p = Self {
            version: VERSION,
            name: file_key(name),
            ..Self::default()
        };
        for block in &script.blocks {
            if let Some(label) = &block.label {
                p.labels.entry(label.clone()).or_insert(p.ops.len());
            }
            p.statements(&block.body);
        }
        for node in script.walk() {
            if let Node::Resource { no, .. } = node {
                p.resources.insert(wtol(no) as u16, node.clone());
            }
        }
        p
    }

    fn statements(&mut self, body: &[Node]) {
        for node in body {
            let Node::IfBlock(ifs) = node else {
                self.ops.push(Op::Run(node.clone()));
                continue;
            };
            let mut ends = Vec::new();
            for branch in ifs {
                let test = self.ops.len();
                self.ops.push(Op::Goto(0));
                self.statements(&branch.body);
                ends.push(self.ops.len());
                self.ops.push(Op::Goto(0));
                self.ops[test] = Op::Unless(branch.condition.clone(), self.ops.len());
            }
            let end = self.ops.len();
            for at in ends {
                self.ops[at] = Op::Goto(end);
            }
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    /// Where a label starts; the top of the file without one.
    fn find(&self, label: &str) -> Option<usize> {
        if label.is_empty() {
            Some(0)
        } else {
            self.labels.get(label).copied()
        }
    }

    /// Resource `no` of the file, as the modules read it.
    pub fn resource(&self, no: u16) -> Option<ResourceView<'_>> {
        self.resources.get(&no)?.resource_view()
    }

    /// Value 0 of resource `no`, which says what it is (0 a message, 1
    /// choices).
    fn resource_kind(&self, no: u16) -> Option<i32> {
        let Node::Resource { values, .. } = self.resources.get(&no)? else {
            return None;
        };
        values.first()?.value(ValueKind::Int)?.parse().ok()
    }
}

/// The name a script file goes by: no folder or extension, upper case
/// (`LoadScriptFile` `0x1000fe80`).
pub fn file_key(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let name = match name.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("xml") => stem,
        _ => name,
    };
    name.to_uppercase()
}

/// The scripts of `SCRIPT.cmp` and its patch packs.
#[derive(Debug, Clone, Default)]
pub struct Library {
    programs: HashMap<String, Arc<Program>>,
}

impl Library {
    /// The scripts the engine runs from the pack folder `packs`: a patch
    /// pack's copy (`SCRIPT000.cmp`, …) before the one of `SCRIPT.cmp`.
    pub fn open(packs: &Path) -> Result<Self, String> {
        Self::read(packs, |_, _| {})
    }

    /// The same with the texts of `translation`, and the problems found.
    pub fn open_translated(
        packs: &Path,
        translation: &Translation,
    ) -> Result<(Self, Vec<Issue>), String> {
        let mut issues = Vec::new();
        let library = Self::read(packs, |name, script| {
            issues.extend(translation.apply_xml(name, script).1);
        })?;
        let names = library.programs.keys().map(String::as_str);
        issues.extend(translation.unknown_scripts(names));
        Ok((library, issues))
    }

    fn read(packs: &Path, mut change: impl FnMut(&str, &mut XmlScript)) -> Result<Self, String> {
        let fail = |what: &str, e: &dyn std::fmt::Display| format!("{what}: {e}");
        let shown = packs.display().to_string();
        let mut group = PackGroup::open(packs, "SCRIPT").map_err(|e| fail(&shown, &e))?;
        let names: Vec<String> = group.names().into_iter().map(String::from).collect();
        let mut library = Self::default();
        for name in names {
            let version = group.find(&name).map_or(0, |(_, entry)| entry.reserved);
            let data = (group.read(&name))
                .ok_or_else(|| fail(&name, &"not in the packs"))?
                .map_err(|e| fail(&name, &e))?;
            let mut script = XmlScript::parse(&data).map_err(|e| fail(&name, &e))?;
            change(&name, &mut script);
            let mut program = Program::compile(&name, &script);
            program.version = version;
            library.insert(program);
        }
        Ok(library)
    }

    pub fn add(&mut self, name: &str, script: &XmlScript) {
        self.insert(Program::compile(name, script));
    }

    fn insert(&mut self, program: Program) {
        self.programs
            .insert(program.name.clone(), Arc::new(program));
    }

    pub fn get(&self, name: &str) -> Option<&Arc<Program>> {
        self.programs.get(&file_key(name))
    }

    pub fn len(&self) -> usize {
        self.programs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.programs.is_empty()
    }
}

/// Variables by name.
pub type Variables = BTreeMap<String, Value>;

/// What is kept across games (`SAVE\GLOBAL.DAT`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Globals {
    pub variables: Variables,
    /// The `GSCRIPT` flags of each script file: messages read and choices
    /// taken.
    pub flags: BTreeMap<String, BTreeMap<u16, Value>>,
}

impl Globals {
    pub fn is_set(&self, file: &str, flag: u16) -> bool {
        (self.flags.get(file).and_then(|f| f.get(&flag))).is_some_and(|v| int(v) != Some(0))
    }

    pub fn set(&mut self, file: &str, flag: u16) {
        (self.flags.entry(file.to_string()).or_default()).insert(flag, Value::Int(1));
    }
}

/// A picture name and its suffix (`xml_script::picture_suffix`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub name: String,
    pub suffix: i32,
}

/// A line of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Whether it had been read before; the answer marks it read.
    pub seen: bool,
    /// Text; `U+F8F0 + n` stands for the variable `PlayerName0n`.
    pub text: String,
    /// Row of the name plate picture, negative for none.
    pub name_plate: i32,
    /// Colours of the speaker.
    pub style: i32,
    pub voice: Option<String>,
    /// Played instead of `voice` once the hero has been renamed.
    pub renamed_voice: Option<String>,
    /// Characters whose mouths move with the voice too, as `Graphic.sdll`
    /// numbers them (`ADDVOICEANIMECHAR` before the message).
    pub also_speaking: Vec<i32>,
}

/// What a recorded step said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Line(Line),
    /// The text of the choice taken.
    Choice(String),
}

/// One choice of a `SELECT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub text: String,
    /// Taken in an earlier game or visit.
    pub seen: bool,
    pub enabled: bool,
}

/// What the script waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    MessageWindow(bool),
    Message(Line),
    /// Answered with the number of the choice.
    Select(Vec<Choice>),
    Wipe(i32),
    /// The picture is placed at (`x`, `y`).
    LoadBack {
        picture: Picture,
        x: i32,
        y: i32,
    },
    LoadEvent {
        picture: Picture,
        x: i32,
        y: i32,
    },
    /// Moves the event picture to (`x`, `y`) over `ms`; while replaying it
    /// is put there at once.
    ScrollCg {
        ms: i32,
        x: i32,
        y: i32,
    },
    /// Shakes the screen `times` times through −`pixels`, 0, +`pixels`, 0
    /// on x (`QUAKEX`) or y (`QUAKEY`), each offset held `step_ms` scaled by
    /// the text speed (`Fn_QUAKEX` `0x100059d0`, `Fn_QUAKEY` `0x10005cd0`).
    /// Never asked with any of them 0, nor while replaying.
    Quake {
        vertical: bool,
        pixels: i32,
        times: i32,
        step_ms: i32,
    },
    /// Shows (`KANJYOINFO`) or takes away (`KANJYOINFOEND`) Summer Radish
    /// 2's affection meter. Both ignore the replay.
    AffectionMeter(bool),
    LoadChar {
        picture: Picture,
        slot: i32,
        position: i32,
    },
    LoadAddChar {
        picture: Picture,
        slot: i32,
    },
    EraseChar(i32),
    Movie(String),
    PlayBgm {
        name: String,
        looping: bool,
    },
    FadeOutBgm {
        /// The fade does not happen while this track plays.
        unless: String,
        /// Index into `xml_script::BGM_FADE_MS`.
        speed: i32,
    },
    StopBgm,
    PlaySe(String),
    StopSe,
    WaitSe {
        /// Milliseconds; negative for no limit.
        timeout: i32,
        flags: i32,
    },
    WaitTime {
        ms: i32,
        flags: i32,
    },
    /// Answered with the number of the uniform, 0 to 2.
    Uniform,
    /// Shows a map; answered with the number of a place.
    Map(i32),
    /// Shows the picture of a place of the shop (10 to 14).
    ByteView(i32),
    /// The names go into the locals `PlayerName0n` and `ChangePlayerName`.
    NameEntry,
    /// The same without asking.
    DefaultName,
    /// Answered with the name of a button.
    Title {
        ini: String,
        page: i32,
    },
    SoundMode(String),
    CgMode(String),
    /// Scenes run through [`Machine::run_nested`].
    ReplayMode(String),
}

/// The caller's answer to a [`Request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Done,
    /// For `Select`, `Uniform` and `Map`.
    Number(i32),
    /// For `Title`.
    Text(String),
}

/// Why [`Machine::run`] returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// Waiting for [`Machine::answer`].
    Request(Request),
    /// `SETQUITCODE` stopped the script.
    Quit(i32),
    /// The script of [`Machine::run_nested`] ended with this code (-1 for
    /// an error); the request it was run from is waiting again.
    NestedEnd(i32),
    /// The step budget ran out.
    Budget,
    /// The script cannot go on (the original logs the reason and closes).
    Error(String),
    /// Nothing is running.
    Idle,
}

/// What to do with the answer.
#[derive(Debug, Clone)]
enum Pending {
    Plain,
    /// Marks a flag of a file.
    Read(String, u16),
    Select {
        result: Option<Node>,
        file: String,
        flags: Vec<u16>,
        mask: i32,
    },
    Uniform,
    Map,
    Title,
}

#[derive(Debug, Clone)]
struct Frame {
    program: Arc<Program>,
    at: usize,
}

/// The game a nested script interrupted.
#[derive(Debug, Clone)]
struct Outer {
    stack: Vec<Frame>,
    resource: Option<(Arc<Program>, u16)>,
    waiting: Option<(Request, Pending)>,
    locals: Variables,
    checkpoint: Variables,
    steps: usize,
}

/// A replay under way: the next recorded step and the last one to take.
#[derive(Debug, Clone, Copy)]
struct Replay {
    next: usize,
    last: usize,
}

/// The machine.
#[derive(Debug, Clone)]
pub struct Machine {
    library: Arc<Library>,
    edition: Edition,
    pub globals: Globals,
    pub locals: Variables,
    /// The locals as of the last checkpoint.
    checkpoint: Variables,
    /// The running file last, its callers before it.
    stack: Vec<Frame>,
    /// The current `RESOURCE`: its file and number.
    resource: Option<(Arc<Program>, u16)>,
    history: Vec<Record>,
    replay: Option<Replay>,
    waiting: Option<(Request, Pending)>,
    outer: Vec<Outer>,
    in_game: bool,
    /// `ADDVOICEANIMECHAR`'s characters, for the next message.
    also_speaking: Vec<i32>,
    /// Problems reported once.
    reported: Vec<String>,
}

type Outcome<T> = Result<T, String>;

impl Machine {
    pub fn new(library: Arc<Library>, edition: Edition) -> Self {
        Self {
            library,
            edition,
            globals: Globals::default(),
            locals: Variables::new(),
            checkpoint: Variables::new(),
            stack: Vec::new(),
            resource: None,
            history: Vec::new(),
            replay: None,
            waiting: None,
            outer: Vec::new(),
            in_game: false,
            also_speaking: Vec::new(),
            reported: Vec::new(),
        }
    }

    pub fn edition(&self) -> Edition {
        self.edition
    }

    /// What the machine could not do, each once.
    pub fn reported(&self) -> &[String] {
        &self.reported
    }

    /// Runs a script from nothing: no locals, no history (host message 0).
    pub fn start(&mut self, file: &str) -> Result<(), String> {
        self.locals.clear();
        self.checkpoint.clear();
        self.history.clear();
        self.outer.clear();
        self.in_game = false;
        self.replay = None;
        self.also_speaking.clear();
        self.enter(file, "")
    }

    /// Runs a script while a request waits and comes back to it with
    /// [`Stop::NestedEnd`], the locals and the history as they were (host
    /// message `0x1D`). The replay screen shows its scenes this way.
    pub fn run_nested(&mut self, file: &str) -> Result<(), String> {
        self.outer.push(Outer {
            stack: std::mem::take(&mut self.stack),
            resource: self.resource.take(),
            waiting: self.waiting.take(),
            locals: self.locals.clone(),
            checkpoint: self.checkpoint.clone(),
            steps: self.history.len(),
        });
        let started = self
            .record(Record::Restart)
            .and_then(|()| self.enter(file, ""));
        self.in_game = true;
        if started.is_err() {
            self.leave_nested();
        }
        started
    }

    /// Leaves the script of [`Machine::run_nested`], if there is one.
    pub fn leave_nested(&mut self) -> bool {
        let Some(outer) = self.outer.pop() else {
            return false;
        };
        self.stack = outer.stack;
        self.resource = outer.resource;
        self.waiting = outer.waiting;
        self.locals = outer.locals;
        self.checkpoint = outer.checkpoint;
        self.history.truncate(outer.steps);
        self.in_game = false;
        true
    }

    /// Uses other texts (a translation) for the same scripts; what runs
    /// keeps its place, since only texts differ.
    pub fn set_library(&mut self, library: Arc<Library>) {
        let change = |program: &mut Arc<Program>| {
            if let Some(new) = library.get(program.name()) {
                *program = new.clone();
            }
        };
        let outer = (self.outer.iter_mut()).map(|o| (&mut o.stack, &mut o.resource));
        for (stack, resource) in outer.chain([(&mut self.stack, &mut self.resource)]) {
            stack.iter_mut().for_each(|f| change(&mut f.program));
            if let Some((program, _)) = resource {
                change(program);
            }
        }
        self.library = library;
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    /// Changes a variable for the whole game: the steps recorded with
    /// another value take this one too.
    pub fn rewrite_local(&mut self, name: &str, value: &Value) {
        for record in &mut self.history {
            if let Record::Checkpoint { locals, .. } = record {
                (locals.iter_mut())
                    .filter(|(n, _)| n == name)
                    .for_each(|(_, v)| *v = value.clone());
            }
        }
        if let Some(old) = self.checkpoint.get_mut(name) {
            *old = value.clone();
        }
        self.set_local(name, value.clone());
    }

    /// What the steps since the game (or the scene) began said, with the
    /// number of each. The original's history reads the resources again
    /// from their scripts too (`History_StepValue` `0x10001b70`).
    pub fn said(&self) -> Vec<(usize, Said)> {
        self.said_in(&self.history)
    }

    /// The same for the steps of a save.
    pub fn said_in(&self, steps: &[Record]) -> Vec<(usize, Said)> {
        let mut said = Vec::new();
        let mut program: Option<&Arc<Program>> = None;
        let mut choices = None;
        for (i, record) in steps.iter().enumerate() {
            match record {
                Record::Checkpoint { place, .. } | Record::Call(place) | Record::Return(place) => {
                    program = self.library.get(&place.file);
                }
                Record::Restart => said.clear(),
                Record::Resource(no) => match program.and_then(|p| p.resource(*no)) {
                    Some(ResourceView::Message(m)) => {
                        let seen = program
                            .is_some_and(|p| self.globals.is_set(p.name(), wtol(m.seen) as u16));
                        said.push((i, Said::Line(line(&m, seen))));
                    }
                    Some(ResourceView::Choices(c)) => choices = Some((i, c)),
                    _ => {}
                },
                // The maps and the uniforms have no texts.
                Record::Choice { enabled: 0, .. } | Record::Other(_) => {}
                Record::Choice { choice, .. } => {
                    let taken = usize::try_from(*choice).ok();
                    if let Some((at, c)) = choices.take()
                        && let Some(c) = taken.and_then(|n| c.get(n))
                    {
                        said.push((at, Said::Choice(c.text.to_string())));
                    }
                }
            }
        }
        said
    }

    /// The text `EasySaveLoad.sdll` keeps as the comment of a save of
    /// `steps` (`SaveLoad_TakeComment` `0x10002d80`): from the last
    /// `RESOURCE` back, that of the first message, or the first of the
    /// choices; none past a `RESOURCE` whose value 0 is −1.
    pub fn comment_in(&self, steps: &[Record]) -> Option<String> {
        let game = (steps.iter()).rposition(|r| *r == Record::Restart);
        let mut program: Option<&Arc<Program>> = None;
        let mut resources = Vec::new();
        for record in &steps[game.map_or(0, |at| at + 1)..] {
            match record {
                Record::Checkpoint { place, .. } | Record::Call(place) | Record::Return(place) => {
                    program = self.library.get(&place.file);
                }
                Record::Resource(no) => resources.extend(program.map(|p| (p, *no))),
                _ => {}
            }
        }
        for (program, no) in resources.into_iter().rev() {
            match program.resource(no) {
                Some(ResourceView::Message(m)) => return Some(m.text.to_string()),
                Some(ResourceView::Choices(c)) => return c.first().map(|c| c.text.to_string()),
                None if program.resource_kind(no) == Some(-1) => return None,
                None => {}
            }
        }
        None
    }

    /// The step of the last choice taken, if the game has had one: where
    /// `Message_BackToChoice` (`0x10001b20`) goes back to. Maps and
    /// uniforms do not count.
    pub fn previous_choice(&self) -> Option<usize> {
        let game = (self.history.iter()).rposition(|r| *r == Record::Restart)?;
        let steps = &self.history[game..];
        let taken = (steps.iter())
            .rposition(|r| matches!(r, Record::Choice { enabled, .. } if *enabled != 0))?;
        (steps[..taken].iter())
            .rposition(|r| matches!(r, Record::Resource(_)))
            .map(|step| game + step)
    }

    /// The steps of the game so far: what a save holds.
    pub fn history(&self) -> &[Record] {
        &self.history
    }

    /// Whether `steps` can be gone back to with these scripts.
    pub fn check(&self, steps: &[Record]) -> Result<(), String> {
        let last = steps.iter().rev().find_map(|r| match r {
            Record::Checkpoint { place, .. } => Some(place),
            _ => None,
        });
        let place = last.ok_or("the recorded steps have no checkpoint")?;
        self.load(&place.file, &place.label).map(|_| ())
    }

    /// Takes the steps of a save, to be followed by [`Machine::replay_to`].
    pub fn set_history(&mut self, history: Vec<Record>) {
        self.history = history;
    }

    /// Goes back to recorded step `n` (from 0), forgetting the later ones.
    /// The script runs again from the last checkpoint, and
    /// [`Machine::run`] rebuilds the state on the way to the step.
    pub fn replay_to(&mut self, n: usize) -> Result<(), String> {
        self.history.truncate(n + 1);
        self.outer.clear();
        self.locals.clear();
        self.also_speaking.clear();
        let mut from = None;
        self.in_game = false;
        for (i, record) in self.history.iter().enumerate() {
            match record {
                Record::Checkpoint { place, locals } => {
                    self.locals.extend(locals.iter().cloned());
                    from = Some((i, place.clone()));
                }
                Record::Restart => self.in_game = true,
                _ => {}
            }
        }
        let Some((next, place)) = from else {
            return Err("the recorded steps have no checkpoint".into());
        };
        self.checkpoint = self.locals.clone();
        self.replay = Some(Replay {
            next,
            last: self.history.len() - 1,
        });
        self.enter(&place.file, &place.label)
    }

    /// Whether the script is on its way to the step of
    /// [`Machine::replay_to`]: requests rebuild the state and must not
    /// show, play or wait.
    pub fn replaying(&self) -> bool {
        self.replay.is_some()
    }

    /// Whether a game is being played: from `GAMESTART` to `GAMEEND`.
    pub fn in_game(&self) -> bool {
        self.in_game
    }

    /// The request that waits for an answer.
    pub fn request(&self) -> Option<&Request> {
        self.waiting.as_ref().map(|(r, _)| r)
    }

    /// The running file.
    pub fn file(&self) -> &str {
        self.stack.last().map_or("", |f| f.program.name())
    }

    /// A local as an integer; 0 when missing.
    pub fn local_int(&self, name: &str) -> i32 {
        self.locals.get(name).and_then(int).unwrap_or(0)
    }

    /// The variable of a prefixed name, `$` for a global and `@` for a
    /// local, as an integer; 0 when missing (`Var_GetByPrefix`
    /// `0x1000e050`).
    pub fn prefixed_int(&self, name: &str) -> i32 {
        let value = match name.split_at_checked(1) {
            Some(("$", name)) => self.globals.variables.get(name),
            Some(("@", name)) => self.locals.get(name),
            _ => None,
        };
        value.and_then(int).unwrap_or(0)
    }

    /// Whether the variable of a prefixed name is not 0.
    pub fn is_set(&self, name: &str) -> bool {
        self.prefixed_int(name) != 0
    }

    pub fn set_local(&mut self, name: &str, value: Value) {
        self.locals.insert(name.to_string(), value);
    }

    fn report(&mut self, what: String) {
        if !self.reported.contains(&what) {
            eprintln!("{what}");
            self.reported.push(what);
        }
    }

    // --- the recorded steps

    /// Records a step, or takes the next recorded one while replaying
    /// (`History_StepReplay` `0x10001050`).
    fn record(&mut self, step: Record) -> Outcome<()> {
        let Some(replay) = &mut self.replay else {
            self.history.push(step);
            return Ok(());
        };
        let old = &self.history[replay.next];
        // `0x10001680` and `0x10001880` compare files and labels without
        // regard to case; the other steps are taken as they come.
        let same = |a: &Place, b: &Place| {
            a.file.to_lowercase() == b.file.to_lowercase()
                && a.label.to_lowercase() == b.label.to_lowercase()
        };
        let fits = match (&step, old) {
            (Record::Checkpoint { place, .. }, Record::Checkpoint { place: p, .. })
            | (Record::Call(place), Record::Call(p)) => same(place, p),
            (Record::Checkpoint { .. } | Record::Call(_), _) => false,
            _ => true,
        };
        if !fits {
            return Err(format!(
                "recorded step {} is {old:?}, the script does {step:?}",
                replay.next
            ));
        }
        if replay.next == replay.last {
            self.replay = None;
        } else {
            replay.next += 1;
        }
        Ok(())
    }

    /// The choice recorded at this point of a replay (host message 14).
    fn recorded_choice(&mut self) -> Outcome<i32> {
        let next = self.replay.and_then(|r| self.history.get(r.next));
        let Some(&Record::Choice { enabled, choice }) = next else {
            return Err(format!("a choice was expected, not {next:?}"));
        };
        self.record(Record::Choice { enabled, choice })?;
        Ok(choice)
    }

    // --- control flow

    /// Starts a file at a label as the run loop does (`Script_RunLoop`
    /// `0x10010000`): callers are gone and a checkpoint is recorded.
    fn enter(&mut self, file: &str, label: &str) -> Outcome<()> {
        self.stack.clear();
        self.waiting = None;
        let (program, at) = self.load(file, label)?;
        let locals = (self.locals.iter())
            .filter(|(name, value)| self.checkpoint.get(*name) != Some(value))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        self.checkpoint = self.locals.clone();
        let place = place(&program, label);
        self.record(Record::Checkpoint { place, locals })?;
        self.stack.push(Frame { program, at });
        Ok(())
    }

    fn load(&self, file: &str, label: &str) -> Outcome<(Arc<Program>, usize)> {
        let program = (self.library.get(file).cloned())
            .ok_or_else(|| format!("there is no script {file}"))?;
        let at =
            (program.find(label)).ok_or_else(|| format!("script {file} has no label [{label}]"))?;
        Ok((program, at))
    }

    /// Runs until a request, the end of the script or `budget` steps.
    pub fn run(&mut self, budget: usize) -> Stop {
        for _ in 0..budget {
            if let Some((request, _)) = &self.waiting {
                return Stop::Request(request.clone());
            }
            let Some(frame) = self.stack.last_mut() else {
                return Stop::Idle;
            };
            let program = frame.program.clone();
            let at = frame.at;
            frame.at += 1;
            let code = match self.step(&program, at) {
                Ok(None) => continue,
                Ok(Some(code)) => Ok(code),
                Err(e) => Err(format!("{}: {e}", program.name)),
            };
            self.stack.clear();
            self.replay = None;
            if self.leave_nested() {
                if let Err(e) = &code {
                    self.report(e.clone());
                }
                return Stop::NestedEnd(code.unwrap_or(-1));
            }
            return match code {
                Ok(code) => Stop::Quit(code),
                Err(e) => Stop::Error(e),
            };
        }
        Stop::Budget
    }

    /// One step; a code when the script is to stop.
    fn step(&mut self, program: &Arc<Program>, at: usize) -> Outcome<Option<i32>> {
        let node = match program.ops.get(at) {
            None => return Err("the script ended without a JUMP or RETURN".into()),
            Some(Op::Goto(to)) => {
                self.goto(*to);
                return Ok(None);
            }
            Some(Op::Unless(condition, to)) => {
                let value = self.evaluate(condition);
                if !truthy(&value) {
                    self.goto(*to);
                }
                return Ok(None);
            }
            Some(Op::Run(node)) => node,
        };
        match node {
            Node::Function { name, args } => return self.function(name, args),
            Node::Resource { no, .. } => {
                let no = wtol(no) as u16;
                self.resource = Some((program.clone(), no));
                self.record(Record::Resource(no))?;
            }
            Node::Jump(target) => {
                let text = self.text(target)?;
                let target = Target::parse(&text);
                match (target.file, target.label) {
                    (Some(file), label) => self.enter(file, label.unwrap_or(""))?,
                    (None, None) => return Err("a JUMP without a target".into()),
                    (None, Some(label)) => {
                        let to = (program.find(label))
                            .ok_or_else(|| format!("there is no label [{label}]"))?;
                        self.goto(to);
                    }
                }
            }
            Node::Call(target) => {
                let text = self.text(target)?;
                let target = Target::parse(&text);
                if target.file.is_none() && target.label.is_none() {
                    return Err("a CALL without a target".into());
                }
                let label = target.label.unwrap_or("");
                let (called, at) = self.load(target.file.unwrap_or(&program.name), label)?;
                self.record(Record::Call(place(&called, label)))?;
                self.stack.push(Frame {
                    program: called,
                    at,
                });
            }
            Node::Return => {
                if self.stack.len() < 2 {
                    return Err("a RETURN without a CALL".into());
                }
                self.stack.pop();
                if let Some(caller) = self.stack.last() {
                    let place = place(&caller.program, "");
                    self.record(Record::Return(place))?;
                }
            }
            Node::GameStart => {
                self.in_game = true;
                self.record(Record::Restart)?;
            }
            Node::GameEnd => self.in_game = false,
            Node::Operator { .. } | Node::Value { .. } => {
                self.evaluate(node);
            }
            // Compiled away.
            Node::IfBlock(_) => {}
        }
        Ok(None)
    }

    fn goto(&mut self, to: usize) {
        if let Some(frame) = self.stack.last_mut() {
            frame.at = to;
        }
    }

    // --- values

    /// The value of an expression, variables looked up. A variable that
    /// was never set is `NIL`.
    fn evaluate(&mut self, node: &Node) -> Value {
        match node {
            Node::Value { kind, text } => match kind {
                ValueKind::Int => Value::Int(wtol(text)),
                ValueKind::Str => Value::Str(text.clone()),
                ValueKind::Bool => Value::Bool(u32::from(text.eq_ignore_ascii_case("TRUE"))),
                ValueKind::Local => self.locals.get(text).cloned().unwrap_or(NIL),
                ValueKind::Global => (self.globals.variables.get(text).cloned()).unwrap_or(NIL),
                ValueKind::GScript => (self.globals.flags.get(self.file()))
                    .and_then(|f| f.get(&(wtol(text) as u16)).cloned())
                    .unwrap_or(NIL),
                ValueKind::Nil => NIL,
                ValueKind::Float | ValueKind::LScript => {
                    self.report(format!("{kind:?} values are not supported"));
                    NIL
                }
            },
            Node::Operator { op, args } => self.operator(*op, args),
            _ => NIL,
        }
    }

    /// `0x100125d0`. Both operands are always evaluated.
    fn operator(&mut self, op: Operator, args: &[Node]) -> Value {
        let (Some(first), second) = (args.first(), args.get(1)) else {
            self.report(format!("{op:?} without operands"));
            return NIL;
        };
        if op == Operator::Minus {
            // Text has no negative.
            return match self.evaluate(first) {
                Value::Int(n) => Value::Int(n.wrapping_neg()),
                Value::Nil(_) => Value::Int(0),
                _ => NIL,
            };
        }
        let Some(second) = second else {
            self.report(format!("{op:?} with one operand"));
            return NIL;
        };
        if op == Operator::Assign {
            let value = self.evaluate(second);
            self.assign(first, value.clone());
            return value;
        }
        let left = self.evaluate(first);
        let right = self.evaluate(second);
        match binary(op, left, right) {
            Some(value) => value,
            None => {
                self.report(format!("operator {op:?} is not supported"));
                NIL
            }
        }
    }

    fn assign(&mut self, variable: &Node, value: Value) {
        let Node::Value { kind, text } = variable else {
            self.report("assignment to something that is not a variable".into());
            return;
        };
        match kind {
            ValueKind::Local => {
                self.locals.insert(text.clone(), value);
            }
            ValueKind::Global => {
                self.globals.variables.insert(text.clone(), value);
            }
            ValueKind::GScript => {
                let file = self.file().to_string();
                (self.globals.flags.entry(file).or_default()).insert(wtol(text) as u16, value);
            }
            _ => self.report("assignment to something that is not a variable".into()),
        }
    }

    /// A target of `JUMP` or `CALL`.
    fn text(&mut self, node: &Node) -> Outcome<String> {
        text(&self.evaluate(node)).ok_or_else(|| format!("{node:?} names no script"))
    }

    fn int_arg(&mut self, args: &[Node], i: usize, default: i32) -> i32 {
        let value = args.get(i).map(|a| self.evaluate(a));
        value.as_ref().and_then(int).unwrap_or(default)
    }

    fn str_arg(&mut self, args: &[Node], i: usize) -> String {
        let value = args.get(i).map(|a| self.evaluate(a));
        value.as_ref().and_then(text).unwrap_or_default()
    }

    // --- functions

    /// `Function_Execute` `0x10011ba0`: does what only touches variables
    /// and asks the caller for the rest. While replaying, what shows or
    /// waits is skipped, as each handler does with mode `0x8000`.
    fn function(&mut self, name: &str, args: &[Node]) -> Outcome<Option<i32>> {
        if self.edition.signature(name).is_none() {
            // The original stops here; no script of either game does it.
            self.report(format!("there is no function {name}"));
            return Ok(None);
        }
        let replaying = self.replaying();
        let request = match name {
            "SETQUITCODE" => {
                let code = self.int_arg(args, 0, 0);
                return Ok((code != 0).then_some(code));
            }
            "TOPLADY" => {
                self.top_lady();
                return Ok(None);
            }
            "SELECT" => return self.select(args).map(|()| None),
            "UNISELECT" | "MAPSELECT" => {
                let map = self.int_arg(args, 0, 0);
                let (request, pending) = if name == "MAPSELECT" {
                    (Request::Map(map), Pending::Map)
                } else {
                    (Request::Uniform, Pending::Uniform)
                };
                if replaying {
                    let n = self.recorded_choice()?;
                    self.choose_screen(&pending, n);
                } else {
                    self.waiting = Some((request, pending));
                }
                return Ok(None);
            }
            "EASYTITLE" => {
                if replaying {
                    self.set_local("RESULT", Value::Str(String::new()));
                    return Ok(None);
                }
                let ini = self.str_arg(args, 0);
                let page = self.int_arg(args, 1, 0);
                self.waiting = Some((Request::Title { ini, page }, Pending::Title));
                return Ok(None);
            }
            "ADDVOICEANIMECHAR" => {
                let char = self.int_arg(args, 0, 0);
                self.also_speaking.push(char);
                return Ok(None);
            }
            // The list holds for one message (`0x100074b0`).
            "MESSAGE" if replaying => {
                self.also_speaking.clear();
                return Ok(None);
            }
            "MESSWINDOW" | "WIPE" | "PLAYMOVIE" | "PLAYSE" | "WAITSE" | "WAITTIME" | "BYTEVIEW"
            | "EASYSOUNDMODE" | "EASYCGMODE" | "EASYREPLAYMODE" | "QUAKEX" | "QUAKEY"
                if replaying =>
            {
                return Ok(None);
            }
            "MESSAGE" => {
                let Some((program, no)) = self.resource.clone() else {
                    return Err("a MESSAGE before any RESOURCE".into());
                };
                let Some(ResourceView::Message(m)) = program.resource(no) else {
                    return Err(format!("resource {no} is not a message"));
                };
                let flag = wtol(m.seen) as u16;
                let mut line = line(&m, self.globals.is_set(&program.name, flag));
                line.also_speaking = std::mem::take(&mut self.also_speaking);
                let pending = Pending::Read(program.name.clone(), flag);
                self.waiting = Some((Request::Message(line), pending));
                return Ok(None);
            }
            "MESSWINDOW" => Request::MessageWindow(self.int_arg(args, 0, 0) != 0),
            "WIPE" => Request::Wipe(self.int_arg(args, 0, 0)),
            "LOADBACK" => Request::LoadBack {
                picture: self.picture(args),
                x: self.int_arg(args, 2, 0),
                y: self.int_arg(args, 3, 0),
            },
            "LOADEVENT" => Request::LoadEvent {
                picture: self.picture(args),
                x: self.int_arg(args, 2, 0),
                y: self.int_arg(args, 3, 0),
            },
            // Nothing unless all three are given (`0x10005fd0`).
            "SCROLLCG" if args.len() < 3 => return Ok(None),
            "SCROLLCG" => Request::ScrollCg {
                ms: self.int_arg(args, 0, 0),
                x: self.int_arg(args, 1, 0),
                y: self.int_arg(args, 2, 0),
            },
            "QUAKEX" | "QUAKEY" => {
                let pixels = self.int_arg(args, 0, 0);
                let times = self.int_arg(args, 1, 0);
                let step_ms = self.int_arg(args, 2, 0);
                if pixels == 0 || times == 0 || step_ms == 0 {
                    return Ok(None);
                }
                Request::Quake {
                    vertical: name == "QUAKEY",
                    pixels,
                    times,
                    step_ms,
                }
            }
            "KANJYOINFO" => Request::AffectionMeter(true),
            "KANJYOINFOEND" => Request::AffectionMeter(false),
            "LOADCHAR" => Request::LoadChar {
                picture: self.picture(args),
                slot: self.int_arg(args, 2, -1),
                position: self.int_arg(args, 3, -1),
            },
            "LOADADDCHAR" => Request::LoadAddChar {
                picture: self.picture(args),
                slot: self.int_arg(args, 2, -1),
            },
            "ERASECHAR" => Request::EraseChar(self.int_arg(args, 0, -1)),
            "PLAYMOVIE" => Request::Movie(self.str_arg(args, 0)),
            "PLAYBGM" => Request::PlayBgm {
                name: self.str_arg(args, 0),
                looping: self.int_arg(args, 1, 1) != 0,
            },
            "FADEOUTBGM" => Request::FadeOutBgm {
                unless: self.str_arg(args, 0),
                speed: self.int_arg(args, 1, 0),
            },
            "STOPBGM" => Request::StopBgm,
            "PLAYSE" => Request::PlaySe(self.str_arg(args, 0)),
            "STOPSE" => Request::StopSe,
            "WAITSE" => Request::WaitSe {
                timeout: self.int_arg(args, 0, -1),
                flags: self.int_arg(args, 1, 0),
            },
            "WAITTIME" => {
                // The handler reads its first argument again for the
                // second (`0x100019e0`); a `STR` gives the number it
                // starts with (Summer Radish 2 writes some so).
                let ms = self.int_arg(args, 0, 0);
                let flags = if args.len() > 1 { ms } else { 0 };
                Request::WaitTime { ms, flags }
            }
            "BYTEVIEW" => Request::ByteView(self.local_int("移動場所")),
            "NAMEENTRY" => Request::NameEntry,
            "SETDEFAULTNAME" => Request::DefaultName,
            "EASYSOUNDMODE" => Request::SoundMode(self.str_arg(args, 0)),
            "EASYCGMODE" => Request::CgMode(self.str_arg(args, 0)),
            "EASYREPLAYMODE" => Request::ReplayMode(self.str_arg(args, 0)),
            _ => {
                self.report(format!("function {name} is not carried out"));
                return Ok(None);
            }
        };
        self.waiting = Some((request, Pending::Plain));
        Ok(None)
    }

    fn picture(&mut self, args: &[Node]) -> Picture {
        Picture {
            name: self.str_arg(args, 0),
            suffix: self.int_arg(args, 1, 0),
        }
    }

    /// `TOPLADY` (`0x10004350`, Summer Radish 2's `0x10003330`): the largest of `FLAG001` to `FLAG004`, the
    /// first one on a tie.
    fn top_lady(&mut self) {
        let mut best = (self.local_int("FLAG001"), 0);
        for i in 1..TOPLADY_RESULTS.len() {
            let n = self.local_int(&format!("FLAG{:03}", i + 1));
            if n > best.0 {
                best = (n, i);
            }
        }
        self.set_local("FLAG020", Value::Int(TOPLADY_RESULTS[best.1]));
    }

    /// `SELECT` (`0x1000ada0`).
    fn select(&mut self, args: &[Node]) -> Outcome<()> {
        let result = args.first().cloned();
        if self.replaying() {
            let choice = self.recorded_choice()?;
            if let Some(variable) = &result {
                self.assign(variable, Value::Int(choice));
            }
            return Ok(());
        }
        let mut mask = 0;
        for (i, arg) in args.iter().skip(1).enumerate().take(32) {
            if truthy(&self.evaluate(arg)) {
                mask |= 1 << i;
            }
        }
        let Some((program, no)) = self.resource.clone() else {
            return Err("a SELECT before any RESOURCE".into());
        };
        let Some(ResourceView::Choices(choices)) = program.resource(no) else {
            return Err(format!("resource {no} has no choices"));
        };
        let flags: Vec<u16> = choices.iter().map(|c| wtol(c.seen) as u16).collect();
        let options = (choices.iter().zip(&flags).enumerate())
            .map(|(i, (c, &flag))| Choice {
                text: c.text.to_string(),
                seen: self.globals.is_set(&program.name, flag),
                enabled: mask & (1 << i) != 0,
            })
            .collect();
        let pending = Pending::Select {
            result,
            file: program.name.clone(),
            flags,
            mask,
        };
        self.waiting = Some((Request::Select(options), pending));
        Ok(())
    }

    /// What `UNISELECT` and `MAPSELECT` leave in the variables.
    fn choose_screen(&mut self, screen: &Pending, n: i32) {
        if matches!(screen, Pending::Map) {
            self.set_local("移動場所", Value::Int(n));
        } else {
            let (uniform, event) = self.edition.uniform_bases();
            self.set_local("制服番号", Value::Int(uniform + n));
            self.set_local("EV制服", Value::Int(event + n));
        }
    }

    /// Answers the request that waits; the next [`Machine::run`] goes on.
    /// An answer of the wrong kind, or a choice that cannot be taken, is an
    /// error and leaves the request waiting.
    pub fn answer(&mut self, answer: Answer) -> Result<(), String> {
        let Some((request, pending)) = self.waiting.take() else {
            return Err("nothing waits for an answer".into());
        };
        match (&pending, &answer) {
            (Pending::Plain, Answer::Done) => {}
            (Pending::Read(file, flag), Answer::Done) => self.globals.set(file, *flag),
            (
                Pending::Select {
                    result,
                    file,
                    flags,
                    mask,
                },
                &Answer::Number(n),
            ) if (0..flags.len() as i32).contains(&n) && mask & (1 << n) != 0 => {
                if let Some(variable) = result {
                    self.assign(variable, Value::Int(n));
                }
                self.globals.set(file, flags[n as usize]);
                self.history.push(Record::Choice {
                    enabled: *mask,
                    choice: n,
                });
            }
            (Pending::Uniform | Pending::Map, &Answer::Number(n)) => {
                self.choose_screen(&pending, n);
                self.history.push(Record::Choice {
                    enabled: 0,
                    choice: n,
                });
            }
            (Pending::Title, Answer::Text(name)) => {
                self.set_local("RESULT", Value::Str(name.clone()));
            }
            _ => {
                let what = format!("{answer:?} does not answer {request:?}");
                self.waiting = Some((request, pending));
                return Err(what);
            }
        }
        Ok(())
    }
}

const NIL: Value = Value::Nil(0);

fn line(m: &MessageView<'_>, seen: bool) -> Line {
    Line {
        seen,
        text: m.text.to_string(),
        name_plate: m.name_plate,
        style: m.style,
        voice: m.voice.map(String::from),
        renamed_voice: m.renamed_voice.map(String::from),
        also_speaking: Vec::new(),
    }
}

fn place(program: &Program, label: &str) -> Place {
    Place {
        file: program.name.clone(),
        label: label.to_string(),
        version: program.version,
    }
}

/// The number at the start of a text, 0 if there is none (`_wtol`).
fn wtol(text: &str) -> i32 {
    let text = text.trim_start();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let n = (digits.bytes().take_while(u8::is_ascii_digit)).fold(0i32, |n, b| {
        n.wrapping_mul(10).wrapping_add(i32::from(b - b'0'))
    });
    if negative { n.wrapping_neg() } else { n }
}

/// `0x1000a550`: a text gives the number it starts with; `BOOL` and `NIL`
/// have none.
fn int(value: &Value) -> Option<i32> {
    match value {
        Value::Int(n) => Some(*n),
        Value::Str(s) => Some(wtol(s)),
        Value::Float(bits) => Some(f32::from_bits(*bits) as i32),
        Value::Bool(_) | Value::Nil(_) => None,
    }
}

/// `0x1000af90`: numbers are written in decimal.
fn text(value: &Value) -> Option<String> {
    match value {
        Value::Int(n) => Some(n.to_string()),
        Value::Str(s) => Some(s.clone()),
        _ => None,
    }
}

/// `0x1000a4b0`: only `BOOL` and `INT` can be true.
fn truth(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b != 0),
        Value::Int(n) => Some(*n != 0),
        _ => None,
    }
}

fn truthy(value: &Value) -> bool {
    truth(value) == Some(true)
}

/// The operators of two values the scripts use (value vtable
/// `0x100213d0`); `None` for the others. The left operand decides the
/// comparison, and `NIL` counts as 0. Operands that do not go together give
/// `NIL`.
fn binary(op: Operator, left: Value, right: Value) -> Option<Value> {
    use Operator as O;
    let bool_ = |b: bool| Value::Bool(u32::from(b));
    if op == O::Add && (matches!(left, Value::Str(_)) || matches!(right, Value::Str(_))) {
        return Some(match (text(&left), text(&right)) {
            (Some(l), Some(r)) => Value::Str(l + &r),
            _ => NIL,
        });
    }
    let number = |v| match v {
        Value::Nil(_) => Value::Int(0),
        v => v,
    };
    let (left, right) = (number(left), number(right));
    Some(match op {
        O::Add | O::Sub => match (left, int(&right)) {
            (Value::Int(l), Some(r)) if op == O::Add => Value::Int(l.wrapping_add(r)),
            (Value::Int(l), Some(r)) => Value::Int(l.wrapping_sub(r)),
            _ => NIL,
        },
        // `0x10009a40`, `0x10009be0`, `0x10009d80`: an `INT` on the left
        // and a right side that reads as one (Summer Radish 2's `START`
        // ands the replay flags into `baseOMAKE`).
        O::BitAnd | O::BitOr | O::BitXor => match (left, int(&right)) {
            (Value::Int(l), Some(r)) => Value::Int(match op {
                O::BitAnd => l & r,
                O::BitOr => l | r,
                _ => l ^ r,
            }),
            _ => NIL,
        },
        O::And => bool_(truthy(&left) & truthy(&right)),
        O::Or => bool_(truthy(&left) | truthy(&right)),
        O::Eq | O::Ne | O::Lt | O::Le | O::Gt | O::Ge => {
            let order = match &left {
                Value::Int(l) => int(&right).map(|r| l.cmp(&r)),
                Value::Str(l) => text(&right).map(|r| l.as_str().cmp(r.as_str())),
                // `BOOL` has no order.
                Value::Bool(l) if matches!(op, O::Eq | O::Ne) => {
                    truth(&right).map(|r| (*l != 0).cmp(&r))
                }
                _ => None,
            };
            let Some(order) = order else {
                return Some(NIL);
            };
            bool_(match op {
                O::Eq => order.is_eq(),
                O::Ne => order.is_ne(),
                O::Lt => order.is_lt(),
                O::Le => order.is_le(),
                O::Gt => order.is_gt(),
                _ => order.is_ge(),
            })
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
