//! What a card's notes say about each of its greetings.
//!
//! A card with several usually explains them in its notes, one line each and in their order, and
//! nothing in the card says that the two belong together. So this goes by the count: as many lines in a
//! row as there are greetings are about those, and anything else is only notes. A wrong line lit up
//! would be worse than none.

use std::sync::LazyLock;

use regress::Regex;

use crate::js;

/// A card's notes, around the lines about its greetings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Openings {
    pub before: String,
    /// One for each greeting, or none at all.
    pub lines: Vec<String>,
    pub after: String,
}

impl Openings {
    /// `greetings` is how many the card has, and not how many takes the message has: one that was
    /// written anew was never a greeting.
    pub fn read(notes: &str, greetings: usize) -> Self {
        static MARK: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^\s*(?:[-*+•]|\(?\d+[.):]|\d+\s+[-–—])\s+").expect("a pattern of our own"));
        let notes = notes.replace("\r\n", "\n").replace('\r', "\n");
        let lines: Vec<&str> = notes.split('\n').collect();
        let told = |lines: &[&str]| js::trim(&lines.join("\n")).to_owned();
        for run in runs(&lines).filter(|_| greetings > 1) {
            // "Scenarios:" usually stands right on top of them.
            let headed = run.len() == greetings + 1 && js::trim_end(lines[run.start]).ends_with([':', '：']);
            if run.len() != greetings && !headed {
                continue;
            }
            let start = run.start + usize::from(headed);
            let unmarked = |line: &&str| js::trim(&line[MARK.find(line).map_or(0, |mark| mark.end())..]).to_owned();
            let about: Vec<String> = lines[start..run.end].iter().map(unmarked).collect();
            if about.iter().all(|line| !line.is_empty()) {
                return Self { before: told(&lines[..start]), lines: about, after: told(&lines[run.end..]) };
            }
        }
        Self { before: told(&lines), ..Self::default() }
    }
}

/// Lines without an empty one between them.
fn runs<'l>(lines: &'l [&str]) -> impl Iterator<Item = std::ops::Range<usize>> + 'l {
    let mut at = 0;
    std::iter::from_fn(move || {
        let is_blank = |line: &&str| js::trim(line).is_empty();
        let start = at + lines[at..].iter().position(|line| !is_blank(line))?;
        let end = lines[start..].iter().position(is_blank).map_or(lines.len(), |length| start + length);
        at = end;
        Some(start..end)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(notes: &str, greetings: usize) -> (String, Vec<String>, String) {
        let Openings { before, lines, after } = Openings::read(notes, greetings);
        (before, lines, after)
    }

    #[test]
    fn as_many_lines_as_greetings_are_about_them() {
        let notes = "Three ways in, and one out.\n\nScenarios:\nthe form\n- a drawer\n3. after closing";
        assert_eq!(
            read(notes, 3),
            (
                "Three ways in, and one out.\n\nScenarios:".into(),
                vec!["the form".into(), "a drawer".into(), "after closing".into()],
                String::new()
            )
        );
        assert_eq!(read("- one\n* two\n3) three\n(4) four", 4).1, ["one", "two", "three", "four"]);
        assert_eq!(read("Notes:\r\none\r\ntwo\r\n\r\nWritten late.", 2).2, "Written late.");
        assert_eq!(read("one\ntwo\n\nlater\nlines", 2).1, ["one", "two"], "the first that fits");
    }

    #[test]
    fn anything_else_is_only_notes() {
        assert_eq!(read("one\ntwo\nthree", 4), ("one\ntwo\nthree".into(), vec![], String::new()));
        assert_eq!(read("one\ntwo\nthree", 2).1, Vec::<String>::new(), "too many, and none is a header");
        assert_eq!(read("Just the one.", 1).1, Vec::<String>::new());
        assert_eq!(read("  \n\n", 4), Default::default());
        assert_eq!(read("- \n- ", 2).0, "- \n-", "lines that say nothing");
    }
}
