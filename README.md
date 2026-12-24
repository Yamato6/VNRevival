<p align="center">
  <img src="assets/banner.png" alt="VNRevival — old visual novels, revived on Windows, macOS and Linux" width="720">
</p>

<p align="center">
  <a href="https://yamato6.github.io/VNRevival-web/"><img alt="Website" src="https://img.shields.io/badge/website-VNRevival-d4402b"></a>
  <a href="https://github.com/Yamato6/VNRevival/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Yamato6/VNRevival?include_prereleases&label=download"></a>
  <a href="https://github.com/Yamato6/VNRevival/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Yamato6/VNRevival/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-blue"></a>
</p>

**VNRevival** plays old visual novels on today's computers. Their
original engines were made for Windows 98 and often no longer run on
current systems, or run badly. VNRevival is a new engine that
reimplements them: it reads the data files of **your own copy** of a game
and plays its original scripts on Windows, macOS and Linux, much as
[ScummVM](https://www.scummvm.org/) does for adventure games.

VNRevival does not come with any game. You need a legal copy of the game.

Downloads, the user manual and the developer notes are also on the
**[website](https://yamato6.github.io/VNRevival-web/)**.

<table>
  <tr>
    <td><img src="docs/images/game.png" alt="Pure Mail running in VNRevival"></td>
    <td><img src="docs/images/library.png" alt="The game library"></td>
  </tr>
  <tr>
    <td><img src="docs/images/history.png" alt="The message history, with voices"></td>
    <td><img src="docs/images/settings.png" alt="Text settings with a live preview"></td>
  </tr>
</table>

## Features

* **Runs the original scripts.** Each supported engine is reimplemented
  from its own bytecode, with the original timings, transitions, music,
  voices and movies.
* **Windows, macOS and Linux.** One program with no installer, in a
  window of any size or full screen, always keeping the picture's shape.
* **Sharper than the original.** The text and menus are drawn at the
  window's resolution, and optional filters enlarge the pictures cleanly,
  smooth the movies and clean up the sound ([below](#picture-and-sound)).
* **One interface for every game.** A game library, save anywhere,
  a message history that replays voices, auto mode, skipping that stops
  at unread text, a CG gallery, a music room and scene replay.
* **Easy to read.** Modern Japanese fonts, adjustable text size and line
  spacing, outlined text, a high-contrast mode and window opacity.
* **Translations as mods.** Fan translations install next to the game
  without changing any of its files.

## Picture and sound

Old visual novels were drawn for 640 × 480 or 800 × 600 screens and
their sound was compressed for CD-ROMs. VNRevival keeps the original look by default and
offers a few **optional improvements**, all off until you turn them on in
*Settings*:

| Setting | Where | What it does |
|---|---|---|
| **Upscaling: Smooth** | System | Enlarges the game's picture once, straight to the window's real size, with a Lanczos filter instead of a blurry stretch. |
| **Upscaling: Sharp** | System | The same, then lightly sharpens edges (AMD FidelityFX CAS). Best on large screens. |
| **Smooth movie blocks** | System | Evens out the small steps along the block edges of the game's movies (skies, flat areas) while keeping real edges. |
| **Reduce hiss** | Sound | Lowers the hiss of the compressed sound where it is quiet (ends of words, breaths, fades) and leaves louder passages untouched. |

Whatever the settings:

* The game's text (messages, names, choices) and VNRevival's own screens
  are always drawn sharp at the window's resolution, up to 2560 × 1440.
* The picture keeps its shape in any window size; **Alt+Enter** switches
  to full screen.
* Sounds that stop or are replaced fade out in a few milliseconds instead
  of clicking, and loud moments are limited instead of distorting.

## Playing

* **Library.** Add a game once by choosing its folder; VNRevival
  recognises it and lists it with a picture and when you last played.
* **Your menu or the game's.** Games open on VNRevival's main menu
  (new game, load, extras, settings), or on the game's own title screen
  if you prefer, with its buttons working as in the original.
* **Saves.** 10 slots per game, saved whenever the game waits for you,
  each with the date, chapter and the text on screen.
* **History.** Every message and chat line of the session, with who said
  it; click a line to hear its voice again.
* **Auto mode and skipping.** Auto mode waits according to the length of
  the message and, if you want, for the voice to end. Skipping stops at
  text you have never read in any playthrough.
* **Extras.** The CG gallery (with variants), the music room and scene
  replay fill in as you play. Progress made with the original program
  counts too, or *Unlock this game's extras* opens everything (per game,
  and without touching your real progress).
* **Game options.** Pure Mail and Large PonPon ask for the hero's name at
  a new game, as the originals did, with Japanese input through your
  system's IME. Large PonPon's own options (PonPon mode, per-heroine
  pictures, which characters are voiced) are there too, and
  果てしなく青い keeps its own settings screen next to VNRevival's.
  Snow Radish Vacation keeps its own title, map, uniform select and
  history screens, and 妹でいこう！ keeps its own backlog and offers the
  switches of the original's option screen (hair-down pictures, manga
  symbols, which characters are voiced). ぷれじゃ〜ボックス is its own
  menus from the start, plays its music as MIDI or recorded as you
  choose, and keeps its quiz and typing game options as the original
  keeps them.

| Action | Mouse | Keyboard |
|---|---|---|
| Next message | left click | Enter or Space |
| Skip (hold) | | Ctrl |
| Auto mode | pause menu | A |
| Hide the message window | middle button | |
| Pause menu | right click | Escape |
| History | wheel up | Page Up |
| Save / load / settings | pause menu | F2 / F3 / F4 |
| Full screen | | Alt+Enter |

## Text and accessibility

* **Fonts.** Noto Sans JP comes with VNRevival; Noto Serif JP, BIZ UDP
  fonts, Yu Gothic and Meiryo are used when installed, and *Original*
  uses the fonts the game was made for. The game text and the interface
  have separate font settings.
* **Size and spacing.** Text from 18 to 30 pixels (22 is the original),
  with adjustable line spacing; the message window grows to fit.
* **Contrast.** No edge, a shadow (as the original) or a full outline; a
  high-contrast mode with white text on an opaque window; adjustable
  window opacity. The *Text* settings show a live preview.
* **Reading speed.** Text speed up to instant, auto mode speed, and
  whether auto mode waits for voices.

## Languages and translations

* **Interface in English, Spanish and Japanese.** Any of its wording can
  be replaced with your own through a `lang/<code>.json` file.
* **Translation mods.** Fan translations of a game's text, made with
  [VNTools-rs](https://github.com/Yamato6/VNTools-rs) as standard PO
  files, go in a mods folder and are chosen in *Settings → Game*. Voices,
  pictures and music stay the original ones, text not yet translated is
  shown in Japanese, and a translation can also give the characters'
  names in its language. The game's files are never changed.

The [user manual](docs/MANUAL.md#translations) explains how to install
one and how to make your own.

## Supported games

| Engine | Games | Status |
|---|---|---|
| OverflowADV2 | [Pure Mail](https://yamato6.github.io/VNRevival-web/games/pure-mail/) (Overflow, 2001), DVD edition | Playable from start to finish on its original scripts, including the opening movie, the in-game PC (chat, mail, letters) and the endings' staff roll. Every engine function is implemented and checked against the original program, so it plays as close to the original as it can; what differs is VNRevival's own menus (saves, extras, options) in place of the original's. |
| Overflow `MAIN.EXE` | [Large PonPon](https://yamato6.github.io/VNRevival-web/games/large-ponpon/) (Overflow, 1999) | Playable from start to finish on its original scripts, with the title, the map, the heart menu, the original's message window, choices and log, every transition, animated mouths and the staff roll. Every engine function is implemented and checked against the original program. Its MIDI music plays through the bundled SoundFont, so it sounds close to, not exactly like, the original's synthesizer. Automated tests play two published walkthroughs to every ending (every heroine's, with and without a child where there is one, メルチナ's, all five together, the head nurse's, and さつき's over four playthroughs in a row), with their epilogues and staff roll, and a route of their own reaches the bad ending. |
| TOPCAT TCD3 (`AO_VO.exe`) | [果てしなく青い、この空の下で…。](https://yamato6.github.io/VNRevival-web/games/hateshinaku-aoi/)[完全版] (TOPCAT) | Playable from start to finish on its original scripts, with the original's own screens: the three bookmarks and the season select, the message windows (also written vertically), the buttons under them, its history, settings and save screens, the extra story and the opening movie. Every command the scripts use is implemented and checked against the original program. Automated tests play a published walkthrough to every heroine's true and bad ending, the extra story and the after-stories of the expert clear. |
| OverflowADV3 (`OF_ADV3.EXE`) | [Snow Radish Vacation](https://yamato6.github.io/VNRevival-web/games/snow-radish/) (Overflow, 2001) | Playable from start to finish on its original scripts, with the original's own screens: the title, the uniform select, the map with its clock, the message window, choices and history, the falling snow of the opening and the staff roll. Its transitions are drawn as the original's CPU module draws them (dissolves, mosaic, slides, figures walking in). Scene replay offers the scenes the original saved for itself, plus the opening and the ending. Automated tests play a published walkthrough to 神楽's happy ending and the two endings that branch from it, checking the map's clock at every visit, and replay every scene to its end. |
| Overflow MainSystem (`MainSystem.exe`) | [妹でいこう！](https://yamato6.github.io/VNRevival-web/games/imouto-de-ikou/) (Overflow, 2002) | Playable from start to finish on its original scripts, with the original's own title (the logo, the cover and its menu with the extras), message window with its buttons and turning orbs, name plates, choices, its backlog, manga symbols, mouths moving with the voice, every transition (fades, cross-fades and mask wipes), the opening movie and the staff roll. Every command the scripts use is implemented and checked against the original program, and the gallery, music room and scene replay follow the original's own tables. Automated tests play two published walkthroughs to every heroine's ending through the staff roll, in the order the routes open, and replay every scene to its end. |
| OverflowADV2 build 201 (`pleasure.exe`) | [ぷれじゃ〜ボックス](https://yamato6.github.io/VNRevival-web/games/pleasure-box/) (Overflow, 2001) | Playable from start to finish on its original scripts, with the original's own screens: the start menu with its two hosts, the message and choice windows of every style, the quiz (クイズDEぽんぽん) and the typing game (ピュアチャッター) with their opponents, lessons, options and score sheets, the Pure Mail side story with its title, the after-stories' switches, the staff room, the oden stall, its history and the staff roll. VNRevival adds a scene list of its own: every episode, opponent and day that shows an event picture. Every engine function the scripts use is implemented and checked against the original program; the typing game reads the keys by their place on a Japanese keyboard, as the original does, for romaji or kana input. Automated tests reach every ending of the side story, beat every opponent of both games, open every after-story, show every message the scripts can reach and replay every scene to its end. |

More engines are planned. If you would like a game supported, open a
[game request](https://github.com/Yamato6/VNRevival/issues/new/choose).

## Download and play

1. Download the package for your system from the
   [latest release](https://github.com/Yamato6/VNRevival/releases/latest):
   a `.zip` for Windows, a `.dmg` for macOS 11 or newer (Intel and Apple
   Silicon), or an `.AppImage` or `.tar.gz` for Linux.
2. Open VNRevival and click **Add game…**, then choose the folder where
   your game is installed (for Pure Mail, the one with `PMAIL.EXE` and
   the `PACK` folder; for Large PonPon, the one with `MAIN.EXE`,
   `MAINSYS.INI` and `PACK`; for 果てしなく青い, the one with
   `AO_VO.exe`, `AO_VO.TSD` and the `DATA*.TCD` files; for Snow Radish
   Vacation, the one with `OF_ADV3.EXE`, `OF_ADV3.INI` and `PACK`; for
   妹でいこう！, the one with `MainSystem.exe`, `GAME.INI` and the `pack`
   and `module` folders; for ぷれじゃ〜ボックス, the one with `pleasure.exe`,
   `OF_ADV21.INI` and `pack`).
3. Click the game to play.

The packages are not signed by Microsoft or notarised by Apple, so the
first launch may need *Run anyway* (Windows) or *Open Anyway* (macOS);
the manual shows how. Your settings, saves and mods are kept in your
user folder (`%APPDATA%\VNRevival` on Windows), and the game's own
folder is only read.

From a terminal, `vnrevival run "<game folder>"` goes straight to a
game, `vnrevival detect "<folder>"` tells which game a folder holds, and
`vnrevival --help` lists the other options.

The **[user manual](docs/MANUAL.md)** explains everything else:
controls, saves, every setting, fonts, where your files are kept, and
what to do if something goes wrong.

## Building from source

You need Rust 1.87 or newer, CMake and a C compiler (SDL2 is built in
statically).

```sh
git clone https://github.com/Yamato6/VNRevival
cd VNRevival
cargo run --release
```

**[docs/DEVELOPING.md](docs/DEVELOPING.md)** covers the architecture,
the per-system dependencies, tests with real game data, the command
line, and how releases are made. Format readers live in the companion
project **[VNTools-rs](https://github.com/Yamato6/VNTools-rs)**, which
also has extraction tools and reverse-engineering notes.

Contributions are welcome. Please read
[CONTRIBUTING.md](CONTRIBUTING.md) first.

## Roadmap

The open items of each game are in [docs/ROADMAP.md](docs/ROADMAP.md),
and the project's settled choices in [docs/DECISIONS.md](docs/DECISIONS.md).

1. ✅ OverflowADV2 formats in VNTools-rs: images, audio, script bytecode, Indeo 5 video.
2. ✅ Runtime core: window, rendering, input, Japanese text, audio
   mixing, and headless runs for tests.
3. ✅ Pure Mail complete: every engine function and effect, checked against the original program.
4. ✅ Universal interface: library, menus, saves, history, settings,
   extras, accessibility, interface languages.
5. ✅ Translation mods (text). 🚧 Replacing pictures and sounds.
6. ✅ Large PonPon complete (Overflow `MAIN.EXE`): every engine function,
   checked against the original program, and every ending played by the tests.
7. ✅ 果てしなく青い complete (TOPCAT TCD3): every command the scripts
   use, checked against the original program, and every ending played by
   the tests.
8. ✅ Snow Radish Vacation complete (OverflowADV3): every command the
   scripts use and every effect of the original's CPU module, checked
   against the original program.
9. ✅ 妹でいこう！ complete (Overflow MainSystem): every command the
   scripts use, checked against the original program, and every
   heroine's ending played by the tests.
10. 🚧 More engines.

## License

VNRevival is released under the [MIT license](LICENSE). Release
packages include Noto Sans JP under the SIL Open Font License and
[GeneralUser GS](https://schristiancollins.com/generaluser.php) by
S. Christian Collins, the SoundFont that plays MIDI music, under the
GeneralUser GS License v2.0.

Game names, pictures and trademarks belong to their owners; the
screenshots above show a copy of Pure Mail © Overflow. This project is
not affiliated with Overflow, TOPCAT or any other developer or
publisher.
