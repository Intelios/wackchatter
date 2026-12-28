//! How a draft is coloured while somebody types it, so that it already looks as the chat will show
//! it. Only its colours: nothing may move while a person is typing in it.

use std::ops::Range;

use crate::dialogue::speech;
use crate::markdown::{Mark, marks};

/// What a part of a draft is. Where two meet, the later one here wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ink {
    /// Between asterisks.
    Act,
    /// Between quotes.
    Say,
    Code,
    Macro,
    /// The name of a command, which can only be the first thing in it.
    Command,
}

/// The parts of a draft that have a colour, in order and never overlapping.
pub fn ink(text: &str) -> Vec<(Range<usize>, Ink)> {
    let mut inks: Vec<Option<Ink>> = vec![None; text.len()];
    let mut paint = |range: Range<usize>, ink| {
        for at in &mut inks[range] {
            *at = (*at).max(Some(ink));
        }
    };

    let last_line = text.rfind('\n').map_or(0, |at| at + 1);
    let mut start = 0;
    for line in text.split('\n') {
        let mut stars = line.match_indices('*').map(|(at, _)| start + at);
        while let Some(open) = stars.next() {
            // The one that is still being typed has no end yet.
            paint(open..stars.next().map_or(start + line.len(), |close| close + 1), Ink::Act);
        }
        start += line.len() + 1;
    }

    let mut spoken = last_line;
    for quote in speech(text, &[]) {
        if quote.start >= last_line {
            spoken = quote.end;
        }
        paint(quote, Ink::Say);
    }
    if let Some(open) = text[spoken..].find(['"', '“']) {
        paint(spoken + open..text.len(), Ink::Say);
    }

    for code in code(text).0 {
        paint(code, Ink::Code);
    }
    let mut from = 0;
    while let Some(open) = text[from..].find("{{").map(|at| from + at) {
        let inside = open + 2;
        match text[inside..].find(['{', '}', '\n']).map(|at| inside + at) {
            Some(end) if text[end..].starts_with("}}") => {
                from = end + 2;
                paint(open..from, Ink::Macro);
            }
            _ => from = open + 1,
        }
    }
    if let Some(name) = text.strip_prefix('/') {
        let end = name.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_').unwrap_or(name.len());
        paint(0..end + 1, Ink::Command);
    }

    let mut parts: Vec<(Range<usize>, Ink)> = Vec::new();
    for (at, ink) in inks.into_iter().enumerate() {
        let Some(ink) = ink else { continue };
        match parts.last_mut() {
            Some((range, last)) if range.end == at && *last == ink => range.end += 1,
            _ => parts.push((at..at + 1, ink)),
        }
    }
    parts
}

/// How a part of a finished text looks where it is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shade {
    pub ink: Option<Ink>,
    pub strong: bool,
    pub slanted: bool,
}

/// The parts of a finished text that look like something, in order and never overlapping: what a chat
/// makes of it, with the marks that say so still there.
pub fn shades(text: &str) -> Vec<(Range<usize>, Shade)> {
    let mut shades = vec![Shade::default(); text.len()];
    let mut code = Vec::new();
    for (range, mark) in marks(text) {
        for shade in &mut shades[range.clone()] {
            match mark {
                Mark::Emphasis => (shade.slanted, shade.ink) = (true, shade.ink.max(Some(Ink::Act))),
                Mark::Strong | Mark::Heading => shade.strong = true,
                Mark::Code => *shade = Shade { ink: Some(Ink::Code), ..Shade::default() },
            }
        }
        if mark == Mark::Code {
            code.push(range);
        }
    }
    let paint = |shades: &mut [Shade], range: Range<usize>, ink| {
        shades[range].iter_mut().for_each(|shade| shade.ink = shade.ink.max(Some(ink)));
    };
    code.sort_by_key(|range| range.start);
    for quote in speech(text, &code) {
        paint(&mut shades, quote, Ink::Say);
    }
    for (range, _) in ink(text).into_iter().filter(|(_, ink)| *ink == Ink::Macro) {
        paint(&mut shades, range, Ink::Macro);
    }
    let mut parts: Vec<(Range<usize>, Shade)> = Vec::new();
    for (at, shade) in shades.into_iter().enumerate().filter(|(_, shade)| *shade != Shade::default()) {
        match parts.last_mut() {
            Some((range, last)) if range.end == at && *last == shade => range.end += 1,
            _ => parts.push((at..at + 1, shade)),
        }
    }
    parts
}

