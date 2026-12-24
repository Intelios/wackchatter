//! A chat as a file: what exporting one and putting one in the bin write, the same as 3.x's.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use super::{Chat, Loose, Message, Sender};
use crate::js;
use crate::random::Random;

/// Why a file isn't a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAChat {
    NotJson,
    /// Nothing WackChatter ever wrote.
    SomethingElse,
}

impl std::fmt::Display for NotAChat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotJson => "The file is not valid JSON.",
            Self::SomethingElse => "The file is not a WackChatter chat export.",
        })
    }
}

impl Chat {
    pub fn to_json(&self) -> String {
        js::stringify(&json!({
            "id": self.id,
            "characterId": self.character,
            "title": self.title,
            "created": self.created,
            "modified": self.modified,
            "revision": self.revision,
            "metadata": self.metadata,
            "messages": self.messages.iter().map(message).collect::<Vec<_>>(),
        }))
    }

    /// Reads what [`Self::to_json`] and 3.x write.
    pub fn from_json(text: &str) -> Result<Self, NotAChat> {
        let mut json = js::parse(text).map_err(|_| NotAChat::NotJson)?;
        let word = |key: &str| json.get(key).and_then(Value::as_str).map(str::to_owned);
        let some = |key: &str| word(key).filter(|word| !word.is_empty()).ok_or(NotAChat::SomethingElse);
        let number = |key: &str| json.get(key).and_then(Value::as_f64).unwrap_or(0.0) as i64;
        let (id, character) = (some("id")?, some("characterId")?);
        let title = word("title").ok_or(NotAChat::SomethingElse)?;
        let (created, modified, revision) = (number("created"), number("modified"), number("revision"));
        let Some(Value::Array(messages)) = json.get_mut("messages").map(Value::take) else {
            return Err(NotAChat::SomethingElse);
        };
        let metadata = match json.get_mut("metadata").map(Value::take) {
            Some(Value::Object(metadata)) => metadata,
            _ => Map::new(),
        };
        let mut seen = HashSet::new();
        let messages = messages.into_iter().map(|message| read(message, &mut seen)).collect();
        Ok(Self { id, character, title, created, modified, revision, metadata, messages })
    }

    /// Makes this a chat of its own: the one it was written from may still be there. What every chat
    /// made here has goes in where it is missing.
    pub fn arrive(&mut self, now: i64, memory: &str, persona: Option<&str>) {
        self.id = Random::new().uuid();
        (self.created, self.modified, self.revision) = (now, now, 0);
        if js::trim(&self.title).is_empty() {
            self.title = "New chat".into();
        }
        let known = self.metadata.get("memoryMode").and_then(Value::as_str);
        if !known.is_some_and(|mode| matches!(mode, "classic" | "nexus" | "off")) {
            self.metadata.insert("memoryMode".into(), memory.into());
        }
        self.metadata.entry("persona").or_insert_with(|| persona.into());
    }
}

/// A message out of a file, which may be from before there were takes, or put together by hand.
fn read(mut json: Value, seen: &mut HashSet<String>) -> Message {
    let word = |key: &str| json.get(key).and_then(Value::as_str).map(str::to_owned);
    let on = |key: &str| json.get(key).and_then(Value::as_bool) == Some(true);
    // Two messages of a chat can't go by the same id.
    let id = word("id").filter(|id| !id.is_empty() && !seen.contains(id)).unwrap_or_else(|| Random::new().uuid());
    seen.insert(id.clone());
    let (name, hidden_by) = (word("name").unwrap_or_default(), word("hiddenBy"));
    let (yours, hidden) = (on("is_user"), on("is_system"));
    let sender = match json.get("persona_id") {
        None => Sender::NotRecorded,
        Some(Value::String(id)) if !id.is_empty() => Sender::Persona(id.clone()),
        Some(_) => Sender::NoPersona,
    };
    let selected = json.get("swipe_id").and_then(Value::as_f64).unwrap_or(0.0) as i64;
    let mut take = |key: &str| json.get_mut(key).map(Value::take);
    let mut swipes = take("swipes").filter(|swipes| swipes.as_array().is_some_and(|all| !all.is_empty()));
    let mut info = take("swipe_info");
    if swipes.is_none() {
        let about = ["send_date", "gen_started", "gen_finished", "extra"];
        let about = about.into_iter().filter_map(|key| Some((key.to_owned(), take(key)?)));
        info = Some(json!([about.collect::<Map<_, _>>()]));
        swipes = take("mes").map(|text| json!([text]));
    }
    let (swipes, info) = (swipes.unwrap_or_default(), info.unwrap_or_default());
    Message::read(Loose { id, name, yours, hidden, hidden_by, sender, swipes, selected, info })
}

