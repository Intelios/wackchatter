//! New chats: one that starts over with a character, and one that goes its own way from a message.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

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
            "nexus": { "version": 1, "nodes": [], "records": [], "processed": {}, "initialized": true, "paused": false },
            "persona": persona,
        });
        let mut greetings = greetings(card).into_iter().map(|text| Swipe::new(text, now.1));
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
        if let Some(Value::Object(nexus)) = metadata.get_mut("nexus") {
            remember(nexus, &ids);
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

/// Every greeting on a card, in the order they are offered. Some cards only have the others.
fn greetings(card: &Card) -> Vec<&str> {
    let first = card.text("first_mes");
    let others: Vec<&str> = card.texts("alternate_greetings").collect();
    if first.is_empty() && !others.is_empty() { others } else { std::iter::once(first).chain(others).collect() }
}

/// What each message that was copied is called now.
type Ids<'a> = HashMap<&'a str, &'a str>;

/// Takes Nexus's memory over: what rests on messages that were copied, and nothing else.
fn remember(nexus: &mut Map<String, Value>, ids: &Ids<'_>) {
    let mut kept = HashSet::new();
    each(nexus, "nodes", |node| {
        each(node, "versions", |version| moved(version, ids));
        let any = node.get("versions").and_then(Value::as_array).is_some_and(|versions| !versions.is_empty());
        if let Some(id) = node.get("id").and_then(Value::as_str).filter(|_| any) {
            kept.insert(id.to_owned());
        }
        any
    });
    let known = |id: Option<&Value>| id.and_then(Value::as_str).is_some_and(|id| kept.contains(id));
    each(nexus, "records", |record| {
        each(record, "revisions", |revision| {
            if let Some(Value::Array(nodes)) = revision.get_mut("nodeIds") {
                nodes.retain(|id| known(Some(id)));
            }
            if revision.get("relation").is_some_and(|of| !(known(of.get("from")) && known(of.get("to")))) {
                revision.shift_remove("relation");
            }
            moved(revision, ids)
        });
        record.get("revisions").and_then(Value::as_array).is_some_and(|revisions| !revisions.is_empty())
    });
    if let Some(Value::Object(processed)) = nexus.get_mut("processed") {
        let read = std::mem::take(processed);
        processed.extend(read.into_iter().filter_map(|(id, print)| Some(((*ids.get(&*id)?).to_owned(), print))));
    }
}

/// Goes through a list of objects, keeping those that `keep` says to.
fn each(of: &mut Map<String, Value>, list: &str, mut keep: impl FnMut(&mut Map<String, Value>) -> bool) {
    if let Some(Value::Array(list)) = of.get_mut(list) {
        list.retain_mut(|one| one.as_object_mut().is_some_and(&mut keep));
    }
}

/// Has a version of something point at the copies. `false` when it rests on a message that wasn't
/// copied: this chat never got that far.
fn moved(version: &mut Map<String, Value>, ids: &Ids<'_>) -> bool {
    let to = |id: &Value| id.as_str().and_then(|id| ids.get(id)).map(|id| Value::from(*id));
    match version.get("anchorId").filter(|id| id.as_str().is_some_and(|id| !id.is_empty())).map(to) {
        None => _ = version.shift_remove("anchorId"),
        Some(None) => return false,
        Some(Some(id)) => _ = version.insert("anchorId".into(), id),
    }
    let Some(Value::Array(evidence)) = version.get_mut("evidence") else { return true };
    evidence.iter_mut().all(|one| match one.get_mut("messageId") {
        Some(id) => to(id).map(|to| *id = to).is_some(),
        None => false,
    })
}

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
    fn a_branch_remembers_only_what_happened_in_it() {
        let seen = |id: &str| json!([{ "messageId": id, "excerpt": "x" }]);
        let parent = chat(json!({ "nexus": {
            "version": 1,
            "nodes": [
                { "id": "mira", "versions": [{ "name": "Mira", "evidence": seen("a") },
                                             { "name": "M", "evidence": seen("d") }] },
                { "id": "late", "versions": [{ "name": "Late", "evidence": seen("d") }] },
            ],
            "records": [
                { "id": "r1", "revisions": [{ "nodeIds": ["mira", "late"], "anchorId": "b", "evidence": seen("b"),
                                              "relation": { "from": "mira", "to": "late" } }] },
                { "id": "r2", "revisions": [{ "nodeIds": ["mira"], "anchorId": "d", "evidence": seen("a") }] },
            ],
            "processed": { "a": "1", "d": "2" },
            "initialized": true,
        } }));
        let branch = parent.branch("b", 9).unwrap();
        let (a, b) = (&branch.messages[0].id, &branch.messages[1].id);
        assert_eq!(
            branch.metadata["nexus"],
            json!({
                "version": 1,
                "nodes": [{ "id": "mira", "versions": [{ "name": "Mira", "evidence": seen(a) }] }],
                "records": [{ "id": "r1", "revisions": [{ "nodeIds": ["mira"], "anchorId": b, "evidence": seen(b) }] }],
                "processed": { a: "1" },
                "initialized": true,
            })
        );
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
