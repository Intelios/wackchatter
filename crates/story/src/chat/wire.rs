//! A chat as a file: what exporting one and putting one in the bin write, the same as 3.x's.

use serde_json::{Map, Value, json};

use super::{Chat, Message, Sender};
use crate::js;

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
    }
}
