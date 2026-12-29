//! The card beside a chat, at a glance and all of it, and what its creator says about the greetings.

use rune::Key;
use serde_json::json;
use wackchatter_library::sample::{FORM, LAMP_ROOM};

use super::replies::Real;
use crate::margin::Tool;
use crate::popup::Popup;

fn with(chat: &str) -> Real {
    let mut real = Real::sized(chat, &json!({ "revealReplies": "live" }), (1280.0, 860.0));
    real.draw(30);
    real
}

/// The sections there are to choose from, each with how often the words are in it.
fn sections(real: &Real) -> Vec<String> {
    let elements = real.window.elements();
    elements.iter().filter(|one| one.role == "tab" && !one.exiting).filter_map(|one| one.label.clone()).collect()
}

#[test]
fn a_card_goes_on_where_the_glance_was() {
    let mut real = with(FORM);
    real.click("The Archivist's card");
    real.draw(30);
    let all = sections(&real);
    assert!(all.len() > 3 && all.contains(&"Updates".to_owned()), "{all:?}");
    // What is looked for is where the first of it is, and the count says how much there is.
    let field = "find at a glance";
    real.window.click(field);
    real.type_in("grey");
    real.draw(2);
    assert!(real.says("1 hit") || real.says("2 hits") || real.says("3 hits"), "nothing grey");
    let open = real.window.state.reader_place();
    real.window.click_by_role("button", "Read the whole card");
    real.draw(60);
    assert_eq!((real.tool(), real.window.state.reader_place()), (Some(Tool::Card), open));
    assert!(real.window.state.popup.is_none() && real.says("The card"));
    assert_eq!(real.reads("find in the card"), "grey");

    // Escape goes back to all of it, and only then closes it. The section stays for the next time.
    real.window.click_by_role("tab", "Lorebook");
    real.draw(2);
    let there = real.window.state.reader_place();
    real.window.click("find in the card");
    real.key(Key::Escape, false);
    assert_eq!((real.tool(), real.reads("find in the card").as_str()), (Some(Tool::Card), ""));
    real.key(Key::Escape, false);
    real.draw(60);
    assert_eq!(real.tool(), None);
    real.send("/card");
    real.draw(60);
    assert_eq!((real.tool(), real.window.state.reader_place()), (Some(Tool::Card), there));

    // It is another one with another character.
    real.window.update(|app, _| app.go_to("Mira Vale.png".into()));
    real.until_chat(|chat| *chat.card == *"Mira Vale.png");
    real.draw(60);
    assert_eq!(real.tool(), Some(Tool::Card));
    assert!(real.says("Mira Vale"));
}

#[test]
fn a_card_is_edited_on_its_own_page() {
    let mut real = with(LAMP_ROOM);
    real.window.update(|app, tx| app.read_card(Some("lighthouse"), tx));
    real.draw(60);
    assert_eq!(real.reads("find in the card"), "lighthouse");
    real.click("Edit card");
    real.draw(60);
    assert_eq!(real.tool(), Some(Tool::Characters));
    assert!(real.says("Rating"));
}

#[test]
fn a_greeting_is_picked_by_what_is_said_about_it() {
    let mut real = with(FORM);
    real.click("Creator notes");
    real.draw(30);
    assert!(real.says("Pick a line to show that greeting — 1 of 3 is on show."));
    real.click("Greeting 3");
    real.until_chat(|chat| chat.rows[0].swipe == 2);
    real.draw(30);
    assert!(real.says("Pick a line to show that greeting — 3 of 3 is on show."), "it stays for the next one");
    assert!(matches!(real.window.state.popup, Some(Popup::Notes(_))));
    real.key(Key::Escape, false);

    // Once the chat has begun, nobody chooses one any more.
    real.send("Hello.");
    let _asked = real.home.provider.asked();
    real.until_chat(|chat| chat.rows.len() == 2);
    real.draw(30);
    assert!(!real.has_button("Creator notes"));
}
