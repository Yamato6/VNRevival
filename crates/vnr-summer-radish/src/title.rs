//! The title menu, as `EASYTITLE.INI` describes it for `EasyTitle.sdll`.
//!
//! Each page is a picture with a column of buttons cut from one sheet
//! (`EasyTitle_Load` `0x10002ec0`): the plain button where `AREA` says,
//! the lit one right next to it. A button with a `FLAG` is left out until
//! that variable is set, and the column closes up around those that are
//! there.
//!
//! The mouse lights the button under it once it has moved four pixels or
//! more, so it does not take the light from the keys, which go around the
//! column (`EasyTitle_Run` `0x100024b0`).

use overflow_mainsystem::ini::Profile;
use vnr_core::{Canvas, Sprite};
use vnr_mainsystem::message::cut;

use crate::assets::Assets;

/// Every page comes and goes with a cross-fade this long
/// (`EasyTitle_ShowPage` `0x10002120`).
pub const FADE_MS: u32 = 500;
/// The mouse has moved from this many pixels on.
const MOVED: i32 = 4;

/// `left,top,width,height`; the fifth number of the file is not a size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Area {
    fn read(ini: &Profile, section: &str, key: &str) -> Self {
        let mut n = (ini.get(section, key).unwrap_or_default().split(','))
            .map(|n| n.trim().parse().unwrap_or(0));
        let mut next = || n.next().unwrap_or(0);
        Self {
            x: next(),
            y: next(),
            w: next(),
            h: next(),
        }
    }

    fn contains(&self, (x, y): (i32, i32)) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// `ALIGN-X` and `ALIGN-Y` (table at `0x10012044`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    Center,
    Start,
    End,
    Absolute,
}

impl Align {
    fn read(ini: &Profile, section: &str, key: &str) -> Self {
        match ini.get(section, key).unwrap_or_default() {
            "TOP" | "LEFT" => Self::Start,
            "DOWN" | "RIGHT" => Self::End,
            "ABSOLUTE" => Self::Absolute,
            _ => Self::Center,
        }
    }
}

/// What picking a button does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// Turns to a page.
    Page(usize),
    Load,
    Config,
    Exit,
    /// Any other name is the answer to the script.
    Name(String),
}

impl Pick {
    fn new(name: &str) -> Self {
        match name {
            "LOAD" => Self::Load,
            "CONFIG" => Self::Config,
            "EXIT" => Self::Exit,
            _ => match name.strip_prefix("PAGE") {
                Some(n) => Self::Page(n.parse().unwrap_or(0)),
                None => Self::Name(name.to_string()),
            },
        }
    }
}

#[derive(Debug, Clone)]
struct Button {
    pick: Pick,
    /// Where it is drawn.
    x: i32,
    y: i32,
    click: Area,
    plain: Sprite,
    lit: Sprite,
}

#[derive(Debug, Clone)]
struct Page {
    base: String,
    buttons: Vec<Button>,
}

/// The menu on screen.
#[derive(Debug, Clone)]
pub struct Title {
    pages: Vec<Page>,
    page: usize,
    hover: Option<usize>,
    /// Where the mouse was when it last counted as moved.
    pointer: (i32, i32),
}

impl Title {
    /// Reads the menu of `ini`. `shown` says whether the button with a
    /// name and a `FLAG` is there (`EasyTitle_ChipEnabled` `0x100013d0`).
    pub fn load(
        ini: &Profile,
        assets: &mut Assets,
        shown: impl Fn(&str, &str) -> bool,
    ) -> Result<Self, String> {
        let sheet = ini.get("TOTAL", "TEXNAME").unwrap_or_default();
        let sheet = (assets.sprite(sheet)).ok_or_else(|| format!("no title buttons {sheet}"))?;
        let pages: Vec<Page> = (0..ini.int("TOTAL", "TITLEMAX", 0))
            .map(|i| Page::read(ini, &format!("TITLE{i:03}"), &sheet, &shown))
            .collect();
        if pages.is_empty() {
            return Err("the title menu has no pages".into());
        }
        Ok(Self {
            pages,
            page: 0,
            hover: None,
            pointer: (0, 0),
        })
    }

    /// Turns to page `page` with the mouse at `pointer`.
    pub fn turn(&mut self, page: usize, pointer: (i32, i32)) {
        self.page = page.min(self.pages.len() - 1);
        self.pointer = pointer;
        self.hover = self.at(pointer);
    }

    fn buttons(&self) -> &[Button] {
        &self.pages[self.page].buttons
    }

