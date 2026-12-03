//! The game's own options: text fields typed with the keyboard or an
//! input method (IME), like the hero's name, and values picked from a
//! list, like the translation.
//!
//! The screen is the "Game" tab of the settings, or, when a new game
//! asks for them ([`SessionEvent::AskOptions`](crate::SessionEvent)), a
//! screen of its own with a button to start.

use super::{Action, Screen, Shell};
use crate::app::{InputEvent, Key, MouseButton};
use crate::session::GameOption;
use crate::ui::{self, Rect, State, theme};

/// The settings tab of the game's options.
pub(super) const GAME_TAB: usize = 4;

/// The options screen.
pub(super) struct OptionsScreen {
    fields: Vec<GameOption>,
    /// The text of each field as typed.
    pub(super) values: Vec<String>,
    /// The field being typed into.
    focus: Option<usize>,
    /// What the input method is composing in that field.
    composition: String,
    pub(super) error: Option<String>,
    /// Asked by a new game.
    pub(super) asked: bool,
    /// The first field shown, when there are more than fit.
    top: usize,
}

/// Rows shown at once; the wheel scrolls through the rest.
const VISIBLE: usize = 6;

/// Row `i` on screen: a little tighter than the other tabs' rows, so six
/// fit above the note and the buttons.
fn option_row(i: usize) -> Rect {
    Rect::new(220, 204 + i as i32 * 56, 840, 50)
}

pub(super) fn field_rect(i: usize) -> Rect {
    let row = option_row(i);
    Rect::new(row.x + 400, row.y + 5, 420, 40)
}

pub(super) fn defaults_rect() -> Rect {
    Rect::new(220, 600, 280, 44)
}

pub(super) fn start_rect() -> Rect {
    Rect::new(840, 600, 220, 44)
}

impl OptionsScreen {
    /// Typing goes into a field.
    pub(super) fn editing(&self) -> Option<usize> {
        self.focus.filter(|&i| !self.is_choice(i))
    }

    /// Where the field being typed into is, for the input method.
    pub(super) fn editing_rect(&self) -> Option<Rect> {
        self.editing()
            .map(|i| field_rect(i.saturating_sub(self.top)))
    }

    /// Field `i` is picked from a list rather than typed.
    fn is_choice(&self, i: usize) -> bool {
        self.fields.get(i).is_some_and(|f| !f.choices.is_empty())
    }

    /// The fields on screen, in order.
    fn shown(&self) -> std::ops::Range<usize> {
        self.top..self.fields.len().min(self.top + VISIBLE)
    }

    /// Scrolls `by` rows (negative: up), within the fields.
    fn scroll(&mut self, by: i32) {
        let last = self.fields.len().saturating_sub(VISIBLE) as i32;
        self.top = (self.top as i32 + by).clamp(0, last) as usize;
    }

    /// Scrolls so that the focused field shows.
    fn reveal(&mut self) {
        if let Some(i) = self.focus {
            if i < self.top {
                self.top = i;
            } else if i >= self.top + VISIBLE {
                self.top = i + 1 - VISIBLE;
            }
        }
        self.scroll(0);
    }
}

impl Shell {
    pub(super) fn options_screen(&mut self, asked: bool) -> Screen {
        let fields = self.session.options(self.settings.language);
        Screen::Options(OptionsScreen {
            values: fields.iter().map(|f| f.value.clone()).collect(),
            fields,
            focus: asked.then_some(0),
            composition: String::new(),
            error: None,
            asked,
            top: 0,
        })
    }

    /// Keeps what was typed in field `i`; `false` (and the reason on the
    /// screen) if the game does not take it.
    fn commit(&mut self, o: &mut OptionsScreen, i: usize) -> bool {
        let value = o.values[i].trim().to_string();
        let field = &mut o.fields[i];
        if value == field.value {
            o.values[i] = value;
            return true;
        }
        match self.session.set_option(&field.id, &value) {
            Ok(()) => {
                field.value.clone_from(&value);
                o.values[i] = value;
                o.error = None;
                true
            }
            Err(e) => {
                o.error = Some(format!("{}: {e}", field.label));
                o.focus = Some(i);
                false
            }
        }
    }

