//! Counting tokens, the pieces a model reads and a provider bills.
//!
//! Counted the way OpenAI's models cut text up: exact for theirs, and a fair estimate for
//! everybody else's, which is where 3.3 and SillyTavern stand too. This is for what has to be
//! known before anything is sent: whether a chat still fits, and what each part of it takes up.
//! Afterwards the provider says what it counted itself.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::hash::BuildHasher;
use std::sync::{LazyLock, Mutex, PoisonError};

use finl_unicode::categories::CharacterCategories;
use rustc_hash::{FxBuildHasher, FxHashMap};

use crate::prompt::{Message, Role};

/// What a request costs before anything is in it: the start of the reply.
pub const REPLY: usize = 3;

/// Which of OpenAI's two word lists to count with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Cl100k,
    O200k,
}

impl Encoding {
    /// The one `model` reads, or the older of the two for models that aren't OpenAI's. `chosen` is
    /// the person's own setting, which wins.
    pub fn of(model: &str, chosen: &str) -> Self {
        match chosen {
            "o200k_base" => return Self::O200k,
            "cl100k_base" => return Self::Cl100k,
            _ => {}
        }
        // OpenRouter puts the maker in front.
        let id = model.to_lowercase();
        let id = id.rsplit('/').next().unwrap_or_default();
        let newer = ["gpt-4o", "gpt-4.1", "gpt-4.5", "gpt-5"].iter().any(|start| id.starts_with(start));
        let reasons = match id.as_bytes() {
            [b'o', b'1'..=b'9', rest @ ..] => matches!(rest, [] | [b'-' | b'.', ..]),
            _ => false,
        };
        if newer || reasons { Self::O200k } else { Self::Cl100k }
    }

    /// The tokens in a text.
    pub fn count(self, text: &str) -> usize {
        let words = self.words();
        Pieces { text, at: 0, encoding: self }.map(|piece| words.parts(piece.as_bytes())).sum()
    }

    fn words(self) -> &'static Words {
        static CL100K: LazyLock<Words> = LazyLock::new(|| Words::read(include_bytes!("tokens/cl100k.words")));
        static O200K: LazyLock<Words> = LazyLock::new(|| Words::read(include_bytes!("tokens/o200k.words")));
        match self {
            Self::Cl100k => &CL100K,
            Self::O200k => &O200K,
        }
    }
}

/// Counts for one encoding, remembering what it has counted: a chat's messages are the same from
/// one request to the next, and only the new ones need counting.
#[derive(Debug)]
pub struct Counter {
    encoding: Encoding,
    /// By what a text hashes to, which spares keeping every text a second time.
    known: Mutex<FxHashMap<u64, usize>>,
}

impl Counter {
    pub fn new(encoding: Encoding) -> Self {
        Self { encoding, known: Mutex::default() }
    }

    /// The tokens in a text.
    pub fn text(&self, text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }
        let key = FxBuildHasher.hash_one(text);
        let known = || self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = known().get(&key) {
            return *count;
        }
        let count = self.encoding.count(text);
        known().insert(key, count);
        count
    }

    /// The tokens a message takes: what it says, who says it, and three that hold it together.
    pub fn message(&self, message: &Message) -> usize {
        let role = match message.role {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        let name = message.name.as_ref().map_or(0, |name| self.text(name) + 1);
        3 + self.text(role) + self.text(&message.text) + name
    }

    /// The tokens a whole request takes.
    pub fn request(&self, messages: &[Message]) -> usize {
        REPLY + messages.iter().map(|message| self.message(message)).sum::<usize>()
    }
}

