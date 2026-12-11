//! The script VM of `OF_ADV3.EXE` (`FUN_00404694`), instruction by
//! instruction. Notes in VNTools-rs `overflow-adv3/FORMATS.md`, "Script VM"
//! and "VM details that matter to a reimplementation".
//!
//! The original runs the VM inside a loop and its `sys` handlers block
//! (a message waits for the click inside `sys 01`). Here [`Machine::run`]
//! returns when a handler asks to wait ([`Flow::Wait`]); the game then
//! keeps the machine still until the wait is over. A save made meanwhile
//! is taken as if the `sys` had not run yet ([`Machine::snapshot`]), so a
//! load shows the message (or menu) again.

use std::collections::HashMap;
use std::sync::Arc;

use overflow_adv3::expr::{self, ExprError};
use overflow_adv3::script::Script;
use overflow_adv3::text::{self, Issue, Translation};
use serde::{Deserialize, Serialize};

/// Entries of the stack (`DAT_0047899c`, 0x80000 bytes of 8-byte entries).
const STACK_SIZE: usize = 0x10000;
/// Entries of the text log (`DAT_0047b3a4`); the count wraps to 0.
const TEXT_LOG_SIZE: usize = 0x80;
/// Words of the variable table (`DAT_00478998`, 0x40000 bytes).
const VARIABLES: usize = 0x10000;
/// Slots of the flag block (`SAVEFL.SAV`, `DAT_006adb28`).
pub const FLAGS: usize = 0x1000;
/// Entries of the script call stack of `sys 1c` (`DAT_006d89e2`).
const CALL_STACK: usize = 500;

/// Value kinds in bits 16-19 of the accumulator and of `sys` arguments.
pub const KIND_NUMBER: u32 = 0;
pub const KIND_VARIABLE: u32 = 1;
pub const KIND_STRING: u32 = 2;
/// The kind of a return entry pushed by `sys` and `usr`.
const KIND_RETURN: u32 = 4;

/// The kind of a value (bits 16-19).
pub fn kind(value: u32) -> u32 {
    (value >> 16) & 0xf
}

/// The string table id of a string value (bits 20-31).
pub fn table(value: u32) -> u16 {
    (value >> 20) as u16
}

/// The scripts of `PACK\SCRIPT.DAT`, by name and by id.
#[derive(Debug, Default)]
pub struct Library {
    scripts: HashMap<String, Arc<Script>>,
    names: HashMap<u16, String>,
}

impl Library {
    /// Adds a script under its member name (`start.obj`).
    pub fn add(&mut self, name: &str, script: Script) {
        let key = name.to_ascii_lowercase();
        self.names.insert(script.id, name.to_string());
        self.scripts.insert(key, Arc::new(script));
    }

    /// The script named `name`, ignoring case (`lstrcmpiA` in the pack
    /// lookup `FUN_0041cb7a`).
    pub fn get(&self, name: &str) -> Option<&Arc<Script>> {
        self.scripts.get(&name.to_ascii_lowercase())
    }

    /// The member name of the script with `id` (`FUN_0041ca63`).
    pub fn name(&self, id: u16) -> Option<&str> {
        self.names.get(&id).map(String::as_str)
    }

    /// String `index` of table `id`, or empty (the engine's `""` at
    /// `0x44d4ac`) when there is none.
    pub fn string(&self, id: u16, index: u16) -> &[u8] {
        self.names
            .get(&id)
            .and_then(|n| self.get(n))
            .and_then(|s| s.string(index))
            .unwrap_or(&[])
    }

    /// Like [`Library::string`], decoded from Shift-JIS, or its
    /// translation.
    pub fn text(&self, id: u16, index: u16) -> String {
        if let Some(t) = self.script_of(id).filter(|s| s.has_replacement(index)) {
            return t.text(index).unwrap_or_default();
        }
        let bytes = self.string(id, index);
        encoding_rs::SHIFT_JIS.decode(bytes).0.into_owned()
    }

    /// Whether string `index` of table `id` is shown translated.
    pub fn translated(&self, id: u16, index: u16) -> bool {
        self.script_of(id).is_some_and(|s| s.has_replacement(index))
    }

    fn script_of(&self, id: u16) -> Option<&Arc<Script>> {
        self.names.get(&id).and_then(|n| self.get(n))
    }

