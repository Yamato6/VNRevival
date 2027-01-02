# Decisions

Settled choices for VNRevival. New ones get the next number.

**D1. No game data in the repository.** Packs, scripts, saves, movies and
codec DLLs stay out (`.gitignore`). VNRevival plays the user's own copy;
tests find each game through an environment variable (`ADV2_GAME_DIR`,
`LPP_GAME_DIR`, `TCD3_GAME_DIR`, `ADV3_GAME_DIR`, `MAINSYSTEM_GAME_DIR`,
`PBOX_GAME_DIR`, `SUMMER_RADISH_GAME_DIR`, `SUMMER_RADISH2_GAME_DIR`,
`MAGICAL_UNITY_GAME_DIR`) and are skipped when it is not set. CI has no game data.

**D2. Formats live in VNTools-rs, behaviour lives here.** File formats,
script parsing and text export are VNTools-rs crates; VNRevival depends on
them by git commit, so a change it needs is pushed there first and the lock
file is moved to that commit. A local checkout is used through a cargo
patch that is never committed.

**D3. Full parity with the original program.** Each backend implements
every command its scripts use, and each one is checked against the game's
own program (Ghidra), not inferred from how the scripts use it. Behaviour
guessed from script usage was wrong in Pure Mail until the engine was read.
Differences are deliberate and listed per game in DEVELOPING.md.

**D4. Each game shows its own screens, and VNRevival's are always there.**
The original title, window, history, saves and extras are drawn as the
game drew them, with its own art. VNRevival's library, pause menu, saves,
settings and extras stay available from any game (F2/F3/F4, the menu), and
a game can start from either title.

**D5. The original look is the default.** Text size, line spacing, outline
and window opacity are player settings whose defaults reproduce the
original pixel for pixel. When a setting makes the text no longer fit the
original window, or high contrast is on, VNRevival's own window is used.

**D6. Every ending is played by the tests.** Each backend has a test that
follows a published walkthrough (`tests/data/routes.txt`) to every ending,
plus an interface tour that takes screenshots (`VNR_SHOT_DIR`).

**D7. Translations are mods of PO files**, applied at load time
(`<user data>/mods/<game>/<mod>/mod.json` + PO files) and picked in
Settings → Game. The game's files are never rewritten. Mods that replace
pictures and sounds come later.

**D8. Pictures, sound and movies are shown as the game ships them.**
Optional filters only: upscaling (Off/Smooth/Sharp), reduce hiss in ADPCM
voices, deblock Indeo movies; the audio and movie filters are off by
default. No regenerated or redrawn assets.

**D9. MIDI music is synthesized with rustysynth** and the bundled
GeneralUser GS SoundFont; a player's own SoundFont can replace it.

**D10. The interface is drawn on the CPU at window size**, up to 1440p and
beyond. A frame must stay well under 16.7 ms at 1440p (`interface_timing`).

**D11. Settings that unlock content are per game.** "Unlock all extras" is
stored in the game's save folder, not globally.

**D12. Releases follow semantic versioning from 1.0.0.** A release is cut
after CI is green on `main`: bump the version, commit "Release X.Y.Z",
annotated tag `vX.Y.Z`, push; the release workflow builds a draft, which is
published with its notes as Latest. The website's download version is
updated with each release.

**D13. A build of an engine with its own function table gets its own
crate.** ぷれじゃ〜ボックス runs on build 201 of OverflowADV2: the same
bytecode as Pure Mail, but another function table and screens of its own.
`vnr-pbox` depends on `vnr-adv2` as a library (script machine,
transitions, characters, movies), as `vnr-adv3` does, instead of adding a
variant to Pure Mail's backend.

**D14. The build 201 engine stops with a request; its caller answers.**
`vnr_pbox::game::Engine` runs the scripts and keeps their state (variables,
flags, the quiz and typing tables). Wherever `pleasure.exe` waits for the
player or for time (a message, a choice, one of its own screens, a pause),
it stops with a `Request`, and `Game::answer` writes the answer into the
handler's variables. The interface and the headless walk tests drive the
same engine.

**D15. The build 201 engine keeps names, the interface decodes.** The
scene of `vnr_pbox::stage` holds picture names, positions and tints, and
sound leaves the engine as a queue of cues (`Engine::take_audio`); the
interface decodes, draws and plays them. The engine checks every name
against the packs when the script gives it, so a walk test finds a
missing file without drawing anything.

