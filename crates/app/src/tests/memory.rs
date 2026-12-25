//! The memory beside the chat, the island while one is written, and "Previously on…".

use std::collections::HashSet;

use rune::Key;
use serde_json::{Value, json};
use wackchatter_engine::memory::{Kind, Memory};
use wackchatter_library::sample::LAMP_ROOM;
use wackchatter_library::{Job, Library, sample};
use wackchatter_story::prompt::Place;

use super::replies::Real;
use crate::margin::Tool;
use crate::popup::{Pane, Popup};
use crate::scenes::sum_up;

impl Real {
    fn remembering(settings: &Value) -> Self {
        let mut real = Self::sized(LAMP_ROOM, settings, (1680.0, 1900.0));
        real.open(Tool::Memory);
        real.until_memory(|_| true);
        real.window.click_by_role("radio", "Summary");
        real.until_memory(|memory| memory.kind == Kind::Summary);
        real
    }

    #[track_caller]
    fn until_memory(&mut self, ready: impl Fn(&Memory) -> bool) {
        self.until(|app| app.view.memory.as_ref().is_some_and(|memory| ready(memory)));
        self.draw(60);
    }

    /// Has the next summary say this.
    fn sums_up(&mut self, text: &str) {
        let mut asked = self.home.provider.asked();
        asked.say(text);
        asked.end("stop");
        self.until_memory(|memory| &*memory.versions[0].text == text);
        self.until_chat(|chat| chat.remembering.is_none());
        self.draw(60);
    }
}

#[test]
fn a_memory_is_written_beside_the_chat() {
    let mut real = Real::remembering(&json!({ "summary": { "auto": false } }));
    assert!(real.says("Story memory for “The lamp room”") && real.says("No memory yet.") && !real.says("VERSIONS"));
    real.click("Update");
    real.until_chat(|chat| chat.remembering.is_some());
    real.draw(60);
    // The island says so, and nobody can be asked for a reply meanwhile.
    assert!(real.says("Remembering") && !real.has_button("Update"));
    assert!(real.window.state.island.count().starts_with("0 of "));
    real.send("Are you there?");
    assert!(real.chat().live.is_none());
    assert_eq!(real.written(), "Are you there?");
    real.sums_up("## Facts\n- The lamp is **lit**.\n- It rains.");
    assert!(real.says("The lamp is lit.") && real.says("messages folded in") && !real.has_button("Changes"));

    // A person can write in every part of it, or think better of it.
    real.click("Edit Facts");
    real.draw(30);
    assert_eq!(real.reads("memory text"), "- The lamp is **lit**.\n- It rains.");
    real.retype("memory text", "- The lamp went out.");
    real.key(Key::Escape, false);
    real.draw(30);
    assert!(real.says("It rains.") && real.tool() == Some(Tool::Memory));
    real.click("Edit Facts");
    real.draw(30);
    real.retype("memory text", "- The lamp went out.");
    real.key(Key::Enter, true);
    real.until_memory(|memory| &*memory.versions[0].text == "## Facts\n- The lamp went out.");

    // What the next one adds is lit up, and the one before it is there to go back to.
    real.click("Rewrite");
    real.sums_up("## Facts\n- The lamp went out.\n- They wait.");
    assert!(real.window.state.lights_memory() && real.says("VERSIONS") && real.says("Memory rewritten"));
    real.window.click("version 1");
    real.draw(30);
    assert!(!real.says("They wait.") && real.says("Back to now") && !real.has_button("Changes"));
    assert!(!real.has_button("Edit Facts"), "only what counts now can be written in");
    real.click("Restore");
    real.draw(30);
    real.click("Restore? Click again");
    real.until_memory(|memory| &*memory.versions[0].text == "## Facts\n- The lamp went out.");
    assert!(real.has_button("Edit Facts"));
}

#[test]
fn one_that_is_stopped_says_what_it_has_and_one_that_failed_says_why() {
    let mut real = Real::remembering(&json!({ "summary": { "auto": false } }));
    real.click("Update");
    real.until_chat(|chat| chat.remembering.is_some());
    let asked = real.home.provider.asked();
    real.draw(60);
    real.window.click("stop the memory");
    real.until_chat(|chat| chat.remembering.is_none());
    real.draw(60);
    assert!(asked.hung_up() && !real.says("folded in"), "nothing came of it");

    real.click("Update");
    real.home.provider.asked().refuse("401 Unauthorized", "Who are you?");
    real.until_chat(|chat| chat.remembered.as_ref().is_some_and(|last| last.trouble.is_some()));
    real.draw(60);
    assert!(real.says("Summary stopped") && real.has_button("Update"));
    // It stays until somebody has read it.
    real.draw(600);
    real.click("Dismiss");
    real.draw(60);
    assert!(!real.window.state.island.tells());
}

