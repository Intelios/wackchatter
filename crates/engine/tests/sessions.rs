//! Sessions with the Co-Creators, from the window's side.

mod common;

use std::collections::HashMap;
use std::sync::Arc;

use common::Desk;
use serde_json::{Map, Value, json};
use wackchatter_engine::session::side::{Aside, Beside};
use wackchatter_engine::session::trials::{Ran, Setup, Trials, Try, With};
use wackchatter_engine::session::{Part, Session, Talk};
use wackchatter_engine::{Choose, Command, Sit, State, Tune, View, Work};
use wackchatter_library::{Job, Library, sample};
use wackchatter_story::card::Card;
use wackchatter_story::draft::Side;
use wackchatter_story::marks::Bit;
use wackchatter_story::snippets::Edit;

const MIRA: &str = "Mira Vale.png";

/// A window on a session.
struct Room {
    desk: Desk,
}

impl Room {
    fn new() -> Self {
        let desk = Desk::new(sample::LAMP_ROOM, &json!({}));
        desk.window.engine.send(Command::Sessions(Sit::Look));
        Self { desk }
    }

    fn about(card: Option<&str>) -> Self {
        let mut room = Self::new();
        room.sit(Sit::Card(card.map(Into::into)));
        room.until(|_| true);
        room
    }

    fn sit(&mut self, what: Sit) {
        let sent = self.desk.window.engine.send(Command::Sessions(what));
        self.desk.window.until(|view| view.heard >= sent);
    }

    /// Does something, and waits until it is done.
    fn work(&mut self, work: Work) -> Arc<Session> {
        let id = Arc::clone(&self.session().id);
        let sent = self.desk.window.engine.send(Command::Session { id, work });
        self.desk.window.until(|view| view.heard >= sent);
        self.session()
    }

    fn view(&self) -> &View {
        &self.desk.window.view
    }

    fn session(&self) -> Arc<Session> {
        Arc::clone(self.view().session.as_ref().expect("no session is on screen"))
    }

    fn until(&mut self, ready: impl Fn(&Session) -> bool) -> Arc<Session> {
        self.desk.window.until(|view| view.session.as_ref().is_some_and(|session| ready(session)));
        self.session()
    }

    fn put(&mut self, place: &str, value: impl Into<Value>) -> Arc<Session> {
        self.work(Work::Type { place: place.into(), value: value.into() })
    }

    /// Has the model answer with one call, and a few words after it.
    fn answers(&mut self, tool: &str, input: &Value, says: &str) -> Arc<Session> {
        let mut asked = self.desk.provider.asked();
        asked.call(tool, &input.to_string());
        asked.end("tool_calls");
        let mut asked = self.desk.provider.asked();
        asked.say(says);
        asked.end("stop");
        self.until(|session| session.live.is_none())
    }

    fn library(&self) -> Library {
        Library::open(self.desk.root()).unwrap()
    }

    fn card(&self, file: &str) -> Card {
        self.library().character(file).unwrap().unwrap().card
    }

    /// Changes the card in the library, as somebody would who opened it elsewhere.
    fn meanwhile(&self, file: &str, field: &str, says: &str) {
        let library = self.library();
        let character = library.character(file).unwrap().unwrap();
        let card = character.card.with(Map::from_iter([(field.to_owned(), json!(says))]));
        library.save_character(&character, &card, None).unwrap();
    }
}

fn save(choices: &[(&str, Side)]) -> Work {
    let choices: HashMap<String, Side> = choices.iter().map(|(place, side)| ((*place).to_owned(), *side)).collect();
    Work::Save { choices, new: None }
}

fn chips(session: &Session) -> Vec<(String, bool)> {
    let Some(Talk::Them(said)) = session.talk.last() else { return Vec::new() };
    let did = said.parts.iter().filter_map(|part| if let Part::Did(chips) = part { Some(chips) } else { None });
    did.flatten().map(|chip| (chip.label.to_string(), chip.undone)).collect()
}

