//! Text as the message window lays it out: the markup parser
//! (`FUN_00428682`) and the line and page breaker (`FUN_00427f65`, called
//! line by line from `FUN_00426e68`). Notes in VNTools-rs
//! `overflow-adv3/FORMATS.md`, "Message window".

/// Glyphs that may not end a line: opening brackets (`0x45a980`).
const NOT_LAST: &str = "‘“〝（〔［｛〈《「『【";
/// Glyphs that may not start a line: closing marks and small kana
/// (`0x45a9a0`). One of them may hang past the line's end.
const NOT_FIRST: &str = "ァィッェォッぁぃぅぇぉっ。、ヾゝゞ〃，．？！’”〟）〕］｝〉》」』】～ー";

/// One glyph of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glyph {
    pub ch: char,
    /// Size in pixels (`P` changes it).
    pub size: i32,
    /// Milliseconds to wait after it while typing (`W` changes it).
    pub wait: i32,
    /// Glyphs between `<` and `>` share a group and are never split.
    pub group: usize,
    /// `\n`: ends the line, not drawn.
    pub newline: bool,
}

/// Whether the engine reads `c` as a one-byte Shift-JIS character (ASCII
/// and half-width katakana). Those are markup, never drawn.
fn single_byte(c: char) -> bool {
    (c as u32) < 0x80 || ('\u{ff61}'..='\u{ff9f}').contains(&c)
}

/// Characters that continue a command (`FUN_00428ff1`: alphanumeric or
/// a comma).
fn continues(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == ','
}

/// C's `atoi`: optional sign, then digits.
fn atoi(s: &str) -> i32 {
    let s = s.trim_start();
    let (sign, rest) = match s.as_bytes().first() {
        Some(b'-') => (-1, &s[1..]),
        Some(b'+') => (1, &s[1..]),
        _ => (1, s),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    sign * digits.parse::<i32>().unwrap_or(0)
}

/// Splits a text into glyphs, applying its markup (`FUN_00428682`).
/// `size` and `wait` are the base size and per-glyph wait.
pub fn parse(text: &str, size: i32, wait: i32) -> Vec<Glyph> {
    let mut out = Vec::new();
    let mut command = String::new();
    let (mut cur_size, mut cur_wait) = (size, wait);
    let mut group = 0usize;
    let mut grouped = false;
    let mut hidden = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let run = |command: &mut String,
               out: &mut Vec<Glyph>,
               cur_size: &mut i32,
               cur_wait: &mut i32,
               group: &mut usize,
               grouped: &mut bool,
               hidden: &mut bool| {
        let mut cs = command.chars();
        match cs.next() {
            Some(':') => *hidden = true,
            Some('<') => *grouped = true,
            Some('>') => {
                *grouped = false;
                *group += 1;
                *hidden = false;
            }
            Some('P' | 'p') => *cur_size = (size + atoi(cs.as_str())).max(0),
            Some('W' | 'w') => *cur_wait = (wait + atoi(cs.as_str())).max(0),
            Some('\\') if cs.next() == Some('n') => {
                out.push(Glyph {
                    ch: '\n',
                    size: *cur_size,
                    wait: *cur_wait,
                    group: *group,
                    newline: true,
                });
                if !*grouped {
                    *group += 1;
                }
            }
            // `$` names (name entry) and `X` icons: no script of this game
            // uses them.
            _ => {}
        }
        command.clear();
    };
    while i < chars.len() {
        let c = chars[i];
        if !command.is_empty() && !continues(c) {
            run(
                &mut command,
                &mut out,
                &mut cur_size,
                &mut cur_wait,
                &mut group,
                &mut grouped,
                &mut hidden,
            );
        }
        if single_byte(c) {
            command.push(c);
            if (c == '$' || c == '\\') && i + 1 < chars.len() {
                i += 1;
                command.push(chars[i]);
            }
            if command.len() >= 0x100 {
                command.clear();
            }
        } else if !hidden {
            out.push(Glyph {
                ch: c,
                size: cur_size,
                wait: cur_wait,
                group,
                newline: false,
            });
            if !grouped {
                group += 1;
            }
        }
        i += 1;
    }
    if !command.is_empty() {
        run(
            &mut command,
            &mut out,
            &mut cur_size,
            &mut cur_wait,
            &mut group,
            &mut grouped,
            &mut hidden,
        );
    }
    out
}

/// Whether `text`, already free of markup (a name, a history line),
/// holds characters the engine would read as markup: then it comes
/// from a translation and is laid out with [`parse_plain`].
pub fn literal(text: &str) -> bool {
    text.chars().any(|c| c != '\n' && single_byte(c))
}

/// Characters of a word that is kept whole on a line: anything before
/// the CJK blocks but spaces.
fn in_word(c: char) -> bool {
    (c as u32) < 0x2e80 && !c.is_whitespace()
}

/// Splits a translated text into glyphs. Nothing is markup but a line
/// break (`\n`, as the PO files write it, or a real one); every
/// character is drawn, and the letters of a word share a group so a
/// line never splits them.
pub fn parse_plain(text: &str, size: i32, wait: i32) -> Vec<Glyph> {
    let mut out = Vec::new();
    let mut group = 0usize;
    let mut word = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let escaped = c == '\\' && chars.get(i + 1) == Some(&'n');
        if word && !in_word(c) || escaped {
            if word {
                group += 1;
            }
            word = false;
        }
        if escaped || c == '\n' {
            out.push(Glyph {
                ch: '\n',
                size,
                wait,
                group,
                newline: true,
            });
            group += 1;
            i += if escaped { 2 } else { 1 };
            continue;
        }
        if c != '\r' {
            out.push(Glyph {
                ch: c,
                size,
                wait,
                group,
                newline: false,
            });
            if in_word(c) {
                word = true;
            } else {
                group += 1;
            }
        }
        i += 1;
    }
    out
}

