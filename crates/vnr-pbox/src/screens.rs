//! The game's own menus drawn with its pictures, as `pleasure.exe` builds
//! them.
//!
//! * **Start menu** (`sys 7b` with the variable at 0, `StartMenu`,
//!   `0x42a730`; pictures loaded by `0x42ad30`): `TITLB.crgb` with
//!   `HAKAT00`, `MAYOT02` and `TP10`, and eight entries, `TP01A` to
//!   `TP08A` (`TP01B` to `TP08B` under the pointer): 1 to 4 down the
//!   right, 5 to 8 down the left. Entry 4 (the after-story) is there only
//!   with flag `0x118`; otherwise `TP09B` takes its place and the menu has
//!   seven entries. Under the pointer an entry also fills the big screen
//!   (the bounds of `TITLB.char`) with its picture, `TP01C` to `TP07C`
//!   (8 has `TITLB.char`), under the two hosts; leaving the entries puts
//!   `TITLB.char` back. The menu comes in with a cross-fade (`0x413c00`
//!   kind 1, mode 0, speed 1).
//! * **Greeting menu** (`sys 7b` with the variable not 0, `0x42aef0`;
//!   pictures loaded by `0x42b1f0`): `TP11A` (1) and `TP12A` (2) over the
//!   screen as it is, `TP11B` and `TP12B` under the pointer.
//! * **Side-story title** (`sys d5`, `0x43fee0`; pictures loaded by
//!   `0x440280`): `PGT00.crgb` with 423 × 55 buttons at x 189, `PGT01`
//!   (start), `PGT02` (load) and `PGT03` (back), `PGT0nA` under the
//!   pointer. Load is there only when a save exists (`0x437c10`); the
//!   buttons stand 62 pixels apart from y 326 (three) or 357 (two). The
//!   hit areas are the buttons' rectangles (`0x4236e0`). No sounds. The
//!   first showing (`how` 0) comes in through pattern wipe `0x215`
//!   (kind 2, speed 2) and waits 500 ms; later ones cross-fade (1, 0, 1).
//! * **Staff room** (`sys 7a`, [`staff`]), the after-story's
//!   **switches** (`sys 7c`, [`switches`]) and the typing game's **menus**
//!   and lesson boards (`sys 96`, `9f`, [`pc`]), the quiz's title,
//!   opponents, continue question and options (`sys 54`–`57`, [`quiz`]),
//!   the typing game's VS and continue question (`sys 94`, `78`,
//!   [`typing`]) and its score sheets (`sys 9c`, `7d`, [`typing_score`]).
//!
//! The start and greeting menus: the hit map is the pictures' drawn
//! pixels (`0x423910`, the later entry winning); entering an entry plays
//! `SE005`. Up (or the wheel up) and Down move the pointer to the entry
//! before or after the last one under it, round the ends, with `SE005`; a
//! click or Enter takes the entry under the pointer, with `SE003`
//! (`SE004` for the start menu's quit). With the INI's `MouseMove` the
//! pointer starts on the first entry. Picking leaves the menu on the
//! screen until the script draws again; so do the other screens.

pub mod pc;
pub mod quiz;
pub mod quiz_round;
pub mod staff;
pub mod switches;
pub mod typing;
pub mod typing_options;
pub mod typing_round;
pub mod typing_score;
pub mod typing_tables;
pub mod typing_view;
pub mod typing_word;

use std::sync::Arc;

use vnr_adv2::assets::Assets;
use vnr_core::{Canvas, Sprite};

use crate::window::Piece;
use pc::PcMenu;
use quiz::QuizMenu;
use quiz_round::QuizRound;
use staff::StaffMenu;
use switches::SwitchMenu;
use typing::TypingScreen;
use typing_score::ScoreScreen;
use typing_word::WordScreen;

/// The screen's size.
const SCREEN: (usize, usize) = (800, 600);

/// Entering an entry, and the keys.
pub const SOUND_MOVE: &str = "SE005";
/// Picking an entry.
pub const SOUND_PICK: &str = "SE003";
/// Picking the start menu's quit.
pub const SOUND_QUIT: &str = "SE004";

/// The start menu's quit.
const QUIT: i32 = 8;
/// The flag that opens the start menu's after-story entry.
pub const AFTER_STORY_FLAG: u16 = 0x118;
/// The start menu's entry that needs [`AFTER_STORY_FLAG`].
const AFTER_STORY: i32 = 4;