#[test]
fn a_card_is_changed_by_talking_about_it_and_the_library_only_by_saving() {
    let mut room = Room::about(Some(MIRA));
    let before = room.card(MIRA);
    let session = room.session();
    assert!(room.view().chat.is_none(), "it takes the place of the chat");
    assert_eq!((&*session.who.name, session.changes, session.talk.len()), ("Mira Vale", 0, 0));
    assert_eq!(session.model.as_ref().map(|model| &*model.pick.model), Some("made/up"));

    let session = room.work(Work::Say("  Make her less polite. ".into()));
    assert!(session.live.is_some());
    let mut asked = room.desk.provider.asked();
    assert_eq!(asked.body["tools"][0]["function"]["name"], "read_field");
    let shown = asked.last("user").to_owned();
    assert!(shown.contains("<field name=\"name\">\nMira Vale") && shown.ends_with("Make her less polite."), "{shown}");
    asked.think("Hm.");
    asked.say("She stops asking.");
    let session = room.until(|session| session.live.as_ref().is_some_and(|live| !live.text.is_empty()));
    assert_eq!(&*session.live.as_ref().unwrap().thoughts, "Hm.");

    // What it writes can be read while it writes.
    asked.call("write_field", r#"{"field":"scenario","text":"The lamp "#);
    let session = room.until(|session| session.draft.text("scenario") == "The lamp");
    let writing = session.live.as_ref().unwrap().writing.clone().unwrap();
    assert_eq!((writing.place.as_deref(), writing.label.as_deref()), (Some("scenario"), Some("Scenario")));
    assert_eq!(writing.instead_of.as_deref(), Some(before.text("scenario")));
    asked.call("", r#"is out."}"#);
    asked.end("tool_calls");
    let mut asked = room.desk.provider.asked();
    assert_eq!(asked.body["messages"].as_array().unwrap().last().unwrap()["role"], "tool");
    asked.say("Shall she know why?");
    asked.end("stop");

    let session = room.until(|session| session.live.is_none());
    assert_eq!(session.draft.text("scenario"), "The lamp is out.");
    assert_eq!((session.changes, session.can_undo, session.saved), (1, true, false));
    let Talk::Them(said) = &session.talk[1] else { panic!("{:?}", session.talk) };
    let kinds: Vec<&str> = said
        .parts
        .iter()
        .map(|part| match part {
            Part::Thought(_) => "thought",
            Part::Said(_) => "said",
            Part::Did(_) => "did",
            Part::Test(_) => "test",
        })
        .collect();
    assert_eq!(kinds, ["thought", "said", "did", "said"]);
    assert_eq!(chips(&session), [("Scenario".to_owned(), false)]);
    let lit = &session.marks[0];
    assert_eq!((&*lit.place, lit.before.as_str()), ("scenario", Some(before.text("scenario"))));
    assert!(lit.bits.iter().any(|(bit, _)| *bit == Bit::New));
    assert_eq!(room.card(MIRA), before, "nothing of it is in the library");

    // Undone, brought back, and undone by its own button.
    let session = room.work(Work::Undo);
    assert_eq!((session.changes, session.can_undo, session.can_redo), (0, false, true));
    assert_eq!(chips(&session), [("Scenario".to_owned(), true)]);
    assert_eq!(room.work(Work::Redo).changes, 1);
    let edits = room.session().marks[0].edits.clone();
    assert_eq!(room.work(Work::TakeBack(edits.clone())).draft.text("scenario"), before.text("scenario"));
    assert_eq!(room.work(Work::PutBack(edits)).draft.text("scenario"), "The lamp is out.");

    let line = &room.view().sessions[0];
    assert_eq!((&*line.who.name, line.about.messages, line.about.changes), ("Mira Vale", 2, 1));
    assert_eq!((&*line.about.last, line.state), ("Shall she know why?", State::Quiet));

    let session = room.work(save(&[]));
    assert_eq!((session.changes, session.saved, session.trouble.clone()), (0, true, None));
    assert_eq!(room.card(MIRA).text("scenario"), "The lamp is out.");
    assert_eq!(room.card(MIRA).text("first_mes"), before.text("first_mes"));

    let usage = room.desk.usage();
    let told: Vec<_> = usage.iter().map(|line| (line["feature"].as_str(), line["character"].as_str())).collect();
    assert_eq!(told, [(Some("cocreator"), Some(MIRA)); 2]);
    assert_eq!((&usage[0]["cache_read_tokens"], &usage[0]["estimated"]), (&json!(900), &json!(false)));
}

#[test]
fn what_somebody_types_counts_at_once_and_is_one_edit() {
    let mut room = Room::about(Some(MIRA));
    for text in ["D", "Dr", "Dry."] {
        assert_eq!(room.put("personality", text).draft.text("personality"), text);
    }
    assert!(room.session().can_undo);
    room.put("tags", json!(["sea"]));
    // The first was one edit, and so is the second once something else happens.
    room.work(Work::Say("Hello.".into()));
    let asked = room.desk.provider.asked();
    assert!(asked.last("user").contains("<field name=\"personality\">\nDry."));
    let mut asked = asked;
    asked.say("Hello.");
    asked.end("stop");
    room.until(|session| session.live.is_none());
    assert_eq!(room.work(Work::Undo).draft.text("personality"), "Dry.");
    assert_ne!(room.work(Work::Undo).draft.text("personality"), "Dry.");
    assert!(!room.session().can_undo);

    // It is an edit by itself after a while, and nothing of it is lost by quitting.
    room.put("personality", "Kind.");
    let id = room.session().id.to_string();
    room.desk.restart(sample::LAMP_ROOM);
    room.sit(Sit::Open(id));
    assert_eq!(room.session().draft.text("personality"), "Kind.");
    assert_eq!(room.session().talk.len(), 2);
}

#[test]
fn both_sides_of_a_change_come_together_and_a_clash_is_asked_about() {
    let mut room = Room::about(Some(MIRA));
    let before = room.card(MIRA);
    room.put("personality", "Dry.");
    room.put("scenario", "Noon.");
    room.meanwhile(MIRA, "creator_notes", "Made meanwhile.");
    room.meanwhile(MIRA, "scenario", "Dawn.");

    let session = room.work(save(&[]));
    let clash = &session.clashes[0];
    assert_eq!((&*clash.place, &clash.here, &clash.there), ("scenario", &json!("Noon."), &json!("Dawn.")));
    assert_eq!(room.card(MIRA).text("personality"), before.text("personality"), "nothing is saved until then");
    assert!(room.work(Work::Hold).clashes.is_empty());

    let session = room.work(save(&[("scenario", Side::There)]));
    assert!(session.clashes.is_empty() && session.saved, "{:?}", session.trouble);
    let card = room.card(MIRA);
    let says = |field| card.text(field).to_owned();
    assert_eq!([says("personality"), says("scenario"), says("creator_notes")], ["Dry.", "Dawn.", "Made meanwhile."]);
    assert_eq!(session.draft.text("creator_notes"), "Made meanwhile.", "the draft has it as well now");
}

#[test]
fn a_new_character_comes_into_the_library_and_can_be_worked_on() {
    let mut room = Room::about(None);
    assert_eq!(&*room.session().who.name, "New character");
    room.work(Work::Say("A forger.".into()));
    let entry = json!({ "entry": "The mill", "keys": ["mill"], "text": "It turns at night." });
    let session = room.answers("write_entry", &entry, "She has a mill.");
    assert_eq!(chips(&session), [("The mill".to_owned(), false)]);
    assert_eq!(session.changes, 1);
    let picture = room.desk.root().join("characters/Orsolya Reed.png");
    let session = room.work(Work::Face(Some(picture)));
    assert_eq!((session.own_face, session.trouble.clone(), session.changes), (true, None, 2));

    let session = room.work(save(&[]));
    assert_eq!((session.file.as_deref(), session.own_face), (Some("Untitled Character.png"), false));
    assert_eq!(&*session.who.name, "Untitled Character");
    assert!(room.desk.root().join("characters/Drafts/Untitled Character.png").is_file());
    assert!(room.view().people.iter().any(|person| &*person.card == "Untitled Character.png"));

    // Its entry has a number in the file, and is still the same one here.
    room.put("name", "Hester");
    room.work(Work::Type { place: "entry/new-1/text".into(), value: "It stands still.".into() });
    let session = room.work(save(&[]));
    assert!(session.saved, "{:?}", session.trouble);
    let card = room.card("Untitled Character.png");
    let entries = card.data()["character_book"]["entries"].as_array().unwrap().clone();
    assert_eq!((entries.len(), &entries[0]["content"], card.name()), (1, &json!("It stands still."), "Hester"));

    // A copy of it is somebody else.
    let session = room.work(Work::Save { choices: HashMap::new(), new: Some(String::new()) });
    assert_eq!(session.file.as_deref(), Some("Hester.png"));
    assert_eq!(room.library().character_files().unwrap().len(), 5);
}

#[test]
fn a_session_goes_on_while_nobody_looks() {
    let mut room = Room::about(Some(MIRA));
    let id = room.session().id.to_string();
    room.work(Work::Say("Hello.".into()));
    let mut asked = room.desk.provider.asked();
    room.sit(Sit::Leave);
    assert!(room.view().session.is_none());
    assert_eq!(room.view().sessions[0].state, State::Writing);
    asked.say("Good evening.");
    asked.end("stop");
    room.desk.window.until(|view| view.sessions[0].state == State::Unread);
    room.sit(Sit::Open(id.clone()));
    assert_eq!((room.view().sessions[0].state, room.session().talk.len()), (State::Quiet, 2));

    // Another take, back to the first, and then back to before anything was said.
    room.work(Work::Again);
    room.answers("write_field", &json!({ "field": "scenario", "text": "Dusk." }), "Better.");
    assert_eq!(room.session().draft.text("scenario"), "Dusk.");
    let session = room.work(Work::Take(0));
    let Talk::Them(said) = &session.talk[1] else { panic!() };
    assert_eq!((said.take, &*said.text()), ((0, 2), "Good evening."));
    assert_ne!(session.draft.text("scenario"), "Dusk.", "what the other did is put aside with it");
    assert_eq!(room.work(Work::Take(1)).draft.text("scenario"), "Dusk.");
    room.work(Work::Reword { turn: 0, text: "Goodbye.".into() });
    let mut asked = room.desk.provider.asked();
    assert!(!asked.last("user").contains("Hello."));
    asked.say("Go");
    room.until(|session| session.live.as_ref().is_some_and(|live| &*live.text == "Go"));
    room.work(Work::Stop);
    let session = room.until(|session| session.live.is_none());
    let Talk::Them(said) = &session.talk[1] else { panic!() };
    assert!(said.cut && said.text() == "Go");

    // Opening a chat takes its place, and so does the other way round.
    room.desk.window.chat(sample::FERRY_LOG);
    assert!(room.view().session.is_none());
    room.sit(Sit::Open(id.clone()));
    assert!(room.view().chat.is_none());
    room.sit(Sit::Delete(id));
    assert!(room.view().session.is_none() && room.view().sessions.is_empty());
    assert_eq!(room.library().sessions().unwrap().len(), 0);
}

#[test]
fn one_session_leads_to_another() {
    let mut room = Room::about(Some(MIRA));
    let first = room.session().id.to_string();
    room.sit(Sit::Card(None));
    assert_ne!(*room.session().id, *first);
    room.sit(Sit::Open(first.clone()));
    assert_eq!((&*room.session().id, &*room.session().who.name), (&*first, "Mira Vale"));
}

#[test]
fn a_reply_that_fails_says_why_and_can_be_asked_for_again() {
    let mut room = Room::about(Some(MIRA));
    room.work(Work::Say("Hello.".into()));
    room.desk.provider.asked().refuse("400 Bad Request", "No such model.");
    let session = room.until(|session| session.live.is_none());
    assert!(session.trouble.as_ref().is_some_and(|why| why.contains("No such model.")), "{:?}", session.trouble);
    assert_eq!(session.talk.len(), 1);
    room.work(Work::Answer);
    let mut asked = room.desk.provider.asked();
    asked.say("Hello.");
    asked.end("stop");
    let session = room.until(|session| session.live.is_none());
    assert_eq!((session.talk.len(), session.trouble.clone()), (2, None));
}

/// Nobody can tell which calls of half a reply are whole, whichever server it came from.
#[test]
fn a_reply_that_runs_out_among_its_calls_changes_nothing() {
    let mut room = Room::about(Some(MIRA));
    let before = room.card(MIRA).text("scenario").to_owned();
    room.work(Work::Say("Put the lamp out.".into()));
    let mut asked = room.desk.provider.asked();
    asked.call("write_field", r#"{"field":"scenario","text":"The lamp is out."}"#);
    let half = json!({ "index": 1, "id": "call-2", "function": { "name": "read_field", "arguments": "" } });
    asked.send(&json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [half] } }] }));
    asked.end("length");

    let mut asked = room.desk.provider.asked();
    let answers: Vec<_> =
        asked.body["messages"].as_array().unwrap().iter().filter(|one| one["role"] == "tool").collect();
    assert_eq!(answers.len(), 2);
    assert!(answers.iter().all(|one| one["content"].as_str().unwrap().contains("cut off")), "{answers:?}");
    asked.say("One at a time, then.");
    asked.end("stop");
    let session = room.until(|session| session.live.is_none());
    assert_eq!((session.draft.text("scenario"), session.changes), (before.as_str(), 0));
}

