<p align="center">
  <img src="assets/banner.png" alt="VNRevival — old visual novels, revived on Windows, macOS and Linux" width="720">
</p>

<p align="center">
  <a href="https://yamato6.github.io/VNRevival-web/"><img alt="Website" src="https://img.shields.io/badge/website-VNRevival-d4402b"></a>
  <a href="https://github.com/Yamato6/VNRevival/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Yamato6/VNRevival?include_prereleases&label=download"></a>
  <a href="https://github.com/Yamato6/VNRevival/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Yamato6/VNRevival/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-blue"></a>
</p>

<p align="center">
  <b>Old Japanese visual novels, played from their original scripts on today's computers.</b><br>
  <a href="https://github.com/Yamato6/VNRevival/releases/latest">Download</a> ·
  <a href="docs/MANUAL.md">User manual</a> ·
  <a href="#supported-games">Supported games</a> ·
  <a href="https://yamato6.github.io/VNRevival-web/">Website</a>
</p>

Their original engines were made for Windows 98 and often no longer run
on current systems, or run badly. **VNRevival** is a new engine that
reimplements them: it reads the data files of **your own copy** of a
game and plays its original scripts on Windows, macOS and Linux, much as
[ScummVM](https://www.scummvm.org/) does for adventure games.

> [!NOTE]
> VNRevival does not come with any game. You need a legal copy of the game.

<table>
  <tr>
    <td width="25%"><img src="docs/images/games/pure-mail.png" alt="Pure Mail"></td>
    <td width="25%"><img src="docs/images/games/large-ponpon.png" alt="Large PonPon"></td>
    <td width="25%"><img src="docs/images/games/hateshinaku-aoi.png" alt="果てしなく青い、この空の下で…。"></td>
    <td width="25%"><img src="docs/images/games/snow-radish.png" alt="Snow Radish Vacation"></td>
  </tr>
  <tr>
    <td><img src="docs/images/games/imouto-de-ikou.png" alt="妹でいこう！"></td>
    <td><img src="docs/images/games/pleasure-box.png" alt="ぷれじゃ〜ボックス"></td>
    <td><img src="docs/images/games/summer-radish.png" alt="サマー・ラディッシュ・バケーション！！"></td>
    <td><img src="docs/images/games/pure-mail-chat.png" alt="The in-game PC chat of Pure Mail"></td>
  </tr>
</table>

## How it works

```
   your game folder                    VNRevival                         you
 ┌──────────────────┐   ┌───────────────────────────────────────┐
 │ PACK/  DATA*.TCD │   │  detect ──► engine backend            │   ┌────────────┐
 │ scripts, CGs,    │──►│             (original bytecode,       │──►│  Windows   │
 │ voices, music,   │   │              timings and effects)     │   │  macOS     │
 │ movies           │   │                  │                    │   │  Linux     │
 └──────────────────┘   │                  ▼                    │   └────────────┘
     read only,         │  shared interface: library, saves,    │
     never changed      │  history, extras, settings, mods      │
                        └───────────────────────────────────────┘
```

* **One backend per engine**, rebuilt from the original program, so a
  game plays with its own timings, transitions, music, voices and movies.
* **One interface for every game**: library, save anywhere, a history
  that replays voices, auto mode, skip to unread text, CG gallery, music
  room and scene replay.
* **Sharper than the original**: text and menus are drawn at the
  window's resolution; optional filters enlarge the pictures, smooth the
  movies and clean up the sound.
* **Easy to read**: modern Japanese fonts, text size and line spacing,
  outlines, a high-contrast mode, and an interface in English, Spanish
  and Japanese.
* **Translations as mods**: fan translations install next to the game
  without changing any of its files.

## Supported games

| Game | Year | Engine | Status |
|---|:-:|---|:-:|
| [Pure Mail](https://yamato6.github.io/VNRevival-web/games/pure-mail/) (DVD edition) | 2001 | OverflowADV2 | ✅ Complete |
| [Large PonPon](https://yamato6.github.io/VNRevival-web/games/large-ponpon/) | 1999 | Overflow `MAIN.EXE` | ✅ Complete |
| [果てしなく青い、この空の下で…。](https://yamato6.github.io/VNRevival-web/games/hateshinaku-aoi/)[完全版] | — | TOPCAT TCD3 | ✅ Complete |
| [Snow Radish Vacation](https://yamato6.github.io/VNRevival-web/games/snow-radish/) | 2001 | OverflowADV3 | ✅ Complete |
| [妹でいこう！](https://yamato6.github.io/VNRevival-web/games/imouto-de-ikou/) | 2002 | Overflow MainSystem | ✅ Complete |
| [ぷれじゃ〜ボックス](https://yamato6.github.io/VNRevival-web/games/pleasure-box/) | 2001 | OverflowADV2 build 201 | ✅ Complete |
| [サマー・ラディッシュ・バケーション！！](https://yamato6.github.io/VNRevival-web/games/summer-radish/) Ver1.1 | 2004 | Overflow MainSystem (XML) | ✅ Complete |
| [サマーラディッシュ２](https://yamato6.github.io/VNRevival-web/games/summer-radish2/) | 2004 | Overflow MainSystem (XML) | ✅ Complete |
| [マジカル★ユニティー](https://yamato6.github.io/VNRevival-web/games/magical-unity/) | 2003 | Overflow MainSystem (no scripts) | ✅ Complete |
| [ＬＯＳＴ－Ｍ](https://yamato6.github.io/VNRevival-web/games/lost-m/) | 2004 | Overflow MainSystem (XML) | ✅ Complete |

**Complete** means playable from start to finish on the original
scripts, with every engine function the scripts use implemented and
checked against the original program, and automated tests that play
published walkthroughs to the endings. Each game's page on the
[website](https://yamato6.github.io/VNRevival-web/) has the details.

<details>
<summary><b>What each game keeps from the original</b></summary>

* **Pure Mail** — the opening movie, the in-game PC (chat, mail,
  letters) and the endings' staff roll; its own extras menu, CG,
  music and recollection modes can be opened next to VNRevival's.
* **Large PonPon** — the title, the map, the heart menu, the original's
  message window, choices and log, animated mouths and the staff roll.
  Its MIDI music plays through the bundled SoundFont, so it sounds close
  to, not exactly like, the original's synthesizer.
* **果てしなく青い** — the three bookmarks and the season select, the
  message windows (also written vertically), its history, settings and
  save screens, the extra story and the opening movie.
* **Snow Radish Vacation** — the title, the uniform select, the map with
  its clock, the falling snow of the opening, and transitions drawn as
  the original's CPU module draws them.
* **妹でいこう！** — the logo and title with its extras, the message window
  with its buttons and turning orbs, its backlog, manga symbols, mouths
  moving with the voice, mask wipes and the opening movie.
* **ぷれじゃ〜ボックス** — the start menu with its two hosts, the quiz
  (クイズDEぽんぽん) and the typing game (ピュアチャッター) with romaji or
  kana input, the Pure Mail side story and the after-stories.
* **サマー・ラディッシュ・バケーション！！** — the title with its two pages, the
  maps of the day, the night and the shop, the CG, sound and replay
  modes; it loads the original's saves and counts what was read and
  unlocked there.
* **サマーラディッシュ２** — the title, the uniform select, the four maps
  of each day with who is where, the affection chart, the scrolling
  panoramas, the mask wipes and the CG, sound and replay modes; it also
  loads the original's saves.
* **マジカル★ユニティー** — the logo, the title with its quit dialog, the
  stages with their scenes, quiz, battles, boss movies and time over,
  the continue and game over screens and the eight staff rolls.
* **ＬＯＳＴ－Ｍ** — the title with its extras and special movie, the
  name entry, the heroines' fonts, the shaking screen, the mask wipes
  and the CG, sound and replay modes; it also loads the original's
  saves.

</details>

More engines are planned. To ask for a game, open a
[game request](https://github.com/Yamato6/VNRevival/issues/new/choose).

## Download and play

```
 1. Download            2. Add game…              3. Play
 ┌───────────────┐      ┌──────────────────┐      ┌──────────────────┐
 │ .zip   Windows│      │ choose the folder│      │ click its card   │
 │ .dmg   macOS  │ ───► │ where your game  │ ───► │ in the library   │
 │ .AppImage     │      │ is installed     │      │                  │
 │ .tar.gz Linux │      └──────────────────┘      └──────────────────┘
 └───────────────┘
```

Get the package for your system from the
[latest release](https://github.com/Yamato6/VNRevival/releases/latest)
(macOS 11 or newer, Intel and Apple Silicon). No installer is needed.

<p align="center">
  <img src="docs/images/library.png" alt="The game library" width="720">
</p>

<details>
<summary><b>Which folder to choose for each game</b></summary>

| Game | The folder that holds |
|---|---|
| Pure Mail | `PMAIL.EXE` and `PACK` |
| Large PonPon | `MAIN.EXE`, `MAINSYS.INI` and `PACK` |
| 果てしなく青い | `AO_VO.exe`, `AO_VO.TSD` and the `DATA*.TCD` files |
| Snow Radish Vacation | `OF_ADV3.EXE`, `OF_ADV3.INI` and `PACK` |
| 妹でいこう！ | `MainSystem.exe`, `GAME.INI`, `pack` and `module` |
| ぷれじゃ〜ボックス | `pleasure.exe`, `OF_ADV21.INI` and `pack` |
| サマー・ラディッシュ・バケーション！！ | `SummerRadish.exe`, `PACK` and `module` |
| サマーラディッシュ２ | `SummerRadish2.exe`, `PACK` and `module` |
| マジカル★ユニティー | `MagicalUNITy.exe`, `M-UNITY.CNF`, `PACK`, `MOVIE` and `module` |
| ＬＯＳＴ－Ｍ | `Lost-M.exe`, `Lost-M.conf`, `PACK` and `module` |

</details>

<details>
<summary><b>First launch, files and command line</b></summary>

The packages are not signed by Microsoft or notarised by Apple, so the
first launch may need *Run anyway* (Windows) or *Open Anyway* (macOS);
the manual shows how. Settings, saves and mods are kept in your user
folder (`%APPDATA%\VNRevival` on Windows); the game's own folder is
only read.

```sh
vnrevival run "<game folder>"     # go straight to a game
vnrevival detect "<folder>"       # tell which game a folder holds
vnrevival --help                  # every other option
```

</details>

### Controls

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

The **[user manual](docs/MANUAL.md)** explains everything else: saves,
every setting, fonts, where your files are kept, and what to do if
something goes wrong.

## Features in detail

<p align="center">
  <img src="docs/images/history.png" alt="The message history, with voices" width="49%">
  <img src="docs/images/settings.png" alt="Text settings with a live preview" width="49%">
</p>

<details>
<summary><b>Playing</b> — library, saves, history, auto mode, extras</summary>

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
* **Game options.** Each game keeps the options of its original: the
  hero's name at a new game (with Japanese input through your system's
  IME), which characters are voiced, alternative pictures, and the
  games' own option screens where they had one.

</details>

<details>
<summary><b>Picture and sound</b> — optional upscaling and cleanup</summary>

Old visual novels were drawn for 640 × 480 or 800 × 600 screens and
their sound was compressed for CD-ROMs. VNRevival keeps the original
look by default; these improvements are off until you turn them on in
*Settings*:

| Setting | What it does |
|---|---|
| **Upscaling: Smooth** | Enlarges the picture once, straight to the window's real size, with a Lanczos filter instead of a blurry stretch. |
| **Upscaling: Sharp** | The same, then lightly sharpens edges (AMD FidelityFX CAS). Best on large screens. |
| **Smooth movie blocks** | Evens out the block edges of the game's movies (skies, flat areas) while keeping real edges. |
| **Reduce hiss** | Lowers the hiss of the compressed sound where it is quiet and leaves louder passages untouched. |

Whatever the settings, text and menus are drawn sharp at the window's
resolution (up to 2560 × 1440), the picture keeps its shape in any
window size, and sounds that stop fade out instead of clicking.

</details>

<details>
<summary><b>Text and accessibility</b> — fonts, size, contrast, speed</summary>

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

</details>

<details>
<summary><b>Languages and translations</b> — interface languages, translation mods</summary>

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

</details>

## Building from source

You need Rust 1.87 or newer, CMake and a C compiler (SDL2 is built in
statically).

```sh
git clone https://github.com/Yamato6/VNRevival
cd VNRevival
cargo run --release
```

```
 VNTools-rs                       VNRevival
 ┌──────────────────────┐        ┌───────────────────────────────────────┐
 │ format readers:      │        │ vnr-adv2  vnr-lpp  vnr-tcd3  vnr-adv3 │
 │ archives, images,    │ ─────► │ vnr-mainsystem  vnr-pbox  vnr-summer… │
 │ audio, scripts,      │        │          │ one crate per engine       │
 │ video                │        │          ▼                            │
 └──────────────────────┘        │ vnr-core: window, drawing, sound,     │
                                 │ text, shared interface                │
                                 │          │                            │
                                 │          ▼                            │
                                 │ vnrevival: the program                │
                                 └───────────────────────────────────────┘
```

**[docs/DEVELOPING.md](docs/DEVELOPING.md)** covers the architecture,
the per-system dependencies, tests with real game data, the command
line, and how releases are made. The format readers live in the
companion project **[VNTools-rs](https://github.com/Yamato6/VNTools-rs)**,
which also has extraction tools and reverse-engineering notes.

Contributions are welcome; please read [CONTRIBUTING.md](CONTRIBUTING.md)
first. Open items are in [docs/ROADMAP.md](docs/ROADMAP.md) and settled
choices in [docs/DECISIONS.md](docs/DECISIONS.md).

## Roadmap

- [x] Runtime core: window, rendering, input, Japanese text, audio mixing, headless runs for tests
- [x] Universal interface: library, menus, saves, history, settings, extras, accessibility, languages
- [x] Translation mods (text) — replacing pictures and sounds is in progress
- [x] Pure Mail · Large PonPon · 果てしなく青い · Snow Radish Vacation
- [x] 妹でいこう！ · ぷれじゃ〜ボックス · サマー・ラディッシュ・バケーション！！ · サマーラディッシュ２
- [x] マジカル★ユニティー · ＬＯＳＴ－Ｍ
- [ ] More engines

## License

VNRevival is released under the [MIT license](LICENSE). Release
packages include Noto Sans JP under the SIL Open Font License and
[GeneralUser GS](https://schristiancollins.com/generaluser.php) by
S. Christian Collins, the SoundFont that plays MIDI music, under the
GeneralUser GS License v2.0.

Game names, pictures and trademarks belong to their owners; the
screenshots above show copies of games © Overflow and © TOPCAT. This
project is not affiliated with Overflow, TOPCAT or any other developer
or publisher.
