//! The island: what it says, and what joins it.

use rune::Key;
use serde_json::json;
use wackchatter_engine::{Command, State};
use wackchatter_library::sample::{FERRY_LOG, LAMP_ROOM, LONG};

use super::replies::Real;
use crate::island::Notice;
use crate::margin::Tool;
use crate::popup::{Pane, Popup};

impl Real {
    /// Where something is: its left, its top, its width and its height.
    pub fn place(&self, key: &str) -> Option<[f32; 4]> {
        let elements = self.window.elements();
        elements.iter().find(|one| one.path.rsplit('/').next() == Some(key)).map(|one| one.rect)
    }

    pub fn says(&self, words: &str) -> bool {
        let elements = self.window.elements();
        elements.iter().any(|one| [&one.label, &one.text].into_iter().flatten().any(|said| said.contains(words)))
    }

    pub fn told(&self) -> bool {
        self.window.state.island.tells()
    }
}

#[test]
fn a_reply_is_followed_and_stopped_from_the_island() {
    let mut real = Real::new(LAMP_ROOM);
    let rest = real.place("chats").unwrap();
    real.send("Go on.");
    let mut asked = real.home.provider.asked();
    real.until_chat(|chat| chat.live.is_some());
    assert!(real.window.state.island.count().starts_with("Waiting for the first words · "));
    asked.say("The lamp goes");
    real.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.words == 3));
    real.draw(60);
    assert!(real.window.state.island.count().starts_with("3 words · "), "{}", real.window.state.island.count());
    // It is as wide as what it says, and in the middle.
    let [left, _, wide, _] = real.place("island writing").unwrap();
    assert!((left + wide / 2.0 - 840.0).abs() < 1.0 && wide > rest[2], "{left} {wide}");
    real.window.click("stop");
    real.until_chat(|chat| chat.live.is_none());
    assert_eq!(&*real.chat().rows.last().unwrap().text, "The lamp goes");
}

#[test]
fn another_chat_joins_the_island_while_it_is_written() {
    let mut real = Real::new(LAMP_ROOM);
    real.send("Go on.");
    let mut asked = real.home.provider.asked();
    real.until_chat(|chat| chat.live.is_some());
    // It opens even then, and somebody else is a press away: the chat last used with them.
    real.window.click("chat being written");
    real.draw(2);
    assert_eq!(real.window.state.popup, Some(Popup::Island(Pane::Cast)));
    real.click("Orsolya Reed");
    real.until_chat(|chat| *chat.chat == *LONG);
    real.until(|app| app.view.chats.iter().any(|line| line.state == State::Writing));
    real.draw(2);
    assert_eq!(real.window.state.popup, None);
    assert!(real.has_button("Mira Vale is writing · The lamp room"));

    asked.say("There.");
    asked.end("stop");
    real.until(|app| app.view.chats.iter().any(|line| line.state == State::Unread));
    real.draw(2);
    real.click("Mira Vale has something new · The lamp room");
    real.until_chat(|chat| *chat.chat == *LAMP_ROOM);
    real.until(|app| app.view.chats.iter().all(|line| line.state == State::Quiet));
    // The portrait may take a moment to fade.
    real.draw(30);
    assert_eq!(&*real.chat().rows.last().unwrap().text, "There.");
    assert!(!real.says("Mira Vale has something new"));
}

#[test]
fn what_just_happened_is_told_for_a_moment() {
    let mut real = Real::new(LAMP_ROOM);
    assert!(!real.told());
    real.press("lamp-16", "Copy");
    assert!(real.told());
    real.draw(180);
    assert!(real.told());
    real.draw(20);
    assert!(!real.told());

    real.send("Go on.");
    real.home.provider.asked().refuse("404 Not Found", "No such model.");
    real.until_chat(|chat| chat.trouble.is_some());
    assert!(real.told());
}

#[test]
fn asking_again_is_told_with_why() {
    let mut real = Real::new(LAMP_ROOM);
    real.send("Go on.");
    real.home.provider.asked().busy(1);
    real.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.again.is_some()));
    real.draw(2);
    assert!(real.window.state.island.count().starts_with("Trying again in "));
    assert!(real.told() && real.says("Trying again") && real.says("Overloaded."));
    let mut asked = real.home.provider.asked();
    real.draw(1);
    assert!(real.window.state.island.count().starts_with("Waiting for the first words · "));
    asked.say("There.");
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());
    assert!(real.chat().trouble.is_none());
}

