//! A card while somebody writes it by hand, in the Studio.
//!
//! What they do is laid over the card as it came, so whatever this app doesn't know stays on it.
//! Greetings and updates have no names of their own in the format. Here each gets a number for as
//! long as the card is open, or moving one would look like changing all of them.

mod since;
mod worth;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::Card;
use crate::js;
use crate::lore::Book;

pub use since::{Diff, How, Part, Since};
pub use worth::{Cost, Problem, Weight, macros, own_macros, unknown_macros, when};

/// What a card is made of, as the Studio lays it out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Identity,
    Definition,
    Greetings,
    Examples,
    Prompts,
    Lorebook,
    Metadata,
}

impl Section {
    pub const ALL: [Self; 7] = [
        Self::Identity,
        Self::Definition,
        Self::Greetings,
        Self::Examples,
        Self::Prompts,
        Self::Lorebook,
        Self::Metadata,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Identity => "Identity",
            Self::Definition => "Definition",
            Self::Greetings => "Greetings",
            Self::Examples => "Examples",
            Self::Prompts => "Prompts",
            Self::Lorebook => "Lorebook",
            Self::Metadata => "Metadata",
        }
    }
}

/// The long texts of a card, by their keys: where each is written, and what it is called.
pub const TEXTS: [(&str, Section, &str); 8] = [
    ("description", Section::Definition, "Description"),
    ("personality", Section::Definition, "Personality"),
    ("scenario", Section::Definition, "Scenario"),
    ("first_mes", Section::Greetings, "First message"),
    ("mes_example", Section::Examples, "Example dialogue"),
    ("system_prompt", Section::Prompts, "System prompt"),
    ("post_history_instructions", Section::Prompts, "Post-history instructions"),
    ("creator_notes", Section::Metadata, "Creator notes"),
];
/// The short ones.
pub const LINES: [(&str, &str); 3] =
    [("creator", "Creator"), ("character_version", "Version"), ("nickname", "Nickname")];
/// Its lists of words.
pub const LISTS: [(&str, &str, &str); 2] = [("tags", "Tags", "tags"), ("source", "Source", "sources")];

/// An entry of a card's changelog.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Update {
    pub label: String,
    pub text: String,
}

/// Something somebody does to a card. Greetings and updates go by their numbers.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// One of [`TEXTS`] or [`LINES`].
    Text(&'static str, String),
    /// One of [`LISTS`].
    List(&'static str, Vec<String>),
    /// The lorebook it asks for.
    Link(Option<String>),
    Greet(u32, String),
    /// Put this greeting at the end.
    AddGreeting(String),
    DropGreeting(u32),
    /// Offer the alternate ones in this order.
    OrderGreetings(Vec<u32>),
    /// Have this one be the first message, and that one take its place.
    OpenWith(u32),
    Update(u32, Update),
    /// Put this update on top.
    AddUpdate(Update),
    DropUpdate(u32),
    OrderUpdates(Vec<u32>),
    /// Have it as it was before, in this one thing.
    PutBack(Part),
}

/// It can be put away as it is, for whoever comes back to it before they save it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Work {
    /// All of it but what is below.
    card: Card,
    greetings: Vec<(u32, String)>,
    updates: Vec<(u32, Update)>,
    book: Book,
    /// The next number for a greeting or an update.
    next: u32,
}

/// What SillyTavern calls the lorebook of a card.
fn own_book(card: &Card) -> Option<&Map<String, Value>> {
    card.data().get("character_book").and_then(Value::as_object)
}

fn read_update(raw: &Value) -> Update {
    let text = |key: &str| raw.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    Update { label: text("label"), text: text("text") }
}

impl Work {
    pub fn new(card: Card) -> Self {
        let mut next = 0;
        let mut number = || {
            next += 1;
            next
        };
        let greetings = card.texts("alternate_greetings").map(|text| (number(), text.to_owned())).collect();
        let updates = card.data().get("updates").and_then(Value::as_array).into_iter().flatten();
        let updates = updates.map(|raw| (number(), read_update(raw))).collect();
        let book = own_book(&card).map_or_else(|| Book::new(""), Book::from_card);
        Self { card, greetings, updates, book, next }
    }

    pub fn name(&self) -> &str {
        self.card.name()
    }

    /// One of its texts, by its key.
    pub fn text(&self, key: &str) -> &str {
        self.card.text(key)
    }

    pub fn list(&self, key: &str) -> Vec<&str> {
        self.card.texts(key).collect()
    }

    /// The lorebook it asks for.
    pub fn link(&self) -> Option<&str> {
        let link = self.card.data().get("extensions").and_then(|more| more.get("world")?.as_str());
        link.filter(|link| !link.is_empty())
    }

