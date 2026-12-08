//! Message text as `Msg_Build` (`0x41a6f0`) puts it in a window's buffer
//! and `Msg_DrawStep` (`0x41bf70`) reads it back.
//!
//! A message is a name record and the text records after it
//! ([`topcat_tcd3::text::messages`]). The engine copies the name into the
//! text, followed by a line break, when the window has no name window of
//! its own and the speaker is not `ＭＥＳ` (narration); the whole message
//! takes the name's colours (`SET_NAME`, codes `0x69`/`0x6a`). Every
//! source line ends with a line break (code 100) unless it already ends
//! with `@CR` or `@LF`, and the breaks at the end of the message are
//! dropped. `@LF` waits for a click and starts a new page; the end of a
//! message waits too, and keeps the page in windows whose style has flag
//! `0x20` (`SET_STR` `keep` = 0, the side windows `NOR1`/`NOR2`), where
//! the next message goes on below it.

use serde::{Deserialize, Serialize};
use topcat_tcd3::text::{CommandArg, Line, Piece};

/// Inline command codes (`@CR`, `@LF`, `@FS`, `@FSE`).
const CR: u8 = 1;
const LF: u8 = 2;
const FS: u8 = 4;
const FSE: u8 = 5;

/// The speaker of narration, whose name is never shown.
pub const NARRATION: &str = "ＭＥＳ";

/// One piece of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Span {
    Text(String),
    /// `[reading,text]`.
    Ruby {
        reading: String,
        text: String,
    },
    /// `[text]`: a dot above each character.
    Dots(String),
    /// A line break (`@CR`, the end of a source line, the name's line).
    Break,
    /// `@FS(n)` / `@FSE`: the font size from here on, `None` for the
    /// window's own.
    Size(Option<u8>),
}

impl Span {
    /// The characters it shows, as the typing counts them.
    pub fn chars(&self) -> usize {
        match self {
            Span::Text(t) | Span::Ruby { text: t, .. } | Span::Dots(t) => t.chars().count(),
            Span::Break | Span::Size(_) => 0,
        }
    }
}

/// A run of a message in one colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub color: [u8; 3],
    pub shadow: [u8; 3],
    pub spans: Vec<Span>,
}

impl Block {
    pub fn chars(&self) -> usize {
        self.spans.iter().map(Span::chars).sum()
    }
}

/// What the end of a part of a message waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wait {
    /// `@LF`: a click, then a new page.
    Page,
    /// The end of the message: a click; the page stays in windows that
    /// keep it.
    End,
}

/// A part of a message up to a click.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub block: Block,
    pub wait: Wait,
}

/// A speaker's colours (`SET_NAME`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speaker {
    pub name: String,
    pub color: [u8; 3],
    pub shadow: [u8; 3],
}

/// The parts of a message. `name` is the text the name record shows
/// (translated or not), `None` when it is not copied into the text.
pub fn parts(lines: &[Line], name: Option<&str>, speaker: &Speaker) -> Vec<Part> {
    let new_block = || Block {
        color: speaker.color,
        shadow: speaker.shadow,
        spans: Vec::new(),
    };
    let mut parts = Vec::new();
    let mut block = new_block();
    if let Some(name) = name {
        block.spans.push(Span::Text(name.to_string()));
        block.spans.push(Span::Break);
    }
    // Whether the last code was a break (`@CR`) or a page break (`@LF`),
    // after which the end of a source line adds nothing.
    let mut hard = false;
    let mut any_text = false;
    for (i, line) in lines.iter().enumerate() {
        for piece in line {
            match piece {
                Piece::Text(t) => {
                    block.spans.push(Span::Text(t.clone()));
                    hard = false;
                    any_text = true;
                }
                Piece::Ruby { reading, text } => {
                    block.spans.push(Span::Ruby {
                        reading: reading.clone(),
                        text: text.clone(),
                    });
                    hard = false;
                    any_text = true;
                }
                Piece::Emphasis(t) => {
                    block.spans.push(Span::Dots(t.clone()));
                    hard = false;
                    any_text = true;
                }
                Piece::Command { code: CR, .. } => {
                    block.spans.push(Span::Break);
                    hard = true;
                }
                Piece::Command { code: LF, .. } => {
                    trim_breaks(&mut block);
                    parts.push(Part {
                        block: std::mem::replace(&mut block, new_block()),
                        wait: Wait::Page,
                    });
                    hard = true;
                }
                Piece::Command { code: FS, args } => {
                    let size = match args.first() {
                        Some(CommandArg::Int(n)) => u8::try_from(*n).ok(),
                        _ => None,
                    };
                    block.spans.push(Span::Size(size));
                }
                Piece::Command { code: FSE, .. } => block.spans.push(Span::Size(None)),
                // The game uses no other inline command in its messages.
                Piece::Command { .. } => {}
            }
        }
        if i + 1 < lines.len() && any_text && !hard {
            block.spans.push(Span::Break);
        }
    }
    trim_breaks(&mut block);
    parts.push(Part {
        block,
        wait: Wait::End,
    });
    parts
}

