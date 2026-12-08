//! The title (`Vm_Frame` state `0x11`, `0x408d80`): the three save books
//! (`SHIORI`), the season select (`KISETU`) and the confirmation that
//! empties a book (`KAKUNIN_SHOKIKA`). Positions and pictures are the
//! tables the function reads (`0x458ee4`–`0x459788`, see `FORMATS.md`).
//!
//! Every button is a picture shown only under the pointer (`0x300`); the
//! books show their bookmark, play time and the heroines finished
//! (`0x407590`); the season rows describe what the book decided so far.

use vnr_core::ui::Surface;
use vnr_core::{Canvas, Color, Font, TextStyle};

use crate::assets::Assets;
use crate::system::{BOOKS, SystemData};

/// A hit box: x, y, width, height.
type Rect = (i32, i32, u32, u32);

/// Top left of each book.
pub const BOOK_AT: [(i32, i32); BOOKS] = [(8, 71), (145, 247), (247, 422)];

/// A book's buttons, from its corner: 最初から, 続きから, 初期化.
const BOOK_BUTTONS: [(&str, Rect); 3] = [
    ("GD\\SYS\\SHIORI_SAISHO", (72, 52, 188, 23)),
    ("GD\\SYS\\SHIORI_TUDUKI", (72, 76, 188, 23)),
    ("GD\\SYS\\SHIORI_SHOKIKA", (72, 100, 188, 23)),
];

/// The other buttons: CG, memories, music, settings, quit.
const EXTRA_BUTTONS: [(&str, Rect); 5] = [
    ("GD\\SYS\\SHIORI_ETURAN", (636, 16, 146, 30)),
    ("GD\\SYS\\SHIORI_KAISOU", (636, 64, 146, 30)),
    ("GD\\SYS\\SHIORI_KANSYOU", (636, 112, 146, 30)),
    ("GD\\SYS\\SHIORI_CONFIG", (15, 480, 146, 30)),
    ("GD\\SYS\\SHIORI_GAMEEND", (15, 528, 146, 30)),
];

/// The title's item of the music room, closed before winter is finished.
const MUSIC_ITEM: usize = 11;

/// Bookmarks by [`SystemData::mark`], then book.
const MARKS: [&str; 3] = ["WHITE", "BLUE", "PINK"];

/// Play time digits from the book's corner (`0x458ff0`): hours (three),
/// `HH`, minutes (two), `MM`.
const TIME_AT: [(i32, i32); 7] = [
    (362, 114),
    (373, 114),
    (384, 114),
    (397, 114),
    (436, 114),
    (447, 114),
    (460, 114),
];

/// The heroines' marks and where they go (`0x458fa0`).
const HEROINES: [(&str, (i32, i32)); 5] = [
    ("AMANE", (295, 30)),
    ("YUKA", (347, 30)),
    ("AI", (399, 30)),
    ("ASUNA", (320, 72)),
    ("FUMINO", (374, 72)),
];

/// Rows of the season select (`0x459048`): back, then the six seasons.
const SEASON_ROWS: [Rect; 7] = [
    (636, 16, 147, 31),
    (70, 68, 690, 82),
    (70, 164, 690, 82),
    (70, 260, 690, 82),
    (70, 356, 690, 82),
    (70, 452, 690, 82),
    (70, 548, 690, 82),
];

const SEASON_NAMES: [&str; 7] = ["MODORU", "SAISHO", "HARU", "NATU", "AKI", "FUYU", "OMAKE"];