    /// Moves field `i`, picked from a list, to the next (`forward`) or
    /// previous value, then reads every field again: a value can change
    /// the others' defaults (a translation brings its own names).
    fn cycle(&mut self, o: &mut OptionsScreen, i: usize, forward: bool) {
        let choices = &o.fields[i].choices;
        let n = choices.len();
        if n == 0 {
            return;
        }
        let at = choices
            .iter()
            .position(|(v, _)| *v == o.values[i])
            .unwrap_or(0);
        let next = if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        };
        o.values[i].clone_from(&choices[next].0);
        if self.commit(o, i) {
            self.reload(o);
        }
    }

    /// Reads the fields from the game again, keeping the focus.
    fn reload(&mut self, o: &mut OptionsScreen) {
        o.fields = self.session.options(self.settings.language);
        o.values = o.fields.iter().map(|f| f.value.clone()).collect();
        if o.focus.is_some_and(|i| i >= o.fields.len()) {
            o.focus = None;
        }
    }

    /// Keeps the field being typed into, if any.
    fn commit_focus(&mut self, o: &mut OptionsScreen) -> bool {
        o.composition.clear();
        match o.focus {
            Some(i) => self.commit(o, i),
            None => true,
        }
    }

    pub(super) fn options_input(
        &mut self,
        o: &mut OptionsScreen,
        input: &[InputEvent],
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        // An input method may let the key that ends a composition through
        // in the same frame as the text it commits.
        let typed = input
            .iter()
            .any(|e| matches!(e, InputEvent::Text(_) | InputEvent::Composition(_)));
        let n = o.fields.len();
        let focus = o.focus;
        for event in input {
            let composing = !o.composition.is_empty();
            match event {
                InputEvent::Text(text) => {
                    if let Some(i) = o.editing() {
                        let max = o.fields[i].max_chars;
                        let value = &mut o.values[i];
                        for c in text.chars().filter(|c| !c.is_control()) {
                            if value.chars().count() < max {
                                value.push(c);
                            }
                        }
                    }
                    o.composition.clear();
                }
                InputEvent::Composition(text) => {
                    if o.editing().is_some() {
                        o.composition.clone_from(text);
                    }
                }
                InputEvent::KeyDown(Key::Backspace) if !composing && !typed => {
                    if let Some(i) = o.editing() {
                        o.values[i].pop();
                    }
                }
                InputEvent::KeyDown(Key::Escape)
                | InputEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                } if !composing => {
                    if self.commit_focus(o) {
                        actions.push(Action::Close);
                    }
                }
                InputEvent::KeyDown(Key::Enter) if !composing && !typed => match o.focus {
                    Some(i) => {
                        if self.commit(o, i) {
                            o.focus = (i + 1 < n).then_some(i + 1);
                        }
                    }
                    None if o.asked => actions.push(Action::Close),
                    None => o.focus = (n > 0).then_some(0),
                },
                InputEvent::KeyDown(key @ (Key::Up | Key::Down)) if !composing && n > 0 => {
                    if self.commit_focus(o) {
                        let i = o.focus.unwrap_or(0);
                        o.focus = Some(if *key == Key::Up {
                            (i + n - 1) % n
                        } else {
                            (i + 1) % n
                        });
                    }
                }
                // The wheel turns up (positive) or down.
                &InputEvent::Wheel(by) if !composing => o.scroll(-by),
                InputEvent::KeyDown(key @ (Key::Left | Key::Right)) if !composing => {
                    if let Some(i) = o.focus.filter(|&i| o.is_choice(i)) {
                        self.cycle(o, i, *key == Key::Right);
                    }
                }
                InputEvent::KeyDown(key @ (Key::PageUp | Key::PageDown)) if !o.asked => {
                    if self.commit_focus(o) {
                        let tab = if *key == Key::PageUp { GAME_TAB - 1 } else { 0 };
                        actions.push(Action::Replace(Screen::Settings { tab, focus: None }));
                    }
                }
                &InputEvent::MouseDown {
                    button: MouseButton::Left,
                    x,
                    y,
                } => {
                    if !self.commit_focus(o) {
                        continue;
                    }
                    let tab = (0..self.tab_count()).find(|&t| super::tab_rect(t).contains((x, y)));
                    let top = o.top;
                    if let Some(i) = o.shown().find(|&i| option_row(i - top).contains((x, y))) {
                        o.focus = Some(i);
                        if o.is_choice(i) {
                            let control = field_rect(i - top);
                            let back = x < control.x + control.w as i32 / 3;
                            self.cycle(o, i, !back);
                        }
                    } else if o.asked && start_rect().contains((x, y)) {
                        actions.push(Action::Close);
                    } else if defaults_rect().contains((x, y)) {
                        // Lists first: they may change the others' defaults.
                        let lists: Vec<usize> = (0..n).filter(|&i| o.is_choice(i)).collect();
                        let mut ok = true;
                        for &i in &lists {
                            o.values[i].clone_from(&o.fields[i].default);
                            ok = ok && self.commit(o, i);
                        }
                        if ok {
                            self.reload(o);
                            let texts: Vec<usize> =
                                (0..o.fields.len()).filter(|&i| !o.is_choice(i)).collect();
                            for i in texts {
                                o.values[i].clone_from(&o.fields[i].default);
                                if !self.commit(o, i) {
                                    break;
                                }
                            }
                        }
                    } else if let Some(tab) = tab.filter(|&t| !o.asked && t != GAME_TAB) {
                        actions.push(Action::Replace(Screen::Settings { tab, focus: None }));
                    } else {
                        o.focus = None;
                    }
                }
                _ => {}
            }
        }
        if o.focus != focus {
            o.reveal();
        }
        actions
    }

    pub(super) fn draw_options(&mut self, canvas: &mut ui::Surface, o: &OptionsScreen) {
        let panel = Rect::new(190, 60, 900, 600);
        ui::panel(canvas, panel);
        if o.asked {
            let title = self.strings.get("options.ask").to_string();
            ui::heading(canvas, &mut self.font, panel, &title);
            let note = self.strings.get("options.ask.note").to_string();
            ui::label(
                canvas,
                &mut self.font,
                220,
                150,
                &note,
                ui::TEXT_SIZE,
                theme::MUTED,
            );
            let start = self.strings.get("options.start").to_string();
            let state = State::of(start_rect().contains(self.mouse), true);
            ui::button(canvas, &mut self.font, start_rect(), &start, state);
        } else {
            let title = self.strings.get("settings.title").to_string();
            ui::heading(canvas, &mut self.font, panel, &title);
            self.draw_tabs(canvas, GAME_TAB);
        }
        for i in o.shown() {
            let field = &o.fields[i];
            let row = option_row(i - o.top);
            let editing = o.focus == Some(i);
            ui::item(
                canvas,
                row,
                if editing {
                    State::Active
                } else {
                    State::of(row.contains(self.mouse), true)
                },
            );
            ui::label(
                canvas,
                &mut self.font,
                row.x + 20,
                row.y + 12,
                &field.label,
                ui::TEXT_SIZE,
                theme::TEXT,
            );
            let r = field_rect(i - o.top);
            if !field.choices.is_empty() {
                let value = (field.choices.iter())
                    .find(|(v, _)| *v == o.values[i])
                    .map_or(o.values[i].as_str(), |(_, label)| label.as_str());
                let f = &mut self.font;
                let y = row.y + 12;
                ui::label(canvas, f, r.x, y, "◀", ui::TEXT_SIZE, theme::MUTED);
                ui::label_centered(canvas, f, r, value, ui::TEXT_SIZE, theme::ACCENT);
                ui::label(
                    canvas,
                    f,
                    r.right() - 24,
                    y,
                    "▶",
                    ui::TEXT_SIZE,
                    theme::MUTED,
                );
                continue;
            }
            canvas.fill_rect(r.x, r.y, r.w, r.h, crate::gfx::Color::rgba(0, 0, 0, 120));
            ui::frame(
                canvas,
                r,
                if editing {
                    theme::ACCENT
                } else {
                    theme::BORDER
                },
            );
            // Game texts are Japanese: the game text font draws them.
            let size = ui::TEXT_SIZE + 2.0;
            let (x, y) = (r.x + 12, r.y + 6);
            let value = &o.values[i];
            ui::label(canvas, self.text_font(), x, y, value, size, theme::TEXT);
            let mut end = x + self.text_font().measure(value, size).ceil() as i32;
            if editing {
                if !o.composition.is_empty() {
                    let comp = &o.composition;
                    ui::label(canvas, self.text_font(), end, y, comp, size, theme::ACCENT);
                    let w = self.text_font().measure(comp, size).ceil() as i32;
                    canvas.fill_rect(end, r.bottom() - 8, w.max(1) as u32, 2, theme::ACCENT);
                    end += w;
                }
                canvas.fill_rect(end + 1, r.y + 8, 2, r.h - 16, theme::TEXT);
            }
        }
        // More fields above or below.
        let shown = o.shown();
        let (first, last) = (option_row(0), option_row(shown.len().max(1) - 1));
        let x = first.right() + 8;
        if shown.start > 0 {
            ui::label(
                canvas,
                &mut self.font,
                x,
                first.y + 12,
                "▲",
                ui::TEXT_SIZE,
                theme::MUTED,
            );
        }
        if shown.end < o.fields.len() {
            ui::label(
                canvas,
                &mut self.font,
                x,
                last.y + 12,
                "▼",
                ui::TEXT_SIZE,
                theme::MUTED,
            );
        }
        let below = last.bottom() + 12;
        let note = match (&o.error, o.focus) {
            (Some(error), _) => Some((error.clone(), theme::ERROR)),
            (None, Some(i)) => o.fields[i].hint.clone().map(|h| (h, theme::MUTED)),
            _ => None,
        };
        if let Some((text, color)) = note {
            let f = &mut self.font;
            for (n, line) in f
                .wrap(&text, ui::SMALL_SIZE, 840.0)
                .iter()
                .take(2)
                .enumerate()
            {
                ui::label(
                    canvas,
                    f,
                    220,
                    below + n as i32 * 22,
                    line,
                    ui::SMALL_SIZE,
                    color,
                );
            }
        }
        let defaults = self.strings.get("options.defaults").to_string();
        let state = State::of(defaults_rect().contains(self.mouse), true);
        ui::button(canvas, &mut self.font, defaults_rect(), &defaults, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(n: usize) -> OptionsScreen {
        let fields: Vec<GameOption> = (0..n)
            .map(|i| GameOption {
                id: format!("f{i}"),
                label: format!("Field {i}"),
                value: String::new(),
                default: String::new(),
                max_chars: 4,
                hint: None,
                choices: Vec::new(),
            })
            .collect();
        OptionsScreen {
            values: vec![String::new(); n],
            fields,
            focus: None,
            composition: String::new(),
            error: None,
            asked: true,
            top: 0,
        }
    }

    /// More fields than fit scroll, and the focused one always shows.
    #[test]
    fn long_lists_scroll() {
        let mut o = screen(10);
        assert_eq!(o.shown(), 0..VISIBLE);
        o.scroll(-1);
        assert_eq!(o.top, 0);
        o.scroll(100);
        assert_eq!(o.shown(), 4..10);
        o.focus = Some(1);
        o.reveal();
        assert_eq!(o.shown(), 1..7);
        o.focus = Some(9);
        o.reveal();
        assert_eq!(o.shown(), 4..10);
        // The input method goes where the field is on screen.
        assert_eq!(o.editing_rect(), Some(field_rect(5)));
        // A short list does not move.
        let mut short = screen(3);
        short.scroll(5);
        assert_eq!(short.shown(), 0..3);
    }
}
