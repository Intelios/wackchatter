//! A session of 3.x as one of ours.
//!
//! There, a person filed what the model wrote into a card piece by piece, and a preset kept a copy of
//! itself for every change. Here the conversation is what was said in it, and the draft goes in front
//! of it as it was at the end, so that a model that goes on with it knows how things stand.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde_json::{Map, Value, json};
use wackchatter_library::Older;
use wackchatter_story::card::Card;
use wackchatter_story::draft::{Change, Draft};
use wackchatter_story::js;
use wackchatter_story::preset::Preset;
use wackcore::Message;

use super::desk::{By, Edit, Entry, Given, VERSION, print};
use super::{Kind, words};
use crate::session::side::{Kept, Spoken};
use crate::workshop;

/// The fields of a card that hold one text each.
const TEXTS: [&str; 9] = [
    "name",
    "description",
    "personality",
    "scenario",
    "first_mes",
    "mes_example",
    "creator_notes",
    "system_prompt",
    "post_history_instructions",
];

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn moment(milliseconds: i64) -> Timestamp {
    Timestamp::from_millisecond(milliseconds).unwrap_or_default()
}

/// The card or preset in the library it is about.
pub fn file(older: &Older) -> Option<&str> {
    let columns: &[&str] = if older.preset {
        &["target_preset_id", "source_preset_id"]
    } else {
        &["target_avatar", "finished_avatar", "seed_avatar"]
    };
    columns.iter().find_map(|column| older.row.get(*column)?.as_str().filter(|file| !file.is_empty()))
}

/// The lines of its file. `there` is what the library has of the card or preset it is about.
pub fn entries(older: &Older, there: Option<&Draft>) -> Vec<Entry> {
    let kind = if older.preset { Kind::Preset } else { Kind::Card };
    let (created, modified) = (moment(older.created), moment(older.modified));
    let (base, steps) = if older.preset { preset(older) } else { card(older, there) };
    let mut draft = base.clone();
    let start = Entry::Start {
        version: VERSION,
        id: older.id.clone(),
        kind,
        draft: base,
        file: file(older).map(str::to_owned),
        at: created,
    };
    let mut entries = vec![start, Entry::Setup { own: String::new(), print: print(kind) }];
    entries.extend(settings(older).into_iter().map(|(what, to)| Entry::Set { what: what.into(), to }));
    for (what, changes) in steps.into_iter().filter(|(_, changes)| !changes.is_empty()) {
        changes.iter().for_each(|change| draft.make(change));
        let id = entries.iter().filter(|entry| matches!(entry, Entry::Edit(_))).count() as u32 + 1;
        entries.push(Entry::Edit(Edit { id, by: By::Person, what, changes, undoes: None, aside: false, at: created }));
    }
    let said = said(older);
    if !said.is_empty() {
        let text = words::opening(kind, &draft, &[], None);
        entries.push(Entry::Opening { text, references: Vec::new(), kept: 0, summary: None, usage: None });
        entries.extend(said);
    }
    match (file(older), there) {
        (Some(file), Some(there)) if draft.differences(there).is_empty() => {
            entries.push(Entry::Saved { file: file.into(), draft, names: BTreeMap::new(), at: modified });
        }
        (Some(_), None) => entries.push(Entry::Moved { file: None }),
        _ => {}
    }
    entries
}

type Steps = Vec<(String, Vec<Change>)>;

fn card(older: &Older, there: Option<&Draft>) -> (Draft, Steps) {
    let known = older.row.get("baseline").and_then(|baseline| Card::read(baseline.get("card")?.clone()).ok());
    let base = known.as_ref().map(Draft::of_card).or_else(|| there.cloned()).unwrap_or_default();
    let stash = older.row.get("stash").unwrap_or(&Value::Null);
    let mut draft = base.clone();
    let mut put = |place: &str, value: Value| {
        // Nothing is `null` here, and an empty text or list in a card.
        let nothing = value.as_str().is_some_and(str::is_empty) || value.as_array().is_some_and(Vec::is_empty);
        let change = draft.changing(place, if nothing { Value::Null } else { value });
        change.iter().for_each(|change| draft.make(change));
    };
    for place in TEXTS {
        let says = stash.get(place).map(|entry| text(entry, "text")).unwrap_or_default();
        // Without the card it began with, an empty field only says that nothing was written for it. A
        // card always has a name.
        if !says.is_empty() || (known.is_some() && place != "name") {
            put(place, says.into());
        }
    }
    let list = |key: &str| -> Vec<&str> {
        stash.get(key).and_then(Value::as_array).into_iter().flatten().map(|entry| text(entry, "text")).collect()
    };
    let (tags, greetings) = (list("tags"), list("alternate_greetings"));
    if !tags.is_empty() || known.is_some() {
        put("tags", tags.into());
    }
    if !greetings.is_empty() || known.is_some() {
        let only = Card::read(json!({ "data": { "name": "-", "alternate_greetings": greetings } }));
        let only = only.ok().map(|card| base.named_alike(&Draft::of_card(&card), &BTreeMap::new())).unwrap_or_default();
        let about = |place: &str| place == "greetings" || place.starts_with("greeting/");
        let changes = base.part(about).differences(&only.part(about));
        changes.iter().for_each(|change| draft.make(change));
    }
    let changes = base.differences(&draft);
    (base, vec![("What was written in WackChatter 3".to_owned(), changes)])
}

