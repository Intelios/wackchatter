//! A summary as it is read: in its sections, with what is new in it.

use std::collections::HashSet;
use std::ops::Range;

use crate::js;

/// What stands under one heading.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    /// `None` for what comes before the first heading.
    pub title: Option<String>,
    /// As it was written.
    pub body: String,
}

/// How much of a line is new since the version before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    New,
    /// Most of it was there, in other words.
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bit {
    Strong,
    Slanted,
}

/// A line under a heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// One of a list, rather than a sentence of its own.
    pub item: bool,
    /// Without what marks it as one of a list.
    pub text: String,
}

/// The heading a line is, if it is one.
fn heading(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("##").filter(|rest| rest.starts_with(js::is_space))?;
    Some(js::trim(rest)).filter(|title| !title.is_empty())
}

pub fn sections(text: &str) -> Vec<Section> {
    let mut all = Vec::new();
    let (mut title, mut lines): (Option<String>, Vec<&str>) = (None, Vec::new());
    let mut close = |title: Option<String>, lines: &[&str]| {
        let body = js::trim(&lines.join("\n")).to_owned();
        if title.is_some() || !body.is_empty() {
            all.push(Section { title, body });
        }
    };
    for line in text.split('\n') {
        match heading(line) {
            Some(next) => {
                close(title.replace(next.to_owned()), &lines);
                lines.clear();
            }
            None => lines.push(line),
        }
    }
    close(title, &lines);
    all
}

/// The text with something else under one of its headings. The others stay as they are.
pub fn with_section(text: &str, section: usize, body: &str) -> String {
    let written = |(n, one): (usize, Section)| {
        let body = js::trim(if n == section { body } else { &one.body });
        match one.title {
            None => body.to_owned(),
            Some(title) if body.is_empty() => format!("## {title}"),
            Some(title) => format!("## {title}\n{body}"),
        }
    };
    let all = sections(text).into_iter().enumerate().map(written).filter(|one| !one.is_empty());
    all.collect::<Vec<_>>().join("\n\n")
}

impl Section {
    pub fn lines(&self) -> Vec<Line> {
        let lines = self.body.split('\n').map(js::trim).filter(|line| !line.is_empty());
        lines
            .map(|line| match unmarked(line) {
                Some(text) => Line { item: true, text: text.to_owned() },
                None => Line { item: false, text: line.to_owned() },
            })
            .collect()
    }
}

/// What follows the mark of a list, if a line begins with one.
fn unmarked(line: &str) -> Option<&str> {
    let rest = match line.strip_prefix(['-', '*', '•']) {
        Some(rest) => rest,
        None => {
            let rest = line.trim_start_matches(|letter: char| letter.is_ascii_digit());
            if rest.len() == line.len() {
                return None;
            }
            rest.strip_prefix(['.', ')'])?
        }
    };
    rest.starts_with(js::is_space).then(|| js::trim(rest))
}

impl Line {
    /// The text without its stars, and what they were around. A summary uses no other markdown.
    pub fn drawn(&self) -> (String, Vec<(Range<usize>, Bit)>) {
        let (mut out, mut bits) = (String::with_capacity(self.text.len()), Vec::new());
        let mut rest = &*self.text;
        while let Some(at) = rest.find('*') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let Some((inside, bit, length)) = strong(rest).or_else(|| slanted(rest)) else {
                out.push('*');
                rest = &rest[1..];
                continue;
            };
            let start = out.len();
            out.push_str(inside);
            bits.push((start..out.len(), bit));
            rest = &rest[length..];
        }
        (out + rest, bits)
    }
}

/// `**…**`: at least one letter, up to the first pair of stars after it.
fn strong(text: &str) -> Option<(&str, Bit, usize)> {
    let rest = text.strip_prefix("**")?;
    let first = rest.chars().next()?.len_utf8();
    let end = first + rest[first..].find("**")?;
    Some((&rest[..end], Bit::Strong, end + 4))
}

/// `*…*` with no star and no space at either end of it.
fn slanted(text: &str) -> Option<(&str, Bit, usize)> {
    let rest = text.strip_prefix('*')?;
    let end = rest.find('*')?;
    let inside = &rest[..end];
    let spaced = inside.starts_with(js::is_space) || inside.ends_with(js::is_space);
    (!inside.is_empty() && !spaced).then_some((inside, Bit::Slanted, end + 2))
}

/// The words of a line, for telling how much of it is the same.
fn words(text: &str) -> HashSet<String> {
    let text = text.to_lowercase();
    let words = text.split(|letter: char| !(letter.is_alphanumeric() || letter == '\''));
    words.filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

/// What of every line of these sections wasn't there before. A line that shares half its words with
/// one that went missing under the same heading was changed. Any other is new.
pub fn changes(now: &[Section], before: &[Section]) -> Vec<Vec<Option<Change>>> {
    let compare = |section: &Section| {
        let lines = |section: &Section| section.lines().into_iter().map(|line| line.text).collect::<Vec<_>>();
        let mine = lines(section);
        let title = section.title.as_deref().unwrap_or_default();
        // The last of two that are called the same.
        let old = before.iter().rfind(|old| old.title.as_deref().unwrap_or_default() == title);
        let old = old.map(lines).unwrap_or_default();
        let gone: Vec<HashSet<String>> =
            old.iter().filter(|line| !mine.contains(line)).map(|line| words(line)).collect();
        let change = |line: &String| {
            if old.contains(line) {
                return None;
            }
            let mine = words(line);
            let near = |other: &HashSet<String>| {
                let least = mine.len().min(other.len());
                least > 0 && mine.intersection(other).count() * 2 >= least
            };
            Some(if gone.iter().any(near) { Change::Changed } else { Change::New })
        };
        mine.iter().map(change).collect()
    };
    now.iter().map(compare).collect()
}
