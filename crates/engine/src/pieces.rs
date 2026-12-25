//! Messages, read and cut into pieces.
//!
//! The window draws a chat as one long list, and lays a row out in the frame it scrolls into view.
//! A page of text takes too long for that, so a row is a piece of a message: a few blocks that
//! belong together on screen and are quick to lay out.

use std::sync::Arc;
use std::thread;

use wackchatter_story::markdown::{Block, Link, Run, Words, read, read_arriving};

use crate::transcript::unique;

/// How many bytes of text a piece should have, more or less. One laid out in full is about a
/// third of a millisecond's work.
const PIECE: usize = 1_000;
/// Paragraphs longer than this are cut where a line was broken by hand.
const LONG: usize = 1_500;
/// A message of yours is in a bubble, which looks best whole.
const BUBBLE: usize = 4_000;
/// Fewer messages than this are read quicker than threads start.
const FEW: usize = 24;
const THREADS: usize = 4;

/// A message's blocks, cut into pieces. There is always one, even when nothing is in it.
pub type Pieces = Arc<[Vec<Block>]>;

/// Reads and cuts messages, given each with whether it is yours.
pub(crate) fn cut_all(texts: &[(Arc<str>, bool)]) -> Vec<Pieces> {
    let read = |(text, yours): &(Arc<str>, bool)| cut(read(text), *yours);
    if texts.len() < FEW {
        return texts.iter().map(read).collect();
    }
    // Long and short ones come mixed, so equal shares are about equal work.
    let shares = texts.chunks(texts.len().div_ceil(THREADS));
    thread::scope(|scope| {
        let crew: Vec<_> =
            shares.map(|share| scope.spawn(move || share.iter().map(read).collect::<Vec<_>>())).collect();
        crew.into_iter()
            .flat_map(|reader| reader.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    })
}

/// The same for a reply that is still being written.
pub(crate) fn cut_arriving(text: &str) -> Pieces {
    cut(read_arriving(text), false)
}

/// A number for each piece. One that is as it was keeps the number it had, so that only what is new has
/// to be laid out.
pub(crate) fn marked(old: Option<(&Pieces, &[u64])>, new: &Pieces, same_top: bool) -> Arc<[u64]> {
    let marks = new.iter().enumerate().map(|(n, piece)| {
        // Something may stand above the first one.
        let kept = old.filter(|(old, _)| old.get(n) == Some(piece) && (n > 0 || same_top));
        kept.and_then(|(_, marks)| marks.get(n).copied()).unwrap_or_else(unique)
    });
    marks.collect()
}

fn cut(blocks: Vec<Block>, yours: bool) -> Pieces {
    let mut pieces = vec![Vec::new()];
    let mut size = 0;
    let size_of_all: usize = blocks.iter().map(length).sum();
    if yours && size_of_all <= BUBBLE {
        return Arc::new([blocks]);
    }
    for block in blocks.into_iter().flat_map(shorten) {
        let more = length(&block);
        if size > 0 && size + more > PIECE {
            pieces.push(Vec::new());
            size = 0;
        }
        size += more;
        pieces.last_mut().expect("there is always one").push(block);
    }
    pieces.into()
}

/// How much work a block is, in bytes of text.
fn length(block: &Block) -> usize {
    /// What a block costs before there is any text in it.
    const EACH: usize = 20;
    EACH + match block {
        Block::Paragraph(words) | Block::Line(words) | Block::Heading(_, words) => words.text.len(),
        Block::Code(text) => text.len(),
        Block::Quote(blocks) => blocks.iter().map(length).sum(),
        Block::List(list) => list.items.iter().flat_map(|item| &item.blocks).map(length).sum(),
        Block::Table(rows) => rows.iter().flatten().map(|cell| EACH + cell.text.len()).sum(),
        Block::Rule => 0,
    }
}

/// Cuts a long paragraph into lines of its own, keeping its room for the last.
fn shorten(block: Block) -> Vec<Block> {
    let mut words = match block {
        Block::Paragraph(words) if words.text.len() > LONG => words,
        other => return vec![other],
    };
    let mut parts = Vec::new();
    while words.text.len() > LONG {
        let start = words.text.floor_char_boundary(PIECE * 3 / 4);
        let Some(at) = words.text[start..].find('\n') else { break };
        let rest = split(&mut words, start + at);
        parts.push(Block::Line(std::mem::replace(&mut words, rest)));
    }
    parts.push(Block::Paragraph(words));
    parts
}

/// Cuts words in two at a line break, which goes.
fn split(words: &mut Words, at: usize) -> Words {
    let from = at + 1;
    let rest = words.text.split_off(from);
    words.text.pop();
    fn part<T: Clone>(all: &mut Vec<T>, at: usize, range: impl Fn(&mut T) -> &mut std::ops::Range<usize>) -> Vec<T> {
        let mut after = Vec::new();
        all.retain_mut(|one| {
            let whole = range(one).clone();
            if whole.end > at + 1 {
                let mut later = one.clone();
                *range(&mut later) = whole.start.max(at + 1) - (at + 1)..whole.end - (at + 1);
                after.push(later);
            }
            range(one).end = whole.end.min(at);
            whole.start < whole.end.min(at)
        });
        after
    }
    Words {
        runs: part(&mut words.runs, at, |run: &mut Run| &mut run.range),
        speech: part(&mut words.speech, at, |quote| quote),
        links: part(&mut words.links, at, |link: &mut Link| &mut link.range),
        text: rest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(text: &str, yours: bool) -> Pieces {
        cut_all(&[(text.into(), yours)]).remove(0)
    }

    #[test]
    fn a_message_is_cut_between_blocks() {
        let paragraph = "She turned the lamp down. ".repeat(20);
        let text = [paragraph.trim(); 7].join("\n\n");
        let cut = pieces(&text, false);
        assert_eq!(cut.iter().map(Vec::len).collect::<Vec<_>>(), [1; 7]);
        let short = vec!["A line of about forty letters, or so."; 40].join("\n\n");
        let cut = pieces(&short, false);
        assert_eq!(cut.iter().map(Vec::len).sum::<usize>(), 40);
        assert!(cut.len() == 3 && cut[0].len() > 15, "{:?}", cut.iter().map(Vec::len).collect::<Vec<_>>());
        // Yours stays whole for much longer.
        assert_eq!(pieces(&short, true).len(), 1);
        assert_eq!(pieces("", false).len(), 1);
    }

    #[test]
    fn a_long_paragraph_is_cut_at_a_line_break() {
        let line = "*slowly* she said \"hello\" and [left](https://a.b)";
        let text = vec![line; 120].join("\n");
        let cut = pieces(&text, false);
        assert!(cut.len() > 2);
        let blocks: Vec<&Block> = cut.iter().flatten().collect();
        let (last, lines) = blocks.split_last().unwrap();
        assert!(matches!(last, Block::Paragraph(_)) && lines.iter().all(|block| matches!(block, Block::Line(_))));
        // Nothing went missing, and everything special is still over the same words.
        let [Block::Paragraph(whole)] = &read(&text)[..] else { panic!() };
        let parts: Vec<&Words> = blocks
            .iter()
            .map(|block| match block {
                Block::Line(words) | Block::Paragraph(words) => words,
                _ => panic!(),
            })
            .collect();
        assert_eq!(parts.iter().map(|words| words.text.as_str()).collect::<Vec<_>>().join("\n"), whole.text);
        assert_eq!(parts.iter().map(|words| words.runs.len()).sum::<usize>(), whole.runs.len());
        for words in parts {
            assert!(words.speech.iter().all(|quote| &words.text[quote.clone()] == "\"hello\""));
            assert!(words.links.iter().all(|link| &words.text[link.range.clone()] == "left"));
        }
    }

    #[test]
    fn many_come_out_in_order() {
        let texts: Vec<_> = (0..200).map(|n| (Arc::from(format!("message {n}")), false)).collect();
        for (n, pieces) in cut_all(&texts).iter().enumerate() {
            let Block::Paragraph(words) = &pieces[0][0] else { panic!() };
            assert_eq!(words.text, format!("message {n}"));
        }
    }
}
