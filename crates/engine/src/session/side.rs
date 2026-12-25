//! A side chat, as the window sees it and as it is kept beside its session.

use std::ops::Range;
use std::sync::Arc;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::Drafting;
use crate::service::Picked;

/// What somebody does in a side chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aside {
    /// Ask this. The first question begins one, which sees everything as it is then.
    Say(String),
    /// Have the last question answered once more.
    Again,
    Stop,
    /// Throw all of it away. The next one sees everything as it is by then.
    Fresh,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spoken {
    pub yours: bool,
    pub text: Arc<str>,
    /// The model that said it, by the name people have for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<Arc<str>>,
    /// It was stopped, or broke off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

/// All of a side chat, as its file has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub taken: Timestamp,
    /// How far the session had come by then.
    pub from: usize,
    /// What the model is shown of the session. It stays as it was, or nothing of it would be cached.
    pub background: String,
    pub said: Vec<Spoken>,
}

/// The side chat of the session on screen.
#[derive(Clone, Debug, Default)]
pub struct Beside {
    /// When what it sees was taken. `None` before anything was asked.
    pub taken: Option<Timestamp>,
    /// The session has gone on since.
    pub behind: bool,
    pub said: Arc<[Spoken]>,
    pub live: Option<Arc<Drafting>>,
    /// Why there is no answer.
    pub trouble: Option<Arc<str>>,
    /// Who answers. It never is the chat's model unless somebody picked that one here too.
    pub model: Option<Picked>,
}

/// A reply in parts: its own words, and the texts it gives to be used as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Words(&'a str),
    /// What stands in a code block.
    Text(&'a str),
}

/// Takes a reply apart at its code blocks. One that hasn't ended yet goes to the end.
pub fn pieces(reply: &str) -> Vec<Piece<'_>> {
    let mut found: Vec<(bool, Range<usize>)> = Vec::new();
    // Where the piece begins, and how many ticks opened the block it is in.
    let (mut from, mut fence): (usize, Option<usize>) = (0, None);
    let mut at = 0;
    for line in reply.split_inclusive('\n') {
        let begins = at;
        at += line.len();
        let bare = line.trim();
        let ticks = bare.len() - bare.trim_start_matches('`').len();
        match fence {
            None if ticks >= 3 && !bare[ticks..].contains('`') => {
                found.push((false, from..begins));
                (from, fence) = (at, Some(ticks));
            }
            Some(open) if ticks >= open && ticks == bare.len() => {
                found.push((true, from..begins));
                (from, fence) = (at, None);
            }
            _ => {}
        }
    }
    found.push((fence.is_some(), from..reply.len()));
    let pieces = found.into_iter().map(|(is_text, range)| match (is_text, &reply[range]) {
        (true, text) => Piece::Text(text.trim_end()),
        (false, words) => Piece::Words(words.trim()),
    });
    pieces
        .filter(|piece| !matches!(piece, Piece::Words(words) | Piece::Text(words) if words.trim().is_empty()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_comes_apart_at_its_code_blocks() {
        use Piece::{Text, Words};
        assert_eq!(pieces("Just words."), [Words("Just words.")]);
        assert_eq!(
            pieces("For her name:\n\n```text\nHester\n  Quill\n```\n\nOr:\n````\n```\nMira\n````"),
            [Words("For her name:"), Text("Hester\n  Quill"), Words("Or:"), Text("```\nMira")]
        );
        // While it is still written.
        assert_eq!(pieces("One.\n```\nTwo"), [Words("One."), Text("Two")]);
        assert!(pieces("```\n```").is_empty());
        // Code within a line is no block.
        assert_eq!(pieces("```a``` b"), [Words("```a``` b")]);
    }
}
