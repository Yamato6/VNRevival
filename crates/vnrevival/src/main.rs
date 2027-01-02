//! `vnrevival`: play old visual novels from your own copy.
//!
//! `run` opens the game library, or a game folder directly, in a window
//! (SDL2), or runs without one for a fixed number of frames and saves a
//! screenshot (`--frames`). Every game is shown inside VNRevival's own
//! interface ([`vnr_core::shell`]). Without a command, `run` is assumed,
//! so that opening the executable from a file manager shows the library.
//!
//! On Windows the executable is a GUI program, so that no console window
//! opens with it; started from a terminal it writes to that terminal
//! ([`console`]). Errors that would otherwise go unseen are shown in a
//! message box.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod console;
mod sdl;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use sdl2::messagebox::{MessageBoxFlag, show_simple_message_box};
use vnr_core::shell::{Shell, ShellOptions};
use vnr_core::{
    Backend, GameInfo, InputEvent, LaunchOptions, Launcher, Mixer, MouseButton, Session, Start,
};

/// Mixer channels opened for every game.
const MIXER_CHANNELS: usize = 16;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// What to do (default: `run`, which opens the library).
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Detect the engine and game in a folder.
    Detect {
        /// Game install folder.
        game: PathBuf,
    },
    /// List the supported engines.
    Engines,
    /// Play: open the game library, or a game folder directly.
    Run(RunArgs),
}

#[derive(Args)]
struct RunArgs {
    /// Game install folder (it is added to the library); without it
    /// the library opens.
    game: Option<PathBuf>,
    /// Start from this script instead of the default (engine-specific).
    #[arg(long)]
    script: Option<String>,
    /// Font file to use instead of the system's Japanese fonts.
    #[arg(long)]
    font: Option<PathBuf>,
    /// Folder for saved games (default: a folder per game in the
    /// user's data directory).
    #[arg(long)]
    saves: Option<PathBuf>,
    /// Folder of the game's mods (default: a folder per game in the
    /// user's data directory).
    #[arg(long)]
    mods: Option<PathBuf>,
    /// Initial window size as a multiple of the interface (1280 × 720).
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=3))]
    scale: u32,
    /// Skip VNRevival's menu and start a new game at once.
    #[arg(long)]
    new_game: bool,
    /// Run without a window for this many frames (60 per second).
    #[arg(long)]
    frames: Option<u64>,
    /// With --frames: save the last frame as a PNG.
    #[arg(long, requires = "frames")]
    screenshot: Option<PathBuf>,
    /// With --frames: click every N frames to advance the text.
    #[arg(long, requires = "frames")]
    click_every: Option<u64>,
    /// Where --click-every clicks, as X,Y in interface pixels
    /// (1280 × 720).
    #[arg(long, value_parser = parse_point, default_value = "0,0")]
    click_at: (i32, i32),
}

/// Every backend, in detection order.
fn backends() -> Vec<Box<dyn Backend>> {
    vec![
        Box::new(vnr_adv2::Adv2),
        Box::new(vnr_adv3::Adv3),
        Box::new(vnr_lpp::Lpp),
        Box::new(vnr_magical_unity::MagicalUnity),
        Box::new(vnr_mainsystem::MainSystem),
        Box::new(vnr_pbox::Pbox),
        Box::new(vnr_summer_radish::SummerRadish),
        Box::new(vnr_summer_radish::SummerRadish2),
        Box::new(vnr_summer_radish::LostM),
        Box::new(vnr_tcd3::Tcd3),
    ]
}

fn main() -> ExitCode {
    let has_console = console::attach();
    if !has_console {
        install_panic_box();
    }
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if has_console => e.exit(),
        Err(e) => {
            let flag = if e.use_stderr() {
                MessageBoxFlag::ERROR
            } else {
                MessageBoxFlag::INFORMATION
            };
            // The message box is the only way to be seen; nothing else
            // to do if it fails too.
            let _ = show_simple_message_box(flag, "VNRevival", &e.render().to_string(), None);
            return ExitCode::from(u8::try_from(e.exit_code()).unwrap_or(2));
        }
    };
    let command = cli
        .command
        .unwrap_or_else(|| Command::Run(RunArgs::default()));
    match command {
        Command::Engines => {
            for backend in backends() {
                println!("{:<8} {}", backend.id(), backend.name());
            }
            ExitCode::SUCCESS
        }
        Command::Run(args) => {
            let windowed = args.frames.is_none();
            match run(args) {
                Ok(()) => ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("error: {message}");
                    if windowed || !has_console {
                        let _ = show_simple_message_box(
                            MessageBoxFlag::ERROR,
                            "VNRevival",
                            &message,
                            None,
                        );
                    }
                    ExitCode::FAILURE
                }
            }
        }
        Command::Detect { game } => match detect(&game) {
            Ok(Some(info)) => {
                print_info(&info);
                ExitCode::SUCCESS
            }
            Ok(None) => {
                eprintln!("no supported game found in {}", game.display());
                ExitCode::FAILURE
            }
            Err(message) => {
                eprintln!("error: {message}");
                ExitCode::FAILURE
            }
        },
    }
}

impl Default for RunArgs {
    /// `run` with no arguments: the library.
    fn default() -> Self {
        #[derive(Parser)]
        struct Defaults {
            #[command(flatten)]
            run: RunArgs,
        }
        Defaults::parse_from(["vnrevival"]).run
    }
}

/// Opens the library or a game and plays it, in a window or headless.
fn run(args: RunArgs) -> Result<(), String> {
    let options = LaunchOptions {
        entry: args.script,
        font: args.font,
        saves: args.saves,
        mods: args.mods,
    };
    let clicks = args.click_every.map(|n| (n, args.click_at));
    let mut shell = match &args.game {
        Some(game) => shell(game, &options, args.new_game)?,
        None => launcher_shell(&options)?,
    };
    match args.frames {
        Some(frames) => run_headless(&mut shell, frames, clicks, args.screenshot.as_deref()),
        None => sdl::run(&mut shell, &Mixer::new(MIXER_CHANNELS), args.scale),
    }
}

