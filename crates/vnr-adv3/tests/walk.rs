//! Walks the scripts with a host that does nothing but answer the menus
//! with their first item. Runs when `ADV3_GAME_DIR` names the install.

use std::path::PathBuf;

use vnr_adv3::vm::{Flow, Host, KIND_VARIABLE, Machine, Stop, kind};

fn game_dir() -> Option<PathBuf> {
    std::env::var_os("ADV3_GAME_DIR").map(PathBuf::from)
}

#[derive(Default)]
struct Stub {
    trace: Vec<String>,
    quit: bool,
    sys_calls: usize,
}

/// The variable a handler stores its result in: its last argument of kind
/// 1, as the handlers pick it.
fn target(args: &[u32]) -> Option<u32> {
    args.iter()
        .rev()
        .copied()
        .find(|a| kind(*a) == KIND_VARIABLE)
}

impl Host for Stub {
    fn sys(&mut self, vm: &mut Machine, id: u8, args: &[u32]) -> Flow {
        self.sys_calls += 1;
        match id {
            0x10 => {
                let name = args
                    .iter()
                    .rev()
                    .find_map(|a| vm.text_of(*a))
                    .unwrap_or_default();
                vm.jump_script(self, &name);
                vm.pop_n(args.len());
            }
            0x1c => {
                let name = args
                    .iter()
                    .rev()
                    .find_map(|a| vm.text_of(*a))
                    .unwrap_or_default();
                vm.call_script(self, &name);
            }
            0x1d => vm.return_script(self),
            0x01 | 0x0a => vm.clear_text(),
            0x07 => {
                if !vm.text_log().is_empty()
                    && let Some(t) = target(args)
                {
                    vm.store(t, 1);
                }
                vm.clear_text();
            }
            0x09 | 0x0b => {
                if let (Some(&(table, index)), Some(t)) = (vm.text_log().first(), target(args)) {
                    let number = vm.library().text(table, index + 1);
                    vm.store(t, number.trim().parse().unwrap_or(0));
                }
                vm.clear_text();
            }
            0xd5 => {
                // Start the game once; the second time the title comes back,
                // quit.
                let pick = if self.trace.iter().filter(|s| *s == "main.obj").count() > 0 {
                    4
                } else {
                    1
                };
                if let Some(t) = target(args) {
                    vm.store(t, pick);
                }
            }
            0x1a => self.quit = true,
            0xdc | 0xdb | 0xd4 | 0xde => {
                if let Some(t) = target(args) {
                    vm.store(t, 1);
                }
            }
            0x66 | 0xd2 | 0xf0 => {
                if let Some(t) = target(args) {
                    vm.store(t, 0);
                }
            }
            _ => {}
        }
        if self.quit {
            Flow::Wait
        } else {
            Flow::Continue
        }
    }

    fn special(&self, index: u16) -> Option<i32> {
        matches!(index, 1..=7 | 0x1e..=0x23 | 0x28..=0x47).then_some(0)
    }

    fn loaded(&mut self, name: &str) {
        self.trace.push(name.to_string());
    }
}

#[test]
fn machine_walks_from_start() {
    let Some(dir) = game_dir() else {
        eprintln!("ADV3_GAME_DIR not set, skipping");
        return;
    };
    let library = vnr_adv3::library(&dir).unwrap();
    let mut vm = Machine::new(library, 1);
    let mut host = Stub::default();
    let mut halts = 0;
    for _ in 0..200_000 {
        match vm.run(&mut host, 10_000) {
            Stop::Halt => {
                halts += 1;
                vm.restart();
                host.trace.push("start.obj".into());
            }
            Stop::Wait if host.quit => break,
            _ => {}
        }
    }
    eprintln!("scripts: {:?}", host.trace);
    eprintln!("sys calls: {}, halts: {halts}", host.sys_calls);
    let shown: Vec<_> = vm.errors.iter().take(20).collect();
    assert!(
        vm.errors.is_empty(),
        "{} errors: {shown:?}",
        vm.errors.len()
    );
    assert!(host.quit, "did not reach the title's quit");
    for s in ["main.obj", "srvpr.obj", "srv1p.obj", "end.obj"] {
        assert!(host.trace.iter().any(|t| t == s), "never loaded {s}");
    }
}
