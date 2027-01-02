//! The manga symbols of `Manpu` (`GObj_Manpu.mod`): a `SYSDAT/<name>.MANP`
//! of `CHR` frames played by a small program (`SEQS`). Notes in VNTools-rs
//! `overflow-mainsystem/FORMATS.md`, "`MANP` animations".
//!
//! The object's interface (`PTR_FUN_1000c058`) is used by `func_Manpu`
//! (`0x10021810`) through four calls:
//!
//! - start a sequence (`FUN_10001a80`);
//! - stop at the next rest (`FUN_10001ba0`): it holds the program, and
//!   once it rests (an end, or a `21` wait) the symbol goes away;
//! - change at the next rest (`FUN_10001c20`): the same hold, then the
//!   other sequence starts from there;
//! - one step (`FUN_10001680`), each frame.
//!
//! Times count from the start of the previous wait, so the program does
//! not drift.

use std::collections::HashMap;
use std::sync::Arc;

use overflow_mainsystem::graphic::{Manp, SeqOp, Seqs};
use serde::{Deserialize, Serialize};
use vnr_core::{Canvas, Sprite};

use crate::assets::{Assets, decode_picture};

/// Slots of `+0x58e0`.
pub const SLOTS: usize = 8;
/// Instructions one step may run, against programs that never wait.
const STEP_LIMIT: usize = 1000;

/// A frame and where its `CHR` puts it.
#[derive(Debug, Clone)]
struct Frame {
    sprite: Arc<Sprite>,
    x: i32,
    y: i32,
}

/// What a save keeps of a slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub file: String,
    pub x: i32,
    pub y: i32,
    pub sequence: Option<i32>,
}

/// One loaded symbol.
#[derive(Debug, Clone)]
pub struct Anim {
    file: String,
    frames: HashMap<i32, Frame>,
    seqs: Arc<Seqs>,
    pub x: i32,
    pub y: i32,
    /// The sequence started last, for saves.
    sequence: Option<i32>,
    /// Running (`+0x48`), resting (`+0x49`) and held (`+0x4a`).
    running: bool,
    idle: bool,
    held: bool,
    /// The program's words and the place in them (`+0x4c`, `+0x50`).
    ip: usize,
    /// When the current wait started (`+0x54`), in ms.
    time: u64,
    /// Loops: where they start and the count or end time left.
    loops: Vec<(usize, u64)>,
    /// Places to return to after a `90` sequence.
    calls: Vec<usize>,
    shown: Option<i32>,
    seed: u32,
}

impl Anim {
    /// Loads `SYSDAT/<name>.MANP`.
    pub fn load(assets: &mut Assets, name: &str) -> Option<Self> {
        Self::load_file(assets, &format!("SYSDAT/{name}.MANP"), name)
    }

    /// Loads the `MANP` at pack path `file`, kept in saves as `name`.
    pub fn load_file(assets: &mut Assets, file: &str, name: &str) -> Option<Self> {
        let data = assets.read(file)?;
        let manp = match Manp::parse(&data) {
            Ok(m) => m,
            Err(e) => {
                assets.report(file, &e.to_string());
                return None;
            }
        };
        let mut frames = HashMap::new();
        for (id, chr) in &manp.frames {
            match decode_picture("frame.CHR", chr) {
                Ok(p) => {
                    frames.insert(
                        *id,
                        Frame {
                            sprite: p.sprite,
                            x: p.x,
                            y: p.y,
                        },
                    );
                }
                Err(e) => assets.report(file, &e),
            }
        }
        Some(Self {
            file: name.to_string(),
            frames,
            seqs: Arc::new(manp.seqs),
            x: 0,
            y: 0,
            sequence: None,
            running: false,
            idle: false,
            held: false,
            ip: 0,
            time: 0,
            loops: Vec::new(),
            calls: Vec::new(),
            shown: None,
            seed: 0x1234_5678,
        })
    }

    pub fn kept(&self) -> Kept {
        Kept {
            file: self.file.clone(),
            x: self.x,
            y: self.y,
            sequence: self.sequence.filter(|_| self.running),
        }
    }