/// Without a console a panic would end the program silently: show its
/// message in a message box as well.
fn install_panic_box() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        let message = format!("VNRevival stopped because of an internal error.\n\n{info}");
        let _ = show_simple_message_box(MessageBoxFlag::ERROR, "VNRevival", &message, None);
    }));
}

/// Detects the game in `dir` and opens it with its backend.
fn open(dir: &Path, options: &LaunchOptions) -> Result<(GameInfo, Box<dyn Session>), String> {
    for backend in backends() {
        let found = backend
            .detect(dir)
            .map_err(|e| format!("{}: {e}", backend.name()))?;
        if let Some(info) = found {
            let session = backend
                .open(&info, options)
                .map_err(|e| format!("{}: {e}", info.title))?;
            return Ok((info, session));
        }
    }
    Err(format!("no supported game found in {}", dir.display()))
}

/// Every backend behind the library.
struct Backends {
    options: LaunchOptions,
}

impl Launcher for Backends {
    fn detect(&self, dir: &Path) -> Result<Option<GameInfo>, String> {
        detect(dir)
    }

    fn open(&self, game: &GameInfo) -> Result<Box<dyn Session>, String> {
        let backend = backends()
            .into_iter()
            .find(|b| b.id() == game.engine)
            .ok_or_else(|| format!("no backend {}", game.engine))?;
        backend
            .open(game, &self.options)
            .map_err(|e| format!("{}: {e}", game.title))
    }
}

/// The game in `dir` inside the universal interface (with the library
/// behind "Change game").
fn shell(dir: &Path, options: &LaunchOptions, new_game: bool) -> Result<Shell, String> {
    let (info, session) = open(dir, options)?;
    let font = vnr_core::shell::load_font(options.font.as_deref())?;
    let saves = options.saves.clone().or_else(|| vnr_core::save_dir(&info));
    let mut shell = Shell::new(
        session,
        font,
        ShellOptions {
            data_dir: vnr_core::user_data_dir(),
            saves,
            font_file: options.font.clone(),
        },
    );
    shell.attach_launcher(
        Box::new(Backends {
            options: options.clone(),
        }),
        &info,
    );
    if new_game {
        shell.begin(Start::NewGame);
    }
    Ok(shell)
}

/// The game library.
fn launcher_shell(options: &LaunchOptions) -> Result<Shell, String> {
    let font = vnr_core::shell::load_font(options.font.as_deref())?;
    Ok(Shell::launcher(
        Box::new(Backends {
            options: options.clone(),
        }),
        font,
        ShellOptions {
            data_dir: vnr_core::user_data_dir(),
            saves: None,
            font_file: options.font.clone(),
        },
    ))
}

fn run_headless(
    shell: &mut Shell,
    frames: u64,
    clicks: Option<(u64, (i32, i32))>,
    screenshot: Option<&Path>,
) -> Result<(), String> {
    let mixer = Mixer::new(MIXER_CHANNELS);
    let script: Vec<(u64, InputEvent)> = match clicks {
        Some((n, (x, y))) if n > 0 => {
            let click = InputEvent::MouseDown {
                button: MouseButton::Left,
                x,
                y,
            };
            (n..frames)
                .step_by(n as usize)
                .map(|f| (f, click.clone()))
                .collect()
        }
        _ => Vec::new(),
    };
    let canvas = vnr_core::run_headless(shell, &mixer, frames, &script);
    if let Some(path) = screenshot {
        canvas
            .save_png(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        println!("saved {}", path.display());
    }
    Ok(())
}

/// Parses `X,Y`.
fn parse_point(text: &str) -> Result<(i32, i32), String> {
    let (x, y) = text
        .split_once(',')
        .ok_or_else(|| format!("expected X,Y, got {text:?}"))?;
    let parse = |v: &str| v.trim().parse::<i32>().map_err(|e| format!("{v:?}: {e}"));
    Ok((parse(x)?, parse(y)?))
}

fn detect(dir: &Path) -> Result<Option<GameInfo>, String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    for backend in backends() {
        if let Some(info) = backend
            .detect(dir)
            .map_err(|e| format!("{}: {e}", backend.name()))?
        {
            return Ok(Some(info));
        }
    }
    Ok(None)
}