**D16. Until a game's own screens are done, the session stands in for
them.** ぷれじゃ〜ボックス's start menus and the minigames' title and
continue screens are shown as plain lists, and the rounds of the quiz and
the typing game are won at once, so the stories can be played before
the screens are ported. Each screen drops its stand-in when it is done.

**D17. Build 201 lays its text out with `vnr-adv3`'s text module.** The
markup parser and the line and page breaker of `pleasure.exe`
(`0x425a30`, `0x425560`, kinsoku tables included) are the ones of
`OF_ADV3.EXE`, so `vnr-pbox` uses `vnr_adv3::text` instead of a copy;
its windows, pictures and drawing stay in `vnr-pbox`.

**D18. The typing game reads keys by position, not text.** `pleasure.exe`
reads virtual-key codes and Shift and turns them into characters through a
JIS-layout table (`0x40ebf0`), for romaji and kana input alike. The shell
reports every key press as its physical position (the USB HID usage, as
SDL scancodes are) with the Shift state (`InputEvent::KeyPosition`), and
`vnr-pbox` maps the position to the JIS key and that through the
program's table. Text input is not used: an input method would swallow
the romaji keys, and text cannot tell the ろ and ￥ keys apart. The
conversion tables (romaji, kana, katakana to hiragana, voiced marks) are
program behaviour and live in the code, like the kinsoku tables; of the
opponents' remarks only the voice names are kept, since the program never
draws their text. While a word is on screen the game takes every input
(`Session::own_screen`): Escape gives the word up as in the original, and
the interface's shortcuts (pause, auto, history) wait for the word to end.

**D19. Pleasure Box's extras are VNRevival's.** `pleasure.exe` still holds
Pure Mail's CG and music modes (`sys d1`, `sys d0`), but no script calls
them and their pictures are not in the game's packs, so they are left out.
The gallery and music room of VNRevival's extras are filled instead: the
music is the table `sys 70` plays from, the gallery holds the wallpapers of
the extras folder (and the one the ending installs, `sys 1c`) and event
pictures chosen from the scripts. The original records none of this, so
what was seen and heard is VNRevival's own record. The desktop is never
touched, and the Pure Mail Checker (a separate mail-checking program) is
not part of the game.

**D20. Translated text in build 201 has no markup, and translated typing
words are typed letter by letter.** `pleasure.exe` reads every
single-byte character of a text as markup (as Snow Radish's engine does),
so a translation in Latin letters would draw nothing. A text a mod gives
is laid out without markup instead (`vnr_adv3::text::parse_plain`, words
kept whole, only `\n` breaks a line); the names a mod gives go in
full-width into the original's texts. A translated word of the typing
game is shown as written and typed letter by letter through the letters
lesson's table (an accented letter as its base letter, characters with no
key shown but not typed); `<shown:かな>` ruby is still typed as its
reading. The original has no such words: this is VNRevival's own rule.

**D21. Pleasure Box's scene list is VNRevival's, one scene per script.**
The original has no scene replay. A scene is a script that shows an event
picture (`usr 89`), played from its start with the flags as they are and
ended by its first `sys 10`; the scripts need no state set first (each
reaches its picture on its own, checked by a test). A scene opens once its
picture is in the gallery, so the two fill in together. A replay must not
change the player's progress: the flags are put back when it ends, the
flags are not written during it and it cannot be saved.