/// Every word an encoding has, with its place in the list.
struct Words(FxHashMap<&'static [u8], u32>);

impl Words {
    /// Reads a list `tools/words` packed: a length and that many bytes, over and over.
    fn read(mut packed: &'static [u8]) -> Self {
        let mut words = FxHashMap::with_capacity_and_hasher(200_000, FxBuildHasher);
        while let Some((&length, rest)) = packed.split_first() {
            let (word, rest) = rest.split_at(usize::from(length));
            words.insert(word, words.len() as u32);
            packed = rest;
        }
        Self(words)
    }

    /// How many tokens a piece of text becomes. It starts as single bytes, and of all neighbours
    /// that make a word together, the pair that comes first in the list is joined, until none do.
    fn parts(&self, piece: &[u8]) -> usize {
        if self.0.contains_key(piece) {
            return 1;
        }
        let end = piece.len();
        // For every part, by the byte it starts at: where the one before and the one after start,
        // and the place of the word it makes with the one after.
        let mut before: Vec<usize> = (0..end).map(|at| at.wrapping_sub(1)).collect();
        let mut after: Vec<usize> = (1..=end).collect();
        let mut place = vec![u32::MAX; end];
        let mut next = BinaryHeap::with_capacity(end);
        for at in 0..end - 1 {
            if let Some(&found) = self.0.get(&piece[at..at + 2]) {
                place[at] = found;
                next.push(Reverse((found, at)));
            }
        }
        let mut parts = end;
        while let Some(Reverse((found, at))) = next.pop() {
            // One of the two has been joined to something else since.
            if place[at] != found {
                continue;
            }
            let gone = after[at];
            after[at] = after[gone];
            if after[at] < end {
                before[after[at]] = at;
            }
            place[gone] = u32::MAX;
            parts -= 1;
            for at in [at, before[at]] {
                if at >= end {
                    continue;
                }
                let with = after[at];
                let found = if with < end { self.0.get(&piece[at..after[with]]).copied() } else { None };
                place[at] = found.unwrap_or(u32::MAX);
                if let Some(found) = found {
                    next.push(Reverse((found, at)));
                }
            }
        }
        parts
    }
}

/// What a character is to an encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Capital,
    Small,
    /// A letter with no capitals, as in Chinese or Arabic.
    Letter,
    /// An accent of its own, which goes on the character before it.
    Mark,
    Number,
    Break,
    Space,
    Other,
}

impl Kind {
    fn of(c: char) -> Self {
        match c {
            'a'..='z' => Self::Small,
            'A'..='Z' => Self::Capital,
            '0'..='9' => Self::Number,
            '\r' | '\n' => Self::Break,
            _ if c.is_whitespace() => Self::Space,
            _ if c.is_ascii() => Self::Other,
            _ if c.is_letter_lowercase() => Self::Small,
            _ if c.is_letter_uppercase() || c.is_letter_titlecase() => Self::Capital,
            _ if c.is_letter() => Self::Letter,
            _ if c.is_mark() => Self::Mark,
            _ if c.is_number() => Self::Number,
            _ => Self::Other,
        }
    }

    fn is_letter(self) -> bool {
        matches!(self, Self::Capital | Self::Small | Self::Letter)
    }

    fn is_space(self) -> bool {
        matches!(self, Self::Break | Self::Space)
    }

    /// What the newer encoding has among its capitals.
    fn is_upper(self) -> bool {
        matches!(self, Self::Capital | Self::Letter | Self::Mark)
    }

    /// What the newer encoding has among its small letters.
    fn is_lower(self) -> bool {
        matches!(self, Self::Small | Self::Letter | Self::Mark)
    }
}

/// Cuts a text where an encoding does before it looks for words: roughly at words, at every three
/// digits, and at runs of punctuation and of spaces.
///
/// OpenAI wrote both as a regular expression, which `answers/tokens.json` holds this to.
struct Pieces<'t> {
    text: &'t str,
    at: usize,
    encoding: Encoding,
}

impl<'t> Iterator for Pieces<'t> {
    type Item = &'t str;

    fn next(&mut self) -> Option<&'t str> {
        let start = self.at;
        let (first, second) = self.kind(start)?;
        let word = match self.encoding {
            Encoding::Cl100k => self.word(start, first, second),
            Encoding::O200k => self.cased_word(start, first, second),
        };
        self.at = match word {
            Some(end) => end,
            None if first == Kind::Number => self.run(start, 3, |kind| kind == Kind::Number),
            None => self.punctuation(start, second).unwrap_or_else(|| self.space(start)),
        };
        Some(&self.text[start..self.at])
    }
}