    /// A copy of the library with the texts of `translation` (none: the
    /// original texts). Returns the problems found, by script.
    pub fn translated_by(&self, translation: Option<&Translation>) -> (Self, Vec<Issue>) {
        let originals: Vec<(&String, Script)> = self
            .names
            .values()
            .filter_map(|n| {
                let mut s = Script::clone(self.get(n)?);
                s.clear_texts();
                Some((n, s))
            })
            .collect();
        let functions = text::Library::from_scripts(originals.iter().map(|(_, s)| s));
        let mut issues = Vec::new();
        if let Some(t) = translation {
            issues.extend(t.unknown_scripts(self.names.values().map(String::as_str)));
        }
        let mut out = Self::default();
        for (name, mut script) in originals {
            if let Some(t) = translation {
                issues.extend(t.apply(name, &mut script, &functions).1);
            }
            out.add(name, script);
        }
        (out, issues)
    }

    /// All the scripts' names.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.values().map(String::as_str)
    }
}

/// Which context the VM runs in (`DAT_0047b7a8`): one of the three loaded
/// scripts or the copy kept in a function slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// The current script (`DAT_006d89c0`), replaced by `sys 10`/`1c`/`1d`.
    Main,
    /// `lib.obj` (`DAT_006d8984`), loaded once at start-up.
    Lib,
    /// `sub.obj` (`DAT_006d89a2`), loaded once at start-up.
    Sub,
    /// Function slot `n` (`DAT_004789b4 + n * 0x2a`).
    Function(u8),
}

/// A script context: the script and its program counter (0x1a bytes in the
/// engine: id, code, size, string count, code start, pc).
#[derive(Debug, Clone)]
struct Context {
    script: Arc<Script>,
    pc: u32,
}

/// A function slot (`DAT_004789a4 + n * 0x2a`).
#[derive(Debug, Clone)]
struct Slot {
    params: i16,
    entry: u16,
    end: u16,
    context: Context,
}

/// A stack entry: the value and, for return entries, the context to return
/// to (the engine keeps a pointer in the second word).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Entry {
    pub value: u32,
    pub place: Option<Place>,
}

/// What a `sys` handler tells the VM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Go on with the next instruction.
    Continue,
    /// Stop after this instruction; the game resumes the machine later.
    Wait,
}

/// Why [`Machine::run`] returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// A handler asked to wait.
    Wait,
    /// `halt`, or no context to run (the engine's runner then resets the
    /// stage and loads `start.obj` again, `FUN_00436500`).
    Halt,
    /// The step budget ran out (a script that loops without waiting).
    Budget,
}

/// What the engine supplies to the VM: the `sys` handlers and the values of
/// the getter's special indices (`var_get_special_or_flag`).
pub trait Host {
    /// Runs `sys id` with its arguments (deepest first, the engine's
    /// `args[0]`). The arguments stay on the stack.
    fn sys(&mut self, vm: &mut Machine, id: u8, args: &[u32]) -> Flow;

    /// The value of a getter index that is not a flag: 1-7, 0x1e-0x23 and
    /// 0x28-0x47 (`var_get_special_or_flag`). `None` reads the flag block.
    fn special(&self, index: u16) -> Option<i32>;

    /// A script was loaded as the current one (`script_load_named`).
    fn loaded(&mut self, _name: &str) {}
}

/// Everything that a save keeps of the VM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub main: String,
    pub pc: u32,
    pub place: Option<Place>,
    /// Program counters of the function slots in use.
    pub slots: Vec<(u8, u32)>,
    pub accumulator: u32,
    pub stack: Vec<Entry>,
    pub text: Vec<(u16, u16)>,
    /// Non-zero words of the variable table.
    pub variables: Vec<(u16, u32)>,
    pub calls: Vec<(u16, u32)>,
    pub seed: u32,
}

