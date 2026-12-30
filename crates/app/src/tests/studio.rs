//! Cards written by hand in the window: what somebody types is on the card once they save it, and can be
//! put back until then, and they find their way there and out again.

use std::sync::Arc;

use rune::{Key, Tx};
use serde_json::json;
use wackchatter_engine::studio::Saving;
use wackchatter_library::{Library, sample};
use wackchatter_story::card::Card;
use wackchatter_story::card::work::Section;

use super::common::Home;
use super::replies::Real;
use crate::app::App;

const MIRA: &str = "Mira Vale.png";
pub const ARCHIVIST: &str = "The Archivist.png";
const SIZE: (f32, f32) = (1440.0, 900.0);

impl Real {
    /// The app as it opens, and then the Studio with this card or all of them.
    pub fn crafting(card: Option<&str>) -> Self {
        let home = Home::new(&json!({}));
        let mut real = Self::begun(home.root(), home, |folders| folders, SIZE);
        real.until(|app| app.is_home() && !app.view.people.is_empty());
        let card = card.map(str::to_owned);
        let opens = card.is_some();
        real.does(|app, tx| app.come_to_studio(card, tx));
        real.until(|app| app.is_crafting() && app.crafted().is_some() == opens);
        real.draw(30);
        real
    }

    pub fn does(&mut self, what: impl FnOnce(&mut App, &mut Tx)) {
        self.window.update_if(|app, tx| {
            what(app, tx);
            true
        });
    }

    fn section(&mut self, section: Section) {
        self.window.click_by_role("tab", section.name());
        self.until(App::follows_card);
        self.draw(30);
    }

    /// Saves, and goes on until everything that was done is in the card's file.
    #[track_caller]
    fn saved_card(&mut self) -> Card {
        self.until(App::follows_card);
        self.key(Key::Command('s'), true);
        self.until(|app| app.follows_card() && app.crafted().is_some_and(|open| open.saving == Saving::Done));
        self.draw(20);
        self.stored(&self.crafts()).expect("a card")
    }

    fn crafts(&self) -> String {
        self.window.state.crafted().expect("a card that is open").card.to_string()
    }

    fn stored(&self, card: &str) -> Option<Card> {
        Some(Library::open(self.home.root()).unwrap().character(card).unwrap()?.card)
    }

    pub fn there(&mut self, role: &str, name: &str) -> bool {
        self.window.find_by_role(role, name).is_ok()
    }

    pub fn button(&mut self, name: &str) {
        self.window.click_by_role("button", name);
        self.draw(3);
    }
}

#[test]
fn a_card_is_written_by_hand_and_put_back() {
    let home = Home::new(&json!({}));
    let mut real = Real::begun(home.root(), home, |folders| folders, SIZE);
    real.until(|app| app.is_home() && !app.view.people.is_empty());
    real.draw(30);
    real.button("Studio");
    real.until(|app| app.is_crafting() && app.view.studio.last.is_some());
    real.draw(30);
    assert!(real.says("Your cards") && real.says("3 cards"));

    real.button("Mira Vale");
    real.until(|app| app.crafted().is_some());
    real.draw(30);
    let before = real.stored(MIRA).unwrap();
    assert!(real.says("Saved"));

    real.section(Section::Definition);
    real.retype("studio Text(\"scenario\")", "The lamp is out, {{user}}.");
    real.until(|app| app.crafted().is_some_and(|open| open.saving == Saving::Waits));
    real.draw(20);
    assert!(real.says("Not saved yet") && real.says("1 change to save"));
    assert_eq!(real.stored(MIRA).unwrap(), before);

    // The island counts it, says what it was, and puts it back after two presses.
    real.button("Changes that aren’t saved yet: 1");
    real.draw(30);
    assert!(real.says("Scenario"));
    real.button("Put back Scenario");
    assert_eq!(real.window.state.crafted().unwrap().since.len(), 1, "the first press only asks");
    real.button("Put back Scenario");
    real.until(|app| app.crafted().is_some_and(|open| open.since.is_empty()));
    real.draw(10);
    assert_eq!(real.reads("studio Text(\"scenario\")"), before.text("scenario"));
    real.key(Key::Escape, false);
    real.draw(30);
    assert!(real.says("Everything is in your library.") && !real.there("button", "Save to Mira Vale"));

    real.retype("studio Text(\"scenario\")", "The lamp is out, {{user}}.");
    real.until(|app| app.crafted().is_some_and(|open| open.saving == Saving::Waits));
    real.draw(10);
    real.button("Save to Mira Vale");
    real.until(|app| app.crafted().is_some_and(|open| open.saving == Saving::Done));
    let card = real.stored(MIRA).unwrap();
    assert_eq!(card.text("scenario"), "The lamp is out, {{user}}.");
    assert_eq!(card.text("description"), before.text("description"));
}