/// Where there is code: between backticks on a line, and whole lines between two fences. Good
/// enough while somebody types; `markdown` reads what was sent. Also whether the last fence is still
/// open.
pub(crate) fn code(text: &str) -> (Vec<Range<usize>>, bool) {
    let mut found = Vec::new();
    let mut fence: Option<&str> = None;
    let mut rest = text;
    while !rest.is_empty() {
        // Windows ends a line with both.
        let end = rest.find(['\n', '\r']).map(|at| at + if rest[at..].starts_with("\r\n") { 2 } else { 1 });
        let start = text.len() - rest.len();
        let (line, after) = rest.split_at(end.unwrap_or(rest.len()));
        let whole = start..start + line.len();
        rest = after;
        let edge = line.trim_start_matches(char::is_whitespace);
        let indent = line[..line.len() - edge.len()].chars().count();
        let run = |mark: char| &edge[..edge.len() - edge.trim_start_matches(mark).len()];
        let opens = [run('`'), run('~')].into_iter().find(|run| indent <= 3 && run.len() >= 3);
        match (fence, opens) {
            (Some(open), _) => {
                found.push(whole);
                if opens.is_some_and(|close| close.starts_with(open)) {
                    fence = None;
                }
            }
            (None, Some(open)) => {
                found.push(whole);
                fence = Some(open);
            }
            (None, None) => {
                let mut at = 0;
                while let Some(open) = line[at..].find('`').map(|found| at + found) {
                    let inside = line.len() - line[open..].trim_start_matches('`').len();
                    let marks = &line[open..inside];
                    at = inside;
                    if let Some(close) = line[inside..].find(marks) {
                        at = inside + close + marks.len();
                        found.push(whole.start + open..whole.start + at);
                    }
                }
            }
        }
    }
    (found, fence.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inks(text: &str) -> Vec<(&str, Ink)> {
        ink(text).into_iter().map(|(range, ink)| (&text[range], ink)).collect()
    }

    #[test]
    fn what_a_draft_is_made_of() {
        use Ink::*;
        assert_eq!(inks("*She waves.* \"Hello,\" she said."), [("*She waves.*", Act), ("\"Hello,\"", Say)]);
        assert_eq!(inks("*he said \"no\" twice*"), [("*he said ", Act), ("\"no\"", Say), (" twice*", Act)]);
        assert_eq!(inks("`\"x\"` and {{char}}"), [("`\"x\"`", Code), ("{{char}}", Macro)]);
        assert_eq!(inks("/hide 3-5"), [("/hide", Command)]);
        assert_eq!(inks("see /hide"), []);
        assert_eq!(inks("```\n\"a\" *b*\n```\n*c*"), [("```\n\"a\" *b*\n```\n", Code), ("*c*", Act)]);
        assert_eq!(inks(""), []);
    }

    #[test]
    fn a_finished_text_looks_as_a_chat_would_show_it() {
        let seen = |text: &str| -> Vec<(String, String)> {
            let look = |shade: Shade| {
                let ink = shade.ink.map_or_else(String::new, |ink| format!("{ink:?}"));
                [ink.as_str(), if shade.strong { "bold" } else { "" }, if shade.slanted { "slanted" } else { "" }]
                    .into_iter()
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            shades(text).into_iter().map(|(at, shade)| (text[at].to_owned(), look(shade))).collect()
        };
        let is = |text: &str, all: &[(&str, &str)]| {
            let all: Vec<_> = all.iter().map(|(words, look)| ((*words).to_owned(), (*look).to_owned())).collect();
            assert_eq!(seen(text), all, "{text}");
        };
        is("*She waves.* \"Hello,\" she said.", &[("*She waves.*", "Act slanted"), ("\"Hello,\"", "Say")]);
        is(
            "*he said “no” to {{user}}*",
            &[
                ("*he said ", "Act slanted"),
                ("“no”", "Say slanted"),
                (" to ", "Act slanted"),
                ("{{user}}", "Macro slanted"),
                ("*", "Act slanted"),
            ],
        );
        is("**Age:** 51\n* ink\n* wax", &[("**Age:**", "bold")]);
        is("5 * 3 and *not closed", &[]);
        is("## Manner\nDry. é *ü*", &[("## Manner", "bold"), ("*ü*", "Act slanted")]);
        is("one\r\n\r\n*two\r\nlines*", &[("*two\r\nlines*", "Act slanted")]);
        is("`\"x\"` \"y\"", &[("`\"x\"`", "Code"), ("\"y\"", "Say")]);
        is("", &[]);
    }

    #[test]
    fn what_is_still_being_typed_has_its_colour_already() {
        use Ink::*;
        assert_eq!(inks("*She wav"), [("*She wav", Act)]);
        assert_eq!(inks("“Hel"), [("“Hel", Say)]);
        assert_eq!(inks("\"One.\" \"Tw"), [("\"One.\"", Say), ("\"Tw", Say)]);
        // Only on the last line: above it, it was never closed.
        assert_eq!(inks("\"One\nTwo"), []);
        assert_eq!(inks("*One\nTwo"), [("*One", Act)]);
    }
}