/// They may be in the middle of a word when a call is done, and that isn't an edit yet.
#[test]
fn what_somebody_is_typing_comes_before_what_a_model_writes_there() {
    let mut room = Room::about(Some(MIRA));
    room.work(Work::Say("Put the lamp out.".into()));
    let mut asked = room.desk.provider.asked();
    asked.call("write_field", r#"{"field":"scenario","text":"The lamp is out."}"#);
    room.put("scenario", "The lamp burns blue. Sna");
    asked.end("tool_calls");
    let mut asked = room.desk.provider.asked();
    let messages = asked.body["messages"].as_array().unwrap();
    let told = messages.iter().rfind(|one| one["role"] == "tool").unwrap()["content"].as_str().unwrap();
    assert!(told.contains("The user has just changed something there"), "{told}");
    assert!(asked.last("user").contains("The lamp burns blue. Sna"), "it is told what is there by now");
    assert_eq!(room.session().draft.text("scenario"), "The lamp burns blue. Sna");

    // They go on typing while it changes a word before that, and see that it did.
    room.put("scenario", "The lamp burns blue. Snap");
    asked.call("edit_field", r#"{"field":"scenario","old_text":"blue.","new_text":"green. Rain."}"#);
    asked.end("tool_calls");
    let mut asked = room.desk.provider.asked();
    let session = room.until(|session| session.draft.text("scenario").contains("green"));
    assert_eq!(session.draft.text("scenario"), "The lamp burns green. Rain. Snap");
    let session = room.put("scenario", "The lamp burns green. Rain. Snaps");
    assert_eq!(session.draft.text("scenario"), "The lamp burns green. Rain. Snaps");
    // The same at the end, where they are.
    asked.call("edit_field", r#"{"field":"scenario","old_text":"Snaps","new_text":"Snaps. It cracks."}"#);
    asked.end("tool_calls");
    let mut asked = room.desk.provider.asked();
    let session = room.until(|session| session.draft.text("scenario").contains("cracks"));
    assert_eq!(session.draft.text("scenario"), "The lamp burns green. Rain. Snaps. It cracks.");
    asked.say("It is dark.");
    asked.end("stop");
    room.until(|session| session.live.is_none());
}

/// More than one call can come in a reply, and none is run before all of it is there.
#[test]
fn what_was_written_stays_while_the_next_thing_is() {
    let mut room = Room::about(Some(MIRA));
    room.work(Work::Say("Put the lamp out.".into()));
    let mut asked = room.desk.provider.asked();
    let next = |asked: &mut common::Asked, at: u32, tool: &str, json: &str| {
        let call = json!({ "index": at, "id": "call", "function": { "name": tool, "arguments": json } });
        asked.send(&json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [call] } }] }));
    };
    next(&mut asked, 0, "write_field", r#"{"field":"scenario","text":"The lamp is out."}"#);
    room.until(|session| session.draft.text("scenario") == "The lamp is out.");
    let new = r#"{"entry":"The wreck","text":"Off the point"#;
    next(&mut asked, 1, "write_entry", new);
    let session = room.until(|session| session.draft.text("entry/new-2/text") == "Off the point");
    assert_eq!(session.draft.text("scenario"), "The lamp is out.");
    let live = session.live.as_ref().unwrap();
    assert_eq!(live.writing.as_ref().unwrap().label.as_deref(), Some("The wreck"), "by the name it will have");
    let whole = live.at("scenario").unwrap();
    assert!(whole.is_whole && whole.instead_of.is_some());
    // The next one builds on it.
    next(&mut asked, 1, "", r#".","keys":["wreck"]}"#);
    next(&mut asked, 2, "edit_field", r#"{"field":"scenario","old_text":"out","new_text":"cold"}"#);
    let session = room.until(|session| session.draft.text("scenario") == "The lamp is cold.");
    assert_eq!(session.draft.text("entry/new-2/text"), "Off the point.");
    asked.end("tool_calls");

    // Some servers call every one of them the same, and no answer could be told from another then.
    let mut asked = room.desk.provider.asked();
    let messages = asked.body["messages"].as_array().unwrap();
    let calls = messages.iter().rfind(|one| one["tool_calls"].is_array()).unwrap()["tool_calls"].as_array().unwrap();
    let calls: Vec<_> = calls.iter().map(|call| call["id"].as_str().unwrap()).collect();
    let answers: Vec<_> = messages.iter().filter_map(|one| one["tool_call_id"].as_str()).collect();
    assert_eq!((calls.len(), &calls), (3, &answers));
    assert!(calls[0] != calls[1] && calls[1] != calls[2] && calls[0] != calls[2], "{calls:?}");
    asked.say("It is.");
    asked.end("stop");
    let session = room.until(|session| session.live.is_none());
    assert_eq!(session.draft.text("scenario"), "The lamp is cold.");
}

/// Whoever changes a text has to quote it to the letter, which the samplers of a story are made to prevent.
#[test]
fn nobody_is_punished_for_quoting() {
    let asked = |room: &mut Room, says: &str| {
        room.work(Work::Say(says.into()));
        let mut asked = room.desk.provider.asked();
        asked.say("Yes.");
        let sent = ["temperature", "frequency_penalty", "presence_penalty"].map(|key| asked.body[key].clone());
        asked.end("stop");
        room.until(|session| session.live.is_none());
        sent
    };
    let mut room = Room::new();
    let put = |place: &str, value: Value| Command::Preset(Tune::Put { place: place.into(), value });
    room.desk.window.engine.send(put("temperature", 1.4.into()));
    room.desk.window.engine.send(put("frequency_penalty", 0.6.into()));
    let story = [json!(1.4), json!(0.6), Value::Null];
    room.sit(Sit::Card(Some(MIRA.into())));
    assert_eq!(asked(&mut room, "Hello."), [json!(1.4), Value::Null, Value::Null], "it writes as freely");
    room.sit(Sit::Preset(sample::LONG_EVENINGS.into()));
    assert_eq!(asked(&mut room, "Hello."), [json!(0.2), Value::Null, Value::Null]);
    room.work(Work::Set { what: "preset".into(), to: false.into() });
    assert_eq!(asked(&mut room, "Hello again."), story, "unless somebody wants it so");
}

#[test]
fn a_model_that_cant_change_anything_is_known_as_one() {
    let mut room = Room::about(Some(MIRA));
    assert!(!room.session().model.as_ref().unwrap().no_tools, "nobody knows this one, so nothing is said");
    let to = json!({ "connectionId": "here", "modelId": "anthracite-org/magnum-v4-72b" });
    room.work(Work::Set { what: "model".into(), to });
    let session = room.session();
    let model = session.model.as_ref().unwrap();
    assert!(model.no_tools, "{}", model.name);
}

/// What a summary used is in the log, whoever asked for it, and so is what a request used that no
/// provider counted.
#[test]
fn a_summary_is_in_the_usage_log_too() {
    let mut room = Room::about(Some(MIRA));
    room.work(Work::Say("Put the lamp out.".into()));
    let mut asked = room.desk.provider.asked();
    asked.say("Shall I?");
    asked.end("stop");
    room.until(|session| session.live.is_none());
    assert_eq!(room.desk.usage().len(), 1);
    room.work(Work::SumUp);
    let mut asked = room.desk.provider.asked();
    asked.say("The lamp is to go out.");
    let live = room.until(|session| session.live.as_ref().is_some_and(|live| live.folding)).live.clone().unwrap();
    assert_eq!(&*live.text, "", "it is nothing to read");
    asked.send(&json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }] }));
    asked.send(&json!({ "choices": [], "usage": { "prompt_tokens": 700, "completion_tokens": 30, "cost": 0.25 } }));
    drop(asked);
    room.until(|session| session.live.is_none() && session.trouble.is_none());
    let used = room.desk.usage();
    let line = |line: &Value| {
        ["feature", "input_tokens", "output_tokens", "cost_usd", "estimated"].map(|key| line[key].clone())
    };
    assert_eq!(used.len(), 2);
    assert_eq!(line(&used[1]), [json!("cocreator"), json!(700), json!(30), json!(0.25), json!(false)]);
}

