//! Personas: working on who you are, and having a model make one of a character.

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::Desk;
use serde_json::{Value, json};
use wackchatter_engine::{Act, Command, Recast, Sketching, Somebody};
use wackchatter_library::sample::LAMP_ROOM;
use wackchatter_story::palette::{Choice, Speech, Treatment};
use wackchatter_story::prompt::{PersonaPlace, Role};

const MIRA: &str = "Mira Vale.png";

fn recast(desk: &Desk, id: &str, what: Recast) {
    desk.window.engine.send(Command::Persona { id: id.into(), what });
}

fn folder(desk: &Desk) -> PathBuf {
    desk.root().join("personas")
}

fn file(desk: &Desk, id: &str) -> Value {
    let text = std::fs::read_to_string(folder(desk).join(format!("{id}.json"))).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// A persona's file, once it is what a test is after.
fn file_when(desk: &Desk, id: &str, ready: impl Fn(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        let file = file(desk, id);
        if ready(&file) {
            return file;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "it was never written down: {file}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Waits until a persona is what a test is after.
fn until(desk: &mut Desk, id: &str, ready: impl Fn(&Somebody) -> bool) -> Somebody {
    let found = |view: &wackchatter_engine::View| view.desk.personas.iter().find(|one| *one.id == *id).cloned();
    found(desk.window.until(|view| found(view).is_some_and(|one| ready(&one)))).unwrap()
}

/// Says something, and returns what was sent for it.
fn sent(desk: &mut Desk) -> String {
    desk.window.act(Act::Say("Hello".into()));
    let mut asked = desk.provider.asked();
    let body = asked.body.to_string();
    desk.window.until_chat(|chat| chat.live.is_some());
    asked.say("Hm.");
    asked.end("stop");
    desk.window.until_chat(|chat| chat.live.is_none());
    body
}

#[test]
fn what_is_typed_counts_at_once() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let path = folder(&desk).join("wren.json");
    let mut before = file(&desk, "wren");
    before["shoes"] = json!({ "size": 38 });
    std::fs::write(&path, before.to_string()).unwrap();

    recast(&desk, "wren", Recast::Name("Wren B.".into()));
    let number = desk.window.engine.send(Command::Persona {
        id: "wren".into(),
        what: Recast::Describe("Keeps {{char}}'s light. Nobody asks why.".into()),
    });
    desk.window.until(|view| view.heard >= number);
    let wren = until(&mut desk, "wren", |_| true);
    assert_eq!((&*wren.who.name, &*wren.description), ("Wren B.", "Keeps {{char}}'s light. Nobody asks why."));
    assert!(wren.tokens > 5);
    let chat = desk.window.view.chat.clone().unwrap();
    assert_eq!(chat.persona.as_ref().unwrap().name, "Wren B.", "the chat on screen knows too");
    assert!(sent(&mut desk).contains("Keeps Mira Vale's light."));

    let after = file_when(&desk, "wren", |file| file["name"] == "Wren B.");
    assert_eq!((&after["shoes"]["size"], &after["avatar"]), (&json!(38), &before["avatar"]));

    recast(&desk, "wren", Recast::Place(PersonaPlace::Depth(1, Role::User)));
    recast(&desk, "wren", Recast::Place(PersonaPlace::Nowhere));
    let wren = until(&mut desk, "wren", |one| one.place == PersonaPlace::Nowhere);
    assert_eq!(wren.deep, (1, Role::User), "where it would go is remembered");
    assert!(!sent(&mut desk).contains("Keeps Mira Vale's light."));
    assert_eq!(file_when(&desk, "wren", |file| file["position"] == "none")["depth"], 1);
}

#[test]
fn a_version_is_the_same_person_until_it_is_its_own() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let red = Choice { colors: Some(vec![[255.0, 0.0, 0.0]]), aura: Treatment::Solid, speech: Treatment::Solid };
    recast(&desk, "wren", Recast::Color(red.clone()));
    until(&mut desk, "wren", |one| one.colors == red);
    // The chat follows a moment later.
    let speech = Speech::Colors(vec![[255.0, 0.0, 0.0]]);
    desk.window.until_chat(|chat| chat.persona.as_ref().is_some_and(|you| you.colors.speech == speech));

    recast(&desk, "sea", Recast::Vary("wren".into()));
    let sea = until(&mut desk, "sea", |one| one.who.portrait.is_some());
    assert_eq!((sea.label.as_deref(), sea.base.as_deref(), &sea.colors), (Some("Variant"), Some("wren"), &red));
    recast(&desk, "sea", Recast::Label("At sea".into()));
    let sea = until(&mut desk, "sea", |one| one.label.as_deref() == Some("At sea"));
    assert_eq!(sea.title(), format!("{} (At sea)", sea.who.name));
    recast(&desk, "sea", Recast::Unlink);
    until(&mut desk, "sea", |one| one.base.is_none());

    // Whoever is deleted was somebody all the same: the chat keeps saying who.
    let picture = folder(&desk).join("avatars").join(file(&desk, "sea")["avatar"].as_str().unwrap());
    assert!(picture.is_file());
    desk.window.act(Act::PlayAs(Some("sea".into())));
    desk.window.until(|view| view.desk.persona.as_deref() == Some("sea"));
    recast(&desk, "sea", Recast::Remove);
    desk.window.until(|view| view.desk.personas.iter().all(|one| *one.id != *"sea") && view.desk.persona.is_none());
    desk.window.until_chat(|chat| chat.you.is_none() && chat.persona.is_none());
    assert!(!picture.exists());
    assert_eq!(desk.stored_when(LAMP_ROOM, |chat| chat.metadata["persona"] == "sea").metadata["persona"], "sea");
    let settled = || {
        let settings = desk.settings();
        settings["recentPersonaIds"].as_array().is_some_and(|recent| !recent.contains(&json!("sea")))
            && settings["dialogueColors"]["personas"].get("sea").is_none()
            && settings["dialogueColors"]["personas"]["wren"]["colors"] == json!(["#ff0000"])
    };
    let start = Instant::now();
    while !settled() {
        assert!(start.elapsed() < Duration::from_secs(20), "{}", desk.settings());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn somebody_new_is_there_right_away() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let new = |name: &str, like: Option<&str>| Recast::New {
        name: name.into(),
        description: "Name: Ada".into(),
        like: like.map(Into::into),
    };
    recast(&desk, "ada", new(" Ada ", Some(MIRA)));
    let ada = until(&mut desk, "ada", |one| one.who.portrait.is_some());
    assert_eq!((&*ada.who.name, &*ada.description, ada.base), ("Ada", "Name: Ada", None));
    assert!(ada.who.portrait.as_ref().unwrap().palette.is_some());

    // Another kind of picture takes the place of the first.
    let picture = desk.folder.path().join("other.webp");
    std::fs::copy(folder(&desk).join("avatars").join("ada.png"), &picture).unwrap();
    recast(&desk, "ada", Recast::Face(picture));
    file_when(&desk, "ada", |file| file["avatar"] == "ada.webp");
    until(&mut desk, "ada", |one| one.who.portrait.is_some());
    // It goes once the persona has the new one, so that there is always one of them.
    let (old, start) = (folder(&desk).join("avatars/ada.png"), Instant::now());
    while old.exists() {
        assert!(start.elapsed() < Duration::from_secs(20), "the old picture is still there");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn what_cant_be_written_is_told_and_kept() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let path = folder(&desk).join("wren.json");
    let good = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, "{ not json").unwrap();
    recast(&desk, "wren", Recast::Describe("Still here.".into()));
    let view = desk.window.until(|view| view.desk.refused.is_some());
    assert!(view.desk.refused.as_ref().unwrap().contains("wren.json"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json", "and nothing is written over it");

    std::fs::write(&path, good).unwrap();
    desk.window.engine.send(Command::Save);
    desk.window.until(|view| view.desk.refused.is_none());
    assert_eq!(file(&desk, "wren")["description"], "Still here.");
}

fn sketched(desk: &mut Desk, ready: impl Fn(&Sketching) -> bool) -> Arc<Sketching> {
    desk.window.until(|view| view.sketch.as_ref().is_some_and(|sketch| ready(sketch))).sketch.clone().unwrap()
}

#[test]
fn a_model_makes_a_persona_of_a_card() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let ask = |desk: &Desk| desk.window.engine.send(Command::Sketch(Some(MIRA.into())));
    ask(&desk);
    let mut asked = desk.provider.asked();
    let first = sketched(&mut desk, |sketch| sketch.came.is_none());
    let messages = asked.body["messages"].as_array().unwrap().clone();
    assert_eq!(messages.len(), 2, "nothing of the preset's");
    let about = messages[1]["content"].as_str().unwrap();
    assert!(about.starts_with("Name: Mira Vale\n\nDescription:\n") && !about.contains("{{char}}"), "{about}");
    assert!(asked.body.get("max_tokens").is_none() && asked.body.get("max_completion_tokens").is_none());
    asked.say("```json\n{\"name\": \"Mira\", \"fields\": [{\"label\": \"Eyes\", \"value\": \"Grey\"}]}\n```");
    asked.end("stop");
    let sketch = sketched(&mut desk, |sketch| sketch.came.is_some()).came.clone().unwrap().unwrap();
    assert_eq!((&*sketch.name, &*sketch.description), ("Mira", "Name: Mira\n\nEyes: Grey"));

    // The same card again: the same words, and part of the same thing in the log.
    ask(&desk);
    let again = desk.provider.asked();
    assert_eq!(again.body["messages"].as_array().unwrap(), &messages);
    let second = sketched(&mut desk, |sketch| sketch.number != first.number);
    again.refuse("401 Unauthorized", "Who are you?");
    let failed = sketched(&mut desk, |sketch| sketch.came.is_some());
    assert_eq!(failed.number, second.number);
    assert!(failed.came.clone().unwrap().is_err());

    // One nobody waits for any more is stopped.
    ask(&desk);
    let last = desk.provider.asked();
    desk.window.engine.send(Command::Sketch(None));
    desk.window.until(|view| view.sketch.is_none());
    assert!(last.hung_up());
    let log = desk.usage();
    assert_eq!(log.len(), 1, "the others used nothing anybody knows of");
    assert_eq!(
        (&log[0]["feature"], &log[0]["output_tokens"], log[0].get("character")),
        (&json!("persona"), &json!(40), None)
    );

    desk.window.engine.send(Command::Sketch(Some("Nobody.png".into())));
    let nobody = sketched(&mut desk, |sketch| sketch.came.is_some());
    assert!(nobody.came.as_ref().unwrap().as_ref().unwrap_err().contains("isn't in your library"));
}
