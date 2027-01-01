//! The menu under a right click, wherever that is.

use rune::{Key, KeyEvent, Mods};
use serde_json::json;
use wackchatter_library::sample::LAMP_ROOM;

use super::replies::Real;
use crate::margin::Tool;

const WINDOW: (f32, f32) = (1280.0, 860.0);
const NEWEST: [&str; 8] = [
    "Copy",
    "Edit",
    "Redo",
    "Continue",
    "Another alternative",
    "Branch from here",
    "Hide from the prompt",
    "Delete all 3 alternatives",
];

impl Real {
    /// Right-clicks in the middle of this, and says what the menu offers.
    #[track_caller]
    pub fn secondary(&mut self, key: &str) -> Vec<String> {
        let (x, y) = self.window.find(key).unwrap_or_else(|| panic!("{key} isn't there"));
        self.secondary_at(x, y)
    }

    #[track_caller]
    pub fn secondary_at(&mut self, x: f32, y: f32) -> Vec<String> {
        self.window.pointer_move(x, y);
        self.draw(1);
        self.window.secondary_down(x, y);
        self.window.secondary_up(x, y);
        self.draw(1);
        assert!(self.window.state.menu.is_open(), "it is there with the next picture");
        self.offered()
    }

    /// What the menu that is open offers, from the top down.
    pub fn offered(&self) -> Vec<String> {
        let elements = self.window.elements();
        let mut offers: Vec<_> = elements.iter().filter(|one| one.role == "menuitem" && !one.exiting).collect();
        offers.sort_by(|a, b| (a.rect[1], a.rect[0]).partial_cmp(&(b.rect[1], b.rect[0])).unwrap());
        offers.iter().filter_map(|one| one.label.clone()).collect()
    }

    /// Where one of them is.
    #[track_caller]
    pub fn offer(&self, name: &str) -> [f32; 4] {
        let elements = self.window.elements();
        let one = elements.iter().find(|one| one.role == "menuitem" && one.label.as_deref() == Some(name));
        one.unwrap_or_else(|| panic!("{name} isn't in {:?}", self.offered())).rect
    }

    #[track_caller]
    pub fn picks(&mut self, name: &str) {
        let [left, top, wide, tall] = self.offer(name);
        self.window.pointer_move(left + wide / 2.0, top + tall / 2.0);
        self.draw(1);
        self.press_at(left + wide / 2.0, top + tall / 2.0);
    }

    fn has_menu(&self) -> bool {
        self.window.state.menu.is_open()
    }

    /// Where the words of a message are, which are only part of its row.
    fn words_of(&self, message: &str) -> [f32; 4] {
        let elements = self.window.elements();
        let inside = elements.iter().filter(|one| one.path.contains(message) && one.text.is_some());
        let longest = inside.max_by_key(|one| one.text.as_ref().map_or(0, String::len));
        longest.unwrap_or_else(|| panic!("{message} says nothing")).rect
    }

    fn holds_clipboard(&mut self) -> rune::clipboard::MemoryClipboard {
        let clipboard = rune::clipboard::memory();
        self.window.use_clipboard(&clipboard);
        clipboard
    }
}

fn chat() -> Real {
    Real::sized(LAMP_ROOM, &json!({ "revealReplies": "live" }), WINDOW)
}

#[test]
fn a_right_click_offers_what_the_buttons_do() {
    let mut real = chat();
    let last = real.chat().rows.last().unwrap().clone();
    let id = last.id.to_string();
    assert!(!last.yours);
    assert_eq!(real.secondary(&id), NEWEST);
    real.picks("Hide from the prompt");
    assert!(!real.has_menu());
    real.until_chat(|chat| chat.rows.last().unwrap().hidden.is_some());
    assert!(real.secondary(&id).contains(&"Show to the model".to_owned()));
    real.picks("Show to the model");
    real.until_chat(|chat| chat.rows.last().unwrap().hidden.is_none());

    // The one before is yours, and nothing can be written there.
    let yours = real.chat().rows[real.chat().rows.len() - 2].clone();
    assert!(yours.yours);
    assert_eq!(real.secondary(&yours.id), ["Copy", "Edit", "Branch", "Hide", "Delete message"]);
}

