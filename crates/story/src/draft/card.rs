//! A character card as a draft.
//!
//! Each greeting has a number of its own that stays with it, and `greetings` holds their order. So
//! moving one doesn't change what an edit to another was about. The card's own lorebook is in
//! `lore.rs`.

use serde_json::{Map, Value, json};

use super::Draft;
use crate::card::Card;

/// The texts of a card, by their names in the format.
pub const TEXTS: [&str; 9] = [
    "name",
    "description",
    "personality",
    "scenario",
    "first_mes",
    "mes_example",
    "creator_notes",
    "system_prompt",
    "post_history_instructions",
];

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
        draft.read_book(card);
        draft
    }

    /// `card` as this draft has it. Whatever the draft doesn't hold stays as it is.
    pub fn onto_card(&self, card: &Card) -> Card {
        let mut changes = Map::new();
        for field in TEXTS {
            changes.insert(field.into(), json!(self.text(field)));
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
    }
}
