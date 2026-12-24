//! A chat and its messages.
//!
//! A message holds every take it has had, its *swipes*, and which one is showing. SillyTavern also
//! keeps the showing text beside them, and spends a good deal of code on stopping the two from
//! drifting apart. Here the text is only ever read out of the takes, and each take carries its own
//! details, so there is nothing to drift.

mod branch;
mod changes;
mod wire;
pub use wire::NotAChat;

use serde_json::{Map, Value};

pub use self::changes::{Place, Reply, ended};
use crate::js;
use crate::macros::{Variables, read_variables, write_variables};

/// One take on a message: its text, and everything recorded about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swipe {
    pub text: String,
    /// `send_date`, `gen_started`, `gen_finished` and `extra`, kept as they were read so that a
    /// key from a newer version survives.
    pub info: Map<String, Value>,
}

/// Who sent a message of yours.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Sender {
    /// Nobody wrote it down: an import from an old export.
    #[default]
    NotRecorded,
    /// Sent with no persona on purpose.
    NoPersona,
    Persona(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: String,
    pub name: String,
    /// Yours, rather than the character's.
    pub yours: bool,
    /// Kept out of the prompt and still shown. SillyTavern calls it `is_system`.
    pub hidden: bool,
    /// The memory that hid it. `None` when a person did.
    pub hidden_by: Option<String>,
    pub sender: Sender,
    /// Never empty.
    swipes: Vec<Swipe>,
    /// Always one of them.
    selected: usize,
}

/// A message as it lies in a database or a file, possibly inconsistent.
#[derive(Clone, Debug, Default)]
pub struct Loose {
    pub id: String,
    pub name: String,
    pub yours: bool,
    pub hidden: bool,
    pub hidden_by: Option<String>,
    pub sender: Sender,
    pub swipes: Value,
    pub selected: i64,
    pub info: Value,
}

impl Message {
    /// The one place a stored message is repaired: at least one take, a selection that exists, and
    /// details for each.
    pub fn read(loose: Loose) -> Self {
        let Loose { id, name, yours, hidden, hidden_by, sender, swipes, selected, info } = loose;
        let texts = match swipes {
            Value::Array(texts) => texts,
            _ => Vec::new(),
        };
        let mut info = match info {
            Value::Array(info) => info,
            _ => Vec::new(),
        }
        .into_iter();
        let mut swipes: Vec<Swipe> = texts
            .into_iter()
            .filter_map(|text| if let Value::String(text) = text { Some(text) } else { None })
            .map(|text| {
                let info = if let Some(Value::Object(info)) = info.next() { info } else { Map::new() };
                Swipe { text, info }
            })
            .collect();
        if swipes.is_empty() {
            swipes.push(Swipe::default());
        }
        let selected = usize::try_from(selected).unwrap_or(0).min(swipes.len() - 1);
        // A stamp on a message that isn't hidden is left over from showing it again.
        let hidden_by = hidden_by.filter(|by| hidden && !by.is_empty());
        Self { id, name, yours, hidden, hidden_by, sender, swipes, selected }
    }

    pub fn new(id: impl Into<String>, name: impl Into<String>, yours: bool, swipe: Swipe) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            yours,
            hidden: false,
            hidden_by: None,
            sender: Sender::NotRecorded,
            swipes: vec![swipe],
            selected: 0,
        }
    }

    pub fn swipes(&self) -> &[Swipe] {
        &self.swipes
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn current(&self) -> &Swipe {
        &self.swipes[self.selected]
    }

    pub fn text(&self) -> &str {
        &self.current().text
    }

    /// Shows another take. One that doesn't exist is ignored.
    pub fn select(&mut self, index: usize) {
        if index < self.swipes.len() {
            self.selected = index;
        }
    }

    /// Adds a take and shows it.
    pub fn push(&mut self, swipe: Swipe) {
        self.swipes.push(swipe);
        self.selected = self.swipes.len() - 1;
    }

    /// Adds takes and goes on showing the one it was: somebody is reading that.
    pub fn push_behind(&mut self, swipes: impl IntoIterator<Item = Swipe>) {
        self.swipes.extend(swipes);
    }

    /// The take that is showing, to change it.
    pub fn current_mut(&mut self) -> &mut Swipe {
        &mut self.swipes[self.selected]
    }
}

impl Swipe {
    pub fn new(text: impl Into<String>, sent: impl Into<String>) -> Self {
        let mut info = Map::new();
        info.insert("send_date".into(), Value::String(sent.into()));
        Self { text: text.into(), info }
    }

    /// When it was sent, as it was written down.
    pub fn sent(&self) -> &str {
        self.info.get("send_date").and_then(Value::as_str).unwrap_or_default()
    }

    pub fn extra(&self, key: &str) -> Option<&Value> {
        self.info.get("extra")?.get(key)
    }

    pub fn set_extra(&mut self, key: &str, value: impl Into<Value>) {
        self.extras().insert(key.to_owned(), value.into());
    }

    pub fn remove_extra(&mut self, key: &str) {
        self.extras().shift_remove(key);
    }

    fn extras(&mut self) -> &mut Map<String, Value> {
        let extra = self.info.entry("extra").or_insert_with(|| Value::Object(Map::new()));
        if !extra.is_object() {
            *extra = Value::Object(Map::new());
        }
        extra.as_object_mut().expect("it was made one")
    }