/// The cross-fade most screens come in with (kind, mode, speed).
pub const FADE_IN: (i32, i32, i32) = (1, 0, 1);
/// The quick cross-fade inside a screen.
pub const QUICK_FADE: (i32, i32, i32) = (1, 0, 0);
/// The side-story title's first showing (`0x43fee0`).
pub const SIDE_TITLE_FIRST: (i32, i32, i32) = (2, 0x215, 2);
/// The wait after it (`0x43f770(500)`).
const SIDE_TITLE_WAIT_MS: u64 = 500;
/// The side-story title's buttons: left edge, size, distance between
/// them, top with three and with two.
const SIDE_X: i32 = 0xbd;
const SIDE_SIZE: (i32, i32) = (0x1a7, 0x37);
const SIDE_STEP: i32 = 0x3e;
const SIDE_TOP: (i32, i32) = (0x146, 0x165);

/// What a screen asks of the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Sound(&'static str),
    /// The screen looks different: draw it again.
    Redraw,
    /// The screen changed to a new picture that comes in through this
    /// transition (`0x413c00` kind, mode, speed); the screen waits for it
    /// before its next step.
    Fade((i32, i32, i32)),
    /// The screen is done; the answer for the script.
    Answer(i32),
    /// A battle voice of the quiz's opponent, of this kind
    /// (`quiz_round::VOICE_*`).
    Voice(u8),
    /// `PlayBgm(track, loop)` (`0x4067e0`).
    Music(i32),
    /// The typing game's word says itself.
    WordVoice,
}

/// One entry of a menu.
#[derive(Clone)]
struct Entry {
    value: i32,
    normal: Option<Piece>,
    hover: Option<Piece>,
    /// Index into [`PictureMenu::previews`].
    preview: Option<usize>,
}

/// The big screen of the start menu: its place and the picture of each
/// entry there.
#[derive(Clone)]
struct Previews {
    x: i32,
    y: i32,
    pictures: Vec<Arc<Sprite>>,
    /// The one shown with no entry under the pointer.
    rest: usize,
}

/// Which of the menus of pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Start,
    Greeting,
    SideTitle,
}

/// A menu of pictures.
#[derive(Clone)]
pub struct PictureMenu {
    kind: Kind,
    /// The whole screen at rest; without it the entries are drawn over
    /// the game's picture.
    base: Option<Canvas>,
    entries: Vec<Entry>,
    /// Index + 1 of the entry at each pixel, 0 for none.
    map: Vec<u8>,
    previews: Option<Previews>,
    /// The entry under the pointer.
    pub hover: Option<usize>,
    /// The last entry under the pointer (the keys move from it).
    last: Option<usize>,
    /// The picture on the big screen, once an entry changed it.
    preview: Option<usize>,
}