/// Lays out glyphs from [`parse_plain`] in `frame`: a word that does not
/// fit starts the next line, and a space a line would start with is
/// left out.
pub fn layout_words(glyphs: &[Glyph], frame: Frame, sizes: &[(i32, i32)]) -> Layout {
    // The groups, as ranges of glyphs.
    let mut groups: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, g) in glyphs.iter().enumerate() {
        match groups.last_mut() {
            Some(r) if glyphs[r.start].group == g.group => r.end = i + 1,
            _ => groups.push(i..i + 1),
        }
    }
    let limit = frame.width - frame.right_room;
    // Lines of glyph indices and their heights.
    let mut lines: Vec<(Vec<usize>, i32)> = Vec::new();
    let mut line: Vec<usize> = Vec::new();
    let (mut x, mut tallest) = (frame.left, 0);
    for r in groups {
        let first = &glyphs[r.start];
        if first.newline {
            lines.push((std::mem::take(&mut line), tallest.max(first.size)));
            (x, tallest) = (frame.left, 0);
            continue;
        }
        let width: i32 = sizes[r.clone()].iter().map(|s| s.0).sum();
        if !line.is_empty() && x + width > limit {
            lines.push((std::mem::take(&mut line), tallest));
            (x, tallest) = (frame.left, 0);
            if first.ch == ' ' {
                continue;
            }
        }
        for k in r {
            line.push(k);
            tallest = tallest.max(sizes[k].1);
        }
        x += width;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push((line, tallest));
    }
    let mut out = Layout::default();
    let mut page: Page = Vec::new();
    let mut y = frame.top;
    for (line, h) in lines {
        if frame.height < y + h + frame.bottom_room && !page.is_empty() {
            out.pages.push(std::mem::take(&mut page));
            y = frame.page_top;
        }
        let mut x = frame.left;
        for k in line {
            page.push(Placed {
                index: k,
                x,
                y: y + h - sizes[k].1,
            });
            x += sizes[k].0;
        }
        y += frame.gap + h;
    }
    out.pages.push(page);
    out.end = y;
    out
}

