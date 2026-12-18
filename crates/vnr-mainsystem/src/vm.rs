//! The script machine of `runscrmod.dll` (`FUN_10005830`, the copy of the
//! loop the engine runs; `FUN_10004df0` is an older one), instruction by
//! instruction. Notes in VNTools-rs `overflow-mainsystem/FORMATS.md`,
//! "Scripts".
//!
//! In the original the machine runs on a thread of its own, and each
//! command call (opcode 16) waits until `scrth.dll` has carried the
//! command out: a `Putmes` returns once the message was clicked. Here
//! [`Machine::run`] returns at a call the host cannot finish at once
//! ([`Flow::Wait`]); the game keeps the machine still until the wait is
//! over. A save made meanwhile is taken after the call, as the original's
//! (`FUN_1000cd60` saves the machine as it waits inside the call).
//!
//! The stack holds typed 8-byte entries (`FUN_10001d50`): an integer
//! (type 0), a string (1) or a reference to a variable (2). Variables are
//! 0x800 typed slots: `system[0..0x400]`, which commands use to hand back
//! results, and the script's own variables from 0x400 on, named by the
//! script's variable table.
//!
//! The script's own variables are global by name: every store of an
//! integer into one records `name = value` in a map (opcode 4,
//! `FUN_10005830`), and loading a script sets each of its variables from
//! that map, or 0 (`FUN_100047f0`). So `Change` keeps the story's flags
//! across scripts. Storing a string drops the name from the map.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use overflow_mainsystem::script::{Comparison, Insn, Script, USER_VARIABLES, VarMode};
use overflow_mainsystem::text::{Issue, Translation};
use serde::{Deserialize, Serialize};

/// Variable slots: `this + 0x98` to `this + 0x4098`, 8 bytes each.
pub const SLOTS: usize = 0x800;
/// Bytes of read-message bits per script (`+0x40cc`, a `.BIT` file).
pub const READ_BYTES: usize = 0x200;
/// Entries of the stack (`this + 0x2098`... the stack shares the object;
/// far more than any script needs).
const STACK_LIMIT: usize = 0x400;

/// A value on the stack or in a variable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Value {
    Int(i32),
    Str(String),
    /// A reference to variable slot n (opcode 1).
    Ref(u32),
}

impl Default for Value {
    fn default() -> Self {
        Self::Int(0)
    }
}

impl Value {
    /// The value as an integer (`FUN_10001e40`): a string or a reference
    /// is an error the original only logs; it then reads as 1.
    pub fn int(&self) -> i32 {
        match self {
            Self::Int(n) => *n,
            _ => 1,
        }
    }

    /// Whether the value counts as true for the jumps (`FUN_10001eb0`):
    /// anything but the integer 0.
    pub fn truthy(&self) -> bool {
        !matches!(self, Self::Int(0))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// The scripts of `SCRIPT.cmp`, by name without folder or extension,
/// lowercase (`pror1`).
#[derive(Debug, Default, Clone)]
pub struct Library {
    scripts: HashMap<String, Arc<Script>>,
}

/// The key of a script name as `Change` or the pack gives it
/// (`SCRIPT/pror1.scr`, `pror1`), the same the translations use.
pub use overflow_mainsystem::text::script_key;

impl Library {
    pub fn add(&mut self, name: &str, script: Script) {
        self.scripts.insert(script_key(name), Arc::new(script));
    }

    pub fn get(&self, name: &str) -> Option<&Arc<Script>> {
        self.scripts.get(&script_key(name))
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.scripts.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.scripts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty()
    }

    /// A copy with the texts of `translation`, and the problems found.
    pub fn translated_by(&self, translation: &Translation) -> (Self, Vec<Issue>) {
        let mut issues = translation.unknown_scripts(self.names());
        let mut out = Self::default();
        for (name, script) in &self.scripts {
            let mut s = Script::clone(script);
            issues.extend(translation.apply(name, &mut s).1);
            out.scripts.insert(name.clone(), Arc::new(s));
        }
        (out, issues)
    }
}

/// What a command asks of the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flow {
    /// Done; go on.
    Continue,
    /// The command takes time: stop until [`Machine::resumed`].
    Wait,
    /// `Change`: run this script from its start.
    Change(String),
}

/// Why [`Machine::run`] returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// A command is waiting.
    Wait,
    /// The step budget ran out.
    Budget,
    /// The script ended (opcode 12), or there is none: the game is over
    /// (state `0xe6`, back to the title).
    End,
}

