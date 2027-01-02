# Roadmap

Every game goes through the same path: its formats are read in
[VNTools-rs](https://github.com/Yamato6/VNTools-rs) first, then a backend
crate here plays it (`crates/vnr-<engine>`): script machine, scene, sound
and text, the original message window and effects, the game's own screens,
saves and translations, a test that plays a walkthrough to every ending,
and the docs. What each backend implements and where it differs on purpose
is in [DEVELOPING.md](DEVELOPING.md).

Backend work happens on a branch named `engine/<name>`, merged into `main`
when a step is done. Settled choices are in [DECISIONS.md](DECISIONS.md).

## Games

### Pure Mail — OverflowADV2 (`vnr-adv2`)
- [x] Every engine function and effect, checked against the original program
- [x] Original window, choices, history, title; opening movie; translations
- [x] Complete in 0.7.0
- [x] Pop-ups checked against the original program: each plays once and holds the script; only the boot
  animation is cut by a click
- [x] The title's Extra opens the original's own extras menu and 回想 MODE (D35)
- [x] The original's CG MODE (`sys d1`, `0x405390`); gallery variant flags now count from 0 as in the
  original (older `system.sav` files are moved once)
- [x] The original's MUSIC MODE (`sys d0`, `0x41d810`), with its scope

### Large PonPon — Overflow `MAIN.EXE` (`vnr-lpp`)
- [x] Every engine function, checked against the original program; MIDI music
- [x] Title, map, heart menu, gallery, log, original window; every ending played by the tests
- [x] Complete in 0.8.0
- [x] Justify wrapped lines to 656 px like the original window
- [x] The `Config19` text shadow: two pixels right and one down
- [x] Check the extras tab positions clicked by `lpp_interface_tour`
- [x] おまけ opens the original's own CG, music and H modes (D35)

### 果てしなく青い、この空の下で… — TOPCAT TCD3 (`vnr-tcd3`)
- [x] Every command the scripts use; vertical text, ruby, Ogg music, MPEG-1 opening
- [x] Books and seasons, cockpit, settings, notebook saves, REC history, extras
- [x] Every true and bad ending and the extra story played by the tests
- [x] Complete in 0.10.0
- [x] The title's 閲覧, 回想 and 鑑賞 open the original's own extras (D35)

### Snow Radish Vacation — OverflowADV3 (`vnr-adv3`)
- [x] Every command the scripts use and every effect of the CPU module
- [x] Title, map, choices, history, opening and staff roll, scene replay, gallery, music, translations
- [x] Walkthrough to three endings; every scene replays
- [x] Complete in 1.0.0

### 妹でいこう！ — Overflow MainSystem (`vnr-mainsystem`)
- [x] Every command the scripts use; title, extras, staff roll, lip sync, game options
- [x] Its own backlog, text overlay, a held opening movie behind menus
- [x] Every heroine's ending played by the tests
- [x] Complete in 1.1.0
- [x] Hide the pointer while the opening movie plays, as the original does
- [x] Screenshots of the game's own screens in `mainsystem_interface_tour`
- [x] おたのしみ opens the original's own CG, sound and recollection modes (D35)
- [x] おぷしょん and the window's OPTION open the original's option screen (D35)

### ぷれじゃ〜ボックス — OverflowADV2 build 201 (`vnr-pbox`)
- [x] Crate and detection; Pure Mail's backend leaves the folder to this one
- [x] Script machine with the build's own function table
- [x] Scene, sound and text kept by the engine; every file the scripts ask for is found
- [x] The game opens and plays: scene drawn, sound at 22 050 Hz, MIDI or PCM music, messages, choices,
  the build's own names; the start menus as lists until the game's screens are done
- [x] Skip, auto and read marks; pop-ups, labels, the clock and the oden-stall scene drawn; staff roll;
  MIDI or recorded music as an option of the game; mouths of the background pictures
- [x] The message windows of the ten styles: their pictures and buttons, text paged as the original
  does (ruby markup, kinsoku), the click-wait mark
- [x] The choice windows and the transitions (patterned wipes, the quiz's mosaic cross-fade)
- [x] Quiz, typing game, menus and the other screens of the game; music room and gallery in the extras
- [x] Quiz round checked against the original: the bubble in the window's colour, the number on the question's line
- [x] Flags and records kept across playthroughs, imported from the original's `SAVE` folder
- [x] Saves (only in the stories, as the original), settings from the INI
- [x] Translations: messages, choices, names, the quiz and the typing game's words
- [x] Every ending and after-story reached headless (side-story walkthrough, every message shown)
- [x] Interface tour (start menu, typing and quiz titles, side story, options, history, extras)
- [x] Every engine function checked against the original program; its own history screen
- [x] Scene replay in the extras (VNRevival's own, D21): every scene played by the tests
- [x] Manual, developer notes and the supported games table
- [x] Complete in 1.2.0

### サマー・ラディッシュ・バケーション！！ — Overflow MainSystem with XML scripts (`vnr-summer-radish`)
- [x] Crate and detection
- [x] Script machine: the XML scripts and their functions, recorded steps
- [x] Scene, sound and text; every file the scripts ask for is found
- [x] The original message window, choices, wipes, mouths and places of the characters, as
  `Graphic.sdll` and `Message.sdll` do them
- [x] Window, choice, a scene with two characters, title, uniforms and night map compared with
  screenshots of the original
- [x] Each character's own font (the heroines' lines are in bold ＭＳ Ｐ明朝), as wide as in a
  screenshot of the original
- [x] Title, name entry and opening movie
- [x] Uniforms, maps and the part-time job, as `SummerRadish.sdll` does them
- [x] Staff roll
- [x] CG, sound and replay modes, and the same lists in the interface
- [x] CG, sound and replay modes, their menu and the three maps, plain and lit, compared with
  screenshots of the original
- [x] The pause menu in place of the original's right-click menu, with the way back to the scene list
- [x] Back to the previous choice, and on from a line of the history (with the saves)
- [x] Saves, globals kept across playthroughs (the first time, the original's), settings
- [x] The original program's own saves can be loaded
- [x] Translations
- [x] Every ending reached headless from a walkthrough, with every scene and picture opened;
  interface tour
- [x] A picture for each scene of the interface's scene list
- [x] Manual, developer notes and the supported games table
- [x] Complete in 1.3.0

### サマーラディッシュ２ — Overflow MainSystem with XML scripts (`vnr-summer-radish`)
- [x] Detected beside Ver1.1 by its own module (`SummerRadish2.sdll`) and property file (`SRadish2.conf`);
  patch packs listed
- [x] Script machine: the patch scripts, the game's own functions, the scrolling pictures
- [x] Scene, sound and text; the affection meter
- [x] Message window and wipes, compared with the original
- [x] Title, opening movie, uniforms and maps, extras, staff roll, compared with the original
- [x] Saves, globals, settings, translations
- [x] Every ending reached headless from a walkthrough; interface tour
- [x] Manual, developer notes and the supported games table

### マジカル★ユニティー — Overflow MainSystem without scripts (`vnr-magical-unity`)
- [x] Detected by its own module (`M-UNITY.sdll`, this build only) and property file (`M-UNITY.CNF`)
- [x] Game flow: stages, quiz rules, lives and clocks, continue, endings (headless)
- [x] Scenes, sound, text and movies
- [x] Quiz screen, battles and effects (the enemies' animations, boss movies, time over)
- [x] Logo, title with its quit dialog, continue, game over, staff roll
- [x] Saves at a stage's start, extras (staff pictures, music, endings, movies), translations
- [x] Every ending reached through the session (no walkthrough: each ending is a set of clear bits),
  one with a continue; interface tour
- [x] The player's text settings and sharp text; manual, developer notes and the supported games table

### ＬＯＳＴ－Ｍ — Overflow MainSystem with XML scripts (`vnr-summer-radish`)
- [x] Detected by its property file (`Lost-M.conf`); patch packs listed, the empty `VOICE000.cmp` skipped
- [x] Script machine: the shared functions, screen quakes, name entry; runs to every kind of ending, original saves replay
- [x] Scene, sound and text; every file the scripts ask for is found; the screen shakes
- [x] Message window, name plates and wipes, compared with the original; the whole screen shakes, window too
- [x] Title, name entry, opening movie, CG, sound and replay modes, the extra movie; extras with track titles and scenes
- [x] Saves with their comments, the original's saves and globals, hero names and hair switches, translations
- [x] Every ending reached headless (routes read from the scripts: no walkthrough exists); interface tour
- [ ] Manual, developer notes and the supported games table

## Player

- [x] Library, menus, saves, history, settings, extras, accessibility, interface languages
- [x] Upscaling, cleaner audio and movies, translation mods
- [ ] Mods that replace pictures and sounds

## Next

- [ ] More engines, one at a time, each after its formats are done in VNTools-rs
