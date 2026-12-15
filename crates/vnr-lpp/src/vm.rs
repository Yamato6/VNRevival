//! The script machine of `MAIN.EXE` (`Vm_Step`, `0x412160`).
//!
//! Scripts are parsed by `overflow-lpp` ([`Script`]); the machine runs
//! their instructions, keeps the variables and the call frames, and hands
//! the engine commands (`0x80` and up) to a [`Host`].
//!
//! * `DEFINE.OBJ` runs first in its own frame: its `sub` instructions
//!   register the global subroutines that the other scripts `gosub` to.
//! * `goto_script` (`F0`) replaces the code of the current frame,
//!   `call_script` (`F1`) pushes a frame, and `end` (`00`) pops it.
//! * A subroutine runs in the caller's frame, on the code that defined it,
//!   and `ret` goes back to where the call was made.

use std::collections::HashMap;
use std::sync::Arc;

use overflow_lpp::script::{Arg, BinOp, Expr, Op, Script, Token, Value, Var, VarKind};
use serde::{Deserialize, Serialize};

/// Commands the machine runs itself.
pub const GOTO_SCRIPT: u8 = 0xF0;
pub const CALL_SCRIPT: u8 = 0xF1;

/// Number of each kind of variable (`Vars_Init`, `0x412be0`).
pub const FLAGS: usize = 4096;
pub const BYTES: usize = 512;
pub const WORDS: usize = 256;
pub const TEMPS: usize = 8;
pub const CONFIG: usize = 64;

/// Bytes of the script name kept in `b0`–`b15`, and of the resume point
/// in `b16`–`b19`.
const NAME_BYTES: usize = 16;

/// A script ready to run: its instructions and where each one starts.
#[derive(Debug)]
pub struct Code {
    /// The pack member's name without the extension (`START`).
    pub name: String,
    pub script: Script,
    at: HashMap<usize, usize>,
}

impl Code {
    pub fn new(name: &str, script: Script) -> Self {
        let at = (script.instructions.iter().enumerate())
            .map(|(i, ins)| (ins.offset, i))
            .collect();
        Self {
            name: name.to_ascii_uppercase(),
            script,
            at,
        }
    }

    /// The instruction starting at `offset`.
    fn instruction(&self, offset: usize) -> Option<&overflow_lpp::script::Instruction> {
        self.at.get(&offset).map(|&i| &self.script.instructions[i])
    }
}

/// The variables (`f`, `b`/`c`, `w`, `t`, `u`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vars {
    /// `f`: one bit each, `f n` in bit `n % 8` of byte `n / 8`.
    pub flags: Vec<u8>,
    /// `b` (unsigned) and `c` (signed), the same bytes.
    pub bytes: Vec<u8>,
    /// `w`.
    pub words: Vec<i16>,
    /// `t`, not saved.
    pub temps: Vec<u8>,
    /// `u`: the settings (`MAINSYS.INI` `ConfigNN`), not saved.
    pub config: Vec<u16>,
    /// State of the engine's `rand` (`0x4194ad`), read through `w2`.
    rand: u32,
}

impl Default for Vars {
    fn default() -> Self {
        Self {
            flags: vec![0; FLAGS / 8],
            bytes: vec![0; BYTES],
            words: vec![0; WORDS],
            temps: vec![0; TEMPS],
            config: vec![0; CONFIG],
            rand: 1,
        }
    }
}

impl Vars {
    /// Seeds the random numbers of `w2`.
    pub fn seed(&mut self, seed: u32) {
        self.rand = seed;
    }

    pub fn flag(&self, n: usize) -> bool {
        self.flags
            .get(n / 8)
            .is_some_and(|b| b & (1 << (n % 8)) != 0)
    }

    pub fn set_flag(&mut self, n: usize, on: bool) {
        if let Some(b) = self.flags.get_mut(n / 8) {
            if on {
                *b |= 1 << (n % 8);
            } else {
                *b &= !(1 << (n % 8));
            }
        }
    }

    pub fn word(&self, n: usize) -> i32 {
        self.words.get(n).map_or(0, |&w| i32::from(w))
    }