    /// Jumps to sequence `id` (`FUN_10001610`).
    fn jump(&mut self, id: i32) -> bool {
        match self.seqs.sequences.iter().find(|(i, _)| *i == id) {
            Some(&(_, off)) => {
                self.ip = off as usize / 4;
                true
            }
            None => false,
        }
    }

    /// Starts sequence `id` from its beginning at `now` (`FUN_10001a80`).
    pub fn start(&mut self, id: i32, now: u64) -> bool {
        if !self.jump(id) {
            return false;
        }
        self.sequence = Some(id);
        self.loops.clear();
        self.calls.clear();
        self.idle = false;
        self.held = false;
        self.running = true;
        self.time = now;
        true
    }

    /// Stop at the next rest (`FUN_10001ba0`): true once stopped.
    pub fn stop_at_rest(&mut self) -> bool {
        if !self.running {
            return true;
        }
        self.held = true;
        if self.idle {
            self.shown = None;
            self.running = false;
            return true;
        }
        false
    }

    /// Change to sequence `id` at the next rest (`FUN_10001c20`): true
    /// once changed.
    pub fn change_at_rest(&mut self, id: i32, now: u64) -> bool {
        if !self.running {
            self.start(id, now);
            return true;
        }
        self.held = true;
        if self.idle {
            if !self.jump(id) {
                return false;
            }
            self.sequence = Some(id);
            self.idle = false;
            self.held = false;
            return true;
        }
        false
    }

    /// Change to sequence `id` at the next rest, its waits counting from
    /// `now` (`FUN_10001d90` of マジカル★ユニティー's `GObj_Manpu.mod`, message
    /// 8): true once changed.
    pub fn change_at_rest_from(&mut self, id: i32, now: u64) -> bool {
        let resting = self.running && self.idle;
        let changed = self.change_at_rest(id, now);
        if changed && resting {
            self.time = now;
        }
        changed
    }

    /// Stops at once, the frame left on show (message 9 of the same
    /// module).
    pub fn stop_now(&mut self) {
        self.running = false;
    }

    /// Whether the program has sequence `id`.
    pub fn has_sequence(&self, id: i32) -> bool {
        self.seqs.sequences.iter().any(|(i, _)| *i == id)
    }

    /// Whether the program rests or has stopped.
    pub fn idle(&self) -> bool {
        !self.running || self.idle
    }

    fn word(&self, i: usize) -> u32 {
        self.seqs.words.get(i).copied().unwrap_or(0)
    }

