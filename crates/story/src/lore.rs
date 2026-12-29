//! Lorebooks: facts that go into a prompt when the chat mentions them.
//!
//! The same book comes in two shapes. A file of its own keeps the entries by number, in an object.
//! A character card keeps them in a list and calls half the fields something else (`keys` for
//! `key`, `insertion_order` for `order`, `enabled` for the opposite of `disable`), with whatever
//! the card format has no word for in each entry's `extensions`. A book is held here the way a
//! file has it, and goes back out in either shape.
//!
//! `useProbability` and `selectiveLogic` look like slips among the `extensions`, which are written
//! `like_this`. They are SillyTavern's own spelling, and any other loses the setting.

mod active;
mod keys;
mod typed;

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::js;

pub use active::{Fired, Lore, Owner, Placement, Reason, Search, Settings, Skipped, Source, Which, Why};
pub use typed::{join, split};

/// A book with every gap in its entries filled.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    /// Everything but the entries, which leave an empty place here to go back to.
    fields: Map<String, Value>,
    /// Shared with every other copy of the book, until one of them changes: somebody typing in one
    /// entry of a thousand makes a copy with every key.
    entries: BTreeMap<u64, Arc<Entry>>,
    /// The book as the card had it, for the fields of it that nobody here knows.
    original: Option<Map<String, Value>>,
}

/// One entry, by the names a file of its own has for the fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry(Map<String, Value>);

/// Where an entry goes. These numbers are the format's.
pub mod position {
    pub const BEFORE: u8 = 0;
    pub const AFTER: u8 = 1;
    /// Around the author's note. Not a place here: they join the lore before and after the card.
    pub const NOTE_TOP: u8 = 2;
    pub const NOTE_BOTTOM: u8 = 3;
    /// Among the messages, counted back from the last one.
    pub const AT_DEPTH: u8 = 4;
    /// Around the example messages. As with the note.
    pub const EXAMPLES_TOP: u8 = 5;
    pub const EXAMPLES_BOTTOM: u8 = 6;
    /// Wherever `{{outlet::name}}` says, which nothing here has.
    pub const OUTLET: u8 = 7;
}

/// What an entry's second list of keys asks for once one of the first has been found.
pub mod logic {
    pub const ANY: u8 = 0;
    pub const NOT_ALL: u8 = 1;
    pub const NONE: u8 = 2;
    pub const ALL: u8 = 3;
}

/// What a field can hold. Anything else in it counts as nothing.
#[derive(Clone, Copy)]
enum Holds {
    Texts,
    Text,
    Flag,
    Number,
    /// A whole number, from nought up to this one.
    Choice(u8),
    Object,
}

impl Holds {
    fn read(self, value: &Value) -> Option<Value> {
        let fits = match self {
            Self::Texts => {
                let texts = value.as_array()?.iter().filter(|text| text.is_string());
                return Some(texts.cloned().collect());
            }
            Self::Text => value.is_string(),
            Self::Flag => value.is_boolean(),
            Self::Number => value.is_number(),
            Self::Choice(last) => value.as_f64().is_some_and(|n| n.fract() == 0.0 && (0.0..=last.into()).contains(&n)),
            Self::Object => value.is_object(),
        };
        fits.then(|| value.clone())
    }
}

/// What a card has for an entry itself: its name there, its name in a file, and what it holds.
const IN_CARD: [(&str, &str, Holds); 7] = [
    ("keys", "key", Holds::Texts),
    ("secondary_keys", "keysecondary", Holds::Texts),
    ("comment", "comment", Holds::Text),
    ("content", "content", Holds::Text),
    ("constant", "constant", Holds::Flag),
    ("selective", "selective", Holds::Flag),
    ("insertion_order", "order", Holds::Number),
];

