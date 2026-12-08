//! The script machine of `AO_VO.exe` (`Vm_Run`, `0x416090`).
//!
//! Scripts are parsed by `topcat-tcd3` ([`Script`]). The machine runs the
//! commands that only move the program or change variables, the way
//! `Vm_Run` runs them on in the same frame: `FL`, `FW`, `GO`, `IF`/`ELSEIF`/
//! `ELSE`/`ENDIF`, `CALL`/`RET`, `BREAK`, `FW_INIT`. `SEL` collects its
//! choices and hands them over; every other record goes to the engine as a
//! [`Step::Command`], and a run of text records as a [`Step::Message`].

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use topcat_tcd3::Labels;
use topcat_tcd3::script::{Arg, Body, Operator, Record, Script, Token};

/// Record opcodes the machine looks at.
pub mod op {
    pub const TEXT: u16 = 0;
    pub const SELECT: u16 = 4;
    pub const FL: u16 = 11;
    pub const FW: u16 = 12;
    pub const GO: u16 = 13;
    pub const IF: u16 = 15;
    pub const BREAK: u16 = 22;
    pub const CALL: u16 = 24;
    pub const FW_INIT: u16 = 59;
    pub const END: u16 = topcat_tcd3::script::END_OPCODE;
}

/// Sub-codes of `IF` (opcode 15) and `SEL` (opcode 4).
const IF: u16 = 0;
const ENDIF: u16 = 1;
const ELSE: u16 = 2;
const ELSEIF: u16 = 3;
const SEL: u16 = 0;
const CASE: u16 = 1;
const ENDSEL: u16 = 2;

/// `SYSnn` words (`0x5302e0`); the system data keeps the first 50.
pub const SYS_WORDS: usize = 64;
/// `S` flag words (`0x531e20`, 256 words of letters).
pub const S_WORDS: usize = 256;
/// `Z` flag words (`0x5303c0`, 256 flags).
pub const Z_WORDS: usize = 8;
/// Most `FW_INIT` variables (`0x100`).
pub const MAX_VARS: usize = 256;
/// Depth of `CALL` (`0x4f8814` errors at 4).
pub const MAX_CALLS: usize = 3;
/// Most `CASE`s of one `SEL`.
pub const MAX_CASES: usize = 6;

/// An evaluated argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Str(String),
    Int(i32),
    Omitted,
}

impl Value {
    pub fn int(&self) -> Option<i32> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// Decodes Shift-JIS bytes.
pub fn sjis(bytes: &[u8]) -> String {
    encoding_rs::SHIFT_JIS.decode(bytes).0.into_owned()
}

/// A script ready to run.
#[derive(Debug)]
pub struct Code {
    /// The name as the engine writes it (`TXT\S1-R0-01-A`).
    pub name: String,
    pub script: Script,
}

impl Code {
    /// The record at byte `offset`.
    pub fn record_at(&self, offset: usize) -> Option<usize> {
        self.script
            .records
            .binary_search_by_key(&offset, |r| r.offset)
            .ok()
    }
}

/// Every script, and where each label is.
#[derive(Debug)]
pub struct Program {
    pub codes: Vec<Code>,
    /// Label number → (script, record).
    pub labels: Vec<Option<Pc>>,
    /// Label names, by number.
    pub label_names: Vec<String>,
    /// The `SET_NAME` names, which start messages.
    pub speakers: BTreeSet<String>,
    /// Global number of each script's line 0: the label table's `extra`
    /// column (`0x4b89fc`), for the lines read.
    pub line_base: Vec<u32>,
}

impl Program {
    /// Builds the program from the pack's scripts (in member order) and
    /// its label table.
    pub fn new(codes: Vec<Code>, table: &Labels) -> Self {
        let mut labels = vec![None; table.names.len()];
        for (script, code) in codes.iter().enumerate() {
            let start = table.first.get(script).copied().unwrap_or(0) as usize;
            let end = table.first.get(script + 1).copied().unwrap_or(0) as usize;
            for n in start..end.min(labels.len()) {
                let offset = table.offsets[n] as usize;
                labels[n] = code.record_at(offset).map(|record| Pc { script, record });
            }
        }
        let speakers = topcat_tcd3::text::speaker_names(codes.iter().map(|c| &c.script));
        Self {
            codes,
            labels,
            label_names: table.names.clone(),
            speakers,
            line_base: table.extra.clone(),
        }
    }

