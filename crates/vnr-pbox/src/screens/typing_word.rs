//! A word of the typing game on screen (`sys 90`, `TypingRound`
//! `0x40b0a0`): the round ([`TypingRound`]) with its pictures
//! ([`TypingView`]), and what `TypingRound` does around it.
//!
//! - **Before**: it waits for the voice that plays (`0x440340`); a key
//!   cuts the wait and the voice goes on, else the voice is stopped
//!   (`0x4404f0`). Then, when the opponent's voice switch is on, the
//!   word's voice ([`Cue::WordVoice`], `0x440390`, not waited for: the
//!   opening remark stops it).
//! - **After**: a word of opponent 0x21 lost plays the gag ([`Gag`]) before
//!   the answer; the session rolls the game's random number for it
//!   ([`WordScreen::gag`]).

use vnr_adv2::assets::Assets;
use vnr_core::{Canvas, Font};

use super::Cue;
use super::typing_round::{Gag, LOST, TypingRound};
use super::typing_view::{GagView, TypingView};

/// The opponent whose lost words play the gag.
pub const GAG_CATEGORY: i32 = 0x21;

/// `sys 90` on screen.
#[derive(Clone)]
pub struct WordScreen {
    pub round: TypingRound,
    view: TypingView,
    /// Still waiting for the voice that played before.
    waiting: bool,
    voice_on: bool,
    gag: Option<(Gag, GagView)>,
    /// The gag has played.
    gagged: bool,
}

impl WordScreen {
    pub fn new(assets: &mut Assets, round: TypingRound) -> Self {
        WordScreen {
            view: TypingView::new(assets, &round),
            round,
            waiting: true,
            voice_on: false,
            gag: None,
            gagged: false,
        }
    }

    /// The sound and voice channels play.
    pub fn hear(&mut self, sound: bool, voice: bool) {
        self.voice_on = voice;
        self.round.hear(sound, voice);
    }

    /// The round's opponent.
    pub fn category(&self) -> i32 {
        self.round.word().category
    }

    /// Whether the round's answer waits for the gag: a word of opponent
    /// 0x21 lost, with no gag yet.
    pub fn wants_gag(&self) -> bool {
        !self.gagged && self.round.answer() == Some(LOST) && self.category() == GAG_CATEGORY
    }

    /// Starts the gag; `falls` is the game's random number even.
    pub fn gag(&mut self, assets: &mut Assets, falls: bool) {
        let gag = Gag::new(falls);
        let view = GagView::new(assets, &gag);
        self.gag = Some((gag, view));
        self.gagged = true;
    }

    /// Ends the wait before the round: the word's voice, when the
    /// opponent's switch is on.
    fn start(&mut self) -> Vec<Cue> {
        self.waiting = false;
        let word = self.round.word();
        if word.voiced && !word.voice.is_empty() {
            vec![Cue::WordVoice]
        } else {
            Vec::new()
        }
    }

    pub fn tick(&mut self, now: u64) -> Vec<Cue> {
        if let Some((gag, _)) = &mut self.gag {
            if gag.done() {
                return match self.round.answer() {
                    Some(answer) => {
                        self.gag = None;
                        vec![Cue::Redraw, Cue::Answer(answer)]
                    }
                    None => Vec::new(),
                };
            }
            return gag.tick(now);
        }
        let mut cues = Vec::new();
        if self.waiting {
            if self.voice_on {
                return cues;
            }
            cues.extend(self.start());
        }
        cues.extend(self.round.tick(now));
        cues
    }

    /// A key code of the key queue (see [`TypingRound::key`]).
    pub fn key(&mut self, now: u64, code: u16) -> Vec<Cue> {
        if self.gag.is_some() {
            return Vec::new();
        }
        if self.waiting {
            // The key only cuts the wait.
            return self.start();
        }
        self.round.key(now, code)
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        match &self.gag {
            Some((gag, view)) => view.draw(canvas, gag),
            None => self.view.draw(canvas, &self.round),
        }
    }

    /// The word and its guide.
    pub fn draw_text(&self, canvas: &mut Canvas, font: &mut Font) {
        if self.gag.is_none() {
            self.view.draw_text(canvas, font, &self.round);
        }
    }

    /// Whether the gag plays.
    pub fn gag_on(&self) -> bool {
        self.gag.is_some()
    }
}

impl std::fmt::Debug for WordScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (f.debug_struct("WordScreen"))
            .field("waiting", &self.waiting)
            .field("steps", &self.round.steps)
            .field("right", &self.round.matcher.right)
            .field("answer", &self.round.answer())
            .field("gag", &self.gag.as_ref().map(|g| g.0.offset))
            .finish()
    }
}

impl PartialEq for WordScreen {
    fn eq(&self, other: &Self) -> bool {
        format!("{self:?}") == format!("{other:?}") && self.round.word() == other.round.word()
    }
}
