# VNRevival user manual

VNRevival plays old visual novels from the files of **your own copy** of
the game, on today's Windows, Linux and macOS. It does not come with any
game: you need the game installed (or copied) on your computer first.

Supported today: **Pure Mail** (Overflow, 2001), the DVD edition,
**Large PonPon** (らーじPonPon, Overflow, 1999),
**果てしなく青い、この空の下で…。[完全版]** (TOPCAT),
**Snow Radish Vacation** (Overflow, 2001), **妹でいこう！** (Overflow,
2002), **ぷれじゃ〜ボックス** (Overflow, 2001), **サマー・ラディッシュ・
バケーション！！** Ver1.1 (Summer Radish Vacation!!, Overflow, 2004),
**サマーラディッシュ２** (Summer Radish 2, Overflow, 2004),
**マジカル★ユニティー** (Overflow, 2003) and **ＬＯＳＴ－Ｍ** (Overflow,
2004).

* [Starting VNRevival](#starting-vnrevival)
* [The library](#the-library)
* [The main menu](#the-main-menu)
* [Playing](#playing)
* [Bookmarks and seasons](#bookmarks-and-seasons)
* [The map of Snow Radish Vacation](#the-map-of-snow-radish-vacation)
* [Uniforms, map and job of Summer Radish Vacation!!](#uniforms-map-and-job-of-summer-radish-vacation)
* [Uniforms and maps of Summer Radish 2](#uniforms-and-maps-of-summer-radish-2)
* [The quiz and the typing game](#the-quiz-and-the-typing-game)
* [The quiz of マジカル★ユニティー](#the-quiz-of-マジカルユニティー)
* [The hero's name](#the-heros-name)
* [Translations](#translations)
* [Saving and loading](#saving-and-loading)
* [The history](#the-history)
* [Extras](#extras)
* [Settings](#settings)
* [Fonts](#fonts)
* [MIDI music](#midi-music)
* [Where VNRevival keeps your files](#where-vnrevival-keeps-your-files)
* [Problems](#problems)

## Starting VNRevival

Download the package for your system from the project's releases and
open it:

* **Windows** (`…-windows-x64.zip`): extract the whole folder anywhere
  and open `VNRevival.exe`. Keep the `fonts` and `soundfonts` folders
  next to it. If
  Windows SmartScreen warns about an unknown program, click *More info*
  and *Run anyway*.
* **macOS** (`…-macos.dmg`, for Intel and Apple Silicon Macs, macOS 11
  or newer): open the disk image and drag **VNRevival** to
  *Applications*. The app is not notarised by Apple, so the first time
  macOS refuses to open it: open it, then go to *System Settings →
  Privacy & Security* and click *Open Anyway* (on older versions,
  right-click the app and choose *Open*).
* **Linux** (`…-linux-x64.AppImage`): make it executable
  (`chmod +x VNRevival-*.AppImage`, or the file's properties) and open
  it. The `.tar.gz` holds the same program as a plain folder: extract it
  and run `vnrevival`, keeping the `fonts` and `soundfonts` folders next
  to it.

VNRevival opens on the [library](#the-library). From a terminal,
`vnrevival run "<game folder>"` goes straight to one game (it is added
to the library too), and `vnrevival --help` lists the other options. If you build VNRevival
yourself, `cargo run --release` does the same; the
[README](../README.md) explains how to build it.

The window can be resized and the picture keeps its shape. **Alt+Enter**
switches between a window and full screen.

## The library

The library shows the games you have added, the last played first, each
with a picture from the game and when you last played it. A game
added before VNRevival could show its picture gets it the next time the
library opens.

* **Add game…** opens a folder browser. Go to the folder where the game
  is installed: for Pure Mail, the one with `PMAIL.EXE`, `OF_ADV2.INI`
  and the `PACK` folder; for Large PonPon, the one with `MAIN.EXE`,
  `MAINSYS.INI` and the `PACK` folder; for 果てしなく青い, the one with
  `AO_VO.exe`, `AO_VO.TSD` and the `DATA*.TCD` files; for Snow Radish
  Vacation, the one with `OF_ADV3.EXE`, `OF_ADV3.INI` and the `PACK`
  folder; for 妹でいこう！, the one with `MainSystem.exe`, `GAME.INI` and
  the `pack` and `module` folders; for ぷれじゃ〜ボックス, the one with
  `pleasure.exe`, `OF_ADV21.INI` and the `pack` folder; for サマー・
  ラディッシュ・バケーション！！, the one with `SummerRadish.exe`,
  `PROPERTY.CNF` and the `PACK` and `module` folders; for サマーラディッシュ２,
  the one with `SummerRadish2.exe`, `SRadish2.conf` and the `PACK` and
  `module` folders; for ＬＯＳＴ－Ｍ, the one with `Lost-M.exe`,
  `Lost-M.conf` and the `PACK` and `module` folders. When VNRevival
  recognises it, the game's name appears at the bottom; click **Use this folder**. The drives are listed
  on the left (Windows); `..` goes up one folder.
* Click a game to play it.
* The **×** on a game takes it out of the library. Its files and your
  saves are not touched.
* **About** shows VNRevival's version, author, license and website.
* **Settings** opens the [settings](#settings); **Quit** closes
  VNRevival.

## The main menu

Every game opens on VNRevival's main menu:

* **New game** starts from the beginning.
* **Load** continues a saved game.
* **Extras**: the CG gallery, the music room and scene replay.
* **Settings**.
* **Change game** goes back to the library.
* **About**: VNRevival's version, author, license and website.
* **Quit**.

If you prefer the game's own title screen, set *System → At start* to
the game's title. Its buttons then work as in the original: "Load"
appears once there is a save and opens VNRevival's load screen, and
"Extra" appears once the original would show it (or with *Unlock this
game's extras*) and opens the game's own extras menu. Its 回想 MODE
shows the scenes by heroine, twelve a page, with a tab for each (Page Up
and Page Down change tab); at the end of a scene you come back to it,
and *Scene list* in the pause menu leaves one early. Its CG MODE shows
the pictures the same way, with how many of each one's versions you
have seen; pick one to see them, clicking or pressing a key for the
next. Its MUSIC MODE plays any track: click a title to pick it and
again to play it, or use the player (Up and Down pick, Enter plays and
pauses, Space stops, Tab turns repeat on and off). Escape or a right click goes back, as in the original. The title has several styles,
one per heroine: the game shows the one of the last ending you saw, and
the arrows in the bottom right corner (or Left and Right) change it.
You can pick the first style, the game's own and those of the heroines
whose ending you have seen, or all of them with *Unlock this game's
extras*.

With the game's own title, *Main menu* in the pause menu goes back to
that title, and the title's own Exit goes back to the library (so does
*Change game* in the pause menu). In Large PonPon おまけ, which appears
once you have finished the game (or with *Unlock this game's extras*),
leads to the game's own CG, music and H modes. The CG mode shows the
pictures twenty a page (click one to see it full screen, click again for
the next version of it; 自動再生 shows them all, four seconds each, until
a click); the music mode plays the track you pick; the H mode replays
the scenes (at the end of one you come back to the list; *Scene list*
in the pause menu leaves it early). VNRevival's extras, in its menu,
list the same pictures, tracks and scenes. Snow Radish Vacation's title has no
extras button in the original: open the pause menu over it and choose
*Extras*.

妹でいこう！'s own title starts, as the original, with the Overflow logo
(a click shortens it) and the cover; a click on the cover shows the
menu. つづきから opens VNRevival's load screen once there is a save,
おぷしょん the game's own option screen, and おたのしみ, which appears once you
have finished the game (or with *Unlock this game's extras*), leads to
the game's own CG, sound and recollection modes. The CG mode shows the
pictures twelve a page (click one to see it full screen, click again to
go back); the sound mode plays the track you pick with ▶ and stops it
with ■; the recollection mode has a button for each heroine whose ending
you have seen, and replays her scenes (at the end of one you come back
to it; *Scene list* in the pause menu leaves it early). EXIT, a right
click or Escape goes back to the title. VNRevival's extras, in its menu,
list the same pictures, tracks and scenes. After the staff roll the
game goes back to the logo.

サマー・ラディッシュ・バケーション！！'s own title starts as the original's:
a warning the very first time, then the logo, said by the heroine of the
last ending you reached. START asks for the hero's name and the uniform
and starts the game; LOAD, once there is a save, opens VNRevival's load
screen, and CONFIG its settings. Once you have reached an ending, a
button leads to a second page with the original's own CG, sound and
replay modes. A right click leaves a picture of the CG mode.

サマーラディッシュ２'s title comes after a warning and the logo. START
starts the game with the uniform select; つづきから, once there is a save,
opens VNRevival's load screen, and CONFIG its settings. Once you have
reached an ending, the same page also has the original's CG, sound and
replay modes.

ＬＯＳＴ－Ｍ's title also comes after a warning and the logo. START asks
for the hero's name and starts the game; LOAD, once there is a save,
opens VNRevival's load screen, and CONFIG its settings. Once you have
reached an ending, the title also has the original's CG, replay and
sound modes and a button that plays the special movie.

ぷれじゃ〜ボックス has no title screen of its own: the game itself is a
menu. *New game* (or *At start* set to the game's title) starts it as
the original does, with the greeting of its two hosts, and then its
start menu: the quiz, the typing game, the Pure Mail side story, the
after-stories once they open, the staff room and the others. Each
part comes back to that menu.

## Playing

| Action | Mouse | Keyboard |
|---|---|---|
| Next message | left click | Enter or Space |
| Skip (hold) | | Ctrl |
| Auto mode on/off | pause menu; in Pure Mail also the » button on the message window | A |
| Hide the message window | middle button; in Pure Mail also the × button on the window | |
| Pause menu | right click | Escape |
| History | wheel up | Page Up |
| Save / load / settings | pause menu | F2 / F3 / F4 |

**Skipping** stops at text you have never read, in any playthrough,
unless *Reading → Skip unread text* is on.

**Auto mode** moves on by itself once a message is shown; "AUTO" appears
in the corner while it is on. How long it waits depends on the length of
the message and on *Reading → Auto mode speed*; it can also wait for the
voice to end. A choice always waits for you.

The **pause menu** has: back to the game, save, load, history, auto mode,
settings, extras (over the game's own title only), main menu, change
game and quit. In サマー・ラディッシュ・バケーション！！, サマーラディッシュ２ and
ＬＯＳＴ－Ｍ it also has the previous choice, which takes you back to the last choice
you made, after asking. Escape or a right click closes any screen.

In **果てしなく青い** the row of buttons under the message window works
as in the original: save, load, quick save, quick load, system (the
game's settings), jump to the next choice, skip, auto, history and hide
the window. Save, load and system open the original's screens; F2, F3,
F4 and the pause menu open VNRevival's. "Jump to the next choice"
(次の選択肢までジャンプ) asks first, and only works in scenes you have
already finished once.

In **妹でいこう！** the tabs above the message window work as in the
original: BACKLOG opens the original's backlog, SKIP turns skipping on and off,
AUTO MODE turns auto mode on and off, OPTION opens the game's own option
screen, and the round button at the top right hides the window until the
next click. The orb at the bottom right turns while the game waits for you.

The game's option screen sets the volumes, the text speed, the speed of
the transitions, the wait of auto mode and full screen; the same settings
change in VNRevival's *Settings*, and 詳細設定画面へ opens them. EXIT, a
right click or Escape goes back.

## Bookmarks and seasons

果てしなく青い is played in five seasons: the opening ceremony (始業式),
spring, summer, autumn and winter, and a sixth, the extra story, opens
once all five heroines' true endings have been seen. Each of the three
**bookmarks** (栞) on the original title is a separate play-through that
remembers what you decided in each season; when a season ends, you come
back to the **season select** and can go on to the next one or replay any
season the bookmark has reached. A bookmark turns blue once one of its
endings was a bad one, and pink for the expert clear (every true ending
with no bad one in between), which opens the extra story's last part.

**New game** in VNRevival's menu opens the season select of the
bookmark you used last; 戻る goes back to the menu, and so does the end
of winter. With *System → At start* set to the game's title, the
original title comes first: click a bookmark's 最初から to choose its
season, 続きから to load, or 初期化 to empty it (it asks first). Its
other buttons open the game's own extras and settings: 閲覧 the pictures
by part of the year (click one to see it full screen, click again to go
back), 回想 the scenes by heroine (at the end of one you come back to its
page; *Scene list* in the pause menu leaves it early), and 鑑賞 the music
room, with play, pause, stop, previous and next. A right click or Escape
goes back to the title. VNRevival's extras, in its menu, list the same
pictures, scenes and tracks. The
first time the original title is shown, the opening movie plays first,
as in the original; it is in the scene list of the extras too.

The game's own **settings** (システム設定: the cockpit's system button, or
設定 on the title) has the original's rows and sliders. What VNRevival
also has (full screen, volumes, text speed, auto mode, window opacity,
skipping unread text, waiting for the voice, a click stopping the voice)
is VNRevival's setting
itself: changing it on either screen changes both. Among the others is
the original's vertical writing (縦書き) for the side window.

## The map of Snow Radish Vacation

Snow Radish Vacation opens with the **uniform select** (PLEASE SELECT
UNIFORM): point at a uniform to see it and click to choose. Most of the
holiday is then spent on the **map**: it shows the day and the time,
where each heroine is and how close you are to her; click a place, or
move between places with the arrow keys and press Enter, to go there.
Each place lights up under the pointer, and the one you choose stays on
the screen while the scene starts.

With *System → At start* set to the game's title, the original title
comes first, with its own buttons: start, load (VNRevival's load
screen) and quit. Its look changes once you have finished the game,
as in the original. The opening, falling snow over the logo, plays
before it; it is also the first entry of the scene list.

## Uniforms, map and job of Summer Radish Vacation!!

サマー・ラディッシュ・バケーション！！ is a summer holiday working at a
diner by the sea. A new game opens with the **uniform select**: point at
one of the three uniforms (or move with the arrow keys) to see it, click
to see it whole, and click again to be asked whether it is the one; a
right click goes back to the three.

Each day goes through the **map**: by day the dormitory, the diner, the
station, the road and the beach; at night also the lobby and the
heroines' rooms. A heroine's face on a place shows that she is there. Click a place,
or move with the arrow keys and press Enter, to go there. On work days a
third map is the **shop**, where you pick the part of the diner to work
in; its picture shows for two seconds, or until you click.

The original's right-click menu is replaced by VNRevival's pause menu,
which has nearly the same entries. In a scene started from the
original's replay mode, it also has *Scene list*, which goes back to that
mode.

## Uniforms and maps of Summer Radish 2

A new game of サマーラディッシュ２ opens with the **uniform select**, as in
サマー・ラディッシュ・バケーション！！: point at one of the three uniforms (or
move with the arrow keys) and click it, then answer whether it is the
one.

Each day has four **maps**: morning, noon, evening and night, each with
the date and the time. A face on a place shows who is there; click a
place, or move with the arrow keys and press Enter, to go there. A place
with nobody asks whether to look around. In the office, the owner can
show the **affection chart**: what 空 feels for each girl.

The right-click menu is VNRevival's pause menu, as in サマー・ラディッシュ・
バケーション！！.

## The quiz and the typing game

ぷれじゃ〜ボックス's two games are played on the original's own screens.

**クイズDEぽんぽん** asks each question with a row of lamps for the
time left. Point at an answer and click it, or move with the arrow
keys and press Enter; the keys 1 to 4 pick the answer in that place.
Its options (level, continues, mode) are on its title, as in the
original.

**ピュアチャッター** is a typing game: type the reading of the word on
screen before the time runs out. Its options choose romaji or kana
input, the level and the continues; the lessons teach the keys a few
at a time. As in the original, the keys are read by their place on
a Japanese keyboard: romaji input works on any keyboard, and kana
input expects the kana printed on a Japanese one (with another
layout, press the key in the same place). Your system's input method
is not needed. Escape gives up the word, as in the original; while a
word is on screen the game takes every key, and the pause menu, auto
mode and history wait for it to end.

Both games' options start as the game's `OF_ADV21.INI` has them, and
VNRevival keeps your changes for the next time, as the original keeps
them in its INI.

## The quiz of マジカル★ユニティー

マジカル★ユニティー is a quiz game in five stages, played on the
original's screens. Each stage has a clock (240 seconds) shown at the
top with your lives (hearts). Its scenes play by themselves: each line
stays until its voice ends, and at least a second. In a battle the
enemy's stars are its hit points; each right answer takes one away.

Each question has its own clock (15 seconds, 10 against the last boss).
Point at an answer and click it, or light one with the arrow keys and
press Enter or Space. A wrong answer, or none in time, costs a life; a
battle won gives one back. When the stage clock runs out, a stage may
still be won: that changes the ending. With no lives left, the continue
screen offers to play the stage again.

The original saves nothing. In VNRevival you can save anywhere in a
stage: the save holds the stage as it began, so loading plays that
stage again from its start, with the same questions. The right-click
menu of the original is VNRevival's pause menu. As in the original, a
scene's text has no history and no auto mode; the text settings
(*Reading → Text size*, line spacing, outline, high contrast) apply to
it, and when the text no longer fits the original's box, or high
contrast is on, it is shown in a box of VNRevival's.


When a new game of Pure Mail starts, VNRevival asks for the hero's name,
as the original did:

* surname and given name, as they are written (緒方 圭 by default);
* their readings (おがた, ケイ);
* the handle he uses in the chat (Ａ，Ｗ).

Click a field, or move between fields with the arrow keys, and type. For
Japanese, use your system's input method (IME) as in any other program:
the text being composed is shown underlined and its candidate window
opens next to the field. Backspace deletes, Enter goes to the next
field, and **Start** (or Enter after the last field, or Escape) begins
the game. **Restore defaults** brings back the original names.

The voices say the hero's name only while both readings and the handle
are the original ones; with other names those lines are voiced without
it, as in the original game.

You can change the names later in *Settings → Game*. The change applies
from the next new game; a saved game keeps the names it was played with.

**Large PonPon** asks for the family and given name (伊能 歩 by
default) and their readings (いのう, あゆむ), and lists the original's
other options under them:

* *PonPon mode*: shows the PonPon versions of the event pictures, as the
  original's option of the same name (on by default);
* one picture option per heroine, as in the original;
* *Voice*: one switch per voiced character, and one for the other women,
  to hear only the voices you want.

As in the original, さつき's and キリシマ's switches show up once their
stories have begun.

There are more options than fit at once: the mouse wheel scrolls the
list, and the arrow keys move through it. They are in *Settings → Game*
as well.

**サマー・ラディッシュ・バケーション！！** asks for the family and given name
(間 瞬 by default) and their readings (はざま, しゅん), at the same point
as the original's dialog. The voices say the hero's name only while both
readings are the original ones. The names you typed last are offered
again at the next new game, as in the original. Unlike the original, you
can also change them during a game in *Settings → Game*: the hero is
called by the new names from then on, also in that game's saves.
**ＬＯＳＴ－Ｍ** asks the same way after START, for 遠野 周平 (とおの,
しゅうへい); once the names are changed, the voices use the original's
takes without his name. サマーラディッシュ２ does not ask for a name.

## Translations

VNRevival can show a game's text in another language from a
**translation mod**: a folder with the translated text, made with
[VNTools-rs](https://github.com/Yamato6/VNTools-rs). The game's files
are never changed, and the voices, pictures and music stay the same.

**Installing one.** Put the mod's folder in the game's mods folder:
`mods/<game>/` inside the folder where VNRevival keeps your files (see
[below](#where-vnrevival-keeps-your-files)); for Pure Mail that is
`mods/adv2-pure-mail/`. *Settings → Game* shows the exact path under the
*Translation* row.

**Choosing it.** In *Settings → Game* (or on the screen that asks for the
hero's name at a new game), click *Translation*, or use the left and
right arrow keys, to go through the installed translations and
*Original (Japanese)*. The change shows from the next line of text, and
is kept for the next time you play.

Text the translation does not cover yet is shown in Japanese. Text
already on screen, and the history of a saved game, stay in the language
they were shown in until the game moves on.

A translation can also give the hero's default names in its language
(for example Ogata Kei instead of 緒方 圭). If you never changed the
names, choosing it renames the hero; names you typed yourself are kept.
The readings are always the Japanese ones, because the voices say them.

**Making one.** A mod is a folder with a `mod.json` and the PO files:

```
mods/adv2-pure-mail/my-translation/
  mod.json
  text/          (or the .po files next to mod.json)
    start.po
    pmail.po
    …
```

`mod.json` describes it; only `name` is required:

```json
{
  "name": "Español",
  "language": "es",
  "author": "Your name",
  "version": "1.0",
  "description": "Spanish translation.",
  "names": {
    "surname": "Ogata",
    "given": "Kei",
    "handle": "A,W",
    "cousin": "Ayumu",
    "chat_users": ["Alice", "NEM", "Kitsune", "Inamoto", "Yen2",
                   "Tsukasa", "Izumi", "GON", "Mocchi", "Patra",
                   "Kaze", "Metal"]
  }
}
```

`names` is optional, and each name in it too: `surname`, `given` and
`handle` are the hero's default names, `cousin` is EVE's cousin (歩), and
`chat_users` are the other chat handles in this order: ありす, ＮＥＭ,
キツネ, 稲本店長, ￥２, ツカサ, 和泉, ＧＯＮ, もっちー, ぱとら, 風, めたる (an
empty string keeps the original).

The PO files come from VNTools-rs:

```
vntools adv2 text export "<game>/PACK/SCRIPT.DAT" --output text --lang es
```

Translate them with any PO editor (Poedit, Lokalize, Weblate…), and
check them with `vntools adv2 text check "<game>/PACK/SCRIPT.DAT" text`.
The rules (placeholders such as `$N0`, line breaks) are in
[VNTools-rs's guide](https://github.com/Yamato6/VNTools-rs/tree/main/engines/overflow-adv2#translating).
Problems found while playing (a file that cannot be read, a text made
for another version of the game) are printed in the terminal; start
VNRevival from one to see them. Text with spaces wraps between words.

For **果てしなく青い** the mods folder is `mods/tcd3/`, and the PO files
come from its script pack:

```
vntools tcd3 text export "<game>/DATA2.TCD" --output text --lang es
vntools tcd3 text check "<game>/DATA2.TCD" text
```

They hold the messages, the characters' names (all in `init.po`) and the
choices. Ruby (`[reading,text]`), emphasis dots (`[text]`) and the game's
inline commands (`@CR`, `@FS(22)`…) are explained in
[VNTools-rs's guide](https://github.com/Yamato6/VNTools-rs/tree/main/engines/topcat-tcd3#translating).
Its `mod.json` needs no `names`: the names are translated in the PO
files.

For **Snow Radish Vacation** the mods folder is
`mods/adv3-snow-radish-vacation/`, and the PO files come from its
script pack:

```
vntools adv3 text export "<game>/PACK/SCRIPT.DAT" --output text --lang es
vntools adv3 text check "<game>/PACK/SCRIPT.DAT" text
```

They hold the messages, the speakers' names, the choices and the
titles of the sections, which are also the names of the scenes in the
extras. The translated text is shown as written: the original's inline
commands (such as `P` for the text size) only apply to Japanese text,
and text with spaces wraps between words. Here too `mod.json` needs no
`names`.

For **妹でいこう！** the mods folder is `mods/mainsystem/`, and the PO
files come from its script pack:

```
vntools mainsystem text export "<game>/pack/SCRIPT.cmp" --output text --lang es
vntools mainsystem text check "<game>/pack/SCRIPT.cmp" text
```

They hold the messages, the speakers' names and the choices. The main
characters' names are pictures in the original; a translated name is
written in their place.

For **ぷれじゃ〜ボックス** the mods folder is `mods/pbox/`, and the PO
files come from its script pack:

```
vntools adv2 text export "<game>/pack/SCRIPT.DAT" --output text --lang es
vntools adv2 text check "<game>/pack/SCRIPT.DAT" text
```

They hold the messages, the speakers' names, the choices, the quiz's
questions and answers and the typing game's words. The translated text
is shown as written, without the original's inline commands, and wraps
between words. A word of the typing game written as `<漢字:かな>` is
still shown as its kanji and typed as its reading; a word in Latin
letters is typed letter by letter (an accented letter as its plain
letter). In `mod.json`, `names` can give the hero's `surname` and
`given` name (古谷 奨), and under `pure_mail` the names of the Pure
Mail side story, as for Pure Mail above.

For **サマー・ラディッシュ・バケーション！！** the mods folder is
`mods/summer-radish/`, and the PO files come from its script pack:

```
vntools mainsystem text export "<game>/PACK/SCRIPT.cmp" --output text --lang es
vntools mainsystem text check "<game>/PACK/SCRIPT.cmp" text
```

They hold the messages and the choices; the speakers' names are
pictures. The hero's names are written in the messages as `*0` (surname)
and `*1` (given name): keep them where the name goes. In `mod.json`,
`names` can give the hero's `surname` and `given` name; they are shown in
place of the default ones, and the voices still say his name.

For **サマーラディッシュ２** the mods folder is `mods/summer-radish2/`. The
same commands export its text: given `SCRIPT.cmp`, they also read the
game's update packs (`SCRIPT000.cmp`), whose scripts are the ones it
plays. The speakers' names are pictures, and there are no hero's names.

For **ＬＯＳＴ－Ｍ** the mods folder is `mods/lost-m/`. The same
commands export its text, update packs included. As in サマー・
ラディッシュ・バケーション！！ the hero's names are written `*0` and `*1`,
and `names` in `mod.json` can give them.

For **マジカル★ユニティー** the mods folder is `mods/magical-unity/`. Given
the game's folder, the same commands write `data.po` (the questions and
answers) and `m-unity.po` (the lines of the stages' scenes):

```
vntools mainsystem text export "<game>" --output text --lang es
vntools mainsystem text check "<game>" text
```

## Saving and loading

Each game has **10 slots**. You can save whenever the game is waiting
for you: a message, a choice, a chat line or an open mail. Each slot
shows when it was saved, the chapter and the text on screen. Saving over
a slot replaces it. In games with a quick save button, the quick save is
at the top of the list when loading.

Saves made with the original program cannot be loaded, and VNRevival's
saves cannot be used by the original. The exceptions are サマー・
ラディッシュ・バケーション！！, サマーラディッシュ２ and ＬＯＳＴ－Ｍ: when the
game's folder
has saves of the original, the load screen has an *Original's saves*
button that lists them. They are only read; save in one of the slots to
keep your progress. Their pause menu also has *Previous choice*, which
goes back to the last choice you made after asking, and their quick save
button on the message window saves to the quick slot, which the load
list shows first.

ぷれじゃ〜ボックス can only be saved in its stories, as the original:
not on its menus, in the quiz or in the typing game. The side story's
title offers *Load* once there is a save, and opens VNRevival's load
screen.

果てしなく青い's own save and load screens show a notebook of ten pages of
ten rows per bookmark, and a row for the quick save. The first page of
the first bookmark holds VNRevival's ten slots, and the quick row its
quick save, so both menus see the same saves there; the other pages are
kept beside them.

## The history

The history lists the messages and chat lines of the current session,
with who said them. Scroll with the wheel, the arrow keys or Page Up and
Page Down; scrolling down past the end closes it. Lines with a voice
have a small mark: click them to hear the voice again. In サマー・
ラディッシュ・バケーション！！, サマーラディッシュ２ and ＬＯＳＴ－Ｍ the line
under the mouse has a button to go on from there: the game goes back to that line.

Pure Mail shows its own history, as the original does: the scene
darkened, the current message in the middle and the others around it
at half brightness, and a bar on the right. The bar's buttons go back a
page, back one message, forward one message, forward a page, and close
it. Click a message to bring it to the middle, and once more to hear
its voice again (Enter does the same for the message in the middle).
Hold the middle button and move the mouse up or down to scroll: the
further from where you pressed, the faster, and the pointer shows which
way it goes. Right click, Escape,
Backspace or Space close it. With high contrast on, the history is
VNRevival's.

Large PonPon also shows its own log: the scene darkened, the current
page in the middle and the ones before and after it above and below at
half brightness, and four arrows on the right (back three pages, back
one, forward one, forward three). The arrow keys and the wheel move
through it too (up and down one page, left and right three). A click
elsewhere, Enter or Space play the page's voice again; right click or
Escape close it. A page too large for it, or high contrast, opens
VNRevival's history instead.

果てしなく青い shows its own history too: one page of the message window
at a time, as it was shown, with the original's bar beside it (five
pages back, one back, one on, five on, close). Click a voiced message to
hear it again. The wheel down past the last page, or a right click,
closes it. With high contrast on, the history is VNRevival's.

Snow Radish Vacation shows its own history as well: the scene stays as
it was, the current message in the middle and the others above and
below it at half brightness, and a bar on the right (four back, one
back, the voice, one on, four on). Click a message to bring it to the
middle, and once more to hear its voice again (Enter does the same).
The wheel and the up and down arrows move one message, Page Up, Page
Down and the left and right arrows four; moving on one past the last, a
right click, Escape, Backspace or Space close it. Press the middle
button to scroll with the mouse: a mark shows where you pressed, and
moving the pointer above or below it scrolls that way, faster further
away. The next click or key stops scrolling. With high contrast on, the
history is VNRevival's.

妹でいこう！ shows its own backlog: the scene darkened, the current
message in the middle in its character's colour and the others above
and below it, and a bar on the right (half a page back, one back, the
voice, one on, half a page on, close). Click a message to bring it to
the middle and hear its voice, or press the voice button or Enter for
the one in the middle. The wheel and the up and down arrows move one
message, Page Up, Page Down and the left and right arrows half a page;
moving on past the last message closes it, and so do the close button,
a right click, Escape and Backspace. With high contrast on, the history
is VNRevival's.

ぷれじゃ〜ボックス shows its own history, laid out and used as Pure
Mail's above. It opens whenever a message or a choice waits for you,
also on the greeting and the menus' messages, where there is no saving.
With high contrast on, the history is VNRevival's.

## Extras

* **Gallery**: the pictures you have seen. Click one to see it full
  screen; when a picture has variants, click or use the arrow keys or
  the wheel to see the next one.
* **Music**: the tracks you have heard. Click one to play it.
* **Scenes**: replay a scene you have reached. At its end you come back
  to the list.

What you have not seen yet shows as "？". *System → Unlock this game's
extras* opens everything in the game that is open; each game keeps its
own choice. It only shows what is locked and writes nothing into the
game's records: turn it off and the extras, and the title's buttons,
are again as far as you have really played, including what you reached
while it was on. A change shows on the game's own title at once. Progress made with the original program counts too:
VNRevival reads its records the first time (for Pure Mail
`SAVE\SAVEFL99.SAV`, and the options picked at choices from
`SAVE\SAVESW99.SAV`; for Large PonPon the `SAVEDATA` folder; for
果てしなく青い `SAVE\SYSTEM.DAT`, with its bookmarks and the scenes you
finished, which the jump to the next choice runs through). 果てしなく青い's music
room opens, as in the original, once a bookmark has finished winter.
For Snow Radish Vacation VNRevival reads `SAVE\SAVEFL.SAV`,
`SAVE\SAVERD.SAV` (what you have read) and `SAVE\SAVESW.SAV` (the options
picked at choices). Its scene list holds the scenes the original
saved by itself into its own scene slots, plus the opening and the
ending; a scene opens once you have read its first message. The
original's gallery never recorded anything, so its pictures and music
fill in as you play in VNRevival. Large
PonPon's own copy of that folder already has everything unlocked, so its
extras are all open from the start. For 妹でいこう！ VNRevival reads
`SAVE\SYSTEM.BIN` and the `SAVE\*.BIT` files (what you have read); its
gallery, music room and scene list are the original's own, by heroine,
and the opening movie comes first in the scene list, open from the start.
The music room fills in as you hear the tracks in VNRevival, or all at
once when you have finished the game, as in the original. Some routes
only open after others: ユマ's, for instance, once 麻由夏's, 秋帆's,
春瑠's and 冬乃's endings have been seen.

For サマー・ラディッシュ・バケーション！！ VNRevival reads `SAVE\GLOBAL.DAT`
the first time and keeps its own copy in the same format, so what you
have read, the pictures you have seen and the endings you have reached in
the original count too. Its gallery, music room and scene list are the
original's own CG, sound and replay modes, with the same pictures,
tracks and scenes, which open in both at the same time; all the tracks
open together once you have reached an ending, as in the original. The
scenes are named as on the original's buttons, by heroine, and the
opening movie comes first in the list, open from the start.

サマーラディッシュ２ does the same with its own `SAVE\GLOBAL.DAT`: the
gallery, music room and scene list are its CG, sound and replay modes,
the scenes named by heroine, after the opening movie.
ＬＯＳＴ－Ｍ does the same with its `SAVE\GLOBAL.DAT`; its special
movie comes last in the scene list, once you have reached an ending.
As in the original, eight pictures of its CG mode are never shown by
the game, so that mode never fills.

For ぷれじゃ〜ボックス VNRevival reads `SAVE\SAVEFL99.SAV`, and, while
they belong to the same scripts (as the original checks), what you
have read (`SAVE\SAVERD99.SAV`) and picked at choices
(`SAVE\SAVESW99.SAV`). The original has no gallery or music room of
its own: VNRevival's gallery holds the wallpapers of its `OMAKE`
folder and the event pictures of its stories, and the music room its
tracks, as you see and hear them in VNRevival. VNRevival adds a scene
list as well: each episode of ピュアチャッター, each opponent of
クイズDEぽんぽん and each day of the side story that shows an event
picture, played from its start until the game goes on to the next
part. A scene opens once its picture is in the gallery, and replaying
it changes nothing in your progress.
Your wallpaper is never changed.

マジカル★ユニティー has no gallery or music room of its own. VNRevival's
gallery holds the pictures of the staff rolls (each ending's with its
variants), the music room the tracks you have heard, and the scene list
each ending's staff roll and each movie, as you reach them.

Large PonPon also remembers how many times you have finished the game:
some of キリシマ's scenes only happen once you have finished it at least
once. VNRevival takes that count from the original's automatic save
(`SAVEDATA99.DAT`), which already counts several playthroughs, and adds
yours to it.

## Settings

Settings (F4) apply to every game. Click a value, or select a row with
the arrow keys and change it with Left and Right; Page Up and Page Down
change tabs.

**System**

* *Language*: English, Spanish or Japanese, for VNRevival's own screens
  (the game's text is not translated).
* *Interface font*: the font of VNRevival's screens.
* *At start*: VNRevival's main menu or the game's own title screen.
* *Full screen*.
* *Upscaling*: how the game's picture is enlarged to the window. *Off*
  stretches it with the interface, as before. *Smooth* resizes it once,
  straight to the window's real size (Lanczos). *Sharp* does the same
  and then lightly sharpens edges (AMD CAS). Both help most on large
  screens. The game's text (messages, names, choices) and VNRevival's
  own screens are always drawn at the window's resolution, up to
  2560 × 1440, whichever filter is chosen.
* *Smooth movie blocks*: evens out the small steps along the block
  edges of the game's movies (seen in skies and other flat areas) and
  keeps real edges. Off by default.
* *Unlock this game's extras*: see [Extras](#extras). Shown only while
  a game is open; each game keeps its own choice.

**Sound**: master, music, sound effects and voices, and *Reduce hiss*:
lowers the hiss of the game's compressed sound where it is quiet (ends
of words, breaths, fades) and leaves louder passages as they are. Off by
default. Whatever the settings, sounds that are stopped or replaced fade
out in a few milliseconds instead of clicking, and loud moments are
limited instead of distorting.

**Text** (with a preview of the result)

* *Game text font*: the font of the game's messages, choices, the PC
  screens and the history.
* *Text size*: from 18 to 30 pixels (22 is the original size). The
  message window grows when larger text needs more room. In Pure Mail
  a message shows in the game's own frame while it fits there, and in
  a plain window otherwise (and with high contrast). The same goes for
  choices: each option in its own frame while it fits on one line.
  As in the original, an option you have picked in any playthrough
  shows in light blue, and lights up green under the pointer. Large
  PonPon does the same with its own window (the bottom of the scene
  darkened) and its choice rows, which light up blue when new and green
  when picked before. Snow Radish Vacation keeps its own window at any
  size: at the default size and spacing the text is the original's,
  larger text simply takes more pages, and its choice bars hold it.
* *Line spacing*.
* *Text edge*: none, a shadow (as the original) or a full outline.
* *High contrast*: white text on an opaque black window.
* *Window opacity*.

**Reading**

* *Text speed*: up to instant.
* *Auto mode speed*.
* *Auto mode waits for voices*.
* *Voices play on after a click*: going on to the next message lets the
  voice finish instead of cutting it; the next voice, or skipping, still
  stops it. Pure Mail and Pleasure Box always let it finish, as the
  originals do.
* *Skip unread text*.

**Game** appears for games with options of their own: for Pure Mail,
[the hero's name](#the-heros-name); for Large PonPon, the names and the
original's options (same section); for 妹でいこう！, the switches of the
original's option screen (pictures with the hair down, the manga
symbols, the music lowered under voices, no transitions while skipping,
and which characters are voiced; they start as the game's `GAME.INI`
has them) and the translation; for ぷれじゃ〜ボックス, the music (MIDI or
recorded; it starts as the game's `OF_ADV21.INI` has it, and tracks
with no MIDI version always play recorded) and the translation; for
サマー・ラディッシュ・バケーション！！, the hero's names, the switches of the
original's settings (which characters are voiced, and the pictures with
or without body hair, per heroine; they start as the game's `CONFIG.INI`
and the original's `SAVE\SMRADISH.INI` have them) and the translation;
for サマーラディッシュ２, the same switches (voices, and body hair for
りでる, さゆら and りん; from its `CONFIG.INI` and the original's
`SAVE\SummerRadish2.INI`) and the translation;
for ＬＯＳＴ－Ｍ, the hero's names, which of 芽衣子, 円, 操子 and 美沙子
are voiced, body hair for the last three (from its `CONFIG.INI` and
the original's `SAVE\LOAST-M.INI`) and the translation;
for 果てしなく青い and Snow Radish Vacation, the translation.

## Fonts

By default the screens and the game text use **Noto Sans JP**, a modern
font that is easy to read. You can choose among the Japanese fonts that
are installed: Noto Sans JP, Noto Serif JP, BIZ UDPGothic, BIZ
UDPMincho, Yu Gothic and Meiryo. **Original** uses the fonts the game was
made for (ＭＳ Ｐゴシック and ＭＳ Ｐ明朝) or the closest ones installed.
In サマー・ラディッシュ・バケーション！！ *Original* also gives each character
the original's font: the heroines speak in bold ＭＳ Ｐ明朝, the others in
ＭＳ Ｐゴシック. With any other font everyone uses that font, and the
heroines' lines stay bold. In サマーラディッシュ２ the bold ＭＳ Ｐ明朝 is for
りでる, さゆら, りん, 理香, 時, 初花おばさま and お母さん; in ＬＯＳＴ－Ｍ
for 芽衣子, 円, 操子 and 美沙子.

Noto Sans JP comes with VNRevival (in the `fonts` folder of the
download), so it is always there. The others can be installed for free:
Noto Serif JP from Google Fonts, or the `fonts-noto-cjk` package on
Linux; BIZ UDP fonts, Yu Gothic and Meiryo come with Windows. If the
chosen font is missing, the next available one is used.

## MIDI music

Some games keep their music as MIDI, which describes the notes but not
the sound of the instruments. VNRevival plays it with a SoundFont, a
bank of instrument sounds: **GeneralUser GS** by S. Christian Collins,
in the `soundfonts` folder of the download.

To hear the music with other instruments, put a General MIDI SoundFont
(an `.sf2` file) in the `soundfonts` folder of
[your files](#where-vnrevival-keeps-your-files) and restart VNRevival.
If there are several, the first one by name is used. Without any
SoundFont, the games play without MIDI music.

## Where VNRevival keeps your files

| System | Folder |
|---|---|
| Windows | `%APPDATA%\VNRevival` |
| macOS | `~/Library/Application Support/VNRevival` |
| Linux | `~/.local/share/vnrevival` |

In that folder:

* `settings.json`: your settings.
* `library.json` and `covers/`: the library.
* `saves/<game>/`: the saves of each game, plus what belongs to that game:
  VNRevival's settings for that game (`game-settings.json`: *Unlock this
  game's extras*), the names and the translation in use (`options.json`), what you have read (`read.json`), the music
  heard (`music.json`) and the records the extras use (`system.sav`).
  For 果てしなく青い, `system.json` holds the bookmarks, the settings of its
  own screen, what you have read and the extras, as the original's
  `SAVE\SYSTEM.DAT` does.
* `mods/<game>/`: the game's translations, one folder each (see
  [Translations](#translations)).
* `soundfonts/` (optional): a SoundFont of your own (see
  [MIDI music](#midi-music)).
* `lang/<code>.json` (optional): your own wording for an interface
  language (`en`, `es` or `ja`), as `{"key": "text"}` pairs.

The game's own folder is only read, never changed.

## Problems

**VNRevival shows an error and closes.** The message says what went
wrong (for example a game folder that cannot be read). To see the
warnings VNRevival writes while it runs, start it from a terminal.

**The folder browser does not recognise the game.** Make sure you are in
the folder that holds the game's program and data, not one above or
below it. For Pure Mail it must have `PMAIL.EXE`, `OF_ADV2.INI` and
`PACK\SCRIPT.DAT`; for Large PonPon, `MAINSYS.INI` and
`PACK\SCRIPT.DAT`; for 果てしなく青い, `AO_VO.exe`, `AO_VO.TSD` and the
`DATA*.TCD` files it lists; for Snow Radish Vacation, `OF_ADV3.EXE` or
`OF_ADV3.INI` and `PACK\SCRIPT.DAT`; for 妹でいこう！, `MainSystem.exe`
and `pack\SCRIPT.cmp`; for ぷれじゃ〜ボックス, `OF_ADV21.INI` and
`pack\SCRIPT.DAT`; for サマー・ラディッシュ・バケーション！！, `PROPERTY.CNF`
and `module\SCRIPT.mod`; for サマーラディッシュ２, `SRadish2.conf`,
`module\SCRIPT.mod` and `module\SummerRadish2.sdll`; for ＬＯＳＴ－Ｍ,
`Lost-M.conf` and `module\SCRIPT.mod`.

**There is no sound.** VNRevival still runs without a sound device. Check
the volumes in *Settings → Sound* and that the system has an output
device.

**The text looks different from the original.** Set *Game text font* to
*Original* and the text edge to *Shadow*.

**Typing Japanese does not work.** Switch your input method to Japanese
before clicking the field, or while it is selected. The input method is
only active while a field is selected, so it does not take the game's
keys.
