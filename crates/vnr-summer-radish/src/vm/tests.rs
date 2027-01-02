use super::*;
use overflow_mainsystem::graphic::Cmap;
use overflow_mainsystem::xml_script::{
    MAPS, PlaceMap, SIGNATURES, SUMMER_RADISH2_MAPS, SUMMER_RADISH2_SIGNATURES,
};

fn library(files: &[(&str, &str)]) -> Arc<Library> {
    let mut library = Library::default();
    for (name, blocks) in files {
        let xml = format!("<?xml version=\"1.0\"?>\n<SCRIPT>{blocks}</SCRIPT>\n");
        library.add(name, &XmlScript::parse(xml.as_bytes()).unwrap());
    }
    Arc::new(library)
}

fn machine(files: &[(&str, &str)]) -> Machine {
    machine_of(Edition::Vacation, files)
}

fn machine_of(edition: Edition, files: &[(&str, &str)]) -> Machine {
    let mut vm = Machine::new(library(files), edition);
    vm.start(files[0].0).unwrap();
    vm
}

fn call(name: &str, args: &[String]) -> String {
    format!("<FUNCTION name=\"{name}\">{}</FUNCTION>", args.concat())
}

fn local(name: &str) -> String {
    format!("<CREATE type=\"LOCAL\">{name}</CREATE>")
}

fn value(kind: &str, text: &str) -> String {
    format!("<CREATE type=\"{kind}\">{text}</CREATE>")
}

fn op(symbol: &str, args: &[String]) -> String {
    let symbol = symbol.replace('&', "&amp;").replace('<', "&lt;");
    let symbol = symbol.replace('>', "&gt;");
    format!("<OPERATOR type=\"{symbol}\">{}</OPERATOR>", args.concat())
}

fn set(name: &str, v: String) -> String {
    op("=", &[local(name), v])
}

fn add_one(name: &str) -> String {
    set(name, op("+", &[local(name), value("INT", "1")]))
}

fn to(what: &str, target: &str) -> String {
    format!("<{what}>{}</{what}>", value("STR", target))
}

fn block(label: &str, body: &[String]) -> String {
    format!("<BLOCK label=\"{label}\">{}</BLOCK>", body.concat())
}

fn quit(code: i32) -> String {
    let code = value("INT", &code.to_string());
    format!("<FUNCTION name=\"SETQUITCODE\">{code}</FUNCTION>")
}

fn line(no: u16) -> String {
    format!(
        "<RESOURCE no=\"{no}\">{}{}{}{}{}</RESOURCE><FUNCTION name=\"MESSAGE\"/>",
        value("INT", "0"),
        value("GSCRIPT", &no.to_string()),
        value("STR", &format!("line {no}")),
        value("INT", "0"),
        value("INT", "1"),
    )
}

/// Resource `no` with flags from 100 on, the choices enabled by `enabled`.
fn select(no: u16, enabled: &[&str]) -> String {
    let choices: String = (0..enabled.len())
        .map(|i| value("GSCRIPT", &(100 + i).to_string()) + &value("STR", &format!("c{i}")))
        .collect();
    let args: String = enabled.iter().map(|e| value("BOOL", e)).collect();
    format!(
        "<RESOURCE no=\"{no}\">{}{choices}</RESOURCE><FUNCTION name=\"SELECT\">{}{args}</FUNCTION>",
        value("INT", "1"),
        local("RESULT"),
    )
}

fn message(vm: &mut Machine) -> String {
    match vm.run(100) {
        Stop::Request(Request::Message(line)) => line.text,
        other => panic!("{other:?}"),
    }
}

const RETURN: &str = "<RETURN/>";

