//! Character cards, in the Tavern V2 and V3 formats as SillyTavern writes them.
//!
//! A card keeps its fields twice: under `data`, and again at the top level, where the first
//! version of the format had them. Other tools put keys of their own in both places. So a card is
//! held here as the JSON it came as, tidied where this app relies on it and otherwise untouched,
//! and an edit is laid over that. Rebuilding one from a list of known fields would quietly delete
//! whatever its author's other tools had stored.

pub mod openings;
mod outline;
pub mod reading;
pub mod sheet;
pub mod talk;
pub mod work;

use std::sync::LazyLock;

use regress::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::js;

/// The fields that exist in both places under the same name.
const MIRRORED: [&str; 6] = ["name", "description", "personality", "scenario", "first_mes", "mes_example"];

/// A card, always with a full `data` block and its older copy in step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card(Map<String, Value>);

impl Card {
    /// Reads any version of the format.
    pub fn read(raw: Value) -> Result<Self, &'static str> {
        let Value::Object(source) = raw else { return Err("A character card has to be a JSON object.") };
        let inner = source.get("data").and_then(Value::as_object).cloned();
        let versioned = source.get("spec").is_some_and(Value::is_string);
        if !versioned && inner.is_none() && !MIRRORED.iter().all(|field| source.contains_key(*field)) {
            return Err("This isn't a character card: it has no version, and fields every card has are missing.");
        }

        // The first version of the format has nothing but the top level.
        let primary = inner.clone().unwrap_or_else(|| source.clone());
        let mut data = inner.unwrap_or_default();
        let first = |keys: &[&str]| {
            // The first of these that is there at all, and then only if it is text.
            let found = primary.get(keys[0]).filter(|v| !v.is_null());
            let found = found.or_else(|| keys[1..].iter().find_map(|key| source.get(*key).filter(|v| !v.is_null())));
            Value::String(found.and_then(Value::as_str).unwrap_or_default().to_owned())
        };
        let texts = |value: Option<&Value>| {
            let entries = value.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
            Value::Array(entries.iter().filter(|entry| entry.is_string()).cloned().collect())
        };

        for field in MIRRORED {
            data.insert(field.into(), first(&[field, field]));
        }
        data.insert("creator_notes".into(), first(&["creator_notes", "creatorcomment", "creator_notes"]));
        for field in ["system_prompt", "post_history_instructions"] {
            data.insert(field.into(), first(&[field]));
        }
        data.insert("alternate_greetings".into(), texts(primary.get("alternate_greetings")));
        data.insert("tags".into(), texts(primary.get("tags").filter(|v| !v.is_null()).or_else(|| source.get("tags"))));
        for field in ["creator", "character_version"] {
            data.insert(field.into(), first(&[field]));
        }

        let mut extensions = primary.get("extensions").and_then(Value::as_object).cloned().unwrap_or_default();
        let outer = |key: &str| extensions.get(key).filter(|v| !v.is_null()).or_else(|| source.get(key));
        let talkativeness = outer("talkativeness").and_then(js::to_number).unwrap_or(0.5);
        let favourite = outer("fav").is_some_and(js::truthy);
        extensions.insert("talkativeness".into(), json!(talkativeness));
        extensions.insert("fav".into(), json!(favourite));
        data.insert("extensions".into(), Value::Object(extensions));