/// The VM state.
pub struct Machine {
    library: Arc<Library>,
    main: Option<Context>,
    lib: Option<Context>,
    sub: Option<Context>,
    slots: Vec<Option<Slot>>,
    place: Option<Place>,
    accumulator: u32,
    stack: Vec<Entry>,
    text: Vec<(u16, u16)>,
    variables: Vec<u32>,
    /// The flag block (`SAVEFL.SAV`): class-5 variables.
    pub flags: Vec<i32>,
    calls: Vec<(u16, u32)>,
    seed: u32,
    /// Errors the engine would print as `ERROR n`, with the place.
    pub errors: Vec<(String, u32, u32)>,
    /// The state just before the `sys` that asked to wait.
    resume: Option<Snapshot>,
}

impl Machine {
    /// The VM after `sys_init_handlers`: `sub.obj`, `lib.obj` and
    /// `start.obj` loaded, in that order.
    pub fn new(library: Arc<Library>, seed: u32) -> Self {
        let mut vm = Self {
            library,
            main: None,
            lib: None,
            sub: None,
            slots: vec![None; 0x100],
            place: None,
            accumulator: 0,
            stack: Vec::new(),
            text: Vec::new(),
            variables: vec![0; VARIABLES],
            flags: vec![0; FLAGS],
            calls: Vec::new(),
            seed,
            errors: Vec::new(),
            resume: None,
        };
        if let Some(s) = vm.library.get("sub.obj").cloned() {
            vm.sub = Some(vm.install(&s));
            vm.place = Some(Place::Sub);
        }
        if let Some(s) = vm.library.get("lib.obj").cloned() {
            vm.lib = Some(vm.install(&s));
            vm.place = Some(Place::Lib);
        }
        vm.load_main("start.obj");
        vm
    }

    /// The library.
    pub fn library(&self) -> &Arc<Library> {
        &self.library
    }

    /// Changes the texts the machine shows (a translation): the code is
    /// the same, so it runs on.
    pub fn set_library(&mut self, library: Arc<Library>) {
        self.library = library;
    }

    /// `FUN_0040438c` for one script: fills the function slots from its
    /// table and empties the text log.
    fn install(&mut self, script: &Arc<Script>) -> Context {
        let context = Context {
            script: script.clone(),
            pc: 0,
        };
        for f in &script.functions {
            self.slots[usize::from(f.number)] = Some(Slot {
                params: f.params,
                entry: f.entry,
                end: f.end,
                context: context.clone(),
            });
        }
        self.text.clear();
        context
    }

    /// `script_load_named`: replaces the current script, falling back to
    /// `start.obj` when the name is not in the pack.
    pub fn load_main(&mut self, name: &str) -> String {
        // FUN_00404207 on the old context: its functions go away.
        if let Some(old) = self.main.take() {
            let id = old.script.id;
            for slot in &mut self.slots {
                if slot.as_ref().is_some_and(|s| s.context.script.id == id) {
                    *slot = None;
                }
            }
            if self.place == Some(Place::Main) {
                self.place = None;
            }
        }
        let (name, script) = match self.library.get(name) {
            Some(s) => (name.to_string(), s.clone()),
            None => match self.library.get("start.obj") {
                Some(s) => ("start.obj".to_string(), s.clone()),
                None => return String::new(),
            },
        };
        self.main = Some(self.install(&script));
        self.place = Some(Place::Main);
        name
    }

    /// The runner's reset after `halt` (`FUN_00432d04`): empty stack, text
    /// log and accumulator, then `start.obj`.
    pub fn restart(&mut self) {
        self.stack.clear();
        self.text.clear();
        self.accumulator = 0;
        self.calls.clear();
        self.resume = None;
        self.load_main("start.obj");
    }

    /// The name of the current script.
    pub fn script_name(&self) -> String {
        self.main
            .as_ref()
            .and_then(|c| self.library.name(c.script.id))
            .unwrap_or_default()
            .to_string()
    }

    fn context(&self, place: Place) -> Option<&Context> {
        match place {
            Place::Main => self.main.as_ref(),
            Place::Lib => self.lib.as_ref(),
            Place::Sub => self.sub.as_ref(),
            Place::Function(n) => self.slots[usize::from(n)].as_ref().map(|s| &s.context),
        }
    }

    fn context_mut(&mut self, place: Place) -> Option<&mut Context> {
        match place {
            Place::Main => self.main.as_mut(),
            Place::Lib => self.lib.as_mut(),
            Place::Sub => self.sub.as_mut(),
            Place::Function(n) => self.slots[usize::from(n)].as_mut().map(|s| &mut s.context),
        }
    }

