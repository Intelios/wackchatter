//! The island: what it says, and what joins it.

use rune::Key;
use serde_json::json;
use wackchatter_engine::{Command, State};
use wackchatter_library::sample::{FERRY_LOG, LAMP_ROOM};

use super::replies::Real;
use crate::island::Notice;
use crate::margin::Tool;
use crate::popup::Popup;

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

    fn told(&self) -> bool {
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
    // The list opens out of the island even then.
    real.window.click("chats");
    real.draw(2);
    assert_eq!(real.window.state.popup, Some(Popup::Chats));
    real.click("The ferry's log · Orsolya Reed");
    real.until_chat(|chat| *chat.chat == *FERRY_LOG);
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
            app.open_tool(tool);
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