/// The same for what a card keeps in the entry's `extensions`, in the order SillyTavern writes it.
const IN_EXTENSIONS: [(&str, &str, Holds); 24] = [
    ("position", "position", Holds::Choice(position::OUTLET)),
    ("exclude_recursion", "excludeRecursion", Holds::Flag),
    ("prevent_recursion", "preventRecursion", Holds::Flag),
    ("display_index", "displayIndex", Holds::Number),
    ("probability", "probability", Holds::Number),
    ("useProbability", "useProbability", Holds::Flag),
    ("depth", "depth", Holds::Number),
    ("selectiveLogic", "selectiveLogic", Holds::Choice(logic::ALL)),
    ("outlet_name", "outletName", Holds::Text),
    ("group", "group", Holds::Text),
    ("group_override", "groupOverride", Holds::Flag),
    ("group_weight", "groupWeight", Holds::Number),
    ("scan_depth", "scanDepth", Holds::Number),
    ("case_sensitive", "caseSensitive", Holds::Flag),
    ("match_whole_words", "matchWholeWords", Holds::Flag),
    ("use_group_scoring", "useGroupScoring", Holds::Flag),
    ("automation_id", "automationId", Holds::Text),
    ("role", "role", Holds::Choice(2)),
    ("vectorized", "vectorized", Holds::Flag),
    ("sticky", "sticky", Holds::Number),
    ("cooldown", "cooldown", Holds::Number),
    ("delay", "delay", Holds::Number),
    ("triggers", "triggers", Holds::Texts),
    ("ignore_budget", "ignoreBudget", Holds::Flag),
];

/// What a field of an entry in a file holds, unless it is one that goes through as it is.
fn holds(field: &str) -> Option<Holds> {
    match field {
        "disable" => Some(Holds::Flag),
        "extensions" => Some(Holds::Object),
        _ => IN_CARD.iter().chain(&IN_EXTENSIONS).find(|(_, name, _)| *name == field).map(|(.., holds)| *holds),
    }
}

impl Book {
    pub fn new(name: &str) -> Self {
        Self::read(&json!({ "name": name, "entries": {} }), name)
    }

    /// Reads a book from a file, in either shape, whatever state it is in. `name` is for a book
    /// that has none.
    pub fn read(raw: &Value, name: &str) -> Self {
        let empty = Map::new();
        let source = raw.as_object().unwrap_or(&empty);
        let called =
            |own: Option<&Value>| json!(own.and_then(Value::as_str).filter(|own| !own.is_empty()).unwrap_or(name));
        if source.get("entries").is_some_and(Value::is_array) {
            let mut book = Self::from_card(source);
            book.fields.insert("name".into(), called(source.get("name")));
            // It isn't in a card any more, so there is nothing for it to go back into.
            book.original = None;
            return book;
        }

        let mut listed: Vec<_> = source.get("entries").and_then(Value::as_object).into_iter().flatten().collect();
        // JavaScript goes through an object's numbers first, from the lowest.
        listed.sort_by_key(|(key, _)| key.parse::<u32>().map_or(u64::MAX, u64::from));
        let mut entries = BTreeMap::new();
        let mut index = 0;
        for (key, raw) in listed {
            let Some(raw) = raw.as_object() else { continue };
            let uid = match raw.get("uid").filter(|uid| uid.is_number()) {
                Some(uid) => whole(uid),
                None => leading_digits(key),
            };
            let Some(uid) = uid else { continue };
            entries.insert(uid, Arc::new(Entry::from_file(raw, uid, index)));
            index += 1;
        }

        let mut fields = source.clone();
        let original = fields.shift_remove("originalData").and_then(|original| match original {
            Value::Object(original) => Some(original),
            _ => None,
        });
        fields.insert("name".into(), called(source.get("name")));
        fields.insert("entries".into(), Value::Null);
        fields.insert(
            "extensions".into(),
            source.get("extensions").and_then(|own| Holds::Object.read(own)).unwrap_or(json!({})),
        );
        Self { fields, entries, original }
    }

