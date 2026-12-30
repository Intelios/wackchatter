//! What the speller learns of a library, and what somebody tells it.

mod common;

use common::Desk;
use serde_json::{Value, json};
use wackchatter_engine::{Act, Command, Spell, View};
use wackchatter_library::sample::LAMP_ROOM;
use wackspell::Speller;

fn wrong(view: &View, text: &str) -> Vec<String> {
    let own = &view.vocabulary.as_ref().unwrap().own;
    Speller::english().check(text, own).into_iter().map(|mark| text[mark.at].to_owned()).collect()
}

/// Waits until these are all that is wrong in a text.
fn until_wrong(desk: &mut Desk, text: &str, words: &[&str]) {
    desk.window.until(|view| view.vocabulary.is_some() && wrong(view, text) == words);
}

fn spell(desk: &Desk, what: Spell) {
    desk.window.engine.send(Command::Spelling(what));
}

fn file(desk: &Desk) -> Value {
    serde_json::from_str(&std::fs::read_to_string(desk.root().join("spelling.json")).unwrap()).unwrap()
}

#[test]
fn it_knows_who_is_in_the_library_and_hears_what_models_say() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    until_wrong(&mut desk, "orsolya and mira feed the glimmerfen", &["glimmerfen"]);
    for _ in 0..2 {
        let count = desk.window.view.chat.as_ref().unwrap().rows.len();
        desk.window.act(Act::Say("Go on about the glimmerfem.".into()));
        let mut asked = desk.provider.asked();
        asked.say("The glimmerfen is awake.");
        asked.end("stop");
        desk.window.until_chat(|chat| chat.live.is_none() && chat.rows.len() == count + 2);
    }
    until_wrong(&mut desk, "Feed the glimmerfen, not the glimmerfem.", &["glimmerfem"]);
    // All of it is found out again the next time.
    desk.restart(LAMP_ROOM);
    until_wrong(&mut desk, "Feed the glimmerfen, not the glimmerfem.", &["glimmerfem"]);
    assert!(!desk.root().join("spelling.json").exists(), "nobody told it anything");
}

#[test]
fn what_somebody_tells_it_is_kept() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let text = "A smol cat lost there way.";
    until_wrong(&mut desk, text, &["smol", "there"]);
    spell(&desk, Spell::Add("smol".into()));
    until_wrong(&mut desk, text, &["there"]);
    spell(&desk, Spell::Leave(["lost", "there", "way"].map(Into::into)));
    until_wrong(&mut desk, text, &[]);
    for _ in 0..2 {
        spell(&desk, Spell::Meant { typed: "teh".into(), meant: "tech".into() });
    }
    desk.window.until(|view| {
        let vocabulary = view.vocabulary.as_ref().unwrap();
        vocabulary.learned == 2 && Speller::english().guess("teh", &vocabulary.own)[0] == "tech"
    });
    assert_eq!(
        file(&desk),
        json!({
            "words": ["smol"],
            "left": [["lost", "there", "way"]],
            "fixes": [{ "typed": "teh", "meant": "tech", "times": 2 }],
        })
    );
    desk.restart(LAMP_ROOM);
    until_wrong(&mut desk, text, &[]);
    assert_eq!(desk.window.view.vocabulary.as_ref().unwrap().words, ["smol".into()]);

    spell(&desk, Spell::Forget);
    until_wrong(&mut desk, text, &["there"]);
    spell(&desk, Spell::Remove("smol".into()));
    until_wrong(&mut desk, text, &["smol", "there"]);
    assert_eq!(file(&desk), json!({ "words": [] }));
}

#[test]
fn nobody_reads_anything_while_it_is_off() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({ "spellcheck": false }));
    let set = |on: bool| Command::Set { place: "spellcheck".into(), value: on.into() };
    assert!(desk.window.view.vocabulary.is_none());
    desk.window.engine.send(set(true));
    until_wrong(&mut desk, "teh lamp", &["teh"]);
    desk.window.engine.send(set(false));
    desk.window.until(|view| view.vocabulary.is_none() && !view.desk.spells);
}

#[test]
fn a_damaged_file_is_never_written_over() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let path = desk.root().join("spelling.json");
    std::fs::write(&path, "{ \"words\": [").unwrap();
    desk.restart(LAMP_ROOM);
    until_wrong(&mut desk, "teh lamp", &["teh"]);
    spell(&desk, Spell::Add("teh".into()));
    let problem = desk.window.until(|view| view.problem.is_some()).problem.clone().unwrap();
    assert!(problem.contains("spelling.json"), "{problem}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ \"words\": [");
}
