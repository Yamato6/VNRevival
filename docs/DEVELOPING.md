# Developing VNRevival

How VNRevival is put together, how to build and test it, and how
releases are made. For playing, see the [user manual](MANUAL.md).

* [How it fits together](#how-it-fits-together)
* [Building and testing](#building-and-testing)
* [Command line](#command-line)
* [Pure Mail: what is implemented](#pure-mail-what-is-implemented)
* [Large PonPon: what is implemented](#large-ponpon-what-is-implemented)
* [Release packages](#release-packages)
* [Working on VNTools-rs at the same time](#working-on-vntools-rs-at-the-same-time)

## How it fits together

```
VNTools-rs (format crates)      VNRevival
┌──────────────────────┐        ┌───────────────────────────────────────┐
│ overflow-adv2        │──────▶ │ vnr-adv2   backend: engine → Session   │
│   packs, LZSS, ...   │        │ vnr-lpp    backend: engine → Session   │
│ overflow-lpp         │──────▶ │ vnr-core   runtime, interface, Backend │
│ indeo (video)        │        │ vnrevival  the executable              │
└──────────────────────┘        └───────────────────────────────────────┘
```

* **[VNTools-rs](https://github.com/Yamato6/VNTools-rs)** holds the
  readers for each engine's file formats, plus extraction tools and the
  reverse-engineering notes. Formats are figured out there first.
* **`vnr-core`** is engine-independent: the [`Backend`] interface, the
  shared runtime (a software compositor, a mixer for 44.1 kHz stereo
  clips with loops, Japanese text with installed fonts, input events)
  and the **universal interface**, `Shell`: the game library, main menu,
  pause menu, save slots, message history, settings and extras, the same
  for every game. A game is a `Session` that only plays itself; the shell
  shows its screen inside an interface laid out at 1280 × 720 and drawn
  at the window's resolution (up to 2560 × 1440). A session can leave its
  text out of its screen and draw it as an overlay at that resolution,
  and `upscale` enlarges the game's screen to the window (Lanczos, with
  optional CAS sharpening). The `audio` mixer fades stopped clips and
  volume changes over 5 ms, limits instead of clipping, and can lower
  the hiss of lossy clips in quiet passages. Nothing here knows about
  windows or devices, so it runs headless in tests.
* **`vnrevival`** is the executable. It drives the shell with SDL2
  (window, scaling, vsync, audio, input) or without any device for
  screenshots.
* **`vnr-<engine>`** crates are backends: they use the format crates to
  turn an original engine's scripts and assets into a `Session`.

Adding a new engine means adding its format crate to VNTools-rs and a
backend crate here; the runtime and the interface stay the same.

[`Backend`]: ../crates/vnr-core/src/lib.rs

## Building and testing

Requires Rust 1.87 or newer, plus **CMake** and a C compiler: SDL2 is
built from source and linked statically (the `bundled` and `static-link`
features of the `sdl2` crate), so the result has no SDL DLL to ship.

* **Windows:** Visual Studio or its Build Tools. If `cmake` is not on
  `PATH`, point the `CMAKE` environment variable at the one Visual Studio
  ships (`Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe`),
  for example in `.cargo/config.toml` under `[env]`.
* **Linux:** `cmake` and the development headers SDL needs for a window
  and sound, e.g. on Debian/Ubuntu
  `sudo apt install cmake libx11-dev libxext-dev libxrandr-dev libxcursor-dev libxi-dev libxss-dev libwayland-dev libxkbcommon-dev libasound2-dev libpulse-dev`.
* **macOS:** `brew install cmake`.

```sh
cargo build --release
cargo test
```

Tests that need real game data are skipped unless an environment variable
points at the install: `ADV2_GAME_DIR` for Pure Mail, `LPP_GAME_DIR` for
Large PonPon. With `VNR_SHOT_DIR` set, some of them also save screenshots
there (`interface_tour` and `lpp_interface_tour` go through the
interface with each game; `walks_a_route` plays a Large PonPon route
through its choices, map and heart menu, `follows_the_guide` plays it
to its five-heroine ending, and `routes_of_the_walkthrough` plays every
route of a second walkthrough to its ending):

```sh
ADV2_GAME_DIR="/path/to/PMAILDVD" LPP_GAME_DIR="/path/to/LPONPON" cargo test
```

CI runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`
and `cargo test` on Windows, Linux and macOS.

A build of your own uses the installed fonts: install Noto Sans JP from
Google Fonts on Windows and macOS, or `fonts-noto-cjk` on Linux.
VNRevival also looks for fonts in `fonts` next to the executable,
`../Resources/fonts` (macOS app) and `../share/vnrevival/fonts`
(AppImage), after the installed ones.

Games with MIDI music need a General MIDI SoundFont (`.sf2`), which is
not kept in git. VNRevival uses, in this order: the file named by the
`VNR_SOUNDFONT` environment variable; the first `.sf2` in
`soundfonts` in the user data folder (`%APPDATA%\VNRevival\soundfonts`
on Windows); and `soundfonts/GeneralUser-GS.sf2` in the same places as
the fonts. For development, put
[GeneralUser GS](https://github.com/mrbumpy409/GeneralUser-GS) in the
user data folder (`packaging/package.sh` names the pinned commit).
Without a SoundFont the games run without MIDI music, and the test that
synthesizes a song is skipped.

## Command line

```sh
cargo run --release -- engines             # list supported engines
cargo run --release -- detect "<game dir>" # identify a game install
cargo run --release -- run                 # the game library
cargo run --release -- run "<game dir>"    # play a game directly
```

Without a command, `run` is assumed: opening the executable from a file
manager shows the library. On Windows it is a GUI program (no console
window); started from a terminal it still prints there, but the
terminal does not wait for it (in PowerShell, `Start-Process -Wait
-NoNewWindow` does). Errors are also shown in a message box.

`run` options:

| Option | Meaning |
|---|---|
| `--script NAME` | start from another script instead of the normal entry point |
| `--font FILE` | font file to use instead of the font settings |
| `--scale N` | initial window size, 1–3 times 1280 × 720 |
| `--new-game` | skip VNRevival's menu and start a new game |
| `--saves DIR` | folder for saved games instead of the default one |
| `--frames N` | run without a window for N frames (60 per second) |
| `--screenshot FILE` | with `--frames`: save the last frame as PNG |
| `--click-every N` | with `--frames`: click every N frames |
| `--click-at X,Y` | where those clicks land, in 1280 × 720 interface pixels (default `0,0`) |

Engine functions that are not implemented yet are skipped and reported
once on the console.

## Pure Mail: what is implemented

The game boots like the original (`pmail.obj` + `start.obj`) and runs
its compiled scripts on a reimplementation of the engine's script
machine: variables, expressions, calls into the shared functions of
`pmail.obj`, branches and script changes all work (an automated walk
covers the whole game without a machine error).

Implemented on the engine side: messages with speaker colours and
voices in the original's message window (its frame, `MesWin_*` fill,
the hide and auto buttons and the mark of a message waiting for a click,
`CURSOR01` and `CURSOR02`; VNRevival's growing window when the
player's text does not fit it, or with high contrast), the original's
history (the `RIRE` bar and its map, the drag grip `guri`, and the
program's own mouse pointers while it is dragged, read from the
`IDI_APPCURSOR_*` resources of `PMAIL.EXE`; the game shows it through
`Session::open_history` and its pointer through `Session::pointer`), the chapter
title in the window title, choices in the original's frames (`SEL`
and `SELH`, with the options picked in any playthrough recorded, as in
`SAVESW99.SAV`, and drawn in their own colour), backgrounds, character sprites (placed left, centre or
right, tinted for the time of day, moving their mouth while they speak),
colour fills, transitions with the original timings (cross-fade, the
patterned rule wipes most scene changes use, the logo's light-ray wipe
and the "morning light" wipe), waits, music, sound effects and voices
with their fade-outs, sound effects that loop until stopped (kept by a
save, as the original does), music and sound effects at half volume
while a voice plays and for about 8 s after (`BgmWithVoiceVol50p` in
`OF_ADV2.INI`, on by default), the calendar's voices, the in-game PC (the chat
client, the mailer, letters, text labels, the taskbar clock, pop-up
animations), the opening movie (Indeo 5, decoded by VNTools-rs) and
each ending's staff roll with the heroine's memories.

"New game" in VNRevival's menu runs the game's start-up unseen and
answers its title. The original title screen is laid out as in the
original: its variant, its hover pictures, "Load" only with a save and
"Extra" once unlocked, appearing through the original's wipe and pause.
VNRevival adds a way to change its style (the variant). Its load button opens VNRevival's load screen and
its extras open VNRevival's, which replace the original's extras menu
(`sys d0`–`d2` and `d4`, the only engine functions not implemented).

VNRevival keeps the same records across playthroughs as the original
(`system.sav`, imported from the original's `SAVE/SAVEFL99.SAV` the
first time): the scripts' engine variables (`0x5000`–`0x5FFF`) and what
the extras show. Progress made with the original counts; music heard
is VNRevival's own record (`music.json`). Saves are VNRevival's own
JSON format: saves made with the original game are not read.

Every engine function the scripts call is implemented, and each one
has been checked against its handler in `PMAIL.EXE` (the addresses are
in the table at the top of `crates/vnr-adv2/src/game.rs`); none rests
on guesses from the scripts alone. The only ones left out are the
original's extras menu (`sys d0`–`d2` and `d4`), which VNRevival's
replaces. Pure Mail is as close to the original as VNRevival makes it;
the known differences are deliberate or invisible:

- VNRevival's own load, save, extras and options screens, and its own
  save format.
- `OF_ADV2.INI` is read with its defaults in mind: `MessageWait`
  (which scales `sys 22`) and the per-character voice switches
  (`Char*_Voice`) are not applied, and with the default file they
  change nothing.
- The fill colour of `sys 45` is not kept under later backgrounds,
  which cover the whole screen anyway.
- Line breaking follows VNRevival's rules, not the original's.

The behaviour comes from reading the program, not from traces of the
original running; a difference found by playing both side by side is
a bug.

The PC follows the
engine's handlers: the chat in ＭＳ ゴシック at 10 pixels drawn twice as
large with scanlines, labels, mails and letters in black ＭＳ Ｐゴシック
with wrapped rows spread to the width, letters on a white page with
the paragraphs around fading out, and the taskbar clock from its digit
pictures. Line breaking follows VNRevival's own rules, not the
original's.

## Release packages

Pushing a tag `vX.Y.Z` that matches the version in `Cargo.toml` runs
[`release.yml`](../.github/workflows/release.yml): it builds and packs
VNRevival on each system with [`packaging/package.sh`](../packaging/package.sh)
and creates a **draft** release with the packages, to be checked and
published by hand. Running the workflow by hand (*Actions → Release →
Run workflow*) builds the packages as artifacts only.

| Package | Contents |
|---|---|
| `VNRevival-<v>-windows-x64.zip` | `VNRevival.exe` (C runtime linked in, icon and version embedded), `fonts/`, `soundfonts/` |
| `VNRevival-<v>-macos.dmg` | `VNRevival.app`, one binary for Intel and Apple Silicon, macOS 11+, ad-hoc signed |
| `VNRevival-<v>-linux-x64.AppImage` | the program, its font, icon and desktop entry, built on Ubuntu 22.04 |
| `VNRevival-<v>-linux-x64.tar.gz` | the same as a plain folder |

Each also holds the license, the manual, Noto Sans JP with its
license (`OFL.txt`), downloaded from a pinned commit of
[google/fonts](https://github.com/google/fonts), and the GeneralUser GS
SoundFont with its license, downloaded from a pinned commit of
[mrbumpy409/GeneralUser-GS](https://github.com/mrbumpy409/GeneralUser-GS).
Both are checked against a SHA-256.

The icon and the banner are drawn by
[`assets/icon/make_icon.py`](../assets/icon/make_icon.py) (Pillow, with
Noto Serif JP and Noto Sans JP installed): run it after changing it and
commit the images it writes.

To pack by hand, build in release mode and run
`packaging/package.sh windows|linux|macos <binary>` (Git Bash on
Windows); the package goes to `dist/`.

## Large PonPon: what is implemented

Large PonPon runs on Overflow's earlier engine, `MAIN.EXE`, whose formats
are read by VNTools-rs's `overflow-lpp` (its `FORMATS.md` documents them,
with the engine's addresses). `vnr-lpp` boots it like the original
(`DEFINE.OBJ`'s subroutines, then `TITLE`), at 800 × 600, and runs its
compiled scripts on a reimplementation of the script machine.

Implemented: messages with pauses, speaker names and the hero's names,
each speaker's text colour (`[FontData]` `FontColorNN`, which
`DEFINE.OBJ` picks for every character), each character's typing
speed and size (`{spacing p}`, scaled from the player's text size, for
the larger sound words), voices with per-character switches and moving mouths (a click
on to the next page cuts the voice, as in the original), choices,
backgrounds, CGs and two character slots with their animation patches,
every transition code with the original timings (fades, mask wipes,
the dithered wipes and fades to and from black or white), screen
shakes, `.PCHR` animations, MIDI music (`SMFD`, played through the
bundled SoundFont) and sound effects, waits, and the original's
screens: the title, the map (with the stamina gauge, which blinks from
the last map's value to the new one before the map takes input), the
heart menu (and the picture of it each phone call shows) and the staff
roll. The original's option settings (`ConfigNN`: PonPon
mode, per-heroine pictures, voices) are VNRevival's game options.

The text looks as in the original while it fits and high contrast is
off: the message window is the bottom of the scene darkened, with its
soft top edge (`Config17`, `Config18`), the speaker's name and the text
where the original puts them and the winged mark of `MESICON.ICON`
waiting for a click; the choices are rows of the scene darkened and
tinted blue (new) or green (taken before); the message log (the wheel
up, or the history item of the pause menu) shows the pages over the
darkened scene with the `MESICON2.ICON` arrows, and confirm replays a
page's voice. A page or choice too large for the original's layout, or
high contrast, gets VNRevival's box and history instead. The window
title stays VNRevival's: the original's never changes.

Every engine command the scripts use is implemented, and each one has
been checked against its handler in `MAIN.EXE` (the addresses are in
`overflow-lpp`'s `FORMATS.md`); none rests on guesses from the scripts
alone, and playing every route of the tests reports no unknown command.
Large PonPon is as close to the original as VNRevival makes it; the
known differences are deliberate:

- VNRevival's own load, save, extras and options screens (the original
  title's buttons and `name_dialog` open them), and its own save
  format.
- The music plays through a General MIDI SoundFont, not the sound
  card's synthesizer the original relied on.
- Line breaking follows VNRevival's rules: wrapped lines are not spread
  to the window's width, and the text edge is the player's setting
  (the original's `Config19` is a shadow, which is one of them).
- Speaker plates are shown without their 【】, and a page too tall for
  the original window (larger text sizes) gets VNRevival's box.

The behaviour comes from reading the program, not from traces of the
original running; a difference found by playing both side by side is
a bug.

"New game" answers the title at once; the original title can be chosen
too, and its load and extras buttons open VNRevival's. The gallery,
music room and scene list are read from the original's extras scripts
(`CGMODE`, `BGMMODE`, `HMODE`). The global flags (`f1024` and up) and
the count of playthroughs finished (`b21`, which キリシマ's events need)
are kept across playthroughs in `global.json`, imported the first time
from the original's `SAVEDATA` folder. Saves are VNRevival's own format.

`follows_the_guide` plays the five-heroine chart of a published
walkthrough from the title to its ending: every heroine's epilogue and
the staff roll. `routes_of_the_walkthrough` plays the routes of another
walkthrough, kept in `crates/vnr-lpp/tests/data/routes.txt` with the
ending each one reaches: るり香, 美咲, ゆかり, キリシマ and かおり with
and without a child, 桃里, メルチナ, the five heroines, the head nurse
and さつき, and a route of its own to the bad ending. On the map it goes
where the guide says once the time has come and rests at home until
then; it takes the guide's answers as they come, not before their day.
The random numbers start from a fixed seed, and for the head nurse it
goes wherever she was drawn for that half hour. さつき's story takes four
playthroughs in a row: each of her routes starts with the global flags
the one before it left, and checks the ones it must leave. Some voices the scripts ask for
are not in `SOUND.DAT` (gaps in the numbering, as in the original's
files); they are skipped with a warning.

## Working on VNTools-rs at the same time

The format crates are a git dependency. To use a local checkout instead,
create `.cargo/config.toml` (ignored by git) with:

```toml
[patch."https://github.com/Yamato6/VNTools-rs"]
overflow-adv2 = { path = "../VNTools-rs/overflow-adv2" }
overflow-lpp = { path = "../VNTools-rs/overflow-lpp" }
indeo = { path = "../VNTools-rs/indeo" }
```

Comment the patch out again before committing, so that `Cargo.lock`
points at a VNTools-rs commit on GitHub: CI cannot see the local path.