impl PictureMenu {
    /// The start menu; `after_story` opens entry 4.
    pub fn start_menu(assets: &mut Assets, after_story: bool) -> Self {
        let mut char = |name: &str| assets.picture(name, &["char"]);
        let hosts = [char("HAKAT00"), char("MAYOT02")];
        let stage = char("TP10");
        let locked = char("TP09B");
        let screen = char("TITLB");
        let shows: Vec<_> = (1..=7).map(|n| char(&format!("TP{n:02}C"))).collect();
        let mut entries = Vec::new();
        for value in 1..=8 {
            if value == AFTER_STORY && !after_story {
                continue;
            }
            entries.push(Entry {
                value,
                normal: char(&format!("TP{value:02}A")).and_then(|p| Piece::cut(&p, (0, 0))),
                hover: char(&format!("TP{value:02}B")).and_then(|p| Piece::cut(&p, (0, 0))),
                preview: Some(value as usize - 1),
            });
        }
        let background = assets.picture("TITLB", &["crgb"]);

        let mut base = Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32);
        if let Some(background) = &background {
            base.draw(background, 0, 0, 255);
        }
        // `0x413a50` keeps each entry's picture on the big screen as it
        // looks under the hosts.
        let previews = screen
            .as_ref()
            .and_then(|s| Piece::cut(s, (0, 0)))
            .map(|area| {
                let (w, h) = (area.sprite.width, area.sprite.height);
                let picture = |show: Option<&Arc<Sprite>>| {
                    let mut c = Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32);
                    if let Some(background) = &background {
                        c.draw(background, 0, 0, 255);
                    }
                    for layer in show.into_iter().chain(hosts.iter().flatten()) {
                        c.draw(layer, 0, 0, 255);
                    }
                    Arc::new(crop(&c, area.x, area.y, w, h))
                };
                let mut pictures: Vec<_> = shows.iter().map(|s| picture(s.as_ref())).collect();
                pictures.push(picture(screen.as_ref()));
                Previews {
                    x: area.x,
                    y: area.y,
                    rest: pictures.len() - 1,
                    pictures,
                }
            });
        for layer in hosts.iter().chain([&stage]).flatten() {
            base.draw(layer, 0, 0, 255);
        }
        if !after_story && let Some(locked) = &locked {
            base.draw(locked, 0, 0, 255);
        }
        for entry in &entries {
            if let Some(normal) = &entry.normal {
                normal.draw_on(&mut base);
            }
        }
        Self::new(Kind::Start, Some(base), entries, previews)
    }

    /// The two entries after the greeting.
    pub fn greeting(assets: &mut Assets) -> Self {
        let mut piece = |name: &str| Piece::load(assets, name, None);
        let entries = (1..=2)
            .map(|value| Entry {
                value,
                normal: piece(&format!("TP{:02}A", 10 + value)),
                hover: piece(&format!("TP{:02}B", 10 + value)),
                preview: None,
            })
            .collect();
        Self::new(Kind::Greeting, None, entries, None)
    }

    /// The side story's title; `saves` offers loading.
    pub fn side_title(assets: &mut Assets, saves: bool) -> Self {
        let (values, top): (&[i32], i32) = if saves {
            (&[1, 2, 3], SIDE_TOP.0)
        } else {
            (&[1, 3], SIDE_TOP.1)
        };
        let mut base = Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32);
        if let Some(background) = assets.picture("PGT00", &["crgb"]) {
            base.draw(&background, 0, 0, 255);
        }
        let mut button = |name: String, y: i32| {
            (assets.picture(&name, &["img"])).map(|sprite| Piece {
                sprite,
                x: SIDE_X,
                y,
            })
        };
        let entries: Vec<_> = (values.iter().enumerate())
            .map(|(i, &value)| {
                let y = top + i as i32 * SIDE_STEP;
                Entry {
                    value,
                    normal: button(format!("PGT{value:02}"), y),
                    hover: button(format!("PGT{value:02}A"), y),
                    preview: None,
                }
            })
            .collect();
        for entry in &entries {
            if let Some(normal) = &entry.normal {
                normal.draw_on(&mut base);
            }
        }
        let mut menu = Self::new(Kind::SideTitle, Some(base), entries, None);
        // The hit areas are the rectangles, drawn or not.
        menu.map.fill(0);
        for i in 0..values.len() {
            let y = top + i as i32 * SIDE_STEP;
            for row in y..y + SIDE_SIZE.1 {
                let start = row as usize * SCREEN.0 + SIDE_X as usize;
                menu.map[start..start + SIDE_SIZE.0 as usize].fill(i as u8 + 1);
            }
        }
        menu
    }

    fn new(
        kind: Kind,
        base: Option<Canvas>,
        entries: Vec<Entry>,
        previews: Option<Previews>,
    ) -> Self {
        let mut map = vec![0u8; SCREEN.0 * SCREEN.1];
        for (i, entry) in entries.iter().enumerate() {
            if let Some(piece) = &entry.normal {
                mark(&mut map, piece, i as u8 + 1);
            }
        }
        Self {
            kind,
            base,
            entries,
            map,
            previews,
            hover: None,
            last: None,
            preview: None,
        }
    }

    /// Whether this is the start menu.
    pub fn is_start_menu(&self) -> bool {
        self.kind == Kind::Start
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The value of entry `i`.
    pub fn value(&self, i: usize) -> i32 {
        self.entries[i].value
    }

    /// The centre of entry `i`'s picture, where the original puts the
    /// pointer (`0x427830` with the rectangle of `0x423ad0`).
    pub fn centre(&self, i: usize) -> Option<(i32, i32)> {
        let piece = self.entries.get(i)?.normal.as_ref()?;
        let (w, h) = (piece.sprite.width as i32, piece.sprite.height as i32);
        Some((piece.x + w / 2, piece.y + h / 2))
    }

    /// The entry at `(x, y)`.
    pub fn at(&self, x: i32, y: i32) -> Option<usize> {
        at(&self.map, x, y).map(|n| n - 1)
    }

    /// The pointer is at `(x, y)`; whether the entry under it changed to
    /// another entry (which sounds).
    pub fn point(&mut self, x: i32, y: i32) -> bool {
        self.set_hover(self.at(x, y))
    }

    /// Up (`-1`) or Down (`1`): the entry before or after the last one
    /// under the pointer, round the ends.
    pub fn step(&mut self, direction: i32) {
        let count = self.entries.len();
        if direction == 0 || count == 0 {
            return;
        }
        let next = match (self.last, direction < 0) {
            (None, true) | (Some(0), true) => count - 1,
            (Some(i), true) => i - 1,
            (Some(i), false) if i + 1 < count => i + 1,
            _ => 0,
        };
        self.set_hover(Some(next));
    }

    fn set_hover(&mut self, hover: Option<usize>) -> bool {
        if hover == self.hover {
            return false;
        }
        self.hover = hover;
        if let Some(i) = hover {
            self.last = Some(i);
        }
        if let Some(previews) = &self.previews {
            self.preview = Some(match hover {
                Some(i) => self.entries[i].preview.unwrap_or(previews.rest),
                None => previews.rest,
            });
        }
        hover.is_some()
    }

    /// The sound of entering an entry and of the keys.
    pub fn move_sound(&self) -> Option<&'static str> {
        (self.kind != Kind::SideTitle).then_some(SOUND_MOVE)
    }

    /// The sound of picking entry `i`.
    pub fn pick_sound(&self, i: usize) -> Option<&'static str> {
        match self.kind {
            Kind::SideTitle => None,
            Kind::Start if self.entries[i].value == QUIT => Some(SOUND_QUIT),
            _ => Some(SOUND_PICK),
        }
    }

    /// Draws the menu over the game's picture.
    pub fn draw(&self, canvas: &mut Canvas) {
        match &self.base {
            Some(base) => canvas.copy_rgba(0, 0, base.width(), base.height(), base.rgba()),
            None => {
                for entry in &self.entries {
                    if let Some(normal) = &entry.normal {
                        normal.draw_on(canvas);
                    }
                }
            }
        }
        if let (Some(previews), Some(i)) = (&self.previews, self.preview)
            && let Some(picture) = previews.pictures.get(i)
        {
            canvas.draw(picture, previews.x, previews.y, 255);
        }
        if let Some(i) = self.hover
            && let Some(hover) = &self.entries[i].hover
        {
            hover.draw_on(canvas);
        }
    }

    fn react_point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        let before = self.hover;
        let entered = self.point(x, y);
        let mut cues = Vec::new();
        if entered && let Some(sound) = self.move_sound() {
            cues.push(Cue::Sound(sound));
        }
        if self.hover != before {
            cues.push(Cue::Redraw);
        }
        cues
    }

    fn react_step(&mut self, direction: i32) -> Vec<Cue> {
        self.step(direction);
        let mut cues = vec![Cue::Redraw];
        cues.extend(self.move_sound().map(Cue::Sound));
        cues
    }

    fn react_pick(&mut self, at: Option<(i32, i32)>) -> Vec<Cue> {
        let picked = match at {
            Some((x, y)) => self.at(x, y),
            None => self.hover,
        };
        let Some(i) = picked else {
            return Vec::new();
        };
        let mut cues: Vec<_> = self.pick_sound(i).map(Cue::Sound).into_iter().collect();
        cues.push(Cue::Answer(self.value(i)));
        cues
    }
}