#[test]
fn a_preset_is_worked_on_the_same_way() {
    let mut room = Room::new();
    room.sit(Sit::Preset(sample::LONG_EVENINGS.into()));
    let before = room.library().preset(sample::LONG_EVENINGS).unwrap().unwrap();
    // Something in the one that is in use isn't saved.
    let put = |place: &str, value: Value| Command::Preset(Tune::Put { place: place.into(), value });
    room.desk.window.engine.send(put("top_p", 0.5.into()));
    room.work(Work::Say("Colder.".into()));
    let setting = json!({ "setting": "temperature", "value": "0.4" });
    let session = room.answers("change_setting", &setting, "Colder it is.");
    assert_eq!((chips(&session), session.changes), (vec![("Temperature".to_owned(), false)], 1));
    assert_eq!(room.library().preset(sample::LONG_EVENINGS).unwrap().unwrap(), before);
    room.work(save(&[]));
    let saved = room.library().preset(sample::LONG_EVENINGS).unwrap().unwrap();
    assert_eq!((saved.sampling().temperature, saved.sampling().top_p), (0.4, before.sampling().top_p));
    let bench = &room.view().bench;
    assert_eq!((bench.draft.get("temperature"), bench.draft.get("top_p")), (&json!(0.4), &json!(0.5)));

    let session = room.work(Work::Save { choices: HashMap::new(), new: Some("Cold Evenings".into()) });
    assert_eq!(session.file.as_deref(), Some("Cold Evenings"));
    assert!(room.view().bench.names.iter().any(|name| name == "Cold Evenings"));
}