#[test]
fn operators_follow_the_types() {
    let int = Value::Int;
    let text = |s: &str| Value::Str(s.into());
    let b = |b: bool| Value::Bool(u32::from(b));
    for (op, left, right, want) in [
        (Operator::Add, int(2), int(3), int(5)),
        (Operator::Add, NIL, int(3), int(3)),
        (Operator::Add, text("a"), int(3), text("a3")),
        (Operator::Add, int(1), text("2"), text("12")),
        // NIL has no text.
        (Operator::Add, text("a"), NIL, NIL),
        (Operator::Sub, int(2), int(3), int(-1)),
        (Operator::Sub, int(9), text("4x"), int(5)),
        (Operator::Eq, NIL, int(0), b(true)),
        (Operator::Eq, text("0"), NIL, b(true)),
        (Operator::Eq, int(12), text("12"), b(true)),
        (Operator::Eq, text("START"), text("start"), b(false)),
        (Operator::Eq, int(1), b(true), NIL),
        (Operator::Eq, b(true), int(7), b(true)),
        (Operator::Ne, int(1), int(2), b(true)),
        (Operator::Lt, NIL, int(1), b(true)),
        (Operator::Ge, int(1), int(1), b(true)),
        (Operator::And, int(3), b(true), b(true)),
        // Text is not a truth value.
        (Operator::And, text("1"), int(1), b(false)),
        (Operator::Or, NIL, int(1), b(true)),
        // Unset flags count as 0; only an `INT` on the left combines.
        (Operator::BitAnd, int(-1), NIL, int(0)),
        (Operator::BitAnd, NIL, int(6), int(0)),
        (Operator::BitAnd, int(6), text("3"), int(2)),
        (Operator::BitOr, int(4), int(1), int(5)),
        (Operator::BitXor, int(6), int(3), int(5)),
        (Operator::BitAnd, b(true), int(1), NIL),
        (Operator::BitOr, text("1"), int(1), NIL),
    ] {
        let shown = format!("{left:?} {op:?} {right:?}");
        assert_eq!(binary(op, left, right), Some(want), "{shown}");
    }
    assert_eq!(wtol(" -12a"), -12);
    assert_eq!(wtol("x"), 0);
}

#[test]
fn if_blocks_run_the_first_true_branch() {
    let branch =
        |condition: String, n: &str| format!("<IF>{condition}{}</IF>", set("r", value("INT", n)));
    let body = format!(
        "<IFBLOCK>{}{}{}</IFBLOCK>",
        branch(op("==", &[local("x"), value("INT", "1")]), "10"),
        branch(op(">=", &[local("x"), value("INT", "2")]), "20"),
        branch(value("INT", "1"), "30"),
    );
    for (x, want) in [("1", 10), ("5", 20), ("0", 30)] {
        let first = set("x", value("INT", x));
        let mut vm = machine(&[("a", &block("A", &[first, body.clone(), quit(1)]))]);
        assert_eq!(vm.run(100), Stop::Quit(1));
        assert_eq!(vm.local_int("r"), want);
    }
}

#[test]
fn calls_return_and_jumps_to_files_forget_them() {
    let a = block("TOP", &[to("CALL", "b::Q"), to("CALL", "::sub"), quit(9)])
        + &block("sub", &[add_one("sub"), to("JUMP", "::end")])
        + &block("end", &[to("CALL", "b"), RETURN.into()]);
    // P runs into Q; the last pass leaves for C with two calls open.
    let b = block("P", &[set("p", value("INT", "1"))])
        + &block(
            "Q",
            &[
                add_one("q"),
                format!(
                    "<IFBLOCK><IF>{}{}</IF></IFBLOCK>",
                    op("==", &[local("q"), value("INT", "2")]),
                    to("JUMP", "c::X")
                ),
                RETURN.into(),
            ],
        );
    let c = block("W", &[quit(3)]) + &block("X", &[RETURN.into()]);
    let mut vm = machine(&[("a", &a), ("b", &b), ("C.xml", &c)]);
    let stop = vm.run(100);
    assert!(
        matches!(&stop, Stop::Error(e) if e.contains("RETURN")),
        "{stop:?}"
    );
    assert_eq!((vm.local_int("p"), vm.local_int("q")), (1, 2));
    let kinds: Vec<u16> = vm.history().iter().map(Record::kind).collect();
    // checkpoint A, call, return, call, call, checkpoint C.
    let want = [0xFFFE, 0xFFFD, 0xFFFC, 0xFFFD, 0xFFFD, 0xFFFE];
    assert_eq!(kinds, want);
}