    /// The current script and program counter, for traces.
    pub fn position(&self) -> Option<(String, u32)> {
        let place = self.place?;
        let c = self.context(place)?;
        Some((
            self.library.name(c.script.id).unwrap_or("?").to_string(),
            c.pc,
        ))
    }

    fn error(&mut self, code: u32) {
        let (script, pc) = self.position().unwrap_or_default();
        self.errors.push((script, pc, code));
    }

    // ----- stack (FUN_00404f0a, FUN_00404f7d, FUN_00404fee, FUN_0040503f)

    fn push(&mut self, entry: Entry) {
        if self.stack.len() + 1 >= STACK_SIZE {
            // The engine wraps its index to 0 and reports error 3.
            self.stack.clear();
            self.error(3);
        } else {
            self.stack.push(entry);
        }
    }

    fn pop(&mut self) -> Option<Entry> {
        let e = self.stack.pop();
        if e.is_none() {
            self.error(4);
        }
        e
    }

    /// Entry `n` from the top (1 is the top), `FUN_00404fee`.
    fn entry_from_top(&mut self, n: u32) -> Option<Entry> {
        let n = n as usize;
        if n <= self.stack.len() {
            // n == 0 reads the slot above the top, which is stale memory in
            // the engine; nothing in the scripts does it.
            Some(
                self.stack
                    .get(self.stack.len().wrapping_sub(n))
                    .copied()
                    .unwrap_or_default(),
            )
        } else {
            self.error(5);
            None
        }
    }

    /// Entry `n` above the top, `FUN_0040503f` (odd stack modes): stale
    /// memory in the engine, which nothing in the scripts reads.
    fn above_top(&mut self, n: u32) -> Option<Entry> {
        if self.stack.len() + n as usize > STACK_SIZE {
            self.error(6);
            None
        } else {
            Some(Entry::default())
        }
    }

    /// `sys` argument `i` of `count`, as the handlers see it.
    pub fn stack_len(&self) -> usize {
        self.stack.len()
    }

    /// Pops `n` entries, as `sys 10` does with its arguments.
    pub fn pop_n(&mut self, n: usize) {
        for _ in 0..n {
            self.pop();
        }
    }

    // ----- variables (vm_operand_get / vm_operand_set)

    /// `vm_operand_get`: class 5 reads the flag block through the getter,
    /// the rest the variable table.
    pub fn get(&self, host: &impl Host, operand: u16) -> i32 {
        if operand >> 12 == 5 {
            let index = operand & 0xfff;
            if let Some(v) = host.special(index) {
                return v;
            }
            self.flags[usize::from(index)]
        } else {
            self.variables[usize::from(operand)] as i32
        }
    }

    /// `vm_operand_set`: the value is cut by the class, class 5 also goes
    /// to the flag block, and every class writes the variable table.
    pub fn set(&mut self, operand: u16, value: u32) {
        let v = match operand >> 12 {
            0 => value & 1,
            1 => value as i8 as i32 as u32,
            2 => value & 0xff,
            3 => value as i16 as i32 as u32,
            4 => value & 0xffff,
            5 => {
                let v = value & 0xffff;
                self.flags[usize::from(operand & 0xfff)] = v as i32;
                v
            }
            _ => {
                self.error(0xc);
                value
            }
        };
        self.variables[usize::from(operand)] = v;
    }

    /// `vm_clear_operand_table` (`sys 11`): zeroes the first 0x10000 bytes
    /// of the variable table, the variables of classes 0 to 3.
    pub fn clear_variables(&mut self) {
        self.variables[..VARIABLES / 4]
            .iter_mut()
            .for_each(|v| *v = 0);
    }

    /// The value a `sys` argument stands for: an immediate is itself, a
    /// variable reference is read.
    pub fn value(&self, host: &impl Host, arg: u32) -> i32 {
        match kind(arg) {
            KIND_VARIABLE => self.get(host, arg as u16),
            _ => arg as u16 as i16 as i32,
        }
    }

    /// Writes the result of a `sys` to an argument that is a variable
    /// reference (handlers check the kind first).
    pub fn store(&mut self, arg: u32, value: i32) -> bool {
        if kind(arg) == KIND_VARIABLE {
            self.set(arg as u16, value as u32);
            true
        } else {
            false
        }
    }