#[test]
fn deleting_from_the_menu_takes_two_presses() {
    let mut real = chat();
    let id = real.chat().rows.last().unwrap().id.to_string();
    let before = real.chat().rows.len();
    real.secondary(&id);
    real.picks("Delete all 3 alternatives");
    assert!(real.has_menu() && real.offered().contains(&"Click again to delete".to_owned()));
    // Whoever goes elsewhere has thought better of it.
    let [left, top, ..] = real.offer("Branch from here");
    real.window.pointer_move(left + 20.0, top + 10.0);
    real.draw(2);
    assert_eq!(real.offered(), NEWEST);
    assert_eq!(real.chat().rows.len(), before);
    real.picks("Delete all 3 alternatives");
    real.picks("Click again to delete");
    assert!(!real.has_menu());
    real.until_chat(|chat| chat.rows.len() == before - 1);
}

#[test]
fn copy_takes_what_was_selected_or_all_of_the_message() {
    let mut real = chat();
    let clipboard = real.holds_clipboard();
    let copied = || clipboard.text().map(|text| text.to_string()).unwrap_or_default();
    let last = real.chat().rows.last().unwrap().clone();
    let id = last.id.to_string();
    let [left, top, wide, _] = real.words_of(&id);

    // A Mac would select the word here, and copy only that.
    assert_eq!(real.secondary_at(left + 30.0, top + 10.0), NEWEST);
    assert!(real.window.selection().is_none(), "nobody selected anything");
    real.draw(2);
    assert!(real.has_menu() && real.window.selection().is_none());
    real.picks("Copy");
    assert_eq!(copied(), *last.text);
    assert!(real.told());

    real.window.pointer_down(left + 5.0, top + 10.0);
    real.window.pointer_move(left + wide * 0.4, top + 10.0);
    real.draw(1);
    real.window.pointer_up(left + wide * 0.4, top + 10.0);
    real.draw(2);
    let words = real.window.selection().expect("a selection").text().to_owned();
    assert!(!words.is_empty() && words.len() < last.text.len());
    let offers = real.secondary_at(left + 30.0, top + 10.0);
    assert!(offers.contains(&"Copy message".to_owned()), "{offers:?}");
    assert_eq!(real.window.selection().expect("still").text(), words);
    real.picks("Copy");
    assert_eq!(copied(), words);
    assert_eq!(real.window.selection().expect("still").text(), words, "it stays selected");

    real.secondary_at(left + 30.0, top + 10.0);
    real.picks("Copy message");
    assert_eq!(copied(), *last.text);

    // Beside the words of the same message it is still about them, and at another it isn't.
    let above = real.chat().rows[real.chat().rows.len() - 2].id.to_string();
    let [_, y, ..] = real.rect(&id);
    let offers = real.secondary_at(left - 30.0, y + 60.0);
    assert!(offers.contains(&"Copy message".to_owned()), "{offers:?}");
    real.key(Key::Escape, false);
    assert!(!real.secondary(&above).contains(&"Copy message".to_owned()));
}

#[test]
fn a_menu_goes_away_and_takes_nothing_with_it() {
    let mut real = chat();
    let id = real.chat().rows.last().unwrap().id.to_string();
    let chat = real.chat().chat.clone();
    let key = |key: Key| KeyEvent { key, mods: Mods::default() };
    real.window.click(&crate::line::field(&chat));
    real.type_in("Is it lit");
    real.draw(2);
    let says = |real: &Real| real.reads(&crate::line::field(&chat));

    // Escape, and the caret is still where somebody writes.
    real.secondary(&id);
    real.window.key(key(Key::Escape));
    real.draw(2);
    assert!(!real.has_menu() && real.offered().is_empty());
    real.type_in("?");
    real.draw(2);
    assert_eq!(says(&real), "Is it lit?");

    // Whoever goes on typing doesn't lose the first letter.
    real.secondary(&id);
    real.window.key(key(Key::Text(" Mira".into())));
    real.draw(2);
    assert!(!real.has_menu());
    assert_eq!(says(&real), "Is it lit? Mira");

    // A press beside it closes it and does nothing else.
    real.secondary(&id);
    real.press_at(20.0, 400.0);
    assert!(!real.has_menu());
    real.type_in("!");
    real.draw(2);
    assert_eq!(says(&real), "Is it lit? Mira!");

    // Scrolling does as well, and goes on under it.
    let y = real.rect(&id)[1];
    real.secondary(&id);
    real.window.wheel_xy(640.0, 300.0, 0.0, 200.0);
    real.draw(30);
    assert!(!real.has_menu());
    assert!(real.rect(&id)[1] > y + 50.0, "{y} and {}", real.rect(&id)[1]);

    // Another window comes to the front.
    real.window.window_focus(true);
    real.draw(1);
    real.secondary(&id);
    real.window.window_focus(false);
    real.draw(2);
    assert!(!real.has_menu() && real.offered().is_empty());
}

