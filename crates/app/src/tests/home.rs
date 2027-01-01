//! Home and Welcome, with a real engine behind them.

use rune::Key;
use serde_json::json;
use wackchatter_engine::models::Running;
use wackchatter_engine::{Folders, Library};
use wackchatter_library::sample::{self, LAMP_ROOM, LONG};

use super::common::Home;
use super::models::list;
use super::replies::Real;
use crate::app::App;
use crate::margin::Tool;

const SIZE: (f32, f32) = (1440.0, 900.0);

/// At home with a whole village.
fn at_home() -> Real {
    let home = Home::new(&json!({}));
    sample::village(&home.root()).expect("a village");
    let mut real = Real::begun(home.root(), home, |folders| folders, SIZE);
    real.until(|app| app.view.people.len() == 12 && app.view.chats.len() == 9);
    real.draw(60);
    real
}

impl Real {
    pub fn rect(&self, key: &str) -> [f32; 4] {
        let elements = self.window.elements();
        let found = elements.iter().find(|one| one.path.rsplit('/').next() == Some(key));
        found.unwrap_or_else(|| panic!("no {key}")).rect
    }

    /// Whether there is a button that is called this.
    fn has(&self, name: &str) -> bool {
        self.window.elements().iter().any(|one| one.label.as_deref() == Some(name))
    }

    fn line(&self) -> Vec<String> {
        self.window.state.lined_up()
    }

    fn hover_over(&mut self, key: &str) {
        let [left, top, wide, tall] = self.rect(key);
        self.window.pointer_move(left + wide / 2.0, top + tall / 2.0);
        self.draw(60);
    }
}

fn is_home(app: &App) -> bool {
    app.is_home()
}

#[test]
fn the_app_opens_at_home_and_return_goes_on() {
    let mut real = at_home();
    let first = real.line()[0].clone();
    assert_eq!(real.line().len(), 12, "everybody is in the line, those nobody has met behind the others");
    assert!(real.says("Continue") && real.says("All 9 chats") && real.says("Someone you haven’t met"));
    // The tools are out, and there is no way home from home.
    assert!(real.window.state.spread_wings() && !real.has("Home") && real.has("Characters"));

    real.key(Key::Enter, false);
    real.until(|app| app.view.chat.as_ref().is_some_and(|chat| *chat.card == *first));
    real.draw(40);
    assert!(!real.window.state.spread_wings() && real.has("Home"));

    real.key(Key::Command('H'), true);
    real.until(is_home);
    real.draw(40);
    assert!(real.says("Continue"));

    // The button is in the wing, which has to be out before anybody can press it.
    real.key(Key::Enter, false);
    real.until(|app| app.view.chat.is_some());
    real.window.update(|app, tx| app.open_tool(Some(Tool::Preset), tx));
    real.draw(60);
    real.window.click("Home");
    real.until(is_home);
    assert_eq!(real.window.state.margin.tool, Some(Tool::Preset), "what somebody works on stays open");
}

#[test]
fn a_strip_opens_under_the_pointer_and_for_the_keyboard() {
    let mut real = at_home();
    let keys: Vec<String> = real.line().iter().map(|card| format!("guest {card}")).collect();
    let (one, other) = (keys[2].as_str(), keys[4].as_str());
    let wide = |real: &Real, key: &str| real.rect(key)[2];
    let rest = wide(&real, one);
    assert!((rest - 119.7).abs() < 0.2, "{rest}");
    let ends = |real: &Real| real.rect(&keys[7]).iter().take(3).step_by(2).sum::<f32>();
    assert!((ends(&real) - 1400.0).abs() < 0.2, "seven stand beside whoever is in front");

    real.hover_over(one);
    assert!((wide(&real, one) - 273.0).abs() < 1.0 && wide(&real, other) < rest);
    assert!((ends(&real) - 1400.0).abs() < 0.2, "the line is as long as before");
    // Whoever is beside it is found where they are now, with the room between them.
    let [left, top, ..] = real.rect(other);
    real.window.pointer_move(left - 4.0, top + 100.0);
    real.draw(60);
    assert!(wide(&real, one) < rest && wide(&real, other) > rest * 2.0);
    real.window.pointer_move(700.0, 5.0);
    real.draw(60);
    assert!((wide(&real, one) - rest).abs() < 0.2);

    // With nothing under the keyboard yet, an arrow goes to the first of them.
    real.key(Key::Right, false);
    real.draw(60);
    assert!(wide(&real, &keys[1]) > rest * 2.0);
    real.key(Key::Right, false);
    real.draw(60);
    assert!(wide(&real, one) > rest * 2.0 && wide(&real, &keys[1]) < rest);
    real.key(Key::Enter, false);
    let card = real.line()[2].clone();
    real.until(|app| app.view.chat.as_ref().is_some_and(|chat| *chat.card == *card));

    // And they write next.
    real.draw(60);
    real.type_in("Hello?");
    assert_eq!(real.written(), "Hello?");
    // Whoever goes home by the menu or a key has no button left with the keyboard on it.
    real.key(Key::Command('H'), true);
    real.until(is_home);
    real.draw(60);
    assert!(!real.window.has_focus());
}