/// What the season rows say (`0x4591e8`), chosen by the book's flags.
const SEASON_TEXTS: [&str; 16] = [
    "春休みを終えた俺達は、安曇学園の園庭で始業式が始まるのを\n待っていた。",
    "始業式の日、俺は初めて文乃ちゃんが遊んでいる様子を側で\n見ることが出来た。",
    "安曇学園では毎年春になると、『健足会』という催しを行う。\n内容はただの遠足で、同行する顔触れも殆ど毎年同じなのだが……。",
    "夏休みに入る直前、悠夏が突然『海に行こう』と言いだした。\n仕事で忙しいという雨音ちゃんも、悠夏に押し切られて旅行に\n来る事となり……。",
    "夏休みに入る直前、悠夏が突然『海に行こう』と言いだした。\n皆で迎える最後の夏休み。その想い出を作るために、\n親の目を離れて俺達だけで旅をする。",
    "健足会の時、俺と明日菜ちゃんは文乃ちゃんに案内されてある\n場所に行った。そこで現実とかけ離れた不思議な体験を強いられた\n俺達は……。",
    "夏の暖かさは過ぎ去り、徐々に世界は落ち着きを見せ始める。\n現実はもっと酷かった。雨音ちゃんをとりまく環境は日を追うにつれて\n荒み始め、絶望がその顔を見せ始めていた。",
    "堂島の穂村神社に対する姿勢は、既に明らかになっていた。\n連日の嫌がらせに、さすがの悠夏もため息をつく数が多くなる。\nその様子を横で見ることしか出来ないのは、何より辛かった。",
    "もはや藍ちゃんは、以前の彼女ではなくなっていた。\nそれまでの彼女のように屈託無く笑う事は殆ど無くなり、\n彼女は常に孤独という影を背負うようになった。",
    "文乃ちゃんに近づくにつれ、俺の心は様々な傷を負うこととなった。\n生まれてからずっと独りだった彼女にとって、\n『生きる』という言葉はいったいどんな意味を持つのだろう？",
    "実の所、明日菜ちゃんは誰よりも遙かに、寂しがりやだったのだろう。\nだからこそ常に本を持ち、その中に入り込んで周りを見ようとしなかった。",
    "雨音ちゃんは堂島の家に行くのを止め、家でゆっくりと休んでいた。\nいくらか心の方も良くなり始めていて、俺の顔を見て笑みを浮かべる様に\nなってきている。",
    "俺と悠夏は週に何度か、辻夫おじさんの所を尋ねる為に隣町へ通っていた。\nおじさんの容態は一進一退で、微妙な所を彷徨い続けていて、\nまだどうなるか先は見えない。",
    "あの日以来、俺は彼女の姿を見つけることが出来ないままでいた。\nそればかりか明日菜ちゃんの姿まで見えなくなり、そこまで来てようやく\n村の人達は何かが起こり始めている事に気付くようになった。",
    "景色が色あせていくと共に、文乃ちゃんの存在はまるで幻だったかの様に\n俺の心の中に深く刻み込まれていく。",
    "過ぎ行く日々の中で、俺は自分の無力さを切々と感じながらも、\n文乃ちゃんを追う事を忘れなかった。\nそれだけが全ての始発点であり、終着点であったから。",
];

/// Where the description of season row `i` (1–5) starts (`0x459118`).
fn text_at(row: usize) -> (i32, i32) {
    (146, 96 + 96 * (row as i32 - 1))
}

/// The confirmation's picture and its two buttons.
const CONFIRM_AT: (i32, i32) = (0x128, 0xf6);
const CONFIRM_BUTTONS: [(&str, (i32, i32), Rect); 2] = [
    ("GD\\SYS\\KAKUNIN_YES_ON", (313, 315), (313, 315, 82, 25)),
    ("GD\\SYS\\KAKUNIN_NO_ON", (407, 315), (405, 315, 82, 25)),
];

/// The description of season row `row` (1–5) of `book`: which one depends
/// on the season flags the book has kept (`0x408d80` state 200).
pub fn season_text(data: &SystemData, book: usize, row: usize) -> &'static str {
    let z = |i: usize| data.book_flag(book, i - 1);
    let n = match row {
        1 => 0,
        2 => {
            if z(1) {
                1
            } else {
                2
            }
        }
        3 => {
            if z(2) {
                3
            } else if z(3) || z(4) {
                4
            } else {
                5
            }
        }
        4 => {
            if z(5) {
                6
            } else if z(6) {
                7
            } else if z(7) {
                8
            } else if z(8) {
                9
            } else {
                10
            }
        }
        _ => {
            if z(9) || z(10) || z(11) {
                11
            } else if z(12) || z(13) || z(14) {
                12
            } else if z(15) || z(16) {
                13
            } else if z(17) || z(18) {
                14
            } else {
                15
            }
        }
    };
    SEASON_TEXTS[n]
}