    pub fn set_word(&mut self, n: usize, value: i32) {
        if let Some(w) = self.words.get_mut(n) {
            *w = value.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        }
    }

    /// Reads a variable. `w2` draws a random number like `rand`; `w3`–`w15`
    /// read -1.
    pub fn get(&mut self, var: Var) -> i32 {
        let Ok(i) = usize::try_from(var.index) else {
            return 0;
        };
        match var.kind {
            VarKind::Flag => i32::from(self.flag(i)),
            VarKind::U8 => self.bytes.get(i).map_or(0, |&b| i32::from(b)),
            VarKind::I8 => self.bytes.get(i).map_or(0, |&b| i32::from(b as i8)),
            VarKind::I16 => match i {
                2 => {
                    self.rand = self.rand.wrapping_mul(0x343FD).wrapping_add(0x26_9EC3);
                    ((self.rand >> 16) & 0x7FFF) as i32
                }
                3..=15 => -1,
                _ => self.word(i),
            },
            VarKind::Temp8 => self.temps.get(i).map_or(0, |&b| i32::from(b)),
            VarKind::Temp16 => self.config.get(i).map_or(0, |&u| i32::from(u)),
        }
    }

    /// Writes a variable, truncated to its size (`w` saturates).
    pub fn set(&mut self, var: Var, value: i32) {
        let Ok(i) = usize::try_from(var.index) else {
            return;
        };
        match var.kind {
            VarKind::Flag => self.set_flag(i, value != 0),
            VarKind::U8 | VarKind::I8 => {
                if let Some(b) = self.bytes.get_mut(i) {
                    *b = value as u8;
                }
            }
            VarKind::I16 => self.set_word(i, value),
            VarKind::Temp8 => {
                if let Some(b) = self.temps.get_mut(i) {
                    *b = value as u8;
                }
            }
            VarKind::Temp16 => {
                if let Some(u) = self.config.get_mut(i) {
                    *u = value as u16;
                }
            }
        }
    }

    /// `clear`: sets `count` variables of `kind` from `start` to 0.
    pub fn clear(&mut self, kind: VarKind, start: i32, count: i32) {
        for index in start.max(0)..start.max(0).saturating_add(count.max(0)) {
            self.set(Var { kind, index }, 0);
        }
    }

    /// The script name kept in `b0`–`b15`.
    pub fn script_name(&self) -> String {
        let bytes = &self.bytes[..NAME_BYTES];
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(NAME_BYTES);
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    }

    fn set_script_name(&mut self, name: &str) {
        let field = &mut self.bytes[..NAME_BYTES];
        field.fill(0);
        for (slot, b) in field.iter_mut().zip(name.bytes().take(NAME_BYTES - 1)) {
            *slot = b;
        }
    }
}

/// What a command asks of the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Go on with the next instruction.
    Continue,
    /// Stop until the next frame (the command waits for something).
    Yield,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The step budget ran out.
    Running,
    /// A command yielded.
    Yielded,
    /// The last frame ended.
    Halted,
    Error(String),
}

/// The engine side of the machine.
pub trait Host {
    /// Runs engine command `code`.
    fn command(&mut self, vm: &mut Machine, code: u8, args: &[Arg]) -> Control;

    /// The script named `name` (without extension), for `goto_script` and
    /// `call_script`.
    fn script(&mut self, name: &str) -> Result<Arc<Code>, String>;
}

/// A place in the code.
#[derive(Debug, Clone)]
struct Place {
    code: Arc<Code>,
    pc: usize,
}

/// A call frame: the code running and the subroutine return stack.
#[derive(Debug, Clone)]
struct Frame {
    at: Place,
    returns: Vec<Place>,
}

/// A frame as kept in a save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameState {
    /// `(script, offset)` of the next instruction.
    pub at: (String, usize),
    /// Where each pending `ret` goes.
    pub returns: Vec<(String, usize)>,
}

