//! What people and models do to a chat.
//!
//! Each of these says which message it changed, by its id, so that whoever keeps the chat writes
//! down that one and nothing else. `None` means that nothing changed.
//!
//! A reply isn't in the chat while it is being written. It is put there once it has ended, whole or
//! as far as it got, so one that never came leaves nothing behind to undo.

use std::ops::RangeInclusive;

use serde_json::{Map, Value};

use super::{Chat, Message, Sender, Swipe};

/// Where a reply goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// At the end, as a message of its own.
    New { id: String, name: String },
    /// Beside the takes this message has.
    Take { message: String },
    /// In this message's place, takes and all, under an id of its own.
    Instead { message: String, id: String },
    /// Into the take of this message that is showing, on from what it says.
    Further { message: String },
}

/// A reply that has ended, however it did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    /// All of it. For one that went on from a message, what that said already is in here too.
    pub text: String,
    /// When it was asked for and when it ended, as dates are written down.
    pub started: String,
    pub finished: String,
    /// What is known about it: its model, its thoughts, what it took.
    pub extra: Map<String, Value>,
    /// Others that came with it.
    pub others: Vec<(String, Map<String, Value>)>,
}

impl Reply {
    /// Whether there is anything to keep. Thoughts alone are something: they can be read.
    pub fn is_empty(&self) -> bool {
        let thought = self.extra.get("reasoning").and_then(Value::as_str).is_some_and(|text| !text.is_empty());
        self.text.is_empty() && !thought
    }
}

impl Chat {
    /// Puts a reply where it belongs.
    pub fn put(&mut self, place: &Place, reply: Reply) -> Option<String> {
        if reply.is_empty() {
            return None;
        }
        let Reply { text, started, finished, extra, others } = reply;
        let take = |text: String, sent: &str, extra: Map<String, Value>| {
            let mut swipe = Swipe::new(text, sent);
            swipe.info.insert("gen_started".into(), started.as_str().into());
            swipe.info.insert("gen_finished".into(), finished.as_str().into());
            if !extra.is_empty() {
                swipe.info.insert("extra".into(), Value::Object(extra));
            }
            swipe
        };
        // They were written together, so all of them began when it did.
        let others: Vec<Swipe> = others.into_iter().map(|(text, extra)| take(text, &finished, extra)).collect();
        let at = |message: &String| self.messages.iter().rposition(|one| one.id == *message);
        let at = match place {
            Place::New { id, name } => {
                self.messages.push(Message::new(id, name, false, take(text, &started, extra)));
                self.messages.len() - 1
            }
            Place::Take { message } => {
                let at = at(message)?;
                self.messages[at].push(take(text, &started, extra));
                at
            }
            Place::Instead { message, id } => {
                let at = at(message)?;
                let name = std::mem::take(&mut self.messages[at].name);
                self.messages[at] = Message::new(id, name, false, take(text, &started, extra));
                at
            }
            Place::Further { message } => {
                let at = at(message)?;
                let swipe = self.messages[at].current_mut();
                swipe.text = text;
                swipe.info.insert("gen_finished".into(), finished.into());
                for (key, value) in extra {
                    swipe.set_extra(&key, value);
                }
                at
            }
        };
        self.messages[at].push_behind(others);
        Some(self.messages[at].id.clone())
    }

    /// Adds a message of yours.
    pub fn say(&mut self, id: String, name: &str, sender: Sender, text: &str, now: &str) -> String {
        let mut message = Message::new(id.clone(), name, true, Swipe::new(text, now));
        message.sender = sender;
        self.messages.push(message);
        id
    }

    fn change(&mut self, message: &str, change: impl FnOnce(&mut Message) -> bool) -> Option<String> {
        let at = self.position(message)?;
        change(&mut self.messages[at]).then(|| self.messages[at].id.clone())
    }

    /// Shows another take of a message.
    pub fn select(&mut self, message: &str, take: usize) -> Option<String> {
        self.change(message, |message| {
            let before = message.selected();
            message.select(take);
            message.selected() != before
        })
    }

    /// Writes other words over the take that is showing.
    pub fn edit(&mut self, message: &str, text: &str) -> Option<String> {
        self.change(message, |message| {
            let swipe = message.current_mut();
            let other = swipe.text != text;
            text.clone_into(&mut swipe.text);
            other
        })
    }