**D22. Large PonPon's wrapped lines are spread like the original's, on
VNRevival's own breaks.** Lines still break where VNRevival's font
reaches 656 px (the player's text size and font differ from the
original's GDI glyphs), but a line broken there is drawn as
`Msg_ShowPage` (`0x408000`) draws one: each glyph at the whole pixel
below a pen that moves by its width and an equal share of the room the
line leaves, so the line ends at 656 px. The last line of a paragraph
and of a page keep their natural spacing. VNRevival's larger box, used
when a page does not fit the original window, spreads the same way over
its own width.

**D23. A game's drop shadow falls where the original draws it.**
`TextStyle::shadow_offset` sets how far right and down the drop shadow
goes (one pixel each way unless the program says otherwise; Large
PonPon's `Config19` shadow is two right and one down). The edge setting
still decides whether there is a shadow, an outline or neither.

**D24. MainSystem with XML scripts gets its own crate.** サマー・
ラディッシュ・バケーション！！ runs on a later MainSystem: packs, pictures and
INI layout are those of 妹でいこう！, but the scripts are XML and the
functions, screens and saves are others. As with D13,
`vnr-summer-radish` uses `vnr-mainsystem` as a library for what they
share instead of adding a variant to it.

**D25. サマー・ラディッシュ・バケーション！！ saves are the original's recorded
steps.** `vm::Machine` stops with a request at every function a module
carries out (as in D14) and records the game as `SCRIPT.mod` does, in the
types of `xml_save`. A save is that list; loading runs the script again
from the last checkpoint with the recorded choices, showing nothing. A
checkpoint holds only the locals that changed since the one before, so
going back applies all of them in order.

**D26. サマー・ラディッシュ・バケーション！！ turns the page where the original
scrolls.** A text of more than four lines scrolls up by itself in the
original. Here it waits for a click and goes on on the next page, as in
the other backends, since larger text settings make many texts long; at
the default look only one of the 11 592 messages is.

**D27. サマー・ラディッシュ・バケーション！！ shows its window opaque and its
text without a shadow by default.** That is the original (compared pixel
by pixel with screenshots). The window opacity setting is taken in
proportion to its default, so it can only make the window lighter; the
"shadow" edge does nothing here, "outline" works as elsewhere. Text is
placed by the font's em box, so fonts with tall lines do not sit lower
than ＭＳ Ｐゴシック does.

**D28. サマー・ラディッシュ・バケーション！！'s opening movie fills the
screen, and its names are asked for by the interface.** The original
stretches the movie in full screen only; in a window it plays at 640 × 480
in a black frame. The names use the interface's options screen in place of
the Windows dialog, at the same point of a new game, and can be changed
later in Settings → Game, which the original does not allow.

**D29. サマー・ラディッシュ・バケーション！！ has its extras twice.** The
three screens of the original open from its title once an ending has been
reached, and the interface lists the same pictures, tracks and scenes. A
picture or scene opens in both with the same flag of the game; the tracks
open all together with the title's second page, since the original keeps
none of them locked. Tracks and scenes have the names written on the
original's buttons. The original's picture viewer can scroll a picture
larger than the screen, but the game has none, so that is left out.

**D30. サマー・ラディッシュ・バケーション！！ opens VNRevival's pause menu in
place of the original's right-click menu.** The original's is a plain
Windows menu with nearly the same entries. A scene picked in the game's own
replay mode has "Scene list" there (回想メニューに戻る), where the extras
are otherwise (`Session::in_scene`, `Session::leave_scene`), and its
history. The right button still leaves a picture of the CG mode or a
uniform being looked at, as in the original.

**D31. サマー・ラディッシュ・バケーション！！ keeps the original's file formats.**
VNRevival's `GLOBAL.DAT` (variables, messages read, choices taken) has the
original's format, and the first time it is copied from the original's
`SAVE` folder, which is never written. A save holds the recorded steps as
the bytes of a `LOCALnnnn.DAT`. The history is not saved: it is read again
from the steps, as the original does, so it also follows the language in
use. The original's own saved games are in a list of their own on the load
screen (`Session::original_saves`), with their titles and dates, and are only
read. Voice, hair and font of each character start from `CONFIG.INI` and `SAVE\SMRADISH.INI`; what the player
changes goes to `options.json`.

**D32. A name changed during サマー・ラディッシュ・バケーション！！ is changed in
the recorded steps too.** The original asks for the names only once.
Without this, a save made after changing them would bring the old name
back. A translation's own names (`names` in `mod.json`: `surname`,
`given`) only replace the default ones when shown, so the voices that say
the hero's name still play.

**D33. Going back is part of the interface.** A game that can go back
(`Session::can_choose_again`, `Session::can_resume`) has "Previous choice"
in the pause menu, in the slot of the extras, which are for the title
only, and "Go on from here" on each line of the history. Going back to a
choice asks first, as the original does; going on from a line, which the
original also asks about, does not, since it is a button of its own on the
line. The list of saves to load shows the quick save too, once there is
one, since not every game has a button to load it.

**D34. サマー・ラディッシュ・バケーション！！'s characters have their own font
only with the game's own fonts.** The heroines speak in bold ＭＳ Ｐ明朝, the
others in ＭＳ Ｐゴシック (`CHRnnnFontName`, `CHRnnnFontFlag`). With *Game
text font* on "Original" both are used, and bold widens each letter by 0.02 em,
measured in a screenshot. With any other font the player's choice is used for
everyone, and the heroines' lines keep the bold.

**D35. A game's own extras are kept beside VNRevival's.** Where the
original has its own gallery, scene replay or music room, the buttons
that open them in the original open them in VNRevival too, drawn as the
original draws them, and VNRevival's extras (its menu, the pause menu)
list the same things, as D29 does for サマー・ラディッシュ・バケーション！！.
A scene picked in the original's screens can be left from the pause menu
back to them, and *Unlock this game's extras* opens them as it opens
VNRevival's. 果てしなく青い、この空の下で… is the first to do so this way.

**D36. A game's records keep the original's layout, even when VNRevival
had them wrong.** Records kept across playthroughs (Pure Mail's
`system.sav`) use exactly the original's flags, so either program can
read the other's. When VNRevival's layout turns out to differ, it is
fixed, and VNRevival's own files are moved to the right layout once,
marked by a flag neither the program nor the scripts use (Pure Mail:
`0xFFF`, for the gallery variants that 1.3.0 counted from 1).

**D37. サマーラディッシュ２ is a second edition of `vnr-summer-radish`.**
Every module but the game's own (`SummerRadish2.sdll`) is Ver1.1's byte for
byte, so D24's crate plays it as a second backend (`summer-radish2`, with
its own saves and mods folders). An `Edition` value picks what differs: the
functions the game registers (an unknown one is reported once and skipped),
the uniform bases, and later the tables of its screens. Scripts are read
through the pack group of both games, so a patch pack's copy is the one
that runs.