impl std::fmt::Debug for PictureMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let values: Vec<i32> = self.entries.iter().map(|e| e.value).collect();
        (f.debug_struct("PictureMenu"))
            .field("kind", &self.kind)
            .field("values", &values)
            .field("hover", &self.hover)
            .field("preview", &self.preview)
            .finish()
    }
}

/// Two menus are the same when they offer the same entries and show the
/// same.
impl PartialEq for PictureMenu {
    fn eq(&self, other: &Self) -> bool {
        let values = |m: &Self| m.entries.iter().map(|e| e.value).collect::<Vec<_>>();
        self.kind == other.kind
            && self.hover == other.hover
            && self.preview == other.preview
            && values(self) == values(other)
    }
}

/// The screens of the game the session shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Kinds {
    Menu(PictureMenu),
    Staff(StaffMenu),
    Switches(SwitchMenu),
    Pc(PcMenu),
    Quiz(QuizMenu),
    Round(Box<QuizRound>),
    Typing(TypingScreen),
    Word(Box<WordScreen>),
    Score(ScoreScreen),
}

/// One of the game's screens, with the wait after it came in.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnScreen {
    pub kind: Kinds,
    /// How long input waits once the screen came in.
    hold_ms: u64,
    /// When input is taken, from the first tick.
    ready_at: Option<u64>,
    now: u64,
}