/// The bench of the session on screen.
fn bench(session: &Session) -> &Trials {
    session.trials.as_ref().expect("a preset has a bench")
}

fn said(session: &Session) -> Vec<String> {
    bench(session).chat.iter().flat_map(|chat| chat.rows.iter()).map(|row| row.text.to_string()).collect()
}

#[test]
fn a_preset_is_tried_before_it_is_saved_with_the_changes_and_without() {
    let mut room = Room::new();
    room.sit(Sit::Preset(sample::LONG_EVENINGS.into()));
    let session = room.session();
    assert!(bench(&session).list.is_empty() && !bench(&session).changed);
    assert_eq!(bench(&session).model.as_ref().map(|model| &*model.pick.model), Some("made/up"), "it follows the chat");

    let setup = Setup { card: Some(MIRA.into()), scripts: true, ..Setup::default() };
    let session = room.work(Work::Try(Try::Begin(setup)));
    assert_eq!((bench(&session).list.len(), said(&session).len()), (1, 1), "it begins with the greeting");
    room.work(Work::Try(Try::Say(" {{setglobalvar::tried::yes}}Is the lamp lit? ".into())));
    let mut asked = room.desk.provider.asked();
    assert_eq!(asked.last("user"), "Is the lamp lit?");
    let before = asked.body["temperature"].clone();
    asked.say("It is.");
    let session = room.until(|session| bench(session).chat.as_ref().is_some_and(|chat| chat.live.is_some()));
    assert_eq!(bench(&session).running, Some(Side::Here));
    asked.end("stop");
    let session = room.until(|session| bench(session).ran.len() == 1);
    assert_eq!(bench(&session).ran[0], Ran { side: Side::Here, current: true });
    assert!(room.view().chat.is_none(), "it is no chat of the library");
    assert!(room.desk.settings().get("variables").is_none_or(|all| all.get("tried").is_none()));

    // The preset is changed, and that reply is from before.
    let session = room.put("temperature", 0.4);
    assert!(bench(&session).changed && !bench(&session).list[0].behind);
    assert_eq!(bench(&session).ran[0], Ran { side: Side::There, current: true });
    room.work(Work::Try(Try::Run(Side::Here)));
    let mut asked = room.desk.provider.asked();
    assert_eq!((asked.body["temperature"].as_f64(), before != asked.body["temperature"]), (Some(0.4), true));
    asked.say("Still.");
    asked.end("stop");
    let session = room.until(|session| bench(session).ran.len() == 2);
    assert_eq!((bench(&session).showing, bench(&session).ran[1]), (1, Ran { side: Side::Here, current: true }));
    assert_eq!(said(&session).last().unwrap(), "Still.");
    let session = room.work(Work::Try(Try::Take(0)));
    assert_eq!(said(&session).last().unwrap(), "It is.");
    room.work(Work::Try(Try::Take(1)));
    room.work(Work::Try(Try::Run(Side::There)));
    let asked = room.desk.provider.asked();
    assert_eq!(asked.body["temperature"], before, "as it was before");
    let session = room.work(Work::Try(Try::Stop));
    assert_eq!(bench(&session).ran.len(), 2, "nothing came of it");
    drop(asked);

    // Once more is changed, the one with the changes is behind.
    let session = room.put("temperature", 0.5);
    assert!(bench(&session).list[0].behind && !bench(&session).ran[1].current);
    room.put("temperature", 0.4);

    // The Co-Creator is shown both.
    let with = With { numbers: true, prompt: true, chat: false };
    room.work(Work::Try(Try::Give { note: "Too short.".into(), with }));
    let mut asked = room.desk.provider.asked();
    let shown = asked.last("user").to_owned();
    for part in
        ["Too short.", "<reply>\nStill.\n</reply>", "<other-reply>\nIt is.", "<sent>\n[system, from Main Prompt"]
    {
        assert!(shown.contains(part), "{part} isn't in {shown}");
    }
    let test = json!({ "message": "And now?", "restart": true, "why": "To see." });
    asked.call("propose_test", &test.to_string());
    asked.end("tool_calls");
    let mut asked = room.desk.provider.asked();
    asked.say("Try that.");
    asked.end("stop");
    let session = room.until(|session| session.live.is_none());
    let Talk::You { text, given, .. } = &session.talk[0] else { panic!("{:?}", session.talk) };
    assert_eq!((&**text, given.as_deref()), ("Too short.", Some("Mira Vale")));
    assert!(bench(&session).given);

    // What it asks for waits until somebody runs it, in a chat of its own.
    let wish = bench(&session).asked.clone().unwrap();
    assert_eq!((&*wish.test.message, wish.more), ("And now?", 0));
    assert!(room.desk.provider.is_idle());
    let session = room.work(Work::Try(Try::Asked { line: wish.line, run: true }));
    assert_eq!((bench(&session).list.len(), bench(&session).at, bench(&session).asked.is_none()), (2, 1, true));
    let mut asked = room.desk.provider.asked();
    assert_eq!(asked.last("user"), "And now?");
    asked.say("Now.");
    asked.end("stop");
    room.until(|session| bench(session).ran.len() == 1);

    // All of it is there when the session is opened again.
    let id = room.session().id.to_string();
    room.sit(Sit::Leave);
    room.sit(Sit::Open(id));
    let session = room.session();
    assert_eq!((bench(&session).list.len(), bench(&session).at), (2, 1));
    assert_eq!(said(&session).last().unwrap(), "Now.");
    assert!(bench(&session).asked.is_none());
    let session = room.work(Work::Try(Try::Remove(1)));
    assert_eq!((bench(&session).list.len(), said(&session).last().unwrap().as_str()), (1, "Still."));
    let tried = room.desk.usage().iter().filter(|line| line["feature"] == "presetTest").count();
    assert_eq!(tried, 3);
}

