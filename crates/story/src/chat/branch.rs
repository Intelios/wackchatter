//! New chats: one that starts over with a character, and one that goes its own way from a message.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::{Chat, Message, Sender, Swipe};
use crate::card::Card;
use crate::random::Random;

/// What a chat is called until somebody names it.
const UNNAMED: &str = "New chat";

impl Chat {
    /// A chat that has only just begun. The character's greeting is its first message, with the
    /// others as takes of it. `memory` is the kind of memory new chats have, which this one then
    /// keeps whatever becomes of the setting.
    pub fn start(character: &str, card: &Card, persona: Option<&str>, memory: &str, now: (i64, &str)) -> Self {
        let mut random = Random::new();
        let metadata = json!({
            "memoryMode": memory,
            "persona": persona,
        });
        let mut greetings = card.greetings().into_iter().map(|text| Swipe::new(text, now.1));
        let greeting = greetings.next().filter(|first| !first.text.is_empty()).map(|first| {
            let mut message = Message::new(random.uuid(), card.name(), false, first);
            message.push_behind(greetings);
            message
        });
        Self {
            id: random.uuid(),
            character: character.to_owned(),
            title: UNNAMED.into(),
            created: now.0,
            modified: now.0,
            revision: 0,
            metadata: metadata.as_object().cloned().unwrap_or_default(),
            messages: greeting.into_iter().collect(),
        }
    }

    /// A chat of its own that ends with this message. Its messages are copies with ids of their
    /// own, and whatever the chat's details say about a message, they now say about its copy.
    pub fn branch(&self, message: &str, now: i64) -> Option<Self> {
        let cut = self.position(message)?;
        let mut random = Random::new();
        let copy = |message: &Message| Message { id: random.uuid(), ..message.clone() };
        let messages: Vec<Message> = self.messages[..=cut].iter().map(copy).collect();
        let ids: Ids<'_> = self.messages.iter().zip(&messages).map(|(old, new)| (&*old.id, &*new.id)).collect();

        let mut metadata = self.metadata.clone();
        // 3.3's Nexus went by the ids of messages, and nothing here reads what it knew.
        metadata.shift_remove("nexus");
        if metadata.get("memoryMode").is_some_and(|mode| mode == "nexus") {
            metadata.shift_remove("memoryMode");
        }
        // A summary that goes past the cut tells of things that never happened here. Left pointing
        // at the other chat, it is written anew.
        if let Some(until) = metadata.get_mut("summary").and_then(|summary| summary.get_mut("checkpointMessageId"))
            && let Some(id) = until.as_str().and_then(|id| ids.get(id))
        {
            *until = (*id).into();
        }
        metadata.insert("branchedFrom".into(), json!({ "chatId": self.id, "messageId": message }));
        Some(Self {
            id: random.uuid(),
            character: self.character.clone(),
            title: format!("{} (branch)", self.title),
            created: now,
            modified: now,
            revision: 0,
            metadata,
            messages,
        })
    }

    /// Plays the chat as somebody else from here on.
    pub fn play_as(&mut self, persona: &Sender) {
        let persona = if let Sender::Persona(id) = persona { Value::from(id.as_str()) } else { Value::Null };
        self.metadata.insert("persona".into(), persona);
    }
}

/// What each message that was copied is called now.
type Ids<'a> = HashMap<&'a str, &'a str>;

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, yours: bool) -> Message {
        Message::new(id, "x", yours, Swipe::new(format!("says {id}"), "then"))
    }

    fn chat(metadata: Value) -> Chat {
        Chat {
            id: "parent".into(),
            character: "Mira.png".into(),
            title: "The lamp room".into(),
            created: 1,
            modified: 2,
            revision: 3,
            metadata: metadata.as_object().unwrap().clone(),
            messages: ["a", "b", "c", "d"].map(|id| message(id, id == "b")).into(),
        }
    }

    #[test]
    fn a_branch_is_a_chat_of_its_own() {
        let mut parent = chat(json!({ "persona": "sam", "summary": { "text": "s", "checkpointMessageId": "b" } }));
        parent.messages[1].hidden = true;
        let branch = parent.branch("c", 9).unwrap();
        assert_eq!(
            (&*branch.title, branch.created, branch.modified, branch.revision),
            ("The lamp room (branch)", 9, 9, 0)
        );
        assert_eq!(branch.messages.iter().map(Message::text).collect::<Vec<_>>(), ["says a", "says b", "says c"]);
        assert!(branch.messages[1].hidden && branch.messages.iter().all(|one| one.id.len() == 36));
        assert_eq!(branch.metadata["summary"]["checkpointMessageId"], json!(branch.messages[1].id));
        assert_eq!(branch.metadata["persona"], json!("sam"));
        assert_eq!(branch.metadata["branchedFrom"], json!({ "chatId": "parent", "messageId": "c" }));
        assert_ne!(branch.id, parent.id);
        // A summary of what comes later stays with the other chat.
        assert_eq!(parent.branch("a", 9).unwrap().metadata["summary"]["checkpointMessageId"], json!("b"));
        assert!(parent.branch("nobody", 9).is_none());
    }

    #[test]
    fn what_nexus_knew_stays_with_the_chat_it_was_about() {
        let parent = chat(json!({ "memoryMode": "nexus", "nexus": { "version": 1, "nodes": [{ "id": "mira" }] } }));
        let branch = parent.branch("b", 9).unwrap();
        assert!(!branch.metadata.contains_key("nexus") && !branch.metadata.contains_key("memoryMode"));
        assert_eq!(parent.metadata["nexus"]["nodes"][0]["id"], "mira");
    }

    #[test]
    fn a_new_chat_begins_with_the_greetings() {
        let start = |data: Value| {
            let card = Card::read(json!({ "spec": "chara_card_v2", "data": data })).unwrap();
            Chat::start("Mira.png", &card, Some("sam"), "classic", (7, "now"))
        };
        let new = start(json!({ "name": "Mira", "first_mes": "Hello, {{user}}.", "alternate_greetings": ["Hm?", 7] }));
        let [greeting] = &*new.messages else { panic!("{} messages", new.messages.len()) };
        assert_eq!(greeting.swipes().iter().map(|take| &*take.text).collect::<Vec<_>>(), ["Hello, {{user}}.", "Hm?"]);
        assert_eq!((&*greeting.name, greeting.selected(), greeting.current().sent()), ("Mira", 0, "now"));
        assert_eq!((&*new.title, new.created, &*new.character), ("New chat", 7, "Mira.png"));
        assert_eq!((new.persona(), &new.metadata["memoryMode"]), (Sender::Persona("sam".into()), &json!("classic")));

        let others = start(json!({ "name": "Mira", "first_mes": "", "alternate_greetings": ["Hm?"] }));
        assert_eq!(others.messages[0].text(), "Hm?");
        assert!(start(json!({ "name": "Mira" })).messages.is_empty(), "one who says nothing waits for you");
    }

    #[test]
    fn who_you_are_can_change() {
        let mut chat = chat(json!({}));
        chat.play_as(&Sender::Persona("wren".into()));
        assert_eq!(chat.persona(), Sender::Persona("wren".into()));
        chat.play_as(&Sender::NoPersona);
        assert_eq!(chat.persona(), Sender::NoPersona);
    }
}