fn trim_breaks(block: &mut Block) {
    while matches!(block.spans.last(), Some(Span::Break)) {
        block.spans.pop();
    }
}

/// The text of a message as one string (ruby as its base text), for the
/// history.
pub fn plain(lines: &[Line]) -> String {
    let parts = parts(
        lines,
        None,
        &Speaker {
            name: String::new(),
            color: [255; 3],
            shadow: [0; 3],
        },
    );
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        for span in &part.block.spans {
            match span {
                Span::Text(t) | Span::Ruby { text: t, .. } | Span::Dots(t) => out.push_str(t),
                Span::Break => out.push('\n'),
                Span::Size(_) => {}
            }
        }
    }
    out
}

/// What a window shows: the blocks of the messages on its page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub blocks: Vec<Block>,
    /// The speaker of the last message on the page, for the break
    /// between messages (`Msg_DrawStep` case `0x12`).
    pub last_speaker: Option<String>,
}

impl Page {
    pub fn chars(&self) -> usize {
        self.blocks.iter().map(Block::chars).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Starts a message by `speaker` on the page: a line break first,
    /// unless the page is empty or narration follows narration.
    pub fn begin(&mut self, speaker: &str) {
        if let Some(last) = &self.last_speaker
            && !(last == NARRATION && speaker == NARRATION)
            && let Some(block) = self.blocks.last_mut()
        {
            block.spans.push(Span::Break);
        }
        self.last_speaker = Some(speaker.to_string());
    }

    pub fn push(&mut self, block: Block) {
        self.blocks.push(block);
    }

    pub fn clear(&mut self) {
        self.blocks.clear();
        self.last_speaker = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Piece {
        Piece::Text(t.into())
    }

    fn speaker() -> Speaker {
        Speaker {
            name: "雨音".into(),
            color: [255, 195, 255],
            shadow: [60, 60, 60],
        }
    }

    #[test]
    fn source_lines_break_and_names_lead() {
        let lines = vec![
            vec![
                text("俺の右隣にいた"),
                Piece::Ruby {
                    reading: "あまね".into(),
                    text: "雨音".into(),
                },
            ],
            vec![text("ふと。")],
        ];
        let parts = parts(&lines, Some("雨音"), &speaker());
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].wait, Wait::End);
        let spans = &parts[0].block.spans;
        assert_eq!(spans[0], Span::Text("雨音".into()));
        assert_eq!(spans[1], Span::Break);
        assert_eq!(spans[4], Span::Break);
        assert_eq!(spans.len(), 6);
        assert_eq!(parts[0].block.chars(), 2 + 7 + 2 + 3);
    }

    #[test]
    fn page_breaks_split_and_trailing_breaks_go() {
        let lf = Piece::Command {
            code: LF,
            args: vec![],
        };
        let cr = Piece::Command {
            code: CR,
            args: vec![],
        };
        let lines = vec![vec![text("一"), lf], vec![text("二"), cr.clone()], vec![]];
        let parts = parts(&lines, None, &speaker());
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].wait, Wait::Page);
        assert_eq!(parts[0].block.spans, vec![Span::Text("一".into())]);
        assert_eq!(parts[1].block.spans, vec![Span::Text("二".into())]);
        assert_eq!(plain(&[vec![text("a")], vec![text("b")]]), "a\nb");
    }

    #[test]
    fn messages_on_a_kept_page_are_apart() {
        let mut page = Page::default();
        page.begin(NARRATION);
        page.push(parts(&[vec![text("a")]], None, &speaker()).remove(0).block);
        page.begin(NARRATION);
        assert_eq!(page.blocks[0].spans.len(), 1);
        page.begin("雨音");
        assert_eq!(page.blocks[0].spans.last(), Some(&Span::Break));
    }
}