    /// The string an argument names (kind 2), or `None`.
    pub fn string(&self, arg: u32) -> Option<&[u8]> {
        (kind(arg) == KIND_STRING).then(|| self.library.string(table(arg), arg as u16))
    }

    /// Like [`Machine::string`], decoded.
    pub fn text_of(&self, arg: u32) -> Option<String> {
        (kind(arg) == KIND_STRING).then(|| self.library.text(table(arg), arg as u16))
    }

    /// The text log (`text` instructions since the last `cleartext`):
    /// (table, index) pairs.
    pub fn text_log(&self) -> &[(u16, u16)] {
        &self.text
    }

    /// Empties the text log (`DAT_0047b7a4 = 0`).
    pub fn clear_text(&mut self) {
        self.text.clear();
    }

    /// The engine's random generator (`FUN_00412284`).
    pub fn random(&mut self) -> i32 {
        expr::engine_random(&mut self.seed)
    }

    // ----- scripts called by name (sys 10, 1c, 1d)

    /// `sys 1c`: remembers where to come back (the id of the context that
    /// called and the pc after the `sys`, from the return entry on top of
    /// the stack), then loads `name`.
    pub fn call_script(&mut self, host: &mut impl Host, name: &str) {
        if let Some(top) = self.stack.last().copied() {
            let id = top
                .place
                .and_then(|p| self.context(p))
                .map_or(0, |c| c.script.id);
            if self.calls.len() == CALL_STACK {
                // The engine's index wraps to 0.
                self.calls.clear();
            }
            self.calls.push((id, top.value & 0xffff));
        }
        let loaded = self.load_main(&with_obj(name));
        host.loaded(&loaded);
    }

    /// `sys 1d`: loads the script that called and goes on after its
    /// `sys 1c`.
    pub fn return_script(&mut self, host: &mut impl Host) {
        let Some((id, pc)) = self.calls.pop() else {
            return;
        };
        let Some(name) = self.library.name(id).map(str::to_string) else {
            return;
        };
        let loaded = self.load_main(&name);
        if let Some(main) = self.main.as_mut() {
            main.pc = pc;
        }
        host.loaded(&loaded);
    }

    /// `sys 10`: loads `name` in place of the current script.
    pub fn jump_script(&mut self, host: &mut impl Host, name: &str) {
        let loaded = self.load_main(&with_obj(name));
        host.loaded(&loaded);
    }

    // ----- running

    /// Runs until a handler waits, the script halts, or `budget`
    /// instructions have run.
    pub fn run<H: Host>(&mut self, host: &mut H, budget: usize) -> Stop {
        for _ in 0..budget {
            if let Some(stop) = self.step(host) {
                return stop;
            }
        }
        Stop::Budget
    }