#[test]
fn a_preset_can_be_tried_with_nobody() {
    let mut room = Room::new();
    room.sit(Sit::Preset(sample::LONG_EVENINGS.into()));
    let session = room.work(Work::Try(Try::Begin(Setup::default())));
    assert_eq!(said(&session).len(), 0, "nobody says hello");
    room.work(Work::Try(Try::Say("Hello.".into())));
    let mut asked = room.desk.provider.asked();
    asked.say("Hello.");
    asked.end("stop");
    let session = room.until(|session| bench(session).ran.len() == 1);
    assert_eq!(bench(&session).chat.as_ref().unwrap().rows[1].name, "Assistant");
    let id = room.session().id.to_string();
    room.sit(Sit::Leave);
    room.sit(Sit::Open(id));
    assert_eq!(said(&room.session()).len(), 2);
}

/// The side chat of the session on screen, as whose words are whose.
fn aside(side: &Beside) -> Vec<(bool, &str)> {
    side.said.iter().map(|one| (one.yours, &*one.text)).collect()
}

#[test]
fn somebody_can_talk_beside_a_session() {
    let mut room = Room::about(Some(MIRA));
    room.work(Work::Say("Make her less polite.".into()));
    room.answers(
        "edit_field",
        &json!({ "field": "name", "old_text": "Mira Vale", "new_text": "Mira Voss" }),
        "Who is she?",
    );

    // It has a model of its own, and never takes the chat's.
    let session = room.work(Work::Aside(Aside::Say("A better surname?".into())));
    assert!(session.side.model.is_none() && session.side.live.is_none());
    assert!(session.side.trouble.as_ref().is_some_and(|why| why.contains("side chat")), "{:?}", session.side.trouble);
    let pick = session.model.as_ref().map(|model| model.pick.clone());
    room.desk.window.engine.send(Command::Models(Choose::Pick { job: Job::SideChat, pick }));
    let session = room.work(Work::Aside(Aside::Again));
    assert!(session.side.live.is_some() && session.live.is_none());

    let mut asked = room.desk.provider.asked();
    let first = asked.last("user").to_owned();
    assert!(asked.body.get("tools").is_none(), "it changes nothing");
    for part in ["Mira Voss", "<user>\nMake her less polite.\n</user>", "The Co-Creator changed:", "Who is she?"] {
        assert!(first.contains(part), "{part} isn't in {first}");
    }
    assert!(first.ends_with("A better surname?"), "{first}");
    asked.say("Harrow.");
    let session = room.until(|session| session.side.live.as_ref().is_some_and(|live| !live.text.is_empty()));
    assert_eq!(&*session.side.live.as_ref().unwrap().text, "Harrow.");
    asked.end("stop");
    let session = room.until(|session| session.side.live.is_none());
    assert_eq!(aside(&session.side), [(true, "A better surname?"), (false, "Harrow.")]);
    assert!(!session.side.behind && session.talk.len() == 2, "the session noticed nothing");

    // What it sees stays as it was, so all of it is in the cache.
    let session = room.put("scenario", "The lamp is out.");
    assert!(session.side.behind);
    room.work(Work::Aside(Aside::Say("Another?".into())));
    let mut asked = room.desk.provider.asked();
    let messages = asked.body["messages"].as_array().unwrap().clone();
    assert!(messages.iter().any(|message| message["content"].as_str() == Some(&first)), "{messages:?}");
    assert_eq!(asked.last("user"), "Another?");
    asked.say("Quill, or");
    room.until(|session| session.side.live.as_ref().is_some_and(|live| !live.text.is_empty()));
    room.work(Work::Aside(Aside::Stop));
    let session = room.until(|session| session.side.live.is_none());
    assert_eq!(aside(&session.side).last(), Some(&(false, "Quill, or")));
    assert!(session.side.said.last().unwrap().cut && session.side.trouble.is_none());
    drop(asked);

    // It is there again with the session, and gone once somebody begins anew.
    let id = session.id.to_string();
    room.sit(Sit::Leave);
    room.sit(Sit::Open(id));
    assert_eq!(room.session().side.said.len(), 4);
    let session = room.work(Work::Aside(Aside::Fresh));
    assert!(session.side.said.is_empty() && session.side.taken.is_none() && !session.side.behind);
    room.work(Work::Aside(Aside::Say("And now?".into())));
    let asked = room.desk.provider.asked();
    assert!(asked.last("user").contains("The lamp is out."));
    asked.end("stop");
    let session = room.until(|session| session.side.live.is_none());
    assert_eq!(session.side.trouble.as_deref(), Some("The model sent an empty reply."));
    let used = room.desk.usage().iter().filter(|line| line["feature"] == "cocreatorSideChat").count();
    assert_eq!(used, 3, "one that was stopped or said nothing is written down too");
}