**D38. A mouth moves with the voice of its own character.** The parts of
a picture carry the character they belong to, and the engine moves those
of who speaks (and of the characters `ADDVOICEANIMECHAR` adds for one
line), whatever slot holds the sprite. Ver1.1 always loads a character in
the slot of the same number, so the slot gave the same answer there;
Summer Radish 2 does not (さゆら, 2, stands in slot 3). The name plates
are a table per edition (`Edition::speakers`); plate 0 is the hero's, and
written with his name, only in Ver1.1 (in Summer Radish 2 it is りでる's).

**D39. The original's layout arithmetic is copied, its glyph metrics are
not.** Where the program places or blends something, VNRevival does the
same sums in the same integers: MainSystem's textures are mixed with 7-bit
alpha, each term truncated (`Canvas::draw_7bit`), choice plates are centred
by halves taken one at a time, and the right end of a plate is squeezed to
the left end's width, as `Select_Run` does. The width of a text is
VNRevival's own: GDI's hinted advances are not emulated, so glyphs, and
the plates sized by them, may sit a few pixels from the original's with
the game's own font.

**D40. Letting a voice play on after a click is one setting for every
game.** `keep_voice` (off by default, so the originals' cut stays) is
read by each backend where its original stops the voice on leaving a
message; a new voice and skipping still stop it. Pure Mail and Pleasure
Box never cut it on a click, so it changes nothing there. In 果てしなく青い
it is the original's setting 18, shown on both screens.

**D41. マジカル★ユニティー's saves and extras are VNRevival's.** The
original saves nothing and has no extras. VNRevival saves anywhere in a
stage, and the save holds what the stage began with (stage, lives, clear
bits, the drawn-question flags and `rand`'s state), so loading plays that
stage again from its start, with the same questions. The extras list
what was seen in any game: the staff roll's pictures (`GRAPHIC/EVT`, one
entry per ending with its two variants), the music, each ending's staff
roll and each movie, replayed alone over black (a boss movie centred, as
in its stage). The record is `extras.json` in the game's save folder.

**D42. MainSystem without scripts gets its own crate.** マジカル★ユニティー
runs on MainSystem's modules and packs, but its game is `M-UNITY.sdll`
alone: a state machine over stage tables, with no script machine, no
`MainSystem.exe` and no message window. As with D13 and D24,
`vnr-magical-unity` uses `vnr-mainsystem` as a library (packs, pictures,
`MANP` animations, wipes, movies) and keeps the flow (`Flow`, answered
one `Request` at a time, so the rules run headless in tests), the quiz
and the screens to itself. It adds only what the original has: no
history or auto mode, since its lines move on by themselves. The
player's text settings and sharp text apply to its scenes' lines (D5),
and sharp text to the quiz, whose layout stays the original's.

**D43. ＬＯＳＴ－Ｍ is a third edition of `vnr-summer-radish`.** Its modules
are Summer Radish 2's byte for byte, but for `MainSystem.dll` (the disc
check) and no game module at all, so the game runs on the stock screens
(title, CG, sound and replay modes, save and load, settings) that D24's
crate already plays. As with D37 it is its own backend (`lost-m`, with its
own saves and mods folders), told apart by its property file
(`Lost-M.conf`); the edition drops the functions of both Summer Radish
modules. A patch pack that does not open (its `VOICE000.cmp` is the
loader stub alone) is skipped, as the engine does.
