use super::*;
use crate::chat::{Message, Swipe};
use crate::prompt::{Injection, Role};
use crate::tokens::{Counter, Encoding};

#[test]
fn what_another_tool_wrote_in_a_card_survives_an_edit() {
    let card = json!({
        "name": "Harbour", "theirs": 1,
        "entries": [{ "keys": ["lamp"], "content": "Lit.", "priority": 7 }, { "id": 0, "keys": ["tide"], "vendor": [1] }],
    });
    let mut book = Book::from_card(card.as_object().unwrap());
    // The one with a number keeps it, and the other gets the first that is free.
    let lamp = book.entries()[0].uid();
    assert_eq!((lamp, book.entry(0).unwrap().texts("key")), (1, vec!["tide"]));
    book.entry_mut(lamp).unwrap().set("content", json!("Out."));
    let written = Value::Object(book.to_card("Mira's"));
    assert_eq!(
        (&written["name"], &written["theirs"], &written["extensions"]),
        (&json!("Mira's"), &json!(1), &json!({}))
    );
    assert_eq!((&written["entries"][0]["content"], &written["entries"][0]["priority"]), (&json!("Out."), &json!(7)));
    assert_eq!(written["entries"][1]["vendor"], json!([1]));
}

#[test]
fn a_deleted_entrys_number_is_never_used_again() {
    let card = json!({ "entries": [{ "id": 0, "keys": ["a"] }, { "id": 4, "keys": ["b"], "priority": 9 }] });
    let mut book = Book::from_card(card.as_object().unwrap());
    assert!(book.remove(4).is_some());
    let new = book.add();
    assert_eq!((new, book.entries().last().unwrap().uid()), (5, 5));
    assert_eq!(book.to_card("x")["entries"][1].get("priority"), None, "it would have been the deleted one's");
    assert_eq!(Book::new("New").add(), 0);
}

#[test]
fn a_book_in_any_state_can_be_read() {
    for raw in [json!(null), json!([]), json!({}), json!({ "entries": 5 }), json!({ "entries": { "0": null } })] {
        let book = Book::read(&raw, "Harbour");
        assert!(book.is_empty() && book.name() == "Harbour", "{raw}");
    }
    let raw = json!({ "entries": { "7": { "key": ["a"], "order": "many", "mine": true } } });
    let book = Book::read(&raw, "Harbour");
    let entry = book.entry(7).unwrap();
    assert_eq!((entry.number("order"), entry.label(), entry.flag("mine")), (100.0, "a".to_owned(), true));
    assert!(book.to_json("Harbour").ends_with("}\n"));
}

fn entries(entries: Value) -> Book {
    Book::read(&json!({ "entries": entries }), "Harbour")
}

