//! A card's own lorebook as part of its draft.
//!
//! Only what somebody writes into an entry has a place: what it is called, its keys, its text, and
//! whether it goes in at all or always does. The rest of an entry (its weight, its depth, its chance)
//! stays in the card. `entries` holds the list, by the numbers they have in the card.

use serde_json::{Map, Value, json};

use super::Draft;
use crate::card::Card;
use crate::js;
use crate::lore::Book;

/// The parts of an entry, and what a lorebook's file calls each.
const PARTS: [(&str, &str); 5] =
    [("name", "comment"), ("keys", "key"), ("text", "content"), ("always", "constant"), ("off", "disable")];

/// An entry of the card's lorebook as it is in a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub keys: Vec<&'a str>,
    pub text: &'a str,
    /// It goes in with every request, whatever is said.
    pub always: bool,
    /// It never goes in.
    pub off: bool,
}

impl Entry<'_> {
    /// What it is called: its name, its first key, or its number.
    pub fn label(&self) -> String {
        let first = || self.keys.iter().map(|key| js::trim(key)).find(|key| !key.is_empty());
        match Some(js::trim(self.name)).filter(|name| !name.is_empty()).or_else(first) {
            Some(label) => label.to_owned(),
            None if self.id.parse::<u64>().is_ok() => format!("#{}", self.id),
            None => "New entry".into(),
        }
    }
}

/// Where a part of an entry is.
pub fn place(id: &str, part: &str) -> String {
    format!("entry/{id}/{part}")
}

/// A value, unless it says nothing: a place that is empty isn't there.
fn worth(value: Option<&Value>) -> Value {
    let nothing = |value: &Value| match value {
        Value::String(text) => text.is_empty(),
        Value::Array(list) => list.is_empty(),
        value => value == &Value::Bool(false),
    };
    value.filter(|value| !nothing(value)).cloned().unwrap_or_default()
}

impl Draft {
    pub fn entry<'a>(&'a self, id: &'a str) -> Entry<'a> {
        let text = |part: &str| self.text(&place(id, part));
        let is = |part: &str| self.get(&place(id, part)) == &Value::Bool(true);
        Entry {
            id,
            name: text("name"),
            keys: self.list(&place(id, "keys")),
            text: text("text"),
            always: is("always"),
            off: is("off"),
        }
    }

    /// The entries of the card's lorebook, in the order of its list.
    pub fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        self.list("entries").into_iter().map(|id| self.entry(id))
    }

    pub(super) fn read_book(&mut self, card: &Card) {
        let book = own(card).map(Book::from_card).unwrap_or_default();
        let mut ids = Vec::new();
        for entry in book.entries() {
            let id = entry.uid().to_string();
            for (part, field) in PARTS {
                self.put(place(&id, part), worth(entry.get(field)));
            }
            ids.push(id);
        }
        self.put("entries", ids);
    }

    /// The card's lorebook as this draft has it, unless that is how it is already: writing one fills
    /// every gap in it, and nobody asked for that.
    pub(super) fn written_book(&self, card: &Card) -> Option<Map<String, Value>> {
        let mut was = Self::default();
        was.read_book(card);
        let ids = self.list("entries");
        let same = |id: &str| PARTS.iter().all(|(part, _)| self.get(&place(id, part)) == was.get(&place(id, part)));
        if ids == was.list("entries") && ids.iter().all(|id| same(id)) {
            return None;
        }
        let (mut book, name) = match own(card) {
            Some(own) => {
                let book = Book::from_card(own);
                let name = book.name().to_owned();
                (book, name)
            }
            // What SillyTavern calls one.
            None => (Book::new(""), format!("{}'s Lorebook", self.text("name"))),
        };
        for gone in was.list("entries").into_iter().filter(|id| !ids.contains(id)) {
            gone.parse().ok().and_then(|uid| book.remove(uid));
        }
        let mut order = Vec::new();
        for id in ids {
            let uid = id.parse().ok().filter(|uid| book.entry(*uid).is_some()).unwrap_or_else(|| book.add());
            order.push(uid);
            let Some(entry) = book.entry_mut(uid) else { continue };
            for (part, field) in PARTS {
                let now = self.get(&place(id, part));
                if worth(entry.get(field)) != *now {
                    let nothing = match part {
                        "keys" => json!([]),
                        "always" | "off" => json!(false),
                        _ => json!(""),
                    };
                    entry.set(field, if now.is_null() { nothing } else { now.clone() });
                }
            }
        }
        if !book.entries().iter().map(|entry| entry.uid()).eq(order.iter().copied()) {
            book.arrange(&order);
        }
        Some(book.to_card(&name))
    }
}