/// Where the text goes in the window, in window pixels (`text_window_
/// layout_set`, `0x426848`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// Left edge of the first glyph of each line.
    pub left: i32,
    /// Top of the first line.
    pub top: i32,
    /// Top of the first line of a new page (`DAT_00bf0b6c`).
    pub page_top: i32,
    /// Room kept free at the right (`DAT_00bf0b68`).
    pub right_room: i32,
    /// Room kept free at the bottom (`DAT_00bf0b70`).
    pub bottom_room: i32,
    /// Space between lines (`DAT_00bf0b78`).
    pub gap: i32,
    /// Window width and height (`DAT_00bf0b44`, `DAT_00bf0b48`).
    pub width: i32,
    pub height: i32,
}

/// A glyph placed in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// Index into the glyphs.
    pub index: usize,
    pub x: i32,
    pub y: i32,
}

/// The glyphs of one page, in order.
pub type Page = Vec<Placed>;

/// The result of laying out a text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    pub pages: Vec<Page>,
    /// The top of the line after the last one.
    pub end: i32,
}

/// Lays `glyphs` out in `frame`, breaking lines and pages as
/// `FUN_00427f65` does. `sizes` holds each glyph's advance and height.
pub fn layout(glyphs: &[Glyph], frame: Frame, sizes: &[(i32, i32)]) -> Layout {
    let groups = glyphs.last().map_or(0, |g| g.group + 1);
    let mut group_width = vec![0; groups];
    for (g, (w, _)) in glyphs.iter().zip(sizes) {
        group_width[g.group] += w;
    }
    let first_of = |group: usize| {
        glyphs
            .iter()
            .position(|g| g.group == group)
            .unwrap_or(glyphs.len())
    };
    let mut out = Layout::default();
    let mut page: Page = Vec::new();
    let mut y = frame.top;
    let mut start = 0usize;
    while start < glyphs.len() {
        // One line (FUN_00427f65).
        let mut x = frame.left;
        let mut tallest = 0;
        let mut near_end = false;
        let mut hung = false;
        let mut by_newline = false;
        let mut page_full = false;
        let mut group = glyphs[start].group;
        let mut line: Vec<Placed> = Vec::new();
        while group < groups {
            let i = first_of(group);
            let ch = glyphs[i].ch;
            let h = glyphs
                .iter()
                .zip(sizes)
                .filter(|(g, _)| g.group == group)
                .map(|(_, s)| s.1)
                .max()
                .unwrap_or(0);
            if glyphs[i].newline {
                tallest = tallest.max(h);
                by_newline = true;
                group += 1;
                break;
            }
            let w = |k: usize| group_width.get(k).copied().unwrap_or(0);
            if !near_end {
                if group + 2 < groups
                    && frame.width <= x + w(group) + w(group + 1) + w(group + 2) + frame.right_room
                {
                    if NOT_LAST.contains(ch) {
                        break;
                    }
                    near_end = true;
                }
            } else if group + 1 < groups
                && (frame.width <= x + w(group) + w(group + 1) + frame.right_room || hung)
            {
                if !NOT_FIRST.contains(ch) || hung {
                    break;
                }
                hung = true;
            }
            if frame.height < y + h + frame.bottom_room {
                page_full = true;
                break;
            }
            let mut gx = x;
            for (k, g) in glyphs.iter().enumerate().skip(i) {
                if g.group != group {
                    break;
                }
                line.push(Placed { index: k, x: gx, y });
                gx += sizes[k].0;
            }
            tallest = tallest.max(h);
            x += w(group);
            group += 1;
        }
        let end = first_of(group);
        // Bottom-align the glyphs of the line.
        for p in &mut line {
            p.y += tallest - sizes[p.index].1;
        }
        // Spread the room left over a broken line (not the last line, not
        // one ended by `\n`).
        if end != glyphs.len() && !by_newline && !line.is_empty() {
            let count = line.len() as i32;
            let extra = frame.width - frame.right_room - x;
            let (mut shift, mut acc) = (0, 0);
            for p in &mut line {
                p.x += shift;
                acc += extra;
                while acc >= count {
                    shift += 1;
                    acc -= count;
                }
            }
        }
        if page_full && line.is_empty() && page.is_empty() {
            // A glyph taller than the window: the engine would loop; drop it.
            start = end + 1;
            continue;
        }
        page.extend(line);
        y += frame.gap + tallest;
        start = end;
        if page_full {
            out.pages.push(std::mem::take(&mut page));
            y = frame.page_top;
        }
    }
    out.pages.push(page);
    out.end = y;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_text_keeps_words_whole() {
        let glyphs = parse_plain("Pretty: <yes> no\\nok", 28, 0);
        let text: String = glyphs.iter().map(|g| g.ch).collect();
        assert_eq!(text, "Pretty: <yes> no\nok");
        assert!(glyphs[16].newline);
        // "Pretty:" is one group, the space another, "<yes>" the next.
        assert_eq!(glyphs[0].group, glyphs[6].group);
        assert_ne!(glyphs[6].group, glyphs[7].group);
        assert_eq!(glyphs[8].group, glyphs[12].group);
        // Ten pixels a glyph, room for 12 a line: "Pretty: " then
        // "<yes> no" (the space before it left out).
        let f = Frame {
            left: 0,
            top: 0,
            page_top: 0,
            right_room: 0,
            bottom_room: 0,
            gap: 2,
            width: 120,
            height: 600,
        };
        let sizes = vec![(10, 28); glyphs.len()];
        let laid = layout_words(&glyphs, f, &sizes);
        let rows: Vec<(usize, i32, i32)> =
            laid.pages[0].iter().map(|p| (p.index, p.x, p.y)).collect();
        assert_eq!(rows[0], (0, 0, 0));
        assert_eq!(rows[8], (8, 0, 30));
        assert_eq!(rows.last().unwrap().2, 60);
        assert!(literal("Hola") && !literal("はい\n"));
    }

    fn frame() -> Frame {
        Frame {
            left: 84,
            top: 20,
            page_top: 20,
            right_room: 84,
            bottom_room: 4,
            gap: 4,
            width: 800,
            height: 152,
        }
    }

    #[test]
    fn markup_changes_size_and_is_not_drawn() {
        let g = parse("P25ギュP0ー1", 28, 80);
        let text: String = g.iter().map(|g| g.ch).collect();
        assert_eq!(text, "ギュー");
        assert_eq!(g[0].size, 53);
        assert_eq!(g[2].size, 28);
    }

    #[test]
    fn lines_hold_about_21_full_width_glyphs_and_pages_four_lines() {
        let text = "あ".repeat(100);
        let glyphs = parse(&text, 28, 80);
        let sizes: Vec<_> = glyphs.iter().map(|g| (g.size, g.size)).collect();
        let l = layout(&glyphs, frame(), &sizes);
        let first_line = l.pages[0].iter().filter(|p| p.y == 20).count();
        assert_eq!(first_line, 21, "glyphs on the first line");
        let lines: std::collections::BTreeSet<i32> = l.pages[0].iter().map(|p| p.y).collect();
        assert_eq!(lines.into_iter().collect::<Vec<_>>(), [20, 52, 84, 116]);
        assert_eq!(l.pages.len(), 2);
    }

    #[test]
    fn a_closing_mark_hangs_at_the_end() {
        // 21 glyphs fit; the 22nd is 。, which may hang.
        let text = format!("{}。いうえ", "あ".repeat(21));
        let glyphs = parse(&text, 28, 80);
        let sizes: Vec<_> = glyphs.iter().map(|g| (g.size, g.size)).collect();
        let l = layout(&glyphs, frame(), &sizes);
        let first: Vec<_> = l.pages[0].iter().filter(|p| p.y == 20).collect();
        assert_eq!(glyphs[first.last().unwrap().index].ch, '。');
    }
}