    /// One instruction.
    pub fn step<H: Host>(&mut self, host: &mut H) -> Option<Stop> {
        let place = self.place?;
        let Some(context) = self.context_mut(place) else {
            self.place = None;
            return Some(Stop::Halt);
        };
        let pc = context.pc;
        // Past the code is the trailer, whose top byte is 0: `halt`.
        let word = context
            .script
            .instructions
            .get(pc as usize)
            .copied()
            .unwrap_or(0);
        context.pc = pc + 1;
        let script_id = context.script.id;
        let op = word >> 24;
        let mode = (word >> 16) & 0xff;
        let low = word & 0xffff;

        // The operand (first switch of FUN_00404694).
        let mut operand = 0u32;
        let mut argc = 0u32;
        let mut source = Source::Plain;
        match mode {
            0 => operand = 0,
            1 => operand = 1,
            2 => operand = (word & 0xff00) >> 8,
            3 => operand = low,
            4 => {
                operand = (word & 0xff00) >> 8;
                argc = word & 0xff;
            }
            5 => {
                operand = low;
                let text = self.library.string(script_id, low as u16).to_vec();
                let mut m = ExprMachine {
                    vm: self,
                    host: &*host,
                };
                match expr::evaluate(&text, &mut m) {
                    Ok(e) => {
                        for err in e.errors {
                            self.expression_error(err);
                        }
                        operand = e.value as u32;
                    }
                    Err(err) => self.expression_error(err),
                }
            }
            0x10 => {
                operand = low;
                source = Source::Forward;
            }
            0x11 => {
                operand = low;
                source = Source::Backward;
            }
            0x20 => {
                if (word & 0xf000) >> 12 < 6 {
                    operand = low;
                    source = Source::Variable;
                } else {
                    self.error(0xb);
                }
            }
            0x40 | 0x42 | 0x44 => {
                operand = self.entry_from_top(low).map_or(0, |e| e.value);
                source = Source::Stack;
            }
            0x41 | 0x43 | 0x45 => {
                operand = self.above_top(low).map_or(0, |e| e.value);
                source = Source::Stack;
            }
            0x80 => {
                operand = low;
                source = Source::String;
            }
            _ => {}
        }
        let value = operand & 0xffff;
        let acc_low = self.accumulator & 0xffff;

        match op {
            0x00 => {
                if let Some(c) = self.context_mut(place) {
                    c.pc = 0;
                }
                self.accumulator = 0;
                return Some(Stop::Halt);
            }
            0x01 => self.jump(place, source, value),
            0x02 => {
                if acc_low != 0 {
                    self.jump(place, source, value);
                }
            }
            0x03 => {
                if acc_low == 0 {
                    self.jump(place, source, value);
                }
            }
            0x04 => {
                let entry = self.pop().unwrap_or_default();
                if kind(entry.value) == KIND_RETURN
                    && let Some(p) = entry.place
                    && let Some(c) = self.context_mut(p)
                {
                    c.pc = entry.value & 0xffff;
                }
                self.place = entry.place;
            }
            0x05 => {
                let id = value as u8;
                let text = self.text.clone();
                self.push(Entry {
                    value: (pc + 1) & 0xffff | KIND_RETURN << 16,
                    place: Some(place),
                });
                let args: Vec<u32> = (0..argc)
                    .map(|i| self.entry_from_top(argc + 1 - i).map_or(0, |e| e.value))
                    .collect();
                let flow = host.sys(self, id, &args);
                self.pop();
                if flow == Flow::Wait {
                    // The state before the sys: the handlers that wait
                    // leave the stack and the variables as they were and
                    // write their results when the wait ends.
                    let mut back = self.snapshot_now();
                    back.text = text;
                    back.place = Some(place);
                    match place {
                        Place::Main => back.pc = pc,
                        Place::Function(n) => {
                            if let Some(s) = back.slots.iter_mut().find(|s| s.0 == n) {
                                s.1 = pc;
                            }
                        }
                        Place::Lib | Place::Sub => {}
                    }
                    self.resume = Some(back);
                    return Some(Stop::Wait);
                }
            }
            0x06 => {
                let n = value as u8;
                if self.slots[usize::from(n)].is_none() {
                    self.error(2);
                } else {
                    self.push(Entry {
                        value: (pc + 1) & 0xffff | KIND_RETURN << 16,
                        place: Some(place),
                    });
                    let slot = self.slots[usize::from(n)].as_mut().expect("checked");
                    slot.context.pc = u32::from(slot.entry);
                    self.place = Some(Place::Function(n));
                }
            }
            0x09 => {
                if kind(self.accumulator) == KIND_STRING {
                    self.text.push((table(self.accumulator), acc_low as u16));
                    if self.text.len() == TEXT_LOG_SIZE {
                        self.text.clear();
                    }
                }
            }
            0x0a => self.text.clear(),
            0x10 => self.set(value as u16, acc_low),
            0x11 => {
                let id = u32::from(script_id) << 20;
                self.accumulator = match source {
                    Source::Variable => value | KIND_VARIABLE << 16 | id,
                    Source::String => value | KIND_STRING << 16 | id,
                    Source::Stack => operand,
                    _ => value | id,
                };
            }
            0x20 => {
                let acc = self.accumulator;
                self.push(Entry {
                    value: acc,
                    place: None,
                });
            }
            0x21 => {
                let mut last = Entry::default();
                for _ in 0..operand {
                    if let Some(e) = self.pop() {
                        last = e;
                    }
                }
                self.accumulator = last.value;
            }
            _ => {}
        }
        None
    }