    /// Reads a card's `character_book`.
    pub fn from_card(book: &Map<String, Value>) -> Self {
        let mut original = book.clone();
        let mut listed: Vec<Value> = match original.shift_remove("entries") {
            Some(Value::Array(entries)) => entries.into_iter().filter(Value::is_object).collect(),
            _ => Vec::new(),
        };
        // An entry keeps its own number, unless another had it first.
        let own = |raw: &Value| raw.get("id").and_then(whole);
        let taken: HashSet<u64> = listed.iter().filter_map(own).collect();
        let mut free = (0..).filter(|uid| !taken.contains(uid));
        let mut entries = BTreeMap::new();
        for (index, raw) in listed.iter_mut().enumerate() {
            let uid = own(raw).filter(|uid| !entries.contains_key(uid)).or_else(|| free.next()).unwrap_or_default();
            // So that it is found again when the book is written.
            raw["id"] = json!(uid);
            if let Some(raw) = raw.as_object() {
                entries.insert(uid, Arc::new(Entry::from_card(raw, uid, index)));
            }
        }

        let mut fields = Map::new();
        fields.insert("name".into(), book.get("name").cloned().unwrap_or_default());
        for field in ["description", "scan_depth", "token_budget", "recursive_scanning"] {
            if let Some(value) = book.get(field) {
                fields.insert(field.into(), value.clone());
            }
        }
        let extensions = book.get("extensions").and_then(|own| Holds::Object.read(own));
        fields.insert("extensions".into(), extensions.unwrap_or(json!({})));
        fields.insert("entries".into(), Value::Null);
        original.insert("entries".into(), listed.into());
        Self { fields, entries, original: Some(original) }
    }

    /// The file for a book called `name`: four spaces, and a line end.
    ///
    /// A card finds its book by its file's name, so the name in the file follows that.
    pub fn to_json(&self, name: &str) -> String {
        let mut file = self.fields.clone();
        file.insert("name".into(), json!(name));
        let entries: Map<_, _> =
            self.entries.iter().map(|(uid, entry)| (uid.to_string(), Value::Object(entry.0.clone()))).collect();
        file.insert("entries".into(), Value::Object(entries));
        js::stringify_pretty(&file) + "\n"
    }

    /// The `character_book` of a card.
    ///
    /// Every entry is laid over what the card had for it, so whatever another tool wrote there is
    /// still there afterwards.
    pub fn to_card(&self, name: &str) -> Map<String, Value> {
        let mut book = self.original.clone().unwrap_or_default();
        let before = match book.get_mut("entries").map(Value::take) {
            Some(Value::Array(entries)) => entries,
            _ => Vec::new(),
        };
        book.insert("name".into(), json!(name));
        for field in ["description", "scan_depth", "token_budget", "recursive_scanning"] {
            if let Some(value) = self.fields.get(field) {
                book.insert(field.into(), value.clone());
            }
        }
        // SillyTavern leaves this out, though its own check asks for it.
        book.insert("extensions".into(), self.fields.get("extensions").cloned().unwrap_or(json!({})));
        let entries = self.entries().into_iter().map(|entry| {
            let before = before.iter().find(|raw| raw.get("id").and_then(whole) == Some(entry.uid()));
            entry.to_card(before.and_then(Value::as_object).cloned().unwrap_or_default())
        });
        let entries = entries.map(Value::Object).collect();
        book.insert("entries".into(), entries);
        book
    }

