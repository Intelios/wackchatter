//! Lorebooks: working on one, who asks for which, and what the last reply took from them.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::Desk;
use serde_json::{Value, json};
use wackchatter_engine::{Act, Bookcase, Command, Leaf, OpenBook, Recast, Shelve, Tome};
use wackchatter_library::Library;
use wackchatter_library::sample::{CAUSEWAY, FORM, LAMP_ROOM};
use wackchatter_story::lore::{Owner, Reason, Why};

const MIRA: &str = "Mira Vale.png";

/// Has something done, and waits until it is.
fn shelve(desk: &mut Desk, what: Shelve) -> Arc<Bookcase> {
    let number = desk.window.engine.send(Command::Lore(what));
    Arc::clone(&desk.window.until(|view| view.heard >= number).books)
}

fn look(desk: &mut Desk, book: Option<Tome>, entry: Option<u64>) -> Arc<Bookcase> {
    shelve(desk, Shelve::Look(Some(Leaf { book, entry })))
}

fn shelf(name: &str) -> Tome {
    Tome::Shelf(name.into())
}

fn put(desk: &mut Desk, entry: u64, field: &'static str, value: impl Into<Value>) -> Arc<OpenBook> {
    let case = shelve(desk, Shelve::Put { book: CAUSEWAY.into(), entry, field, value: value.into() });
    case.open.clone().unwrap()
}

/// A book's file, once it is what a test is after.
fn file_when(desk: &Desk, name: &str, ready: impl Fn(&Value) -> bool) -> Value {
    let path = desk.root().join("lorebooks").join(format!("{name}.json"));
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

fn names(case: &Bookcase) -> Vec<(&str, Option<usize>)> {
    case.books.iter().map(|(name, entries)| (&**name, *entries)).collect()
}

fn labels(book: &OpenBook) -> Vec<String> {
    book.entries.iter().map(|entry| entry.label()).collect()
}

/// Says something, and returns what was sent for it.
fn sent(desk: &mut Desk, text: &str) -> String {
    desk.window.act(Act::Say(text.into()));
    let mut asked = desk.provider.asked();
    desk.window.until_chat(|chat| chat.live.is_some());
    asked.say("Hm.");
    let body = asked.body.to_string();
    asked.end("stop");
    desk.window.until_chat(|chat| chat.live.is_none());
    body
}

#[test]
fn what_is_written_in_a_book_counts_at_once() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    assert_eq!(*desk.window.view.books, Bookcase::default(), "nobody looks yet");
    desk.window.engine.send(Command::Persona { id: "wren".into(), what: Recast::Book(Some(CAUSEWAY.into())) });
    let case = look(&mut desk, None, None);
    assert_eq!((names(&case), &case.open), (vec![(CAUSEWAY, Some(4))], &None));
    let drawn = desk.window.until_chat(|chat| !chat.books.is_empty()).books.clone();
    assert_eq!((drawn.len(), drawn[0].owner, &*drawn[0].name, drawn[0].entries), (1, Owner::Persona, CAUSEWAY, 4));

    let book = look(&mut desk, Some(shelf(CAUSEWAY)), Some(0)).open.clone().unwrap();
    assert_eq!(labels(&book), ["The causeway", "Tide tables", "What everyone knows", "The old ferry"]);
    let before = book.tokens;
    let book =
        put(&mut desk, 0, "content", "It is dry for three hours, twice a day, and it hums while the water is away.");
    assert!(book.tokens > before);
    assert!(sent(&mut desk, "Is the causeway dry?").contains("and it hums while"));
    let file = file_when(&desk, CAUSEWAY, |file| file["entries"]["0"]["content"].as_str().unwrap().contains("hums"));
    assert_eq!((&file["name"], &file["entries"]["0"]["cooldown"]), (&json!(CAUSEWAY), &json!(0)));

    // What the reply took from it, and why the rest stayed behind.
    let lore = desk.window.view.chat.as_ref().unwrap().lore.clone().unwrap();
    let fired: Vec<_> = lore.fired.iter().map(|fired| (&*fired.entry.label, &fired.reason)).collect();
    let said = Reason::Said { key: "causeway".into(), by: Some((0, "Wren".into(), true)) };
    assert!(fired.contains(&("The causeway", &said)) && fired.contains(&("What everyone knows", &Reason::Always)));
    assert!(lore.skipped.iter().any(|one| (&*one.entry.label, one.why) == ("The old ferry", Why::Off)));

    let book = shelve(&mut desk, Shelve::Add(CAUSEWAY.into())).open.clone().unwrap();
    let new = book.entry.expect("a new one is open right away");
    assert_eq!((new, book.entry(new).unwrap().text("content")), (4, "New entry."));
    assert_eq!(desk.window.until_chat(|chat| chat.books[0].entries == 5).books.len(), 1);
    let order = Shelve::Arrange { book: CAUSEWAY.into(), entries: vec![4, 0, 1, 2, 3] };
    assert_eq!(labels(shelve(&mut desk, order).open.as_ref().unwrap())[0], "#4");
    let book = shelve(&mut desk, Shelve::Drop { book: CAUSEWAY.into(), entry: 4 }).open.clone().unwrap();
    assert_eq!((book.entries.len(), book.entry), (4, None));
}