    /// The script called `name` (`S1-R0-01-A` or `TXT\S1-R0-01-A`, any case).
    pub fn script(&self, name: &str) -> Option<usize> {
        let wanted = name.to_ascii_uppercase();
        self.codes.iter().position(|c| {
            let upper = c.name.to_ascii_uppercase();
            upper == wanted || upper.rsplit('\\').next() == Some(wanted.as_str())
        })
    }

    /// The label called `name`.
    pub fn label(&self, name: &str) -> Option<Pc> {
        let n = self
            .label_names
            .iter()
            .position(|l| l.eq_ignore_ascii_case(name))?;
        self.labels[n]
    }

    /// The label called `name` inside script `script` (labels such as
    /// `MEM` repeat from script to script).
    pub fn label_in(&self, script: usize, name: &str) -> Option<Pc> {
        self.label_names
            .iter()
            .zip(&self.labels)
            .find_map(|(n, pc)| pc.filter(|pc| pc.script == script && n.eq_ignore_ascii_case(name)))
    }

    pub fn record(&self, pc: Pc) -> Option<&Record> {
        self.codes.get(pc.script)?.script.records.get(pc.record)
    }
}

/// A place in the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pc {
    pub script: usize,
    pub record: usize,
}

/// A variable defined by `FW_INIT`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VarDef {
    pub name: String,
    pub init: i32,
    pub min: i32,
    pub max: i32,
}

/// One choice of a `SEL`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub text: String,
    /// Offset of the `CASE` record (for translations).
    pub offset: usize,
    /// Where the program goes when it is picked: after its `CASE`.
    pub to: Pc,
}

/// What the machine stopped on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A record for the engine (`pc` is past it already).
    Command(Pc),
    /// A message: the name record and the text records after it, up to
    /// `end` (exclusive), in the same script.
    Message {
        script: usize,
        first: usize,
        end: usize,
    },
    /// A `SEL`; continue with [`Machine::choose`].
    Select(Vec<Choice>),
    /// The script ended without a jump, or the program is broken.
    Halt(String),
}

/// The state of the machine, as saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub pc: Pc,
    pub defs: Vec<VarDef>,
    pub vars: Vec<i32>,
    pub sys: Vec<i32>,
    pub s_flags: Vec<u32>,
    pub z_flags: Vec<u32>,
    /// Return points of `CALL`.
    pub calls: Vec<Pc>,
    /// Open `IF` blocks whose branch is running (`0x532320`).
    pub depth: i32,
}

impl Machine {
    pub fn new(pc: Pc) -> Self {
        Self {
            pc,
            defs: Vec::new(),
            vars: Vec::new(),
            sys: vec![0; SYS_WORDS],
            s_flags: vec![0; S_WORDS],
            z_flags: vec![0; Z_WORDS],
            calls: Vec::new(),
            depth: 0,
        }
    }

    // ---- variables and flags (`Var_Access`, `Flag_Access`) ----

    pub fn var(&self, n: u32) -> i32 {
        if n & 0x8000 != 0 {
            self.sys.get((n & 0x7FFF) as usize).copied().unwrap_or(0)
        } else {
            self.vars.get(n as usize).copied().unwrap_or(0)
        }
    }

    /// Assigns a variable; `FW_INIT` variables are clamped to their range,
    /// `SYSnn` are not.
    pub fn set_var(&mut self, n: u32, value: i32) {
        if n & 0x8000 != 0 {
            if let Some(v) = self.sys.get_mut((n & 0x7FFF) as usize) {
                *v = value;
            }
        } else if let (Some(def), Some(v)) =
            (self.defs.get(n as usize), self.vars.get_mut(n as usize))
        {
            *v = if value < def.min || value > def.max {
                if value < def.min { def.min } else { def.max }
            } else {
                value
            };
        }
    }