    fn jump(&mut self, place: Place, source: Source, by: u32) {
        let Some(c) = self.context_mut(place) else {
            return;
        };
        match source {
            Source::Forward => c.pc = c.pc.wrapping_add(by),
            Source::Backward => c.pc = c.pc.wrapping_sub(by),
            _ => {}
        }
    }

    fn expression_error(&mut self, err: ExprError) {
        let code = err.code().map_or(0xff, u32::from);
        self.error(code);
    }

    /// The machine as it is now.
    fn snapshot_now(&self) -> Snapshot {
        let mut slots = Vec::new();
        for (n, s) in self.slots.iter().enumerate() {
            if let Some(s) = s {
                slots.push((n as u8, s.context.pc));
            }
        }
        Snapshot {
            main: self.script_name(),
            pc: self.main.as_ref().map_or(0, |c| c.pc),
            place: self.place,
            slots,
            accumulator: self.accumulator,
            stack: self.stack.clone(),
            text: self.text.clone(),
            variables: self
                .variables
                .iter()
                .enumerate()
                .filter(|(_, v)| **v != 0)
                .map(|(i, v)| (i as u16, *v))
                .collect(),
            calls: self.calls.clone(),
            seed: self.seed,
        }
    }

    /// The state to save: while a handler waits, the state before its
    /// `sys` (with the program counter on it), so a load runs it again.
    pub fn snapshot(&self) -> Snapshot {
        self.resume.clone().unwrap_or_else(|| self.snapshot_now())
    }

    /// The wait is over: the next save is taken from the running state.
    pub fn resumed(&mut self) {
        self.resume = None;
    }

    /// Whether a handler is waiting.
    pub fn waiting(&self) -> bool {
        self.resume.is_some()
    }

    /// Puts the machine back in a saved state. The `sys` the save was
    /// taken at runs again on the next [`Machine::run`].
    pub fn restore(&mut self, s: &Snapshot) -> Result<(), String> {
        if self.library.get(&s.main).is_none() {
            return Err(format!("no script {}", s.main));
        }
        self.load_main(&s.main);
        if let Some(m) = self.main.as_mut() {
            m.pc = s.pc;
        }
        // Slots of lib.obj and sub.obj stay as they are; set their pcs.
        for &(n, pc) in &s.slots {
            if let Some(slot) = self.slots[usize::from(n)].as_mut() {
                slot.context.pc = pc;
            }
        }
        self.place = s.place;
        if let Some(Place::Function(n)) = s.place
            && self.slots[usize::from(n)].is_none()
        {
            return Err(format!("no function {n}"));
        }
        self.accumulator = s.accumulator;
        self.stack = s.stack.clone();
        self.text = s.text.clone();
        self.variables.iter_mut().for_each(|v| *v = 0);
        for &(i, v) in &s.variables {
            self.variables[usize::from(i)] = v;
        }
        self.calls = s.calls.clone();
        self.seed = s.seed;
        self.resume = None;
        Ok(())
    }

    /// The program counter of the current context's `params`, `entry` and
    /// `end` for function `n` (tests and traces).
    pub fn function(&self, n: u8) -> Option<(i16, u16, u16)> {
        self.slots[usize::from(n)]
            .as_ref()
            .map(|s| (s.params, s.entry, s.end))
    }
}

/// How the first switch of the VM marked the operand (`local_1c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Plain,
    Variable,
    String,
    Forward,
    Backward,
    Stack,
}

/// Script names come with or without `.obj`; the engine adds it when the
/// name has no `.` (`FUN_00443a60` looks for one).
fn with_obj(name: &str) -> String {
    if name.contains('.') {
        name.to_string()
    } else {
        format!("{name}.obj")
    }
}

/// The view of the machine an expression reads.
struct ExprMachine<'a, H: Host> {
    vm: &'a mut Machine,
    host: &'a H,
}

impl<H: Host> expr::Machine for ExprMachine<'_, H> {
    fn operand(&self, operand: u16) -> i32 {
        self.vm.get(self.host, operand)
    }

    fn stack_low(&self, from_top: i32) -> Option<u16> {
        let n = usize::try_from(from_top).ok()?;
        if n == 0 || n > self.vm.stack.len() {
            return None;
        }
        Some(self.vm.stack[self.vm.stack.len() - n].value as u16)
    }

    fn random(&mut self) -> i32 {
        self.vm.random()
    }
}