/// The engine side of the machine: the commands of `scrth.dll`.
pub trait Host {
    /// Command `name` with the arguments after the name.
    fn call(&mut self, vm: &mut Machine, name: &str, args: &[Value]) -> Flow;
}

/// What a save keeps of the machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub script: String,
    pub ip: usize,
    pub stack: Vec<Value>,
    /// Slots that are not integer 0, by number.
    pub slots: BTreeMap<u32, Value>,
    pub named: BTreeMap<String, i32>,
    pub message: Option<u32>,
}

/// The machine.
#[derive(Debug, Clone)]
pub struct Machine {
    library: Arc<Library>,
    /// The running script's key and code.
    name: String,
    script: Option<Arc<Script>>,
    ip: usize,
    stack: Vec<Value>,
    slots: Vec<Value>,
    /// The named-value map (`this + 0x6c`).
    named: BTreeMap<String, i32>,
    /// Read bits of each script (`.BIT`), by script key.
    pub read: HashMap<String, Vec<u8>>,
    /// The last `message n` (`+0x40a8`) and whether it had been read
    /// before (`+0x40ac`).
    message: Option<u32>,
    message_was_read: bool,
    /// Problems reported once.
    reported: Vec<String>,
}

impl Machine {
    pub fn new(library: Arc<Library>) -> Self {
        Self {
            library,
            name: String::new(),
            script: None,
            ip: 0,
            stack: Vec::new(),
            slots: vec![Value::Int(0); SLOTS],
            named: BTreeMap::new(),
            read: HashMap::new(),
            message: None,
            message_was_read: false,
            reported: Vec::new(),
        }
    }

    pub fn library(&self) -> &Arc<Library> {
        &self.library
    }

    /// Uses other texts (a translation) for the scripts; the running one
    /// keeps its place.
    pub fn set_library(&mut self, library: Arc<Library>) {
        if let Some(s) = library.get(&self.name) {
            self.script = Some(s.clone());
        }
        self.library = library;
    }

    /// The running script's key.
    pub fn script_name(&self) -> &str {
        &self.name
    }

    pub fn script(&self) -> Option<&Arc<Script>> {
        self.script.as_ref()
    }

    pub fn ip(&self) -> usize {
        self.ip
    }

    /// Clears everything for a new game.
    pub fn reset(&mut self) {
        self.name.clear();
        self.script = None;
        self.ip = 0;
        self.stack.clear();
        self.slots.iter_mut().for_each(|v| *v = Value::Int(0));
        self.named.clear();
        self.message = None;
        self.message_was_read = false;
    }

    /// Loads `name` and starts it from its first instruction
    /// (`FUN_100047f0`): its variables come from the named values. Returns
    /// false if there is no such script.
    pub fn load(&mut self, name: &str) -> bool {
        let key = script_key(name);
        let Some(script) = self.library.get(&key).cloned() else {
            self.report(format!("script {name} not found"));
            return false;
        };
        for (i, var) in script.variables.iter().enumerate() {
            let slot = USER_VARIABLES as usize + i;
            if slot < SLOTS {
                self.slots[slot] = Value::Int(self.named.get(var).copied().unwrap_or(0));
            }
        }
        self.name = key;
        self.script = Some(script);
        self.ip = 0;
        self.stack.clear();
        true
    }

    /// Integer `system[n]` (results of commands).
    pub fn system(&self, n: u32) -> i32 {
        self.slots.get(n as usize).map_or(0, Value::int)
    }

    /// Sets `system[n]` (`set_system_value`, `FUN_10005f20`).
    pub fn set_system(&mut self, n: u32, value: i32) {
        if let Some(slot) = self.slots.get_mut(n as usize) {
            *slot = Value::Int(value);
        }
    }

    /// A named value of the scripts' variables.
    pub fn named(&self, name: &str) -> Option<i32> {
        self.named.get(name).copied()
    }