    /// The variable called `name` (`FW_INIT` order), for the engine.
    pub fn var_index(&self, name: &str) -> Option<u32> {
        self.defs
            .iter()
            .position(|d| d.name == name)
            .map(|n| n as u32)
    }

    pub fn flag(&self, value: u32) -> bool {
        let (word, bit) = flag_bit(value);
        let words = if value & 0xFF00 == 0xFF00 {
            &self.z_flags
        } else {
            &self.s_flags
        };
        words.get(word).is_some_and(|w| w & bit != 0)
    }

    pub fn set_flag(&mut self, value: u32, on: bool) {
        let (word, bit) = flag_bit(value);
        let words = if value & 0xFF00 == 0xFF00 {
            &mut self.z_flags
        } else {
            &mut self.s_flags
        };
        if let Some(w) = words.get_mut(word) {
            if on {
                *w |= bit;
            } else {
                *w &= !bit;
            }
        }
    }

    // ---- expressions (`Vm_EvalExpr`, `0x40b3c0`) ----

    pub fn eval(&self, tokens: &[Token]) -> Result<i32, String> {
        let mut stack: Vec<i32> = Vec::with_capacity(8);
        for token in tokens {
            match *token {
                Token::Int(n) => stack.push(n),
                Token::Var(v) => stack.push(self.var(v)),
                Token::Scene(f) => stack.push(i32::from(self.flag(f))),
                Token::Op(op) if op.is_unary() => {
                    let a = stack.pop().ok_or("expression stack underflow")?;
                    stack.push(match op {
                        Operator::Not => i32::from(a == 0),
                        Operator::Neg => a.wrapping_neg(),
                        _ => return Err(format!("operator {op} is not run by the engine")),
                    });
                }
                Token::Op(op) => {
                    let b = stack.pop().ok_or("expression stack underflow")?;
                    let a = stack.pop().ok_or("expression stack underflow")?;
                    stack.push(match op {
                        Operator::Add => a.wrapping_add(b),
                        Operator::Sub => a.wrapping_sub(b),
                        Operator::Mul => a.wrapping_mul(b),
                        Operator::Div => {
                            if b == 0 {
                                return Err("division by zero".into());
                            }
                            a.wrapping_div(b)
                        }
                        Operator::Lt => i32::from(a < b),
                        Operator::Gt => i32::from(a > b),
                        Operator::Le => i32::from(a <= b),
                        Operator::Ge => i32::from(a >= b),
                        Operator::Eq => i32::from(a == b),
                        Operator::Ne => i32::from(a != b),
                        Operator::And => i32::from(a != 0 && b != 0),
                        Operator::Or => i32::from(a != 0 || b != 0),
                        _ => return Err(format!("operator {op} is not run by the engine")),
                    });
                }
            }
        }
        Ok(stack.last().copied().unwrap_or(0))
    }

    /// The arguments of a record, evaluated (`Vm_ReadArgs`).
    pub fn args(&self, record: &Record) -> Result<Vec<Value>, String> {
        let Body::Args(args) = &record.body else {
            return Ok(Vec::new());
        };
        args.iter()
            .map(|a| {
                Ok(match a {
                    Arg::Str(bytes) => Value::Str(sjis(bytes)),
                    Arg::Omitted => Value::Omitted,
                    Arg::Expr(tokens) => Value::Int(self.eval(tokens)?),
                })
            })
            .collect()
    }

    // ---- running ----

    /// Jumps to a label by number.
    pub fn jump_label(&mut self, program: &Program, label: i32) -> Result<(), String> {
        let pc = usize::try_from(label)
            .ok()
            .and_then(|n| program.labels.get(n).copied().flatten())
            .ok_or_else(|| format!("no label {label}"))?;
        self.pc = pc;
        self.depth = 0;
        Ok(())
    }

    /// Runs records until one for the engine.
    pub fn step(&mut self, program: &Program) -> Step {
        match self.step_inner(program) {
            Ok(step) => step,
            Err(e) => {
                let name = program
                    .codes
                    .get(self.pc.script)
                    .map_or("?", |c| c.name.as_str());
                let at = program.record(self.pc).map_or(0, |r| r.offset);
                Step::Halt(format!("{name} at {at:#x}: {e}"))
            }
        }
    }