    fn at(&self, point: (i32, i32)) -> Option<usize> {
        self.buttons().iter().position(|b| b.click.contains(point))
    }

    /// The mouse is at `point`.
    pub fn point(&mut self, point: (i32, i32)) {
        let (dx, dy) = (point.0 - self.pointer.0, point.1 - self.pointer.1);
        if dx.abs() >= MOVED || dy.abs() >= MOVED {
            self.pointer = point;
            self.hover = self.at(point);
        }
    }

    /// The light goes one button down, or up if `d` is negative.
    pub fn step(&mut self, d: i32) {
        let n = self.buttons().len();
        self.hover = match self.hover {
            _ if n == 0 => None,
            Some(h) if d > 0 => Some((h + 1) % n),
            Some(h) => Some((h + n - 1) % n),
            None if d > 0 => Some(0),
            None => Some(n - 1),
        };
    }

    /// What a click at `point` picks: the lit button, if it is there.
    pub fn click(&mut self, point: (i32, i32)) -> Option<Pick> {
        self.point(point);
        (self.hover == self.at(point)).then(|| self.enter())?
    }

    /// What the lit button does.
    pub fn enter(&self) -> Option<Pick> {
        Some(self.buttons().get(self.hover?)?.pick.clone())
    }

    pub fn draw(&self, canvas: &mut Canvas, assets: &mut Assets) {
        let page = &self.pages[self.page];
        if let Some(base) = assets.sprite(&page.base) {
            canvas.draw(&base, 0, 0, 255);
        }
        for (i, b) in page.buttons.iter().enumerate() {
            let sprite = if self.hover == Some(i) {
                &b.lit
            } else {
                &b.plain
            };
            canvas.draw(sprite, b.x, b.y, 255);
        }
    }

    /// The buttons of the page and where they are.
    #[cfg(test)]
    pub fn places(&self) -> Vec<(Pick, i32, i32)> {
        (self.buttons().iter())
            .map(|b| (b.pick.clone(), b.x, b.y))
            .collect()
    }
}

impl Page {
    fn read(
        ini: &Profile,
        section: &str,
        sheet: &Sprite,
        shown: &impl Fn(&str, &str) -> bool,
    ) -> Self {
        let align_x = Align::read(ini, section, "ALIGN-X");
        let align_y = Align::read(ini, section, "ALIGN-Y");
        let area = Area::read(ini, section, "DRAWAREA");
        let chips: Vec<(String, i32)> = (0..ini.int(section, "CHIPMAX", 0))
            .map(|i| ini.int(section, &format!("CHIP{i:03}"), 0))
            .map(|n| format!("CHIP{n:03}"))
            .filter(|chip| {
                let text = |key: &str| ini.get(chip, key).unwrap_or_default();
                shown(text("NAME"), text("FLAG"))
            })
            .map(|chip| {
                let size = ini.int(&chip, "SIZE", 0);
                (chip, size)
            })
            .collect();
        let height: i32 = chips.iter().map(|(_, size)| size).sum();
        let mut top = match align_y {
            Align::Center => area.y + (area.h - height) / 2,
            Align::End => area.y + area.h - height,
            Align::Start | Align::Absolute => area.y,
        };
        let buttons = (chips.iter())
            .map(|(chip, size)| {
                let from = Area::read(ini, chip, "AREA");
                let draw = Area::read(ini, chip, "DRAWAREA");
                let click = Area::read(ini, chip, "CLICKAREA");
                let x = match align_x {
                    Align::Center => area.x + (area.w - draw.w) / 2,
                    Align::Start => area.x,
                    Align::End => area.x + area.w - draw.w,
                    Align::Absolute => draw.x,
                };
                let y = match align_y {
                    Align::Absolute => draw.y,
                    _ => top + (size - draw.h) / 2,
                };
                top += size;
                let part = |x: i32| {
                    let at = |n: i32| n.max(0) as u32;
                    cut(sheet, at(x), at(from.y), at(from.w), at(from.h))
                };
                Button {
                    pick: Pick::new(ini.get(chip, "NAME").unwrap_or_default()),
                    x,
                    y,
                    click: Area {
                        x: x + click.x,
                        y: y + click.y,
                        ..click
                    },
                    plain: part(from.x),
                    lit: part(from.x + from.w),
                }
            })
            .collect();
        Self {
            base: ini.get(section, "BASE").unwrap_or_default().to_string(),
            buttons,
        }
    }
}