/// The take that is showing is said once more outside of the list, for whatever reads only that.
fn message(message: &Message) -> Map<String, Value> {
    let current = message.current();
    let texts: Vec<&str> = message.swipes().iter().map(|swipe| &*swipe.text).collect();
    let info: Vec<_> = message.swipes().iter().map(|swipe| &swipe.info).collect();
    let json = json!({
        "id": message.id,
        "name": message.name,
        "is_user": message.yours,
        "is_system": message.hidden,
        "mes": current.text,
        "send_date": current.sent(),
        "swipes": texts,
        "swipe_id": message.selected(),
        "swipe_info": info,
    });
    let Value::Object(mut json) = json else { return Map::new() };
    if let Some(by) = &message.hidden_by {
        json.insert("hiddenBy".into(), by.as_str().into());
    }
    match &message.sender {
        Sender::NotRecorded => {}
        Sender::NoPersona => _ = json.insert("persona_id".into(), Value::Null),
        Sender::Persona(id) => _ = json.insert("persona_id".into(), id.as_str().into()),
    }
    for key in ["gen_started", "gen_finished", "extra"] {
        if let Some(value) = current.info.get(key) {
            json.insert(key.into(), value.clone());
        }
    }
    json
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Swipe;

    #[test]
    fn a_chat_is_written_as_3_x_writes_one() {
        let mut yours = Message::new("a", "Sam", true, Swipe::new("Hi.", "then"));
        yours.sender = Sender::NoPersona;
        (yours.hidden, yours.hidden_by) = (true, Some("summary".into()));
        let mut reply = Message::new("b", "Mira", false, Swipe::new("One.", "then"));
        reply.push(Swipe::new("Two.", "later"));
        reply.current_mut().set_extra("model", "m");
        reply.current_mut().info.insert("gen_started".into(), "s".into());
        let chat = Chat {
            id: "c".into(),
            character: "Mira.png".into(),
            title: "T".into(),
            created: 1,
            modified: 2,
            revision: 3,
            metadata: json!({ "persona": null }).as_object().unwrap().clone(),
            messages: vec![yours, reply],
        };
        let written: Value = serde_json::from_str(&chat.to_json()).unwrap();
        assert_eq!(
            written,
            json!({
                "id": "c", "characterId": "Mira.png", "title": "T", "created": 1, "modified": 2, "revision": 3,
                "metadata": { "persona": null },
                "messages": [
                    { "id": "a", "name": "Sam", "is_user": true, "is_system": true, "mes": "Hi.", "send_date": "then",
                      "swipes": ["Hi."], "swipe_id": 0, "swipe_info": [{ "send_date": "then" }],
                      "hiddenBy": "summary", "persona_id": null },
                    { "id": "b", "name": "Mira", "is_user": false, "is_system": false, "mes": "Two.",
                      "send_date": "later", "swipes": ["One.", "Two."], "swipe_id": 1,
                      "swipe_info": [{ "send_date": "then" },
                                     { "send_date": "later", "extra": { "model": "m" }, "gen_started": "s" }],
                      "gen_started": "s", "extra": { "model": "m" } },
                ],
            })
        );
        assert_eq!(Chat::from_json(&chat.to_json()).unwrap(), chat);
    }

    #[test]
    fn a_chat_from_elsewhere_becomes_one_of_its_own() {
        assert_eq!(Chat::from_json("{"), Err(NotAChat::NotJson));
        for other in [r#"[]"#, r#"{"id":"a","title":"T","messages":[]}"#, r#"{"id":"a","characterId":"c","title":"T"}"#]
        {
            assert_eq!(Chat::from_json(other), Err(NotAChat::SomethingElse), "{other}");
        }
        let text = json!({
            "id": "a", "characterId": "Mira.png", "title": " ", "revision": 9, "metadata": { "note": "kept" },
            "messages": [
                { "id": "m", "is_user": true, "mes": "Hi.", "send_date": "then", "persona_id": null },
                { "id": "m", "name": "Mira", "mes": "Hello.", "swipes": ["Hello.", "Oh."], "swipe_id": 7 },
            ],
        });
        let mut chat = Chat::from_json(&text.to_string()).unwrap();
        chat.arrive(5, "classic", Some("sam"));
        assert_ne!(chat.id, "a");
        assert_eq!((chat.created, chat.modified, chat.revision, &*chat.title), (5, 5, 0, "New chat"));
        assert_eq!(
            Value::from(chat.metadata.clone()),
            json!({ "note": "kept", "memoryMode": "classic", "persona": "sam" })
        );
        let [yours, reply] = &chat.messages[..] else { panic!("two messages") };
        assert!(yours.id != reply.id && yours.sender == Sender::NoPersona && reply.sender == Sender::NotRecorded);
        assert_eq!((yours.text(), yours.current().sent(), reply.text()), ("Hi.", "then", "Oh."));

        // One that has these keeps them, nobody being somebody too.
        let mut chat = Chat::from_json(&text.to_string()).unwrap();
        chat.metadata = json!({ "memoryMode": "off", "persona": null }).as_object().unwrap().clone();
        chat.arrive(5, "classic", Some("sam"));
        assert_eq!(Value::from(chat.metadata), json!({ "memoryMode": "off", "persona": null }));
    }
}
