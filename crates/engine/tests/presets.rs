//! Presets, from a change nobody has saved yet to the request it goes out with.

mod common;

use std::sync::Arc;

use common::Desk;
use serde_json::{Value, json};
use wackchatter_engine::inspect::Source;
use wackchatter_engine::{Act, Bench, Command, Tune, Weight};
use wackchatter_library::sample::{LAMP_ROOM, LONG_EVENINGS};
use wackchatter_story::draft::Part;
use wackchatter_story::preset::{Effort, Preset};

fn tune(desk: &Desk, tune: Tune) {
    desk.window.engine.send(Command::Preset(tune));
}

fn put(desk: &Desk, place: &str, value: impl Into<Value>) {
    tune(desk, Tune::Put { place: place.into(), value: value.into() });
}

fn until(desk: &mut Desk, ready: impl Fn(&Bench) -> bool) -> Arc<Bench> {
    Arc::clone(&desk.window.until(|view| ready(&view.bench)).bench)
}

fn weighed(desk: &mut Desk, ready: impl Fn(&Weight) -> bool) -> Arc<Weight> {
    until(desk, |bench| bench.weight.as_ref().is_some_and(|weight| ready(weight))).weight.clone().unwrap()
}

/// A preset as its file has it.
fn file(desk: &Desk, name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path(desk, name)).unwrap()).unwrap()
}

fn path(desk: &Desk, name: &str) -> std::path::PathBuf {
    desk.root().join("presets").join(format!("{name}.json"))
}

fn problem(desk: &mut Desk, part: &str) -> String {
    let view = desk.window.until(|view| view.problem.as_ref().is_some_and(|problem| problem.contains(part)));
    view.problem.as_deref().unwrap().to_owned()
}

/// Says something, and returns what was sent for it.
fn sent(desk: &mut Desk) -> Value {
    desk.window.act(Act::Say("Hello".into()));
    let mut asked = desk.provider.asked();
    let body = asked.body.clone();
    desk.window.until_chat(|chat| chat.live.is_some());
    asked.say("Hm.");
    asked.end("stop");
    desk.window.until_chat(|chat| chat.live.is_none());
    body
}

#[test]
fn a_change_counts_before_it_is_saved() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let before = file(&desk, LONG_EVENINGS);
    let bench = until(&mut desk, |bench| bench.name.is_some());
    assert_eq!((bench.name.as_deref(), bench.names.len(), bench.changes.count()), (Some(LONG_EVENINGS), 1, 0));

    put(&desk, "temperature", 0.35);
    put(&desk, "reasoning_effort", "high");
    put(&desk, "prompt/main/content", "Only ever write in rhyme.");
    let bench = until(&mut desk, |bench| bench.changes.count() == 3);
    assert_eq!(bench.changes.settings, ["temperature", "reasoning_effort"]);
    assert_eq!(bench.draft.prompt("main").unwrap().content, "Only ever write in rhyme.");
    assert_eq!(desk.window.view.desk.model.as_ref().unwrap().preset.0, Effort::High, "the picker says so too");
    let body = sent(&mut desk);
    assert_eq!((&body["temperature"], body.to_string().contains("in rhyme")), (&json!(0.35), true));
    assert_eq!(file(&desk, LONG_EVENINGS), before, "and nobody has saved it");

    tune(&desk, Tune::Back(Part::Setting("temperature".into())));
    until(&mut desk, |bench| bench.changes.count() == 2);
    tune(&desk, Tune::Save);
    let bench = until(&mut desk, |bench| bench.said.is_some());
    assert_eq!((bench.said.as_deref(), bench.changes.count()), (Some("Saved"), 0));
    let after = file(&desk, LONG_EVENINGS);
    assert_eq!((&after["reasoning_effort"], &after["temperature"]), (&json!("high"), &before["temperature"]));
    put(&desk, "top_p", 0.5);
    assert_eq!(until(&mut desk, |bench| bench.changes.count() == 1).said, None, "it isn't any more");
    tune(&desk, Tune::Revert);
    until(&mut desk, |bench| bench.changes.count() == 0);
    assert_eq!(file(&desk, LONG_EVENINGS), after);
}

#[test]
fn what_isnt_saved_is_still_there_the_next_day() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    tune(&desk, Tune::Add { id: "custom-1".into(), notes: false });
    put(&desk, "prompt/custom-1/content", "Mind the tide.");
    tune(&desk, Tune::Move { prompt: "custom-1".into(), to: 0 });
    until(&mut desk, |bench| bench.draft.list("prompts").first() == Some(&"custom-1"));
    desk.restart(LAMP_ROOM);
    let bench = until(&mut desk, |bench| bench.name.is_some());
    assert_eq!((&*bench.changes.prompts, bench.changes.moved), (&["custom-1".to_owned()][..], false));
    assert_eq!(bench.draft.prompts().next().unwrap().content, "Mind the tide.");
    assert!(sent(&mut desk).to_string().contains("Mind the tide."));

    // Somebody opened the file in an editor meanwhile.
    let mut theirs = file(&desk, LONG_EVENINGS);
    theirs["temperature"] = json!(0.2);
    std::fs::write(path(&desk, LONG_EVENINGS), theirs.to_string()).unwrap();
    tune(&desk, Tune::Save);
    let why = problem(&mut desk, "changed on the disk");
    assert!(why.ends_with("Look it over, then save it again."), "{why}");
    let bench = until(&mut desk, |bench| bench.draft.get("temperature") == &json!(0.2));
    assert_eq!(bench.changes.prompts, ["custom-1"], "both are there");
    assert!(!file(&desk, LONG_EVENINGS).to_string().contains("Mind the tide."));
    tune(&desk, Tune::Save);
    until(&mut desk, |bench| bench.said.is_some());
    let both = file(&desk, LONG_EVENINGS);
    assert_eq!((&both["temperature"], both.to_string().contains("Mind the tide.")), (&json!(0.2), true));
    desk.restart(LAMP_ROOM);
    assert_eq!(until(&mut desk, |bench| bench.name.is_some()).changes.count(), 0);
    assert!(!desk.root().join("unsaved.json").exists());

    // With nothing unsaved, whatever is in the file is what the next reply is asked for with.
    theirs["temperature"] = json!(0.9);
    std::fs::write(path(&desk, LONG_EVENINGS), theirs.to_string()).unwrap();
    assert_eq!(sent(&mut desk)["temperature"], json!(0.9));
}