    pub fn name(&self) -> &str {
        self.fields.get("name").and_then(Value::as_str).unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The entries as a list shows them. That order is a place of its own, and has nothing to do
    /// with an entry's `order`, which is how much it weighs in a prompt.
    pub fn entries(&self) -> Vec<&Arc<Entry>> {
        let mut entries: Vec<_> = self.entries.values().collect();
        entries.sort_by(|a, b| a.number("displayIndex").total_cmp(&b.number("displayIndex")));
        entries
    }

    pub fn entry(&self, uid: u64) -> Option<&Entry> {
        self.entries.get(&uid).map(|entry| &**entry)
    }

    pub fn entry_mut(&mut self, uid: u64) -> Option<&mut Entry> {
        self.entries.get_mut(&uid).map(Arc::make_mut)
    }

    /// Has the entries listed in this order, by their numbers. Any that isn't named stays where it was.
    pub fn arrange(&mut self, order: &[u64]) {
        for (index, uid) in order.iter().enumerate() {
            if let Some(entry) = self.entry_mut(*uid)
                && entry.number("displayIndex") != index as f64
            {
                entry.set("displayIndex", json!(index));
            }
        }
    }

    /// Adds an empty entry at the end of the list, and says its number.
    ///
    /// That is one past the highest there has ever been, deleted ones in the card included. An
    /// entry with a number that was used before would be laid over what the card had for the old
    /// one, and inherit it.
    pub fn add(&mut self) -> u64 {
        let original = self.original.as_ref().and_then(|book| book.get("entries")?.as_array());
        let before = original.into_iter().flatten().filter_map(|raw| raw.get("id").and_then(whole));
        let uid = self.entries.keys().copied().chain(before).max().map_or(0, |last| last + 1);
        let last = self.entries.values().map(|entry| entry.number("displayIndex")).fold(-1.0, f64::max);
        let mut entry = Entry::blank(uid);
        entry.set("displayIndex", json!(last.trunc() as i64 + 1));
        self.entries.insert(uid, Arc::new(entry));
        uid
    }

    pub fn remove(&mut self, uid: u64) -> Option<Arc<Entry>> {
        self.entries.remove(&uid)
    }

    /// Has an entry be as it is in `before`: back again if it is gone, and gone if it wasn't there. It
    /// stays where it is in the list.
    pub fn restore(&mut self, uid: u64, before: &Self) {
        let Some(old) = before.entries.get(&uid) else {
            self.entries.remove(&uid);
            return;
        };
        let mut entry = Entry::clone(old);
        if let Some(at) = self.entries.get(&uid).and_then(|now| now.get("displayIndex")) {
            entry.set("displayIndex", at.clone());
        }
        self.entries.insert(uid, Arc::new(entry));
    }

    /// What was made of this book here, on top of what somebody else has made of it: `was` is what
    /// both of them began with. Where both changed the same thing, what was made of it here stands.
    #[must_use]
    pub fn on_top_of(&self, was: &Self, theirs: &Self) -> Self {
        let mut book = theirs.clone();
        for (uid, ours) in &self.entries {
            match (was.entries.get(uid), book.entries.get_mut(uid)) {
                (Some(before), _) if before == ours => {}
                (Some(before), Some(theirs)) => {
                    let changed = ours.0.iter().filter(|(field, value)| before.get(field) != Some(value));
                    let theirs = Arc::make_mut(theirs);
                    changed.for_each(|(field, value)| theirs.set(field, value.clone()));
                }
                // They deleted what was still worked on here.
                (Some(_), None) | (None, None) => _ = book.entries.insert(*uid, Arc::clone(ours)),
                (None, Some(_)) => {
                    let free = book.entries.last_key_value().map_or(0, |(last, _)| last + 1);
                    let mut ours = Entry::clone(ours);
                    ours.set("uid", json!(free));
                    book.entries.insert(free, Arc::new(ours));
                }
            }
        }
        // One that was deleted here stays, if they did something with it.
        let gone = was.entries.iter().filter(|(uid, _)| !self.entries.contains_key(uid));
        for (uid, before) in gone {
            if book.entries.get(uid) == Some(before) {
                book.entries.remove(uid);
            }
        }
        book
    }
}

impl Entry {
    /// SillyTavern's own new entry.
    fn blank(uid: u64) -> Self {
        let blank = json!({
            "uid": uid, "key": [], "keysecondary": [], "comment": "", "content": "", "constant": false,
            "selective": true, "selectiveLogic": logic::ANY, "addMemo": false, "order": 100, "displayIndex": uid,
            "position": position::BEFORE, "disable": false, "ignoreBudget": false, "excludeRecursion": false,
            "preventRecursion": false, "delayUntilRecursion": 0, "probability": 100, "useProbability": true,
            "depth": 4, "outletName": "", "group": "", "groupOverride": false, "groupWeight": 100,
            // Null follows the app's own setting.
            "scanDepth": null, "caseSensitive": null, "matchWholeWords": null, "useGroupScoring": null,
            "automationId": "", "role": 0, "vectorized": false, "sticky": null, "cooldown": null, "delay": null,
            "triggers": [], "extensions": {},
        });
        if let Value::Object(blank) = blank { Self(blank) } else { Self(Map::new()) }
    }

    fn from_file(raw: &Map<String, Value>, uid: u64, index: usize) -> Self {
        let mut entry = Self::blank(uid);
        entry.set("displayIndex", json!(index));
        for (field, value) in raw.iter().filter(|(field, _)| *field != "uid") {
            // What nobody here knows stays as it is.
            if let Some(value) = holds(field).map_or_else(|| Some(value.clone()), |holds| holds.read(value)) {
                entry.set(field, value);
            }
        }
        entry
    }