#[test]
fn a_word_that_is_put_right_is_saved_with_the_card() {
    let mut real = Real::crafting(Some(MIRA));
    real.until(|app| app.view.vocabulary.is_some());
    real.section(Section::Definition);
    let field = "studio Text(\"personality\")".to_owned();
    real.retype(&field, "Patient, and a litle lonely.");
    assert_eq!(real.marked(&field), ["litle"]);
    real.goes_left("tle lonely.".len());
    real.secondary_at_caret(&field);
    real.picks("little");
    assert_eq!(real.marked(&field), [""; 0]);
    assert_eq!(real.saved_card().text("personality"), "Patient, and a little lonely.");
}

#[test]
fn a_card_is_renamed_when_it_is_saved() {
    let mut real = Real::crafting(Some(MIRA));
    real.retype("studio Name", "Mira of the Light ");
    real.until(|app| app.crafted().is_some_and(|open| open.work.name() == "Mira of the Light"));
    real.draw(20);
    assert_eq!((real.crafts().as_str(), real.reads("studio Name").as_str()), (MIRA, "Mira of the Light "));
    // Escape gives it the one it had when somebody got there.
    real.key(Key::Escape, false);
    assert_eq!(real.reads("studio Name"), "Mira Vale");
    real.until(|app| app.crafted().is_some_and(|open| open.saving == Saving::Done));

    // Nobody has to leave the field for it to be saved, and it says what it is called once they do.
    real.retype("studio Name", "Mira of the Light ");
    real.saved_card();
    assert_eq!((real.crafts().as_str(), real.stored(MIRA).is_none()), ("Mira of the Light.png", true));
    real.key(Key::Enter, false);
    assert_eq!(real.reads("studio Name"), "Mira of the Light");

    // One without a name keeps the last.
    real.window.click("studio Name");
    real.key(Key::Command('a'), true);
    real.key(Key::Backspace, false);
    real.section(Section::Definition);
    real.saved_card();
    assert_eq!(real.crafts(), "Mira of the Light.png");
}

#[test]
fn somebody_comes_from_a_chat_and_goes_back_to_it() {
    let mut real = Real::new(sample::LAMP_ROOM);
    real.does(|app, tx| app.read_about(&Arc::from(MIRA), tx));
    real.until(|app| app.view.sheet.is_some());
    real.draw(40);
    real.does(|app, tx| app.come_to_studio(Some(MIRA.into()), tx));
    real.until(|app| app.crafted().is_some());
    real.draw(30);
    assert!(real.window.state.margin.tool.is_none() && real.window.state.view.chat.is_none());
    real.section(Section::Definition);
    real.retype("studio Text(\"personality\")", "Dry.");

    // Nobody saved it, which they are told on the way out, and it is there when they come back.
    real.button("Back to chat");
    real.until(|app| app.view.chat.as_ref().is_some_and(|chat| *chat.chat == *sample::LAMP_ROOM));
    real.draw(10);
    assert!(!real.window.state.is_crafting() && real.window.state.view.studio.open.is_none());
    assert!(real.says("Not saved yet"));
    assert_ne!(real.stored(MIRA).unwrap().text("personality"), "Dry.");
    real.does(|app, tx| app.come_to_studio(None, tx));
    real.until(|app| app.is_crafting() && !app.view.studio.waiting.is_empty());
    real.draw(30);
    assert!(real.says("ON YOUR DESK · NOT SAVED YET"));
    real.button("Keep working on Mira Vale");
    real.until(|app| app.crafted().is_some());
    real.draw(30);
    assert_eq!(real.saved_card().text("personality"), "Dry.");
}