fn print_info(info: &GameInfo) {
    println!("title:  {}", info.title);
    println!("engine: {}", info.engine);
    println!("folder: {}", info.root.display());
    for (label, value) in &info.details {
        println!("  {label:<12} {value}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vnr_core::{Canvas, Key};

    /// Whether the extras tab under `x` is the selected one: it is
    /// filled with the vermilion accent (sampled inside the tab, left of
    /// its label).
    fn extras_tab_selected(canvas: &Canvas, x: i32) -> bool {
        let c = canvas.pixel((x - 70) as u32, 148);
        c.r > 150 && c.g < 110
    }

    /// Each installed game (`ADV2_GAME_DIR`, `LPP_GAME_DIR`,
    /// `TCD3_GAME_DIR`, `ADV3_GAME_DIR`, `MAINSYSTEM_GAME_DIR`,
    /// `PBOX_GAME_DIR`, `SUMMER_RADISH_GAME_DIR`, `SUMMER_RADISH2_GAME_DIR`,
    /// `MAGICAL_UNITY_GAME_DIR`, `LOST_M_GAME_DIR`)
    /// is claimed by its own backend and by no other.
    #[test]
    fn each_game_is_claimed_by_one_backend() {
        let games = [
            ("ADV2_GAME_DIR", "adv2"),
            ("LPP_GAME_DIR", "lpp"),
            ("TCD3_GAME_DIR", "tcd3"),
            ("ADV3_GAME_DIR", "adv3"),
            ("MAINSYSTEM_GAME_DIR", "mainsystem"),
            ("PBOX_GAME_DIR", "pbox"),
            ("SUMMER_RADISH_GAME_DIR", "summer-radish"),
            ("SUMMER_RADISH2_GAME_DIR", "summer-radish2"),
            ("MAGICAL_UNITY_GAME_DIR", "magical-unity"),
            ("LOST_M_GAME_DIR", "lost-m"),
        ];
        for (var, engine) in games {
            let Some(dir) = std::env::var_os(var) else {
                eprintln!("{var} not set, skipping");
                continue;
            };
            let claims: Vec<&str> = backends()
                .iter()
                .filter_map(|b| {
                    let found = b.detect(Path::new(&dir));
                    let found = found.unwrap_or_else(|e| panic!("{}: {e}", b.name()));
                    found.map(|_| b.id())
                })
                .collect();
            assert_eq!(claims, [engine], "{var}");
            assert_eq!(detect(Path::new(&dir)).unwrap().unwrap().engine, engine);
        }
    }

    #[test]
    fn command_line_is_consistent() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    /// Opened without arguments (as from a file manager), VNRevival runs
    /// the library with the default options.
    #[test]
    fn no_command_means_the_library() {
        let cli = Cli::try_parse_from(["vnrevival"]).unwrap();
        assert!(cli.command.is_none());
        let args = RunArgs::default();
        assert!(args.game.is_none() && args.frames.is_none() && !args.new_game);
        assert_eq!((args.scale, args.click_at), (1, (0, 0)));
    }

    /// Goes through the interface with Pure Mail: menu, a new game, the
    /// pause menu, settings, history and saves (needs `ADV2_GAME_DIR`;
    /// screenshots go to `$VNR_SHOT_DIR`).
    #[test]
    fn interface_tour() {
        let Some(dir) = std::env::var_os("ADV2_GAME_DIR") else {
            eprintln!("ADV2_GAME_DIR not set, skipping");
            return;
        };
        let scratch = std::env::temp_dir().join(format!("vnr-tour-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let options = LaunchOptions {
            saves: Some(scratch.join("saves")),
            mods: Some(scratch.join("mods")),
            ..LaunchOptions::default()
        };
        // A translation without texts yet, to pick in the settings.
        std::fs::create_dir_all(scratch.join("mods/es")).unwrap();
        std::fs::write(
            scratch.join("mods/es/mod.json"),
            r#"{"name": "Español", "names": {"given": "Kei"}}"#,
        )
        .unwrap();
        let (info, session) = open(Path::new(&dir), &options).unwrap();
        // Show every extra, seen or not.
        std::fs::create_dir_all(scratch.join("data")).unwrap();
        vnr_core::GameSettings { unlock_all: true }
            .store(&scratch.join("saves"))
            .unwrap();
        let Ok(font) = vnr_core::shell::load_font(None) else {
            eprintln!("no font, skipping");
            return;
        };
        let mut shell = Shell::new(
            session,
            font,
            ShellOptions {
                data_dir: Some(scratch.join("data")),
                saves: options.saves.clone(),
                font_file: None,
            },
        );
        shell.attach_launcher(
            Box::new(Backends {
                options: options.clone(),
            }),
            &info,
        );
        let mixer = Mixer::new(MIXER_CHANNELS);
        let shots = std::env::var_os("VNR_SHOT_DIR");
        let shoot = |canvas: &Canvas, name: &str| {
            if let Some(out) = &shots {
                canvas
                    .save_png(&Path::new(out).join(format!("ui-{name}.png")))
                    .unwrap();
            }
        };
        let click = |x, y| InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        };
        let key = InputEvent::KeyDown;

        let canvas = vnr_core::run_headless(&mut shell, &mixer, 3, &[]);
        shoot(&canvas, "menu");
        assert!(!shell.in_game());
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 260))]);
        assert!(shell.in_game());
        // A new game asks for the hero's name; an input method composes
        // a word in the first field.
        let mut frames = 0;
        while shell.text_input().is_none() {
            vnr_core::run_headless(&mut shell, &mixer, 1, &[]);
            frames += 1;
            assert!(frames < 2000, "the names were not asked");
        }
        let composing = InputEvent::Composition("けい".into());
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, composing)]);
        shoot(&canvas, "names");
        let done = [
            (0, InputEvent::Composition(String::new())),
            (1, key(Key::Escape)),
        ];
        vnr_core::run_headless(&mut shell, &mixer, 2, &done);
        assert!(shell.text_input().is_none() && shell.in_game());
        let advance: Vec<_> = (10..1500)
            .step_by(20)
            .map(|f| (f, click(640, 360)))
            .collect();
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 1500, &advance);
        shoot(&canvas, "game");
        assert!(shell.session().can_save());

        for (name, open) in [
            ("pause", key(Key::Escape)),
            ("settings", key(Key::F(4))),
            ("save", key(Key::F(2))),
        ] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, open)]);
            shoot(&canvas, name);
            assert!(!shell.in_game(), "{name} did not open");
            vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
            assert!(shell.in_game(), "{name} did not close");
        }
        // The history is the original's, a screen of the game.
        let wheel = InputEvent::Wheel(1);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, wheel)]);
        shoot(&canvas, "history");
        assert!(shell.session().own_screen(), "history did not open");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(!shell.session().own_screen(), "history did not close");
        assert!(shell.in_game());

        // The text and reading settings.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::F(4)))]);
        for (name, x) in [
            ("settings-text", 640),
            ("settings-reading", 810),
            ("settings-game", 980),
        ] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, 160))]);
            shoot(&canvas, name);
        }
        // The translation (sixth row): picking it renames the hero, and
        // picking the original again brings the names back.
        let translation = click(1000, 204 + 5 * 56 + 25);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, translation.clone())]);
        shoot(&canvas, "settings-translation");
        let given = |shell: &mut Shell| {
            let fields = shell.session_mut().options(vnr_core::Language::English);
            fields.into_iter().find(|f| f.id == "given").unwrap().value
        };
        assert_eq!(given(&mut shell), "Kei");
        vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, translation)]);
        assert_eq!(given(&mut shell), "圭");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        // Auto mode, shown over the game.
        let a = key(Key::Char('a'));
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, a.clone())]);
        assert!(shell.auto());
        shoot(&canvas, "auto");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, a)]);

        // Main menu (pause, 7th item), then the extras.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        assert!(!shell.in_game());
        for (name, x, y) in [
            ("gallery", 600, 390),
            ("viewer", 150, 250),
            ("viewer-next", 640, 360),
        ] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, y))]);
            shoot(&canvas, name);
        }
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        for (name, x) in [("music", 350), ("scenes", 520)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, 160))]);
            assert!(
                extras_tab_selected(&canvas, x),
                "the {name} tab did not open"
            );
            shoot(&canvas, name);
        }
        // Replay the second scene (the first is the opening movie).
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 300, &[(0, click(334, 250))]);
        assert!(shell.in_game());
        shoot(&canvas, "replay");

        // Leave the replay, then "Change game": the library, and the
        // folder picker where the game was found.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(600, 510))]);
        assert!(!shell.in_game());
        assert_eq!(shell.session().title(), "VNRevival");
        shoot(&canvas, "library");
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(800, 70))]);
        shoot(&canvas, "picker");
        let _ = std::fs::remove_dir_all(scratch);
    }

    /// Goes through the interface with Large PonPon: menu, a new game
    /// with its names, the game's options and the extras (needs
    /// `LPP_GAME_DIR`; screenshots go to `$VNR_SHOT_DIR` as `lpp-*.png`).
    #[test]
    fn lpp_interface_tour() {
        let Some(dir) = std::env::var_os("LPP_GAME_DIR") else {
            eprintln!("LPP_GAME_DIR not set, skipping");
            return;
        };
        let scratch = std::env::temp_dir().join(format!("vnr-lpp-tour-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let options = LaunchOptions {
            saves: Some(scratch.join("saves")),
            mods: Some(scratch.join("mods")),
            ..LaunchOptions::default()
        };
        let (info, session) = open(Path::new(&dir), &options).unwrap();
        assert_eq!(info.engine, "lpp");
        std::fs::create_dir_all(scratch.join("data")).unwrap();
        vnr_core::GameSettings { unlock_all: true }
            .store(&scratch.join("saves"))
            .unwrap();
        let Ok(font) = vnr_core::shell::load_font(None) else {
            eprintln!("no font, skipping");
            return;
        };
        let mut shell = Shell::new(
            session,
            font,
            ShellOptions {
                data_dir: Some(scratch.join("data")),
                saves: options.saves.clone(),
                font_file: None,
            },
        );
        let mixer = Mixer::new(MIXER_CHANNELS);
        let shots = std::env::var_os("VNR_SHOT_DIR");
        let shoot = |canvas: &Canvas, name: &str| {
            if let Some(out) = &shots {
                canvas
                    .save_png(&Path::new(out).join(format!("lpp-{name}.png")))
                    .unwrap();
            }
        };
        let click = |x, y| InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        };
        let key = InputEvent::KeyDown;

        let canvas = vnr_core::run_headless(&mut shell, &mixer, 3, &[]);
        shoot(&canvas, "menu");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 260))]);
        assert!(shell.in_game());
        // A new game asks for the names first.
        let mut frames = 0;
        while shell.text_input().is_none() {
            vnr_core::run_headless(&mut shell, &mixer, 1, &[]);
            frames += 1;
            assert!(frames < 2000, "the names were not asked");
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 1, &[]);
        shoot(&canvas, "names");
        // More options than fit: the wheel shows the rest.
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, InputEvent::Wheel(-20))]);
        shoot(&canvas, "names-more");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(shell.text_input().is_none() && shell.in_game());
        // Enter goes on until a message can be saved; at the first
        // choice, down picks "skip the prologue".
        let mut frames = 0;
        while !shell.session().can_save() {
            let go = [(0, key(Key::Down)), (1, key(Key::Enter))];
            vnr_core::run_headless(&mut shell, &mixer, 20, &go);
            frames += 20;
            assert!(frames < 6000, "no message to save");
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 60, &[]);
        shoot(&canvas, "game");

        // The game's own options: names, PonPon mode, voices.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::F(4)))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(980, 160))]);
        shoot(&canvas, "settings-game");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(shell.in_game());

        // Main menu (pause, 7th item), then the extras.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        assert!(!shell.in_game());
        for (name, x, y) in [("gallery", 600, 390), ("viewer", 150, 250)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, y))]);
            shoot(&canvas, name);
        }
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        for (name, x) in [("music", 350), ("scenes", 520)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, 160))]);
            assert!(
                extras_tab_selected(&canvas, x),
                "the {name} tab did not open"
            );
            shoot(&canvas, name);
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 300, &[(0, click(150, 250))]);
        assert!(shell.in_game());
        shoot(&canvas, "replay");
        let _ = std::fs::remove_dir_all(scratch);
    }
    /// Goes through the interface with 果てしなく青い: menu, a new game
    /// from the season select, the game's options and the extras (needs
    /// `TCD3_GAME_DIR`; screenshots go to `$VNR_SHOT_DIR` as `tcd3-*.png`).
    #[test]
    fn tcd3_interface_tour() {
        let Some(dir) = std::env::var_os("TCD3_GAME_DIR") else {
            eprintln!("TCD3_GAME_DIR not set, skipping");
            return;
        };
        let scratch = std::env::temp_dir().join(format!("vnr-tcd3-tour-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let options = LaunchOptions {
            saves: Some(scratch.join("saves")),
            mods: Some(scratch.join("mods")),
            ..LaunchOptions::default()
        };
        let (info, session) = open(Path::new(&dir), &options).unwrap();
        assert_eq!(info.engine, "tcd3");
        std::fs::create_dir_all(scratch.join("data")).unwrap();
        vnr_core::GameSettings { unlock_all: true }
            .store(&scratch.join("saves"))
            .unwrap();
        let Ok(font) = vnr_core::shell::load_font(None) else {
            eprintln!("no font, skipping");
            return;
        };
        let mut shell = Shell::new(
            session,
            font,
            ShellOptions {
                data_dir: Some(scratch.join("data")),
                saves: options.saves.clone(),
                font_file: None,
            },
        );
        let mixer = Mixer::new(MIXER_CHANNELS);
        let shots = std::env::var_os("VNR_SHOT_DIR");
        let shoot = |canvas: &Canvas, name: &str| {
            if let Some(out) = &shots {
                canvas
                    .save_png(&Path::new(out).join(format!("tcd3-{name}.png")))
                    .unwrap();
            }
        };
        let click = |x, y| InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        };
        let key = InputEvent::KeyDown;

        let canvas = vnr_core::run_headless(&mut shell, &mixer, 3, &[]);
        shoot(&canvas, "menu");
        // A new game opens on the season select of the last book.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 260))]);
        assert!(shell.in_game());
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 30, &[]);
        shoot(&canvas, "seasons");
        // Down to 始業式 (past 戻る), and Enter.
        let go = [
            (0, key(Key::Down)),
            (1, key(Key::Down)),
            (2, key(Key::Enter)),
        ];
        vnr_core::run_headless(&mut shell, &mixer, 3, &go);
        // Enter goes on until a message can be saved.
        let mut frames = 0;
        while !shell.session().can_save() {
            vnr_core::run_headless(&mut shell, &mixer, 20, &[(0, key(Key::Enter))]);
            frames += 20;
            assert!(frames < 6000, "no message to save");
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 60, &[]);
        shoot(&canvas, "game");

        // The game's own options: the translation.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::F(4)))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(980, 160))]);
        shoot(&canvas, "settings-game");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(shell.in_game());

        // Main menu (pause, 7th item), then the extras.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        assert!(!shell.in_game());
        for (name, x, y) in [("gallery", 600, 390), ("viewer", 150, 250)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, y))]);
            shoot(&canvas, name);
        }
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        for (name, x) in [("music", 350), ("scenes", 520)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, 160))]);
            assert!(
                extras_tab_selected(&canvas, x),
                "the {name} tab did not open"
            );
            shoot(&canvas, name);
        }
        // The second scene: the first memory (the first is the opening).
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 300, &[(0, click(364, 250))]);
        assert!(shell.in_game());
        shoot(&canvas, "replay");
        let _ = std::fs::remove_dir_all(scratch);
    }

    /// Goes through the interface with 妹でいこう！: a new game, the game's
    /// own backlog and options, its own title with おたのしみ and its CG
    /// mode, and VNRevival's extras, with a replay (needs
    /// `MAINSYSTEM_GAME_DIR`; screenshots go to `$VNR_SHOT_DIR` as
    /// `mainsystem-*.png`).
    #[test]
    fn mainsystem_interface_tour() {
        let Some(dir) = std::env::var_os("MAINSYSTEM_GAME_DIR") else {
            eprintln!("MAINSYSTEM_GAME_DIR not set, skipping");
            return;
        };
        let scratch = std::env::temp_dir().join(format!("vnr-ms-tour-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let options = LaunchOptions {
            saves: Some(scratch.join("saves")),
            mods: Some(scratch.join("mods")),
            ..LaunchOptions::default()
        };
        // A finished game (system bit 0): the title shows おたのしみ.
        std::fs::create_dir_all(scratch.join("saves")).unwrap();
        std::fs::write(scratch.join("saves").join("SYSTEM.BIN"), [1u8]).unwrap();
        let (info, session) = open(Path::new(&dir), &options).unwrap();
        assert_eq!(info.engine, "mainsystem");
        std::fs::create_dir_all(scratch.join("data")).unwrap();
        vnr_core::GameSettings { unlock_all: true }
            .store(&scratch.join("saves"))
            .unwrap();
        let Ok(font) = vnr_core::shell::load_font(None) else {
            eprintln!("no font, skipping");
            return;
        };
        let mut shell = Shell::new(
            session,
            font,
            ShellOptions {
                data_dir: Some(scratch.join("data")),
                saves: options.saves.clone(),
                font_file: None,
            },
        );
        let mixer = Mixer::new(MIXER_CHANNELS);
        let shots = std::env::var_os("VNR_SHOT_DIR");
        let shoot = |canvas: &Canvas, name: &str| {
            if let Some(out) = &shots {
                canvas
                    .save_png(&Path::new(out).join(format!("mainsystem-{name}.png")))
                    .unwrap();
            }
        };
        let click = |x, y| InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        };
        let key = InputEvent::KeyDown;

        let canvas = vnr_core::run_headless(&mut shell, &mixer, 3, &[]);
        shoot(&canvas, "menu");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 260))]);
        assert!(shell.in_game());
        // Enter goes on until a message can be saved.
        let mut frames = 0;
        while !shell.session().can_save() {
            vnr_core::run_headless(&mut shell, &mixer, 20, &[(0, key(Key::Enter))]);
            frames += 20;
            assert!(frames < 6000, "no message to save");
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 60, &[]);
        shoot(&canvas, "game");

        // The game's own backlog: the wheel up opens it, Escape closes it.
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, InputEvent::Wheel(1))]);
        assert!(shell.session().own_screen(), "no backlog");
        shoot(&canvas, "backlog");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(!shell.session().own_screen() && shell.in_game());

        // The game's own options.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::F(4)))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(980, 160))]);
        shoot(&canvas, "settings-game");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(shell.in_game());

        // The game's own title as the start screen: main menu (pause, 7th
        // item) goes to it. Clicks above the buttons pass the logo and the
        // cover. The 800×600 game fills 960×720 from x = 160, so a button
        // at the game's y = 323 + 45 i is at 388 + 54 i here.
        let mut settings = shell.settings().clone();
        settings.start = vnr_core::settings::StartScreen::Original;
        shell.set_settings(settings.clone());
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        assert!(shell.in_game() && shell.session().at_title());
        let past: Vec<_> = (0..20).map(|i| (i * 30, click(640, 200))).collect();
        vnr_core::run_headless(&mut shell, &mixer, 600, &past);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 60, &[]);
        assert!(shell.session().at_title());
        shoot(&canvas, "title");
        // おたのしみ (4th button), and back (its 4th).
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 60, &[(0, click(640, 574))]);
        shoot(&canvas, "title-extras");
        vnr_core::run_headless(&mut shell, &mixer, 60, &[(0, click(640, 574))]);
        // The original's CG mode (おたのしみ, its 1st button), through its
        // fades; Escape goes back to the title's cover.
        vnr_core::run_headless(&mut shell, &mixer, 60, &[(0, click(640, 574))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 150, &[(0, click(640, 412))]);
        assert!(shell.session().own_screen(), "no CG mode");
        shoot(&canvas, "title-cg-mode");
        vnr_core::run_headless(&mut shell, &mixer, 150, &[(0, key(Key::Escape))]);
        assert!(shell.session().at_title() && !shell.session().own_screen());
        // The original's option screen (おぷしょん, the 3rd button, past
        // the cover); Escape goes back to the title.
        vnr_core::run_headless(&mut shell, &mixer, 60, &[(0, click(640, 200))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 90, &[(0, click(640, 520))]);
        assert!(shell.session().own_screen(), "no option screen");
        shoot(&canvas, "title-options");
        vnr_core::run_headless(&mut shell, &mixer, 90, &[(0, key(Key::Escape))]);
        assert!(shell.session().at_title() && !shell.session().own_screen());
        settings.start = vnr_core::settings::StartScreen::Universal;
        shell.set_settings(settings);

        // Main menu (pause, 7th item), then the extras.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        assert!(!shell.in_game());
        for (name, x, y) in [("gallery", 600, 390), ("viewer", 150, 250)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, y))]);
            shoot(&canvas, name);
        }
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        for (name, x) in [("music", 350), ("scenes", 520)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, 160))]);
            assert!(
                extras_tab_selected(&canvas, x),
                "the {name} tab did not open"
            );
            shoot(&canvas, name);
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 300, &[(0, click(150, 250))]);
        assert!(shell.in_game());
        shoot(&canvas, "replay");
        let _ = std::fs::remove_dir_all(scratch);
    }

    /// Goes through the interface with ぷれじゃ〜ボックス: the start menu,
    /// the typing game's and the quiz's menus, the side story with the
    /// game's options and the history, and the extras with the scenes (needs
    /// `PBOX_GAME_DIR`; screenshots go to `$VNR_SHOT_DIR` as `pbox-*.png`).
    #[test]
    fn pbox_interface_tour() {
        let Some(dir) = std::env::var_os("PBOX_GAME_DIR") else {
            eprintln!("PBOX_GAME_DIR not set, skipping");
            return;
        };
        let scratch = std::env::temp_dir().join(format!("vnr-pbox-tour-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let options = LaunchOptions {
            saves: Some(scratch.join("saves")),
            mods: Some(scratch.join("mods")),
            ..LaunchOptions::default()
        };
        let (info, session) = open(Path::new(&dir), &options).unwrap();
        assert_eq!(info.engine, "pbox");
        std::fs::create_dir_all(scratch.join("data")).unwrap();
        vnr_core::GameSettings { unlock_all: true }
            .store(&scratch.join("saves"))
            .unwrap();
        let Ok(font) = vnr_core::shell::load_font(None) else {
            eprintln!("no font, skipping");
            return;
        };
        let mut shell = Shell::new(
            session,
            font,
            ShellOptions {
                data_dir: Some(scratch.join("data")),
                saves: options.saves.clone(),
                font_file: None,
            },
        );
        let mixer = Mixer::new(MIXER_CHANNELS);
        let shots = std::env::var_os("VNR_SHOT_DIR");
        let shoot = |canvas: &Canvas, name: &str| {
            if let Some(out) = &shots {
                canvas
                    .save_png(&Path::new(out).join(format!("pbox-{name}.png")))
                    .unwrap();
            }
        };
        let click = |x, y| InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        };
        let key = InputEvent::KeyDown;
        // The game's menus go round their ends; Up from the first entry
        // (where the INI's `MouseMove` puts the pointer) or from none goes
        // to the last one.
        //
        // A new game from VNRevival's menu, through the greeting, to the
        // game's start menu: Up and Enter take the greeting menu's second
        // entry.
        let to_start_menu = |shell: &mut Shell| {
            vnr_core::run_headless(shell, &mixer, 1, &[(0, click(600, 260))]);
            assert!(shell.in_game());
            let go = [(0, key(Key::Up)), (1, key(Key::Enter))];
            let mut frames = 0;
            while !shell.session().at_title() {
                vnr_core::run_headless(shell, &mixer, 20, &go);
                frames += 20;
                assert!(frames < 20_000, "no start menu");
            }
            // The menu's cross-fade.
            vnr_core::run_headless(shell, &mixer, 60, &[])
        };
        // Up to the last entry, Down `n` times round the end: entry `n - 1`.
        let to_entry = |n: u64| {
            let mut keys = vec![(0, key(Key::Up))];
            keys.extend((1..=n).map(|f| (f, key(Key::Down))));
            keys
        };
        let pick = |shell: &mut Shell, n: u64| {
            let mut keys = to_entry(n);
            keys.push((n + 1, key(Key::Enter)));
            vnr_core::run_headless(shell, &mixer, n + 2, &keys);
        };
        let to_main_menu = |shell: &mut Shell| {
            vnr_core::run_headless(shell, &mixer, 1, &[(0, key(Key::Escape))]);
            vnr_core::run_headless(shell, &mixer, 1, &[(0, click(600, 530))]);
            assert!(!shell.in_game());
        };

        let canvas = vnr_core::run_headless(&mut shell, &mixer, 3, &[]);
        shoot(&canvas, "menu");
        let canvas = to_start_menu(&mut shell);
        shoot(&canvas, "start-menu");
        // Under the pointer, the quiz fills the big screen.
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 30, &to_entry(2));
        shoot(&canvas, "start-menu-quiz");

        // The typing game (first entry) and the quiz (second).
        for (name, n) in [("typing", 1), ("quiz", 2)] {
            to_main_menu(&mut shell);
            to_start_menu(&mut shell);
            pick(&mut shell, n);
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 300, &[]);
            assert!(!shell.session().at_title(), "{name} did not open");
            shoot(&canvas, name);
        }

        // The side story (third entry): its title, then its first
        // message that can be saved.
        to_main_menu(&mut shell);
        to_start_menu(&mut shell);
        pick(&mut shell, 3);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 300, &[]);
        shoot(&canvas, "side-title");
        pick(&mut shell, 1);
        let mut frames = 0;
        while !shell.session().can_save() {
            vnr_core::run_headless(&mut shell, &mixer, 20, &[(0, key(Key::Enter))]);
            frames += 20;
            assert!(frames < 6000, "no message to save");
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 60, &[]);
        shoot(&canvas, "game");

        // The game's own options, and the history.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::F(4)))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(980, 160))]);
        shoot(&canvas, "settings-game");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(shell.in_game());
        // The history is the original's, a screen of the game.
        let wheel = InputEvent::Wheel(1);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, wheel)]);
        shoot(&canvas, "history");
        assert!(shell.session().own_screen(), "history did not open");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(!shell.session().own_screen(), "history did not close");
        assert!(shell.in_game());

        // The extras: the gallery, the music room and the scenes.
        to_main_menu(&mut shell);
        for (name, x, y) in [("gallery", 600, 390), ("viewer", 150, 250)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, y))]);
            shoot(&canvas, name);
        }
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        for (name, x) in [("music", 350), ("scenes", 520)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, 160))]);
            assert!(
                extras_tab_selected(&canvas, x),
                "the {name} tab did not open"
            );
            shoot(&canvas, name);
        }
        // Replay the first scene; Escape leaves it.
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 300, &[(0, click(150, 250))]);
        assert!(shell.in_game());
        shoot(&canvas, "replay");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        let _ = std::fs::remove_dir_all(scratch);
    }

    /// Goes through the interface with マジカル★ユニティー: a new game's
    /// first scene, a question and its answer, the pause menu and the
    /// game's options, its own title, and the extras, with an ending's
    /// staff roll replayed (needs `MAGICAL_UNITY_GAME_DIR`; screenshots go
    /// to `$VNR_SHOT_DIR` as `magical-unity-*.png`).
    #[test]
    fn magical_unity_interface_tour() {
        let Some(dir) = std::env::var_os("MAGICAL_UNITY_GAME_DIR") else {
            eprintln!("MAGICAL_UNITY_GAME_DIR not set, skipping");
            return;
        };
        let scratch = std::env::temp_dir().join(format!("vnr-mu-tour-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let options = LaunchOptions {
            saves: Some(scratch.join("saves")),
            mods: Some(scratch.join("mods")),
            ..LaunchOptions::default()
        };
        let (info, session) = open(Path::new(&dir), &options).unwrap();
        assert_eq!(info.engine, "magical-unity");
        std::fs::create_dir_all(scratch.join("data")).unwrap();
        vnr_core::GameSettings { unlock_all: true }
            .store(&scratch.join("saves"))
            .unwrap();
        let Ok(font) = vnr_core::shell::load_font(None) else {
            eprintln!("no font, skipping");
            return;
        };
        let mut shell = Shell::new(
            session,
            font,
            ShellOptions {
                data_dir: Some(scratch.join("data")),
                saves: options.saves.clone(),
                font_file: None,
            },
        );
        let mixer = Mixer::new(MIXER_CHANNELS);
        let shots = std::env::var_os("VNR_SHOT_DIR");
        let shoot = |canvas: &Canvas, name: &str| {
            if let Some(out) = &shots {
                canvas
                    .save_png(&Path::new(out).join(format!("magical-unity-{name}.png")))
                    .unwrap();
            }
        };
        let click = |x, y| InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        };
        let key = InputEvent::KeyDown;

        let canvas = vnr_core::run_headless(&mut shell, &mixer, 3, &[]);
        shoot(&canvas, "menu");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 260))]);
        assert!(shell.in_game());
        // The prologue movie, skipped, then stage 1's first scene.
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 120, &[]);
        shoot(&canvas, "prologue");
        let skip = [(0, key(Key::Control)), (2, InputEvent::KeyUp(Key::Control))];
        vnr_core::run_headless(&mut shell, &mixer, 3, &skip);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 90, &[]);
        assert!(shell.session().can_save());
        shoot(&canvas, "scene");

        // Skipped to the first question; the first answer is clicked.
        let skip = [
            (0, key(Key::Control)),
            (240, InputEvent::KeyUp(Key::Control)),
        ];
        vnr_core::run_headless(&mut shell, &mixer, 241, &skip);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 60, &[]);
        shoot(&canvas, "quiz");
        // Plate 0's middle: the 800×600 game fills 960×720 from x = 160.
        let (x, y) = (160 + (0x71 + 0x11d / 2) * 6 / 5, (0x200 + 0x21 / 2) * 6 / 5);
        let answer = [(0, InputEvent::MouseMove { x, y }), (1, click(x, y))];
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 20, &answer);
        shoot(&canvas, "answer");

        // The pause menu and the game's options.
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, key(Key::Escape))]);
        shoot(&canvas, "pause");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::F(4)))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(980, 160))]);
        shoot(&canvas, "settings-game");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(shell.in_game());

        // The game's own title as the start screen: main menu (pause, 7th
        // item) goes to it, past the logo.
        let mut settings = shell.settings().clone();
        settings.start = vnr_core::settings::StartScreen::Original;
        shell.set_settings(settings.clone());
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        let mut frames = 0;
        while !shell.session().at_title() {
            vnr_core::run_headless(&mut shell, &mixer, 20, &[]);
            frames += 20;
            assert!(frames < 1200, "no title");
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 90, &[]);
        assert!(shell.in_game() && shell.session().at_title());
        shoot(&canvas, "title");
        settings.start = vnr_core::settings::StartScreen::Universal;
        shell.set_settings(settings);

        // Main menu, then the extras, with an ending replayed.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        assert!(!shell.in_game());
        for (name, x, y) in [("gallery", 600, 390), ("viewer", 150, 250)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, y))]);
            shoot(&canvas, name);
        }
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        for (name, x) in [("music", 350), ("scenes", 520)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, 160))]);
            assert!(
                extras_tab_selected(&canvas, x),
                "the {name} tab did not open"
            );
            shoot(&canvas, name);
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 300, &[(0, click(150, 250))]);
        assert!(shell.in_game() && shell.session().in_scene());
        shoot(&canvas, "replay");
        let _ = std::fs::remove_dir_all(scratch);
    }

    /// Goes through the interface with サマー・ラディッシュ・バケーション！！:
    /// a new game with the names and the uniform, the history, the game's
    /// options, its own title, and the extras, with a replay (needs
    /// `SUMMER_RADISH_GAME_DIR`; screenshots go to `$VNR_SHOT_DIR` as
    /// `summer-radish-*.png`).
    #[test]
    fn summer_radish_interface_tour() {
        summer_radish_tour(SummerRadishTour {
            var: "SUMMER_RADISH_GAME_DIR",
            engine: "summer-radish",
            names: true,
            sure: Some((300, 420)),
        });
    }

    /// The same with サマーラディッシュ２, which asks no names (needs
    /// `SUMMER_RADISH2_GAME_DIR`; screenshots are `summer-radish2-*.png`).
    #[test]
    fn summer_radish2_interface_tour() {
        summer_radish_tour(SummerRadishTour {
            var: "SUMMER_RADISH2_GAME_DIR",
            engine: "summer-radish2",
            names: false,
            sure: Some((300, 425)),
        });
    }

    /// The same with ＬＯＳＴ－Ｍ, which asks the names and no uniform (needs
    /// `LOST_M_GAME_DIR`; screenshots are `lost-m-*.png`).
    #[test]
    fn lost_m_interface_tour() {
        summer_radish_tour(SummerRadishTour {
            var: "LOST_M_GAME_DIR",
            engine: "lost-m",
            names: true,
            sure: None,
        });
    }

    /// What differs between the games of the Summer Radish engine in their
    /// tour.
    struct SummerRadishTour {
        var: &'static str,
        /// The engine, which names the screenshots too.
        engine: &'static str,
        /// Whether a new game asks for the names first.
        names: bool,
        /// Where the はい of the uniform's question is in the game; none when
        /// no uniform is asked.
        sure: Option<(i32, i32)>,
    }

    fn summer_radish_tour(tour: SummerRadishTour) {
        let Some(dir) = std::env::var_os(tour.var) else {
            eprintln!("{} not set, skipping", tour.var);
            return;
        };
        let scratch =
            (std::env::temp_dir()).join(format!("vnr-{}-tour-{}", tour.engine, std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let options = LaunchOptions {
            saves: Some(scratch.join("saves")),
            mods: Some(scratch.join("mods")),
            ..LaunchOptions::default()
        };
        let (info, session) = open(Path::new(&dir), &options).unwrap();
        assert_eq!(info.engine, tour.engine);
        std::fs::create_dir_all(scratch.join("data")).unwrap();
        vnr_core::GameSettings { unlock_all: true }
            .store(&scratch.join("saves"))
            .unwrap();
        let Ok(font) = vnr_core::shell::load_font(None) else {
            eprintln!("no font, skipping");
            return;
        };
        let mut shell = Shell::new(
            session,
            font,
            ShellOptions {
                data_dir: Some(scratch.join("data")),
                saves: options.saves.clone(),
                font_file: None,
            },
        );
        let mixer = Mixer::new(MIXER_CHANNELS);
        let shots = std::env::var_os("VNR_SHOT_DIR");
        let shoot = |canvas: &Canvas, name: &str| {
            if let Some(out) = &shots {
                canvas
                    .save_png(&Path::new(out).join(format!("{}-{name}.png", tour.engine)))
                    .unwrap();
            }
        };
        let click = |x, y| InputEvent::MouseDown {
            button: MouseButton::Left,
            x,
            y,
        };
        let key = InputEvent::KeyDown;

        let canvas = vnr_core::run_headless(&mut shell, &mixer, 3, &[]);
        shoot(&canvas, "menu");
        // A new game asks for the names first (Ver1.1, ＬＯＳＴ－Ｍ), then for
        // the uniform (not ＬＯＳＴ－Ｍ).
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 3, &[(0, click(600, 260))]);
        if tour.names {
            assert!(!shell.in_game(), "no names asked");
            shoot(&canvas, "names");
            vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        }
        assert!(shell.in_game());
        if let Some(sure) = tour.sure {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 80, &[]);
            shoot(&canvas, "uniforms");
            // The middle uniform, a click to be asked, and はい, the mouse
            // brought over each first. The 800×600 game fills 960×720 from
            // x = 160.
            let over = |(x, y): (i32, i32)| {
                let (x, y) = (160 + x * 6 / 5, y * 6 / 5);
                [(0, InputEvent::MouseMove { x, y }), (1, click(x, y))]
            };
            vnr_core::run_headless(&mut shell, &mixer, 80, &over((400, 300)));
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 80, &over((400, 300)));
            shoot(&canvas, "uniform-sure");
            vnr_core::run_headless(&mut shell, &mixer, 80, &over(sure));
        }
        // Enter goes on until a message can be saved.
        let mut frames = 0;
        while !shell.session().can_save() {
            vnr_core::run_headless(&mut shell, &mixer, 20, &[(0, key(Key::Enter))]);
            frames += 20;
            assert!(frames < 6000, "no message to save");
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 60, &[]);
        shoot(&canvas, "game");

        // The history, and the game's own options.
        let wheel = InputEvent::Wheel(1);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, wheel)]);
        shoot(&canvas, "history");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::F(4)))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(980, 160))]);
        shoot(&canvas, "settings-game");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        assert!(shell.in_game());

        // The game's own title as the start screen: main menu (pause, 7th
        // item) goes to it, past the logo and the movie.
        let mut settings = shell.settings().clone();
        settings.start = vnr_core::settings::StartScreen::Original;
        shell.set_settings(settings.clone());
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, key(Key::Escape))]);
        shoot(&canvas, "pause");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        let mut frames = 0;
        while !shell.session().at_title() {
            vnr_core::run_headless(&mut shell, &mixer, 20, &[(0, key(Key::Enter))]);
            frames += 20;
            assert!(frames < 6000, "no title");
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 90, &[]);
        assert!(shell.in_game() && shell.session().at_title());
        shoot(&canvas, "title");
        settings.start = vnr_core::settings::StartScreen::Universal;
        shell.set_settings(settings);

        // Main menu, then the extras.
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 1, &[]);
        shoot(&canvas, "title-pause");
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, click(600, 530))]);
        assert!(!shell.in_game());
        for (name, x, y) in [("gallery", 600, 390), ("viewer", 150, 250)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, y))]);
            shoot(&canvas, name);
        }
        vnr_core::run_headless(&mut shell, &mixer, 1, &[(0, key(Key::Escape))]);
        for (name, x) in [("music", 350), ("scenes", 520)] {
            let canvas = vnr_core::run_headless(&mut shell, &mixer, 2, &[(0, click(x, 160))]);
            assert!(
                extras_tab_selected(&canvas, x),
                "the {name} tab did not open"
            );
            shoot(&canvas, name);
        }
        let canvas = vnr_core::run_headless(&mut shell, &mixer, 300, &[(0, click(150, 250))]);
        assert!(shell.in_game());
        shoot(&canvas, "replay");
        let _ = std::fs::remove_dir_all(scratch);
    }
}