impl OwnScreen {
    pub fn new(kind: Kinds) -> Self {
        let hold_ms = match &kind {
            Kinds::Menu(m) if m.kind == Kind::SideTitle => SIDE_TITLE_WAIT_MS,
            _ => 0,
        };
        Self {
            kind,
            hold_ms,
            ready_at: None,
            now: 0,
        }
    }

    /// A screen whose input waits `hold_ms` once it came in.
    pub fn held(kind: Kinds, hold_ms: u64) -> Self {
        let mut screen = Self::new(kind);
        screen.hold_ms = hold_ms;
        screen
    }

    /// The side story's title: its first showing waits after coming in.
    pub fn side_title(menu: PictureMenu, first: bool) -> Self {
        let mut screen = Self::new(Kinds::Menu(menu));
        if !first {
            screen.hold_ms = 0;
        }
        screen
    }

    /// The menu of pictures, if it is one.
    pub fn menu(&self) -> Option<&PictureMenu> {
        match &self.kind {
            Kinds::Menu(m) => Some(m),
            _ => None,
        }
    }

    pub fn is_start_menu(&self) -> bool {
        self.menu().is_some_and(PictureMenu::is_start_menu)
    }

    /// Whether input waits: the screen still settles or plays its own
    /// steps.
    pub fn busy(&self) -> bool {
        self.ready_at.is_none_or(|at| self.now < at)
            || match &self.kind {
                Kinds::Menu(_)
                | Kinds::Pc(_)
                | Kinds::Quiz(_)
                | Kinds::Round(_)
                | Kinds::Typing(_)
                | Kinds::Word(_)
                | Kinds::Score(_) => false,
                Kinds::Staff(s) => s.busy(),
                Kinds::Switches(s) => s.busy(),
            }
    }