#[test]
fn whoever_saves_and_is_gone_in_the_same_moment_has_saved() {
    let mut real = Real::crafting(Some(MIRA));
    real.section(Section::Definition);
    real.retype("studio Text(\"personality\")", "Dry. Tired.");
    real.does(|app, tx| {
        app.save_what_is_open();
        app.go_home(tx);
    });
    real.until(|app| app.is_home() && app.follows_card());
    real.draw(20);
    assert!(!real.says("Not saved yet"));
    assert_eq!(real.stored(MIRA).unwrap().text("personality"), "Dry. Tired.");
}

#[test]
fn greetings_are_added_read_and_brought_to_the_front() {
    let mut real = Real::crafting(Some(MIRA));
    real.section(Section::Greetings);
    let first = real.stored(MIRA).unwrap().text("first_mes").to_owned();

    // Somebody can write in a new one at once.
    real.button("Add a greeting");
    real.draw(10);
    real.type_in("Come in, {{user}}.");
    let card = real.saved_card();
    let others: Vec<_> = card.texts("alternate_greetings").collect();
    assert_eq!((others.len(), others[1]), (2, "Come in, {{user}}."));

    real.window.click_by_role("radio", "Read");
    real.until(|app| app.crafted().is_some_and(|open| open.reads.is_some()));
    real.draw(10);
    assert!(real.says("Come in, Sam."), "as the chat would have it");

    real.button("Make it the first");
    let card = real.saved_card();
    assert_eq!(
        (card.text("first_mes"), card.texts("alternate_greetings").nth(1)),
        ("Come in, {{user}}.", Some(&*first))
    );

    real.window.click_by_role("radio", "Write");
    real.window.click_by_role("tab", "Greeting 3");
    real.draw(5);
    real.button("Remove");
    real.button("Click again to remove");
    let card = real.saved_card();
    assert_eq!(card.texts("alternate_greetings").count(), 1);
}

#[test]
fn examples_are_a_conversation() {
    let mut real = Real::crafting(Some(MIRA));
    real.section(Section::Examples);
    assert_eq!(real.reads("studio Said(0, 0)"), "Is it haunted?");
    real.retype("studio Said(0, 0)", "Is it?");
    real.button("Add a line of theirs");
    real.draw(10);
    real.type_in("Ask the gate.");
    let says = real.saved_card().text("mes_example").to_owned();
    assert!(says.contains("{{user}}: Is it?") && says.ends_with("{{char}}: Ask the gate."), "{says}");

    // As it is written, it can be anything at all. Then it is only that.
    real.window.click_by_role("radio", "Raw");
    real.draw(5);
    real.retype("studio Text(\"mes_example\")", "She never says yes.");
    assert_eq!(real.saved_card().text("mes_example"), "She never says yes.");
    real.window.click_by_role("radio", "Conversation");
    real.draw(5);
    assert_eq!(real.reads("studio Text(\"mes_example\")"), "She never says yes.");
}

#[test]
fn tags_are_typed_one_after_the_other() {
    let mut real = Real::crafting(Some(ARCHIVIST));
    real.section(Section::Metadata);
    real.window.click("studio Adding(\"tags\")");
    // The last of them without anything after it, which counts all the same.
    real.type_in("archive,night");
    let tags = |card: &Card| card.texts("tags").map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(tags(&real.saved_card()), ["made up", "archive", "night"], "and none of them twice");
    real.key(Key::Backspace, false);
    assert_eq!(tags(&real.saved_card()), ["made up", "archive"]);

    real.button("Add update");
    real.draw(10);
    real.type_in("The stove is out.");
    let card = real.saved_card();
    let updates = card.data()["updates"].as_array().unwrap().clone();
    assert_eq!((updates.len(), &updates[0]["text"]), (4, &json!("The stove is out.")));
    assert!(updates[0]["label"].as_str().unwrap().contains(' '), "it says when");
}

