//! Text that is still being written.
//!
//! Emphasis only counts once it is closed. Read as it comes, every `*She waves*` would stand there
//! upright with its asterisk, and tip over when the second one arrives.

use super::{Block, Words, read};
use crate::ink::code;

/// Reads a message that isn't finished, as if the emphasis it is in the middle of ended here.
pub fn read_arriving(text: &str) -> Vec<Block> {
    let text = text.trim_end();
    let (gaps, fenced) = code(text);
    if fenced {
        return read(text);
    }
    // Asterisks at the very end open something nobody has seen yet, or are part of what closes the
    // rest. Either way they aren't words.
    let said = text.trim_end_matches('*').trim_end();
    let said = if said.ends_with('\\') { text } else { said };
    let open = open(said, |at| gaps.iter().any(|gap| gap.contains(&at)));
    let blocks = read(&open.iter().rev().fold(said.to_owned(), |text, mark| text + mark));
    // One that couldn't have been an opening after all would leave what was added in plain sight.
    let added = !open.is_empty() && blocks.last().and_then(end).is_some_and(|words| words.text.ends_with('*'));
    if added { read(said) } else { blocks }
}

/// The emphasis that hasn't been closed yet, the outermost first.
fn open(text: &str, in_code: impl Fn(usize) -> bool) -> Vec<&'static str> {
    let mut open: Vec<&'static str> = Vec::new();
    let mut start = 0;
    let mut after_blank = true;
    for line in text.split_inclusive('\n') {
        // It never runs from one paragraph, or one point of a list, into another.
        if after_blank || starts_something(line) {
            open.clear();
        }
        after_blank = line.trim().is_empty();
        let mut at = 0;
        while let Some(found) = line[at..].find('*').map(|found| at + found) {
            let end = line.len() - line[found..].trim_start_matches('*').len();
            at = end;
            let before = line[..found].chars().next_back();
            let after = line[end..].chars().next();
            if before == Some('\\') || in_code(start + found) {
                continue;
            }
            let space = |letter: Option<char>| letter.is_none_or(char::is_whitespace);
            let mark = |letter: Option<char>| letter.is_some_and(|c| !c.is_alphanumeric() && !c.is_whitespace());
            let mut stars = end - found;
            if !space(before) && (!mark(before) || space(after) || mark(after)) {
                while let Some(last) = open.last().filter(|last| last.len() <= stars) {
                    stars -= last.len();
                    open.pop();
                }
            }
            if !space(after) && (!mark(after) || space(before) || mark(before)) {
                for mark in ["**", "*"] {
                    if stars >= mark.len() {
                        stars -= mark.len();
                        open.push(mark);
                    }
                }
            }
        }
        start += line.len();
    }
    open
}

/// Whether a line is something else than more of the paragraph above it.
fn starts_something(line: &str) -> bool {
    let line = line.trim_start();
    let number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let marked = |line: &str, marks: &[char]| line.strip_prefix(marks).is_some_and(|rest| rest.starts_with(' '));
    line.starts_with(['#', '>', '|'])
        || marked(line, &['-', '*', '+'])
        || number.len() < line.len() && marked(number, &['.', ')'])
}

/// The last words there are.
fn end(block: &Block) -> Option<&Words> {
    match block {
        Block::Paragraph(words) | Block::Line(words) | Block::Heading(_, words) => Some(words),
        Block::Quote(blocks) => blocks.last().and_then(end),
        Block::List(list) => list.items.last().and_then(|item| item.blocks.last()).and_then(end),
        Block::Table(rows) => rows.last().and_then(|row| row.last()),
        Block::Code(_) | Block::Rule => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words, with a mark around each run for how it looks.
    fn looks(text: &str) -> String {
        let blocks = read_arriving(text);
        let lines = blocks.iter().map(|block| {
            let Some(words) = end(block) else { return format!("{block:?}") };
            let mut out = String::new();
            let mut at = 0;
            for run in &words.runs {
                let mark = match (run.look.strong, run.look.slanted) {
                    (true, true) => "±",
                    (true, false) => "#",
                    (false, true) => "/",
                    (false, false) => "",
                };
                out += &format!("{}{mark}{}{mark}", &words.text[at..run.range.start], &words.text[run.range.clone()]);
                at = run.range.end;
            }
            out + &words.text[at..]
        });
        lines.collect::<Vec<_>>().join("|")
    }

    #[test]
    fn emphasis_shows_before_it_is_closed() {
        assert_eq!(looks("*She wav"), "/She wav/");
        assert_eq!(looks("Fine. *She waves at **no"), "Fine. /She waves at /±no±");
        assert_eq!(looks("**Loud"), "#Loud#");
        assert_eq!(looks("***Both"), "±Both±");
        assert_eq!(looks("*She waves.*\n\nOne\n\n*Tw"), "/She waves./|One|/Tw/");
        assert_eq!(looks("- *one*\n- *tw"), "/tw/");
        // A space at the end would keep a closing asterisk from closing anything.
        assert_eq!(looks("*She "), "/She/");
    }

    #[test]
    fn an_asterisk_at_the_end_is_never_seen() {
        for (text, seen) in [
            ("She nods. *", "She nods."),
            ("*", ""),
            ("*She waves*", "/She waves/"),
            ("**Loud*", "#Loud#"),
            ("***Both**", "±Both±"),
            ("*a* and *", "/a/ and"),
            ("One\\*", "One*"),
        ] {
            assert_eq!(looks(text), seen, "{text}");
        }
    }

    #[test]
    fn what_was_never_emphasis_is_left_alone() {
        assert_eq!(looks("5 * 3 is 15"), "5 * 3 is 15");
        assert_eq!(looks("a*\"b"), "a*\"b");
        // Never closed, and its paragraph is over.
        assert_eq!(looks("*One\n\nTwo"), "*One|Two");
        assert_eq!(looks("```\n*a"), "Code(\"*a\")");
        assert_eq!(looks("*see `x`"), "/see //x/");
        assert_eq!(looks("`*x` y"), "*x y");
    }

    #[test]
    fn nothing_is_ever_left_out_on_the_way() {
        const TEXT: &str = "*She sets the lamp down, **hard**, and looks at you.* \"It's *late*,\" she says. \"Go.\"\n\n\
                            1. **One** thing\n2. *Two* things\n\n> *Quiet* now\n\n5 * 3 * 2";
        let words = |blocks: &[Block]| -> String {
            fn all(blocks: &[Block], out: &mut String) {
                for block in blocks {
                    match block {
                        Block::Quote(blocks) => all(blocks, out),
                        Block::List(list) => list.items.iter().for_each(|item| all(&item.blocks, out)),
                        other => out.push_str(end(other).map_or("", |words| &words.text)),
                    }
                }
            }
            let mut out = String::new();
            all(blocks, &mut out);
            out.chars().filter(|c| c.is_alphabetic()).collect()
        };
        let whole = words(&read(TEXT));
        for (at, _) in TEXT.char_indices() {
            let so_far = words(&read_arriving(&TEXT[..at]));
            assert!(whole.starts_with(&so_far), "{:?} came out as {so_far}", &TEXT[..at]);
            assert_eq!(so_far.len(), TEXT[..at].chars().filter(|c| c.is_alphabetic()).count(), "{:?}", &TEXT[..at]);
        }
    }
}
