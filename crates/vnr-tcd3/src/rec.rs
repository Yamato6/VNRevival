//! The history (`REC`, `Vm_Frame` state `0x12`, opened by `0x414e50`).
//!
//! It shows one page of the message window at a time, as the window showed
//! it, in the backlog frames `INIT` sets up: `REC1` for the side window,
//! `REC3` for the bottom one (`REC2` is the vertical one), over `REC_BACK`.
//! The pages are built again from the messages' records (`0x410dc0`). The
//! bar `REC_BAR` beside them has five buttons (`REC_BT_01`–`05`, shown under
//! the pointer): five pages back, one back, one on, five on, close. One on
//! from the last page, the wheel down or a right click close it. A voiced
//! message is framed under the pointer, and a click plays its voice
//! again.

/// A hit box: x, y, width, height.
type Rect = (i32, i32, u32, u32);

/// The bar and its buttons (`0x459730`, `0x4596e0`).
pub const BAR: (&str, (i32, i32)) = ("GD\\SYS\\REC_BAR", (685, 137));
pub const BUTTONS: [(&str, Rect); 5] = [
    ("GD\\SYS\\REC_BT_01", (691, 173, 56, 33)),
    ("GD\\SYS\\REC_BT_02", (691, 236, 56, 33)),
    ("GD\\SYS\\REC_BT_03", (691, 307, 56, 33)),
    ("GD\\SYS\\REC_BT_04", (691, 368, 56, 33)),
    ("GD\\SYS\\REC_BT_05", (691, 415, 56, 33)),
];

/// The backlog frames: side window (vertical one), bottom window.
pub const FRAME_SIDE: usize = 4;
pub const FRAME_SIDE_VERTICAL: usize = 5;
pub const FRAME_BOTTOM: usize = 6;

/// The frame of a page of the bottom window or not, with the side window
/// written vertically or not (`0x410dc0`).
pub fn frame(event: bool, vertical: bool) -> usize {
    match (event, vertical) {
        (true, _) => FRAME_BOTTOM,
        (false, true) => FRAME_SIDE_VERTICAL,
        (false, false) => FRAME_SIDE,
    }
}

/// Width of a voice's frame (`0x410dc0`): 400 in the side window, 640 in
/// the bottom one; 400 is the height in the vertical one.
pub const VOICE_WIDTH_SIDE: u32 = 400;
pub const VOICE_WIDTH_BOTTOM: u32 = 640;

fn contains((x, y, w, h): Rect, (px, py): (i32, i32)) -> bool {
    px >= x && py >= y && px < x + w as i32 && py < y + h as i32
}

/// What the player did this frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Input {
    pub pointer: Option<(i32, i32)>,
    pub click: bool,
    pub back: bool,
    /// −1 back (up), 1 on (down).
    pub step: i32,
}

/// What the history asks of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Another page shows: its voice stops.
    Turned,
    Voice(String),
    Close,
}

/// The history, open.
#[derive(Debug, Clone)]
pub struct Rec {
    /// The page shown, 0 the oldest.
    pub page: usize,
    /// Pages there are.
    pub pages: usize,
    pub hover: Option<usize>,
    /// The voiced message under the pointer, as an index of
    /// [`Rec::voices`].
    pub voice_hover: Option<usize>,
    /// The page's voiced messages: where they are, and the voice.
    pub voices: Vec<(Rect, String)>,
}

impl Rec {
    /// Opens on the last page (the window's own).
    pub fn new(pages: usize) -> Self {
        Self {
            page: pages.saturating_sub(1),
            pages,
            hover: None,
            voice_hover: None,
            voices: Vec::new(),
        }
    }

    pub fn input(&mut self, input: Input) -> Vec<Reply> {
        let mut replies = Vec::new();
        if let Some(p) = input.pointer {
            self.hover = BUTTONS.iter().position(|b| contains(b.1, p));
            self.voice_hover = if self.hover.is_none() {
                self.voices.iter().position(|v| contains(v.0, p))
            } else {
                None
            };
        }
        if input.back {
            replies.push(Reply::Close);
            return replies;
        }
        let mut step = input.step;
        if input.click {
            match self.hover {
                Some(0) => step = -5,
                Some(1) => step = -1,
                Some(2) => step = 1,
                Some(3) => step = 5,
                Some(_) => {
                    replies.push(Reply::Close);
                    return replies;
                }
                None => {
                    if let Some(v) = self.voice_hover {
                        replies.push(Reply::Voice(self.voices[v].1.clone()));
                    }
                }
            }
        }
        let last = self.pages.saturating_sub(1);
        let page = match step {
            0 => return replies,
            // One on from the last page closes.
            1 if self.page == last => {
                replies.push(Reply::Close);
                return replies;
            }
            s if s < 0 => self.page.saturating_sub(s.unsigned_abs() as usize),
            s => (self.page + s as usize).min(last),
        };
        if page != self.page {
            self.page = page;
            self.voices.clear();
            self.voice_hover = None;
            replies.push(Reply::Turned);
        }
        replies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(rec: &mut Rec, button: usize) -> Vec<Reply> {
        let (_, (x, y, _, _)) = BUTTONS[button];
        rec.input(Input {
            pointer: Some((x + 5, y + 5)),
            click: true,
            ..Input::default()
        })
    }

    #[test]
    fn the_buttons_turn_the_pages() {
        let mut rec = Rec::new(12);
        assert_eq!(rec.page, 11);
        assert_eq!(click(&mut rec, 0), vec![Reply::Turned]);
        assert_eq!(rec.page, 6);
        click(&mut rec, 1);
        assert_eq!(rec.page, 5);
        click(&mut rec, 0);
        click(&mut rec, 0);
        assert_eq!(rec.page, 0);
        // Nothing before the first page.
        assert!(click(&mut rec, 1).is_empty());
        click(&mut rec, 3);
        click(&mut rec, 3);
        click(&mut rec, 3);
        assert_eq!(rec.page, 11);
        // One on from the last closes, and so does the cross.
        assert_eq!(click(&mut rec, 2), vec![Reply::Close]);
        assert_eq!(click(&mut rec, 4), vec![Reply::Close]);
        let mut rec = Rec::new(3);
        let step = |rec: &mut Rec, step| {
            rec.input(Input {
                step,
                ..Input::default()
            })
        };
        assert_eq!(step(&mut rec, -1), vec![Reply::Turned]);
        assert_eq!(step(&mut rec, 1), vec![Reply::Turned]);
        assert_eq!(step(&mut rec, 1), vec![Reply::Close]);
    }

    #[test]
    fn a_click_on_a_voiced_message_plays_it() {
        let mut rec = Rec::new(1);
        rec.voices = vec![((170, 100, 400, 60), "VO\\AI_0001".into())];
        let replies = rec.input(Input {
            pointer: Some((200, 120)),
            click: true,
            ..Input::default()
        });
        assert_eq!(rec.voice_hover, Some(0));
        assert_eq!(replies, vec![Reply::Voice("VO\\AI_0001".into())]);
    }
}