/// The machine's state as kept in a save; the subroutine table comes
/// from running `DEFINE.OBJ` again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub frames: Vec<FrameState>,
    /// `f`, `b` and `w` (`w` as `i16`).
    pub flags: Vec<u8>,
    pub bytes: Vec<u8>,
    pub words: Vec<i16>,
    pub temps: Vec<u8>,
}

/// The machine.
#[derive(Debug, Default)]
pub struct Machine {
    pub vars: Vars,
    frames: Vec<Frame>,
    subs: HashMap<u8, Place>,
    /// Scripts in which the global flags (`f1024`-`f4095`) read as set,
    /// as long as no other script is running or waiting to be returned
    /// to: VNRevival's "unlock everything" for the original's title and
    /// extras. Nothing is written, so saves and the kept flags never see
    /// it. Empty: off.
    pub reveal_in: Vec<&'static str>,
}

impl Machine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether flag `n` reads as set because of [`Machine::reveal_in`].
    fn reveals(&self, n: i32) -> bool {
        let global = crate::system::GLOBAL_START as i32 * 8..crate::system::GLOBAL_END as i32 * 8;
        let allowed = |place: &Place| self.reveal_in.contains(&place.code.name.as_str());
        global.contains(&n)
            && !self.reveal_in.is_empty()
            && !self.frames.is_empty()
            && (self.frames.iter()).all(|f| allowed(&f.at) && f.returns.iter().all(allowed))
    }

    /// Whether any frame runs.
    pub fn is_running(&self) -> bool {
        !self.frames.is_empty()
    }

    /// Number of frames (`call_script` depth + 1).
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    /// Pushes a frame running `code` from the start.
    pub fn call(&mut self, code: Arc<Code>) {
        self.frames.push(Frame {
            at: Place { code, pc: 0 },
            returns: Vec::new(),
        });
    }

    /// Replaces the current frame's code (`goto_script`), or starts it.
    pub fn goto(&mut self, code: Arc<Code>) {
        self.vars.set_script_name(&code.name);
        match self.frames.last_mut() {
            Some(frame) => {
                frame.at = Place { code, pc: 0 };
                frame.returns.clear();
            }
            None => self.call(code),
        }
    }

    /// Drops every frame (keeps variables and subroutines).
    pub fn stop(&mut self) {
        self.frames.clear();
    }

    /// The script and offset of the next instruction.
    pub fn position(&self) -> Option<(&str, usize)> {
        let frame = self.frames.last()?;
        Some((&frame.at.code.name, frame.at.pc))
    }

    /// Offset of the instruction just run in the current frame (the pc
    /// before it moved on), for telling messages apart.
    pub fn current_code(&self) -> Option<&Arc<Code>> {
        self.frames.last().map(|f| &f.at.code)
    }

    /// Calls subroutine `id` and runs it to its `ret`, with a budget;
    /// used outside the normal flow (to stage a gallery picture).
    pub fn run_sub(&mut self, host: &mut dyn Host, id: u8, budget: usize) -> Result<(), String> {
        let place = self.subs.get(&id).cloned().ok_or("no such subroutine")?;
        self.frames.push(Frame {
            at: place,
            returns: Vec::new(),
        });
        let depth = self.frames.len();
        let mut status = Status::Running;
        for _ in 0..budget {
            if self.frames.len() < depth {
                return Ok(());
            }
            // The outer `ret` of the subroutine pops this helper frame.
            if self.frames.len() == depth
                && self.frames[depth - 1].returns.is_empty()
                && let Some(ins) = self.fetch()
                && ins.op == Op::Return
            {
                self.frames.pop();
                return Ok(());
            }
            status = self.step(host);
            match &status {
                Status::Running | Status::Yielded => {}
                _ => break,
            }
        }
        self.frames.truncate(depth - 1);
        Err(format!("subroutine {id} did not return ({status:?})"))
    }

    fn fetch(&self) -> Option<overflow_lpp::script::Instruction> {
        let frame = self.frames.last()?;
        frame.at.code.instruction(frame.at.pc).cloned()
    }

    /// The value of a command argument.
    pub fn value(&mut self, value: &Value) -> i32 {
        match value {
            Value::Imm(n) => *n,
            Value::Expr(e) => self.eval(e),
            Value::Missing(_) => 0,
        }
    }

    /// Argument `i` of a command as a number (0 if it is not one).
    pub fn arg(&mut self, args: &[Arg], i: usize) -> i32 {
        match args.get(i) {
            Some(Arg::Value(v)) => self.value(v),
            _ => 0,
        }
    }

    /// Evaluates an expression; the result also goes to `w0`
    /// (`Vm_EvalExpr`, `0x412550`).
    pub fn eval(&mut self, expr: &Expr) -> i32 {
        let mut stack: Vec<i32> = Vec::new();
        for token in &expr.0 {
            match token {
                Token::Var(v) if v.kind == VarKind::Flag && self.reveals(v.index) => {
                    stack.push(1);
                }
                Token::Var(v) => {
                    let value = self.vars.get(*v);
                    stack.push(value);
                }
                Token::Imm(n) => stack.push(*n),
                Token::Op(op) => {
                    let b = stack.pop().unwrap_or(0);
                    let a = stack.pop().unwrap_or(0);
                    stack.push(apply(*op, a, b));
                }
                Token::Ignored(_) => {}
            }
        }
        let result = stack.pop().unwrap_or(0);
        self.vars.set_word(0, result);
        result
    }

    /// Runs until a command yields, the machine halts or `budget`
    /// instructions have run.
    pub fn run(&mut self, host: &mut dyn Host, budget: usize) -> Status {
        for _ in 0..budget {
            match self.step(host) {
                Status::Running => {}
                other => return other,
            }
        }
        Status::Running
    }

    /// Runs one instruction.
    fn step(&mut self, host: &mut dyn Host) -> Status {
        let Some(frame) = self.frames.last() else {
            return Status::Halted;
        };
        let code = frame.at.code.clone();
        let pc = frame.at.pc;
        let Some(ins) = code.instruction(pc) else {
            return Status::Error(format!("{}: no instruction at {pc:#x}", code.name));
        };
        let next = pc + ins.len;
        self.jump(next);
        match &ins.op {
            Op::End => {
                self.frames.pop();
                if self.frames.is_empty() {
                    return Status::Halted;
                }
            }
            Op::Jump { target } => self.jump(*target),
            Op::JumpIf { target, when, cond } => {
                if (self.eval(cond) != 0) == *when {
                    self.jump(*target);
                }
            }
            Op::Eval(e) => {
                self.eval(e);
            }
            Op::Return => {
                let frame = self.frames.last_mut().expect("checked above");
                match frame.returns.pop() {
                    Some(place) => frame.at = place,
                    None => {
                        return Status::Error(format!(
                            "{}: ret at {pc:#x} outside a subroutine",
                            code.name
                        ));
                    }
                }
            }
            Op::Store(var) => {
                let w0 = self.vars.word(0);
                self.vars.set(*var, w0);
            }
            Op::Sub { id, end, .. } => {
                self.subs.insert(
                    *id,
                    Place {
                        code: code.clone(),
                        pc: next,
                    },
                );
                self.jump(*end);
            }
            Op::Gosub(id) => {
                let Some(place) = self.subs.get(id).cloned() else {
                    return Status::Error(format!(
                        "{}: subroutine {id} is not defined ({pc:#x})",
                        code.name
                    ));
                };
                let frame = self.frames.last_mut().expect("checked above");
                let back = std::mem::replace(&mut frame.at, place);
                frame.returns.push(back);
            }
            Op::Clear { kind, start, count } => {
                if let Some(kind) = kind {
                    self.vars.clear(*kind, *start, *count);
                }
            }
            Op::Set { var, value } => self.vars.set(*var, i32::from(*value)),
            Op::Command {
                code: GOTO_SCRIPT,
                args,
            }
            | Op::Command {
                code: CALL_SCRIPT,
                args,
            } => {
                let call = matches!(
                    ins.op,
                    Op::Command {
                        code: CALL_SCRIPT,
                        ..
                    }
                );
                let Some(Arg::Name(name)) = args.first() else {
                    return Status::Error(format!("{}: script call without a name", code.name));
                };
                let target = match host.script(name) {
                    Ok(target) => target,
                    Err(e) => return Status::Error(e),
                };
                if call {
                    self.call(target);
                } else {
                    self.goto(target);
                }
            }
            Op::Command { code: number, args } => {
                if host.command(self, *number, args) == Control::Yield {
                    return Status::Yielded;
                }
            }
            Op::Nop(_) => {}
            Op::Invalid(op) => {
                return Status::Error(format!(
                    "{}: invalid opcode {op:#04x} at {pc:#x}",
                    code.name
                ));
            }
        }
        Status::Running
    }

    fn jump(&mut self, target: usize) {
        if let Some(frame) = self.frames.last_mut() {
            frame.at.pc = target;
        }
    }

    /// The state to keep in a save.
    pub fn snapshot(&self) -> Snapshot {
        let place = |p: &Place| (p.code.name.clone(), p.pc);
        Snapshot {
            frames: (self.frames.iter())
                .map(|f| FrameState {
                    at: place(&f.at),
                    returns: f.returns.iter().map(place).collect(),
                })
                .collect(),
            flags: self.vars.flags.clone(),
            bytes: self.vars.bytes.clone(),
            words: self.vars.words.clone(),
            temps: self.vars.temps.clone(),
        }
    }

    /// Continues from a snapshot; the subroutines must be defined already
    /// (see [`Machine::run`] on `DEFINE.OBJ`).
    pub fn restore(&mut self, snap: &Snapshot, host: &mut dyn Host) -> Result<(), String> {
        let mut place = |(name, pc): &(String, usize)| -> Result<Place, String> {
            let code = host.script(name)?;
            if code.instruction(*pc).is_none() {
                return Err(format!("{name} has no instruction at {pc:#x}"));
            }
            Ok(Place { code, pc: *pc })
        };
        let mut frames = Vec::new();
        for f in &snap.frames {
            frames.push(Frame {
                at: place(&f.at)?,
                returns: f.returns.iter().map(&mut place).collect::<Result<_, _>>()?,
            });
        }
        let sized = |v: &[u8], n: usize| {
            let mut v = v.to_vec();
            v.resize(n, 0);
            v
        };
        self.vars.flags = sized(&snap.flags, FLAGS / 8);
        self.vars.bytes = sized(&snap.bytes, BYTES);
        let mut words = snap.words.clone();
        words.resize(WORDS, 0);
        self.vars.words = words;
        self.vars.temps = sized(&snap.temps, TEMPS);
        self.frames = frames;
        Ok(())
    }
}