    /// Whether the last `message n` had been read before (skip of read
    /// text only).
    pub fn message_was_read(&self) -> bool {
        self.message_was_read
    }

    /// The last message number and the script it belongs to.
    pub fn message(&self) -> Option<(&str, u32)> {
        self.message.map(|n| (self.name.as_str(), n))
    }

    /// Whether message `n` of `script` is marked read.
    pub fn is_read(&self, script: &str, n: u32) -> bool {
        let byte = (n / 8) as usize;
        (self.read.get(&script_key(script)))
            .and_then(|b| b.get(byte))
            .is_some_and(|b| b & (1 << (n % 8)) != 0)
    }

    /// Opcode 21 (`FUN_10001f50`): remembers whether the message was read
    /// and marks it. Numbers past the 0x200 bytes are left alone.
    fn mark_message(&mut self, n: u32) {
        self.message = Some(n);
        let byte = (n / 8) as usize;
        if byte >= READ_BYTES {
            self.message_was_read = false;
            return;
        }
        let bits = (self.read.entry(self.name.clone())).or_insert_with(|| vec![0; READ_BYTES]);
        if bits.len() < READ_BYTES {
            bits.resize(READ_BYTES, 0);
        }
        let mask = 1 << (n % 8);
        self.message_was_read = bits[byte] & mask != 0;
        bits[byte] |= mask;
    }

    fn report(&mut self, what: String) {
        if !self.reported.contains(&what) {
            eprintln!("{what}");
            self.reported.push(what);
        }
    }

    fn pop(&mut self) -> Value {
        self.stack.pop().unwrap_or_default()
    }

    fn push(&mut self, value: Value) {
        if self.stack.len() < STACK_LIMIT {
            self.stack.push(value);
        }
    }

    /// The slot an instruction names (opcodes 0 and 1).
    fn slot(&mut self, a: u32, mode: VarMode) -> Option<u32> {
        match mode {
            VarMode::Direct => Some(a),
            VarMode::Indexed => {
                let i = self.pop().int();
                Some(a.wrapping_add_signed(i))
            }
            VarMode::Array(_) => {
                // Arrays point at memory the scripts never set up; the one
                // array reference in the scripts (729ka.scr) is a compiler
                // slip. Its index is popped and the value reads as 0.
                self.pop();
                None
            }
        }
    }

    fn store(&mut self, slot: u32, value: Value) {
        let Some(cell) = self.slots.get_mut(slot as usize) else {
            return;
        };
        *cell = value.clone();
        let Some(i) = slot.checked_sub(USER_VARIABLES) else {
            return;
        };
        let Some(name) = self
            .script
            .as_ref()
            .and_then(|s| s.variables.get(i as usize))
        else {
            return;
        };
        let name = name.clone();
        match value {
            Value::Int(n) => {
                self.named.insert(name, n);
            }
            _ => {
                self.named.remove(&name);
            }
        }
    }

