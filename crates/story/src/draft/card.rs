//! A character card as a draft.
//!
//! Each greeting has a number of its own that stays with it, and `greetings` holds their order. So
//! moving one doesn't change what an edit to another was about. So does each update of its changelog. The
//! card's own lorebook is in `lore.rs`.

use serde_json::{Map, Value, json};

use super::Draft;
use crate::card::Card;
use crate::js;

/// The texts of a card, by their names in the format.
pub const TEXTS: [&str; 12] = [
    "name",
    "description",
    "personality",
    "scenario",
    "first_mes",
    "mes_example",
    "creator_notes",
    "system_prompt",
    "post_history_instructions",
    "creator",
    "character_version",
    "nickname",
];

/// An entry of the card's changelog as it is in a draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Update<'a> {
    pub id: &'a str,
    /// A date, a version or a title. Few need one.
    pub label: &'a str,
    pub text: &'a str,
}

fn updates_of(card: &Card) -> impl Iterator<Item = &Map<String, Value>> {
    card.data().get("updates").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object)
}

fn part_of<'a>(update: &'a Map<String, Value>, part: &str) -> &'a str {
    update.get(part).and_then(Value::as_str).unwrap_or_default()
}

impl Draft {
    pub fn of_card(card: &Card) -> Self {
        let mut draft = Self::default();
        for field in TEXTS.into_iter().filter(|field| !card.text(field).is_empty()) {
            draft.put(field, card.text(field));
        }
        draft.put("tags", card.texts("tags").collect::<Vec<_>>());
        let greetings: Vec<&str> = card.texts("alternate_greetings").collect();
        draft.put("greetings", (1..=greetings.len()).map(|number| number.to_string()).collect::<Vec<_>>());
        for (index, greeting) in greetings.into_iter().enumerate() {
            draft.put(format!("greeting/{}", index + 1), greeting);
        }
        draft.put("source", card.texts("source").collect::<Vec<_>>());
        let updates = updates_of(card).count();
        draft.put("updates", (1..=updates).map(|number| number.to_string()).collect::<Vec<_>>());
        for (index, update) in updates_of(card).enumerate() {
            for part in ["label", "text"] {
                let says = part_of(update, part);
                draft.put(
                    format!("update/{}/{part}", index + 1),
                    if says.is_empty() { Value::Null } else { says.into() },
                );
            }
        }
        draft.read_book(card);
        draft
    }

    pub fn update<'a>(&'a self, id: &'a str) -> Update<'a> {
        let part = |part: &str| self.text(&format!("update/{id}/{part}"));
        Update { id, label: part("label"), text: part("text") }
    }

    /// The card's changelog, the newest first.
    pub fn updates(&self) -> impl Iterator<Item = Update<'_>> {
        self.list("updates").into_iter().map(|id| self.update(id))
    }

    /// The changelog as this draft has it, unless that is how it is already.
    fn written_updates(&self, card: &Card) -> Option<Vec<Value>> {
        let was: Vec<_> = updates_of(card).collect();
        let is = || self.updates().filter(|update| !js::trim(update.text).is_empty());
        if is()
            .map(|update| (update.label, update.text))
            .eq(was.iter().map(|it| (part_of(it, "label"), part_of(it, "text"))))
        {
            return None;
        }
        let one = |update: Update<'_>| {
            // Whatever somebody else wrote beside it stays with the one it was about.
            let same = |part: &str, says: &str| was.iter().find(|it| !says.is_empty() && part_of(it, part) == says);
            let mut it = same("text", update.text)
                .or_else(|| same("label", update.label))
                .map_or_else(Map::new, |it| (*it).clone());
            it.shift_remove("label");
            it.shift_remove("text");
            let label = (!update.label.is_empty()).then(|| ("label".to_owned(), json!(update.label)));
            label.into_iter().chain([("text".to_owned(), json!(update.text))]).chain(it).collect::<Map<_, _>>().into()
        };
        Some(is().map(one).collect())
    }

    /// `card` as this draft has it. Whatever the draft doesn't hold stays as it is.
    pub fn onto_card(&self, card: &Card) -> Card {
        let mut changes = Map::new();
        for field in TEXTS.into_iter().filter(|field| self.text(field) != card.text(field)) {
            changes.insert(field.into(), json!(self.text(field)));
        }
        if self.list("source") != card.texts("source").collect::<Vec<_>>() {
            changes.insert("source".into(), json!(self.list("source")));
        }
        if let Some(updates) = self.written_updates(card) {
            changes.insert("updates".into(), updates.into());
        }
        changes.insert("tags".into(), json!(self.list("tags")));
        let greetings: Vec<&str> =
            self.list("greetings").into_iter().map(|number| self.text(&format!("greeting/{number}"))).collect();
        changes.insert("alternate_greetings".into(), Value::from(greetings));
        if let Some(book) = self.written_book(card) {
            changes.insert("character_book".into(), Value::Object(book));
        }
        card.with(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_comes_back_out_as_it_went_in() {
        let card = Card::read(json!({
            "spec": "chara_card_v3", "chub": { "id": 1 },
            "data": {
                "name": "Wren", "description": "Tall.", "first_mes": "Hello.", "alternate_greetings": ["One.", "", "Three."],
                "tags": ["sea"], "nickname": "W", "character_book": { "entries": [{ "keys": ["lamp"], "content": "x" }] },
                "extensions": { "world": "w" }
            }
        }))
        .unwrap();
        let mut draft = Draft::of_card(&card);
        assert_eq!(draft.onto_card(&card), card);

        draft.put("greetings", json!(["3", "1"]));
        draft.put("personality", "Dry.");
        let edited = draft.onto_card(&card);
        assert_eq!(edited.texts("alternate_greetings").collect::<Vec<_>>(), ["Three.", "One."]);
        assert_eq!((edited.text("personality"), edited.text("nickname")), ("Dry.", "W"));
        assert_eq!(edited.data()["character_book"], card.data()["character_book"]);
        assert!(["updates", "source"].iter().all(|key| !edited.data().contains_key(*key)), "nobody asked for them");
    }

    #[test]
    fn a_changelog_keeps_what_the_draft_doesnt_hold() {
        let card = Card::read(json!({ "spec": "chara_card_v3", "data": {
            "name": "Wren", "source": ["here"], "creator": "me", "character_version": "1.1",
            "updates": [{ "label": "1.1", "text": "A dog.", "by": "me" }, { "text": "Made." }],
        } }))
        .unwrap();
        let mut draft = Draft::of_card(&card);
        assert_eq!(draft.onto_card(&card), card);
        let said: Vec<_> = draft.updates().map(|update| (update.label, update.text)).collect();
        assert_eq!(said, [("1.1", "A dog."), ("", "Made.")]);

        draft.put("updates", json!(["new-1", "1", "new-2", "2"]));
        draft.put("update/new-1/text", "A cat, too.");
        draft.put("update/new-2/label", "Only a label");
        draft.put("update/1/text", "A dog, old.");
        draft.put("character_version", "1.2");
        let edited = draft.onto_card(&card);
        let expected = json!([{ "text": "A cat, too." }, { "label": "1.1", "text": "A dog, old.", "by": "me" }, { "text": "Made." }]);
        assert_eq!(edited.data()["updates"], expected);
        assert_eq!((edited.text("character_version"), edited.text("creator")), ("1.2", "me"));
        draft.put("updates", json!([]));
        assert_eq!(draft.onto_card(&card).data()["updates"], json!([]));
    }
}