#[test]
fn somebody_new_stands_in_front_until_they_are_met() {
    let mut real = at_home();
    let first = real.line()[0].clone();
    real.window.click("somebody");
    real.draw(60);
    let (stranger, second) = (real.line()[0].clone(), real.line()[1].clone());
    assert_eq!(second, first, "everybody else goes along by one");
    let strangers = ["Hester Quill.png", "Aldous Finch.png", "Ivo Marsh.png", "Wilhelmina Tack.png"];
    assert!(strangers.contains(&&*stranger) && real.says("Start a chat") && real.says("Not met yet"));
    real.window.click("other");
    real.draw(10);
    assert!(strangers.contains(&&*real.line()[0]) && real.line()[0] != stranger, "someone else, every time");
    real.key(Key::Escape, false);
    assert_eq!(real.line()[0], first);

    real.window.click("somebody");
    real.draw(10);
    let stranger = real.line()[0].clone();
    real.window.click("go on");
    real.until(|app| app.view.chat.as_ref().is_some_and(|chat| *chat.card == *stranger));
    real.window.update(|app, tx| app.go_home(tx));
    real.until(is_home);
    assert_eq!(real.line()[0], stranger, "and now they were met");
    assert!(real.window.state.view.chats.len() == 10);
}

#[test]
fn every_chat_is_in_one_list() {
    let mut real = at_home();
    real.window.click("all chats");
    real.draw(60);
    for who in ["Bettina Crane", "Emil and the dog", "The Archivist"] {
        assert!(real.says(who));
    }
    real.type_in("long watch");
    real.draw(10);
    real.key(Key::Enter, false);
    real.until(|app| app.view.chat.as_ref().is_some_and(|chat| *chat.chat == *LONG));
}

#[test]
fn a_new_library_says_how_people_get_there() {
    let home = Home::new(&json!({}));
    let (older, new) = (home.root(), home.folder.path().join("new"));
    let with = |folders| Folders { older: Some(older), place: None, ..folders };
    let mut real = Real::begun(new.clone(), home, with, SIZE);
    real.until(|app| {
        app.view.beginning.as_ref().is_some_and(|new| new.from_3x.as_ref().is_some_and(|it| it.holds.is_some()))
    });
    real.draw(30);
    assert!(real.says("Nobody here yet") && real.says("They need a model to speak"));
    assert!(real.says("3 characters and 4 chats found. They’re copied, and version 3 stays as it is."));

    // A model that runs nearby is one press away, and the connection stays when the library comes.
    assert!(real.window.state.view.market.connections.is_empty());
    real.home.provider.asked().give(&list(&["made/up"]));
    real.until(|app| app.view.market.nearby.iter().any(|one| matches!(one.running, Running::Yes(1..))));
    real.draw(30);
    assert!(real.says("Next door is running."));
    real.window.click("use what is near");
    real.until(|app| !app.view.market.connections.is_empty());
    real.draw(30);
    // Which of its models it is comes next, and that can wait.
    assert!(real.window.state.popup.is_some());
    real.key(Key::Escape, false);
    real.draw(30);

    real.window.click("Copy my library");
    real.until(|app| app.view.people.len() == 3 && app.view.chats.len() == 4);
    real.draw(60);
    assert_eq!(real.window.state.view.library, Library::Open(new));
    assert!(!real.says("Nobody here yet") && real.says("Continue"));
    // The people are there a moment before the connections.
    real.until(|app| app.view.market.connections.iter().any(|one| one.connection.name.contains("Next door")));
}

#[test]
fn a_chat_is_left_for_home_when_it_is_closed_or_deleted() {
    let mut real = Real::new(LAMP_ROOM);
    assert!(!real.window.state.is_home());
    real.window.update(|app, _| app.send(wackchatter_engine::Command::DeleteChat(LAMP_ROOM.into())));
    real.until(is_home);
    real.draw(30);
    assert!(real.line().iter().any(|card| card == "Mira Vale.png"), "without a chat, she can be met again");
}

#[test]
fn a_right_click_on_somebody_offers_more() {
    let mut real = at_home();
    let second = real.line()[1].clone();
    let offers = real.secondary("in front");
    assert_eq!(offers[..3], ["Continue", "New chat", "About"]);
    assert!(offers.len() == 4 && offers[3].starts_with("Delete the chat ("), "{offers:?}");
    real.picks("About");
    real.draw(60);
    assert_eq!(real.window.state.margin.tool, Some(Tool::Characters));
    real.window.update(|app, tx| app.open_tool(None, tx));
    real.draw(60);

    // Whoever it is about stands open, though the pointer is in the menu.
    let wide = |real: &Real| real.rect(&format!("guest {second}"))[2];
    real.draw(60);
    let shut = wide(&real);
    let offers = real.secondary(&format!("guest {second}"));
    let [left, top, ..] = real.offer(&offers[3]);
    real.window.pointer_move(left + 20.0, top + 10.0);
    real.draw(60);
    assert!(wide(&real) > shut + 50.0, "{shut} and {}", wide(&real));
    real.picks(&offers[3]);
    real.picks("Click again to delete");
    real.until(|app| app.view.chats.len() == 8);
    real.draw(60);
    // Their chat is in the bin, and they are somebody nobody has met again.
    let line = real.line();
    assert!(real.says("Chat deleted") && line.iter().position(|card| *card == second) > Some(6), "{line:?}");

    real.secondary("in front");
    real.picks("New chat");
    // The chat is on screen first, and in the list a moment later.
    real.until(|app| app.view.chat.is_some() && app.view.chats.len() == 9);
}
