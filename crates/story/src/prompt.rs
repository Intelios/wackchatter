//! A prompt that has been put together, and which parts of it a provider's cache can keep.
//!
//! Claude caches only what a request marks. A mark is a write, which costs more than plain input,
//! and only a later request that is the same up to that point ever reads it. A chat's prompt
//! changes near its end on every turn, because the author's note and the instructions after the
//! history move on, so the marks go where it won't change. 3.3 measured the difference: marked at
//! the end alone, a chat writes its whole prompt again every turn and reads none of it.

mod build;
mod examples;
mod fit;
mod history;
mod parts;

use std::collections::HashSet;

use serde_json::Value;

use crate::chat;

pub use build::{Parts, Prompt, build};
pub use fit::{Fitted, fit, room};
pub use parts::{Guidance, Guide, Kind, Memory, Note, PersonaPlace, Place};

/// The part of a prompt that is the chat itself, by the name presets have for it.
pub const HISTORY: &str = "chatHistory";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Role {
    #[default]
    System,
    User,
    Assistant,
}

impl Role {
    pub fn read(word: &str) -> Option<Self> {
        Some(match word {
            "system" => Self::System,
            "user" => Self::User,
            "assistant" => Self::Assistant,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// One message of a prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub text: String,
    /// Who says it, when the preset sends names apart from the text.
    pub name: Option<String>,
    /// What it was made from: the names of the preset's prompts, or [`HISTORY`]. More than one
    /// when several were joined.
    pub from: Vec<String>,
}

impl Message {
    /// A message of the chat as it is, with nothing joined to it.
    pub fn is_history(&self) -> bool {
        matches!(&*self.from, [from] if from == HISTORY)
    }
}

/// Something that goes in among the messages of a chat.
#[derive(Clone, Debug, PartialEq)]
pub struct Injection {
    /// How many messages come after it.
    pub depth: i64,
    /// Among those at one depth, the highest goes last.
    pub order: f64,
    pub role: Role,
    pub text: String,
}

/// The messages to mark the cache after, first to last:
///
/// 1. the last one before the chat (the main prompt, the card, the examples), which stays put even
///    when old messages fall out of the window;
/// 2. the last message of the chat before anything that was put into it or after it. The next turn
///    is the same up to here, so this is what carries a long chat;
/// 3. with `end`, the very last one, which only the same request sent again can read
///    ([`marks_end`]).
///
/// A prompt with no chat in it never changes, and is marked at its end.
pub fn cache_marks(prompt: &[Message], end: bool) -> Vec<usize> {
    let Some(last) = prompt.len().checked_sub(1) else { return Vec::new() };
    let Some(first) = prompt.iter().position(Message::is_history) else { return vec![last] };
    let stable = first + prompt[first..].iter().take_while(|message| message.is_history()).count() - 1;
    let mut marks: Vec<usize> = first.checked_sub(1).into_iter().chain([stable]).chain(end.then_some(last)).collect();
    marks.dedup();
    marks
}

/// How many of the latest replies say whether this is a chat where people ask again.
const REPLIES: usize = 10;

/// The share of replies that have to be asked for again before marking the end of a new turn pays.
///
/// Marking it writes what comes after the last stable place at 1.25 times the price of plain input.
/// Leaving it unmarked saves that quarter, and the first time a reply is asked for again it pays
/// 1.25 where it would have paid a tenth. So it is worth it once
/// `share × (1.25 − 0.1) > 0.25`: about one reply in five.
const BREAK_EVEN: f64 = (1.25 - 1.0) / (1.25 - 0.1);

/// The share of a chat's latest replies that were asked for more than once. `None` when no reply
/// says: greetings and imports don't record it.
///
/// Every request gives its takes one id, so several takes from one request aren't mistaken for
/// asking again. A reply that was replaced leaves nothing behind and isn't counted.
pub fn asked_again(messages: &[chat::Message]) -> Option<f64> {
    let requests = |message: &chat::Message| {
        let ids = message.swipes().iter().filter_map(|swipe| swipe.extra("generation_id").and_then(Value::as_str));
        ids.filter(|id| !id.is_empty()).collect::<HashSet<_>>().len()
    };
    let replies: Vec<usize> = messages
        .iter()
        .rev()
        .filter(|message| !message.yours)
        .map(requests)
        .filter(|requests| *requests > 0)
        .take(REPLIES)
        .collect();
    let again = replies.iter().filter(|requests| **requests > 1).count();
    (!replies.is_empty()).then(|| again as f64 / replies.len() as f64)
}

/// Whether the end of a chat's prompt is worth marking.
pub fn marks_end(kind: Kind, messages: &[chat::Message]) -> bool {
    match kind {
        // Its reply may be asked for again.
        Kind::Send => asked_again(messages).is_some_and(|share| share > BREAK_EVEN),
        // The prompt that made the last reply, once more.
        Kind::Swipe | Kind::Regenerate => true,
        // Nothing sends these twice.
        Kind::Continue | Kind::Impersonate => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Swipe;

    /// `h`istory, or something a preset put there. `+` is both, joined.
    fn marks(parts: &str, end: bool) -> Vec<usize> {
        let from = |part| match part {
            'h' => vec![HISTORY.to_owned()],
            '+' => vec![HISTORY.to_owned(), "main".to_owned()],
            _ => vec!["main".to_owned()],
        };
        let message = |part| Message { role: Role::User, text: "x".into(), name: None, from: from(part) };
        cache_marks(&parts.chars().map(message).collect::<Vec<_>>(), end)
    }

    #[test]
    fn marks_go_where_the_next_turn_is_the_same() {
        assert_eq!(marks("ppphhhphp", true), [2, 5, 8]);
        assert_eq!(marks("ppphhhphp", false), [2, 5]);
        assert_eq!(marks("pphhh", true), [1, 4], "with nothing put into it, the chat's end is the end");
        assert_eq!(marks("hhp", false), [1], "a chat that comes first has nothing before it to mark");
        assert_eq!(marks("pp+hhp", false), [2, 4], "a message with something joined to it isn't the chat's own");
        assert_eq!(marks("ppp", false), [2]);
        assert_eq!(marks("", true), Vec::<usize>::new());
    }

    /// A reply whose takes came from these requests.
    fn reply(requests: &[&str]) -> chat::Message {
        let take = |id: &&str| {
            let mut swipe = Swipe::new("x", "now");
            if !id.is_empty() {
                swipe.set_extra("generation_id", *id);
            }
            swipe
        };
        let mut takes = requests.iter().map(take);
        let mut message = chat::Message::new("r", "Mira", false, takes.next().unwrap());
        takes.for_each(|take| message.push(take));
        message
    }

    #[test]
    fn a_reply_was_asked_for_again_when_two_requests_made_it() {
        assert_eq!(asked_again(&[reply(&["a", "a", "a"])]), Some(0.0), "three takes from one request");
        assert_eq!(asked_again(&[reply(&["a"]), reply(&["b", "c"])]), Some(0.5));
        assert_eq!(asked_again(&[reply(&["", ""]), reply(&["b", "c"])]), Some(1.0), "a greeting says nothing");
        assert_eq!(asked_again(&[reply(&[""])]), None);
        let old = [reply(&["a", "b"])].into_iter().chain((0..10).map(|_| reply(&["c"])));
        assert_eq!(asked_again(&old.collect::<Vec<_>>()), Some(0.0), "only the latest ten count");
    }

    #[test]
    fn the_end_is_marked_only_where_somebody_is_likely_to_ask_again() {
        let chat = |again: usize| {
            let requests = |i| if i < again { reply(&["a", "b"]) } else { reply(&["a"]) };
            (0..10).map(requests).collect::<Vec<_>>()
        };
        assert!(!marks_end(Kind::Send, &chat(2)));
        assert!(marks_end(Kind::Send, &chat(3)));
        assert!(!marks_end(Kind::Send, &[]), "a new chat has nothing to go by");
        assert!(marks_end(Kind::Swipe, &[]));
        assert!(!marks_end(Kind::Continue, &chat(10)));
    }
}