    /// The alternate greetings.
    pub fn greetings(&self) -> &[(u32, String)] {
        &self.greetings
    }

    /// The newest first.
    pub fn updates(&self) -> &[(u32, Update)] {
        &self.updates
    }

    pub fn book(&self) -> &Book {
        &self.book
    }

    pub fn book_mut(&mut self) -> &mut Book {
        &mut self.book
    }

    /// What its file is called follows from this, so whoever changes it has more to do.
    pub fn rename(&mut self, name: &str) {
        self.put("name", name.into());
    }

    fn put(&mut self, key: &str, value: Value) {
        if self.card.data().get(key) != Some(&value) {
            self.card = self.card.with(Map::from_iter([(key.to_owned(), value)]));
        }
    }

    fn number(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    /// Does something to it. `before` is what somebody may want back of it.
    pub fn edit(&mut self, edit: Edit, before: &Self) {
        fn order<T>(list: &mut [(u32, T)], by: &[u32]) {
            let place = |id: &u32| by.iter().position(|other| other == id).unwrap_or(usize::MAX);
            list.sort_by_key(|(id, _)| place(id));
        }
        match edit {
            Edit::Text(key, text) => self.put(key, text.into()),
            Edit::List(key, words) => self.put(key, words.into()),
            Edit::Link(book) => {
                if self.link() != book.as_deref() {
                    self.card = self.card.linked_to(book.as_deref());
                }
            }
            Edit::Greet(id, text) => {
                if let Some((_, greeting)) = self.greetings.iter_mut().find(|(own, _)| *own == id) {
                    *greeting = text;
                }
            }
            Edit::AddGreeting(text) => {
                let id = self.number();
                self.greetings.push((id, text));
            }
            Edit::DropGreeting(id) => self.greetings.retain(|(own, _)| *own != id),
            Edit::OrderGreetings(by) => order(&mut self.greetings, &by),
            Edit::OpenWith(id) => {
                let first = self.text("first_mes").to_owned();
                if let Some((_, greeting)) = self.greetings.iter_mut().find(|(own, _)| *own == id) {
                    let chosen = std::mem::replace(greeting, first);
                    self.put("first_mes", chosen.into());
                }
            }
            Edit::Update(id, new) => {
                if let Some((_, update)) = self.updates.iter_mut().find(|(own, _)| *own == id) {
                    *update = new;
                }
            }
            Edit::AddUpdate(new) => {
                let id = self.number();
                self.updates.insert(0, (id, new));
            }
            Edit::DropUpdate(id) => self.updates.retain(|(own, _)| *own != id),
            Edit::OrderUpdates(by) => order(&mut self.updates, &by),
            Edit::PutBack(part) => self.put_back(&part, before),
        }
    }

    /// The updates as a card has them. One that says nothing is only somewhere to write.
    fn written_updates(&self) -> Vec<Value> {
        let says = self.updates.iter().filter(|(_, update)| !js::trim(&update.text).is_empty());
        let one = |update: &Update| {
            let label = (!update.label.is_empty()).then(|| ("label".to_owned(), json!(update.label)));
            label.into_iter().chain([("text".to_owned(), json!(update.text))]).collect::<Map<_, _>>()
        };
        says.map(|(_, update)| Value::Object(one(update))).collect()
    }

    /// `theirs` with what is another here than in `was`, which is what both of them came from.
    pub fn onto(&self, was: &Self, theirs: &Card) -> Card {
        let mut changes = Map::new();
        for (key, value) in self.card.data() {
            if key != "extensions" && was.card.data().get(key) != Some(value) {
                changes.insert(key.clone(), value.clone());
            }
        }
        if !self.greetings.iter().map(|(_, text)| text).eq(was.greetings.iter().map(|(_, text)| text)) {
            let texts: Vec<&str> = self.greetings.iter().map(|(_, text)| &**text).collect();
            changes.insert("alternate_greetings".into(), json!(texts));
        }
        let updates = self.written_updates();
        if updates != was.written_updates() {
            changes.insert("updates".into(), updates.into());
        }
        if self.book != was.book {
            // Writing one fills every gap in it, which nobody asked for unless they changed it.
            let there = own_book(theirs).map(Book::from_card);
            let book = there.as_ref().map_or_else(|| self.book.clone(), |there| self.book.on_top_of(&was.book, there));
            let name = match book.name() {
                "" => format!("{}'s Lorebook", self.name()),
                name => name.to_owned(),
            };
            changes.insert("character_book".into(), Value::Object(book.to_card(&name)));
        }
        let card = theirs.with(changes);
        if self.link() == was.link() { card } else { card.linked_to(self.link()) }
    }

    /// The card as it is now.
    pub fn card(&self) -> Card {
        self.onto(&Self::new(self.card.clone()), &self.card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> Card {
        Card::read(json!({
            "spec": "chara_card_v3", "chub": { "id": 1 },
            "data": {
                "name": "Wren", "description": "Tall.", "first_mes": "Hello.", "alternate_greetings": ["One.", "", "Three."],
                "tags": ["sea"], "source": ["here"], "odd": [1], "character_book": { "entries": [{ "id": 3, "keys": ["lamp"], "content": "x" }] },
                "updates": [{ "label": "1.1", "text": "A dog.", "by": "me" }],
                "extensions": { "world": "w", "other": 2 }
            }
        }))
        .unwrap()
    }

    fn greetings(work: &Work) -> Vec<&str> {
        work.greetings().iter().map(|(_, text)| &**text).collect()
    }

    #[test]
    fn a_card_nobody_touched_comes_out_as_it_went_in() {
        let work = Work::new(card());
        assert_eq!(work.onto(&work.clone(), &card()), card());
        assert_eq!(work.card(), card());
    }

    #[test]
    fn greetings_keep_their_numbers_wherever_they_go() {
        let opened = Work::new(card());
        let mut work = opened.clone();
        let ids: Vec<u32> = work.greetings().iter().map(|(id, _)| *id).collect();
        work.edit(Edit::OrderGreetings(vec![ids[2], ids[0], ids[1]]), &opened);
        assert_eq!(greetings(&work), ["Three.", "One.", ""]);
        work.edit(Edit::Greet(ids[1], "Two.".into()), &opened);
        work.edit(Edit::OpenWith(ids[2]), &opened);
        assert_eq!((work.text("first_mes"), greetings(&work)), ("Three.", vec!["Hello.", "One.", "Two."]));
        work.edit(Edit::DropGreeting(ids[0]), &opened);
        work.edit(Edit::AddGreeting(String::new()), &opened);
        assert!(!ids.contains(&work.greetings()[2].0), "a number is never used again");
        let written = work.onto(&opened, &card());
        assert_eq!(written.texts("alternate_greetings").collect::<Vec<_>>(), ["Hello.", "Two.", ""]);
    }

    #[test]
    fn an_update_that_says_nothing_never_gets_onto_the_card() {
        let opened = Work::new(card());
        let mut work = opened.clone();
        work.edit(Edit::AddUpdate(Update { label: "Today".into(), text: String::new() }), &opened);
        assert_eq!(work.onto(&opened, &card()), card(), "not even over what another tool put into the others");
        let id = work.updates()[0].0;
        work.edit(Edit::Update(id, Update { label: String::new(), text: "No label.".into() }), &opened);
        let written = work.onto(&opened, &card());
        assert_eq!(written.data()["updates"], json!([{ "text": "No label." }, { "label": "1.1", "text": "A dog." }]));

        // A card without a changelog doesn't get one for being opened.
        let plain = Card::read(json!({ "spec": "chara_card_v2", "data": { "name": "Wren" } })).unwrap();
        let mut work = Work::new(plain.clone());
        work.edit(Edit::Text("nickname", "W".into()), &Work::new(plain.clone()));
        let written = work.card();
        assert!(!written.data().contains_key("updates") && !written.data().contains_key("character_book"));
        assert_eq!(written.text("nickname"), "W");
    }

    #[test]
    fn what_somebody_else_wrote_meanwhile_stays() {
        let was = Work::new(card());
        let mut work = was.clone();
        work.edit(Edit::Text("description", "Short.".into()), &was);
        work.edit(Edit::Link(None), &was);
        let uid = work.book_mut().add();
        work.book_mut().entry_mut(uid).unwrap().set("content", json!("new"));

        let mut theirs = was.clone();
        theirs.edit(Edit::Text("personality", "Dry.".into()), &was);
        theirs.book_mut().entry_mut(3).unwrap().set("content", json!("theirs"));
        let theirs = theirs.onto(&was, &card());

        let both = Work::new(work.onto(&was, &theirs));
        assert_eq!((both.text("description"), both.text("personality"), both.link()), ("Short.", "Dry.", None));
        let says: Vec<&str> = both.book().entries().into_iter().map(|entry| entry.text("content")).collect();
        assert_eq!(says, ["theirs", "new"]);
        assert_eq!(both.card().data()["extensions"]["other"], json!(2));
        assert_eq!(both.card().data()["odd"], json!([1]));
    }
}
