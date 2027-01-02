# Developing VNRevival

How VNRevival is put together, how to build and test it, and how
releases are made. For playing, see the [user manual](MANUAL.md).

* [How it fits together](#how-it-fits-together)
* [Building and testing](#building-and-testing)
* [Command line](#command-line)
* [Pure Mail: what is implemented](#pure-mail-what-is-implemented)
* [Large PonPon: what is implemented](#large-ponpon-what-is-implemented)
* [果てしなく青い: what is implemented](#果てしなく青い-what-is-implemented)
* [Snow Radish Vacation: what is implemented](#snow-radish-vacation-what-is-implemented)
* [妹でいこう！: what is implemented](#妹でいこう-what-is-implemented)
* [ぷれじゃ〜ボックス: what is implemented](#ぷれじゃボックス-what-is-implemented)
* [Release packages](#release-packages)
* [Working on VNTools-rs at the same time](#working-on-vntools-rs-at-the-same-time)

## How it fits together

```
VNTools-rs (format crates)      VNRevival
┌──────────────────────┐        ┌───────────────────────────────────────┐
│ overflow-adv2        │──────▶ │ vnr-adv2   backend: engine → Session   │
│   packs, LZSS, ...   │        │ vnr-pbox   backend over vnr-adv2       │
│ overflow-lpp         │──────▶ │ vnr-lpp    backend: engine → Session   │
│ topcat-tcd3          │──────▶ │ vnr-tcd3   backend: engine → Session   │
│ overflow-adv3        │──────▶ │ vnr-adv3   backend: engine → Session   │
│ overflow-mainsystem  │──────▶ │ vnr-mainsystem  backend → Session      │
│                      │        │ vnr-summer-radish  over vnr-mainsystem │
│ indeo, mpeg1 (video) │        │ vnr-core   runtime, interface, Backend │
│ vntools-po           │        │ vnrevival  the executable              │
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
  screenshots. Game logic runs at 60 frames a second; when the window
  falls behind, it runs the frames it missed (up to four) but only the
  last one draws the interface, and the picture goes to the graphics
  card only when it changed. Everything is drawn on the CPU at the
  window's size, so keep an eye on the cost of a frame at 1440p: the
  ignored test `interface_timing` times the main menu, the game and the
  pause menu at 720p, 1080p and 1440p
  (`cargo test --release -p vnr-core interface_timing -- --ignored --nocapture`),
  and `gallery` saves every screen of the interface as PNG files
  (`VNR_GALLERY=dir cargo test -p vnr-core gallery -- --ignored`).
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
Large PonPon, `TCD3_GAME_DIR` for 果てしなく青い, `ADV3_GAME_DIR` for Snow
Radish Vacation, `PBOX_GAME_DIR` for ぷれじゃ〜ボックス,
`SUMMER_RADISH_GAME_DIR` for サマー・ラディッシュ・バケーション！！,
`SUMMER_RADISH2_GAME_DIR` for サマーラディッシュ２,
`MAGICAL_UNITY_GAME_DIR` for マジカル★ユニティー,
`LOST_M_GAME_DIR` for ＬＯＳＴ－Ｍ,
`MAINSYSTEM_GAME_DIR` for 妹でいこう！ (whose own tests
save screenshots of the prologue, the title and the staff roll to
`MAINSYSTEM_SHOTS`). With `VNR_SHOT_DIR` set,
some of them also save screenshots there (`interface_tour`,
`lpp_interface_tour`, `tcd3_interface_tour` and
`mainsystem_interface_tour` go through the
interface with each game; `walks_a_route` plays a Large PonPon route
through its choices, map and heart menu, `follows_the_guide` plays it
to its five-heroine ending, and `routes_of_the_walkthrough` plays every
route of a second walkthrough to its ending; 果てしなく青い has a
`routes_of_the_walkthrough` of its own, and so has Snow Radish
Vacation, whose tests save the uniform select, the title, a choice, the
map, every scene of the replay list, the opening, the staff roll and its
history; サマー・ラディッシュ・バケーション！！ has one as well, and
`summer_radish_interface_tour`, while its own tests save the prologue to
`SUMMER_RADISH_SHOTS`; サマーラディッシュ２ has
`routes_of_the_walkthrough2` and `summer_radish2_interface_tour`;
マジカル★ユニティー has `every_ending_is_reached` and
`magical_unity_interface_tour`; ＬＯＳＴ－Ｍ has
`routes_of_the_scripts_lost_m` and `lost_m_interface_tour`).
`TCD3_ROUTE` and `ADV3_ROUTE` name the one route to play.
`each_game_is_claimed_by_one_backend`
checks that every installed game is recognised by its own backend only.

```sh
ADV2_GAME_DIR="/path/to/PMAILDVD" LPP_GAME_DIR="/path/to/LPONPON" \
TCD3_GAME_DIR="/path/to/AO_VO" ADV3_GAME_DIR="/path/to/SNOWRADISH" \
MAINSYSTEM_GAME_DIR="/path/to/PlentyOfPretty" PBOX_GAME_DIR="/path/to/PBOX" \
SUMMER_RADISH_GAME_DIR="/path/to/SummerRadish1.1" \
SUMMER_RADISH2_GAME_DIR="/path/to/SummerRadish2" \
MAGICAL_UNITY_GAME_DIR="/path/to/MagicalUNITy" \
LOST_M_GAME_DIR="/path/to/LOST-M" \
cargo test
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
VNRevival adds a way to change its style (the variant). Its load button opens VNRevival's load screen.
Its extras button runs `extra.obj` as the original does (D35): the
extras menu (`sys d4`, `0x41e9f0`: `OMAMENU00`, a cross-fade, then 500
ms before it takes input), the CG mode (`sys d1`, `0x405390`) and the
recollection mode (`sys d2`, `0x42a4c0`), in
`crates/vnr-adv2/src/omake.rs`. The last two are one screen over
different tables: eight tabs in two rows, twelve thumbnails a page,
track 21, closing through wipe `0x215` to black. The CG mode lists the
pictures of the gallery table (`0x436360`) with the number of their
variants seen below each, starts on the first tab each time, and shows
the variants seen of a picture picked, each faded in until any input
(`hiro17` is `hiro17d` then `hiro17u`). It leaves out `hiro29` and
`hiro30` below patch level 2 (the digit of `SCRIPT.DAT`'s first byte,
0 on the DVD). They find the button under the pointer
in their `.MAP` (read top-down, as `0x419f80` does) and take the
original's keys; a right click is Escape there. A scene picked goes
back to `extra.obj` with variable 12489 set, which opens the
recollection mode on the same tab and page; *Scene list* in the pause
menu does the same early, and no save is made meanwhile. Rinn's tab
needs system flag `0x10e`.

The music mode (`sys d0`, `0x41d810`) lists 23 tracks with no unlocking
(24, on `musmode00d`, with system flag `0x102`), each row a button of
its own over `MUSMODE00.MAP`, whose values 25–30 are the exit and the
player: next, play/pause, stop, previous, repeat (Down, Enter, Space,
Up, Tab; repeat starts on and stops the music, as next and previous
do). One click picks a row, a second plays it. It stops the music when
it opens, flips flag `0x103` (dial `musmode28a` or `28b`) and waits
500 ms; a pressed button shows for 100 ms before the screen is drawn
again. Its loop turns every 2 ms: every 220 turns it blinks the play
lamp while paused, or turns it off once a track has ended. Each turn
the scope (`0x41de80`, 184 × 72 at 433, 179, drawn on the window)
halves its pixels and lights, per column, the row
`36 ± 2·(Δ/1820)` of the step between two samples of the music one
turn apart. Its tracks are not marked heard. Closing it stops the
music and wipes `0x215` to black.

The gallery's variant flags (`0x200 + 20·i + k`) count from 0, as
`0x406540` sets them. Up to 1.3.0 VNRevival counted them from 1; its own
`system.sav` files without flag `0xFFF` are moved down once when opened.

VNRevival keeps the same records across playthroughs as the original
(`system.sav`, imported from the original's `SAVE/SAVEFL99.SAV` the
first time): the scripts' engine variables (`0x5000`–`0x5FFF`) and what
the extras show. Progress made with the original counts; music heard
is VNRevival's own record (`music.json`). Saves are VNRevival's own
JSON format: saves made with the original game are not read.

Every engine function the scripts call is implemented, and each one
has been checked against its handler in `PMAIL.EXE` (the addresses are
in the table at the top of `crates/vnr-adv2/src/game.rs`); none rests
on guesses from the scripts alone. Pure Mail
is as close to the original as VNRevival makes it;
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
on to the next page cuts the voice, as in the original, unless the player keeps it), choices,
backgrounds, CGs and two character slots with their animation patches,
every transition code with the original timings (fades, mask wipes,
the dithered wipes and fades to and from black or white), screen
shakes, `.PCHR` animations, MIDI music (`SMFD`, played through the
bundled SoundFont) and sound effects, waits, and the original's
screens: the title, the map (with the stamina gauge, which blinks from
the last map's value to the new one before the map takes input), the
heart menu (and the picture of it each phone call shows) and the staff
roll. The original's option settings (`ConfigNN`: PonPon
mode, per-heroine pictures, voices) are VNRevival's game options; as in
the original's settings dialog, さつき's and キリシマ's switches are listed
only once the global flags `f4007` and `f4008` are set. A save is
labelled with the chapter the original's save dialog shows for `b20`
(プロローグ, 初日 … 七日目, エピローグ).

The text looks as in the original while it fits and high contrast is
off: the message window is the bottom of the scene darkened, with its
soft top edge (`Config17`, `Config18`), the speaker's name and the text
where the original puts them, the text's black shadow two pixels right
and one down (`Config19`, drawn by `Text_DrawGlyph` `0x4172d0` for the
window, the log and the choices alike) when the edge setting is the
shadow, and the winged mark of `MESICON.ICON`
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

- VNRevival's own load, save and options screens (the original
  title's load button and `name_dialog` open them), and its own save
  format.
- The music plays through a General MIDI SoundFont, not the sound
  card's synthesizer the original relied on.
- Lines break where VNRevival's font reaches 656 px, with its own
  kinsoku rules; a line broken there is spread to that width as the
  original spreads it.
- Speaker plates are shown without their 【】, and a page too tall for
  the original window (larger text sizes) gets VNRevival's box.

The behaviour comes from reading the program, not from traces of the
original running; a difference found by playing both side by side is
a bug.

"New game" answers the title at once; the original title can be chosen
too, and its load button opens VNRevival's load screen. Its おまけ leads,
as in the original, to `title_menu 1` and the original's extras scripts:
`CGMODE` with the engine's CG gallery (`cg_mode`, `0x4023a0`, in
`gallery.rs`: the 5 × 4 pages with the unlock table at `0x421090`, the
arrow keys and the wheel of `0x4010f0`, the slideshow of four seconds a
CG that a click ends), `BGMMODE` and `HMODE` on the original's choices.
A scene `HMODE` called can be left from the pause menu (*Scene list*):
the script goes on after its `call_script`, with the music stopped and
the screen black, as the scene's own end leaves them. VNRevival's
gallery, music room and scene list are read from the same scripts. The global flags (`f1024` and up) and
the count of playthroughs finished (`b21`, which キリシマ's events need)
are kept across playthroughs in `global.json`, imported the first time
from the original's `SAVEDATA` folder. Saves are VNRevival's own format.

`the_titles_extras_are_the_originals` opens the original's おまけ: the
gallery's pages, a CG and back, the slideshow and its end, and a scene
of the H mode left for its list.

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

## 果てしなく青い: what is implemented

果てしなく青い、この空の下で…。[完全版] runs on TOPCAT's engine with `TCD3`
packs, `AO_VO.exe`, whose formats are read by VNTools-rs's `topcat-tcd3`
(its `FORMATS.md` documents them, with the program's addresses).
`vnr-tcd3` finds the packs through the start-up list named after the
executable (`AO_VO.TSD`), boots the game like the original (`INIT`, its
variables, windows and names, then `TITLE`) at 800 × 600, and runs its
compiled scripts on a reimplementation of the script machine (`Vm_Run`).

Implemented: messages as `Msg_Build` puts them together (names copied
into the text where the window has no name plate, the speaker's colours,
pages kept in the side window and cleared after `@LF`), ruby and
emphasis dots, size changes, typing one character at a time, the
animated wait marks, voices (`@TALK`), the three message windows of
`INIT` (the side window, also written vertically in columns from right
to left as the original's setting does, and the bottom one for events),
with the original's line-breaking rule; choices in the window; the
cockpit of ten buttons under it; backgrounds and the 32 picture slots
with their depth, fades and covers (`GLB`, `GLX`, `GLG`, `CL`, `CF`),
the screen effects the scripts use (white and black flashes, quakes,
negative); music, effects and voices on the engine's 24 sound slots,
with loops and fades (Ogg Vorbis, with its loop points); and the
original's screens: the title with its three bookmarks and the season
select, the settings screen (`CONF`), the history (`REC`), the save and
load notebooks, the extra story's menu, the opening movie (MPEG-1,
decoded by VNTools-rs's `mpeg1`) and the extras the title's 閲覧, 回想
and 鑑賞 open (`omake.rs`, `0x405ce0`): the CG gallery by part of the
year, with the wide `GRP42` scrolling to its end and back; the memories
by heroine, the title coming back to the same page when one ends; and
the music room with its play, pause, stop, previous and next, going on
to the next track when one ends. VNRevival's gallery, scene replay and
music room list the same things, read from what `OMAKE` sets up
(`SET_GM`, `SET_MM`, `SET_SM`).

What outlives a play-through, as in the original's `SAVE/SYSTEM.DAT`
(imported from it the first time), is kept in `system.json`: the three
bookmarks with what each season decided, the `Z` flags and `SYS`
variables, the settings block, the CGs seen, the lines read and the
scenes finished (the original keeps them as numbers made from the
label, which the import turns back into label names). Saves are
VNRevival's own format.

Every command the scripts use is implemented, and each one has been
checked against its handler in `AO_VO.exe` (the addresses are in
`topcat-tcd3`'s `FORMATS.md` and in the crate's comments); playing every
route of the tests prints no warning. The known differences are
deliberate:

- VNRevival's own save format; the original's saves (`SAVEnnn.DAT`) are
  not read. Its save and load notebooks show VNRevival's slots (the
  first page of the first bookmark is the interface's ten slots, the
  quick row its quick save).
- The settings VNRevival also has (screen mode, volumes, text speed,
  auto mode, window opacity, skipping unread text, waiting for the
  voice, a click stopping the voice (setting 18)) are VNRevival's, shown and changed on both screens; F2, F3, F4
  and the pause menu open VNRevival's screens, the cockpit and the title
  the original's. The extras are there twice too: the title's buttons
  open the original's, the interface's menu VNRevival's.
- A memory picked in the original's extras can be left from the pause
  menu (*Scene list*), back to its page; the original has no way out
  but its end.
- *Unlock this game's extras* opens the original's gallery, memories
  and music room too, as it does VNRevival's.
- The opening movie plays the first time the original title is shown,
  not before VNRevival's menu; the scene list plays it too.
- A page too large for the original window (larger text sizes, or a
  translation), or high contrast, gets VNRevival's box and history. The
  original stops with an error on a page that overflows; its scripts
  never do.
- Translated text with spaces wraps between words; Japanese keeps the
  original's rule.
- The text is drawn in the font and with the edge chosen in VNRevival's
  settings, and vertical writing uses that font's own vertical forms.

The behaviour comes from reading the program, not from traces of the
original running; a difference found by playing both side by side is
a bug.

`routes_of_the_walkthrough` plays the routes kept in
`crates/vnr-tcd3/tests/data/routes.txt`, from a published walkthrough:
the five heroines' true endings in one bookmark, then its extra story
and the after-stories of the expert clear, and each heroine's bad ending
in another bookmark, checking the endings and the bookmark's colour.
The choices are written as the game spells them; the file notes where
the scripts need a step the guide leaves out.

## Snow Radish Vacation: what is implemented

Snow Radish Vacation runs on Overflow's third engine, `OF_ADV3.EXE`. Its
packs share their format with OverflowADV2's, but the scripts, the
machine and the screens are its own; VNTools-rs's `overflow-adv3` reads
them, and its `FORMATS.md` documents the engine with the program's
addresses. `vnr-adv3` boots `main.obj` (or `start.obj` for the original
title) at 800 × 600 and runs the compiled scripts on a reimplementation
of the script machine: variables by class, `sys` commands and the
scripts' own `usr` functions, jumps between scripts. `vnr-adv2`'s detection
leaves folders with `OF_ADV3.EXE` or `OF_ADV3.INI` to this backend.

Implemented: messages as the original lays them out (the `OF_ADV3.INI`
styles of each speaker, its markup for size and wait, the kinsoku
line breaker, 21 characters a line, four lines a page), the window with
its button bar and wait marks, voices, mouths moving with the voice
(`.anm` tracks);
backgrounds, event pictures and the figures on the stage with their
tints; the original's choice bars (seen options in green); every
transition of `sys 40`, with the effects of the CPU module the original
loads (`SSE2.DLL`, as `GrpMix` asks: the ordered 4 × 4 dissolve of
`XFade`, the mosaic and slide of `Effect`, the subtract-mask wipe of the
welcome screen, figures walking in from the right); music, effects and
voices with the original's fade speed (the effects and voices are
22 050 Hz, as the original opens its sound device, and are resampled to
the mixer's 44.1 kHz); and the original's screens: the
title (`sys d5`), the uniform select (`sys dc`), the map with the day,
the clock and the heroines (`sys db`), the falling snow of the opening
(`sys dd`) and of the staff roll (`sys df`), and the history
(`FUN_004062a3`).

The getter's indices that the original answers from engine state, not
from the flag block, are answered the same way: `0x1e`–`0x23` and
`CharNN_Cg` from `OF_ADV3.INI` (with the EXE's defaults), so the scripts
take the `stkgr5*` sprites and 萌葱's and 浅葱's `H` events as the
original does with the shipped INI. Full screen (index 2) and a Large
PonPon install without its `MAIN.EXE` (index 7) read 0.

What outlives a play-through is kept as the original keeps it and
imported from its files the first time: the global flags
(`SAVEFL.SAV`), the messages read (`SAVERD.SAV`) and the options picked
(`SAVESW.SAV`). Saves are VNRevival's own format.

Scene replay comes from the original's own scene recall: at the start
of some sections the scripts save the game into a scene slot (`sys 13`,
then `sys e4` with the slot and the scene's name). VNRevival keeps,
generated into `crates/vnr-adv3/src/scenes/data.rs`, the state those
saves hold (the script and its position, the variables, the stage and
the music), and starts a replay from it; it ends when the section
returns. A scene opens once its first message has been read. The
opening and the staff roll are in the list too.

Every command the scripts use is implemented, and each one has been
checked against its handler in `OF_ADV3.EXE` and the CPU modules. The
known differences are deliberate:

- VNRevival's own save format; the original's saves (`SAVEALnn.SAV`)
  are not read.
- The original title only shows with *At start* set to it; otherwise its
  `sys d5` goes back to VNRevival's menu.
- The original's gallery and music room cannot be reached (its title
  never offers them, and its gallery table names files the game does
  not have), so the extras are VNRevival's: the event pictures
  (`EVnnNNx`) seen, grouped by number, and the ten tracks heard.
- The text is typed at VNRevival's text speed and drawn in the font
  chosen there. VNRevival's other text settings scale the original's
  look rather than replace it (`window::Look`): at their defaults the
  text is the original's 28 pixels with 4 between lines, the frame as
  opaque as its picture and the styles' own shadows; the text size and
  line spacing scale the glyphs (markup sizes included) and the room
  between lines from there, the window keeps paging as the original
  does, the edge setting picks no shadow, the styles' shadows or an
  outline, the opacity fades the frame out below the default and makes
  it solid above, and high contrast turns it black. Choices and the
  history follow. With high contrast on, the history is VNRevival's.
- The history's middle-button drag moves one entry or four every 100 ms;
  the original moves on each time it has drawn the screen again, so as
  fast as the machine draws.
- Translated text is drawn as written: the original's parser treats
  every single-byte character as markup, so a translation keeps only
  line breaks, wraps between words and leaves out the space at a wrap.

The behaviour comes from reading the program, not from traces of the
original running; a difference found by playing both side by side is
a bug.

`routes_of_the_walkthrough` plays the routes kept in
`crates/vnr-adv3/tests/data/routes.txt`, from a published walkthrough:
神楽's happy ending through the staff roll, and the two endings that
branch from it (巴's and 止ボコボコ). Each line is a visit to the map; the
test checks the map's clock and that the heroine the guide meets there
is shown at that place, and the file notes the choices the guide leaves
out. `every_memory_replays_to_its_end` plays every scene of the replay
list, down each branch of its choices, to the return that ends its
section.

## 妹でいこう！: what is implemented

妹でいこう！ runs on Overflow's modular engine: `MainSystem.exe` loads
modules from `module/`, the script commands live in `scrth.dll` (class
`CScrTh`) and the script machine in `runscrmod.dll`. VNTools-rs's
`overflow-mainsystem` reads the `.CMP` packs, the compiled scripts and
the pictures, and its `FORMATS.md` documents the engine with the
modules' addresses. `vnr-mainsystem` runs the scripts on a
reimplementation of that machine (typed stack entries, 0x800 `system`
slots, user variables by name, read marks per message) at 800 × 600.

Implemented: every command the scripts use (`Setmes` and `Putmes` with
the hero's names and voices, `Setsel`, `Ldbg`, `Ldev` with the `_h`
pictures, the sprites of `Ldchr`, `LLdchr`, `RLdchr` and the `Cch`
family, `Fade`, `Playbgm`, `Playse`, `Wait`, `EVScr`, the flags and
system bits, `Setrcflag`, `Change`, `Ending`, `BgdXY`, `Manpu` and
`Movie`); the message window of `WIN.TEXB` with its name plates
(`NAME.TEXB`, 80 speakers), the tabs above it and the turning orbs;
the choice plates; every transition of `Fade`: to and from black or
white, the cross-fade and the 29 `ALP` mask wipes of the three wipe
modules; the manga symbols of `GObj_Manpu` (`MANP` sequences with their
rests and changes); the mouths of the event pictures and sprites
(`GObj_SubAnime`), moved every 125 ms through the original's pattern
while the voice is louder than its threshold; the opening movie
(`OPEN.avi`, Indeo 5 with Microsoft ADPCM sound), with the pointer
hidden while it plays as `Movie.mod` does; the original's title
(the logo with its voice once the game is finished, the cover, the menu
of `menu.TEXB` and its extras submenu); the original's CG, sound and
recollection modes, which the submenu opens (`omake`: `FUN_10001410`,
`FUN_10004ce0` and `FUN_10003850`, each a background and the pieces of
a `.TEXB` sheet from the tables in `scrth.dll`, with their fades; a
scene replayed there comes back to the recollection mode, as
`0x10010036` does); the original's option screen, which おぷしょん
and the window's OPTION tab open (`setup`: state 0x118, `FUN_10015130`
and `FUN_10014c20`; `op_back.BGD` with the pieces of `OPTMENU.TEXB`
from `0x10043808`, the rows of `0x10043ec8`, a second's cross-fade in
and out, the game waiting under it); the original's backlog
(`backlog`, states 0xc8 and 0xc9: the scene under black at half
opacity, the entries laid out around the current one as `FUN_10012990`
does, in their characters' colours, and the bar of `BKLOG.TEXB` with
its six buttons, from the table at `0x10041b50`); the text of the
window, the choices and the backlog as an overlay at the window's
resolution (`message::Pen` keeps each line in place of writing it, and
`draw_overlay` writes them all at the real size); and the staff roll of `Ending`
(state 0x212: twelve staff cards over six of the heroine's pictures,
then her last two, to `KOIYORI`; it can only be cut short once it has
been seen through, and leads back to the logo).

What outlives a play-through is kept as the original keeps it and
imported from its `SAVE` folder the first time: the system buffer
(`SYSTEM.BIN`, merged into each game and back as the original merges
it) and the read marks of each script (`*.BIT`). The extras come from
the original's own tables in `scrth.dll`: 215 pictures of 11 heroines
for the gallery (a picture opens with its flag 0x400 + n), 22 tracks
for the music room (all open once the game is finished, as in the
original; before that VNRevival counts the ones heard), and 29
recollection scenes, opened by `Setrcflag`, with the thumbnails of
`LBSAMnn.TEXB`. A scene replays as a game of its own.

The original's `GAME.INI` gives the settings VNRevival's do not cover
(`ini`): the text colour of each character, the length of a `Fade`
without one of its own, and the switches of its option screen, which
*Settings → Game* offers (`options`) and keeps in `options.json`.

Every command has been checked against its handler in `scrth.dll`. The
known differences are deliberate or not yet settled:

- VNRevival's own save format; the original's saves (`SISGOnn.BIN`)
  are not read.
- The original title only shows with *At start* set to it. Its
  つづきから opens VNRevival's load screen: the original's own save
  screen is not drawn. Its BACKLOG tab opens the original's backlog,
  except with high contrast on, which gets VNRevival's history.
- The option screen shows and sets VNRevival's settings where both have
  one: the volumes (a step `k` sets the level `2k`, as the original sets
  `k × 20`, so its MAX is 8 of 10; a key moves 2.5 levels, as its 25),
  文字表示速度 and 自動送りの待ち時間 (おそい, ふつう and はやい set the
  levels 1, 5 and 10, and show levels 0–2, 3–7 and 8–10; the original
  stores 100, 50 and 0 ms of `MESSPEED`, and 3000, 1500 and 0 ms of
  `MESAUTOTIME`, whose left key adds 1000) and 画面サイズ (full
  screen). 画面切替速度 is `CGWIPESPD` (1000, 500, 0), kept in
  `options.json`. 詳細設定画面へ, which opened the setup program's
  dialog, opens VNRevival's settings.
- The keys of the extras' screens move as the original's do, and Enter
  picks what they are on, as a click would; the original's Enter only
  opens a CG. The recollection mode's left key looks for the previous
  heroine by system bit, as its buttons do (the original reads the game
  flags of the same numbers there, and loops for ever when none is set),
  and its right key starts from the first slot (the original's starts
  from a heroine's button, 0xf).
- The backlog's keys are read from `InputKeybord.mod` by index, which
  was not followed into that module: VNRevival gives them the up and
  down arrows, Page Up and Page Down (and left and right), Enter or
  Space, and Escape or Backspace, by what each one does. Its text is
  written in the font and size chosen in VNRevival, not in the font
  the original picks for each character.
- The text is typed at VNRevival's text speed and drawn in the font
  chosen there; at the default size and spacing the window holds the
  original's 28-pixel text, four lines a page, and the other text
  settings scale it (`message::Look`).
- The mouths follow the loudest sample of the next 10 ms of the voice;
  the original reads one sample at the play cursor.
- How a mask wipe's progress runs over its time is computed in floating
  point the decompiler loses; it is taken to run from 0 to
  `128 + (128 >> s)` so that the last pixels finish at the end.
- 春瑠's first recollection is listed twice in the original's table (the
  same scene, with two thumbnails); VNRevival lists it once. 冬乃's
  fourth has no thumbnail, as in the original: her sheet holds three.
  The interface's list starts with the opening movie (under the title's
  cover), which the original's recollections do not have.

The behaviour comes from reading the program, not from traces of the
original running; a difference found by playing both side by side is
a bug.

`every_heroine_has_her_ending` (`src/game/tests/walkthrough.rs`) plays two
published walkthroughs, picking each choice by its text, to every
heroine's staff roll, in their order on one game, since some routes
only open after others (ユマ's needs 麻由夏's, 秋帆's, 春瑠's and 冬乃's
endings: system bits 100 to 103). The file notes where it leaves the
walkthroughs: two of 郁子's choices that belong to 冬乃's route, and
好きだよ… on 7/30 in place of おやすみ, because in these scripts おやすみ
sets her count to 美織's plus one (`730mi`), and her ending then never
comes. `the_staff_roll_runs_to_the_logo`, `every_scene_replays_to_its_end`
and `every_gallery_picture_and_track_is_there` check the rest of the
extras and the ending, `the_titles_extras_are_the_originals` the
original's extras screens, `the_option_screen_is_the_originals` its
option screen, and `the_backlog_shows_the_history` the backlog.

## ぷれじゃ〜ボックス: what is implemented

ぷれじゃ〜ボックス runs on build 201 of OverflowADV2 (`pleasure.exe`,
`OF_ADV21.INI`): the same bytecode and picture formats as Pure Mail, but
packs in another layout, sound at 22 050 Hz, MIDI music beside the
recorded one, and a function table of its own (125 ids, with the quiz,
the typing game and their menus). VNTools-rs's `overflow-adv2` reads it,
and its `FORMATS.md` documents the build in its "Build 201" sections.
`vnr-pbox` uses `vnr-adv2` as a library (the script machine,
transitions, characters, movies, the history's layout) and
`vnr_adv3::text` for the text layout, which `pleasure.exe` shares with
`OF_ADV3.EXE` (D13, D17). Its engine stops with a request wherever the
original waits, and the session and the headless tests answer it (D14,
D15). `PBOX_GAME_DIR` points the tests at the game.

Implemented: every engine function the scripts call, each one checked
against its handler in `pleasure.exe` (`game.rs` lists all 125; the ones
no script calls are reported once if they ever run). The scene (the
backgrounds, characters with their mouths, the mouths of the background
pictures, pop-ups, labels, the PC clock and the oden stall's `.sanm`
animation); sound at the pack's rate, music as MIDI through the
SoundFont or recorded (`BgmType` in the INI, or *Settings → Game*);
the message windows of all ten styles with their pictures, buttons,
paging and click-wait marks; the choice windows of both looks with the
records of what was picked; the transitions the scripts and the program
use (cut, fade, Pure Mail's pattern and morning wipes, the quiz's mosaic
cross-fade, the `OVERFLOW.ALPM` blend); the movie of the start menu
(Indeo 5); the staff roll. The game's own screens are drawn from its
pictures as the program builds them (`screens/`): the greeting and the
start menu with its previews, the side story's title, the staff room,
the after-stories' switches, the quiz (title, opponents, options, the
round with its lamps, continue) and the typing game (title, menus,
lesson boards, options, VS screens, the round with its guide, gauges and
remarks, continue, the score sheets). The typing game reads keys by
their position on a JIS keyboard through the program's own table, for
romaji and kana input alike (D18). The history is the original's
(`0x405260`): `PushTraceRecord`'s records laid out again from the
script text with its markup, with the bar, keys and dragging of Pure
Mail's.

What outlives a play-through is kept as the original keeps it and
imported from its `SAVE` folder the first time: the flags
(`SAVEFL99.SAV`), and the read and choice records (`SAVERD99.SAV`,
`SAVESW99.SAV`) while `SAVETM99.SAV` says they belong to the same
scripts, as the original checks. The flags are written back where the
original writes them (at the start of `sys 54`, `96` and `d5`), not on
every change. Saving follows the original's save points: a message or
a choice of a story after `sys 13`, never on the menus or in the
games. The voice switches, the per-character switches and the
minigames' options come from `OF_ADV21.INI`; the options the quiz and
typing screens change are kept in `options.json`, as the original keeps
them in its INI. Variable 0x15 tells the scripts whether the window
fills the screen, from VNRevival's full-screen setting.

The original keeps Pure Mail's CG and music modes, but no script calls
them and their pictures are not in the packs; VNRevival's extras hold
the wallpapers of the `OMAKE` folder, event pictures from the scripts
and the music table `sys 70` plays from, recorded as VNRevival plays
them (D19). The desktop wallpaper `sys 1c` would install is only added
to the gallery.

The scene list is VNRevival's too (D21, `extras::SCENES`): the 32
scripts that show an event picture (`usr 89`), each played from its
start with the flags as they are, until its first `sys 10` (the next
script), which goes back to the extras. A scene opens once any variant
of its picture is in the gallery. While it replays nothing can be
saved, `sys 54`, `96` and `d5` write no flags, and the flags are put
back as they were when it ends.

The known differences are deliberate or not yet settled:

- VNRevival's own save format. The original's save slots
  (`SAVESY*.SAV`) are not read, and where the original saves the last
  message's point (at a click wait, or on one of the stories' screens)
  VNRevival does not offer saving.
- Alt+Enter switches the window without changing the full-screen
  setting, so variable 0x15 keeps the setting's value until the setting
  itself changes.
- The original's history opens whenever a message or a choice waits,
  also where there is no save point (the greeting, the menus'
  messages), and so does VNRevival's here; with high contrast on it is
  VNRevival's history.
- The text is typed at VNRevival's text speed and drawn in the font
  chosen there; translated text is laid out without markup, and
  translated typing words are typed letter by letter (D20).
- A click on the boot animation (`osboot`) jumps to its last frame; the
  original fades to it.
- The score list of the typing game keeps ten totals; the original
  writes an eleventh over its count, which is not modelled.
- `OF_ADV21.INI`'s `FaceAnime` is not followed (mouths always move), and
  the typing game's continue screen clears to black where `MesBackCg`
  would darken it.
- 114 voice names in the scripts are not in `VOICE.DAT`; the original
  plays nothing for them, and so does VNRevival. The Indeo 3 copy of the
  movie is not read: `sys 35` plays the Indeo 5 file.
- The game has no opening movie, so the scene list does not start with
  one as in the other games. Its only movie (`kn01`, played from the
  start menu) is a teaser for Overflow's next game, KIDNAP, which was
  never released; it is left to the start menu.
- The quiz's bubble (`QFUK`) is tinted by the message window's colour
  as it loads (`0x420af0`), so it is blue by default; the question's
  number is drawn on the question's first row, since `0x436850` takes
  the number's x with the question's y. With a font other than
  ＭＳ Ｐゴシック the number and the answers' labels are wider, so the
  question starts further right than in the original.

The behaviour comes from reading the program, not from traces of the
original running; a difference found by playing both side by side is
a bug.

`every_ending_is_reached` (`tests/endings.rs`) plays the side story by a
published walkthrough, three routes to its happy and bad endings, beats every
opponent of the typing game (losing each one's first match and going
on with a continue) and of the quiz (in eight orders, and a game over),
takes the lessons, opens every after-story mask, the staff room, the
extras guide with both screen modes and the greetings at four hours of
the day, and then checks that every message the scripts can show was
shown, except the few no path reaches. `every_scene_replays` plays each
scene of the extras to its end and checks that it shows its picture and
leaves the flags as they were. The session's tests check the
screens, windows, transitions, saves, translations and history, and
`pbox_interface_tour` (in `vnrevival`) shoots the interface.

## サマー・ラディッシュ・バケーション！！: what is implemented

サマー・ラディッシュ・バケーション！！ Ver1.1 runs on a later MainSystem than
妹でいこう！: the packs, pictures and INI files are read the same way, but
the scripts are XML, run by `SCRIPT.mod`, and the functions they call are
registered by `.sdll` modules (`Graphic`, `Message`, `Engine`,
`EasyTitle`, `EasyOmakeMode`, `NameEntry` and the game's own
`SummerRadish.sdll`). VNTools-rs's `overflow-mainsystem` reads the XML
scripts, the UTF-16 profiles and the saves, and its `FORMATS.md`
documents every function with the modules' addresses.
`vnr-summer-radish` uses `vnr-mainsystem` as a library for the packs, the
message pen, the mask wipes and the mouths (D24), and runs the scripts on
a machine of its own (`vm.rs`: values, `GLOBAL`, `GSCRIPT` and `LOCAL`
variables, calls and jumps between files) at 800 × 600.

Implemented: all 28 functions the scripts call. The scene of
`Graphic.sdll`: backgrounds, event pictures with the hair and uniform
suffixes, characters in their places and the added pictures by slot,
`WIPE` with its colour and mask wipes, the mouths of `LOADADDCHAR` moved
by the voice. The message window, name plates, choices, the window's
buttons (quick save among them) and its marks, as `MESSAGE.INI` lays
them out for `Message.sdll`. Music with its intro before the loop, sound
effects and voices, with each character's voice switch. The title of
`EASYTITLE.INI` with its two pages, the warning, the logo of the last
ending and the opening movie (`summer_op.mpg`, MPEG-1). The hero's names
(`NAMEENTRY`, `SETDEFAULTNAME`, written into the text by
`ExpandPlayerNames`). The uniform select, the three maps with the faces
of who is where, the shop pictures of `BYTEVIEW` and `TOPLADY`, from
the tables of `SummerRadish.sdll`. The CG, sound and replay modes of
`EasyOmakeMode` from `CGMODE.INI`, `SOUNDMODE.INI` and `REPLAYMODE.INI`,
the last running each scene nested as the original does, with its locals
and history put back afterwards. The staff roll, which is the plain
pictures and waits of `ENDING`.

The game is recorded as `SCRIPT.mod` records it: a list of steps with
checkpoints. A save is that list in the bytes of a
`LOCALnnnn.DAT`, and loading runs the scripts again from the last
checkpoint without showing anything (D25), which also brings back the
history. The same steps give *Previous choice* and going on from a line
of the history (D33). `GLOBAL.DAT` (the globals, the messages read and the
choices taken) keeps the original's format and is copied from its `SAVE`
folder the first time (D31); the original's own `LOCALnnnn.DAT` saves are
listed on the load screen and can be loaded, never written. The voice and
hair switches of each character start from `CONFIG.INI` and the
original's `SAVE\SMRADISH.INI` and are kept in `options.json`; with the
original fonts, each character speaks in their own (D34). Translations
are PO files keyed by the number of each `STR` constant, exported by
`vntools mainsystem text`.

Every function has been checked against its handler in the modules. The
known differences are deliberate:

- VNRevival's pause menu in place of the original's right-click menu
  (`PopupMenu.sdll`), and VNRevival's save, load and settings screens in
  place of the original's Windows dialogs (D30). The CG mode's pictures
  and a uniform being looked at still leave with the right button.
- A text longer than the window waits for a click and goes on on the next
  page, where the original scrolls it up (D26); at the default look only
  one message is that long.
- The window is opaque and the text has no shadow by default, as the
  original; the window opacity setting can only make it lighter (D27).
- The opening movie fills the screen in a window too, and the names are
  asked for on the interface's options screen in place of the Windows
  dialog; they can also be changed during a game (D28, D32).
- Going on from a line of the history does not ask first, since it is a
  button of its own on the line (D33).
- The interface's scene list shows a picture of each scene (one it shows,
  from a table in `extras.rs`): the original's replay mode has only
  buttons with their names. The list starts with the opening movie
  (under the title's picture), which the original's replay mode does
  not have, as for the other games.
- 93 voices that six scripts ask for are not in the game; nothing plays
  in their place.

The behaviour comes from reading the program, not from traces of the
original running; a difference found by playing both side by side is
a bug.

`routes_of_the_walkthrough` (`src/game/tests.rs`) plays the routes of
`tests/data/routes.txt`, a published walkthrough of 12 routes plus one
for 理奈 and 理央's ending, which the walkthrough lacks, each on a new
game in a thread of its own. Together they reach endings 0 to 7, open
all 19 scenes and every picture of the CG mode, and check who the map
shows at each visit. `every_scene_plays_to_its_end`,
`the_gallery_and_the_music_are_complete`, `the_staff_roll_plays`,
`saves_and_loads`, `the_player_goes_back`, `original_saves_open` and
`plays_a_translation` check the rest; `vm/tests.rs` plays 60 whole games
and replays a save from any step.
`summer_radish_interface_tour` (in `vnrevival`) shoots the interface.

## サマーラディッシュ２: what is implemented

サマーラディッシュ２ runs on the same modules as Ver1.1 but for its own
`SummerRadish2.sdll`, and reads its property file from `SRadish2.conf`.
It is a second backend of `vnr-summer-radish` (`SummerRadish2`, D37):
an `Edition` value chooses the module's functions and the tables that
differ (uniforms, maps, places, name plates, scenes, track titles, the
opening movie), and everything else is Ver1.1's code. A folder with
`module/SummerRadish2.sdll` belongs to this backend only. The game's
update packs (`GRAPHIC000`, `INI000`, `SCRIPT000`, `VOICE000`) are read
before the main packs of the same name, as the engine does, so 53 of
its 65 scripts come from `SCRIPT000.cmp`.

Implemented: the five functions of `SummerRadish2.sdll`. `UNISELECT` is
the uniform select with its own layout and spoken prompts; `MAPSELECT`
shows four maps a day of eleven places, with the date, the time, the
faces of who is where and the lit place's name, keeping the original's
key rows (the arrow keys read the row after the lit place); `TOPLADY`
picks the heroine with the most affection; `KANJYOINFO` and
`KANJYOINFOEND` are known but do nothing, since no script calls them:
`kanjyou.XML` draws the affection chart itself with `LOADCHAR`. The
other script constructs new to this game: pictures placed at `x`, `y`,
the panorama scroll of `SCROLLCG`, more than one mouth moving for a
message (`ADDVOICEANIMECHAR`), `WAITTIME` given a string, and
statements outside a block, run in file order. Mask wipes come from
`ALPMASK` with the sharpness of the wipe's high byte; a wipe without a
mask is cut. The window, name plates, marks and choice plates are drawn
with the original's 7-bit alpha, and choice plates are laid out as
`Select_Run` does, the right piece squeezed to the left's width. The
title is the one page of `EASYTITLE.INI`, with the extras once an ending
is reached; the opening movie is `opening.mpg`; the CG, sound and
replay modes and the staff roll are Ver1.1's with this game's tables.
Saves, the original's saves and `GLOBAL.DAT` work as in Ver1.1; this
game has no hero's names, and its options are the voices and the body
hair of りでる, さゆら and りん.

The differences are Ver1.1's, plus:

- The text of choice plates is measured with the font's own advances,
  not GDI's hinted ones, so it may stand a pixel or two away from the
  original's (D39).
- Eight scripts play `SE/111`, which is not in the game, and 3 145
  voices the scripts name have no file; nothing plays in their place.

`routes_of_the_walkthrough2` (`src/game/tests/two.rs`) plays the routes
of `tests/data/routes2.txt`: a published walkthrough of five routes,
mended where it disagrees with the scripts, and three more read from the
scripts (さゆら's ending, the bad ending and the first scene of りん).
Together they reach every ending and open every scene and picture but
those no script can open: CG0025, CG0045 and CG0075 are never set,
CG0077 needs a flag no script sets, and CG0079 and the replay scene
`rep010` need 理香's affection low at the end, which her route cannot
leave. The other tests of `two.rs` cover the title, the uniform select,
the maps, every scene, the extras, the wipes, the choice plates, the
saves and a translation; `vm/tests.rs` plays whole games of both
editions. `summer_radish2_interface_tour` (in `vnrevival`) shoots the
interface.

## ＬＯＳＴ－Ｍ: what is implemented

ＬＯＳＴ－Ｍ runs on Summer Radish 2's modules, byte for byte but for
`MainSystem.dll` and `DiscCheck.mod` (the disc check), and has no module
of its own: its screens are the stock `Easy*` ones. It is the third
backend of `vnr-summer-radish` (`LostM`, D43), known by its property
file `Lost-M.conf`. Its `Edition` leaves out the functions of both
Summer Radish modules and has no uniforms, maps or places. Update packs
are read as in Summer Radish 2; the empty `VOICE000.cmp` (a stub) is
skipped.

Implemented: `QUAKEX` and `QUAKEY`, new to this game, shake the screen
by the given pixels, times and step. `GraphicBase.mod` adds the offset
where it copies the finished frame to the window, so the whole frame
moves, message window and name plate too, with black at the edge;
skipping never shakes. The name plates are the 62 rows of
`MESFRAME/NAME.TEXB`, row 0 the hero's, written with his name once he
is renamed; minor speakers' mouths move on slots 12 and 13.
`NAMEENTRY`, after the title's START, asks for 遠野 周平 as Ver1.1 does,
and the voiced lines that name him have the original's takes without
the name. The title is the one page of `EASYTITLE.INI` (`ALIGN
ABSOLUTE`: a hidden button leaves its gap); its extras, once an ending
is reached, are the CG, replay and sound modes and `_SPMOVIE`, which
plays `spmovie.mpg` and is also the last scene of VNRevival's list.
The staff roll shows `ENDING/1` to `9`. Saves, the original's saves
and `GLOBAL.DAT` work as in Summer Radish 2, with the profile
`SAVE\LOAST-M.INI` (the game's spelling); the options are the hero's
names, the voices, and the body hair of 円, 操子 and 美沙子.

The differences are Summer Radish 2's, plus:

- The CG mode keeps the original's eight pictures that no script shows
  (c27a, c32a, c59c, c59d, c59f, c60f, c62, c63b), so it never fills.
- `SE/200`, the logo's `SE/LOGO_*` sounds, 13 music intros and 564
  voices the scripts name have no file; nothing plays in their place.

`routes_of_the_scripts_lost_m` (`src/game/tests/lost_m.rs`) plays the 13
routes of `tests/data/routes_lost_m.txt`, read from the scripts since no
walkthrough was published: together they take every answer of the 20
story choices, reach the eight endings, each known by its last script
and the logo it leaves set, and open every scene and every picture the
scripts can show. The other tests of `lost_m.rs` cover the quake, the
wipes, the window and choice plates against the original's
screenshots, the title, the extras, every scene, the saves and a
translation; `vm/tests.rs` plays whole games of the three editions.
`lost_m_interface_tour` (in `vnrevival`) shoots the interface.

## マジカル★ユニティー: what is implemented

マジカル★ユニティー runs on MainSystem's modules and packs, but has no
scripts and no `MainSystem.exe`: the game is `M-UNITY.sdll`, a state
machine (`Game_Run`) over stage tables. `vnr-magical-unity` (D42) reads
the tables with `overflow_mainsystem::stages`, the questions from
`QUIZ/DATA.INI`, and uses `vnr-mainsystem` for the packs, pictures,
`MANP` animations, wipes and movies. A folder is this game's when it
has `module/M-UNITY.sdll` of this build and a property file
(`M-UNITY.CNF`).

`Flow` (`flow.rs`) is `Game_Run` and `Stage_Run` as a machine that asks
for one thing at a time (a scene's line, a question, a movie, a battle
event, a screen) and is answered with the milliseconds it took, so the
rules run headless: the stage clock (240 s) and the question clocks (15
s, 10 against the last boss), lives, the enemies' hit points, time over
(stage 3 is lost at it, the others are won without their clear bit),
continue, game over and the eight endings from the three clear bits.
`quiz.rs` draws and shuffles questions as `Quiz_Ask` does, with MSVC's
`rand`, seeded from the clock as the original's. `Game` (`game.rs`)
plays the requests: scenes (background, character with lip sync, the
`WAKU3` box, ＭＳ Ｐゴシック 28 px bold), the 1-second mask wipes, music
with its intro, voices and sounds on the original's channels; the HUD
and quiz screen (`hud.rs`: plates, click map, keys, the two clocks,
○ and ×); battles (the enemy's animation and shadow, each event's
sequence, voice and sound), boss movies centred over the stage, the
time-over sign; the logo, title with its quit dialog, continue, game
over, movies and staff rolls (`screens.rs`). VNRevival's own: saves at
a stage's start and the extras (D41, `store.rs`, `extras.rs`), and
translations of `data.po` and `m-unity.po`.

Deliberate differences:

- The right-click menu is VNRevival's pause menu, and its full-screen
  option VNRevival's own setting; the title's quit asks in a dialog of
  its own before closing.
- Ctrl skips scenes, movies and the staff roll, as everywhere in
  VNRevival; a click does not skip a movie, as in the original.
- The player's text settings apply to the scenes' lines (D5): at their
  defaults the text is the original's; when a line no longer fits the
  `WAKU3` box, or high contrast is on, it is shown in a box of
  VNRevival's. The quiz keeps its original layout. As an overlay, a
  question's line that runs past its text object (one does, by 10
  pixels) loses its last character instead of being cut mid-glyph.
- The lip sync has its own `rand`: the original's also ticks every
  frame, so nothing in play depends on matching it.
- Full-screen movies are stretched to the screen; where the text's
  baseline falls in a row is taken from the font's ascent. Neither was
  traced to the modules' code.
- The arrow keys' order (up, down, left, right moves 0 to 3) is read
  from the input module's defaults.

Tests (`MAGICAL_UNITY_GAME_DIR`): `flow.rs` plays the rules on a
synthetic module (CI) and `every_ending_is_reached_in_the_game` on the
real one; `game/tests.rs` covers the prologue, skipping, the lines,
every named file, the quiz by keys and clicks, battles, boss movies;
`screens.rs` the logo, title, quit dialog, continue, game over and
staff rolls; `extras.rs` saves, extras, replays and a translation;
`text.rs` the text settings and the overlay; `endings.rs`
(`every_ending_is_reached`) plays eight new games through the session,
one with a continue. `magical_unity_interface_tour` (in `vnrevival`)
shoots the interface.

## Working on VNTools-rs at the same time

The format crates are a git dependency. To use a local checkout instead,
create `.cargo/config.toml` (ignored by git) with:

```toml
[patch."https://github.com/Yamato6/VNTools-rs"]
overflow-adv2 = { path = "../VNTools-rs/engines/overflow-adv2" }
overflow-lpp = { path = "../VNTools-rs/engines/overflow-lpp" }
topcat-tcd3 = { path = "../VNTools-rs/engines/topcat-tcd3" }
overflow-adv3 = { path = "../VNTools-rs/engines/overflow-adv3" }
overflow-mainsystem = { path = "../VNTools-rs/engines/overflow-mainsystem" }
indeo = { path = "../VNTools-rs/codecs/indeo" }
mpeg1 = { path = "../VNTools-rs/codecs/mpeg1" }
vntools-po = { path = "../VNTools-rs/tools/vntools-po" }
```

Comment the patch out again before committing, so that `Cargo.lock`
points at a VNTools-rs commit on GitHub: CI cannot see the local path.
