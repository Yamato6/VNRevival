//! The extras, read from the scripts of the original's extras menus so
//! that VNRevival's gallery, music room and scene list show the same
//! things:
//!
//! * `CGMODE.OBJ`: for each thumbnail `w1` (page × 20 + slot), its
//!   variants as `jf …, f<flag>` blocks that stage CG `eval <id>`, `store
//!   w16`, `gosub 12` (`DEFINE.OBJ` subroutine 12) and wait (`cg_mode 1`).
//! * `BGMMODE.OBJ`: the songs, as its choices (`choice_add <value>, 0,
//!   "<title>"`; values 20 and 21 turn the page and go back). Subroutine 50
//!   plays `TM<value>`.
//! * `HMODE.OBJ`: the scenes, as its choices (`choice_add <n>, 0,
//!   "<title>"` behind `jf …, f40<n>`), each script `F40<n>`, whose
//!   first CG makes the thumbnail.

use overflow_lpp::Script;
use overflow_lpp::script::{Arg, BinOp, Expr, Op, Token, Value, VarKind};

/// Choice values of `BGMMODE.OBJ` that are not songs.
const SONG_LIMIT: i32 = 20;
/// Choice values of `HMODE.OBJ` that are scenes.
const SCENE_FIRST: i32 = 16;

/// One CG of the gallery: its variants as `(flag, id)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CgEntry {
    pub variants: Vec<(usize, i32)>,
}

/// A song or scene of the extras.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub value: i32,
    pub title: String,
}

/// `w1 <k> ==`.
fn slot_test(expr: &Expr) -> Option<i32> {
    match expr.0.as_slice() {
        [Token::Var(v), Token::Imm(k), Token::Op(BinOp::Eq)]
            if v.kind == VarKind::I16 && v.index == 1 =>
        {
            Some(*k)
        }
        _ => None,
    }
}

/// `f<n>` alone.
fn flag_test(expr: &Expr) -> Option<usize> {
    match expr.0.as_slice() {
        [Token::Var(v)] if v.kind == VarKind::Flag => usize::try_from(v.index).ok(),
        _ => None,
    }
}

/// The gallery of `CGMODE.OBJ`, indexed by `w1`.
pub fn gallery(script: &Script) -> Vec<CgEntry> {
    let mut entries: Vec<CgEntry> = Vec::new();
    let mut slot = None;
    let mut flag = None;
    let ins = &script.instructions;
    for (i, ins) in ins.iter().enumerate() {
        match &ins.op {
            Op::JumpIf {
                when: false, cond, ..
            } => {
                if let Some(k) = slot_test(cond) {
                    slot = usize::try_from(k).ok();
                    flag = None;
                } else if let Some(f) = flag_test(cond) {
                    flag = Some(f);
                }
            }
            Op::Eval(Expr(tokens)) => {
                let (Some(s), Some(f), [Token::Imm(id)]) = (slot, flag, tokens.as_slice()) else {
                    continue;
                };
                // Only a CG staged by subroutine 12 two instructions on.
                let staged = script
                    .instructions
                    .get(i + 2)
                    .is_some_and(|n| n.op == Op::Gosub(12));
                if !staged {
                    continue;
                }
                if entries.len() <= s {
                    entries.resize_with(s + 1, CgEntry::default);
                }
                entries[s].variants.push((f, *id));
                flag = None;
            }
            _ => {}
        }
    }
    entries
}

/// The choices of a script, as `(value, title)`, in order and without
/// repeats.
fn choices(script: &Script) -> Vec<(i32, overflow_lpp::script::Text)> {
    let mut found: Vec<(i32, overflow_lpp::script::Text)> = Vec::new();
    for ins in &script.instructions {
        if let Op::Command { code: 0x86, args } = &ins.op
            && let [Arg::Value(Value::Imm(v)), _, Arg::Text(t)] = args.as_slice()
            && !found.iter().any(|(f, _)| f == v)
        {
            found.push((*v, t.clone()));
        }
    }
    found
}

/// The songs of `BGMMODE.OBJ`.
pub fn songs(script: &Script) -> Vec<Item> {
    choices(script)
        .into_iter()
        .filter(|(v, _)| (1..SONG_LIMIT).contains(v))
        .map(|(value, t)| Item {
            value,
            title: crate::text::plain(&t, &[]),
        })
        .collect()
}

/// The scenes of `HMODE.OBJ`.
pub fn scenes(script: &Script) -> Vec<Item> {
    choices(script)
        .into_iter()
        .filter(|(v, _)| *v >= SCENE_FIRST)
        .map(|(value, t)| Item {
            value,
            title: crate::text::plain(&t, &[]),
        })
        .collect()
}

/// The script of scene `value`.
pub fn scene_script(value: i32) -> String {
    format!("F40{value:02}")
}

/// The flag that unlocks scene `value`.
pub fn scene_flag(value: i32) -> usize {
    4000 + value as usize
}

/// A scene title without its number (`るり香１` → `るり香`), for grouping.
pub fn group(title: &str) -> String {
    title
        .trim_end_matches(|c: char| c.is_ascii_digit() || ('０'..='９').contains(&c))
        .trim()
        .to_string()
}

/// The first CG a script stages through `DEFINE.OBJ` subroutine 12
/// (`eval <id>`, `store w16`, `gosub 12`), for a thumbnail.
pub fn first_cg_id(script: &Script) -> Option<i32> {
    let ins = &script.instructions;
    (0..ins.len()).find_map(|i| match &ins[i].op {
        Op::Eval(Expr(tokens)) if ins.get(i + 2).is_some_and(|n| n.op == Op::Gosub(12)) => {
            match tokens.as_slice() {
                [Token::Imm(id)] => Some(*id),
                _ => None,
            }
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_drop_the_number() {
        assert_eq!(group("るり香１"), "るり香");
        assert_eq!(group("キリシマ"), "キリシマ");
        assert_eq!(scene_script(16), "F4016");
        assert_eq!(scene_flag(31), 4031);
    }
}