    fn random(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.seed >> 16) & 0x7fff
    }

    /// One step of the program at `now` (`FUN_10001680`).
    pub fn step(&mut self, now: u64) {
        if !self.running {
            return;
        }
        for _ in 0..STEP_LIMIT {
            let op = SeqOp::decode(self.word(self.ip));
            match op {
                SeqOp::End => match self.calls.pop() {
                    Some(back) => self.ip = back,
                    None => {
                        self.idle = true;
                        return;
                    }
                },
                SeqOp::Frame(n) => {
                    self.shown = Some(n as i32);
                    self.ip += 1;
                }
                SeqOp::Hide => {
                    self.shown = None;
                    self.ip += 1;
                }
                SeqOp::Wait(ms) => {
                    if now.saturating_sub(self.time) < u64::from(ms) {
                        return;
                    }
                    self.time += u64::from(ms);
                    self.ip += 1;
                }
                SeqOp::Rest(ms) => {
                    if now.saturating_sub(self.time) >= u64::from(ms) && !self.held {
                        self.idle = false;
                        self.time += u64::from(ms);
                        self.ip += 1;
                    } else {
                        self.idle = true;
                        return;
                    }
                }
                SeqOp::Loop(n) => {
                    self.ip += 1;
                    self.loops.push((self.ip, u64::from(n)));
                }
                SeqOp::LoopEnd => {
                    let Some(top) = self.loops.last_mut() else {
                        self.ip += 1;
                        continue;
                    };
                    if top.1 == 0 {
                        self.ip = top.0;
                    } else {
                        top.1 -= 1;
                        if top.1 == 0 {
                            self.loops.pop();
                            self.ip += 1;
                        } else {
                            self.ip = top.0;
                        }
                    }
                }
                SeqOp::TimedLoop(ms) => {
                    self.ip += 1;
                    self.loops.push((self.ip, self.time + u64::from(ms)));
                }
                SeqOp::TimedLoopEnd => match self.loops.last() {
                    Some(&(start, until)) if self.time < until => self.ip = start,
                    _ => {
                        self.loops.pop();
                        self.ip += 1;
                    }
                },
                SeqOp::Random(n) => {
                    let first = self.ip + 1;
                    self.ip = first + n as usize;
                    let pick = if n == 0 {
                        0
                    } else {
                        (self.random() % n) as usize
                    };
                    let id = self.word(first + pick) as i32;
                    let back = self.ip;
                    if self.jump(id) {
                        self.calls.push(back);
                    }
                }
                SeqOp::Unknown(_) => self.ip += 1,
            }
        }
    }

    /// Draws the frame shown.
    pub fn draw(&self, canvas: &mut Canvas) {
        let Some(f) = self.shown.and_then(|id| self.frames.get(&id)) else {
            return;
        };
        canvas.draw(&f.sprite, f.x + self.x, f.y + self.y, 255);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anim(words: &[u32]) -> Anim {
        // Sequence 0 at word 2 and 1 at the given offset.
        let mut all = vec![0, 12, 1, 0, u32::MAX];
        let base = all.len();
        all[1] = (base * 4) as u32;
        all.extend_from_slice(words);
        all[3] = ((base + words.len() - 2) * 4) as u32;
        Anim {
            file: String::new(),
            frames: HashMap::new(),
            seqs: Arc::new(Seqs {
                sequences: vec![(0, all[1]), (1, all[3])],
                words: all,
            }),
            x: 0,
            y: 0,
            sequence: None,
            running: false,
            idle: false,
            held: false,
            ip: 0,
            time: 0,
            loops: Vec::new(),
            calls: Vec::new(),
            shown: None,
            seed: 1,
        }
    }

    #[test]
    fn frames_loop_and_rest() {
        // Sequence 0: forever (frame 1, wait 100, frame 2, rest 100);
        // sequence 1: frame 9, end.
        let mut a = anim(&[
            0x8000_0000,
            0x1000_0001,
            0x2000_0064,
            0x1000_0002,
            0x2100_0064,
            0x8100_0000,
            0x1000_0009,
            0,
        ]);
        assert!(a.start(0, 0));
        a.step(0);
        assert_eq!((a.shown, a.idle()), (Some(1), false));
        a.step(150);
        assert_eq!((a.shown, a.idle()), (Some(2), true), "resting");
        a.step(210);
        assert_eq!(a.shown, Some(1), "on again from 200");
        assert!(!a.change_at_rest(1, 220));
        a.step(300);
        assert!(a.change_at_rest(1, 300));
        a.step(300);
        assert_eq!((a.shown, a.idle()), (Some(9), true));
        assert!(a.stop_at_rest());
        assert_eq!(a.shown, None);
    }

    #[test]
    fn a_change_from_now_restarts_the_waits() {
        // Sequence 0: frame 1, rest 100; sequence 1: frame 2, wait 100,
        // frame 3, rest 100.
        let mut a = anim(&[]);
        a.seqs = Arc::new(Seqs {
            sequences: vec![(0, 0), (1, 12)],
            words: vec![
                0x1000_0001,
                0x2100_0064,
                0,
                0x1000_0002,
                0x2000_0064,
                0x1000_0003,
                0x2100_0064,
                0,
            ],
        });
        assert!(a.start(0, 0));
        a.step(500);
        assert!(a.idle(), "resting since 0");
        assert!(a.change_at_rest_from(1, 500));
        a.step(550);
        assert_eq!(a.shown, Some(2), "the wait counts from 500");
        a.step(600);
        assert_eq!(a.shown, Some(3));
        a.stop_now();
        a.step(900);
        assert_eq!((a.shown, a.idle()), (Some(3), true), "stopped, still shown");
    }
}
