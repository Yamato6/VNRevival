//! One message on screen, from `text_show_entries` (`0x433505`) and the
//! text block it draws with (`FUN_00426e68`): the speaker's name at once,
//! a 100 ms pause, the text glyph by glyph, a click at each full page and
//! one at the end.

use vnr_core::Canvas;

use crate::ini::{Ini, Style};
use crate::window::{self, Button, Cell, Fonts, Look, Skin};

/// The pause before the text (`local_458` in `text_show_entries`).
pub const PAUSE_MS: u64 = 100;

/// Where a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The pause before the text.
    Pause,
    /// Glyphs appearing.
    Typing,
    /// A full page waits for a click (`FUN_00426acd(0)`).
    Page,
    /// The last page waits for a click.
    End,
    /// Clicked past the end: the window is cleared.
    Done,
}

/// What the player does this frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Input {
    /// A click or a key that moves the text on.
    pub advance: bool,
    /// Skipping (Ctrl) and allowed for this text.
    pub skip: bool,
    /// Auto mode decided the wait is over.
    pub auto: bool,
}

/// A message being shown.
pub struct Message {
    pub speaker: String,
    pub text: String,
    pub voice: Option<String>,
    /// Text mode (`sys 05`) and whether the text is a translation, to lay
    /// it out again.
    mode: i32,
    translated: bool,
    name: Vec<Cell>,
    pages: Vec<Vec<Cell>>,
    page: usize,
    shown: usize,
    reveal: f32,
    pub state: State,
    /// Milliseconds in the current state.
    pub elapsed: u64,
}