#[test]
fn a_script_that_cannot_go_on_is_an_error() {
    for (body, why) in [
        (set("x", value("INT", "1")), "without a JUMP"),
        (to("JUMP", "nowhere"), "no script"),
        (to("JUMP", "::nowhere"), "no label"),
        (to("CALL", "a::nowhere"), "no label"),
    ] {
        let mut vm = machine(&[("a", &block("A", &[body]))]);
        let stop = vm.run(100);
        assert!(
            matches!(&stop, Stop::Error(e) if e.contains(why)),
            "{stop:?}"
        );
        assert_eq!(vm.run(100), Stop::Idle);
    }
}

#[test]
fn messages_and_choices_mark_their_flags() {
    let body = [line(0), select(1, &["TRUE", "FALSE", "TRUE"]), quit(1)];
    let mut vm = machine(&[("a", &block("A", &body))]);
    assert_eq!(message(&mut vm), "line 0");
    assert!(!vm.globals.is_set("A", 0));
    // Running again without an answer repeats the request.
    assert_eq!(message(&mut vm), "line 0");
    vm.answer(Answer::Done).unwrap();
    assert!(vm.globals.is_set("A", 0));
    let Stop::Request(Request::Select(choices)) = vm.run(100) else {
        panic!("no choices");
    };
    let enabled: Vec<bool> = choices.iter().map(|c| c.enabled).collect();
    assert_eq!(enabled, [true, false, true]);
    assert!(vm.answer(Answer::Number(1)).is_err());
    assert!(vm.answer(Answer::Done).is_err());
    vm.answer(Answer::Number(2)).unwrap();
    assert_eq!(vm.local_int("RESULT"), 2);
    assert!(vm.globals.is_set("A", 102) && !vm.globals.is_set("A", 100));
    let choice = Record::Choice {
        enabled: 5,
        choice: 2,
    };
    assert_eq!(vm.history().last(), Some(&choice));
    // The next game sees them as read.
    vm.start("a").unwrap();
    let Stop::Request(Request::Message(line)) = vm.run(100) else {
        panic!("no message");
    };
    assert!(line.seen);
}

#[test]
fn wait_time_reads_its_first_argument_twice() {
    let call = |args: &[&str]| {
        let args: String = args.iter().map(|a| value("INT", a)).collect();
        let body = format!("<FUNCTION name=\"WAITTIME\">{args}</FUNCTION>");
        machine(&[("a", &block("A", &[body]))]).run(100)
    };
    let wait = |ms, flags| Stop::Request(Request::WaitTime { ms, flags });
    assert_eq!(call(&["3000"]), wait(3000, 0));
    assert_eq!(call(&["26000", "32769"]), wait(26000, 26000));
}

#[test]
fn top_lady_takes_the_first_of_a_tie() {
    let call = "<FUNCTION name=\"TOPLADY\"/>".to_string();
    let mut vm = machine(&[("a", &block("A", &[call, quit(1)]))]);
    vm.set_local("FLAG002", Value::Int(4));
    vm.set_local("FLAG004", Value::Int(4));
    assert_eq!(vm.run(100), Stop::Quit(1));
    assert_eq!(vm.local_int("FLAG020"), 5);
}

#[test]
fn wait_time_takes_a_number_written_as_text() {
    let body = call("WAITTIME", &[value("STR", "2000")]);
    let mut vm = machine(&[("a", &block("A", &[body]))]);
    let wait = Request::WaitTime { ms: 2000, flags: 0 };
    assert_eq!(vm.run(100), Stop::Request(wait));
}