#[test]
fn something_else_can_write_to_the_same_book() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    look(&mut desk, Some(shelf(CAUSEWAY)), None);
    let path = desk.root().join("lorebooks").join(format!("{CAUSEWAY}.json"));
    // Both at once: this is typed here before what was written there could be read.
    let mut theirs: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    theirs["entries"]["1"]["content"] = "They are right by now.".into();
    put(&mut desk, 0, "content", "It hums.");
    std::fs::write(&path, theirs.to_string()).unwrap();
    let file = file_when(&desk, CAUSEWAY, |file| file["entries"]["0"]["content"] == "It hums.");
    assert_eq!(file["entries"]["1"]["content"], "They are right by now.");
    let there = |case: &Bookcase| {
        case.open.as_ref().is_some_and(|book| book.entries[1].text("content") == "They are right by now.")
    };
    desk.window.until(|view| there(&view.books));

    // What isn't being worked on is simply read again.
    theirs["entries"]["1"]["content"] = "Nobody reads them.".into();
    std::fs::write(&path, theirs.to_string()).unwrap();
    let book = look(&mut desk, Some(shelf(CAUSEWAY)), None).open.clone().unwrap();
    assert_eq!(book.entries[1].text("content"), "Nobody reads them.");
}

#[test]
fn whoever_asks_for_a_book_asks_for_it_by_its_new_name() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({ "globalLorebooks": [CAUSEWAY, "Gone"] }));
    Library::open(desk.root()).unwrap().link_character(MIRA, Some(CAUSEWAY)).unwrap();
    desk.restart(LAMP_ROOM);
    desk.window.until(|view| view.people.len() == 3);
    desk.window.engine.send(Command::Persona { id: "sam".into(), what: Recast::Book(Some(CAUSEWAY.into())) });
    look(&mut desk, Some(shelf(CAUSEWAY)), Some(1));
    put(&mut desk, 1, "content", "Wrong by an hour.");

    let case = shelve(&mut desk, Shelve::Rename { book: CAUSEWAY.into(), to: " The other shore ".into() });
    let new = "The other shore";
    assert_eq!((names(&case), &*case.open.as_ref().unwrap().name), (vec![(new, Some(4))], new));
    let file = file_when(&desk, new, |_| true);
    assert_eq!((&file["name"], &file["entries"]["1"]["content"]), (&json!(new), &json!("Wrong by an hour.")));
    let mira = desk.window.view.people.iter().find(|one| *one.card == *MIRA).unwrap();
    assert_eq!(mira.facts.linked.as_deref(), Some(new));
    assert_eq!(&*desk.window.view.chat.as_ref().unwrap().books[0].name, new);
    let sam = |view: &wackchatter_engine::View| {
        view.desk.personas.iter().find(|one| &*one.id == "sam").unwrap().book.as_deref().map(str::to_owned)
    };
    assert_eq!(sam(desk.window.until(|view| sam(view).as_deref() == Some(new))).as_deref(), Some(new));
    let start = Instant::now();
    while desk.settings()["globalLorebooks"] != json!([new, "Gone"]) {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }

    let taken = shelve(&mut desk, Shelve::New);
    assert_eq!(names(&taken), [("New Lorebook", Some(0)), (new, Some(4))]);
    shelve(&mut desk, Shelve::Rename { book: "New Lorebook".into(), to: "the other SHORE".into() });
    assert!(desk.window.view.problem.as_ref().is_some_and(|why| why.contains("lorebook")), "somebody has that name");

    let case = shelve(&mut desk, Shelve::Remove(new.into()));
    assert_eq!((names(&case), &case.open), (vec![("New Lorebook", Some(0))], &None));
    let card = Library::open(desk.root()).unwrap().character(MIRA).unwrap().unwrap().card;
    assert_eq!(card.data()["extensions"].get("world"), None);
    assert!(desk.window.until_chat(|chat| chat.books.is_empty()).books.is_empty());
}