impl Message {
    /// Lays out `text` for text mode `mode` (`sys 05`). The speaker's name
    /// is drawn when the mode is not 1, in style 0. A `translated` text
    /// has no markup.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        fonts: &mut Fonts,
        ini: &Ini,
        look: &Look,
        mode: i32,
        speaker: &str,
        text: &str,
        translated: bool,
        voice: Option<String>,
    ) -> Self {
        let mut m = Self {
            speaker: speaker.to_string(),
            text: text.to_string(),
            voice,
            mode,
            translated,
            name: Vec::new(),
            pages: Vec::new(),
            page: 0,
            shown: 0,
            reveal: 0.0,
            state: State::Pause,
            elapsed: 0,
        };
        m.lay_out(fonts, ini, look);
        m
    }

    fn lay_out(&mut self, fonts: &mut Fonts, ini: &Ini, look: &Look) {
        let (name, top) = if self.mode != 1 {
            let plain = crate::text::literal(&self.speaker);
            let frame = look.name_frame();
            let (pages, end, _) =
                window::cells(fonts, &self.speaker, &ini.style(0), frame, plain, look);
            (pages.into_iter().next().unwrap_or_default(), end)
        } else {
            (Vec::new(), look.text_frame().top)
        };
        let style: Style = ini.style(Ini::style_index(self.mode));
        let frame = crate::text::Frame {
            top,
            ..look.text_frame()
        };
        let (pages, _, _) = window::cells(fonts, &self.text, &style, frame, self.translated, look);
        self.name = name;
        self.pages = pages;
    }

    /// Lays the text out again for new settings: the page it was on (or
    /// the last one), shown whole if it was.
    pub fn relayout(&mut self, fonts: &mut Fonts, ini: &Ini, look: &Look) {
        let whole = self.shown >= self.page_len();
        self.lay_out(fonts, ini, look);
        self.page = self.page.min(self.pages.len().saturating_sub(1));
        let total = self.page_len();
        self.shown = if whole { total } else { self.shown.min(total) };
        let last = self.page + 1 >= self.pages.len();
        match self.state {
            State::Page if last => self.state = State::End,
            State::End if !last => self.state = State::Page,
            _ => {}
        }
    }

    fn page_len(&self) -> usize {
        self.pages.get(self.page).map_or(0, Vec::len)
    }

    fn set(&mut self, state: State) {
        self.state = state;
        self.elapsed = 0;
    }

    /// Glyphs in the whole text (for auto mode's wait).
    pub fn len(&self) -> usize {
        self.pages.iter().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Advances by `ms` milliseconds. `cps` is the typing speed in glyphs
    /// per second, `None` for instant text.
    pub fn update(&mut self, input: Input, cps: Option<f32>, ms: u64) {
        self.elapsed += ms;
        match self.state {
            State::Pause => {
                if input.skip || self.elapsed >= PAUSE_MS {
                    self.set(State::Typing);
                    self.type_glyphs(input, cps, 0);
                }
            }
            State::Typing => self.type_glyphs(input, cps, ms),
            State::Page | State::End => {
                if input.advance || input.skip || input.auto {
                    if self.state == State::Page {
                        self.page += 1;
                        self.shown = 0;
                        self.reveal = 0.0;
                        self.set(State::Typing);
                        self.type_glyphs(Input::default(), cps, 0);
                    } else {
                        self.set(State::Done);
                    }
                }
            }
            State::Done => {}
        }
    }

    fn type_glyphs(&mut self, input: Input, cps: Option<f32>, ms: u64) {
        let total = self.page_len();
        match cps {
            _ if input.skip || input.advance => self.shown = total,
            None => self.shown = total,
            Some(cps) => {
                self.reveal += cps * ms as f32 / 1000.0;
                let whole = self.reveal.floor();
                self.reveal -= whole;
                self.shown = (self.shown + whole as usize).min(total);
            }
        }
        if self.shown >= total {
            let last = self.page + 1 >= self.pages.len();
            self.set(if last { State::End } else { State::Page });
            if input.skip {
                // Skipping does not stop at the waits either.
                self.update(input, cps, 0);
            }
        }
    }

    /// Draws the window, the name (first page only), the glyphs shown and,
    /// while waiting, the mark.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        fonts: &mut Fonts,
        skin: &Skin,
        auto: bool,
        hover: Option<Button>,
        look: &Look,
    ) {
        skin.draw(canvas, auto, hover);
        if self.state == State::Done {
            return;
        }
        if self.page == 0 {
            for c in &self.name {
                window::draw_cell(canvas, fonts, c, look);
            }
        }
        if let Some(page) = self.pages.get(self.page) {
            for c in &page[..self.shown.min(page.len())] {
                window::draw_cell(canvas, fonts, c, look);
            }
        }
        if matches!(self.state, State::Page | State::End) {
            skin.draw_mark(canvas, auto, self.elapsed);
        }
    }

    /// The text on the current page, for the slot list of a save.
    pub fn excerpt(&self) -> String {
        self.text.chars().take(40).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vnr_core::{FontChoice, FontFamily};

    fn fonts() -> Option<Fonts> {
        Some(Fonts {
            gothic: FontChoice::default().load(FontFamily::Gothic).ok()?,
            mincho: None,
        })
    }

    #[test]
    fn pauses_types_and_waits_for_each_page() {
        let Some(mut fonts) = fonts() else {
            eprintln!("no font, skipping");
            return;
        };
        let ini = Ini::default();
        let text = "あ".repeat(80);
        let look = Look::default();
        let mut m = Message::new(&mut fonts, &ini, &look, 2, "【神楽】", &text, false, None);
        let idle = Input::default();
        let click = Input {
            advance: true,
            ..idle
        };
        m.update(idle, Some(60.0), 50);
        assert_eq!(m.state, State::Pause);
        m.update(idle, Some(60.0), 60);
        assert_eq!(m.state, State::Typing);
        m.update(click, Some(60.0), 16);
        assert_eq!(m.state, State::Page, "a click shows the page at once");
        m.update(click, Some(60.0), 16);
        assert_eq!(m.state, State::Typing);
        m.update(idle, None, 16);
        assert_eq!(m.state, State::End);
        m.update(click, None, 16);
        assert_eq!(m.state, State::Done);
    }

    #[test]
    fn larger_text_takes_more_pages_and_keeps_the_place() {
        let Some(mut fonts) = fonts() else {
            return;
        };
        let ini = Ini::default();
        let text = "あ".repeat(80);
        let look = Look::default();
        let mut m = Message::new(&mut fonts, &ini, &look, 2, "【神楽】", &text, false, None);
        let click = Input {
            advance: true,
            ..Input::default()
        };
        m.update(click, None, 200);
        assert_eq!((m.page, m.state), (0, State::Page));
        let pages = m.pages.len();
        let big = Look {
            size: 38,
            gap: 16,
            ..look
        };
        m.relayout(&mut fonts, &ini, &big);
        assert!(m.pages.len() > pages, "{} pages", m.pages.len());
        assert_eq!((m.page, m.state), (0, State::Page));
        assert_eq!(m.shown, m.page_len(), "still shown whole");
        assert!(m.pages[0].iter().all(|c| c.size == 38));
        // Back to the original: one page fewer, the state follows.
        for _ in 0..m.pages.len() - 1 {
            m.update(click, None, 16);
        }
        assert_eq!(m.state, State::End);
        m.relayout(&mut fonts, &ini, &look);
        assert_eq!(m.page, pages - 1);
        assert_eq!(m.state, State::End);
    }

    #[test]
    fn skipping_runs_through_every_wait() {
        let Some(mut fonts) = fonts() else {
            return;
        };
        let text = "あ".repeat(200);
        let look = Look::default();
        let mut m = Message::new(
            &mut fonts,
            &Ini::default(),
            &look,
            1,
            "",
            &text,
            false,
            None,
        );
        let skip = Input {
            skip: true,
            ..Input::default()
        };
        for _ in 0..10 {
            m.update(skip, Some(30.0), 16);
        }
        assert_eq!(m.state, State::Done);
    }
}
