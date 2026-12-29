//! The lorebooks: which of them a chat draws on, and working on one while the chat stays open.

use std::time::{Duration, Instant};

use rune::Key;
use serde_json::{Value, json};
use wackchatter_engine::{Command, OpenBook, Recast};
use wackchatter_library::sample::{CAUSEWAY, LAMP_ROOM};
use wackchatter_story::lore::Entry;

use super::replies::Real;
use crate::margin::Tool;

const NAME: &str = "book name";
const MEMO: &str = "entry memo";
const TEXT: &str = "entry text";

impl Real {
    /// A chat that draws on the made-up book, with the lorebooks beside it.
    fn reading() -> Self {
        let mut real = Self::sized(LAMP_ROOM, &json!({ "revealReplies": "live" }), (1680.0, 1500.0));
        let gives = Command::Persona { id: "wren".into(), what: Recast::Book(Some(CAUSEWAY.into())) };
        real.window.state.send(gives);
        real.until_chat(|chat| !chat.books.is_empty());
        real.open(Tool::Lorebooks);
        real.until(|app| !app.view.books.books.is_empty());
        real.draw(60);
        real
    }

    /// The same with the book open.
    pub fn in_the_book() -> Self {
        let mut real = Self::reading();
        real.click(CAUSEWAY);
        real.until_book(|_| true);
        real
    }

    #[track_caller]
    fn until_book(&mut self, ready: impl Fn(&OpenBook) -> bool) {
        self.until(|app| app.view.books.open.as_ref().is_some_and(|open| ready(open)));
        self.draw(60);
    }

    #[track_caller]
    fn until_entry(&mut self, uid: u64, ready: impl Fn(&Entry) -> bool) {
        self.until_book(|open| open.entry(uid).is_some_and(|entry| ready(entry)));
    }

    fn entries(&self) -> Vec<String> {
        self.window.state.view.books.open.iter().flat_map(|open| open.entries.iter()).map(|one| one.label()).collect()
    }