fn preset(older: &Older) -> (Draft, Steps) {
    let read = |row: &Value| Some(Draft::of_preset(&Preset::read(row.get("preset")?.clone())?));
    let mut drafts = older.drafts.iter().filter_map(|row| Some((text(row, "summary"), read(row)?)));
    let base = drafts.next().map(|(_, draft)| draft).unwrap_or_default();
    let mut before = base.clone();
    let steps = drafts.map(|(what, draft)| {
        let changes = before.differences(&draft);
        before = draft;
        let what = js::trim(what);
        (if what.is_empty() { "Changed in WackChatter 3" } else { what }.to_owned(), changes)
    });
    let steps = steps.collect();
    (base, steps)
}

/// What was set for this session alone.
fn settings(older: &Older) -> Vec<(&'static str, Value)> {
    let document = older.row.get("document").and_then(|document| document.get("settings"));
    let set = if older.preset { document } else { older.row.get("settings") };
    let set = set.and_then(Value::as_object).cloned().unwrap_or_default();
    let mut found = Vec::new();
    let assistant = set.get("assistant").and_then(|assistant| assistant.get("model"));
    if let Some(model) = set.get("model").or(assistant).filter(|model| model.is_object()) {
        found.push(("model", model.clone()));
    }
    match set.get("presetId") {
        Some(Value::String(preset)) => found.push(("preset", preset.as_str().into())),
        // It was to follow the chats, whatever the others do.
        Some(Value::Null) => found.push(("preset", false.into())),
        _ => {}
    }
    let own = match text_in(&set, "assistantInstructions") {
        Some(own) => Some(own.to_owned()),
        None => text_in(&set, "systemPrompt").and_then(workshop::from_3x),
    };
    found.extend(own.map(|own| ("instructions", own.into())));
    let examples = older.row.get("examples");
    if let Some(examples) = examples.filter(|all| all["cards"].as_array().is_some_and(|cards| !cards.is_empty())) {
        found.push(("examples", examples.clone()));
    }
    found
}

fn text_in<'a>(all: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    all.get(key).and_then(Value::as_str).filter(|text| !js::trim(text).is_empty())
}

/// What was said, without what went on between the model and its tools.
fn said(older: &Older) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut add = |yours: bool, says: String, given: Option<Given>, model: String, at: Timestamp| {
        if js::trim(&says).is_empty() && given.is_none() {
            return;
        }
        if yours {
            entries.push(Entry::Said { text: says, given, at });
        } else if let Some(Entry::Reply { message, .. }) = entries.last_mut() {
            // A model that called a tool in between spoke twice, and a provider takes no two in a row.
            *message = Message::assistant(format!("{}\n\n{says}", message.text()));
        } else {
            entries.push(Entry::Reply { message: Message::assistant(says), model, usage: None, unfinished: false, at });
        }
    };
    let created = moment(older.created);
    if older.preset {
        let messages =
            older.row.get("document").and_then(|document| document.get("messages")).and_then(Value::as_array);
        for message in messages.into_iter().flatten() {
            let at = message.get("created").and_then(Value::as_f64).map_or(created, |at| moment(at as i64));
            let says = text(message, "content").to_owned();
            match text(message, "role") {
                "user" => add(true, says, None, String::new(), at),
                "assistant" => {
                    let model = message.get("usage").map(|usage| text(usage, "model")).unwrap_or_default();
                    add(false, says, None, model.into(), at);
                }
                "report" => {
                    let reports = message.get("batch").and_then(|batch| batch.get("reports")).and_then(Value::as_array);
                    let one = message.get("report");
                    let reports: Vec<&Value> = reports.into_iter().flatten().chain(one).collect();
                    let note = message.get("batch").or(one).map(|report| text(report, "note")).unwrap_or_default();
                    let who = reports.first().map(|report| text(report, "characterName")).filter(|who| !who.is_empty());
                    let given = Given { who: who.unwrap_or("Somebody").into(), text: says };
                    add(true, note.into(), Some(given), String::new(), at);
                }
                _ => {}
            }
        }
    } else {
        for message in &older.said {
            let (says, info) = shown(message);
            let at = text(info, "send_date").parse().unwrap_or(created);
            let model = info.get("extra").map(|extra| text(extra, "model")).unwrap_or_default();
            let yours = message["is_user"].as_f64().is_some_and(|yours| yours != 0.0);
            add(yours, says.into(), None, model.into(), at);
        }
    }
    entries
}