        if let Some(book) = primary.get("character_book").and_then(Value::as_object) {
            let mut book = book.clone();
            // SillyTavern leaves this out, though its own check asks for it.
            let extensions = book.get("extensions").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| json!({}));
            let entries = book.get("entries").filter(|v| v.is_array()).cloned().unwrap_or_else(|| json!([]));
            book.insert("extensions".into(), extensions);
            book.insert("entries".into(), entries);
            data.insert("character_book".into(), Value::Object(book));
        }

        // Our own changelog: tidied when a card has one, never given to a card that doesn't. One at
        // the top level of a newer card belongs to somebody else.
        if let Some(updates) = primary.get("updates") {
            match updates.as_array() {
                Some(updates) => {
                    data.insert("updates".into(), Value::Array(updates.iter().filter_map(update).collect()))
                }
                None => data.shift_remove("updates"),
            };
        }

        let newest = source.get("spec").and_then(Value::as_str) == Some("chara_card_v3");
        let version = if newest { source.get("spec_version").and_then(Value::as_str).unwrap_or("3.0") } else { "2.0" };
        let version = version.to_owned();
        let mut card = source;
        card.insert("spec".into(), json!(if newest { "chara_card_v3" } else { "chara_card_v2" }));
        card.insert("spec_version".into(), json!(version));
        card.insert("data".into(), Value::Object(data));
        let mut card = Self(card);
        card.mirror();
        Ok(card)
    }

    /// A card with nothing on it.
    pub fn blank() -> Self {
        Self::read(json!({ "spec": "chara_card_v2", "data": {} })).expect("it has a version")
    }

    /// Lays `changes` over the card's `data`, leaving everything else as it was.
    ///
    /// `extensions` are joined key by key. A `character_book` replaces the whole book: a missing
    /// entry has to mean a deleted one.
    #[must_use]
    pub fn with(&self, changes: Map<String, Value>) -> Self {
        let mut card = self.clone();
        let data = card.data_mut();
        for (key, value) in changes {
            match (key.as_str(), value) {
                ("extensions", Value::Object(changes)) => {
                    let mut extensions = data.get("extensions").and_then(Value::as_object).cloned().unwrap_or_default();
                    extensions.extend(changes);
                    data.insert(key, Value::Object(extensions));
                }
                (_, value) => {
                    data.insert(key, value);
                }
            }
        }
        card.mirror();
        card
    }

    /// The card with this lorebook to go with it, by its name, or with none.
    #[must_use]
    pub fn linked_to(&self, book: Option<&str>) -> Self {
        /// SillyTavern's name for it.
        const WORLD: &str = "world";
        let mut card = self.clone();
        let extensions = card.data_mut().entry("extensions").or_insert_with(|| json!({}));
        if !extensions.is_object() {
            *extensions = json!({});
        }
        if let Some(extensions) = extensions.as_object_mut() {
            match book {
                Some(book) => _ = extensions.insert(WORLD.into(), json!(book)),
                None => _ = extensions.shift_remove(WORLD),
            }
        }
        card.mirror();
        card
    }

    pub fn data(&self) -> &Map<String, Value> {
        // `read` put it there, and nothing takes it away.
        static NOTHING: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);
        self.0.get("data").and_then(Value::as_object).unwrap_or(&NOTHING)
    }

    /// A field of `data` as text, empty when it isn't there.
    pub fn text(&self, field: &str) -> &str {
        self.data().get(field).and_then(Value::as_str).unwrap_or_default()
    }

    pub fn name(&self) -> &str {
        self.text("name")
    }

    /// A list of text, such as `tags` or `alternate_greetings`.
    pub fn texts(&self, field: &str) -> impl Iterator<Item = &str> {
        self.data().get(field).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
    }

    /// Every greeting, in the order they are offered. Some cards only have the alternate ones.
    pub fn greetings(&self) -> Vec<&str> {
        let first = self.text("first_mes");
        let others: Vec<&str> = self.texts("alternate_greetings").collect();
        if first.is_empty() && !others.is_empty() { others } else { std::iter::once(first).chain(others).collect() }
    }

    /// The card as it goes into a PNG's `chara` chunk, or its `ccv3` one.
    pub fn to_json(&self, v3: bool) -> String {
        let mut card = self.0.clone();
        card.insert("spec".into(), json!(if v3 { "chara_card_v3" } else { "chara_card_v2" }));
        card.insert("spec_version".into(), json!(if v3 { "3.0" } else { "2.0" }));
        js::stringify(&card)
    }

    /// The card for somebody else, without what only means something in the library it is in.
    #[must_use]
    pub fn for_others(&self) -> Self {
        let mut card = self.clone();
        // Where a version of SillyTavern's keeps the chat somebody last had open.
        card.0.shift_remove("chat");
        let extensions = card.data_mut().entry("extensions").or_insert_with(|| json!({}));
        if let Value::Object(extensions) = extensions {
            extensions.insert("fav".into(), json!(false));
        }
        card.mirror();
        card
    }

    /// The same as text, for a file of its own.
    pub fn to_file(&self) -> String {
        let mut card = self.0.clone();
        let v3 = card.get("spec").and_then(Value::as_str) == Some("chara_card_v3");
        card.insert("spec".into(), json!(if v3 { "chara_card_v3" } else { "chara_card_v2" }));
        card.insert("spec_version".into(), json!(if v3 { "3.0" } else { "2.0" }));
        js::stringify_pretty(&card)
    }

    fn data_mut(&mut self) -> &mut Map<String, Value> {
        let data = self.0.entry("data").or_insert_with(|| json!({}));
        if !data.is_object() {
            *data = json!({});
        }
        data.as_object_mut().expect("it was just made one")
    }

    /// Copies `data` up to where the first version of the format keeps it.
    fn mirror(&mut self) {
        let data = self.data();
        let mut copies: Vec<(&str, Value)> =
            MIRRORED.iter().map(|field| (*field, data.get(*field).cloned().unwrap_or(json!("")))).collect();
        copies.push(("creatorcomment", data.get("creator_notes").cloned().unwrap_or(json!(""))));
        copies.push(("tags", data.get("tags").cloned().unwrap_or(json!([]))));
        let extensions = data.get("extensions");
        let extension = |key: &str| extensions.and_then(|e| e.get(key));
        copies.push(("talkativeness", json!(extension("talkativeness").and_then(js::to_number).unwrap_or(0.5))));
        copies.push(("fav", json!(extension("fav").is_some_and(js::truthy))));
        // Left over. A card is known by its file name, and SillyTavern always writes "none".
        copies.push(("avatar", json!("none")));
        for (key, value) in copies {
            self.0.insert(key.into(), value);
        }
    }
}

