//! Which model writes, and the connections it is reached through.

use rune::Key;
use serde_json::{Value, json};
use wackchatter_engine::model::{Level, Own};
use wackchatter_engine::models::Source;
use wackchatter_library::sample::LAMP_ROOM;
use wackchatter_library::{Job, Pick};

use super::replies::Real;
use crate::margin::Tool;
use crate::popup::{Pane, Popup};

const OPUS: &str = "claude-opus-5-6";

pub fn list(ids: &[&str]) -> Value {
    json!({ "data": ids.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>() })
}

impl Real {
    fn source(&self, name: &str) -> Option<&Source> {
        let sources = &self.window.state.view.market.connections;
        sources.iter().find(|source| source.connection.name == name).map(|source| &**source)
    }

    fn picked(&self) -> Option<&Pick> {
        self.window.state.view.market.pick(Job::Chat)
    }

    /// Opens the models, with these on offer.
    fn models(&mut self, ids: &[&str]) {
        self.window.click("model");
        self.home.provider.asked().give(&list(ids));
        self.until(|app| app.view.market.connections[0].took.is_some());
        self.draw(40);
    }

    fn click_option(&mut self, name: &str) {
        self.window.click_by_role("option", name);
        self.draw(2);
    }
}

#[test]
fn a_model_is_found_and_picked_with_the_keyboard() {
    let mut real = Real::new(LAMP_ROOM);
    real.models(&["made/up", OPUS, "claude-sonnet-5-6"]);
    assert_eq!(real.window.state.popup, Some(Popup::Island(Pane::Model(Job::Chat))));
    real.type_in("claude");
    real.key(Key::Down, false);
    real.key(Key::Up, false);
    // The first one that was found is the one Return picks.
    real.key(Key::Enter, false);
    real.until(|app| app.view.market.pick(Job::Chat).is_some_and(|pick| *pick.model == *OPUS));
    real.draw(2);
    // It stays open: how hard it thinks may be next.
    assert_eq!(real.window.state.popup, Some(Popup::Island(Pane::Model(Job::Chat))));
    for (level, name) in [(Level::Xhigh, "Extra high"), (Level::Low, "Low")] {
        real.window.click_by_role("radio", name);
        real.until(|app| app.view.desk.model.as_ref().is_some_and(|model| model.own == Some(Own::At(level))));
    }
    real.draw(2);
    real.click("Use preset");
    real.until(|app| app.view.desk.model.as_ref().is_some_and(|model| model.own.is_none()));
    real.key(Key::Escape, false);
    real.draw(40);
    assert!(real.has_button("Model: Claude Opus 5.6. Change it"));

    // With nothing typed and nowhere gone, Return is done with it.
    real.window.click("model");
    real.draw(2);
    real.key(Key::Enter, false);
    assert_eq!(real.window.state.popup, None);
    assert_eq!(&*real.picked().unwrap().model, OPUS);
}

#[test]
fn a_model_nobody_lists_is_picked_by_its_id() {
    let mut real = Real::new(LAMP_ROOM);
    real.models(&["made/up"]);
    real.type_in("my/own");
    assert!(real.says("Use this id · Here"));
    real.click_option("my/own");
    real.until(|app| app.view.market.pick(Job::Chat).is_some_and(|pick| pick.model == "my/own"));
}

#[test]
fn a_star_and_a_fold_are_remembered() {
    let mut real = Real::new(LAMP_ROOM);
    real.models(&["made/up", OPUS]);
    assert!(!real.says("FAVOURITES"));
    real.click("Star Claude Opus 5.6");
    real.until(|app| !app.view.market.favorites.is_empty());
    real.draw(2);
    assert!(real.says("FAVOURITES"));
    real.click("Here, 2 models");
    real.until(|app| app.view.market.folds.get("conn:here") == Some(&false));
    real.draw(2);
    let options = real.window.elements().iter().filter(|one| one.role == "option").count();
    assert_eq!(options, 1, "only the favourite is left");
    real.click("Unstar Claude Opus 5.6");
    real.until(|app| app.view.market.favorites.is_empty());
}