/// ＬＯＳＴ－Ｍ shakes the screen; a quake of nothing, or one on the way
/// back to a save, is not asked.
#[test]
fn quakes_shake_unless_they_are_empty_or_replayed() {
    let quake = |name: &str, args: &[i32]| {
        let args: Vec<String> = args.iter().map(|a| value("INT", &a.to_string())).collect();
        call(name, &args)
    };
    let body = [
        quake("QUAKEX", &[8, 4, 2]),
        quake("QUAKEY", &[8, 4]),
        quake("QUAKEY", &[6, 4, 3]),
        line(0),
        quit(1),
    ];
    let mut vm = machine_of(Edition::LostM, &[("a", &block("A", &body))]);
    let shake = |vertical, pixels, step_ms| {
        Stop::Request(Request::Quake {
            vertical,
            pixels,
            times: 4,
            step_ms,
        })
    };
    assert_eq!(vm.run(100), shake(false, 8, 2));
    vm.answer(Answer::Done).unwrap();
    assert_eq!(vm.run(100), shake(true, 6, 3));
    vm.answer(Answer::Done).unwrap();
    assert_eq!(message(&mut vm), "line 0");
    let last = vm.history().len() - 1;
    vm.replay_to(last).unwrap();
    assert_eq!(message(&mut vm), "line 0");
    assert!(vm.reported.is_empty(), "{:?}", vm.reported);
}

/// `arbeit.XML` of Summer Radish 2 has a statement between two blocks.
#[test]
fn statements_outside_blocks_run_in_file_order() {
    let xml = format!(
        "{}{}{}",
        block("A", &[set("a", value("INT", "1"))]),
        set("b", value("INT", "2")),
        block("B", &[quit(1)]),
    );
    let mut vm = machine(&[("a", &xml)]);
    assert_eq!(vm.run(100), Stop::Quit(1));
    assert_eq!((vm.local_int("a"), vm.local_int("b")), (1, 2));
    // A jump to the next block starts after it.
    let jump = block("S", &[to("JUMP", "a::B")]);
    let mut vm = machine(&[("s", &jump), ("a", &xml)]);
    assert_eq!(vm.run(100), Stop::Quit(1));
    assert_eq!(vm.local_int("b"), 0);
}

#[test]
fn pictures_take_their_place_and_scroll() {
    let ints = |v: &[&str]| v.iter().map(|n| value("INT", n)).collect::<Vec<_>>();
    let event = |args: &[&str]| {
        let mut all = vec![value("STR", "EV10")];
        all.extend(ints(args));
        call("LOADEVENT", &all)
    };
    let body = [
        event(&["0"]),
        event(&["0", "-400", "5"]),
        call("SCROLLCG", &ints(&["2000", "-400"])),
        call("SCROLLCG", &ints(&["2000", "-400", "0"])),
        quit(1),
    ];
    let mut vm = machine_of(Edition::Two, &[("a", &block("A", &body))]);
    let picture = Picture {
        name: "EV10".into(),
        suffix: 0,
    };
    let mut next = || {
        let stop = vm.run(100);
        if matches!(stop, Stop::Request(_)) {
            vm.answer(Answer::Done).unwrap();
        }
        stop
    };
    let load = |x, y| {
        Stop::Request(Request::LoadEvent {
            picture: picture.clone(),
            x,
            y,
        })
    };
    assert_eq!(next(), load(0, 0));
    assert_eq!(next(), load(-400, 5));
    // Two arguments do nothing.
    let scroll = Request::ScrollCg {
        ms: 2000,
        x: -400,
        y: 0,
    };
    assert_eq!(next(), Stop::Request(scroll));
    assert_eq!(next(), Stop::Quit(1));
}