#[test]
fn a_right_click_elsewhere_moves_it() {
    let mut real = chat();
    let rows = real.chat().rows.clone();
    let [above, last] = [&rows[rows.len() - 2], &rows[rows.len() - 1]].map(|row| row.id.to_string());
    assert_eq!(real.secondary(&last).len(), 8);
    assert_eq!(real.secondary(&above).len(), 5);
    real.picks("Hide");
    real.until_chat(|chat| chat.rows[chat.rows.len() - 2].hidden.is_some());
}

#[test]
fn at_the_bottom_it_opens_upwards_and_is_turned_round() {
    let mut real = chat();
    let field = crate::line::field(&real.chat().chat);
    real.window.click(&field);
    real.type_in("a rare word");
    real.draw(2);
    let (x, y) = real.window.find(&field).unwrap();
    assert_eq!(real.secondary(&field), ["Cut", "Copy", "Paste"]);
    let [_, top, _, tall] = real.offer("Paste");
    assert!(top + tall < y && y - (top + tall) < 8.0, "it ends at the pointer: {top} + {tall}, and {y}");
    real.key(Key::Escape, false);

    // A message has its strip at the pointer as well, and what can't be taken back furthest from it.
    let id = real.chat().rows.last().unwrap().id.to_string();
    let [_, top, _, tall] = real.rect(&id);
    let offers = real.secondary_at(x, (top + tall - 20.0).min(WINDOW.1 - 150.0));
    assert_eq!(offers[0], "Delete all 3 alternatives");
    assert_eq!(offers[offers.len() - 4..], NEWEST[..4]);
}

#[test]
fn a_field_cuts_copies_and_pastes() {
    let mut real = chat();
    let clipboard = real.holds_clipboard();
    let field = crate::line::field(&real.chat().chat);
    real.window.click(&field);
    real.type_in("The lamp is lit");
    real.key(Key::Command('a'), true);
    real.draw(1);
    real.secondary(&field);
    real.picks("Cut");
    real.draw(2);
    assert_eq!(real.reads(&field), "");
    assert_eq!(clipboard.text().unwrap().to_string(), "The lamp is lit");
    real.secondary(&field);
    // There is nothing to copy now.
    let lit = |real: &Real| real.window.state.menu.is_open();
    real.press_at(real.offer("Copy")[0] + 10.0, real.offer("Copy")[1] + 10.0);
    assert!(lit(&real), "it can't be pressed");
    real.picks("Paste");
    real.draw(2);
    assert_eq!(real.reads(&field), "The lamp is lit");
    real.type_in(".");
    real.draw(2);
    assert_eq!(real.reads(&field), "The lamp is lit.", "the caret is after it");
}

#[test]
fn the_keyboard_gets_to_everything_in_it() {
    let mut real = chat();
    let id = real.chat().rows.last().unwrap().id.to_string();
    real.secondary(&id);
    for key in [Key::Down, Key::Right, Key::Enter] {
        real.key(key, false);
    }
    assert!(!real.has_menu());
    assert_eq!(real.window.state.edits.len(), 1, "the second in the strip is Edit");
}

#[test]
fn a_character_in_the_list_offers_what_can_be_done_with_their_card() {
    let mut real = chat();
    real.open(Tool::Characters);
    real.draw(60);
    let card = "character Orsolya Reed.png";
    assert_eq!(real.secondary(card), ["New chat", "Studio", "Duplicate", "Export", "Delete character"]);
    let people = real.window.state.view.people.len();
    real.picks("Duplicate");
    real.until(|app| app.view.people.len() == people + 1);
    real.draw(30);
    assert!(real.says("Duplicated") && real.window.state.view.chat.is_some(), "and they stay where they are");

    real.secondary("character Orsolya Reed1.png");
    real.picks("Delete character");
    real.picks("Click again to delete");
    real.until(|app| app.view.people.len() == people);
    real.draw(30);
    assert!(real.says("Deleted"));

    real.secondary(card);
    real.picks("New chat");
    real.until(|app| app.view.chat.as_ref().is_some_and(|chat| *chat.card == *"Orsolya Reed.png"));
    real.draw(30);
    real.secondary(card);
    real.picks("Studio");
    real.until(|app| app.is_crafting() && app.crafted().is_some_and(|open| *open.card == *"Orsolya Reed.png"));
}