#[test]
fn presets_come_and_go() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    put(&desk, "temperature", 0.11);
    tune(&desk, Tune::Pick("Another".into()));
    problem(&mut desk, "Save or revert");
    tune(&desk, Tune::Duplicate);
    let bench = until(&mut desk, |bench| bench.names.len() == 2 && bench.said.is_some());
    let copy = format!("{LONG_EVENINGS} (copy)");
    assert_eq!((bench.name.as_deref(), bench.changes.count()), (Some(&*copy), 0));
    assert_eq!(bench.said.as_deref(), Some(&*format!("Duplicated as “{copy}”")));
    assert_eq!(file(&desk, &copy)["temperature"], json!(0.11), "it has what wasn't saved");
    assert_ne!(file(&desk, LONG_EVENINGS)["temperature"], json!(0.11));

    tune(&desk, Tune::Rename("Short: Evenings".into()));
    let bench = until(&mut desk, |bench| bench.name.as_deref() == Some("Short Evenings"));
    assert_eq!(*bench.names, [LONG_EVENINGS.to_owned(), "Short Evenings".into()]);
    tune(&desk, Tune::Rename(LONG_EVENINGS.into()));
    problem(&mut desk, "There is a preset called “Long Evenings” already.");
    while desk.settings()["presetId"] != "Short Evenings" {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let exported = desk.folder.path().join("Mine.json");
    tune(&desk, Tune::Export(exported.clone()));
    until(&mut desk, |bench| bench.said.as_deref() == Some("Exported"));
    assert_eq!(std::fs::read(&exported).unwrap(), std::fs::read(path(&desk, "Short Evenings")).unwrap());
    tune(&desk, Tune::Import(exported));
    let bench = until(&mut desk, |bench| bench.name.as_deref() == Some("Mine"));
    assert_eq!((bench.names.len(), bench.said.as_deref()), (3, Some("Imported as “Mine”")));
    let card = desk.folder.path().join("card.json");
    std::fs::write(&card, r#"{ "data": { "name": "Mira" } }"#).unwrap();
    tune(&desk, Tune::Import(card));
    problem(&mut desk, "There is no chat preset in card.");

    for left in [2, 1] {
        tune(&desk, Tune::Delete);
        until(&mut desk, |bench| bench.names.len() == left);
    }
    tune(&desk, Tune::Delete);
    problem(&mut desk, "The last preset can't be deleted.");
    // The one a library was left with is used, whatever the settings say.
    std::fs::rename(path(&desk, "Short Evenings"), path(&desk, "Found")).unwrap();
    desk.restart(LAMP_ROOM);
    assert_eq!(until(&mut desk, |bench| bench.name.is_some()).name.as_deref(), Some("Found"));
    std::fs::remove_file(path(&desk, "Found")).unwrap();
    desk.restart(LAMP_ROOM);
    assert_eq!(until(&mut desk, |bench| bench.name.is_some()).name.as_deref(), Some("Default"));
    assert_eq!(std::fs::read_to_string(path(&desk, "Default")).unwrap(), Preset::default().to_json());
    assert_eq!(desk.window.view.chat.as_ref().unwrap().blocked, None);
}

#[test]
fn a_request_is_weighed_while_somebody_looks() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    put(&desk, "prompt/main/content", "{{charr}} is {{char}}.");
    assert_eq!(until(&mut desk, |bench| bench.changes.count() == 1).weight, None, "nobody looks");
    tune(&desk, Tune::Weigh(true));
    let weight = weighed(&mut desk, |weight| weight.chat);
    let sum: usize = weight.shares.iter().map(|share| share.tokens).sum();
    assert!(weight.total > sum && weight.total < sum + 400, "{} of {}", sum, weight.total);
    assert_eq!(weight.unknown, [("{{charr}}".to_owned(), "Main prompt".to_owned())]);
    let share = |source: Source| weight.shares.iter().filter(|share| share.source == source).count();
    assert!(share(Source::Card) > 0 && share(Source::You) == 1 && share(Source::History) == 1);
    assert_eq!(weight.shares.last().unwrap().source, Source::Preset, "what goes after the chat");

    // One that is switched off is still worth knowing about.
    let main = weight.prompts["main"];
    put(&desk, "prompt/main/on", false);
    let without = weighed(&mut desk, |weight| weight.unknown.is_empty());
    assert!(without.total < weight.total && without.prompts["main"] > 0 && without.prompts["main"] < main);

    let took = without.prompts["chatHistory"];
    sent(&mut desk);
    weighed(&mut desk, |weight| weight.prompts["chatHistory"] > took);
    desk.window.engine.send(Command::CloseChat);
    let alone = weighed(&mut desk, |weight| !weight.chat);
    assert!(alone.shares.iter().all(|share| share.source == Source::Preset) && alone.total > 1000);
}