/// `ADDVOICEANIMECHAR` holds for the next message only.
#[test]
fn more_mouths_move_for_one_message() {
    let add = |c: &str| call("ADDVOICEANIMECHAR", &[value("INT", c)]);
    let body = [add("1"), add("3"), line(0), line(1), quit(1)];
    let mut vm = machine(&[("a", &block("A", &body))]);
    let mut speaking = || match vm.run(100) {
        Stop::Request(Request::Message(line)) => {
            vm.answer(Answer::Done).unwrap();
            line.also_speaking
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(speaking(), [1, 3]);
    assert_eq!(speaking(), [] as [i32; 0]);
}

/// Each game has its own module: Summer Radish 2's uniforms count from 24
/// and its meter is new, `BYTEVIEW` is gone.
#[test]
fn each_edition_has_its_own_functions() {
    let body = [
        call("UNISELECT", &[]),
        call("KANJYOINFO", &[]),
        call("KANJYOINFOEND", &[]),
        call("BYTEVIEW", &[]),
        quit(1),
    ];
    let files = [("a", block("A", &body))];
    let files: Vec<_> = files.iter().map(|(n, b)| (*n, b.as_str())).collect();
    let mut vm = machine_of(Edition::Two, &files);
    assert_eq!(vm.run(100), Stop::Request(Request::Uniform));
    vm.answer(Answer::Number(1)).unwrap();
    assert_eq!(vm.local_int("制服番号"), 25);
    assert_eq!(vm.local_int("EV制服"), 25);
    for shown in [true, false] {
        assert_eq!(vm.run(100), Stop::Request(Request::AffectionMeter(shown)));
        vm.answer(Answer::Done).unwrap();
    }
    assert_eq!(vm.run(100), Stop::Quit(1));
    assert_eq!(vm.reported, ["there is no function BYTEVIEW"]);

    let mut vm = machine_of(Edition::Vacation, &files);
    assert_eq!(vm.run(100), Stop::Request(Request::Uniform));
    vm.answer(Answer::Number(1)).unwrap();
    assert_eq!(vm.local_int("制服番号"), 3);
    assert_eq!(vm.local_int("EV制服"), 25);
    assert_eq!(vm.run(100), Stop::Request(Request::ByteView(0)));
    vm.answer(Answer::Done).unwrap();
    assert_eq!(vm.run(100), Stop::Quit(1));
    assert_eq!(
        vm.reported,
        [
            "there is no function KANJYOINFO",
            "there is no function KANJYOINFOEND"
        ]
    );
}

/// Checkpoints hold what changed; going back applies all of them.
#[test]
fn replay_rebuilds_the_locals() {
    let a = block("A", &[set("kept", value("INT", "7")), to("JUMP", "b")]);
    let b = block(
        "B",
        &[
            set("x", value("INT", "1")),
            line(0),
            select(1, &["TRUE", "TRUE"]),
            line(2),
            set("x", value("INT", "2")),
            line(3),
            quit(1),
        ],
    );
    let mut vm = machine(&[("a", &a), ("b", &b)]);
    message(&mut vm);
    vm.answer(Answer::Done).unwrap();
    vm.run(100);
    vm.answer(Answer::Number(1)).unwrap();
    assert_eq!(message(&mut vm), "line 2");
    let (locals, steps) = (vm.locals.clone(), vm.history().to_vec());
    let Record::Checkpoint { locals: kept, .. } = &steps[1] else {
        panic!("{:?}", steps[1]);
    };
    assert_eq!(kept, &[("kept".to_string(), Value::Int(7))]);
    vm.answer(Answer::Done).unwrap();
    assert_eq!(message(&mut vm), "line 3");
    assert_eq!(vm.local_int("x"), 2);

    // Back to the message after the choice, here and in a new machine.
    let mut other = machine(&[("a", &a), ("b", &b)]);
    other.set_history(vm.history().to_vec());
    for vm in [&mut vm, &mut other] {
        vm.replay_to(steps.len() - 1).unwrap();
        assert!(vm.replaying());
        assert_eq!(message(vm), "line 2");
        assert!(!vm.replaying());
        assert_eq!((&vm.locals, vm.history()), (&locals, &steps[..]));
        // And before it: the choice is asked again.
        vm.replay_to(3).unwrap();
        assert!(matches!(vm.run(100), Stop::Request(Request::Select(_))));
    }
}

#[test]
fn a_nested_script_leaves_the_game_as_it_was() {
    let call = "<FUNCTION name=\"EASYREPLAYMODE\"><CREATE type=\"STR\">i</CREATE></FUNCTION>";
    let a = block("A", &[set("x", value("INT", "1")), call.into(), quit(2)]);
    let scene = block("S", &[set("x", value("INT", "5")), line(0), quit(1)]);
    let mut vm = machine(&[("a", &a), ("scene", &scene)]);
    let replay = Stop::Request(Request::ReplayMode("i".into()));
    assert_eq!(vm.run(100), replay);
    let before = (vm.locals.clone(), vm.history().to_vec());
    vm.run_nested("scene").unwrap();
    message(&mut vm);
    vm.answer(Answer::Done).unwrap();
    assert_eq!(vm.run(100), Stop::NestedEnd(1));
    assert_eq!((vm.locals.clone(), vm.history().to_vec()), before);
    assert_eq!(vm.run(100), replay);
    vm.answer(Answer::Done).unwrap();
    assert_eq!(vm.run(100), Stop::Quit(2));
}

// --- the whole game

/// A game's folder and scripts, from its variable.
struct Game {
    dir: std::path::PathBuf,
    edition: Edition,
    library: Arc<Library>,
}

fn game_of(var: &str, edition: Edition) -> Option<Game> {
    let Some(dir) = std::env::var_os(var) else {
        eprintln!("{var} not set, skipping");
        return None;
    };
    let dir = std::path::PathBuf::from(dir);
    let packs = vnr_mainsystem::assets::pack_dir(&dir).expect("no pack folder");
    let library = Arc::new(Library::open(&packs).unwrap());
    Some(Game {
        dir,
        edition,
        library,
    })
}

fn game() -> Option<Game> {
    game_of("SUMMER_RADISH_GAME_DIR", Edition::Vacation)
}

fn game2() -> Option<Game> {
    game_of("SUMMER_RADISH2_GAME_DIR", Edition::Two)
}

fn lost_m() -> Option<Game> {
    game_of("LOST_M_GAME_DIR", Edition::LostM)
}

/// Every game there is.
fn games() -> impl Iterator<Item = Game> {
    [game(), game2(), lost_m()].into_iter().flatten()
}

impl Game {
    fn machine(&self) -> Machine {
        Machine::new(self.library.clone(), self.edition)
    }

    /// The places of each map that the mouse can reach. In 1.1 the click
    /// map of the night has no area for 瞬 and its keys never lead there,
    /// which is as well, since no script sets `FILE_瞬`.
    fn places(&self) -> Vec<Vec<i32>> {
        let packs = vnr_mainsystem::assets::pack_dir(&self.dir).unwrap();
        let mut group = PackGroup::open(packs, "GRAPHIC").unwrap();
        let maps: &[PlaceMap] = match self.edition {
            Edition::Vacation => &MAPS,
            Edition::Two => &SUMMER_RADISH2_MAPS,
            Edition::LostM => &[],
        };
        (maps.iter())
            .map(|map| {
                let data = group.read(map.click_map).unwrap().unwrap();
                let areas = Cmap::parse(&data).unwrap().ids;
                (map.places.iter().zip(1..))
                    .filter(|(_, area)| areas.contains(area))
                    .map(|(&place, _)| place.into())
                    .collect()
            })
            .collect()
    }
}

/// Picks one of `n` answers.
struct Picker(u64);

impl Picker {
    fn pick(&mut self, n: usize) -> usize {
        self.0 = (self.0)
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % n
    }
}

fn answer(vm: &mut Machine, request: &Request, places: &[Vec<i32>], picker: &mut Picker) {
    let answer = match request {
        Request::Select(choices) => {
            let open: Vec<usize> = (0..choices.len()).filter(|&i| choices[i].enabled).collect();
            assert!(!open.is_empty(), "{}: {choices:?}", vm.file());
            Answer::Number(open[picker.pick(open.len())] as i32)
        }
        Request::Uniform => Answer::Number(picker.pick(3) as i32),
        Request::Map(map) => {
            let places = &places[*map as usize];
            Answer::Number(places[picker.pick(places.len())])
        }
        Request::Title { .. } => Answer::Text("START".into()),
        Request::NameEntry | Request::DefaultName => {
            for (i, name) in ["間", "瞬", "はざま", "しゅん"].into_iter().enumerate() {
                vm.set_local(&format!("PlayerName0{i}"), Value::Str(name.into()));
            }
            vm.set_local("ChangePlayerName", Value::Int(0));
            Answer::Done
        }
        _ => Answer::Done,
    };
    vm.answer(answer).unwrap();
}

/// Plays from `START` with the answers of a seed until the script stops.
/// `each` sees every request before it is answered.
fn play(
    vm: &mut Machine,
    places: &[Vec<i32>],
    seed: u64,
    mut each: impl FnMut(&mut Machine, &Request),
) -> i32 {
    let mut picker = Picker(seed);
    vm.start(START).unwrap();
    for _ in 0..200_000 {
        match vm.run(10_000) {
            Stop::Request(request) => {
                each(vm, &request);
                answer(vm, &request, places, &mut picker);
            }
            Stop::Quit(code) => return code,
            other => panic!("seed {seed}, {}: {other:?}", vm.file()),
        }
    }
    panic!("seed {seed}: no end");
}

/// Every game, whatever is chosen, runs from the title to the staff roll,
/// and the text read on the way grows with the games.
fn runs_to_an_ending(game: &Game, seeds: u64, min_lines: usize) {
    let places = game.places();
    let mut vm = game.machine();
    let mut ends: BTreeMap<String, usize> = BTreeMap::new();
    for seed in 0..seeds {
        let (mut lines, mut last, mut before) = (0, String::new(), String::new());
        let mut was = false;
        let code = play(&mut vm, &places, seed, |vm, request| {
            lines += usize::from(matches!(request, Request::Message(_)));
            was |= vm.in_game();
            if vm.file() != last {
                before = std::mem::replace(&mut last, vm.file().to_string());
            }
        });
        assert_eq!((code, last.as_str()), (1, "ENDING"), "seed {seed}");
        assert!(was && !vm.in_game());
        assert!(lines > min_lines, "seed {seed}: {lines} messages");
        *ends.entry(before).or_default() += 1;
    }
    let read: usize = vm.globals.flags.values().map(BTreeMap::len).sum();
    println!("last scripts before the staff roll: {ends:?}; {read} flags set");
    assert!(vm.reported.is_empty(), "{:?}", vm.reported);
}

#[test]
fn games_run_from_the_title_to_an_ending() {
    let Some(game) = game() else { return };
    assert_eq!(game.library.len(), 167);
    runs_to_an_ending(&game, 60, 500);
}

/// The patch pack's copy of a script is the one that runs.
#[test]
fn summer_radish2_runs_from_the_title_to_an_ending() {
    let Some(game) = game2() else { return };
    assert_eq!(game.library.len(), 65);
    // `S2_000` and `START` come from SCRIPT000.cmp, `INIT` from SCRIPT.cmp.
    let version = |name| game.library.get(name).unwrap().version();
    assert_eq!((version("S2_000"), version("START")), (1, 1));
    assert_eq!(version("INIT"), 0);
    runs_to_an_ending(&game, 30, 300);
}

/// No map, no uniform: the choices alone lead to each heroine.
#[test]
fn lost_m_runs_from_the_title_to_an_ending() {
    let Some(game) = lost_m() else { return };
    assert_eq!(game.library.len(), 103);
    runs_to_an_ending(&game, 40, 500);
}

/// A save taken anywhere brings back the same request and variables.
fn any_step_replays(game: &Game, seed: u64) {
    let places = game.places();
    let mut vm = game.machine();
    let mut other = game.machine();
    let mut seen = 0;
    let mut checked = 0;
    play(&mut vm, &places, seed, |vm, request| {
        // Saves are taken at messages and choices.
        if !vm.in_game() || !matches!(request, Request::Message(_) | Request::Select(_)) {
            return;
        }
        seen += 1;
        if seen % 37 != 0 {
            return;
        }
        // As written to a file and read back.
        let data = overflow_mainsystem::xml_save::LocalData {
            records: vm.history().to_vec(),
        };
        let data = overflow_mainsystem::xml_save::LocalData::parse(&data.to_bytes()).unwrap();
        other.globals = vm.globals.clone();
        other.set_history(data.records);
        other.replay_to(vm.history().len() - 1).unwrap();
        loop {
            match other.run(100_000) {
                Stop::Request(r) if other.replaying() => {
                    assert!(!matches!(r, Request::Message(_) | Request::Select(_)));
                    other.answer(Answer::Done).unwrap();
                }
                stop => {
                    assert_eq!(stop, Stop::Request(request.clone()));
                    break;
                }
            }
        }
        assert_eq!(other.locals, vm.locals);
        assert_eq!(other.history(), vm.history());
        assert_eq!(other.file(), vm.file());
        assert!(other.in_game());
        checked += 1;
    });
    assert!(checked > 20, "{checked}");
}

#[test]
fn any_step_of_a_game_replays() {
    for game in games() {
        any_step_replays(&game, 3);
    }
}

/// Real saves of the original come back to their last step.
fn saves_replay(game: &Game) {
    let Some(saves) = vnr_core::find_ci(&game.dir, "SAVE") else {
        eprintln!("no SAVE folder, skipping");
        return;
    };
    for entry in std::fs::read_dir(saves).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_uppercase();
        if !name.starts_with("LOCAL") || !name.ends_with(".DAT") {
            continue;
        }
        let data = std::fs::read(&path).unwrap();
        let data = overflow_mainsystem::xml_save::LocalData::parse(&data).unwrap();
        let mut vm = game.machine();
        let steps = data.records.len();
        vm.set_history(data.records);
        vm.replay_to(steps - 1).unwrap();
        let stop = loop {
            match vm.run(100_000) {
                Stop::Request(_) if vm.replaying() => vm.answer(Answer::Done).unwrap(),
                stop => break stop,
            }
        };
        assert!(matches!(stop, Stop::Request(_)), "{name}: {stop:?}");
        assert!(vm.in_game(), "{name}");
        println!("{name}: {} at {stop:?}", vm.file());
    }
}

#[test]
fn original_saves_replay() {
    for game in games() {
        saves_replay(&game);
    }
}

/// Every function of each game's modules is one the machine knows.
#[test]
fn every_function_is_known() {
    let all = [
        (Edition::Vacation, SIGNATURES),
        (Edition::Two, SUMMER_RADISH2_SIGNATURES),
        (Edition::LostM, SIGNATURES),
    ];
    for (edition, own) in all {
        let mut vm = machine_of(edition, &[("a", &block("A", &[line(0)]))]);
        vm.run(100);
        let names = (SIGNATURES.iter().chain(own)).map(|s| s.name);
        for name in names.filter(|&n| edition.signature(n).is_some()) {
            vm.waiting = None;
            // Some want a resource of another kind; none is unknown.
            let _ = vm.function(name, &[]);
        }
        assert!(vm.reported.is_empty(), "{edition:?}: {:?}", vm.reported);
    }
}

#[test]
fn the_maps_offer_only_places_with_a_script() {
    let Some(game) = game() else { return };
    let want: [&[i32]; 3] = [
        &[0, 1, 2, 3, 4],
        &[1, 2, 3, 4, 5, 7, 8, 9],
        &[11, 10, 12, 13, 14],
    ];
    assert_eq!(game.places(), want);
}