    /// Runs until a command waits, the script ends or `budget`
    /// instructions have run.
    pub fn run(&mut self, host: &mut dyn Host, budget: usize) -> Stop {
        for _ in 0..budget {
            let Some(script) = self.script.clone() else {
                return Stop::End;
            };
            let Some(&[op, a, b]) = script.code.get(self.ip) else {
                return Stop::End;
            };
            self.ip += 1;
            match Insn::decode(op, a, b) {
                Insn::PushVar(a, mode) => {
                    let v = match self.slot(a, mode) {
                        Some(s) => self.slots.get(s as usize).cloned().unwrap_or_default(),
                        None => Value::Int(0),
                    };
                    self.push(v);
                }
                Insn::PushRef(a, mode) => {
                    let v = match self.slot(a, mode) {
                        Some(s) => Value::Ref(s),
                        None => Value::Int(0),
                    };
                    self.push(v);
                }
                Insn::PushInt(n) => self.push(Value::Int(n)),
                Insn::PushStr(i) => {
                    let s = script.strings.get(i as usize).cloned().unwrap_or_default();
                    self.push(Value::Str(s));
                }
                Insn::Pop => {
                    self.pop();
                }
                Insn::Set => {
                    let value = self.pop();
                    if let Value::Ref(slot) = self.pop() {
                        self.store(slot, value.clone());
                    }
                    self.push(value);
                }
                Insn::Add | Insn::Sub | Insn::Mul | Insn::Div | Insn::Mod => {
                    let right = self.pop().int();
                    let left = self.pop().int();
                    let v = match Insn::decode(op, a, b) {
                        Insn::Add => left.wrapping_add(right),
                        Insn::Sub => left.wrapping_sub(right),
                        Insn::Mul => left.wrapping_mul(right),
                        // Division by zero raises in the original.
                        Insn::Div => left.checked_div(right).unwrap_or(0),
                        _ => left.checked_rem(right).unwrap_or(0),
                    };
                    self.push(Value::Int(v));
                }
                Insn::Neg => {
                    let v = self.pop().int();
                    self.push(Value::Int(v.wrapping_neg()));
                }
                Insn::Cmp(c) => {
                    let right = self.pop().int();
                    let left = self.pop().int();
                    let v = match c {
                        Comparison::Eq => left == right,
                        Comparison::Ne => left != right,
                        Comparison::Lt => left < right,
                        Comparison::Le => left <= right,
                        Comparison::Gt => left > right,
                        Comparison::Ge => left >= right,
                        // The original pushes nothing for an unknown one.
                        Comparison::Other(_) => continue,
                    };
                    self.push(Value::Int(i32::from(v)));
                }
                Insn::End => {
                    self.stack.clear();
                    self.script = None;
                    self.name.clear();
                    return Stop::End;
                }
                Insn::Jump(to) => self.ip = to as usize,
                Insn::JumpIfZero(to, keep) => {
                    if !self.pop().truthy() {
                        if keep {
                            self.push(Value::Int(0));
                        }
                        self.ip = to as usize;
                    }
                }
                Insn::JumpIfNotZero(to, keep) => {
                    if self.pop().truthy() {
                        if keep {
                            self.push(Value::Int(1));
                        }
                        self.ip = to as usize;
                    }
                }
                Insn::Call(n) => {
                    let n = (n as usize).min(self.stack.len());
                    let mut args = self.stack.split_off(self.stack.len() - n);
                    // The original pushes the last value it popped; the
                    // scripts always drop it.
                    self.push(Value::Int(0));
                    if args.is_empty() {
                        continue;
                    }
                    let head = args.remove(0);
                    let Value::Str(name) = head else {
                        self.report(format!(
                            "{}: a call at {} has no command name",
                            self.name,
                            self.ip - 1
                        ));
                        continue;
                    };
                    match host.call(self, &name, &args) {
                        Flow::Continue => {}
                        Flow::Wait => return Stop::Wait,
                        Flow::Change(to) => {
                            if !self.load(&to) {
                                return Stop::End;
                            }
                        }
                    }
                }
                Insn::Call2(n) => {
                    let n = (n as usize).min(self.stack.len());
                    self.stack.truncate(self.stack.len() - n);
                }
                Insn::Message(n) => self.mark_message(n),
                Insn::Line(_) | Insn::Op14(_) | Insn::Unknown(..) => {}
            }
        }
        Stop::Budget
    }