    /// The file of a book, once it is what a test is after.
    fn book_when(&self, name: &str, ready: impl Fn(&Value) -> bool) -> Value {
        let path = self.home.root().join("lorebooks").join(format!("{name}.json"));
        let start = Instant::now();
        loop {
            let file = std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok());
            if let Some(file) = file.filter(&ready) {
                return file;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "it was never written down");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn an_entry_is_written_and_counts_at_once() {
    let mut real = Real::reading();
    assert!(real.says("1 book · what each reply drew on") && real.says("THIS CHAT"));
    assert!(real.says("Not linked to a card · 4 entries") && real.says("Every book is in use here."));
    real.click(CAUSEWAY);
    real.until_book(|_| true);
    assert!(real.has_button("Fired 0") && real.has_button("Tide tables"));

    real.click("Tide tables");
    real.until_book(|open| open.entry == Some(1));
    assert_eq!((real.reads(MEMO).as_str(), real.window.state.margin.width(1680.0)), ("Tide tables", 880.0));
    assert!(real.says("Nothing was asked for in this chat since the app was started."));
    real.retype(TEXT, "They are painted on every door.");
    real.window.click("add a key");
    real.type_in("ebb");
    real.type_in(",");
    real.until_entry(1, |entry| entry.texts("key") == ["tide", "tides", "ebb"]);
    // A comma in the middle of a pattern belongs to it.
    for typed in ["/flo{1", ",", "3}d/i"] {
        real.type_in(typed);
    }
    real.key(Key::Enter, false);
    real.until_entry(1, |entry| entry.texts("key").len() == 4);
    real.click("Remove the key tides");
    real.until_entry(1, |entry| entry.texts("key") == ["tide", "ebb", "/flo{1,3}d/i"]);
    real.click("Matching");
    real.draw(60);
    real.retype("secondary keys", "high, ");
    real.until_entry(1, |entry| entry.texts("keysecondary") == ["high"]);
    assert_eq!(real.reads("secondary keys"), "high, ", "nothing jumps away under the caret");

    real.send("The ebb is high tonight.");
    let asked = real.home.provider.asked();
    assert!(asked.body.to_string().contains("They are painted on every door."));
    real.until_chat(|chat| chat.live.is_some());
    real.draw(30);
    assert!(real.says("Fired: matched ‘ebb’ in your last message."));
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());

    real.key(Key::Escape, false);
    real.until_book(|open| open.entry.is_none());
    assert!((real.window.state.margin.width(1680.0) - 440.0).abs() < 0.1);
    real.click("Fired 2");
    real.draw(30);
    assert!(real.has_button("Tide tables") && !real.has_button("The causeway") && !real.has_button("Move Tide tables"));
    let file =
        real.book_when(CAUSEWAY, |file| file["entries"]["1"]["key"].as_array().is_some_and(|keys| keys.len() == 3));
    assert_eq!(file["entries"]["1"]["content"], "They are painted on every door.");
    real.key(Key::Escape, false);
    real.until(|app| app.view.books.open.is_none());
    real.draw(60);
    assert!(real.says("2 fired"));

    // Straight to what fired, from wherever.
    real.key(Key::Escape, false);
    real.draw(60);
    assert_eq!(real.window.state.margin.tool, None);
    real.window.update(|app, tx| app.show_lore(tx));
    real.until_book(|_| true);
    assert!(real.has_button("Tide tables") && !real.has_button("The causeway"));
}

#[test]
fn a_book_is_named_filled_and_thrown_away() {
    let mut real = Real::in_the_book();
    real.click("Entry");
    real.until_book(|open| open.entry == Some(4));
    assert!(real.window.elements().iter().any(|one| one.focused && one.key.as_deref() == Some(MEMO)));
    real.type_in("The bell");
    real.until_entry(4, |entry| entry.label() == "The bell");
    real.choose("When it fires", "Always on");
    real.until_entry(4, |entry| entry.flag("constant"));
    real.choose("Where it goes", "into the chat");
    real.until_entry(4, |entry| entry.number("position") == 4.0);
    real.choose("Depth", "after the last message");
    real.until_entry(4, |entry| entry.number("depth") == 0.0);
    real.click("Chance and groups");
    real.draw(60);
    real.retype("entry group", "sounds, night");
    real.until_entry(4, |entry| entry.text("group") == "sounds, night");
    assert!(real.says("Group: sounds"));
    real.click("Close the entry");
    real.until_book(|open| open.entry.is_none());

    real.window.click_by_role("switch", "Use The bell");
    real.until_entry(4, |entry| entry.flag("disable"));
    real.click("The bell");
    real.until_book(|open| open.entry == Some(4));
    real.window.click("delete the entry");
    real.draw(10);
    real.click("Click again to delete");
    real.until_book(|open| open.entries.len() == 4);

    real.retype(NAME, "The other shore");
    real.key(Key::Enter, false);
    real.until_book(|open| &*open.name == "The other shore");
    let gave =
        |app: &crate::app::App| app.view.chat.as_ref().is_some_and(|chat| &*chat.books[0].name == "The other shore");
    real.until(gave);
    assert_eq!(real.book_when("The other shore", |_| true)["name"], "The other shore");
    assert!(real.window.state.view.problem.is_none(), "leaving the field doesn’t ask again");
    real.click("Delete book");
    real.draw(10);
    real.click("Click again to delete the book");
    real.until(|app| app.view.books.open.is_none() && app.view.books.books.is_empty());
    real.draw(60);
    assert!(real.says("No lorebooks yet."));

    real.click("Scan settings");
    real.draw(60);
    real.retype("depth", "4");
    real.until(|app| app.view.books.scan.reach == 4.0);
    real.retype("maxRecursionSteps", "0");
    real.until(|app| app.view.books.scan.rounds == 1.0);
    real.window.click_by_role("switch", "Whole words by default");
    real.until(|app| !app.view.books.scan.words);
    real.draw(60);
    assert!(real.says("Every chat · 4 messages, 25%"));
}

#[test]
fn a_long_book_only_draws_what_is_seen() {
    let mut real = Real::reading();
    let entries = (0..600).map(|uid| {
        let entry = json!({ "uid": uid, "key": [format!("key {uid}")], "comment": format!("Place {uid}"), "content": "x", "displayIndex": uid });
        (uid.to_string(), entry)
    });
    let entries: serde_json::Map<String, Value> = entries.collect();
    let path = real.home.root().join("lorebooks/Atlas.json");
    std::fs::write(&path, json!({ "entries": entries }).to_string()).unwrap();
    real.open(None);
    real.open(Tool::Lorebooks);
    real.until(|app| app.view.books.books.len() == 2);
    real.draw(60);
    real.click("Atlas");
    real.until_book(|open| open.entries.len() == 600);
    assert!(real.has_button("Place 0") && !real.has_button("Place 80"));
    assert!(real.window.elements().len() < 1500, "{} elements", real.window.elements().len());

    // One far down stays in sight, beside it and once it is closed.
    real.window.update(|app, _| app.turn_entry(Some(400)));
    real.until_book(|open| open.entry == Some(400));
    real.draw(10);
    let seen: Vec<usize> = (0..600).filter(|n| real.has_button(&format!("Place {n}"))).collect();
    assert!(seen.contains(&400) && !seen.contains(&0), "{seen:?}");
    real.click("Close the entry");
    real.until_book(|open| open.entry.is_none());
    real.draw(10);
    let seen: Vec<usize> = (0..600).filter(|n| real.has_button(&format!("Place {n}"))).collect();
    assert!(seen.contains(&400) && !seen.contains(&0), "{seen:?}");

    // Carried one down with the keyboard.
    real.window.focus_by_role("button", "Move Place 400");
    real.key(Key::Text(" ".into()), false);
    real.key(Key::Down, false);
    real.key(Key::Text(" ".into()), false);
    real.until_book(|open| open.entries[401].uid() == 400);
    assert_eq!(real.entries()[400], "Place 401");
}