fn search<'a>(sources: &'a [Source<'a>], messages: &'a [Message], counter: &'a Counter) -> Search<'a> {
    Search { sources, messages, settings: Settings::default(), names: false, seed: "chat:m".into(), counter }
}

/// 3.3 keeps to a quarter of the context whether or not there is room for more.
#[test]
fn nothing_is_left_out_unless_a_limit_is_given() {
    let long = "The keeper lit the lamp. ".repeat(40);
    let book = entries(json!({
        "0": { "constant": true, "content": long, "order": 5 }, "1": { "key": ["lamp"], "content": "It is brass." },
        "2": { "key": ["brass"], "content": "Brass needs polish.", "position": 1 },
        "3": { "key": ["polish"], "content": "On the shelf.", "position": 4, "depth": 1, "role": 1, "ignoreBudget": true },
    }));
    let sources = [Source { owner: Owner::Card, name: "Harbour", book: &book }];
    let messages = [Message::new("m", "Sam", true, Swipe::new("The Lamp!", ""))];
    let counter = Counter::new(Encoding::Cl100k);
    let search = search(&sources, &messages, &counter);

    let all = search.run(None);
    assert_eq!(
        (all.before, all.after, all.full),
        (format!("{long}\nIt is brass."), "Brass needs polish.".to_owned(), false)
    );
    assert_eq!(all.depths, [Injection { depth: 1, order: 100.0, role: Role::User, text: "On the shelf.".into() }]);
    assert_eq!(all.fired.iter().map(|fired| fired.round).collect::<Vec<_>>(), [0, 1, 2, 0]);

    let some = search.run(Some(20));
    assert!(some.full && some.tokens <= 20);
    // Once one had no room, no other is tried, however short: SillyTavern's rule.
    assert_eq!((&*some.before, &*some.after), ("It is brass.", ""));
    assert!(some.skipped.iter().any(|skipped| matches!(skipped.why, Why::NoRoom(tokens) if tokens > 200)));
}

#[test]
fn the_same_chat_always_gets_the_same_lore() {
    let book = entries(
        (0..40)
            .map(|uid| (uid.to_string(), json!({ "constant": true, "content": uid.to_string(), "probability": 50 })))
            .collect(),
    );
    let sources = [Source { owner: Owner::Everywhere, name: "Harbour", book: &book }];
    let counter = Counter::new(Encoding::Cl100k);
    let mut search = search(&sources, &[], &counter);
    let first = search.run(None).before;
    assert_eq!(search.run(None).before, first);
    search.seed = "chat:n".into();
    assert_ne!(search.run(None).before, first, "a new turn throws again");
}

#[test]
fn what_two_did_to_a_book_is_both_in_it() {
    let was = entries(json!({
        "0": { "key": ["lamp"], "content": "Brass." },
        "1": { "key": ["sea"], "content": "Deep." },
        "2": { "content": "Old." },
        "3": { "content": "Older." },
    }));
    let (mut ours, mut theirs) = (was.clone(), was.clone());
    ours.entry_mut(0).unwrap().set("content", json!("Brass, and lit."));
    ours.entry_mut(1).unwrap().set("content", json!("Cold."));
    ours.remove(2);
    ours.remove(3);
    let new = ours.add();
    ours.entry_mut(new).unwrap().set("comment", json!("ours"));
    theirs.entry_mut(0).unwrap().set("key", json!(["lamp", "light"]));
    theirs.entry_mut(3).unwrap().set("content", json!("Oldest."));
    let other = theirs.add();
    theirs.entry_mut(other).unwrap().set("comment", json!("theirs"));
    assert_eq!((new, other), (2, 4), "an entry of ours has the number of one that was deleted");
    theirs.remove(1);

    let both = ours.on_top_of(&was, &theirs);
    let lamp = both.entry(0).unwrap();
    assert_eq!((lamp.texts("key"), lamp.text("content")), (vec!["lamp", "light"], "Brass, and lit."));
    assert_eq!(both.entry(1).unwrap().text("content"), "Cold.", "somebody is still working on it");
    let new = both.entry(2).unwrap();
    assert_eq!((new.text("comment"), new.text("content")), ("ours", ""), "nothing of the old one is left");
    assert_eq!(both.entry(3).unwrap().text("content"), "Oldest.", "somebody else is");
    let names: Vec<_> = both.entries().iter().map(|entry| entry.text("comment").to_owned()).collect();
    assert!(names.contains(&"ours".to_owned()) && names.contains(&"theirs".to_owned()), "{names:?}");
    assert_eq!(was.on_top_of(&was, &theirs), theirs);
}

#[test]
fn a_book_is_listed_in_the_order_it_was_given() {
    let mut book = entries(json!({ "0": {}, "1": {}, "2": {} }));
    let before = book.clone();
    book.arrange(&[2, 0, 1, 7]);
    let listed: Vec<u64> = book.entries().iter().map(|entry| entry.uid()).collect();
    assert_eq!(listed, [2, 0, 1]);
    book.arrange(&[0, 1, 2]);
    assert_eq!(book, before);
}