/// Which page of the title shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Books,
    /// Empty `book`?
    Confirm {
        book: usize,
    },
    Seasons,
}

/// What the player asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Play `season` (1–6) of `book`.
    Start {
        book: usize,
        season: usize,
    },
    /// The load screen, for `book`.
    Load {
        book: usize,
    },
    /// Empty `book` (confirmed).
    Reset {
        book: usize,
    },
    /// 0 CG, 1 memories, 2 music.
    Extras(usize),
    Config,
    Quit,
    /// Back from the season select when there is no title behind it
    /// (VNRevival's own menu started the game).
    Menu,
}

/// What the player did this frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Input {
    pub pointer: Option<(i32, i32)>,
    pub click: bool,
    pub back: bool,
    pub confirm: bool,
    /// −1 up, 1 down.
    pub dir: i32,
}

/// One button.
struct Button {
    picture: &'static str,
    at: (i32, i32),
    hit: Rect,
    enabled: bool,
}

fn contains((x, y, w, h): Rect, (px, py): (i32, i32)) -> bool {
    px >= x && py >= y && px < x + w as i32 && py < y + h as i32
}

/// The title.
#[derive(Debug, Clone)]
pub struct Title {
    pub page: Page,
    pub book: usize,
    pub hover: Option<usize>,
    /// Whether the books page is behind the season select (the game's own
    /// title); without it, back goes to VNRevival's menu.
    pub books: bool,
}

impl Title {
    pub fn books(book: usize) -> Self {
        Self {
            page: Page::Books,
            book,
            hover: None,
            books: true,
        }
    }

    pub fn seasons(book: usize, books: bool) -> Self {
        Self {
            page: Page::Seasons,
            book,
            hover: None,
            books,
        }
    }

    fn buttons(&self, data: &SystemData) -> Vec<Button> {
        match self.page {
            Page::Books => {
                let mut out = Vec::with_capacity(14);
                for (bx, by) in BOOK_AT {
                    for (picture, (x, y, w, h)) in BOOK_BUTTONS {
                        out.push(Button {
                            picture,
                            at: (bx + x, by + y),
                            hit: (bx + x, by + y, w, h),
                            enabled: true,
                        });
                    }
                }
                for (i, (picture, hit)) in EXTRA_BUTTONS.into_iter().enumerate() {
                    out.push(Button {
                        picture,
                        at: (hit.0, hit.1),
                        hit,
                        enabled: !(i + 9 == MUSIC_ITEM && data.before_winter()),
                    });
                }
                out
            }
            Page::Confirm { .. } => CONFIRM_BUTTONS
                .into_iter()
                .map(|(picture, at, hit)| Button {
                    picture,
                    at,
                    hit,
                    enabled: true,
                })
                .collect(),
            Page::Seasons => (0..=data.seasons(self.book))
                .map(|i| Button {
                    picture: hover_picture(i),
                    at: (SEASON_ROWS[i].0, SEASON_ROWS[i].1),
                    hit: SEASON_ROWS[i],
                    enabled: true,
                })
                .collect(),
        }
    }