impl Pieces<'_> {
    /// What the character at `at` is, and where the next one starts.
    fn kind(&self, at: usize) -> Option<(Kind, usize)> {
        let c = self.text[at..].chars().next()?;
        Some((Kind::of(c), at + c.len_utf8()))
    }

    /// Where a run of one kind of character ends, after `most` of them at the latest.
    fn run(&self, start: usize, most: usize, belongs: impl Fn(Kind) -> bool) -> usize {
        let rest = &self.text[start..];
        let end = rest.char_indices().take(most).find(|&(_, c)| !belongs(Kind::of(c)));
        match end {
            Some((at, _)) => start + at,
            None => start + rest.chars().take(most).map(char::len_utf8).sum::<usize>(),
        }
    }

    /// Where an ending like `'s` or `'LL` stops, when there is one here.
    fn ending(&self, at: usize) -> Option<usize> {
        let mut rest = self.text[at..].strip_prefix('\'')?.chars();
        let first = rest.next()?;
        match first.to_ascii_lowercase() {
            's' | 'd' | 'm' | 't' | 'ſ' => Some(at + 1 + first.len_utf8()),
            'l' => rest.next().filter(|c| c.eq_ignore_ascii_case(&'l')).map(|_| at + 3),
            'v' | 'r' => rest.next().filter(|c| c.eq_ignore_ascii_case(&'e')).map(|_| at + 3),
            _ => None,
        }
    }

    /// An ending, or letters with whatever single character is in front of them.
    fn word(&self, start: usize, first: Kind, second: usize) -> Option<usize> {
        if let Some(end) = self.ending(start) {
            return Some(end);
        }
        let from = match first {
            Kind::Capital | Kind::Small | Kind::Letter => start,
            Kind::Break | Kind::Number => return None,
            _ => second,
        };
        let end = self.run(from, usize::MAX, Kind::is_letter);
        (end > from).then_some(end)
    }

    /// Letters that begin a new piece where a capital follows a small one, with whatever single
    /// character is in front and the ending behind.
    fn cased_word(&self, start: usize, first: Kind, second: usize) -> Option<usize> {
        let ahead = matches!(first, Kind::Space | Kind::Mark | Kind::Other).then_some(second);
        // Capitals and then small letters. Without a small one after them, the last character that
        // is both will do.
        let small = |from: usize| {
            let capitals = self.run(from, usize::MAX, Kind::is_upper);
            let end = self.run(capitals, usize::MAX, Kind::is_lower);
            if end > capitals {
                return Some(end);
            }
            let both = self.text[from..capitals].char_indices().rev().find(|&(_, c)| Kind::of(c).is_lower());
            both.map(|(at, c)| from + at + c.len_utf8())
        };
        let capitals = |from: usize| Some(self.run(from, usize::MAX, Kind::is_upper)).filter(|&end| end > from);
        let end = ahead
            .and_then(small)
            .or_else(|| small(start))
            .or_else(|| ahead.and_then(capitals))
            .or_else(|| capitals(start))?;
        Some(self.ending(end).unwrap_or(end))
    }

    /// Punctuation and everything else that is no letter, number or space, with the space in front
    /// and the line breaks behind.
    fn punctuation(&self, start: usize, second: usize) -> Option<usize> {
        let from = if self.text[start..].starts_with(' ') { second } else { start };
        let end = self.run(from, usize::MAX, |kind| matches!(kind, Kind::Mark | Kind::Other));
        if end == from {
            return None;
        }
        let slashes = self.encoding == Encoding::O200k;
        let behind = self.text[end..].bytes().take_while(|byte| match byte {
            b'\r' | b'\n' => true,
            b'/' => slashes,
            _ => false,
        });
        Some(end + behind.count())
    }

    /// Spaces: up to the last line break among them, or else all but the one that belongs to what
    /// follows.
    fn space(&self, start: usize) -> usize {
        let end = self.run(start, usize::MAX, Kind::is_space);
        let spaces = &self.text[start..end];
        let last = end == self.text.len();
        if last && self.encoding == Encoding::Cl100k {
            return end;
        }
        if let Some(at) = spaces.rfind(['\r', '\n']) {
            return start + at + 1;
        }
        match spaces.char_indices().next_back() {
            Some((at, _)) if at > 0 && !last => start + at,
            _ => end,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_name_their_encoding() {
        for model in ["gpt-4o-mini", "openai/gpt-5.2", "GPT-4.1", "o3", "openai/o1-mini", "o9.1"] {
            assert_eq!(Encoding::of(model, "auto"), Encoding::O200k, "{model}");
        }
        for model in ["gpt-4", "anthropic/claude-opus-5.6", "o1x", "olmo", "o0", "", "gpt-5/other"] {
            assert_eq!(Encoding::of(model, "auto"), Encoding::Cl100k, "{model}");
        }
        assert_eq!(Encoding::of("gpt-5", "cl100k_base"), Encoding::Cl100k);
    }

    #[test]
    fn a_long_run_without_a_break_is_quick() {
        let started = std::time::Instant::now();
        assert!(Encoding::Cl100k.count(&"la".repeat(200_000)) > 10_000);
        assert!(started.elapsed().as_secs() < 5);
    }

    #[test]
    fn a_text_counts_the_same_the_second_time() {
        let counter = Counter::new(Encoding::O200k);
        let first = counter.text("The lamp is lit.");
        assert_eq!((first, counter.text("The lamp is lit.")), (5, 5));
        assert_eq!(counter.request(&[]), REPLY);
    }
}