    fn from_card(raw: &Map<String, Value>, uid: u64, index: usize) -> Self {
        let none = Map::new();
        let extensions = raw.get("extensions").and_then(Value::as_object).unwrap_or(&none);
        let mut entry = Self::blank(uid);
        entry.set("displayIndex", json!(index));
        entry.set("selective", json!(false));
        entry.set("disable", json!(raw.get("enabled") == Some(&Value::Bool(false))));
        entry.set("addMemo", json!(raw.get("comment").is_some_and(js::truthy)));
        // The real place is among the extensions. Tools that aren't SillyTavern know only two.
        let before = raw.get("position").and_then(Value::as_str) == Some("before_char");
        entry.set("position", json!(if before { position::BEFORE } else { position::AFTER }));
        let delay = extensions.get("delay_until_recursion").filter(|delay| delay.is_number() || delay.is_boolean());
        entry.set("delayUntilRecursion", delay.cloned().unwrap_or(json!(false)));
        let in_card = IN_CARD.iter().map(|field| (raw, field));
        for (from, (theirs, ours, holds)) in in_card.chain(IN_EXTENSIONS.iter().map(|field| (extensions, field))) {
            if let Some(value) = from.get(*theirs).and_then(|value| holds.read(value)) {
                entry.set(ours, value);
            }
        }
        entry.set("extensions", Value::Object(extensions.clone()));
        entry
    }

    /// Lays the entry over what the card had for it.
    fn to_card(&self, mut raw: Map<String, Value>) -> Map<String, Value> {
        let own = |field: &str| self.0.get(field).cloned().unwrap_or_default();
        raw.insert("id".into(), json!(self.uid()));
        for (theirs, ours, _) in IN_CARD {
            raw.insert(theirs.into(), own(ours));
        }
        raw.insert("enabled".into(), json!(!self.flag("disable")));
        let before = self.number("position") == f64::from(position::BEFORE);
        raw.insert("position".into(), json!(if before { "before_char" } else { "after_char" }));
        // Always, as SillyTavern does, and nobody reads it: a key is a pattern when it looks like
        // one.
        raw.insert("use_regex".into(), json!(true));
        let mut extensions = self.0.get("extensions").and_then(Value::as_object).cloned().unwrap_or_default();
        for (theirs, ours, _) in IN_EXTENSIONS {
            extensions.insert(theirs.into(), own(ours));
            if theirs == "prevent_recursion" {
                extensions.insert("delay_until_recursion".into(), own("delayUntilRecursion"));
            }
        }
        raw.insert("extensions".into(), Value::Object(extensions));
        raw
    }

    pub fn uid(&self) -> u64 {
        self.0.get("uid").and_then(whole).unwrap_or_default()
    }

    pub fn get(&self, field: &str) -> Option<&Value> {
        self.0.get(field)
    }

    pub fn set(&mut self, field: &str, value: Value) {
        self.0.insert(field.into(), value);
    }

    pub fn text(&self, field: &str) -> &str {
        self.0.get(field).and_then(Value::as_str).unwrap_or_default()
    }

    pub fn flag(&self, field: &str) -> bool {
        self.0.get(field) == Some(&Value::Bool(true))
    }

    pub fn number(&self, field: &str) -> f64 {
        self.0.get(field).and_then(Value::as_f64).unwrap_or_default()
    }

    pub fn texts(&self, field: &str) -> Vec<&str> {
        self.0.get(field).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
    }

    /// What a list calls it: its note, its first key, or its number.
    pub fn label(&self) -> String {
        let note = js::trim(self.text("comment"));
        let first = || self.texts("key").into_iter().map(js::trim).find(|key| !key.is_empty());
        match Some(note).filter(|note| !note.is_empty()).or_else(first) {
            Some(label) => label.to_owned(),
            None => format!("#{}", self.uid()),
        }
    }
}

/// A number that can be an entry's: whole, and nought or more.
fn whole(value: &Value) -> Option<u64> {
    value.as_f64().filter(|n| n.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(n)).map(|n| n as u64)
}

/// `parseInt(text, 10)`, for what an entry without a number of its own is kept under.
fn leading_digits(text: &str) -> Option<u64> {
    let text = js::trim_start(text);
    let text = text.strip_prefix('+').unwrap_or(text);
    text[..text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len())].parse().ok()
}

#[cfg(test)]
mod tests;