fn own(card: &Card) -> Option<&Map<String, Value>> {
    card.data().get("character_book").and_then(Value::as_object)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(book: Value) -> Card {
        Card::read(json!({ "spec": "chara_card_v2", "data": { "name": "Wren", "character_book": book } })).unwrap()
    }

    fn harbour() -> Card {
        card(json!({
            "name": "Farrow Point", "odd": 1,
            "entries": [
                { "id": 4, "keys": ["lamp"], "comment": "The lamp", "content": "It never goes out.", "enabled": true,
                  "insertion_order": 7, "extensions": { "depth": 2, "theirs": 1 }, "own": "kept" },
                { "id": 2, "keys": ["wreck", "Marigold"], "content": "Off the point.", "enabled": false, "constant": true },
            ],
        }))
    }

    #[test]
    fn a_book_nobody_touched_stays_to_the_letter() {
        let card = harbour();
        let mut draft = Draft::of_card(&card);
        assert_eq!(draft.onto_card(&card), card);
        let entries: Vec<Entry> = draft.entries().collect();
        assert_eq!((entries[0].label(), entries[1].label()), ("The lamp".into(), "wreck".into()));
        assert!(entries[1].always && entries[1].off && !entries[0].always);
        draft.put("personality", "Dry.");
        assert_eq!(draft.onto_card(&card).data()["character_book"], card.data()["character_book"]);
        assert!(!Draft::default().onto_card(&Card::blank()).data().contains_key("character_book"));
    }

    #[test]
    fn an_entry_keeps_what_the_draft_doesnt_hold() {
        let card = harbour();
        let mut draft = Draft::of_card(&card);
        draft.put(place("4", "text"), "It went out once.");
        draft.put(place("4", "keys"), json!(["lamp", "light"]));
        draft.put(place("2", "off"), Value::Null);
        draft.put(place("new-3", "text"), "Ninety of them.");
        draft.put(place("new-3", "keys"), json!(["stairs"]));
        draft.put("entries", json!(["new-3", "4", "2"]));
        let written = draft.onto_card(&card);
        let book = &written.data()["character_book"];
        assert_eq!((&book["name"], &book["odd"]), (&json!("Farrow Point"), &json!(1)));
        let entries = book["entries"].as_array().unwrap();
        // One past the highest there was.
        let ids: Vec<_> = entries.iter().map(|entry| entry["id"].as_u64().unwrap()).collect();
        assert_eq!(ids, [5, 4, 2]);
        let lamp = &entries[1];
        assert_eq!((&lamp["content"], &lamp["keys"]), (&json!("It went out once."), &json!(["lamp", "light"])));
        assert_eq!((&lamp["own"], &lamp["insertion_order"]), (&json!("kept"), &json!(7)));
        assert_eq!((&lamp["extensions"]["theirs"], &lamp["extensions"]["depth"]), (&json!(1), &json!(2)));
        assert_eq!(entries[2]["enabled"], json!(true));

        // It is read back the way it was meant, but for the number the new one has now.
        let back = Draft::of_card(&written);
        assert_eq!(back.list("entries"), ["5", "4", "2"]);
        assert_eq!(back.entry("5").keys, ["stairs"]);
        assert_eq!(back.onto_card(&written), written);
    }

    #[test]
    fn a_card_without_a_book_gets_one_with_its_first_entry() {
        let card = Card::blank();
        let mut draft = Draft::of_card(&card);
        draft.put("name", "Wren");
        assert!(!draft.onto_card(&card).data().contains_key("character_book"));
        draft.put(place("new-1", "keys"), json!(["wreck"]));
        draft.put("entries", json!(["new-1"]));
        let written = draft.onto_card(&card);
        let book = &written.data()["character_book"];
        assert_eq!((&book["name"], &book["entries"][0]["id"]), (&json!("Wren's Lorebook"), &json!(0)));
        // And one that is empty again is still there.
        let mut emptied = Draft::of_card(&written);
        emptied.put(place("0", "keys"), Value::Null);
        emptied.put("entries", json!([]));
        assert_eq!(emptied.onto_card(&written).data()["character_book"]["entries"], json!([]));
    }
}