    fn step_inner(&mut self, program: &Program) -> Result<Step, String> {
        // Enough for any chain of state-only commands; a loop that runs
        // longer is a script error in the original too (it hangs).
        for _ in 0..100_000 {
            let pc = self.pc;
            let code = program.codes.get(pc.script).ok_or("no such script")?;
            let record = code
                .script
                .records
                .get(pc.record)
                .ok_or("ran past the end")?;
            self.pc.record += 1;
            match record.opcode {
                op::END => return Ok(Step::Halt(format!("{} ended", code.name))),
                op::TEXT => {
                    let end = message_end(&code.script.records, pc.record, &program.speakers);
                    self.pc.record = end;
                    return Ok(Step::Message {
                        script: pc.script,
                        first: pc.record,
                        end,
                    });
                }
                op::FL => {
                    let on = self.first_int(record)? != 0;
                    self.set_flag(u32::from(record.sub), on);
                }
                op::FW => {
                    let value = self.first_int(record)?;
                    self.set_var(u32::from(record.sub), value);
                }
                op::GO => {
                    let label = self.first_int(record)?;
                    self.jump_label(program, label)?;
                }
                op::IF => self.run_if(code, pc.record, record)?,
                op::CALL if record.sub == 0 => {
                    if self.calls.len() >= MAX_CALLS {
                        return Err("CALL nested too deep".into());
                    }
                    let label = self.first_int(record)?;
                    let back = self.pc;
                    self.jump_label(program, label)?;
                    self.calls.push(back);
                }
                op::CALL => {
                    // RET with no frame does nothing.
                    if let Some(back) = self.calls.pop() {
                        self.pc = back;
                    }
                }
                op::BREAK => self.pc.record = skip_select(&code.script.records, pc.record)?,
                op::SELECT if record.sub == SEL => return self.select(code, pc).map(Step::Select),
                op::SELECT => {} // CASE / ENDSEL reached by running on
                op::FW_INIT => self.define(record)?,
                _ => return Ok(Step::Command(pc)),
            }
        }
        Err("too many commands without a stop".into())
    }

    fn first_int(&self, record: &Record) -> Result<i32, String> {
        Ok(self.args(record)?.first().and_then(Value::int).unwrap_or(0))
    }

    /// `FW_INIT name, init, min, max` (`0x40f180`).
    fn define(&mut self, record: &Record) -> Result<(), String> {
        let args = self.args(record)?;
        let name = args
            .first()
            .and_then(Value::str)
            .ok_or("FW_INIT without a name")?;
        let int = |i: usize| args.get(i).and_then(Value::int).unwrap_or(0);
        let (init, min, max) = (int(1), int(2), int(3));
        if self.defs.iter().any(|d| d.name == name) {
            return Err(format!("variable {name} defined twice"));
        }
        if self.defs.len() >= MAX_VARS || init < min || init > max {
            return Err(format!("bad FW_INIT {name}"));
        }
        self.defs.push(VarDef {
            name: name.to_string(),
            init,
            min,
            max,
        });
        self.vars.push(init);
        Ok(())
    }

