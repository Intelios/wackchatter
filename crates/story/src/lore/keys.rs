//! Looking for an entry's keys in what was said.
//!
//! SillyTavern's own rules, with two that look like mistakes and that books were written against:
//!
//! - A key of more than one word is looked for anywhere, so `red dragon` is in `bored dragonfly`.
//! - A letter of any other alphabet counts as a gap between words, accented ones included.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

use regress::{Flags, Regex};

use super::{Entry, logic};
use crate::chat::Message;
use crate::js;

/// In front of every message, so that a key at the start of one is found the same way in all of
/// them, and none reaches from one into the next.
const START: &str = "\u{1}";

/// A text to look in, and the same in small letters, which is where most keys are looked for.
pub(super) struct Haystack {
    text: String,
    small: OnceCell<String>,
}

impl Haystack {
    fn new(text: String) -> Self {
        Self { text, small: OnceCell::new() }
    }

    fn small(&self) -> &str {
        self.small.get_or_init(|| self.text.to_lowercase())
    }
}

/// What was said, newest first, and whatever entries that fired have added to it.
pub(super) struct Said<'m> {
    lines: Vec<(Haystack, &'m Message)>,
    added: Vec<String>,
    /// By how many messages it reaches back. An entry can have a reach of its own.
    joined: HashMap<usize, Rc<Haystack>>,
}

impl<'m> Said<'m> {
    /// A hidden message sets nothing off: what it says would reach the model by another way. A
    /// blank one takes no place. `names` puts who said it in front, when the prompt will.
    pub fn new(messages: &'m [Message], names: bool) -> Self {
        let lines = messages.iter().rev().filter(|message| !message.hidden).filter_map(|message| {
            let text = js::trim(message.text());
            let name = if names { format!("{}: ", message.name) } else { String::new() };
            (!text.is_empty()).then(|| (Haystack::new(format!("{START}{name}{text}")), message))
        });
        Self { lines: lines.collect(), added: Vec::new(), joined: HashMap::new() }
    }

    /// Adds an entry's text, which the entries of the next round may find their keys in.
    pub fn add(&mut self, text: &str) {
        self.added.push(text.to_owned());
        self.joined.clear();
    }

    /// The last `reach` messages and everything added. Nothing at all for a reach of nought: that
    /// is an entry that doesn't look.
    pub fn within(&mut self, reach: f64) -> Option<Rc<Haystack>> {
        let reach = (reach >= 1.0).then_some(reach as usize)?;
        let joined = self.joined.entry(reach.min(self.lines.len())).or_insert_with(|| {
            let said = self.lines.iter().take(reach).map(|(line, _)| line.text.clone());
            let added = self.added.iter().map(|text| format!("{START}{text}"));
            Rc::new(Haystack::new(said.chain(added).collect::<Vec<_>>().join("\n")))
        });
        (!joined.text.is_empty()).then(|| joined.clone())
    }

    /// The newest message in reach that has a key in it, and how far back that is.
    pub fn find(&self, reach: f64, keys: &mut Keys, key: &str, how: How) -> Option<(usize, &'m Message)> {
        let reach = reach.max(0.0) as usize;
        let found = self.lines.iter().take(reach).position(|(line, _)| keys.is_in(line, key, how))?;
        Some((found, self.lines[found].1))
    }
}

/// How strictly a key is looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct How {
    pub case: bool,
    pub words: bool,
}

/// Keys that are patterns, each read once.
#[derive(Default)]
pub(super) struct Keys(HashMap<String, Option<Regex>>);

impl Keys {
    /// The first of an entry's keys that is there.
    pub fn first<'k>(&mut self, said: &Haystack, keys: &[&'k str], how: How) -> Option<&'k str> {
        keys.iter().copied().find(|key| self.is_in(said, key, how))
    }

    /// Whether an entry's second list of keys lets it through. An empty one always does.
    pub fn second(&mut self, said: &Haystack, entry: &Entry, how: How) -> bool {
        let keys = entry.texts("keysecondary");
        if keys.is_empty() {
            return true;
        }
        let mut is_in = |key: &&str| self.is_in(said, key, how);
        match entry.number("selectiveLogic") as u8 {
            logic::ANY => keys.iter().any(&mut is_in),
            logic::ALL => keys.iter().all(&mut is_in),
            logic::NONE => !keys.iter().any(&mut is_in),
            logic::NOT_ALL => !keys.iter().all(&mut is_in),
            _ => true,
        }
    }

    /// Whether a key is in a text. A pattern decides for itself about capitals and whole words.
    fn is_in(&mut self, said: &Haystack, key: &str, how: How) -> bool {
        let key = js::trim(key);
        // One comma too many mustn't leave an entry that is always on.
        if key.is_empty() {
            return false;
        }
        if key.starts_with('/') {
            let pattern = self.0.entry(key.to_owned()).or_insert_with(|| pattern(key));
            if let Some(pattern) = pattern {
                return pattern.find(&said.text).is_some();
            }
        }
        let small;
        let (said, key) = if how.case {
            (&*said.text, key)
        } else {
            small = key.to_lowercase();
            (said.small(), &*small)
        };
        if !how.words || key.contains(js::is_space) { said.contains(key) } else { is_a_word(said, key) }
    }
}

/// Whether `word` stands on its own somewhere in `text`.
fn is_a_word(text: &str, word: &str) -> bool {
    let inside = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    let step = word.chars().next().map_or(1, char::len_utf8);
    let mut from = 0;
    while let Some(at) = text[from..].find(word).map(|at| from + at) {
        if !inside(text[..at].chars().next_back()) && !inside(text[at + word.len()..].chars().next()) {
            return true;
        }
        // Two finds can share characters, when the word has gaps of its own.
        from = at + step;
    }
    false
}

/// Reads a `/pattern/flags` key. `None` is a key that only looks like one, or a pattern that
/// doesn't work, and both are looked for as they are written.
fn pattern(key: &str) -> Option<Regex> {
    let rest = key.strip_prefix('/')?;
    // The first slash after which there is nothing but flags.
    let known = |flags: &str| flags.chars().all(|flag| "gimsuy".contains(flag));
    let end = rest.match_indices('/').map(|(at, _)| at).find(|&at| at > 0 && known(&rest[at + 1..]))?;
    let (body, flags) = (&rest[..end], &rest[end + 1..]);
    // Any slash before that has to be escaped, as in every other tool.
    let bare = |at: usize| !body[..at].ends_with('\\');
    if body.match_indices('/').any(|(at, _)| bare(at)) {
        return None;
    }
    // A browser refuses a flag that is there twice, and then the key is ordinary text.
    if flags.chars().enumerate().any(|(i, flag)| flags[..i].contains(flag) && !matches!(flag, 'g' | 'y')) {
        return None;
    }
    let flag = |letter| flags.contains(letter);
    let options =
        Flags { icase: flag('i'), multiline: flag('m'), dot_all: flag('s'), unicode: flag('u'), ..Flags::default() };
    Regex::with_flags(&body.replace("\\/", "/"), options).ok()
}