    /// The machine goes on after a wait.
    pub fn resumed(&mut self) {}

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            script: self.name.clone(),
            ip: self.ip,
            stack: self.stack.clone(),
            slots: (self.slots.iter().enumerate())
                .filter(|(_, v)| **v != Value::Int(0))
                .map(|(i, v)| (i as u32, v.clone()))
                .collect(),
            named: self.named.clone(),
            message: self.message,
        }
    }

    /// Continues from a snapshot; false if its script is gone.
    pub fn restore(&mut self, snap: &Snapshot) -> bool {
        let Some(script) = self.library.get(&snap.script).cloned() else {
            return false;
        };
        self.name = script_key(&snap.script);
        self.script = Some(script);
        self.ip = snap.ip;
        self.stack = snap.stack.clone();
        self.slots.iter_mut().for_each(|v| *v = Value::Int(0));
        for (&i, v) in &snap.slots {
            if let Some(s) = self.slots.get_mut(i as usize) {
                *s = v.clone();
            }
        }
        self.named = snap.named.clone();
        self.message = snap.message;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(vars: &[&str], strings: &[&str], code: &[[u32; 3]]) -> Script {
        Script {
            sources: vec!["test".into()],
            variables: vars.iter().map(|s| s.to_string()).collect(),
            strings: strings.iter().map(|s| s.to_string()).collect(),
            code: code.to_vec(),
        }
    }

    #[derive(Default)]
    struct Log(Vec<(String, Vec<Value>)>);

    impl Host for Log {
        fn call(&mut self, vm: &mut Machine, name: &str, args: &[Value]) -> Flow {
            self.0.push((name.to_string(), args.to_vec()));
            match name {
                "Getflag" => {
                    vm.set_system(33, 1);
                    Flow::Continue
                }
                "Putmes" => Flow::Wait,
                "Change" => Flow::Change(args[0].as_str().unwrap().to_string()),
                _ => Flow::Continue,
            }
        }
    }

    const PUSH_INT: u32 = 2;

    #[test]
    fn commands_get_their_arguments_and_results_come_back() {
        let a = script(
            &["x"],
            &["Getflag", "Putmes", "Change", "b"],
            &[
                [PUSH_INT, 2, 0], // "Getflag"
                [PUSH_INT, 1, 7],
                [16, 2, 0],
                [3, 0, 0],
                [1, 0x400, 1], // ref x
                [PUSH_INT, 1, 33],
                [0, 0, 2], // system[0 + 33]
                [4, 0, 0],
                [3, 0, 0],
                [PUSH_INT, 2, 1], // "Putmes"
                [16, 1, 0],
                [3, 0, 0],
                [PUSH_INT, 2, 2], // "Change" "b"
                [PUSH_INT, 2, 3],
                [16, 2, 0],
            ],
        );
        let b = script(&["y", "x"], &[], &[[PUSH_INT, 1, 0], [12, 0, 0]]);
        let mut lib = Library::default();
        lib.add("SCRIPT/a.scr", a);
        lib.add("b", b);
        let mut vm = Machine::new(Arc::new(lib));
        assert!(vm.load("a"));
        let mut host = Log::default();
        assert_eq!(vm.run(&mut host, 100), Stop::Wait);
        assert_eq!(host.0[0], ("Getflag".into(), vec![Value::Int(7)]));
        assert_eq!(vm.named("x"), Some(1));
        assert_eq!(vm.run(&mut host, 100), Stop::End);
        assert_eq!(vm.script_name(), "");
        // "x" came across by name into slot 0x401 of b.
        assert_eq!(host.0.last().unwrap().0, "Change");
    }

    #[test]
    fn variables_load_by_name() {
        let b = script(&["y", "x"], &[], &[[12, 0, 0]]);
        let mut lib = Library::default();
        lib.add("b", b);
        let mut vm = Machine::new(Arc::new(lib));
        vm.named.insert("x".into(), 5);
        assert!(vm.load("b"));
        assert_eq!(vm.slots[0x401], Value::Int(5));
        assert_eq!(vm.slots[0x400], Value::Int(0));
    }

    #[test]
    fn comparisons_take_left_then_right() {
        let s = script(
            &["r"],
            &[],
            &[
                [1, 0x400, 1],
                [PUSH_INT, 1, 2],
                [PUSH_INT, 1, 3],
                [11, 0x23, 0], // 2 < 3
                [4, 0, 0],
                [12, 0, 0],
            ],
        );
        let mut lib = Library::default();
        lib.add("s", s);
        let mut vm = Machine::new(Arc::new(lib));
        vm.load("s");
        vm.run(&mut Log::default(), 100);
        assert_eq!(vm.named("r"), Some(1));
    }

    #[test]
    fn messages_are_marked_read() {
        let s = script(
            &[],
            &[],
            &[[21, 9, 0], [21, 9, 0], [21, 99_999, 0], [12, 0, 0]],
        );
        let mut lib = Library::default();
        lib.add("s", s);
        let mut vm = Machine::new(Arc::new(lib));
        vm.load("s");
        let mut host = Log::default();
        vm.ip = 0;
        // One instruction at a time.
        vm.run(&mut host, 1);
        assert!(!vm.message_was_read());
        vm.run(&mut host, 1);
        assert!(vm.message_was_read());
        assert!(vm.is_read("s", 9));
        vm.run(&mut host, 1);
        assert!(!vm.message_was_read());
    }
}