    /// The time is `now` (ms) and no transition runs.
    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        self.now = now;
        let ready = *self.ready_at.get_or_insert(now + self.hold_ms);
        if now < ready {
            return Vec::new();
        }
        match &mut self.kind {
            Kinds::Menu(_) => Vec::new(),
            Kinds::Staff(s) => s.tick(now),
            Kinds::Switches(s) => s.tick(now),
            Kinds::Pc(m) => m.tick(now),
            Kinds::Quiz(m) => m.tick(now),
            Kinds::Round(r) => r.tick(now),
            Kinds::Typing(t) => t.tick(now),
            Kinds::Word(w) => w.tick(now),
            Kinds::Score(s) => s.tick(),
        }
    }

    /// The pointer moved to `(x, y)`.
    pub fn point(&mut self, x: i32, y: i32) -> Vec<Cue> {
        match &mut self.kind {
            Kinds::Menu(m) => m.react_point(x, y),
            Kinds::Staff(s) => s.point(x, y),
            Kinds::Switches(s) => s.point(x, y),
            Kinds::Pc(m) => m.point(x, y),
            Kinds::Quiz(m) => m.point(x, y),
            Kinds::Round(r) => r.point(x, y),
            Kinds::Typing(t) => t.point(x, y),
            Kinds::Word(_) | Kinds::Score(_) => Vec::new(),
        }
    }

    /// Up (`-1`, or the wheel up) or Down (`1`).
    pub fn step(&mut self, direction: i32) -> Vec<Cue> {
        match &mut self.kind {
            Kinds::Menu(m) => m.react_step(direction),
            Kinds::Staff(s) => s.step(direction),
            Kinds::Switches(s) => s.step(direction),
            Kinds::Pc(m) => m.step(direction),
            Kinds::Quiz(m) => m.step(direction),
            Kinds::Round(r) => r.step(direction),
            Kinds::Typing(t) => t.step(direction),
            Kinds::Word(_) => Vec::new(),
            Kinds::Score(s) => s.leave(),
        }
    }

    /// Left (`-1`) or Right (`1`).
    pub fn side(&mut self, direction: i32) -> Vec<Cue> {
        match &mut self.kind {
            Kinds::Menu(_) => Vec::new(),
            Kinds::Staff(s) => s.side(direction),
            Kinds::Switches(s) => s.side(),
            Kinds::Pc(m) => m.other_key(),
            Kinds::Quiz(m) => m.side(direction),
            Kinds::Round(r) => r.side(direction),
            Kinds::Typing(t) => t.side(direction),
            Kinds::Word(_) => Vec::new(),
            Kinds::Score(s) => s.leave(),
        }
    }

    /// Escape.
    pub fn cancel(&mut self) -> Vec<Cue> {
        match &mut self.kind {
            Kinds::Staff(s) => s.cancel(),
            Kinds::Pc(m) => m.other_key(),
            Kinds::Round(r) => r.cancel(),
            Kinds::Score(s) => s.leave(),
            _ => Vec::new(),
        }
    }

    /// A click at `at`, or Enter (`None`) on the entry under the pointer.
    pub fn pick(&mut self, at: Option<(i32, i32)>) -> Vec<Cue> {
        match &mut self.kind {
            Kinds::Menu(m) => m.react_pick(at),
            Kinds::Staff(s) => s.pick(at),
            Kinds::Switches(s) => s.pick(at),
            Kinds::Pc(m) => m.pick(at),
            Kinds::Quiz(m) => m.pick(at),
            Kinds::Round(r) => r.pick(at),
            Kinds::Typing(t) => t.pick(at),
            Kinds::Word(_) => Vec::new(),
            Kinds::Score(s) => s.leave(),
        }
    }

    /// With the INI's `MouseMove`: the pointer starts on the screen's
    /// first entry (the staff room's selected category, the lesson
    /// board's current entry).
    pub fn pointer_to_first(&mut self) -> Vec<Cue> {
        match &mut self.kind {
            Kinds::Menu(m) if m.is_empty() => Vec::new(),
            Kinds::Menu(m) if m.kind == Kind::SideTitle => {
                m.step(1);
                vec![Cue::Redraw]
            }
            Kinds::Menu(m) => m.react_step(1),
            Kinds::Staff(s) => s.pointer_to_selected(),
            Kinds::Switches(s) => s.step(1),
            Kinds::Pc(m) => m.pointer_to_start(),
            Kinds::Quiz(m) => m.pointer_to_start(),
            // The question leaves the pointer where it is.
            Kinds::Round(_) => Vec::new(),
            Kinds::Typing(t) => t.pointer_to_start(),
            Kinds::Word(_) | Kinds::Score(_) => Vec::new(),
        }
    }

    /// Keys 1–4 (the quiz's answers).
    pub fn number(&mut self, n: usize) -> Vec<Cue> {
        match &mut self.kind {
            Kinds::Round(r) => r.number(n),
            _ => Vec::new(),
        }
    }

    /// A key of the typing game's key queue (`typing_round::key`'s
    /// codes).
    pub fn key(&mut self, code: u16) -> Vec<Cue> {
        match &mut self.kind {
            Kinds::Word(w) => w.key(self.now, code),
            _ => Vec::new(),
        }
    }

    /// The sound and voice channels play.
    pub fn hear(&mut self, sound: bool, voice: bool) {
        match &mut self.kind {
            Kinds::Round(r) => r.hear(sound, voice),
            Kinds::Word(w) => w.hear(sound, voice),
            _ => {}
        }
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        match &self.kind {
            Kinds::Menu(m) => m.draw(canvas),
            Kinds::Staff(s) => s.draw(canvas),
            Kinds::Switches(s) => s.draw(canvas),
            Kinds::Pc(m) => m.draw(canvas),
            Kinds::Quiz(m) => m.draw(canvas),
            Kinds::Round(r) => r.draw(canvas),
            Kinds::Typing(t) => t.draw(canvas),
            Kinds::Word(w) => w.draw(canvas),
            // Its text needs the font: the session draws it.
            Kinds::Score(_) => {}
        }
    }

    /// Where a click moves the screen on: the first entry, the staff
    /// room's first category, the switches' end, anywhere on the typing
    /// game's title.
    #[cfg(test)]
    pub fn onward(&self) -> Option<(i32, i32)> {
        match &self.kind {
            Kinds::Menu(m) => m.centre(0),
            Kinds::Staff(s) => s.centre(1),
            Kinds::Switches(s) => s.centre(switches::DONE),
            Kinds::Pc(m) if m.at_title() => Some((400, 300)),
            Kinds::Pc(m) => m.centre(0),
            Kinds::Quiz(m) => m.onward(),
            Kinds::Round(r) => r.pointer_at(1),
            Kinds::Typing(t) => t.onward(),
            Kinds::Word(_) => None,
            Kinds::Score(_) => Some((400, 300)),
        }
    }
}