#[test]
fn a_session_learns_from_the_cards_somebody_picks() {
    let mut room = Room::about(None);
    let usual = room.session().examples.clone();
    assert_eq!((usual.picked.len(), &usual.parts[..2]), (0, &["description", "personality"][..]));

    let learn = |parts: Value| Work::Set {
        what: "examples".into(),
        to: json!({ "cards": [MIRA, "Nobody.png"], "fields": parts }),
    };
    let less = room.work(learn(json!({ "personality": false, "tags": false }))).examples.clone();
    let one = &less.picked[0];
    assert_eq!((&*one.who.name, one.tokens.is_some_and(|tokens| tokens > 0)), ("Mira Vale", true));
    assert_eq!((&*less.picked[1].who.name, less.picked[1].tokens), ("Nobody", None), "it says that one is gone");
    assert_eq!(less.parts, ["description", "scenario", "first_mes"]);
    let more = room.work(learn(json!({ "character_book": true }))).examples.clone();
    assert!(more.tokens > less.tokens, "{} {}", more.tokens, less.tokens);
    room.work(learn(json!({ "personality": false })));

    room.work(Work::Say("Hello.".into()));
    let mut asked = room.desk.provider.asked();
    let shown = asked.last("user").to_owned();
    assert!(shown.contains("<example_card name=\"Mira Vale\">") && !shown.contains("name=\"personality\""), "{shown}");
    asked.say("Hello.");
    asked.end("stop");
    room.until(|session| session.live.is_none());

    // What is usual for all of them is set elsewhere, and holds where a session says nothing.
    let put = |place: &str, value: Value| Command::Set { place: format!("coCreator/{place}"), value };
    let send = |room: &mut Room, command: Command| {
        let sent = room.desk.window.engine.send(command);
        room.desk.window.until(|view| view.heard >= sent);
    };
    send(&mut room, put("exampleFields", json!({ "creator_notes": true })));
    assert_eq!(room.session().examples.parts.last(), Some(&"creator_notes"));
}