#[test]
fn a_chat_nobody_can_answer_offers_the_way_out() {
    let mut real = Real::with(LAMP_ROOM, &json!({ "models": {} }));
    real.press("page", "Choose a model");
    real.home.provider.asked().give(&list(&[OPUS]));
    real.until(|app| app.view.market.connections[0].took.is_some());
    real.draw(2);
    real.click_option("Claude Opus 5.6");
    real.until_chat(|chat| chat.blocked.is_none());
    real.key(Key::Escape, false);
    real.draw(2);
    real.send("Hello.");
    assert_eq!(real.home.provider.asked().body["model"], OPUS);
}

#[test]
fn a_connection_is_an_address_and_a_key() {
    let mut real = Real::new(LAMP_ROOM);
    real.key(Key::Command('k'), true);
    real.draw(2);
    real.type_in("new conn");
    real.key(Key::Enter, false);
    real.draw(2);
    assert_eq!(real.window.state.margin.tool, Some(Tool::Settings));
    // It looks for servers on this computer, and there is one.
    real.home.provider.asked().give(&list(&["a", "b"]));
    real.until(|app| app.view.market.nearby.first().is_some_and(|one| one.running != Default::default()));
    real.draw(2);
    assert!(real.says("Running, 2 models"));

    let address = real.home.provider.address.clone();
    real.click("Another address");
    real.type_in(address.strip_suffix("/v1").unwrap());
    real.type_in("/v1");
    real.window.click("new key");
    real.draw(2);
    real.type_in("sk-somebody-typed-this");
    assert!(!real.says("sk-somebody"), "a key is never shown");
    real.click("Connect");
    let asked = real.home.provider.asked();
    assert!(asked.head.contains("sk-somebody-typed-this"), "it is tried at once");
    asked.give(&list(&[OPUS]));
    real.until(|app| app.view.market.connections.len() == 2);
    real.until(|app| app.view.market.connections[1].took.is_some());
    real.draw(2);
    let made = real.source("127.0.0.1").expect("called after where it is");
    assert_eq!((&*made.connection.address, made.key.as_deref()), (&*address, Some("this")));
    assert!(real.says("Works. 1 model on offer."));
    // From there to a model on it.
    real.click("Choose a model");
    real.home.provider.asked().give(&list(&["made/up"]));
    real.draw(2);
    real.key(Key::Enter, false);
    real.until(|app| app.view.market.pick(Job::Chat).is_some_and(|pick| pick.model == OPUS));
}

#[test]
fn a_server_on_this_computer_takes_one_press() {
    let mut real = Real::new(LAMP_ROOM);
    real.window.update(|app, tx| app.add_connection(tx));
    real.home.provider.asked().give(&list(&["a"]));
    real.until(|app| app.view.market.nearby.first().is_some_and(|one| one.running != Default::default()));
    real.draw(2);
    real.click("Next door");
    let asked = real.home.provider.asked();
    assert!(!asked.head.to_lowercase().contains("authorization"));
    asked.give(&list(&["a"]));
    real.until(|app| app.view.market.connections.get(1).is_some_and(|source| source.took.is_some()));
    assert!(real.source("Next door").is_some());
    real.draw(60);
    assert!(real.has_button("New connection") && !real.says("Running, "));
}

#[test]
fn a_connection_is_changed_where_it_stands() {
    let mut real = Real::new(LAMP_ROOM);
    real.open(Some(Tool::Settings));
    real.draw(60);
    real.click("Here");
    real.window.click("connection name");
    real.draw(1);
    real.type_in("!");
    // It is written down once somebody leaves the field.
    assert!(real.source("Here").is_some());
    real.key(Key::Tab, false);
    real.until(|app| app.view.market.connections[0].connection.name == "Here!");

    real.window.click("connection key");
    real.draw(1);
    real.type_in("sk-another-one-0123");
    real.key(Key::Enter, false);
    let asked = real.home.provider.asked();
    assert!(asked.head.contains("sk-another-one-0123"));
    asked.refuse("401 Unauthorized", "No.");
    real.until(|app| app.view.market.connections[0].failed.is_some());
    real.draw(2);
    assert_eq!(real.source("Here!").unwrap().key.as_deref(), Some("0123"));
    assert!(real.says("did not accept the API key"));

    real.press("connection here", "Delete");
    assert!(real.source("Here!").is_some());
    real.press("connection here", "Click again to delete");
    real.until(|app| app.view.market.connections.is_empty());
    real.until_chat(|chat| chat.blocked.is_some());
    real.draw(2);
    assert!(real.says("No connections yet."));
}