    /// The same for its thoughts. With nothing left of them, they are gone.
    pub fn rethink(&mut self, message: &str, reasoning: &str) -> Option<String> {
        self.change(message, |message| {
            let swipe = message.current_mut();
            if reasoning.is_empty() {
                swipe.remove_extra("reasoning");
            } else {
                swipe.set_extra("reasoning", reasoning);
            }
            true
        })
    }

    pub fn remove(&mut self, message: &str) -> Option<String> {
        let at = self.position(message)?;
        Some(self.messages.remove(at).id)
    }

    /// Hides messages by where they are, because something else now tells a model what is in them.
    pub fn stand_in(&mut self, places: &[usize], what: &str) -> Vec<String> {
        let mut hide = |place: &usize| {
            let message = self.messages.get_mut(*place).filter(|message| !message.hidden)?;
            (message.hidden, message.hidden_by) = (true, Some(what.to_owned()));
            Some(message.id.clone())
        };
        places.iter().filter_map(&mut hide).collect()
    }

    /// Hides messages from the prompt, or shows them again, by where they are. A person did this,
    /// so whatever memory hid one before has no more say in it.
    pub fn hide(&mut self, range: RangeInclusive<usize>, hidden: bool) -> Vec<String> {
        let end = self.messages.len().min(range.end().saturating_add(1));
        let messages = self.messages.get_mut(*range.start()..end).unwrap_or_default();
        let other = messages.iter_mut().filter(|message| message.hidden != hidden || message.hidden_by.is_some());
        other
            .map(|message| {
                (message.hidden, message.hidden_by) = (hidden, None);
                message.id.clone()
            })
            .collect()
    }
}