    fn extra_text(&self, key: &str) -> Option<&str> {
        self.extra(key).and_then(Value::as_str).filter(|text| !js::trim(text).is_empty())
    }

    pub fn reasoning(&self) -> Option<&str> {
        self.extra_text("reasoning")
    }

    pub fn model(&self) -> Option<&str> {
        self.extra_text("model")
    }

    /// Cut off: stopped, or the provider's token limit.
    pub fn cut_short(&self) -> bool {
        self.extra("truncated").and_then(Value::as_bool).unwrap_or(false)
    }

    /// The provider's own word for any end that wasn't an ordinary stop.
    pub fn finish_reason(&self) -> Option<&str> {
        self.extra_text("finish_reason")
    }

    /// The provider's own filter ended it. It was paid for, and carrying on can't help: what was
    /// blocked is still what the next request would hold. Gateways pass on whichever word the
    /// provider used.
    pub fn filtered(&self) -> bool {
        let reason = js::trim(self.finish_reason().unwrap_or_default()).to_lowercase();
        reason.starts_with("content_filter")
            || matches!(
                reason.as_str(),
                "refusal" | "safety" | "prohibited_content" | "blocklist" | "spii" | "recitation"
            )
    }
}

/// A whole chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chat {
    pub id: String,
    /// The character's file name, which is who they are.
    pub character: String,
    pub title: String,
    /// Milliseconds since 1970, like `modified`.
    pub created: i64,
    pub modified: i64,
    pub revision: i64,
    /// Everything that belongs to this chat alone: its persona, variables, notes and memory.
    pub metadata: Map<String, Value>,
    pub messages: Vec<Message>,
}

impl Chat {
    /// The persona this chat is played as.
    pub fn persona(&self) -> Sender {
        match self.metadata.get("persona") {
            Some(Value::String(id)) if !id.is_empty() => Sender::Persona(id.clone()),
            Some(Value::Null | Value::String(_)) => Sender::NoPersona,
            _ => Sender::NotRecorded,
        }
    }

    /// The variables that belong to this chat alone.
    pub fn variables(&self) -> Variables {
        self.metadata.get("variables").map(read_variables).unwrap_or_default()
    }

    pub fn set_variables(&mut self, variables: &Variables) {
        self.metadata.insert("variables".into(), write_variables(variables));
    }

    /// Where a message is, by its id.
    pub fn position(&self, message: &str) -> Option<usize> {
        // It is almost always one of the last.
        self.messages.iter().rposition(|one| one.id == message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(swipes: Value, selected: i64, info: Value) -> Message {
        Message::read(Loose { swipes, selected, info, ..Loose::default() })
    }

    #[test]
    fn a_broken_message_is_repaired() {
        let empty = read(Value::Null, 3, Value::Null);
        assert_eq!((empty.text(), empty.swipes().len(), empty.selected()), ("", 1, 0));

        let odd = read(json!(["a", 7, "b"]), 9, json!([{ "send_date": "x" }, "not details"]));
        assert_eq!((odd.text(), odd.swipes().len()), ("b", 2));
        assert_eq!((odd.swipes()[0].sent(), odd.swipes()[1].sent()), ("x", ""));
        assert_eq!(read(json!(["a", "b"]), -4, Value::Null).text(), "a");
    }

    #[test]
    fn a_stamp_needs_a_hidden_message() {
        let hidden_by = |hidden, by: &str| {
            Message::read(Loose { hidden, hidden_by: Some(by.into()), ..Loose::default() }).hidden_by
        };
        assert_eq!(hidden_by(true, "summary").as_deref(), Some("summary"));
        assert_eq!(hidden_by(false, "summary"), None);
        assert_eq!(hidden_by(true, ""), None);
    }

    #[test]
    fn details_follow_the_take_that_is_showing() {
        let mut message = read(
            json!(["one", "two"]),
            0,
            json!([{ "extra": { "model": "a", "truncated": true } }, { "extra": { "model": "b", "reasoning": " \n" } }]),
        );
        assert!(message.current().cut_short() && message.current().model() == Some("a"));
        message.select(1);
        assert!(!message.current().cut_short() && message.current().model() == Some("b"));
        assert_eq!(message.current().reasoning(), None, "blank thinking is no thinking");
        message.select(2);
        assert_eq!(message.text(), "two");
        message.push(Swipe::new("three", "now"));
        assert_eq!((message.text(), message.selected()), ("three", 2));
    }

    #[test]
    fn unknown_details_survive() {
        let mut swipe = read(json!(["x"]), 0, json!([{ "later": 1, "extra": { "odd": [1] } }])).current().clone();
        swipe.set_extra("model", "m");
        assert_eq!(Value::Object(swipe.info), json!({ "later": 1, "extra": { "odd": [1], "model": "m" } }));
    }

    #[test]
    fn who_a_chat_is_played_as() {
        let persona = |metadata: Value| {
            let Value::Object(metadata) = metadata else { unreachable!() };
            let chat = Chat {
                id: String::new(),
                character: String::new(),
                title: String::new(),
                created: 0,
                modified: 0,
                revision: 0,
                metadata,
                messages: Vec::new(),
            };
            chat.persona()
        };
        assert_eq!(persona(json!({ "persona": "p1" })), Sender::Persona("p1".into()));
        assert_eq!(persona(json!({ "persona": null })), Sender::NoPersona);
        assert_eq!(persona(json!({})), Sender::NotRecorded);
    }
}