#[test]
fn how_co_creators_work_is_set_for_all_of_them() {
    let mut room = Room::new();
    let send = |room: &mut Room, command: Command| {
        let sent = room.desk.window.engine.send(command);
        room.desk.window.until(|view| view.heard >= sent);
        Arc::clone(&room.view().desk.workshop)
    };
    let put = |place: &str, value: Value| Command::Set { place: format!("coCreator/{place}"), value };
    let workshop = Arc::clone(&room.view().desk.workshop);
    assert!(!workshop.card.own && workshop.card.text.len() > 500 && !workshop.preset.own && workshop.reveals);
    assert!(!workshop.analysis.own && workshop.analysis.text.starts_with("Before we go further"));
    assert!(workshop.side.is_none() && workshop.bench.is_none());

    let add = Edit::Add { name: Some("Shorter".into()), text: "Make it shorter.".into() };
    let workshop = send(&mut room, Command::CreatorCommands(add));
    assert_eq!((&*workshop.commands[0].name, room.view().desk.commands.len()), ("Shorter", 0), "the chat has its own");
    let workshop = send(&mut room, put("instructions", "Be brief.".into()));
    assert!(workshop.card.own && &*workshop.card.text == "Be brief.");
    let set = json!([{ "id": "a", "name": "Two", "cards": [MIRA], "fields": { "tags": false } }]);
    let workshop = send(&mut room, put("exampleSets", set));
    assert_eq!((&*workshop.sets[0].name, workshop.sets[0].parts.contains(&"tags")), ("Two", false));

    // They hold for every session that has none of its own, and what is written isn't shown meanwhile.
    send(&mut room, put("streaming", false.into()));
    room.sit(Sit::Card(Some(MIRA.into())));
    room.work(Work::Say("Hello.".into()));
    let mut asked = room.desk.provider.asked();
    assert!(asked.body["messages"][0]["content"].as_str().unwrap().contains("Be brief."));
    asked.say("Good evening.");
    assert!(room.session().live.as_ref().is_some_and(|live| live.text.is_empty()));
    asked.end("stop");
    assert_eq!(room.until(|session| session.live.is_none()).talk.len(), 2);
    send(&mut room, put("instructions", Value::Null));
    room.work(Work::Set { what: "instructions".into(), to: "Be long.".into() });
    room.work(Work::Say("Well?".into()));
    let asked = room.desk.provider.asked();
    assert!(asked.body["messages"][0]["content"].as_str().unwrap().contains("Be long."));
    asked.end("stop");
}

#[test]
fn a_preset_can_be_kept_only_to_learn_from() {
    let mut room = Room::new();
    room.sit(Sit::Preset(sample::LONG_EVENINGS.into()));
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let preset = r#"{"temperature":0.3,"prompts":[{"identifier":"main","name":"Main Prompt","content":"Brief."}]}"#;
    let file = write("Night Owl.json", preset);
    room.sit(Sit::Keep(file));
    assert_eq!(room.view().desk.workshop.kept[..], ["Night Owl"]);
    let session = room.until(|session| session.examples.picked.len() == 1);
    assert!(session.examples.picked[0].kept && session.examples.picked[0].tokens.is_some());
    assert!(!room.view().bench.names.iter().any(|name| name == "Night Owl"), "nobody writes with it");

    room.work(Work::Say("Learn from it.".into()));
    let mut asked = room.desk.provider.asked();
    assert!(asked.last("user").contains("read_reference reads: “Night Owl”."));
    asked.say("Yes.");
    asked.end("stop");
    room.until(|session| session.live.is_none());
    room.sit(Sit::Keep(write("Not one.json", "[1]")));
    assert!(room.view().desk.workshop.kept.len() == 1);

    // Nobody has to give it to the next session, and one of the library's own is there in all of them as well.
    let ids = |session: &Session| session.examples.picked.iter().map(|one| one.id.to_string()).collect::<Vec<_>>();
    std::fs::write(room.desk.root().join("presets/Short.json"), preset).unwrap();
    room.sit(Sit::Preset("Short".into()));
    assert_eq!(ids(&room.until(|session| session.file.as_deref() == Some("Short"))), ["Night Owl"]);
    room.sit(Sit::Learn(sample::LONG_EVENINGS.into(), true));
    room.until(|session| ids(session) == ["Night Owl", sample::LONG_EVENINGS]);
    room.work(Work::Say("Look around.".into()));
    let asked = room.desk.provider.asked();
    let reads = format!("read_reference reads: “Night Owl”, “{}”.", sample::LONG_EVENINGS);
    assert!(asked.body.to_string().contains(&reads));
    asked.end("stop");
    room.until(|session| session.live.is_none());
    room.sit(Sit::Preset(sample::LONG_EVENINGS.into()));
    room.until(|session| session.file.as_deref() == Some(sample::LONG_EVENINGS) && ids(session) == ["Night Owl"]);

    room.sit(Sit::Drop("Night Owl".into()));
    assert!(room.view().desk.workshop.kept.is_empty());
    room.until(|session| session.examples.picked.is_empty());
}