/// How a reply that ended says so. A provider's own word for it is kept whenever it isn't an
/// ordinary end, and `cut` marks one that ran into a limit: that one can be carried on.
pub fn ended(extra: &mut Map<String, Value>, word: Option<&str>, cut: bool) {
    if let Some(word) = word {
        extra.insert("finish_reason".into(), word.into());
    }
    if cut {
        extra.insert("truncated".into(), true.into());
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn message(id: &str, yours: bool, takes: &[&str]) -> Message {
        let mut takes = takes.iter().map(|text| Swipe::new(*text, "before"));
        let mut message = Message::new(id, if yours { "Sam" } else { "Mira" }, yours, takes.next().unwrap());
        message.push_behind(takes);
        message
    }

    fn chat() -> Chat {
        Chat {
            id: "chat".into(),
            character: "Mira.png".into(),
            title: "Chat".into(),
            created: 1,
            modified: 1,
            revision: 1,
            metadata: Map::new(),
            messages: vec![message("a", false, &["Hello."]), message("b", true, &["Hi."]), {
                let mut last = message("c", false, &["one", "two"]);
                last.select(1);
                last.current_mut().set_extra("model", "old");
                last.current_mut().set_extra("reasoning", "hm");
                last
            }],
        }
    }

    fn reply(text: &str, extra: Value, others: &[&str]) -> Reply {
        Reply {
            text: text.into(),
            started: "start".into(),
            finished: "end".into(),
            extra: extra.as_object().unwrap().clone(),
            others: others.iter().map(|text| ((*text).to_owned(), Map::new())).collect(),
        }
    }

    fn takes(message: &Message) -> Vec<&str> {
        message.swipes().iter().map(|swipe| swipe.text.as_str()).collect()
    }

    #[test]
    fn a_reply_goes_where_it_was_asked_for() {
        let mut chat = chat();
        let place = Place::New { id: "d".into(), name: "Mira".into() };
        assert_eq!(chat.put(&place, reply("three", json!({ "model": "new" }), &["four"])).as_deref(), Some("d"));
        let new = &chat.messages[3];
        assert_eq!((takes(new), new.selected(), new.yours), (vec!["three", "four"], 0, false));
        let info = |swipe: &Swipe| Value::Object(swipe.info.clone());
        assert_eq!(
            info(&new.swipes()[0]),
            json!({ "send_date": "start", "gen_started": "start", "gen_finished": "end", "extra": { "model": "new" } })
        );
        assert_eq!(
            info(&new.swipes()[1]),
            json!({ "send_date": "end", "gen_started": "start", "gen_finished": "end" }),
            "the ones behind it are from when they were done"
        );

        let place = Place::Take { message: "c".into() };
        chat.put(&place, reply("three", json!({}), &["four"]));
        assert_eq!((takes(&chat.messages[2]), chat.messages[2].selected()), (vec!["one", "two", "three", "four"], 2));

        let place = Place::Instead { message: "c".into(), id: "e".into() };
        assert_eq!(chat.put(&place, reply("only", json!({}), &[])).as_deref(), Some("e"));
        assert_eq!((takes(&chat.messages[2]), &*chat.messages[2].name), (vec!["only"], "Mira"));
        assert_eq!(chat.messages.len(), 4);
    }

    #[test]
    fn going_on_keeps_what_was_known() {
        let mut chat = chat();
        let place = Place::Further { message: "c".into() };
        chat.put(&place, reply("two and more", json!({ "model": "new", "truncated": true }), &[]));
        let swipe = chat.messages[2].current().clone();
        assert_eq!((takes(&chat.messages[2]), &*swipe.text), (vec!["one", "two and more"], "two and more"));
        assert_eq!(
            Value::Object(swipe.info),
            json!({ "send_date": "before", "extra": { "model": "new", "reasoning": "hm", "truncated": true },
                    "gen_finished": "end" })
        );
    }

    #[test]
    fn a_reply_that_never_came_changes_nothing() {
        let places = [
            Place::New { id: "d".into(), name: "Mira".into() },
            Place::Take { message: "c".into() },
            Place::Instead { message: "c".into(), id: "d".into() },
            Place::Further { message: "c".into() },
        ];
        for place in places {
            let mut now = chat();
            assert_eq!(now.put(&place, reply("", json!({ "model": "m", "reasoning": "" }), &[])), None);
            assert_eq!(now, chat(), "{place:?}");
        }
        let mut now = chat();
        let place = Place::New { id: "d".into(), name: "Mira".into() };
        assert!(now.put(&place, reply("", json!({ "reasoning": "It only thought." }), &[])).is_some());
        let gone = Place::Take { message: "nobody".into() };
        assert_eq!(now.put(&gone, reply("x", json!({}), &[])), None);
    }

    #[test]
    fn changes_say_what_they_changed() {
        let mut chat = chat();
        assert_eq!(chat.select("c", 0).as_deref(), Some("c"));
        assert_eq!((chat.select("c", 0), chat.select("c", 9), chat.select("x", 0)), (None, None, None));
        assert_eq!(chat.edit("c", "uno").as_deref(), Some("c"));
        assert_eq!(takes(&chat.messages[2]), ["uno", "two"]);
        assert_eq!(chat.edit("c", "uno"), None);
        chat.select("c", 1);
        chat.rethink("c", "well");
        assert_eq!(chat.messages[2].current().reasoning(), Some("well"));
        chat.rethink("c", "");
        assert_eq!(chat.messages[2].current().extra("reasoning"), None);
        assert_eq!(chat.messages[2].current().model(), Some("old"));
        assert_eq!(chat.remove("b").as_deref(), Some("b"));
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.say("d".into(), "Sam", Sender::NoPersona, "And?", "now"), "d");
        let last = chat.messages.last().unwrap();
        assert_eq!((last.text(), last.current().sent(), last.yours), ("And?", "now", true));
        assert_eq!(last.sender, Sender::NoPersona);
    }

    #[test]
    fn hiding_by_hand_takes_it_from_the_memory() {
        let mut chat = chat();
        (chat.messages[0].hidden, chat.messages[0].hidden_by) = (true, Some("summary".into()));
        assert_eq!(chat.hide(0..=9, true), ["a", "b", "c"]);
        assert!(chat.messages.iter().all(|message| message.hidden && message.hidden_by.is_none()));
        assert_eq!(chat.hide(0..=2, true), [""; 0], "they are hidden already");
        assert_eq!(chat.hide(1..=1, false), ["b"]);
        assert_eq!(chat.hide(5..=9, false), [""; 0]);
    }

    #[test]
    fn a_memory_only_hides_what_nobody_hid_before_it() {
        let mut chat = chat();
        chat.hide(0..=0, true);
        assert_eq!(chat.stand_in(&[0, 1, 9], "summary"), ["b"]);
        let by: Vec<_> = chat.messages.iter().map(|one| (one.hidden, one.hidden_by.as_deref())).collect();
        assert_eq!(by, [(true, None), (true, Some("summary")), (false, None)]);
        // Whoever shows it again means it, and the memory leaves its stamp behind.
        chat.hide(1..=1, false);
        assert_eq!((chat.messages[1].hidden, &chat.messages[1].hidden_by), (false, &None));
    }
}
