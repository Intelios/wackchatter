//! Where models are reached: an address, its key, and what a person set for it.
//!
//! A connection says nothing about models. Those are picked for each job, so picking one for the
//! chat never changes what a summary runs on.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use serde_json::{Map, Value};
use wackchatter_story::js;

use crate::{Error, Result};

const OPENROUTER: &str = "https://openrouter.ai/api/v1";
const OPENAI: &str = "https://api.openai.com/v1";

#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    /// Never shown and never changed: the key is kept under it, and settings point to it.
    pub id: String,
    pub name: String,
    /// Set up as OpenRouter, rather than as an address of one's own.
    pub openrouter: bool,
    pub address: String,
    pub routing: Routing,
    /// The person's own headers. They win over the app's, and an empty one removes it. `{{key}}`
    /// stands for the key, so that nothing else ever has to hold it.
    pub headers: Vec<(String, String)>,
    /// Whether the server is asked to count tokens. `None` when the person never said.
    pub counts: Option<bool>,
    /// Whether a model's thinking is shown.
    pub shows_thinking: bool,
}

/// Which of OpenRouter's hosts may run a model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Routing {
    /// The ones to try, in order.
    pub order: Vec<String>,
    /// Never go past `order`.
    pub strict: bool,
    pub quantizations: Vec<String>,
    /// Let OpenRouter leave out the middle of a prompt that doesn't fit.
    pub middle_out: bool,
}

/// An API key. It can be used and not printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    pub fn new(key: &str) -> Option<Self> {
        Some(js::trim(key)).filter(|key| !key.is_empty()).map(|key| Self(key.to_owned()))
    }

    /// For the request that needs it, and nothing else.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(hidden)")
    }
}

fn text<'v>(raw: &'v Value, key: &str) -> Option<&'v str> {
    raw.get(key).and_then(Value::as_str).map(js::trim).filter(|text| !text.is_empty())
}

fn texts(raw: &Value, key: &str) -> Vec<String> {
    let list = raw.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned).collect()
}

fn on(raw: &Value, key: &str) -> Option<bool> {
    raw.get(key).and_then(Value::as_bool)
}

impl Connection {
    /// What kind it is, in the word chats and the usage log have for it.
    pub fn kind(&self) -> &'static str {
        if self.openrouter { "openrouter" } else { "custom" }
    }

    /// One as the settings have it. `None` without an id: nothing could find its key.
    pub fn read(raw: &Value) -> Option<Self> {
        let openrouter = raw.get("provider").and_then(Value::as_str) == Some("openrouter");
        let routing = raw.get("routing").unwrap_or(&Value::Null);
        let headers = raw.get("headers").and_then(Value::as_object);
        let header = |(name, value): (&String, &Value)| Some((name.clone(), value.as_str()?.to_owned()));
        Some(Self {
            id: text(raw, "id")?.to_owned(),
            name: text(raw, "name").unwrap_or(if openrouter { "OpenRouter" } else { "OpenAI-compatible" }).to_owned(),
            openrouter,
            address: text(raw, "baseUrl").unwrap_or(if openrouter { OPENROUTER } else { OPENAI }).to_owned(),
            routing: Routing {
                order: texts(routing, "order"),
                strict: on(routing, "allow_fallbacks") == Some(false),
                quantizations: texts(routing, "quantizations"),
                middle_out: on(routing, "middleOut").unwrap_or(false),
            },
            headers: headers.into_iter().flatten().filter_map(header).collect(),
            counts: on(raw, "reportUsage"),
            shows_thinking: on(raw, "showReasoning").unwrap_or(true),
        })
    }

    /// The ones in the settings. Of two with one id the first counts: the second would otherwise
    /// be sent the first one's key.
    pub(crate) fn list(raw: Option<&Value>) -> Vec<Self> {
        let mut seen = HashSet::new();
        let list = raw.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        list.iter().filter_map(Self::read).filter(|connection| seen.insert(connection.id.clone())).collect()
    }
}

/// The key kept for a connection in `secrets.json`.
pub(crate) fn key(path: &Path, connection: &str) -> Result<Option<Key>> {
    let text = match std::fs::read_to_string(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        other => other.map_err(Error::file(path))?,
    };
    // What serde says about a broken file can quote it, and this one holds keys.
    let keys: Map<String, Value> =
        serde_json::from_str(&text).map_err(|_| Error::damaged(path, "it doesn't hold keys"))?;
    Ok(keys.get(connection).and_then(Value::as_str).and_then(Key::new))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_connection_is_read_as_3_x_does() {
        let list = Connection::list(Some(&json!([
            { "id": "a", "provider": "openrouter", "routing": { "order": ["Anthropic"], "allow_fallbacks": false } },
            { "id": " b ", "name": " Mine ", "baseUrl": " http://localhost:1234/v1 ", "showReasoning": false,
              "reportUsage": false, "headers": { "X-One": "1", "X-Two": 2, "Authorization": "" } },
            { "id": "a", "name": "A second one with the first one's id" },
            { "name": "No id" },
            "nonsense",
        ])));
        let [router, mine] = &*list else { panic!("{} connections", list.len()) };
        assert_eq!((&*router.name, &*router.address), ("OpenRouter", "https://openrouter.ai/api/v1"));
        assert_eq!((router.kind(), mine.kind()), ("openrouter", "custom"));
        assert_eq!((&*router.routing.order, router.routing.strict), (&["Anthropic".to_owned()][..], true));
        assert_eq!((router.counts, router.shows_thinking), (None, true));
        assert_eq!((&*mine.id, &*mine.name, &*mine.address), ("b", "Mine", "http://localhost:1234/v1"));
        assert_eq!((mine.counts, mine.shows_thinking), (Some(false), false));
        let headers: Vec<_> = mine.headers.iter().map(|(name, value)| (&**name, &**value)).collect();
        assert_eq!(headers, [("X-One", "1"), ("Authorization", "")]);
        assert_eq!(Connection::list(None), []);
    }

    #[test]
    fn a_key_is_never_printed() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("secrets.json");
        assert_eq!(key(&path, "a").unwrap(), None, "no file, no key");
        std::fs::write(&path, r#"{ "a": " sk-secret ", "b": " " }"#).unwrap();
        let found = key(&path, "a").unwrap().unwrap();
        assert_eq!(found.reveal(), "sk-secret");
        assert_eq!(format!("{found:?}"), "Key(hidden)");
        assert_eq!(key(&path, "b").unwrap(), None);
        std::fs::write(&path, r#"{ "a": sk-secret }"#).unwrap();
        assert!(!key(&path, "a").unwrap_err().to_string().contains("sk-"));
    }
}