/// One readable line about somebody: the first sentence of their description, whose macros are filled
/// in already.
///
/// Many descriptions are a list of fields or a block of markup. A piece of that under a name
/// reads as a fault, so those cards have no line at all.
pub fn intro(description: &str) -> String {
    const LONGEST: usize = 160;
    static LAYOUT: LazyLock<[Regex; 2]> = LazyLock::new(|| {
        // `[Mira= "caring"`, `{ "name":`, `Something: [x`.
        [r#"^(?:[\[{(<]|.{0,60}[=:]\s*["\[{(])"#, r"(?:^|\s)[A-Z][\w' ]{0,20}:\s"]
            .map(|p| Regex::new(p).expect("a pattern of our own"))
    });
    static SENTENCE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^.{20,160}?[.!?](?=\s|$)").expect("a pattern of our own"));

    let words: Vec<&str> = description.split(js::is_space).filter(|word| !word.is_empty()).collect();
    let line = words.join(" ");
    let start = line.char_indices().nth(200).map_or(line.as_str(), |(end, _)| &line[..end]);
    // `Name: Mira Age: 34`: two labels in a row are a list.
    if LAYOUT[0].find(&line).is_some() || LAYOUT[1].find_iter(start).nth(1).is_some() {
        return String::new();
    }
    if let Some(sentence) = SENTENCE.find(&line) {
        return line[sentence.range()].to_owned();
    }
    match line.char_indices().nth(LONGEST) {
        Some(_) => {
            let end = line.char_indices().nth(LONGEST - 1).map_or(line.len(), |(end, _)| end);
            format!("{}…", js::trim_end(&line[..end]))
        }
        None => line,
    }
}

/// Fills the names into a text that stands on its own in a list, and nothing else: a dice roll in it
/// would come out differently every time somebody looks.
pub fn named(text: &str, character: &str, you: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let inside = rest[open + 2..].split_once("}}");
        let name = inside.and_then(|(word, _)| match js::trim(word).to_ascii_lowercase().as_str() {
            "char" | "bot" => Some(character),
            "user" => Some(you),
            _ => None,
        });
        let (Some(name), Some((_, after))) = (name, inside) else {
            // `{{{char}}}` is a macro one brace further along.
            out.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
            continue;
        };
        out.push_str(&rest[..open]);
        out.push_str(name);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// One changelog entry: it has to say something, and a label has to be text.
fn update(entry: &Value) -> Option<Value> {
    let mut entry = entry.as_object()?.clone();
    entry.get("text").and_then(Value::as_str).filter(|text| !js::trim(text).is_empty())?;
    if !entry.get("label").is_some_and(Value::is_string) {
        entry.shift_remove("label");
    }
    Some(Value::Object(entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(raw: Value) -> Card {
        Card::read(raw).unwrap()
    }

    fn changes(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => unreachable!(),
        }
    }

    #[test]
    fn the_first_version_grows_a_data_block() {
        let card = read(json!({
            "name": "Mira", "description": "d", "personality": "p", "scenario": "s", "first_mes": "hi", "mes_example": "",
            "creatorcomment": "notes", "tags": ["a", 1], "fav": "false", "talkativeness": "0.8", "odd": true
        }));
        assert_eq!((card.name(), card.text("creator_notes")), ("Mira", "notes"));
        assert_eq!(card.texts("tags").collect::<Vec<_>>(), ["a"]);
        assert_eq!(card.data()["extensions"], json!({ "talkativeness": 0.8, "fav": true }));
        assert_eq!(
            (&card.0["spec"], &card.0["spec_version"], &card.0["odd"]),
            (&json!("chara_card_v2"), &json!("2.0"), &json!(true))
        );
    }

    #[test]
    fn data_wins_and_the_older_copy_follows() {
        let card = read(
            json!({ "spec": "chara_card_v2", "name": "Old", "data": { "name": "New", "first_mes": null }, "first_mes": "top" }),
        );
        assert_eq!((card.name(), card.0["name"].as_str()), ("New", Some("New")));
        assert_eq!(card.text("first_mes"), "top", "nothing at all falls through to the top level");
        assert_eq!(
            (&card.0["avatar"], &card.0["talkativeness"], &card.0["fav"]),
            (&json!("none"), &json!(0.5), &json!(false))
        );
    }

    #[test]
    fn keys_nobody_knows_survive_an_edit() {
        let card = read(json!({
            "spec": "chara_card_v3", "spec_version": "3.1", "chub": { "id": 1 },
            "data": { "name": "A", "assets": [1], "nickname": "N", "extensions": { "risuai": { "x": 1 }, "world": "w" } }
        }));
        let edited = card.with(changes(json!({ "name": "B", "extensions": { "fav": true } })));
        assert_eq!((edited.name(), &edited.0["name"], &edited.0["fav"]), ("B", &json!("B"), &json!(true)));
        assert_eq!((&edited.0["chub"], &edited.0["spec_version"]), (&json!({ "id": 1 }), &json!("3.1")));
        assert_eq!((&edited.data()["assets"], &edited.data()["nickname"]), (&json!([1]), &json!("N")));
        assert_eq!(
            edited.data()["extensions"],
            json!({ "risuai": { "x": 1 }, "world": "w", "talkativeness": 0.5, "fav": true })
        );
        assert_eq!(card.name(), "A");
    }

    #[test]
    fn a_book_always_has_its_two_parts() {
        let book = |raw: Value| {
            read(json!({ "spec": "chara_card_v2", "data": { "character_book": raw } })).data()["character_book"].clone()
        };
        assert_eq!(
            book(json!({ "name": "n", "odd": 1 })),
            json!({ "name": "n", "odd": 1, "extensions": {}, "entries": [] })
        );
        assert!(!read(json!({ "spec": "chara_card_v2", "data": {} })).data().contains_key("character_book"));
    }

    #[test]
    fn the_changelog_is_tidied_and_never_added() {
        let data = |raw: Value| {
            read(json!({ "spec": "chara_card_v2", "data": raw, "updates": ["somebody else's"] }))
                .data()
                .get("updates")
                .cloned()
        };
        assert_eq!(data(json!({})), None);
        assert_eq!(data(json!({ "updates": "v2" })), None);
        assert_eq!(
            data(
                json!({ "updates": [{ "label": 2, "text": "Renamed", "by": "me" }, { "text": "  " }, 5, { "label": "1.1", "text": "x" }] })
            ),
            Some(json!([{ "text": "Renamed", "by": "me" }, { "label": "1.1", "text": "x" }]))
        );
    }

    #[test]
    fn only_names_are_filled_into_a_list() {
        let named = |text| named(text, "Mira", "Wren");
        assert_eq!(named("{{char}} keeps {{ User }}'s lamp. {{Bot}}!"), "Mira keeps Wren's lamp. Mira!");
        assert_eq!(named("{{random::a::b}} {{{char}}} {{user"), "{{random::a::b}} {Mira} {{user");
        assert_eq!(named("nothing to fill"), "nothing to fill");
    }

    #[test]
    fn something_else_is_refused() {
        for other in [json!([]), json!("card"), json!({ "name": "Only a name" })] {
            assert!(Card::read(other).is_err());
        }
    }

    #[test]
    fn both_versions_are_written_from_one_card() {
        let card = read(json!({ "spec": "chara_card_v2", "data": { "name": "A" } }));
        let v2: Value = serde_json::from_str(&card.to_json(false)).unwrap();
        let v3: Value = serde_json::from_str(&card.to_json(true)).unwrap();
        assert_eq!((&v2["spec"], &v2["spec_version"]), (&json!("chara_card_v2"), &json!("2.0")));
        assert_eq!((&v3["spec"], &v3["spec_version"]), (&json!("chara_card_v3"), &json!("3.0")));
        assert_eq!(v2["data"], v3["data"]);
    }
}
