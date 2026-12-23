//! Where models are reached: an address, its key, and what a person set for it.
//!
//! A connection says nothing about models. Those are picked for each job, so picking one for the
//! chat never changes what a summary runs on.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use serde_json::{Map, Value, json};
use wackchatter_story::js;

use crate::{Error, Result, files};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connection {
    /// Never shown and never changed: the key is kept under it, and settings point to it.
    pub id: String,
    pub name: String,
    pub kind: Kind,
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

/// What a server is, which decides how it is spoken to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    OpenRouter,
    /// It speaks as OpenAI does. Nearly every server can, and in 3.x all of them had to.
    #[default]
    Compatible,
    /// It speaks as Anthropic does.
    Anthropic,
    /// It speaks as Google does.
    Google,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Compatible, Self::OpenRouter, Self::Anthropic, Self::Google];

    /// What chats, the usage log and the settings have for it.
    pub fn word(self) -> &'static str {
        match self {
            Self::OpenRouter => "openrouter",
            Self::Compatible => "custom",
            Self::Anthropic => "anthropic",
            Self::Google => "google",
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::OpenRouter => "OpenRouter",
            Self::Compatible => "OpenAI-compatible",
            Self::Anthropic => "Anthropic",
            Self::Google => "Google",
        }
    }

    /// Where the maker of each has its own.
    pub fn address(self) -> &'static str {
        match self {
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Compatible => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com",
            Self::Google => "https://generativelanguage.googleapis.com/v1beta",
        }
    }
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

    /// Its last four letters, by which somebody knows which one it is. Nothing of a short one: that
    /// would be too much of it.
    pub fn ending(&self) -> &str {
        let ending = self.0.char_indices().rev().nth(3).map_or(0, |(at, _)| at);
        if self.0.len() < 16 { "" } else { &self.0[ending..] }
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
    /// Whether the two reach the same server. A key belongs to the server it is for, and not to the
    /// name somebody gave it.
    pub fn same_server(&self, other: &Self) -> bool {
        let address = |of: &Self| of.address.trim().trim_end_matches('/').to_owned();
        self.kind == other.kind && address(self) == address(other)
    }

    /// One as the settings have it. `None` without an id: nothing could find its key.
    pub fn read(raw: &Value) -> Option<Self> {
        let kind = raw.get("provider").and_then(Value::as_str).and_then(Kind::read).unwrap_or_default();
        let routing = raw.get("routing").unwrap_or(&Value::Null);
        let headers = raw.get("headers").and_then(Value::as_object);
        let header = |(name, value): (&String, &Value)| Some((name.clone(), value.as_str()?.to_owned()));
        Some(Self {
            id: text(raw, "id")?.to_owned(),
            name: text(raw, "name").unwrap_or(kind.name()).to_owned(),
            kind,
            address: text(raw, "baseUrl").unwrap_or(kind.address()).to_owned(),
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

    /// Writes this over what the settings have for it. Only what is different is touched, so that
    /// everything else there comes out as it went in.
    pub(crate) fn write(&self, raw: &mut Map<String, Value>) {
        let old = Self::read(&Value::Object(raw.clone()));
        let old = old.as_ref();
        let mut put = |key: &str, same: bool, value: Option<Value>| match value {
            _ if same => {}
            Some(value) => _ = raw.insert(key.to_owned(), value),
            None => _ = raw.shift_remove(key),
        };
        let given = |list: &[String]| (!list.is_empty()).then(|| json!(list));
        put("id", old.is_some_and(|old| old.id == self.id), Some(json!(self.id)));
        put("name", old.is_some_and(|old| old.name == self.name), Some(json!(self.name)));
        put("provider", old.is_some_and(|old| old.kind == self.kind), Some(json!(self.kind.word())));
        put("baseUrl", old.is_some_and(|old| old.address == self.address), Some(json!(self.address)));
        let shows = old.is_some_and(|old| old.shows_thinking == self.shows_thinking);
        put("showReasoning", shows, Some(json!(self.shows_thinking)));
        put("reportUsage", old.is_some_and(|old| old.counts == self.counts), self.counts.map(Value::from));
        let headers: Map<String, Value> =
            self.headers.iter().map(|(name, value)| (name.clone(), json!(value))).collect();
        let same = old.map_or(headers.is_empty(), |old| old.headers == self.headers);
        put("headers", same, (!headers.is_empty()).then_some(Value::Object(headers)));

        let was = old.map(|old| old.routing.clone()).unwrap_or_default();
        if was != self.routing {
            let routing = raw.entry("routing").or_insert_with(|| json!({}));
            if !routing.is_object() {
                *routing = json!({});
            }
            let Value::Object(routing) = routing else { return };
            let mut put = |key: &str, same: bool, value: Option<Value>| match value {
                _ if same => {}
                Some(value) => _ = routing.insert(key.to_owned(), value),
                None => _ = routing.shift_remove(key),
            };
            let Routing { order, strict, quantizations, middle_out } = &self.routing;
            put("order", was.order == *order, given(order));
            put("allow_fallbacks", was.strict == *strict, Some(json!(!strict)));
            put("quantizations", was.quantizations == *quantizations, given(quantizations));
            put("middleOut", was.middle_out == *middle_out, Some(json!(middle_out)));
        }
    }

    /// The ones in the settings. Of two with one id the first counts: the second would otherwise
    /// be sent the first one's key.
    pub(crate) fn list(raw: Option<&Value>) -> Vec<Self> {
        let mut seen = HashSet::new();
        let list = raw.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        list.iter().filter_map(Self::read).filter(|connection| seen.insert(connection.id.clone())).collect()
    }
}

fn keys(path: &Path) -> Result<Map<String, Value>> {
    let text = match std::fs::read_to_string(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        other => other.map_err(Error::file(path))?,
    };
    // What serde says about a broken file can quote it, and this one holds keys.
    serde_json::from_str(&text).map_err(|_| Error::damaged(path, "it doesn't hold keys"))
}

/// The key kept for a connection in `secrets.json`.
pub(crate) fn key(path: &Path, connection: &str) -> Result<Option<Key>> {
    Ok(keys(path)?.get(connection).and_then(Value::as_str).and_then(Key::new))
}

/// Keeps a key for a connection, or forgets the one it has. A file that can't be read is left as it
/// is: the other connections' keys may still be in there.
pub(crate) fn set_key(path: &Path, connection: &str, key: Option<&Key>) -> Result<()> {
    let mut keys = keys(path)?;
    let before = keys.get(connection).cloned();
    match key {
        Some(key) => _ = keys.insert(connection.to_owned(), key.reveal().into()),
        None => _ = keys.shift_remove(connection),
    }
    if keys.get(connection) == before.as_ref() {
        return Ok(());
    }
    files::write_private(path, js::stringify_readable(&keys).as_bytes())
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
        assert_eq!((router.kind.word(), mine.kind.word()), ("openrouter", "custom"));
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
        assert_eq!(Key::new("sk-or-v1-0123456789abcdef").unwrap().ending(), "cdef");
        assert_eq!(Key::new("sk-short").unwrap().ending(), "", "half of it is no hint");
    }

    #[test]
    fn a_key_is_kept_and_forgotten_without_touching_the_others() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("secrets.json");
        let keep = |id: &str, new: &str| set_key(&path, id, Key::new(new).as_ref()).unwrap();
        keep("a", " sk-one ");
        keep("b", "sk-two");
        keep("a", "sk-three");
        let held = |id: &str| key(&path, id).unwrap().map(|key| key.reveal().to_owned());
        assert_eq!((held("a").as_deref(), held("b").as_deref()), (Some("sk-three"), Some("sk-two")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "nobody else on this computer reads it");
        }
        keep("a", "");
        assert_eq!((held("a"), held("b").as_deref()), (None, Some("sk-two")));
        std::fs::write(&path, "{ torn").unwrap();
        assert!(set_key(&path, "a", Key::new("sk-new").as_ref()).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ torn", "it is left for somebody to mend");
    }

    #[test]
    fn only_what_changed_is_written() {
        let mut raw = json!({
            "id": "a", "provider": "openrouter", "baseUrl": " https://openrouter.ai/api/v1 ", "someday": 1,
            "routing": { "order": ["Anthropic"], "sort": "price" }, "headers": { "X-One": "1", "X-Two": 2 },
        });
        let read = |raw: &Value| Connection::read(raw).unwrap();
        let write = |raw: &mut Value, connection: &Connection| connection.write(raw.as_object_mut().unwrap());
        let (before, same) = (raw.clone(), read(&raw));
        write(&mut raw, &same);
        assert_eq!(raw, before);
        let mut changed = same;
        (changed.name, changed.counts, changed.routing.strict) = ("Router".into(), Some(true), true);
        write(&mut raw, &changed);
        assert_eq!(read(&raw), changed);
        assert_eq!((&raw["someday"], &raw["routing"]["sort"]), (&json!(1), &json!("price")));
        assert_eq!((&raw["baseUrl"], &raw["headers"]["X-Two"]), (&before["baseUrl"], &json!(2)));
        (changed.counts, changed.headers, changed.routing.order) = (None, Vec::new(), Vec::new());
        write(&mut raw, &changed);
        assert_eq!(read(&raw), changed);
        assert!(raw.get("headers").is_none() && raw.get("reportUsage").is_none());

        let new = Connection {
            id: "b".into(),
            name: "Claude".into(),
            kind: Kind::Anthropic,
            address: Kind::Anthropic.address().into(),
            shows_thinking: true,
            ..Connection::default()
        };
        let mut raw = json!({});
        write(&mut raw, &new);
        assert_eq!(
            raw,
            json!({ "id": "b", "name": "Claude", "provider": "anthropic", "baseUrl": "https://api.anthropic.com",
                    "showReasoning": true })
        );
        assert_eq!(read(&raw), new);
    }

    #[test]
    fn a_key_goes_with_the_server_it_is_for() {
        let at = |kind, address: &str| Connection { kind, address: address.into(), ..Connection::default() };
        let mine = at(Kind::Compatible, "http://localhost:1234/v1");
        assert!(mine.same_server(&at(Kind::Compatible, " http://localhost:1234/v1/ ")));
        assert!(!mine.same_server(&at(Kind::Compatible, "http://localhost:5678/v1")));
        assert!(!mine.same_server(&at(Kind::Anthropic, "http://localhost:1234/v1")));
    }
}