    /// Takes the player's input; returns what they chose.
    pub fn input(&mut self, data: &SystemData, input: Input) -> Option<Action> {
        let buttons = self.buttons(data);
        if let Some(p) = input.pointer {
            self.hover = buttons.iter().position(|b| b.enabled && contains(b.hit, p));
        }
        if input.dir != 0 && !buttons.is_empty() {
            let n = buttons.len() as i32;
            let mut at = self
                .hover
                .map_or(if input.dir > 0 { -1 } else { n }, |h| h as i32);
            for _ in 0..n {
                at = (at + input.dir).rem_euclid(n);
                if buttons[at as usize].enabled {
                    break;
                }
            }
            self.hover = Some(at as usize);
        }
        if input.back {
            return self.back();
        }
        let chosen = if input.click {
            input
                .pointer
                .and_then(|p| buttons.iter().position(|b| b.enabled && contains(b.hit, p)))
        } else if input.confirm {
            self.hover
        } else {
            None
        }?;
        match self.page {
            Page::Books => match chosen {
                0..=8 => {
                    let book = chosen / 3;
                    self.book = book;
                    match chosen % 3 {
                        0 => {
                            self.page = Page::Seasons;
                            self.hover = None;
                            None
                        }
                        1 => Some(Action::Load { book }),
                        _ => {
                            self.page = Page::Confirm { book };
                            self.hover = Some(1);
                            None
                        }
                    }
                }
                9..=11 => Some(Action::Extras(chosen - 9)),
                12 => Some(Action::Config),
                _ => Some(Action::Quit),
            },
            Page::Confirm { book } => {
                self.page = Page::Books;
                self.hover = Some(book * 3 + 2);
                (chosen == 0).then_some(Action::Reset { book })
            }
            Page::Seasons => match chosen {
                0 => self.back(),
                season => Some(Action::Start {
                    book: self.book,
                    season,
                }),
            },
        }
    }

    fn back(&mut self) -> Option<Action> {
        match self.page {
            Page::Books => None,
            Page::Confirm { book } => {
                self.page = Page::Books;
                self.hover = Some(book * 3 + 2);
                None
            }
            Page::Seasons if self.books => {
                self.page = Page::Books;
                self.hover = Some(self.book * 3);
                None
            }
            Page::Seasons => Some(Action::Menu),
        }
    }

    /// Draws the pictures of the page.
    pub fn draw(&self, canvas: &mut Canvas, assets: &mut Assets, data: &SystemData) {
        let mut put = |canvas: &mut Canvas, name: &str, (x, y): (i32, i32)| {
            if let Some(sprite) = assets.picture(name) {
                canvas.draw(&sprite, x, y, 255);
            }
        };
        canvas.clear(Color::BLACK);
        match self.page {
            Page::Books | Page::Confirm { .. } => {
                let base = if data.before_winter() {
                    "GD\\SYS\\SHIORI_BASE2"
                } else {
                    "GD\\SYS\\SHIORI_BASE"
                };
                put(canvas, base, (0, 0));
                for (book, at) in BOOK_AT.into_iter().enumerate() {
                    draw_book(canvas, &mut put, data, book, at);
                }
                if let Page::Confirm { .. } = self.page {
                    put(canvas, "GD\\SYS\\KAKUNIN_SHOKIKA_BASE", CONFIRM_AT);
                }
            }
            Page::Seasons => {
                put(canvas, "GD\\SYS\\KISETU_BASE", (0, 0));
                for i in 1..=data.seasons(self.book) {
                    let name = format!("GD\\SYS\\KISETU_{}_0", SEASON_NAMES[i]);
                    put(canvas, &name, (SEASON_ROWS[i].0, SEASON_ROWS[i].1));
                }
            }
        }
        if let Some(b) = self
            .hover
            .and_then(|h| self.buttons(data).into_iter().nth(h))
        {
            put(canvas, b.picture, b.at);
        }
    }

    /// Draws the season descriptions.
    pub fn draw_text(&self, surface: &mut Surface, font: &mut Font, data: &SystemData) {
        if self.page != Page::Seasons {
            return;
        }
        let style = TextStyle::plain(18.0, Color::WHITE);
        for row in 1..=data.seasons(self.book).min(5) {
            let (x, y) = text_at(row);
            for (i, line) in season_text(data, self.book, row).lines().enumerate() {
                surface.text(font, x as f32, (y + 22 * i as i32) as f32, line, style);
            }
        }
    }
}