#[test]
fn the_book_in_a_card_is_written_in_the_studio_only() {
    let mut real = Real::new(sample::FORM);
    real.does(|app, tx| app.open_tool(Some(crate::margin::Tool::Lorebooks), tx));
    real.until(|app| !app.view.books.books.is_empty());
    real.draw(30);
    real.does(|app, _| app.open_book(Some(wackchatter_engine::Tome::Card)));
    real.until(|app| app.view.books.open.is_some());
    real.draw(30);
    assert!(!real.there("button", "Entry"));
    real.button("Open in Studio");
    real.until(|app| app.is_on_card_book() && app.view.books.open.is_some());
    real.draw(40);
    assert!(real.says("Fires when ‘drawer’ or ‘drawers’ comes up in the last 2 messages."));

    real.button("Entry");
    real.until(|app| app.crafted().is_some_and(|open| open.work.book().len() == 3));
    real.draw(20);
    real.type_in("The lift");
    real.retype("entry text", "It only goes down.");
    let card = real.saved_card();
    let entries = card.data()["character_book"]["entries"].as_array().unwrap().clone();
    let last = entries.iter().find(|entry| entry["comment"] == "The lift").expect("the new one");
    assert_eq!(last["content"], "It only goes down.");

    // The tool is where it was, and can't write in it.
    real.button("Back to chat");
    real.until(|app| app.view.chat.is_some());
    assert!(!real.window.state.is_on_card_book());
}

#[test]
fn a_card_is_copied_and_deleted() {
    let mut real = Real::crafting(Some(MIRA));
    real.button("Duplicate");
    real.until(|app| app.crafted().is_some_and(|open| *open.card != *MIRA));
    let copy = real.crafts();
    real.draw(20);
    real.button("Delete card");
    assert!(real.stored(&copy).is_some());
    real.button("Click again to delete");
    real.until(|app| app.is_crafting() && app.crafted().is_none() && app.view.people.len() == 3);
    real.draw(30);
    assert!(real.stored(&copy).is_none() && real.stored(MIRA).is_some());
    assert!(real.says("Your cards"));

    real.button("New card");
    real.until(|app| app.crafted().is_some());
    real.draw(30);
    let new = real.crafts();
    real.button("Library");
    real.until(|app| app.crafted().is_none());
    real.draw(30);
    assert!(real.stored(&new).is_some());
    real.button("Home");
    real.until(App::is_home);
}

#[test]
fn the_search_goes_to_a_card_or_a_part_of_this_one() {
    let mut real = Real::crafting(Some(MIRA));
    let search = |real: &mut Real, words: &str| {
        real.key(Key::Command('k'), true);
        real.draw(20);
        real.type_in(words);
        real.key(Key::Enter, false);
        real.draw(20);
    };
    search(&mut real, "greet");
    assert!(real.says("First message"));
    search(&mut real, "archiv");
    real.until(|app| app.crafted().is_some_and(|open| *open.card == *ARCHIVIST));
}

#[test]
fn the_co_creator_takes_a_card_over() {
    let mut real = Real::crafting(Some(MIRA));
    real.button("Co-Creator");
    real.until(|app| app.session().is_some());
    real.draw(30);
    let state = &real.window.state;
    assert!(state.is_creating() && !state.is_crafting() && state.view.studio.open.is_none());
    // Straight back to the same card.
    real.button("Open in Studio");
    real.until(|app| app.crafted().is_some_and(|open| *open.card == *MIRA));
    real.draw(30);

    // With something that isn't saved it asks first.
    real.section(Section::Definition);
    real.retype("studio Text(\"personality\")", "Dry.");
    real.until(|app| app.crafted().is_some_and(|open| open.saving == Saving::Waits));
    real.draw(10);
    real.button("Co-Creator");
    real.draw(20);
    assert!(real.window.state.is_crafting() && real.there("button", "Open without them"));
    real.button("Save and open");
    real.until(|app| app.session().is_some_and(|session| session.draft.text("personality") == "Dry."));
    real.draw(30);
    assert_eq!(real.stored(MIRA).unwrap().text("personality"), "Dry.");

    // And back, by another way.
    real.does(|app, tx| app.come_to_studio(None, tx));
    real.until(|app| app.is_crafting() && app.view.session.is_none());
    real.draw(30);
    assert!(real.says("Your cards"));
    real.does(|app, tx| app.list_sessions(None, tx));
    real.until(|app| app.is_creating() && !app.is_crafting());
}