    /// `IF`, `ELSEIF`, `ELSE`, `ENDIF` (`Cmd_IF`, `0x40e0f0`).
    fn run_if(&mut self, code: &Code, at: usize, record: &Record) -> Result<(), String> {
        let records = &code.script.records;
        match record.sub {
            IF => {
                let taken = self.first_int(record)? != 0;
                if taken {
                    self.depth += 1;
                    return Ok(());
                }
                // Find the branch to run: the first true ELSEIF or the ELSE.
                let mut level = 0;
                let mut i = at;
                loop {
                    i += 1;
                    let r = records.get(i).ok_or("IF without ENDIF")?;
                    if r.opcode == op::END {
                        return Err("IF without ENDIF".into());
                    }
                    if r.opcode != op::IF {
                        continue;
                    }
                    match r.sub {
                        IF => level += 1,
                        ENDIF if level == 0 => {
                            self.pc.record = i + 1;
                            return Ok(());
                        }
                        ENDIF => level -= 1,
                        ELSE if level == 0 => {
                            self.depth += 1;
                            self.pc.record = i + 1;
                            return Ok(());
                        }
                        ELSEIF if level == 0 && self.first_int(r)? != 0 => {
                            self.depth += 1;
                            self.pc.record = i + 1;
                            return Ok(());
                        }
                        _ => {}
                    }
                }
            }
            ENDIF => {
                self.depth = (self.depth - 1).max(0);
                Ok(())
            }
            _ => {
                // ELSE / ELSEIF reached from a taken branch: on to ENDIF.
                let mut level = 0;
                let mut i = at;
                loop {
                    i += 1;
                    let r = records.get(i).ok_or("ELSE without ENDIF")?;
                    if r.opcode == op::END {
                        return Err("ELSE without ENDIF".into());
                    }
                    if r.opcode == op::IF {
                        match r.sub {
                            IF => level += 1,
                            ENDIF if level == 0 => {
                                self.depth = (self.depth - 1).max(0);
                                self.pc.record = i + 1;
                                return Ok(());
                            }
                            ENDIF => level -= 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    /// `SEL` (`Cmd_SEL`, `0x40dae0`): the `CASE`s up to the matching
    /// `ENDSEL` whose condition is omitted or true.
    fn select(&mut self, code: &Code, at: Pc) -> Result<Vec<Choice>, String> {
        let records = &code.script.records;
        let mut level = 0;
        let mut choices = Vec::new();
        let mut i = at.record;
        loop {
            i += 1;
            let r = records.get(i).ok_or("SEL without ENDSEL")?;
            if r.opcode == op::END {
                return Err("SEL without ENDSEL".into());
            }
            if r.opcode != op::SELECT {
                continue;
            }
            match r.sub {
                SEL => level += 1,
                ENDSEL if level == 0 => break,
                ENDSEL => level -= 1,
                CASE if level == 0 => {
                    let args = self.args(r)?;
                    let shown = match args.get(1) {
                        None | Some(Value::Omitted) => true,
                        Some(Value::Int(n)) => *n != 0,
                        Some(Value::Str(_)) => return Err("CASE condition is a string".into()),
                    };
                    if shown {
                        if choices.len() == MAX_CASES {
                            return Err("more than 6 CASEs".into());
                        }
                        let text = args.first().and_then(Value::str).unwrap_or_default();
                        choices.push(Choice {
                            text: text.to_string(),
                            offset: r.offset,
                            to: Pc {
                                script: at.script,
                                record: i + 1,
                            },
                        });
                    }
                }
                _ => {}
            }
        }
        // The program waits on the SEL until a choice is made.
        self.pc = at;
        Ok(choices)
    }

    /// Continues after a choice of [`Step::Select`].
    pub fn choose(&mut self, choice: &Choice) {
        self.pc = choice.to;
    }
}

/// The value of a flag name as the engine looks it up (`0x4040b0`):
/// `S<n><L>` is `(L - 'A') << 8 | n - 1`, `Z<n>` is `0xFF00 | n - 1`, with
/// `n` 1–99.
pub fn flag_value(name: &str) -> Option<u32> {
    let mut chars = name.chars();
    let kind = chars.next()?;
    let rest: String = chars.collect();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let n: u32 = digits.parse().ok().filter(|n| (1..100).contains(n))?;
    match kind {
        'Z' => Some(0xFF00 | (n - 1)),
        'S' => {
            let letter = rest[digits.len()..].chars().next()?;
            let l = (letter as u32)
                .checked_sub('A' as u32)
                .filter(|l| *l < 27)?;
            Some(l << 8 | (n - 1))
        }
        _ => None,
    }
}

/// Word and bit of a flag value (`Flag_Access`, `0x403810`).
fn flag_bit(value: u32) -> (usize, u32) {
    if value & 0xFF00 == 0xFF00 {
        (((value >> 5) & 7) as usize, 1 << (value & 31))
    } else {
        ((value & 0xFF) as usize, 1 << ((value >> 8) & 31))
    }
}

/// The record after a message that starts at `first`: the next record
/// that is not text, or the next name record (`Msg_Build`).
pub fn message_end(records: &[Record], first: usize, speakers: &BTreeSet<String>) -> usize {
    let mut i = first + 1;
    while let Some(r) = records.get(i) {
        if r.opcode != op::TEXT || starts_with_name(r, speakers) {
            break;
        }
        i += 1;
    }
    i
}

/// Whether a text record holds a speaker name: a single text chunk that is
/// a `SET_NAME` name, and nothing but the end of the line after it. In
/// the game every message starts with one (`Msg_Build` looks the name up
/// with `0x419650`).
pub fn starts_with_name(record: &Record, speakers: &BTreeSet<String>) -> bool {
    use topcat_tcd3::script::Chunk;
    let Body::Text(chunks) = &record.body else {
        return false;
    };
    let mut it = chunks
        .iter()
        .filter(|c| !matches!(c, Chunk::LineBreak | Chunk::End));
    match (it.next(), it.next()) {
        (Some(Chunk::Text(t)), None) => speakers.contains(&sjis(t)),
        _ => false,
    }
}

/// The record after the `ENDSEL` that closes the `SEL` around `at`
/// (`Cmd_BREAK`, `0x40dca0`).
fn skip_select(records: &[Record], at: usize) -> Result<usize, String> {
    let mut level = 0;
    let mut i = at;
    loop {
        i += 1;
        let r = records.get(i).ok_or("BREAK outside a SEL")?;
        if r.opcode == op::END {
            return Err("BREAK outside a SEL".into());
        }
        if r.opcode == op::SELECT {
            match r.sub {
                SEL => level += 1,
                ENDSEL if level == 0 => return Ok(i),
                ENDSEL => level -= 1,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_follow_flag_access() {
        let mut m = Machine::new(Pc {
            script: 0,
            record: 0,
        });
        // S12C: letter 2 in word 11.
        let s12c = flag_value("S12C").unwrap();
        assert_eq!(s12c, 2 << 8 | 11);
        m.set_flag(s12c, true);
        assert_eq!(m.s_flags[11], 4);
        assert!(m.flag(s12c));
        // Z61: bit 60 & 31 of word 60 >> 5.
        let z61 = flag_value("Z61").unwrap();
        assert_eq!(z61, 0xFF00 | 60);
        assert_eq!(flag_value("S1D"), flag_value("S01D"));
        assert_eq!(flag_value("X1"), None);
        m.set_flag(z61, true);
        assert_eq!(m.z_flags[1], 1 << 28);
        m.set_flag(z61, false);
        assert!(!m.flag(z61));
    }

    #[test]
    fn variables_are_clamped_and_sys_are_not() {
        let mut m = Machine::new(Pc {
            script: 0,
            record: 0,
        });
        m.defs.push(VarDef {
            name: "DAY".into(),
            init: 1,
            min: 1,
            max: 10,
        });
        m.vars.push(1);
        m.set_var(0, 42);
        assert_eq!(m.var(0), 10);
        m.set_var(0, -3);
        assert_eq!(m.var(0), 1);
        m.set_var(0x8000 | 3, 12345);
        assert_eq!(m.var(0x8003), 12345);
    }

    #[test]
    fn expressions_use_the_engine_operators() {
        let m = Machine::new(Pc {
            script: 0,
            record: 0,
        });
        use Operator::*;
        let t = |ts: &[Token]| m.eval(ts).unwrap();
        assert_eq!(t(&[Token::Int(7), Token::Int(-2), Token::Op(Div)]), -3);
        assert_eq!(t(&[Token::Int(2), Token::Int(5), Token::Op(And)]), 1);
        assert_eq!(t(&[Token::Int(0), Token::Op(Not)]), 1);
        assert_eq!(t(&[Token::Int(3), Token::Op(Neg)]), -3);
        assert_eq!(t(&[]), 0);
        assert!(m.eval(&[Token::Int(1), Token::Op(Plus)]).is_err());
    }
}