/// The version of a message that was on screen, and what there is to know about it.
fn shown(message: &Value) -> (&str, &Value) {
    let at = message.get("swipe_id").and_then(Value::as_u64).unwrap_or_default() as usize;
    let one = |list: &str| message.get(list).and_then(|all| all.get(at).or_else(|| all.get(0)));
    (one("swipes").and_then(Value::as_str).unwrap_or_default(), one("swipe_info").unwrap_or(&Value::Null))
}

/// Its side chat, if there was one. `from` is how far the session has come by now.
pub fn side(older: &Older, from: usize) -> Option<Kept> {
    let side = older.row.get("side_chat").filter(|side| side.is_object())?;
    let snapshot = side.get("snapshot").unwrap_or(&Value::Null);
    let mut parts: Vec<String> =
        ["draftBlock", "exampleBlock"].iter().map(|part| text(snapshot, part).into()).collect();
    let messages = snapshot.get("messages").and_then(Value::as_array).into_iter().flatten();
    parts.extend(messages.map(|message| {
        let who = if text(message, "role") == "user" { "user" } else { "co-creator" };
        format!("<{who}>\n{}\n</{who}>", text(message, "content"))
    }));
    parts.retain(|part| !js::trim(part).is_empty());
    let messages = side.get("messages").and_then(Value::as_array).into_iter().flatten();
    let said = messages.filter_map(|message| {
        let (says, info) = shown(message);
        let model = info.get("extra").map(|extra| text(extra, "model")).filter(|model| !model.is_empty());
        let yours = message.get("is_user").and_then(Value::as_bool).unwrap_or_default();
        let spoken = Spoken { yours, text: says.into(), model: model.map(Into::into), cut: false };
        (!js::trim(says).is_empty()).then_some(spoken)
    });
    let said: Vec<Spoken> = said.collect();
    let taken = snapshot.get("capturedAt").and_then(Value::as_f64).map_or(older.modified, |at| at as i64);
    let background = format!("<background>\n{}\n</background>", parts.join("\n\n"));
    (!said.is_empty()).then(|| Kept { taken: moment(taken), from, background, said })
}

#[cfg(test)]
mod tests {
    use super::super::Desk;
    use super::*;

    fn open(older: &Older, there: Option<&Draft>) -> Desk {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("session.jsonl");
        let lines = entries(older, there).into_iter().map(|entry| serde_json::to_string(&entry).unwrap() + "\n");
        std::fs::write(&path, lines.collect::<String>()).unwrap();
        Desk::open(&path, Vec::new()).unwrap()
    }

    fn row(json: Value) -> Map<String, Value> {
        json.as_object().unwrap().clone()
    }

    fn swipe(yours: bool, at: usize, swipes: &[&str]) -> Value {
        let info = json!({ "send_date": "2026-08-01T10:00:00.000Z", "extra": { "model": "made/up" } });
        json!({ "is_user": i32::from(yours), "swipe_id": at, "swipes": swipes, "swipe_info": vec![info; swipes.len()] })
    }