#[test]
fn a_long_notice_stays_inside_its_pill() {
    let mut real = Real::sized(LAMP_ROOM, &json!({}), (1280.0, 860.0));
    // A path has nowhere to break, and beside a tool there is even less room for it.
    let why = format!("/Users/somebody/{}/Rumours.json is damaged: {}", "folder/".repeat(12), "and so on ".repeat(12));
    for tool in [None, Some(Tool::Inspect)] {
        real.window.update(|app, tx| {
            app.open_tool(tool, tx);
            app.tell(Notice::problem(&why.as_str().into()), tx.clock());
        });
        real.draw(90);
        let pill = real.place("notice").expect("a notice");
        let elements = real.window.elements();
        let words = elements.iter().find(|one| one.text.as_ref().is_some_and(|text| text.contains("Rumours")));
        let words = words.expect("what it says").rect;
        assert!(pill[2] <= 560.0 && words[3] > 30.0, "{pill:?} {words:?}");
        assert!(words[0] > pill[0] && words[0] + words[2] < pill[0] + pill[2] - 30.0, "{pill:?} {words:?}");
        assert!(words[1] > pill[1] && words[1] + words[3] < pill[1] + pill[3], "{pill:?} {words:?}");
    }
}

#[test]
fn a_chat_is_started_over_from_the_list() {
    let mut real = Real::new(LAMP_ROOM);
    real.window.click("chats");
    real.draw(2);
    real.click("New chat");
    real.until_chat(|chat| *chat.chat != *LAMP_ROOM);
    assert_eq!((&*real.chat().card, real.window.state.popup.is_none()), ("Mira Vale.png", true));
    assert_eq!(real.chat().rows.len(), 1, "their greeting");
    real.window.state.send(Command::OpenChat("nobody".into()));
    real.until(|app| app.view.problem.is_some());
    real.draw(2);
    assert!(real.told());
    // It stays until somebody has read it.
    real.draw(300);
    assert!(real.told());
    real.click("Dismiss");
    assert!(!real.told());
    // It slides away, and then there is nothing left of it for a screen reader either.
    assert!(real.place("notice").is_some());
    real.draw(60);
    assert_eq!(real.place("notice"), None);
}

#[test]
fn who_you_are_is_picked_from_the_island() {
    let mut real = Real::new(LAMP_ROOM);
    let you = |real: &Real| real.window.state.you().map(str::to_owned);
    assert_eq!(you(&real).as_deref(), Some("wren"));
    real.click("Switch persona");
    real.draw(30);
    // The ones used last come first, and nobody is always there.
    let place = |real: &Real, key: &str| real.place(key).unwrap_or_else(|| panic!("{key} is there"))[1];
    assert!(place(&real, "persona sam") < place(&real, "persona"));
    real.click("Sam");
    real.until_chat(|chat| chat.you.as_deref() == Some("sam"));
    assert_eq!((real.window.state.popup.clone(), you(&real).as_deref()), (None, Some("sam")));
    real.until(|app| app.view.desk.recent == ["sam"]);
    real.click("Switch persona");
    real.click("No persona");
    real.until_chat(|chat| chat.you.is_none());
    assert_eq!(you(&real), None);
    assert!(real.chat().persona.is_none());
}

#[test]
fn everything_is_found_by_its_name() {
    let mut real = Real::new(LAMP_ROOM);
    real.write("Half a sent");
    real.key(Key::Command('k'), true);
    real.draw(30);
    assert_eq!(real.window.state.popup, Some(Popup::Island(Pane::Search)));
    // What is typed goes into the search, and names come before what is only mentioned.
    real.type_in("ferry");
    real.draw(2);
    let place = |real: &Real, words: &str| {
        let elements = real.window.elements();
        elements.iter().find(|one| one.role == "option" && one.label.as_deref() == Some(words)).map(|one| one.rect[1])
    };
    let (chat, her) = (place(&real, "The ferry's log").unwrap(), place(&real, "Orsolya Reed").unwrap());
    assert!(chat < her, "she captains one, and isn't called that");
    assert_eq!(place(&real, "Mira Vale"), None);
    // Escape leaves everything as it was, and the caret where it was.
    real.key(Key::Escape, false);
    real.draw(30);
    real.type_in("ence");
    assert_eq!((real.window.state.popup.clone(), real.written()), (None, "Half a sentence"));

    // The arrows go down the list and stop at its end.
    real.key(Key::Command('k'), true);
    real.draw(2);
    real.type_in("ferry");
    for _ in 0..9 {
        real.key(Key::Down, false);
    }
    for _ in 0..9 {
        real.key(Key::Up, false);
    }
    real.key(Key::Enter, false);
    real.until_chat(|chat| *chat.chat == *FERRY_LOG);
    assert_eq!(real.window.state.popup, None);

    real.key(Key::Command('k'), true);
    real.draw(2);
    real.type_in("nothing at all");
    real.draw(2);
    assert!(real.says("Nothing matches “nothing at all”."));
    real.key(Key::Enter, false);
    real.key(Key::Command('k'), true);
    assert_eq!(real.window.state.popup, None);
}

#[test]
fn a_tool_and_a_persona_are_found_too() {
    let mut real = Real::new(LAMP_ROOM);
    for (words, done) in [
        ("inspect", (|app| app.margin.tool == Some(Tool::Inspect)) as fn(&crate::app::App) -> bool),
        ("sam", |app| app.you() == Some("sam")),
        ("archivist", |app| app.view.chat.as_ref().is_some_and(|chat| *chat.card == *"The Archivist.png")),
    ] {
        real.click("Search everything");
        real.draw(2);
        real.type_in(words);
        real.key(Key::Enter, false);
        real.until(done);
    }
}