fn hover_picture(row: usize) -> &'static str {
    [
        "GD\\SYS\\KISETU_MODORU_1",
        "GD\\SYS\\KISETU_SAISHO_1",
        "GD\\SYS\\KISETU_HARU_1",
        "GD\\SYS\\KISETU_NATU_1",
        "GD\\SYS\\KISETU_AKI_1",
        "GD\\SYS\\KISETU_FUYU_1",
        "GD\\SYS\\KISETU_OMAKE_1",
    ][row]
}

/// A book: its bookmark, play time and heroines (`0x407590`).
fn draw_book(
    canvas: &mut Canvas,
    put: &mut impl FnMut(&mut Canvas, &str, (i32, i32)),
    data: &SystemData,
    book: usize,
    (bx, by): (i32, i32),
) {
    let mark = MARKS[(data.mark(book) as usize).min(2)];
    put(
        canvas,
        &format!("GD\\SYS\\SHIORI_{mark}0{}", book + 1),
        (bx, by),
    );
    let minutes = data.play_ms(book) / 60_000;
    let (hours, minutes) = (minutes / 60, minutes % 60);
    let at = |i: usize| (bx + TIME_AT[i].0, by + TIME_AT[i].1);
    let digit = |d: u32| format!("GD\\SYS\\SHIORI_DEGIT{:02}", d.min(9));
    if hours >= 100 {
        put(canvas, &digit(hours / 100), at(0));
    }
    if hours >= 10 {
        put(canvas, &digit(hours / 10 % 10), at(1));
    }
    put(canvas, &digit(hours % 10), at(2));
    put(canvas, "GD\\SYS\\SHIORI_HH", at(3));
    if minutes >= 10 {
        put(canvas, &digit(minutes / 10), at(4));
    }
    put(canvas, &digit(minutes % 10), at(5));
    put(canvas, "GD\\SYS\\SHIORI_MM", at(6));
    let bits = data.heroines(book);
    for (k, (name, (x, y))) in HEROINES.into_iter().enumerate() {
        let v = bits >> (2 * k);
        if v & 1 != 0 {
            put(
                canvas,
                &format!("GD\\SYS\\SHIORI_{name}_1"),
                (bx + x, by + y),
            );
        }
        if v & 2 != 0 {
            put(
                canvas,
                &format!("GD\\SYS\\SHIORI_{name}_0"),
                (bx + x, by + y),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_book_offers_the_start_only() {
        let data = SystemData::default();
        let mut title = Title::books(0);
        let click = |p| Input {
            pointer: Some(p),
            click: true,
            ..Input::default()
        };
        // 最初から of the second book.
        assert_eq!(title.input(&data, click((145 + 80, 247 + 60))), None);
        assert_eq!(title.page, Page::Seasons);
        assert_eq!(title.book, 1);
        // Spring is not open yet.
        assert_eq!(title.input(&data, click((100, 200))), None);
        assert_eq!(
            title.input(&data, click((100, 100))),
            Some(Action::Start { book: 1, season: 1 })
        );
        // Back, then the music room is closed before winter.
        title.input(
            &data,
            Input {
                back: true,
                ..Input::default()
            },
        );
        assert_eq!(title.page, Page::Books);
        assert_eq!(title.input(&data, click((700, 120))), None);
        assert_eq!(
            title.input(&data, click((700, 20))),
            Some(Action::Extras(0))
        );
        assert_eq!(season_text(&data, 0, 4), SEASON_TEXTS[10]);
    }

    #[test]
    fn emptying_a_book_asks_first() {
        let data = SystemData::default();
        let mut title = Title::books(0);
        let click = |p| Input {
            pointer: Some(p),
            click: true,
            ..Input::default()
        };
        assert_eq!(title.input(&data, click((8 + 80, 71 + 105))), None);
        assert_eq!(title.page, Page::Confirm { book: 0 });
        assert_eq!(
            title.input(&data, click((320, 320))),
            Some(Action::Reset { book: 0 })
        );
        assert_eq!(title.page, Page::Books);
    }
}