#[test]
fn a_book_in_a_card_is_only_there_with_that_card() {
    let mut desk = Desk::new(FORM, &json!({}));
    let book = look(&mut desk, Some(Tome::Card), None).open.clone().expect("the card has one");
    assert!(!book.entries.is_empty());
    assert_eq!((book.tome.holds(Owner::Card, "x"), book.tome.holds(Owner::Linked, &book.name)), (true, false));
    desk.window.chat(LAMP_ROOM);
    desk.window.until(|view| view.books.open.is_none());
}

#[test]
fn books_come_and_go_as_files() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let files = tempfile::tempdir().unwrap();
    let (from, to) = (files.path().join("The sea.json"), files.path().join("out.json"));
    // The way a card has it.
    let entry = json!({ "id": 7, "keys": ["sea"], "content": "Cold.", "enabled": true, "insertion_order": 5 });
    std::fs::write(&from, json!({ "entries": [entry] }).to_string()).unwrap();
    look(&mut desk, None, None);
    let case = shelve(&mut desk, Shelve::Import(from.clone()));
    let open = case.open.as_ref().unwrap();
    assert_eq!((&*open.name, open.entries[0].uid(), open.entries[0].text("content")), ("The sea", 7, "Cold."));
    shelve(&mut desk, Shelve::Export { book: "The sea".into(), to: to.clone() });
    let out = std::fs::read_to_string(&to).unwrap();
    assert_eq!(out, std::fs::read_to_string(desk.root().join("lorebooks/The sea.json")).unwrap());

    std::fs::write(&from, r#"{"prompts":[]}"#).unwrap();
    let case = shelve(&mut desk, Shelve::Import(from));
    assert_eq!(case.books.len(), 2, "a preset is no lorebook");
    assert_eq!(desk.window.view.problem.as_deref(), Some("There is no lorebook in The sea."));

    shelve(&mut desk, Shelve::Scan { what: "depth", value: 6.into() });
    let case = shelve(&mut desk, Shelve::Scan { what: "recursive", value: false.into() });
    assert_eq!((case.scan.reach, case.scan.chained, case.scan.share), (6.0, false, 25.0));
}

#[test]
fn a_book_nobody_can_read_says_so() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    std::fs::write(desk.root().join("lorebooks/Torn.json"), "{ \"entries\": ").unwrap();
    let case = look(&mut desk, None, None);
    assert_eq!(names(&case), [(CAUSEWAY, Some(4)), ("Torn", None)]);
    let case = look(&mut desk, Some(shelf("Torn")), None);
    assert!(case.open.is_none() && desk.window.view.problem.as_ref().is_some_and(|why| why.contains("Torn")));
}