#[test]
fn a_chat_is_called_something_else() {
    let mut real = Real::new(LAMP_ROOM);
    real.window.click("chats");
    real.draw(30);
    // Escape leaves the name, and then the pane.
    real.click("Rename The lamp room");
    real.draw(2);
    real.type_in("Nothing");
    real.key(Key::Escape, false);
    assert_eq!(real.window.state.popup, Some(Popup::Island(Pane::Cast)));
    real.draw(2);
    real.click("Rename The lamp room");
    real.draw(2);
    real.type_in("  The fifteenth keeper ");
    real.key(Key::Enter, false);
    real.until_chat(|chat| *chat.title == *"The fifteenth keeper");
    // An empty one is no name.
    real.draw(2);
    real.click("Rename The fifteenth keeper");
    real.draw(2);
    real.key(Key::Backspace, false);
    real.key(Key::Enter, false);
    real.draw(10);
    assert_eq!(&*real.chat().title, "The fifteenth keeper");
}

#[test]
fn a_chat_is_only_deleted_when_somebody_is_sure() {
    let mut real = Real::new(LONG);
    let there = |app: &crate::app::App, id: &str| app.view.chats.iter().any(|line| line.chat.id == id);
    real.window.click("chats");
    real.draw(30);
    real.click("Delete The ferry's log");
    // Whoever does something else first has thought better of it.
    real.click("Rename The long watch");
    real.draw(2);
    real.key(Key::Escape, false);
    real.draw(2);
    real.click("Delete The ferry's log");
    assert!(there(&real.window.state, FERRY_LOG));
    real.draw(2);
    real.click("Delete The ferry's log");
    real.until(|app| !there(app, FERRY_LOG));
    assert_eq!(real.window.state.popup, Some(Popup::Island(Pane::Cast)));
    real.draw(2);
    assert!(real.says("No other chats yet."));

    real.click("Delete chat");
    real.draw(2);
    real.click("Delete this chat?");
    real.until(|app| app.view.chat.is_none());
    assert!(!there(&real.window.state, LONG));
}

#[test]
fn the_island_is_there_without_a_chat() {
    let mut real = Real::new(LAMP_ROOM);
    real.window.click("chats");
    real.draw(2);
    real.click("Close chat");
    real.until(|app| app.view.chat.is_none());
    real.draw(30);
    assert!(real.place("chats").is_none() && real.has_button("Switch persona"));
    // Whoever is picked here is who the next chat begins with.
    real.click("Switch persona");
    real.draw(2);
    real.click("Sam");
    real.until(|app| app.you() == Some("sam"));
    real.key(Key::Command('k'), true);
    real.draw(2);
    real.type_in("lamp room");
    real.key(Key::Enter, false);
    real.until_chat(|chat| *chat.chat == *LAMP_ROOM);
    // This one was Wren's.
    assert_eq!(real.window.state.you(), Some("wren"));
}

#[test]
fn in_a_narrow_window_it_keeps_clear_of_the_others() {
    for wide in [760.0, 840.0, 1000.0, 1280.0] {
        let mut real = Real::sized(LAMP_ROOM, &json!({}), (wide, 560.0));
        real.draw(60);
        let inside = |real: &Real, key: &str| {
            let [left, _, width, _] = real.place(key).unwrap_or_else(|| panic!("{key} is there"));
            assert!(left >= 91.0 && left + width <= wide - 11.0, "{key} at {left}, {width} wide, in {wide}");
        };
        inside(&real, "island at rest");
        // The tools stay in the window, beside it or under it.
        real.window.state.margin.tool = None;
        real.window.pointer_move(wide / 2.0, 30.0);
        real.draw(60);
        inside(&real, "Inspect");
        for (button, pane) in [
            ("chats", "island of chats"),
            ("model", "island of models"),
            ("persona switch", "island of personas"),
            ("search everything", "island of everything"),
        ] {
            real.window.click(button);
            real.draw(60);
            inside(&real, pane);
            real.key(Key::Escape, false);
            real.draw(60);
        }
    }
}

#[test]
fn the_list_closes_on_escape_and_on_a_press_beside_it() {
    let mut real = Real::new(LAMP_ROOM);
    let rest = real.place("island at rest").unwrap();
    for close in [|real: &mut Real| real.key(Key::Escape, false), |real: &mut Real| real.press_at(200.0, 500.0)] {
        real.window.click("chats");
        real.draw(60);
        let [left, _, wide, tall] = real.place("island of chats").unwrap();
        assert!((left + wide / 2.0 - 840.0).abs() < 1.0 && tall > 200.0, "{left} {wide} {tall}");
        close(&mut real);
        real.draw(60);
        assert_eq!(real.window.state.popup, None);
        assert_eq!((real.place("island of chats"), real.place("island at rest")), (None, Some(rest)));
    }
}