    #[test]
    fn a_card_and_what_was_said_about_it_come_along() {
        let card = json!({ "data": { "name": "Hester", "description": "Old.", "scenario": "A mill.",
            "alternate_greetings": ["One.", "Two."] } });
        let older = Older {
            id: "a-1".into(),
            created: 1_000,
            modified: 2_000,
            row: row(json!({
                "baseline": { "card": card },
                "target_avatar": "Hester.png",
                "stash": {
                    "name": { "text": "Hester" }, "description": { "text": "New." },
                    "alternate_greetings": [{ "text": "Two." }, { "text": "Three." }], "tags": [{ "text": "mill" }]
                },
                "examples": { "cards": ["Mira.png"], "fields": { "tags": false } },
                "settings": { "model": { "connectionId": "c", "modelId": "m" }, "presetId": null },
                "side_chat": { "snapshot": { "capturedAt": 5, "draftBlock": "Hester", "messages": [{ "role": "user", "content": "Hi." }] },
                    "messages": [{ "is_user": true, "mes": "x", "swipe_id": 0, "swipes": ["A name?"], "swipe_info": [{}] }] }
            })),
            said: vec![swipe(true, 0, &["Older."]), swipe(false, 1, &["No.", "Yes."]), swipe(false, 0, &["Sure."])],
            ..Older::default()
        };
        let there = Draft::of_card(&Card::read(card).unwrap());
        let mut desk = open(&older, Some(&there));
        assert_eq!((desk.kind(), desk.file(), desk.base()), (Kind::Card, Some("Hester.png"), &there));
        let draft = desk.draft();
        assert_eq!((draft.text("description"), draft.text("scenario")), ("New.", ""), "one that was emptied is empty");
        let says: Vec<&str> = draft.list("greetings").iter().map(|id| draft.text(&format!("greeting/{id}"))).collect();
        assert_eq!((says, draft.list("tags")), (vec!["Two.", "Three."], vec!["mill"]));
        assert_eq!(desk.edits().len(), 1);
        let thread: Vec<String> = desk
            .thread()
            .filter_map(|(_, entry)| match entry {
                Entry::Said { text, .. } => Some(text.clone()),
                Entry::Reply { message, model, .. } => Some(format!("{model}: {}", message.text())),
                _ => None,
            })
            .collect();
        assert_eq!(thread, ["Older.", "made/up: Yes.\n\nSure."]);
        assert_eq!((desk.setting("preset"), desk.setting("model").is_some()), (Some(&json!(false)), true));

        // It goes on as if it had always been here, and the model knows how the card stands.
        desk.say("Go on.").unwrap();
        desk.brief().unwrap();
        let sent = desk.messages_sent();
        assert!(sent.contains("New.") && !sent.contains("A mill."), "{sent}");
        let undo = desk.undoable().unwrap();
        desk.undo(undo).unwrap();
        assert_eq!(desk.draft(), &there);

        let side = side(&older, 9).unwrap();
        assert_eq!((side.said.len(), side.from, side.background.contains("<user>\nHi.\n</user>")), (1, 9, true));
    }

    #[test]
    fn a_card_that_was_new_or_is_gone_comes_along_too() {
        let stash = json!({ "name": { "text": "Hester" }, "alternate_greetings": [], "tags": [] });
        let mut older = Older { id: "a".into(), row: row(json!({ "stash": stash })), ..Older::default() };
        let desk = open(&older, None);
        assert_eq!((desk.draft().text("name"), desk.file(), desk.had_file()), ("Hester", None, false));
        assert!(desk.base().text("name").is_empty() && desk.turns().is_empty());
        older.row.insert("finished_avatar".into(), "Hester.png".into());
        let desk = open(&older, None);
        assert_eq!((desk.file(), desk.had_file()), (None, true), "it is gone from the library");
    }

    #[test]
    fn a_preset_brings_every_step_and_its_tests_are_told() {
        let preset = |temperature: f64| json!({ "temperature": temperature, "prompts": [] });
        let step =
            |n: u32, temperature: f64| json!({ "revision": n, "summary": "Colder", "preset": preset(temperature) });
        let older = Older {
            id: "p".into(),
            preset: true,
            row: row(json!({
                "source_preset_id": "Night",
                "document": {
                    "settings": { "assistant": { "model": null }, "assistantInstructions": "Be brief." },
                    "messages": [
                        { "role": "user", "content": "Colder.", "created": 5 },
                        { "role": "assistant", "content": "", "toolCalls": [{}] },
                        { "role": "tool", "content": "ok" },
                        { "role": "assistant", "content": "Done.", "usage": { "model": "made/up" } },
                        { "role": "report", "content": "The reply was long.", "report": { "note": "Too long.", "characterName": "Mira" } }
                    ]
                }
            })),
            drafts: vec![step(0, 1.0), step(1, 0.5), step(2, 0.4)],
            ..Older::default()
        };
        let there = Draft::of_preset(&Preset::read(preset(0.4)).unwrap());
        let desk = open(&older, Some(&there));
        assert_eq!((desk.kind(), desk.edits().len(), desk.edits()[0].what.as_str()), (Kind::Preset, 2, "Colder"));
        assert_eq!(desk.base(), &there, "it was saved there");
        assert_eq!((desk.turns().len(), desk.given(1).unwrap().who.as_str()), (2, "Mira"));
        assert_eq!(desk.setting("instructions"), Some(&json!("Be brief.")));
    }
}