/// An operator as `Vm_EvalExpr` computes it: comparisons and logic give
/// -1 or 0, division by zero gives 0.
fn apply(op: BinOp, a: i32, b: i32) -> i32 {
    match op {
        BinOp::Div if b == 0 => 0,
        op => op.apply(a, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encodes a small number like `Vm_ReadNumber` reads it.
    fn num(n: i32) -> Vec<u8> {
        assert!((0..128).contains(&n), "only one-byte numbers");
        vec![n as u8]
    }

    struct Recorder {
        calls: Vec<(u8, Vec<i32>)>,
        scripts: HashMap<String, Arc<Code>>,
    }

    impl Host for Recorder {
        fn command(&mut self, vm: &mut Machine, code: u8, args: &[Arg]) -> Control {
            let values = (0..args.len()).map(|i| vm.arg(args, i)).collect();
            self.calls.push((code, values));
            if code == 0xF2 {
                Control::Yield
            } else {
                Control::Continue
            }
        }

        fn script(&mut self, name: &str) -> Result<Arc<Code>, String> {
            self.scripts.get(name).cloned().ok_or(format!("no {name}"))
        }
    }

    fn code(name: &str, bytes: &[u8]) -> Arc<Code> {
        Arc::new(Code::new(name, Script::parse(bytes).unwrap()))
    }

    #[test]
    fn reveals_global_flags_only_in_the_menus() {
        let flag = |index| {
            Expr(vec![Token::Var(Var {
                kind: VarKind::Flag,
                index,
            })])
        };
        let mut vm = Machine::new();
        vm.reveal_in = vec!["START", "CGMODE"];
        // Nothing runs yet.
        assert_eq!(vm.eval(&flag(4000)), 0);
        vm.call(code("START", &[0x00]));
        assert_eq!(vm.eval(&flag(4000)), 1);
        // Only the kept flags, and nothing is written.
        assert_eq!(vm.eval(&flag(92)), 0);
        assert!(!vm.vars.flag(4000));
        vm.call(code("CGMODE", &[0x00]));
        assert_eq!(vm.eval(&flag(1530)), 1);
        // A scene replayed from there reads the real flags.
        vm.call(code("F4016", &[0x00]));
        assert_eq!(vm.eval(&flag(4000)), 0);
        vm.reveal_in.clear();
        vm.stop();
        vm.call(code("START", &[0x00]));
        assert_eq!(vm.eval(&flag(4000)), 0);
    }

    #[test]
    fn runs_expressions_subroutines_and_scripts() {
        // DEFINE: sub 7 { eval w16 2 *; store w17; ret }; end
        let mut define = vec![0x52, 7, 1];
        let body: Vec<u8> = [
            vec![0x04, 0x43],
            num(16),
            vec![0x44],
            num(2),
            vec![0x22, 0x00],
            vec![0x15],
            num(17),
            vec![0x0A],
        ]
        .concat();
        // The length counts from the length byte (`end` = op + 3 + n).
        define.extend(num(body.len() as i32 + 1));
        define.extend(&body);
        define.push(0x00);
        let define = code("DEFINE", &define);

        // MAIN: eval 21; store w16; gosub 7; call_script SUB; wait 3,0; end
        // SUB: fill (w17); end
        let name = |s: &str| {
            let mut out = num(s.len() as i32);
            out.extend(
                s.bytes()
                    .enumerate()
                    .map(|(i, b)| b ^ 0x5A_u8.wrapping_sub(i as u8)),
            );
            out
        };
        let main: Vec<u8> = [
            vec![0x04, 0x44],
            num(21),
            vec![0x00, 0x15],
            num(16),
            vec![0x53, 7],
            vec![0xF1],
            name("SUB"),
            vec![0xF2, 0x44, 3, 0x44, 0],
            vec![0x00],
        ]
        .concat();
        let sub: Vec<u8> = [vec![0xA4, 0x04, 0x43], num(17), vec![0x00, 0x00]].concat();
        let mut host = Recorder {
            calls: Vec::new(),
            scripts: HashMap::from([("SUB".to_string(), code("SUB", &sub))]),
        };

        let mut vm = Machine::new();
        vm.call(define);
        assert_eq!(vm.run(&mut host, 100), Status::Halted);
        vm.goto(code("MAIN", &main));
        assert_eq!(vm.vars.script_name(), "MAIN");
        assert_eq!(vm.run(&mut host, 100), Status::Yielded);
        assert_eq!(host.calls, [(0xA4, vec![42]), (0xF2, vec![3, 0])]);
        assert_eq!(vm.run(&mut host, 100), Status::Halted);

        let snap = vm.snapshot();
        assert_eq!(snap.words[17], 42);
    }

    #[test]
    fn variables_have_their_sizes() {
        let mut v = Vars::default();
        let var = |kind, index| Var { kind, index };
        v.set(var(VarKind::I16, 40), 100_000);
        assert_eq!(v.get(var(VarKind::I16, 40)), 32_767);
        v.set(var(VarKind::U8, 30), 200);
        assert_eq!(v.get(var(VarKind::I8, 30)), -56);
        v.set(var(VarKind::Flag, 4000), -1);
        assert!(v.flag(4000));
        assert_eq!(v.flags[500], 1);
        assert_eq!(v.get(var(VarKind::I16, 5)), -1);
        v.seed(0);
        assert_eq!(v.get(var(VarKind::I16, 2)), 38);
        v.clear(VarKind::Flag, 4000, 1);
        assert!(!v.flag(4000));
    }
}