/// The value of `map` at `(x, y)`, 0 meaning none.
fn at(map: &[u8], x: i32, y: i32) -> Option<usize> {
    if x < 0 || y < 0 || x >= SCREEN.0 as i32 || y >= SCREEN.1 as i32 {
        return None;
    }
    match map[y as usize * SCREEN.0 + x as usize] {
        0 => None,
        n => Some(usize::from(n)),
    }
}

/// Marks the drawn pixels of `piece` in `map` with `id`.
fn mark(map: &mut [u8], piece: &Piece, id: u8) {
    let s = &piece.sprite;
    for (i, px) in s.pixels.chunks_exact(4).enumerate() {
        if px[3] == 0 {
            continue;
        }
        let x = piece.x + (i % s.width as usize) as i32;
        let y = piece.y + (i / s.width as usize) as i32;
        if (0..SCREEN.0 as i32).contains(&x) && (0..SCREEN.1 as i32).contains(&y) {
            map[y as usize * SCREEN.0 + x as usize] = id;
        }
    }
}

/// The centre of `piece`'s rectangle (`0x423ad0`).
fn centre(piece: &Piece) -> (i32, i32) {
    let (w, h) = (piece.sprite.width as i32, piece.sprite.height as i32);
    (piece.x + w / 2, piece.y + h / 2)
}

/// A rectangle of `canvas`, opaque.
fn crop(canvas: &Canvas, x: i32, y: i32, w: u32, h: u32) -> Sprite {
    let stride = canvas.width() as usize * 4;
    let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
    for row in 0..h as usize {
        let start = (y as usize + row) * stride + x as usize * 4;
        pixels.extend_from_slice(&canvas.rgba()[start..start + w as usize * 4]);
    }
    for px in pixels.chunks_exact_mut(4) {
        px[3] = 255;
    }
    Sprite::from_rgba(w, h, pixels)
}

/// A full-screen picture on a canvas of the screen's size.
fn canvas_of(picture: Option<&Arc<Sprite>>) -> Canvas {
    let mut canvas = Canvas::new(SCREEN.0 as u32, SCREEN.1 as u32);
    if let Some(picture) = picture {
        canvas.draw(picture, 0, 0, 255);
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(kind: Kind, values: &[i32]) -> PictureMenu {
        let entries = values
            .iter()
            .map(|&value| Entry {
                value,
                normal: None,
                hover: None,
                preview: None,
            })
            .collect();
        PictureMenu::new(kind, None, entries, None)
    }

    #[test]
    fn keys_go_round_from_the_last_entry() {
        let mut m = menu(Kind::Start, &[1, 2, 3, 5, 6, 7, 8]);
        // Up with no entry before goes to the end, Down to the start.
        m.step(-1);
        assert_eq!(m.hover, Some(6));
        m.step(1);
        assert_eq!(m.hover, Some(0));
        m.step(-1);
        assert_eq!(m.hover, Some(6));
        // The pointer leaving keeps the last entry for the keys.
        m.point(-1, -1);
        assert_eq!(m.hover, None);
        m.step(-1);
        assert_eq!(m.hover, Some(5));
        assert_eq!(m.value(3), 5);
    }

    #[test]
    fn quit_has_its_own_sound() {
        let m = menu(Kind::Start, &[1, 8]);
        assert_eq!(m.pick_sound(0), Some(SOUND_PICK));
        assert_eq!(m.pick_sound(1), Some(SOUND_QUIT));
        let title = menu(Kind::SideTitle, &[1, 3]);
        assert_eq!((title.pick_sound(0), title.move_sound()), (None, None));
    }

    #[test]
    fn the_side_title_waits_after_its_first_showing() {
        let mut first = OwnScreen::side_title(menu(Kind::SideTitle, &[1, 3]), true);
        first.tick(1000);
        assert!(first.busy());
        first.tick(1000 + SIDE_TITLE_WAIT_MS);
        assert!(!first.busy());
        let mut later = OwnScreen::side_title(menu(Kind::SideTitle, &[1, 3]), false);
        later.tick(1000);
        assert!(!later.busy());
    }
}
