//! What copying from the transcript gives: the words that were selected, drawn or not.

use std::fmt::Write;

use rune::VirtualDocumentCopyRange;
use wackchatter_engine::{Row, Transcript};
use wackchatter_story::markdown::Block;

use super::blocks::MESSAGE;
use super::plan::{self, Place};

/// A text as copying takes it. They come in the order they are drawn.
#[derive(Debug, PartialEq)]
struct Copied<'b> {
    text: &'b str,
    /// How many times to break the line between it and its neighbours, at least.
    breaks: usize,
    /// Its mark, or as much room as its item's mark takes, when it is copied from its start.
    before: String,
    /// In a table, after another cell of its row.
    beside: bool,
}

fn texts(blocks: &[Block]) -> Vec<Copied<'_>> {
    fn gather<'b>(blocks: &'b [Block], margin: &str, mark: &mut Option<String>, texts: &mut Vec<Copied<'b>>) {
        for block in blocks {
            let mut push = |text: &'b str, breaks: usize| {
                let before = mark.take().unwrap_or_else(|| margin.to_owned());
                texts.push(Copied { text, breaks, before, beside: false });
            };
            match block {
                Block::Paragraph(words) | Block::Heading(_, words) => push(&words.text, 2),
                Block::Line(words) => push(&words.text, 1),
                Block::Code(code) => push(code, 2),
                Block::Rule => {}
                Block::Quote(blocks) => gather(blocks, margin, mark, texts),
                Block::Table(rows) => {
                    let cells = rows.iter().flat_map(|row| row.iter().enumerate());
                    texts.extend(cells.map(|(n, cell)| Copied {
                        text: &cell.text,
                        breaks: 1,
                        before: String::new(),
                        beside: n > 0,
                    }));
                }
                Block::List(list) => {
                    for (n, item) in list.items.iter().enumerate() {
                        let own = match (list.from, item.ticked) {
                            (Some(from), _) => format!("{}. ", from.saturating_add(n as u32)),
                            (None, Some(true)) => "- [x] ".into(),
                            (None, Some(false)) => "- [ ] ".into(),
                            (None, None) => "- ".into(),
                        };
                        let inside = format!("{margin}{}", " ".repeat(own.len()));
                        // A list right at the start of an item stands on its line.
                        let mut mark = Some(mark.take().unwrap_or_else(|| margin.to_owned()) + &own);
                        gather(&item.blocks, &inside, &mut mark, texts);
                    }
                }
            }
        }
    }
    let mut all = Vec::new();
    gather(blocks, "", &mut None, &mut all);
    all
}

/// Where a selection starts or ends: which row of the list, which of its texts, and how far into it.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
struct End {
    row: usize,
    text: usize,
    at: usize,
}

/// Copies from one place in a chat to another, with the name of whoever says each message that is
/// copied from its start. `None` leaves it to what is drawn.
pub fn copy(chat: &Transcript, places: &[Place], range: &VirtualDocumentCopyRange) -> Option<String> {
    let end = |end: &rune::VirtualDocumentEndpoint| {
        // Reasoning's texts have other names. Copying from one is left to what is drawn.
        let text = end.child_path().rsplit('/').next()?.strip_prefix(MESSAGE)?.parse().ok()?;
        Some(End { row: end.row_index(), text, at: end.byte_offset() })
    };
    let rows = |row: usize| {
        let place = places.get(row)?;
        Some((plan::row(chat, place.message)?.as_ref(), place.piece))
    };
    gather(rows, end(range.start())?, end(range.end())?)
}

fn gather<'c>(rows: impl Fn(usize) -> Option<(&'c Row, usize)>, start: End, end: End) -> Option<String> {
    let mut copied = String::new();
    let mut breaks_before = 0;
    for row in start.row..=end.row {
        let (said, piece) = rows(row)?;
        for (n, one) in texts(said.pieces.get(piece)?).into_iter().enumerate() {
            let here = |end: End| (end.row, end.text) == (row, n);
            if (row, n) < (start.row, start.text) || (row, n) > (end.row, end.text) {
                continue;
            }
            let from = if here(start) { start.at.min(one.text.len()) } else { 0 };
            let to = if here(end) { end.at.min(one.text.len()) } else { one.text.len() };
            let text = one.text.get(from..to)?;
            let first_of_message = piece == 0 && n == 0;
            if copied.is_empty() {
                // One whole message, or part of one, needs no name.
                if start.row != end.row && first_of_message && from == 0 && rows(end.row)?.0.id != said.id {
                    let _ = write!(copied, "{}: ", said.name);
                }
            } else if first_of_message {
                let _ = write!(copied, "\n\n{}: ", said.name);
            } else if one.beside {
                copied.push('\t');
            } else {
                copied.extend(std::iter::repeat_n('\n', one.breaks.max(breaks_before)));
            }
            // A mark goes with the start of its text, unless that is all there is.
            if from == 0 && (start.row, start.text) != (end.row, end.text) {
                copied.push_str(&one.before);
            }
            copied.push_str(text);
            breaks_before = one.breaks;
        }
    }
    Some(copied)
}

#[cfg(test)]
mod tests {
    use wackchatter_story::markdown::read;

    use super::*;

    fn all(text: &str) -> Vec<(String, usize, bool)> {
        let blocks = read(text);
        texts(&blocks).into_iter().map(|one| (format!("{}{}", one.before, one.text), one.breaks, one.beside)).collect()
    }

    #[test]
    fn a_list_keeps_its_marks() {
        let line = |text: &str| (text.to_owned(), 1, false);
        assert_eq!(
            all("3. a\n4. b\n   - c\n     - d\n   - e"),
            [line("3. a"), line("4. b"), line("   - c"), line("     - d"), line("   - e")]
        );
        assert_eq!(all("- [x] done\n- - twice"), [line("- [x] done"), line("- - twice")]);
        assert_eq!(all("1. a\n\n   b"), [("1. a".to_owned(), 2, false), ("   b".to_owned(), 2, false)]);
    }

    #[test]
    fn cells_are_side_by_side() {
        assert_eq!(
            all("| a | b |\n| - | - |\n| 1 | 2 |")
                .into_iter()
                .map(|(text, _, beside)| (text, beside))
                .collect::<Vec<_>>(),
            [("a".to_owned(), false), ("b".to_owned(), true), ("1".to_owned(), false), ("2".to_owned(), true)]
        );
    }
}