#[test]
fn how_a_memory_is_kept_is_set_beside_it() {
    let mut real = Real::remembering(&json!({}));
    let habits = |real: &Real| std::sync::Arc::clone(&real.window.state.view.desk.habits);
    assert!(real.says("every 80 · hides nothing") && real.says("700 words · temp 0.3"));
    real.click("Rhythm");
    real.draw(30);
    // On the way to a number are others, and none of those counts.
    real.retype("autoAfter", "120");
    real.draw(10);
    assert_eq!(habits(&real).style.after, 80);
    real.window.click_by_role("switch", "Hide what’s in memory");
    real.until(|app| app.view.desk.habits.style.after == 120 && app.view.desk.habits.style.hides);
    real.draw(30);
    assert!(real.says("every 120 · keeps 200") && real.says("Keep the newest"));
    real.window.click_by_role("switch", "Update by itself");
    real.until(|app| !app.view.desk.habits.style.auto);
    real.draw(30);
    assert!(real.says("by hand · keeps 200"));

    real.click("How it writes");
    real.draw(30);
    real.retype("targetWords", "4010");
    real.key(Key::Enter, false);
    real.until(|app| app.view.desk.habits.style.words == 4000);
    assert_eq!(real.reads("targetWords"), "4000", "as long as somebody likes, in steps of 25");
    real.window.click("summary model");
    real.draw(60);
    assert_eq!(real.window.state.popup, Some(Popup::Island(Pane::Model(Job::Summary))));
    assert!(real.says("Same as chat"));
    real.key(Key::Escape, false);
    real.draw(60);

    real.click("Edit prompt");
    real.draw(60);
    assert!(!real.says("RHYTHM"));
    real.retype("summary prompt", "Sum it up in {{words}} words.");
    real.until(|app| app.view.desk.habits.style.prompt == "Sum it up in {{words}} words.");
    real.draw(30);
    assert!(real.says("6 words"));
    real.click("Default");
    real.until(|app| app.view.desk.habits.style.prompt == wackchatter_story::memory::PROMPT);
    real.key(Key::Escape, false);
    real.draw(60);
    assert!(real.says("RHYTHM") && real.tool() == Some(Tool::Memory));

    real.click("Where it goes");
    real.draw(30);
    real.window.click_by_role("radio", "In chat");
    real.until(|app| app.view.desk.habits.place.place == Place::Depth(2));
    real.draw(30);
    real.retype("depth", "4");
    real.key(Key::Enter, false);
    real.until(|app| app.view.desk.habits.place.place == Place::Depth(4));
    real.retype("memory template", "Before: {{summary}}");
    real.until(|app| app.view.desk.habits.place.template == "Before: {{summary}}");
    real.draw(30);
    assert!(real.says("in chat · depth 4 · system"));
    // A chat keeps its own kind, whatever new ones start with.
    real.click("New chats");
    real.draw(30);
    real.window.click_by_role_in("New chats", "radio", "Off");
    real.until(|app| app.view.desk.habits.starts == Kind::Nothing);
    assert_eq!(real.window.state.view.memory.as_ref().unwrap().kind, Kind::Summary);
}

#[test]
fn the_line_of_messages_says_which_one_is_under_the_pointer() {
    let mut real = Real::prepared(sample::LONG, &json!({}), (1280.0, 1400.0), |root| sum_up(root).unwrap());
    real.open(Tool::Memory);
    real.until_memory(|memory| memory.covers.changed > 0);
    let [x, y, wide, _] = real.place("messages in memory").unwrap();
    real.window.pointer_move(x + wide * 0.25, y + 5.0);
    real.draw(3);
    assert!(real.says("#151 · in memory"));
    real.window.pointer_move(x + wide * 0.5005, y + 5.0);
    real.draw(3);
    assert!(real.says("#301 · changed since"));
    real.window.pointer_move(x, y - 200.0);
    real.draw(30);
    assert!(!real.says("changed since"));
}

#[test]
fn what_happened_is_told_in_the_island() {
    let mut real = Real::with(LAMP_ROOM, &json!({ "revealReplies": "live" }));
    let tell = |real: &mut Real| {
        real.window.click("chats");
        real.draw(60);
        real.click("Previously on…");
        real.until(|app| app.view.recap.as_ref().is_some_and(|recap| recap.ended.is_none()));
        real.draw(60);
    };
    tell(&mut real);
    assert!(real.says("PREVIOUSLY ON") && real.says("Reading back through the chat…"));
    let mut asked = real.home.provider.asked();
    asked.say("You came by boat.");
    real.until(|app| app.view.recap.as_ref().is_some_and(|recap| !recap.text.is_empty()));
    real.draw(30);
    assert!(real.says("You came by boat."));

    // Whoever goes on with the chat is told when it is there.
    real.key(Key::Escape, false);
    real.draw(60);
    assert!(real.says("Writing the recap") && real.window.state.popup.is_none());
    asked.say(" It was late.");
    asked.end("stop");
    real.until(|app| app.view.recap.as_ref().is_some_and(|recap| recap.ended.is_some()));
    real.draw(60);
    assert!(real.says("the recap is written"));
    real.click("Open");
    real.draw(60);
    assert!(real.says("You came by boat. It was late."));
    real.click("Back to the scene");
    real.until(|app| app.view.recap.is_none());
    real.draw(60);
    assert!(real.window.state.popup.is_none());
}

#[test]
fn a_chat_that_had_nexus_says_so_until_somebody_chooses() {
    let had = |root: &std::path::Path| {
        let mut chats = Library::open(root).unwrap().chats().unwrap();
        let mut chat = chats.get(LAMP_ROOM).unwrap().unwrap();
        chat.metadata.insert("memoryMode".into(), "nexus".into());
        chat.metadata.insert("nexus".into(), json!({ "nodes": [{ "id": "mira" }] }));
        chat.metadata.insert("summary".into(), json!({ "text": "It rains." }));
        chats.save(&mut chat, &HashSet::new(), 1).unwrap();
    };
    let mut real = Real::prepared(LAMP_ROOM, &json!({ "summary": { "auto": false } }), (1680.0, 1400.0), had);
    real.open(Tool::Memory);
    real.until_memory(|memory| memory.was_nexus && memory.kind == Kind::Nothing);
    assert!(real.says("This chat’s memory was Nexus"));
    real.window.click_by_role("radio", "Summary");
    real.until_memory(|memory| !memory.was_nexus && memory.kind == Kind::Summary);
    assert!(real.says("It rains.") && !real.says("This chat’s memory was Nexus"));
}
