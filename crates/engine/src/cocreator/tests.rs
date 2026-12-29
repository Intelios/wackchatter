use std::sync::Mutex;

use jiff::Zoned;
use serde_json::{Value, json};
use tempfile::TempDir;
use wackchatter_library::Connection;
use wackchatter_story::card::Card;
use wackcore::catalog::Listing;
use wackcore::providers::testing::{ScriptedProvider, Step, call, say};
use wackcore::{Block, Response, Role, Usage};

use super::*;

use crate::model::{Level, Own};

const OPENROUTER: &str = "https://openrouter.ai/api/v1";

fn wren() -> Draft {
    let card = json!({ "spec": "chara_card_v2", "data": {
        "name": "Wren",
        "description": "Wren keeps the lamp at Farrow Point. She’s thirty-four, and tired.\n\nThe stairs creak at night.",
        "scenario": "The lamp has gone out.",
        "first_mes": "“You’re late,” she says.",
        "alternate_greetings": ["The harbour is empty.", "Rain on the glass."],
        "tags": ["sea", "slow burn"],
    }});
    Draft::of_card(&Card::read(card).unwrap())
}

fn preset() -> Draft {
    let prompt = |id: &str, name: &str, content: &str| json!({ "identifier": id, "name": name, "role": "system", "content": content });
    let raw = json!({
        "temperature": 0.9,
        "prompts": [
            prompt("main", "Main Prompt", "Write {{char}}'s next reply. Be vivid."),
            prompt("a1", "✒️ Style", "Short sentences. No similes."),
            prompt("a2", "Notes", "One."),
            prompt("a3", "Notes", "Two."),
        ],
        "prompt_order": [{ "character_id": 100001, "order": [
            { "identifier": "main", "enabled": true }, { "identifier": "a1", "enabled": true },
            { "identifier": "a2", "enabled": false }, { "identifier": "a3", "enabled": true },
            { "identifier": "chatHistory", "enabled": true },
        ]}],
    });
    Draft::of_preset(&Preset::read(raw).unwrap())
}

fn desk(kind: Kind, draft: Draft) -> (TempDir, Desk) {
    let folder = tempfile::tempdir().unwrap();
    let desk = Desk::create(&folder.path().join("session.jsonl"), kind, None, draft, CARD, Vec::new()).unwrap();
    (folder, desk)
}

/// One where the model has been shown the draft.
fn begun(kind: Kind, draft: Draft) -> (TempDir, Desk) {
    let (folder, mut desk) = desk(kind, draft);
    desk.say("Hello.").unwrap();
    (folder, desk)
}

fn reopened(folder: &TempDir) -> Desk {
    Desk::open(&folder.path().join("session.jsonl"), Vec::new()).unwrap()
}

/// Has the model call a tool. What it is told, and whether that was a failure.
fn act(desk: &mut Desk, tool: &str, input: Value) -> (String, bool) {
    let (_, failed) = desk.run("call", tool, &input).unwrap();
    let Some(Entry::Answer { text, .. }) = desk.entries().last() else { panic!() };
    (text.clone(), failed)
}

fn done(desk: &mut Desk, tool: &str, input: Value) -> String {
    let (told, failed) = act(desk, tool, input);
    assert!(!failed, "{told}");
    told
}

fn refused(desk: &mut Desk, tool: &str, input: Value) -> String {
    let before = desk.draft().clone();
    let (told, failed) = act(desk, tool, input);
    assert!(failed && *desk.draft() == before, "{told}");
    told
}

#[test]
fn part_of_a_field_is_changed_by_quoting_it() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let told = done(
        &mut desk,
        "edit_field",
        json!({ "field": "description", "old_text": "and tired", "new_text": "and wide awake" }),
    );
    assert_eq!(told, "Edit 1: description changed.");
    assert!(
        desk.draft()
            .text("description")
            .starts_with("Wren keeps the lamp at Farrow Point. She’s thirty-four, and wide awake.\n\n")
    );

    // As other apps' tools have it, with straight quotes, a namespace, and the line break escaped twice.
    let input = json!({ "field": "description", "old_string": "She's thirty-four, and wide awake.\\n\\nThe stairs", "new_string": "She is thirty-four.\\n\\nThe steps" });
    done(&mut desk, "functions.edit_field", input);
    assert_eq!(
        desk.draft().text("description"),
        "Wren keeps the lamp at Farrow Point. She is thirty-four.\n\nThe steps creak at night."
    );

    let miss = refused(
        &mut desk,
        "edit_field",
        json!({ "field": "description", "old_text": "Wren tends the lamp at Farrow Point.", "new_text": "x" }),
    );
    assert!(miss.contains("nearest passage") && miss.contains("\nWren keeps the lamp at Farrow Point.\n"), "{miss}");
    let miss = refused(&mut desk, "edit_field", json!({ "field": "personality", "old_text": "x", "new_text": "y" }));
    assert!(miss.contains("personality is empty"), "{miss}");
    done(&mut desk, "edit_field", json!({ "field": "personality", "old_text": "", "new_text": "Dry." }));
    assert_eq!(desk.draft().text("personality"), "Dry.", "nothing in place of nothing is a way to write it");
    let miss =
        refused(&mut desk, "edit_field", json!({ "field": "scenario", "old_text": "You’re late", "new_text": "y" }));
    assert!(miss.contains("They are in greeting 1, the first message."), "{miss}");
    let miss = refused(&mut desk, "edit_field", json!({ "field": "description", "old_text": "e", "new_text": "y" }));
    assert!(miss.contains(" times, so nothing was changed"), "{miss}");

    let input = json!({ "field": "scenario", "edits": [{ "old_text": "The lamp", "new_text": "Her lamp" }, { "old_text": "gone out", "new_text": "died" }] });
    done(&mut desk, "edit_field", input);
    assert_eq!(desk.draft().text("scenario"), "Her lamp has died.");
}

#[test]
fn an_edit_finds_its_own_field() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let told = done(&mut desk, "edit_field", json!({ "old_text": "and tired", "new_text": "and awake" }));
    assert_eq!(told, "Edit 1: description changed.");
    let told = done(&mut desk, "edit_field", json!({ "number": 3, "old_text": "glass", "new_text": "roof" }));
    assert_eq!(told, "Edit 2: greeting 3 changed.");

    let input = json!({ "field": "greeting", "old_text": "Rain", "new_text": "Hail" });
    assert_eq!(done(&mut desk, "edit_field", input), "Edit 3: greeting 3 changed.");
    let input = json!({ "field": "alternate_greeting", "old_text": "lamp", "new_text": "light" });
    let miss = refused(&mut desk, "edit_field", input);
    assert_eq!(miss, "Nothing like these words is in any greeting, so nothing was changed.");

    let lamp = json!({ "old_text": "lamp", "new_text": "light" });
    let several = refused(&mut desk, "edit_field", lamp);
    assert!(several.starts_with("These words are in description and scenario, so nothing was changed."), "{several}");
    let miss = refused(&mut desk, "edit_field", json!({ "old_text": "The harbour is quite empty", "new_text": "x" }));
    assert!(miss.contains("nearest passage is in greeting 2:\n<text>\nThe harbour is empty.\n"), "{miss}");
    let miss = refused(&mut desk, "edit_field", json!({ "old_text": "a dragon asleep", "new_text": "x" }));
    assert_eq!(miss, "Nothing like these words is in the card, so nothing was changed.");
    let miss = refused(&mut desk, "write_field", json!({ "text": "Dry." }));
    assert!(miss.contains("“field” was left out"), "{miss}");

    // A new name is one edit, which one undo takes back.
    let before = desk.draft().clone();
    let told = done(&mut desk, "edit_field", json!({ "old_text": "Wren", "new_text": "Merrin", "everywhere": true }));
    assert_eq!(told, "Edit 4: name and description changed.");
    assert_eq!(desk.draft().text("name"), "Merrin");
    desk.undo(4).unwrap();
    assert_eq!(*desk.draft(), before);
    done(&mut desk, "edit_field", json!({ "field": "scenario", "old_text": "The lamp", "new_text": "Wren’s lamp" }));
    let told = done(&mut desk, "edit_field", json!({ "old_text": "Wren", "new_text": "Merrin", "everywhere": true }));
    assert_eq!(told, "Edit 7: name, description and scenario changed.");
}

#[test]
fn a_whole_field_is_written() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    done(&mut desk, "write_field", json!({ "field": "personality", "text": "\nDry.\\n\\nPatient.\n" }));
    assert_eq!(
        desk.draft().text("personality"),
        "Dry.\\n\\nPatient.",
        "there is a real line break, so these are meant"
    );
    done(&mut desk, "write_field", json!({ "field": "Personality", "content": "Dry.\\n\\nPatient." }));
    assert_eq!(desk.draft().text("personality"), "Dry.\n\nPatient.");
    let same = done(&mut desk, "write_field", json!({ "field": "personality", "text": "Dry.\n\nPatient." }));
    assert!(same.contains("already"), "{same}");
    done(&mut desk, "write_field", json!({ "field": "personality", "text": "" }));
    assert!(desk.draft().get("personality").is_null());
    done(&mut desk, "write_field", json!({ "field": "first_mes", "text": "Hello." }));
    assert_eq!(desk.draft().text("first_mes"), "Hello.");

    done(&mut desk, "write_field", json!({ "field": "tags", "text": "sea, Storms, #storms, sea" }));
    assert_eq!(desk.draft().list("tags"), ["sea", "Storms"]);
    done(&mut desk, "edit_field", json!({ "field": "tags", "old_text": "Storms", "new_text": "Storms, slow burn" }));
    assert_eq!(desk.draft().list("tags"), ["sea", "Storms", "slow burn"]);
    done(&mut desk, "write_field", json!({ "field": "tags", "text": "- one, two\n- three" }));
    assert_eq!(done(&mut desk, "read_field", json!({ "field": "tags" })), "one, two\nthree");

    let wrong = refused(&mut desk, "write_field", json!({ "field": "backstory", "text": "x" }));
    assert!(wrong.contains("description, personality"), "{wrong}");
    let wrong = refused(&mut desk, "write_field", json!({ "field": "scenario" }));
    assert_eq!(wrong, "The argument “text” was left out, so nothing was done. Make the call again with it.");
    let wrong = refused(&mut desk, "write_field", json!("{\"field\": \"scen"));
    assert!(wrong.contains("couldn't be read as JSON"), "{wrong}");
    let wrong = refused(&mut desk, "save_card", json!({}));
    assert!(wrong.contains("There is no tool called save_card") && wrong.contains("write_field"), "{wrong}");
}

#[test]
fn greetings_are_numbered_as_the_person_sees_them() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let texts = |desk: &Desk| -> Vec<String> {
        let draft = desk.draft();
        draft.list("greetings").iter().map(|id| draft.text(&format!("greeting/{id}")).to_owned()).collect()
    };
    // What a chat begins with is the first, and the others follow from 2, as on the page.
    let told = done(&mut desk, "write_field", json!({ "field": "greeting", "text": "Fog." }));
    assert_eq!(told, "Edit 1: greeting 4 added.");
    let told = done(&mut desk, "move_greeting", json!({ "number": 4, "to": "2" }));
    assert!(told.starts_with("Edit 2: The greetings are now: 1 “"), "{told}");
    assert!(told.ends_with(", 2 “Fog.”, 3 “The harbour is empty.”, 4 “Rain on the glass.”."), "{told}");
    done(&mut desk, "edit_field", json!({ "field": "greeting", "number": 2, "old_text": "Fog", "new_text": "Snow" }));
    let told = done(&mut desk, "remove_greeting", json!({ "number": 3 }));
    assert!(told.ends_with("2 “Snow.”, 3 “Rain on the glass.”."), "{told}");
    assert_eq!(texts(&desk), ["Snow.", "Rain on the glass."]);

    // Undone in another order than they were made.
    desk.undo(2).unwrap();
    assert_eq!(texts(&desk), ["Rain on the glass.", "Snow."]);
    desk.undo(4).unwrap();
    assert_eq!(
        texts(&desk),
        ["Rain on the glass.", "Snow.", "The harbour is empty."],
        "behind the one it stood behind"
    );
    desk.undo(1).unwrap_err();
    desk.undo(3).unwrap();
    desk.undo(1).unwrap();
    assert_eq!(texts(&desk), ["Rain on the glass.", "The harbour is empty."]);

    let which = refused(&mut desk, "read_field", json!({ "field": "greeting" }));
    assert_eq!(which, "The card has 3 greetings, and greeting 1 is the first message. Say which with number.");
    let input = json!({ "field": "greeting", "old_text": "s", "new_text": "x" });
    let which = refused(&mut desk, "edit_field", input);
    assert!(which.contains("are in greeting 1, the first message, greeting 2 and greeting 3,"), "{which}");
    assert!(which.contains("Say which number, or set everywhere"), "{which}");
    let none = refused(&mut desk, "remove_greeting", json!({ "number": 7 }));
    assert!(none.contains("There is no greeting 7"), "{none}");
}

#[test]
fn the_first_message_is_a_greeting_like_the_others() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let all = |desk: &Desk| -> Vec<String> {
        let draft = desk.draft();
        let places = draft.list("greetings").into_iter().map(|id| format!("greeting/{id}"));
        std::iter::once("first_mes".to_owned()).chain(places).map(|place| draft.text(&place).to_owned()).collect()
    };
    let (late, harbour, rain) = ("“You’re late,” she says.", "The harbour is empty.", "Rain on the glass.");
    done(&mut desk, "move_greeting", json!({ "number": 3, "to": 1 }));
    assert_eq!(all(&desk), [rain, late, harbour]);
    done(&mut desk, "move_greeting", json!({ "number": 1, "to": 3 }));
    assert_eq!(all(&desk), [late, harbour, rain]);
    desk.undo(2).unwrap();
    desk.undo(1).unwrap();
    assert_eq!(all(&desk), [late, harbour, rain]);

    let kept = refused(&mut desk, "remove_greeting", json!({ "number": 1 }));
    assert!(kept.starts_with("Greeting 1 is the first message, and a card always has one."), "{kept}");
    // A model that calls it what the format does means the same one, and never writes over it by the way.
    let told = done(&mut desk, "write_field", json!({ "field": "first_message", "text": "“Oh.”" }));
    assert_eq!(
        (told.as_str(), desk.draft().text("first_mes")),
        ("Edit 5: greeting 1, the first message written.", "“Oh.”")
    );
    let wrong = refused(&mut desk, "write_field", json!({ "field": "alternate_greeting", "number": 1, "text": "x" }));
    assert_eq!(wrong, "Greeting 1 is the first message. The others are counted from 2.");
    done(&mut desk, "write_field", json!({ "field": "greeting", "number": 1, "text": "“Well.”" }));
    assert_eq!(all(&desk), ["“Well.”", harbour, rain]);

    // On a new card, the first one that is written is the one a chat begins with.
    let (_folder, mut desk) = begun(Kind::Card, Draft::default());
    done(&mut desk, "write_field", json!({ "field": "greeting", "text": "Hello." }));
    done(&mut desk, "write_field", json!({ "field": "greeting", "text": "Good evening." }));
    assert_eq!(all(&desk), ["Hello.", "Good evening."]);
}

#[test]
fn a_cards_changelog_is_written_the_newest_on_top() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let none = refused(&mut desk, "remove_update", json!({ "number": 1 }));
    assert_eq!(none, "The card has no updates yet. write_update adds one.");
    let told = done(&mut desk, "write_update", json!({ "label": "1.1", "text": "She has a dog." }));
    assert_eq!(told, "Edit 1: update 1 added, on top of the others.");
    done(&mut desk, "write_update", json!({ "text": "Two new greetings.\n" }));
    let seen = |desk: &Desk| -> Vec<(String, String)> {
        desk.draft().updates().map(|update| (update.label.to_owned(), update.text.to_owned())).collect()
    };
    let now = seen(&desk);
    assert_eq!((now[0].1.as_str(), now[1].0.as_str(), now.len()), ("Two new greetings.", "1.1", 2));
    assert!(now[0].0.contains(&Zoned::now().year().to_string()), "it has today's date: {}", now[0].0);

    done(
        &mut desk,
        "edit_field",
        json!({ "field": "update", "number": 2, "old_text": "a dog", "new_text": "two dogs" }),
    );
    done(&mut desk, "write_update", json!({ "number": 1, "label": "1.2" }));
    assert_eq!(seen(&desk), [("1.2".into(), "Two new greetings.".into()), ("1.1".into(), "She has two dogs.".into())]);
    let shown = done(&mut desk, "read_field", json!({}));
    assert!(shown.contains("<update number=\"1\" label=\"1.2\">\nTwo new greetings.\n</update>"), "{shown}");
    done(&mut desk, "write_field", json!({ "field": "version", "text": "1.2" }));
    done(&mut desk, "remove_update", json!({ "number": 2 }));
    assert_eq!((seen(&desk).len(), desk.draft().text("character_version")), (1, "1.2"));
    desk.undo(6).unwrap();
    assert_eq!(seen(&desk).len(), 2);

    // What somebody types there is news to it.
    let change =
        desk.draft().changing("creator", "Sam").into_iter().chain(desk.draft().changing("updates", json!(["new-1"])));
    let change: Vec<_> = change.collect();
    desk.change("Updates", change).unwrap();
    desk.say("Go on.").unwrap();
    let heard = desk.now.messages.last().unwrap().text();
    assert!(heard.contains("They are now:\n<update number=\"1\" label=\"1.1\">"), "{heard}");
}

#[test]
fn a_session_from_before_learns_what_a_card_has_and_how_greetings_are_counted() {
    let (folder, mut desk) = begun(Kind::Card, wren());
    assert!(desk.is_whole());
    desk.reply(Message::assistant("Hello."), "m", None, false).unwrap();
    drop(desk);
    let path = folder.path().join("session.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replacen("\"version\":2", "\"version\":1", 1)).unwrap();

    let mut desk = reopened(&folder);
    assert!(!desk.is_whole());
    let card = json!({ "spec": "chara_card_v2", "data": {
        "name": "Somebody else", "creator": "Sam", "updates": [{ "label": "1.1", "text": "A dog." }],
    }});
    desk.grow(&Draft::of_card(&Card::read(card).unwrap())).unwrap();
    assert_eq!((desk.draft().text("name"), desk.draft().text("creator")), ("Wren", "Sam"));
    assert_eq!(desk.draft(), desk.base(), "nothing of it is a change");
    assert!(desk.undoable().is_none());
    desk.say("Go on.").unwrap();
    let heard = desk.now.messages.last().unwrap().text();
    assert!(heard.contains("what was alternate greeting 1 up to here is greeting 2"), "{heard}");
    assert!(
        heard.contains("<update number=\"1\" label=\"1.1\">\nA dog.\n</update>") && !heard.contains("The user changed")
    );
    desk.reply(Message::assistant("Yes."), "m", None, false).unwrap();

    // Once is enough, also when it is opened again.
    let mut desk = reopened(&folder);
    assert!(desk.is_whole());
    desk.say("And now?").unwrap();
    assert!(!desk.now.messages.last().unwrap().text().contains("The app was updated"));
}

#[test]
fn the_cards_own_lorebook_is_written_entry_by_entry() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let none = refused(&mut desk, "remove_entry", json!({ "entry": "The wreck" }));
    assert_eq!(none, "The card has no lorebook entries yet. write_entry adds one.");
    let keyless = refused(&mut desk, "write_entry", json!({ "entry": "The wreck", "text": "Off the point." }));
    assert!(keyless.contains("“keys” was left out"), "{keyless}");
    let told = done(
        &mut desk,
        "write_entry",
        json!({ "entry": "The wreck", "keys": ["wreck", " Marigold", "Wreck", ""], "text": "Wren found the Marigold.\n" }),
    );
    assert_eq!(told, "Edit 1: lorebook entry “The wreck” added.");
    let entry = desk.draft().entries().next().unwrap();
    assert_eq!((entry.keys, entry.text), (vec!["wreck", "Marigold"], "Wren found the Marigold."));
    done(
        &mut desk,
        "write_entry",
        json!({ "name": "The stairs", "keys": "stairs, /nine(ty|teen)/i", "content": "Ninety." }),
    );
    let told = done(&mut desk, "write_entry", json!({ "entry": "the wreck", "keys": ["wreck"], "always": true }));
    assert_eq!(told, "Edit 3: lorebook entry “The wreck” changed: its keys and it always goes in.");
    assert_eq!(desk.draft().entries().next().unwrap().text, "Wren found the Marigold.");

    // The words are found in entries as well, and a new name reaches their names and keys.
    let told = done(&mut desk, "edit_field", json!({ "old_text": "Ninety", "new_text": "Ninety-one" }));
    assert_eq!(told, "Edit 4: lorebook entry “The stairs” changed.");
    let input = json!({ "field": "lorebook_entry", "old_text": "Marigold", "new_text": "Mary" });
    assert_eq!(done(&mut desk, "edit_field", input), "Edit 5: lorebook entry “The wreck” changed.");
    done(
        &mut desk,
        "write_entry",
        json!({ "entry": "The wreck", "new_name": "Wren’s wreck", "keys": ["wreck", "Wren"] }),
    );
    let told = done(&mut desk, "edit_field", json!({ "old_text": "Wren", "new_text": "Merrin", "everywhere": true }));
    assert_eq!(told, "Edit 7: name, description and lorebook entry “Wren’s wreck” changed.");
    let entry = desk.draft().entries().next().unwrap();
    assert_eq!(
        (entry.name, entry.keys, entry.text),
        ("Merrin’s wreck", vec!["wreck", "Merrin"], "Merrin found the Mary.")
    );

    let read = done(&mut desk, "read_field", json!({ "entry": "The stairs" }));
    assert_eq!(read, "Ninety-one.");
    let missing = refused(&mut desk, "write_entry", json!({ "entry": "The stair", "always": true }));
    assert!(missing.contains("There are “Merrin’s wreck” and “The stairs”. A new one needs its text."), "{missing}");
    let whole = done(&mut desk, "read_field", json!({}));
    assert!(whole.contains("<lorebook_entry name=\"Merrin’s wreck\" keys=\"wreck, Merrin\" always>\n"), "{whole}");
    let told = done(&mut desk, "remove_entry", json!({ "entry": "The stairs" }));
    assert_eq!(told, "Edit 8: lorebook entry “The stairs” removed.");
    assert_eq!((desk.draft().list("entries").len(), desk.draft().under("entry/new-2/").len()), (1, 0));
    desk.undo(8).unwrap();
    assert_eq!(desk.draft().entries().nth(1).unwrap().keys, ["stairs", "/nine(ty|teen)/i"]);

    // Two of one name go by their numbers.
    desk.change("a name", vec![desk.draft().changing("entry/new-2/name", "Merrin’s wreck").unwrap()]).unwrap();
    let which = refused(&mut desk, "write_entry", json!({ "entry": "Merrin’s wreck", "on": false }));
    assert!(which.contains("“Merrin’s wreck” (id new-1) and “Merrin’s wreck” (id new-2)"), "{which}");
    done(&mut desk, "write_entry", json!({ "entry": "“Merrin’s wreck” (id new-2)", "on": false }));
    assert!(desk.draft().entry("new-2").off);
}

#[test]
fn what_others_do_to_an_entry_is_news() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    done(
        &mut desk,
        "write_entry",
        json!({ "entry": "The wreck", "keys": ["wreck"], "text": "Off the point. It is rusty." }),
    );
    let change = |desk: &mut Desk, place: &str, value: Value| {
        desk.change(place, vec![desk.draft().changing(place, value).unwrap()]).unwrap();
    };
    change(&mut desk, "entry/new-1/text", json!("Off the point. It is green."));
    let late = refused(&mut desk, "write_entry", json!({ "entry": "The wreck", "text": "Sunk." }));
    assert!(late.starts_with("The user has just changed something there"), "{late}");
    assert!(late.contains("this wasn't done: lorebook entry “The wreck”."), "{late}");
    change(&mut desk, "entry/new-1/keys", json!(["wreck", "hull"]));
    change(&mut desk, "entry/own/text", json!("Loud."));
    change(&mut desk, "entries", json!(["new-1", "own"]));
    desk.say("There.").unwrap();
    let heard = desk.messages_sent().replace("\\n", "\n").replace("\\\"", "\"");
    assert!(heard.contains("“The wreck”.\nWas: It is rusty.\nNow: It is green."), "{heard}");
    assert!(heard.contains("It is now <lorebook_entry name=\"The wreck\" keys=\"wreck, hull\">."), "{heard}");
    let new = "The user added a lorebook entry:\n<lorebook_entry name=\"New entry\" keys=\"\">\nLoud.";
    assert!(heard.contains(new), "{heard}");
    change(&mut desk, "entries", json!(["own"]));
    desk.say("There.").unwrap();
    assert!(desk.messages_sent().contains("The user took out lorebook entry “The wreck”."));
}

#[test]
fn a_block_goes_by_its_name() {
    let (_folder, mut desk) = begun(Kind::Preset, preset());
    done(&mut desk, "edit_block", json!({ "block": "style", "old_text": "No similes.", "new_text": "Few similes." }));
    assert_eq!(desk.draft().text("prompt/a1/content"), "Short sentences. Few similes.");
    let told = done(
        &mut desk,
        "add_block",
        json!({ "name": "Pacing", "text": "Slow down.", "after": "Main Prompt", "depth": 2 }),
    );
    assert_eq!(told, "Edit 2: “Pacing” added after “Main Prompt”.");
    let new = desk.draft().list("prompts")[1].to_owned();
    assert!(new.starts_with("custom-") && desk.draft().get(&format!("prompt/{new}/depth")) == &json!(2));
    let again = refused(&mut desk, "add_block", json!({ "name": "Pacing", "text": "x" }));
    assert!(again.contains("already"), "{again}");

    let told = done(&mut desk, "set_block", json!({ "block": "Pacing", "on": "false", "depth": -1, "role": "User" }));
    assert_eq!(told, "Edit 3: “Pacing” changed: role user, switched off, back in the list.");
    let told = done(&mut desk, "move_block", json!({ "block": "Pacing", "before": "Main Prompt" }));
    assert_eq!(told, "Edit 4: “Pacing” is now before “Main Prompt”.");
    assert_eq!(desk.draft().list("prompts")[..3], [&*new, "main", "a1"]);

    let several = refused(&mut desk, "write_block", json!({ "block": "Notes", "text": "x" }));
    assert!(several.contains("“Notes” (id a2), “Notes” (id a3)"), "{several}");
    done(&mut desk, "write_block", json!({ "block": "Notes (id a3)", "text": "Three." }));
    done(&mut desk, "remove_block", json!({ "block": "a2" }));
    assert_eq!(desk.draft().text("prompt/a3/content"), "Three.");
    assert!(desk.draft().under("prompt/a2/").is_empty());

    let filled = refused(&mut desk, "write_block", json!({ "block": "Chat History", "text": "x" }));
    assert!(filled.contains("filled in by the app"), "{filled}");
    let built_in = refused(&mut desk, "remove_block", json!({ "block": "Main Prompt" }));
    assert!(built_in.contains("set_block can switch it off"), "{built_in}");
    let missing = refused(&mut desk, "edit_block", json!({ "block": "Tone", "old_text": "a", "new_text": "b" }));
    assert!(missing.contains("There is no block called “Tone”") && missing.contains("“✒️ Style”"), "{missing}");
    let last = refused(&mut desk, "set_block", json!({ "block": "Style", "final": true }));
    assert!(last.contains("Only Main Prompt"), "{last}");

    // The person sees a preset that SillyTavern can read.
    desk.undo(6).unwrap();
    assert_eq!(desk.draft().text("prompt/a2/content"), "One.");
}

/// Beside nothing else a name says which block is meant. It is a new one only where that is plain.
#[test]
fn a_block_keeps_its_name_when_a_model_finds_it_by_that() {
    let (_folder, mut desk) = begun(Kind::Preset, preset());
    let named = |desk: &Desk| desk.draft().text("prompt/a1/name").to_owned();
    let told = done(&mut desk, "set_block", json!({ "name": "style", "on": false }));
    assert_eq!((told.as_str(), &*named(&desk)), ("Edit 1: “✒️ Style” changed: switched off.", "✒️ Style"));
    done(&mut desk, "set_block", json!({ "name": "a1", "on": true }));
    assert_eq!(named(&desk), "✒️ Style");
    // All of a block, as SillyTavern has them.
    let whole = json!({ "identifier": "a1", "name": "Style", "role": "system", "injection_depth": 2, "injection_order": 90, "forbid_overrides": false });
    let told = done(&mut desk, "set_block", whole);
    assert_eq!(told, "Edit 3: “✒️ Style” changed: in the chat at depth 2, order 90.");

    done(&mut desk, "set_block", json!({ "block": "Style", "new_name": "Style" }));
    assert_eq!(named(&desk), "Style", "without its picture, as it was asked");
    // What the tool called it before, which older sessions are full of.
    done(&mut desk, "set_block", json!({ "block": "Style", "name": "Voice" }));
    assert_eq!(named(&desk), "Voice");
}

/// A model that hears nothing was wrong believes that it is done.
#[test]
fn a_model_hears_of_everything_a_tool_has_no_use_for() {
    let (_folder, mut desk) = begun(Kind::Preset, preset());
    let told = refused(&mut desk, "set_block", json!({ "block": "Style", "insertion_depth": 2, "sticky": true }));
    assert!(told.contains("“insertion_depth” and “sticky”"), "{told}");
    assert!(told.contains("It takes block, new_name, role, on, depth, order, only and final."), "{told}");
    let told = refused(&mut desk, "set_block", json!({ "block": "Style" }));
    assert!(told.contains("Nothing says what to change about “✒️ Style”"), "{told}");
    let told = refused(&mut desk, "set_block", json!({ "block": "Style", "on": "sometimes" }));
    assert_eq!(told, "“on” has to be true or false, so nothing was done.");
    let told = refused(&mut desk, "set_block", json!({ "block": "Style", "depth": "top", "on": false }));
    assert_eq!(told, "“depth” has to be a whole number, so nothing was done.");
    // Nothing there is nothing said, and not the end of the chat.
    let told = done(&mut desk, "set_block", json!({ "block": "Style", "depth": "", "on": false, "position": 1 }));
    assert!(told.starts_with("Edit 1: “✒️ Style” changed: switched off. “position” is no argument"), "{told}");
    let same = done(&mut desk, "set_block", json!({ "block": "Style", "on": false }));
    assert!(same.contains("like that already"), "{same}");

    let (_folder, mut desk) = begun(Kind::Card, wren());
    done(&mut desk, "write_entry", json!({ "entry": "The wreck", "keys": ["wreck"], "text": "Off the point." }));
    let told = done(&mut desk, "write_entry", json!({ "entry": "The wreck", "constant": true }));
    assert_eq!(told, "Edit 2: lorebook entry “The wreck” changed: it always goes in.");
    let told = refused(&mut desk, "write_entry", json!({ "entry": "The wreck", "disable": true }));
    assert!(told.contains("“disable” is no argument of write_entry"), "{told}");
    assert!(told.contains("It takes entry, keys, text, always, on and new_name."), "{told}");
    refused(&mut desk, "write_entry", json!({ "entry": "The wreck" }));
    let told = done(&mut desk, "write_entry", json!({ "entry": "The wreck", "name": "The hulk" }));
    assert_eq!(told, "Edit 3: lorebook entry “The wreck” changed: its name.");
}

#[test]
fn settings_take_what_the_panel_does() {
    let (_folder, mut desk) = begun(Kind::Preset, preset());
    assert_eq!(
        done(&mut desk, "change_setting", json!({ "setting": "temperature", "value": 0.7 })),
        "Edit 1: temperature is now 0.7."
    );
    done(&mut desk, "change_setting", json!({ "setting": "max_context", "value": "32000" }));
    done(&mut desk, "change_setting", json!({ "setting": "squash_system_messages", "value": "True" }));
    done(&mut desk, "change_setting", json!({ "setting": "reasoning_effort", "value": "High" }));
    done(&mut desk, "change_setting", json!({ "setting": "continue_postfix", "value": "\n\n" }));
    let draft = desk.draft();
    let now = ["openai_max_context", "squash_system_messages", "reasoning_effort", "continue_postfix"]
        .map(|key| draft.get(key).clone());
    assert_eq!(now, [json!(32000), json!(true), json!("high"), json!("\n\n")]);
    let wrong = refused(&mut desk, "change_setting", json!({ "setting": "temperature", "value": "3" }));
    assert_eq!(wrong, "temperature takes a number from 0 to 2.");
    // Nor can a cap on replies be set, as there is no such thing here.
    for setting in ["custom_url", "openai_max_tokens", "max_tokens"] {
        let wrong = refused(&mut desk, "change_setting", json!({ "setting": setting, "value": 300 }));
        assert!(wrong.contains("isn't a setting you can change"), "{wrong}");
    }
}

#[test]
fn a_test_waits_for_the_person() {
    let (_folder, mut desk) = begun(Kind::Preset, preset());
    let told = done(&mut desk, "propose_test", json!({ "message": " Hello? ", "restart": true, "why": "Length." }));
    assert!(told.contains("The user decides"), "{told}");
    let Some(Entry::Answer { test: Some(test), edit: None, .. }) = desk.entries().last() else { panic!() };
    assert_eq!(*test, Test { message: "Hello?".into(), restart: true, why: "Length.".into() });
}

#[test]
fn references_are_read_and_never_changed() {
    let (_folder, mut desk) = desk(Kind::Preset, Draft::of_preset(&Preset::default()));
    let none = refused(&mut desk, "read_reference", json!({ "preset": "Nova" }));
    assert!(none.contains("There are no reference presets"), "{none}");
    desk.refer(vec![Reference { name: "Nova 2".into(), draft: preset() }]);
    desk.say("Look at Nova.").unwrap();
    assert!(desk.messages_sent().contains("read_reference reads: “Nova 2”."));
    let outline = done(&mut desk, "read_reference", json!({ "preset": "nova2" }));
    assert!(outline.contains("<block name=\"✒️ Style\" on role=\"system\">28 characters</block>"), "{outline}");
    assert!(
        outline.contains("<block name=\"Notes\" id=\"a2\" off") && outline.contains("temperature: 0.9\n"),
        "{outline}"
    );
    let block = done(&mut desk, "read_reference", json!({ "preset": "Nova 2", "block": "Style" }));
    assert_eq!(block, "<block name=\"✒️ Style\" on role=\"system\">\nShort sentences. No similes.\n</block>");
}

#[test]
fn example_cards_are_shown_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let example = |name: &str, description: String| {
        let card = Card::read(json!({ "data": { "name": name, "description": description } })).unwrap();
        Reference { name: name.into(), draft: Draft::of_card(&card) }
    };
    let (small, large) = (example("Nyx", "Sharp.".into()), example("Atlas", "long ".repeat(9_000)));
    let picked = vec![small.clone(), large.clone()];
    let mut desk = Desk::create(&folder.path().join("session.jsonl"), Kind::Card, None, wren(), CARD, picked).unwrap();
    desk.say("Hello.").unwrap();
    let opening = desk.now.messages[0].text();
    assert!(opening.contains("<example_card name=\"Nyx\">\n<field name=\"name\">\nNyx\n</field>"), "{opening}");
    assert!(opening.contains(&"long ".repeat(9_000)), "whole, however long it is");

    desk.refer(vec![large, example("Marrow", "Old.".into())]);
    let note = note(&mut desk);
    assert!(
        note.starts_with("The user picked these example cards to learn from:\n<example_card name=\"Marrow\">"),
        "{note}"
    );
    assert!(note.ends_with("The user put “Nyx” away, so don't learn from it any more."), "{note}");

    // One is shown again when there is something else to see in it, and only then.
    let sent = desk.messages_sent();
    desk.refer(vec![example("Marrow", "Older.".into()), example("Atlas", "long ".repeat(9_000))]);
    desk.brief().unwrap();
    let note = desk.messages_sent()[sent.len()..].to_owned();
    assert!(note.contains("Older.") && !note.contains("Atlas") && !note.contains("put"), "{note}");
}

/// Has the model say something and call this, as one reply, and then say something more.
fn replies(desk: &mut Desk, says: &str, tool: &str, input: Value) {
    let call = Message {
        role: Role::Assistant,
        content: vec![Block::Text { text: says.into() }, tool_use(tool, input.clone())],
    };
    desk.reply(call, "m", None, false).unwrap();
    desk.run("call", tool, &input).unwrap();
    desk.reply(Message::assistant(format!("{says} Done.")), "m", None, false).unwrap();
}

fn tool_use(tool: &str, input: Value) -> Block {
    let block = json!({ "type": "tool_use", "id": "call", "name": tool, "input": input });
    serde_json::from_value(block).unwrap()
}

fn scenario(old: &str, new: &str) -> Value {
    json!({ "field": "scenario", "old_text": old, "new_text": new })
}

/// What the model has been told and said, in one text.
fn heard(desk: &Desk) -> String {
    desk.messages_sent().replace("\\n", "\n").replace("\\\"", "\"")
}

#[test]
fn going_back_takes_the_models_edits_along_and_leaves_yours() {
    let (folder, mut desk) = desk(Kind::Card, wren());
    desk.say("Warmer.").unwrap();
    replies(&mut desk, "One.", "edit_field", scenario("gone out", "died"));
    let first = heard(&desk);
    desk.say("And her voice?").unwrap();
    replies(&mut desk, "Two.", "write_field", json!({ "field": "personality", "text": "Dry." }));
    desk.change("tags", vec![desk.draft().changing("tags", json!(["sea"])).unwrap()]).unwrap();
    desk.say("Good.").unwrap();
    replies(&mut desk, "Three.", "edit_field", scenario("died", "failed"));

    assert_eq!(desk.back(1), Ok(0));
    assert_eq!((desk.draft().text("scenario"), desk.draft().text("personality")), ("The lamp has died.", ""));
    assert_eq!(desk.draft().list("tags"), ["sea"], "that was by hand");
    assert_eq!((desk.turns().len(), heard(&desk)), (1, first.clone()), "to the letter what was sent before");
    desk.say("Say more of the storm.").unwrap();
    let now = heard(&desk);
    assert!(now.contains("The user changed the tags. They are now: sea"), "{now}");
    assert!(!now.contains("undid") && !now.contains("personality\">") && !now.contains("voice?"), "{now}");
    assert_eq!(reopened(&folder).now, desk.now);

    // From the very beginning, where the card is shown again as it is.
    desk.back(0).unwrap();
    assert!(desk.now.messages.is_empty() && desk.draft().text("scenario") == "The lamp has gone out.");
    desk.say("Colder.").unwrap();
    assert!(heard(&desk).contains("<field name=\"tags\">\nsea\n") && !heard(&desk).contains("The user changed"));
    assert_eq!(reopened(&folder).now, desk.now);
}

#[test]
fn a_reply_has_takes_and_the_card_goes_with_the_one_that_counts() {
    let (folder, mut desk) = desk(Kind::Card, wren());
    desk.say("Warmer.").unwrap();
    let asked = heard(&desk);
    replies(&mut desk, "One.", "edit_field", scenario("gone out", "died"));
    done(&mut desk, "write_field", json!({ "field": "personality", "text": "Dry." }));
    let one = (heard(&desk), desk.draft().clone());
    desk.undo(2).unwrap();
    assert_eq!(desk.again(), Ok(0));
    assert_eq!((heard(&desk), desk.draft()), (asked.clone(), &wren()));
    assert_eq!((desk.turns()[0].takes(), desk.turns()[0].shown), (2, 1));
    replies(&mut desk, "Two.", "edit_field", scenario("gone out", "failed"));
    let two = (heard(&desk), desk.draft().clone());
    assert!(two.0.starts_with(&asked[..asked.len() - 10]) && !two.0.contains("One."), "{}", two.0);

    desk.show_take(0).unwrap();
    assert_eq!((heard(&desk), desk.draft().text("scenario")), (one.0, "The lamp has died."));
    assert_eq!(desk.draft().text("personality"), "", "somebody undid that one");
    assert_eq!((desk.undoable(), desk.redoable()), (Some(1), None), "what a take undid isn't yours to redo");
    desk.redo_all(&[1, 2]).unwrap();
    assert_eq!(*desk.draft(), one.1);
    assert_eq!(desk.show_take(0), Ok(0));
    assert_eq!(desk.show_take(5), Ok(0));
    desk.show_take(1).unwrap();
    assert_eq!((heard(&desk), desk.draft()), (two.0, &two.1));
    assert_eq!(reopened(&folder).now, desk.now);

    // Words that somebody wrote over meanwhile stay as they wrote them.
    desk.change("scenario", vec![desk.draft().changing("scenario", "The lamp has burst.").unwrap()]).unwrap();
    assert_eq!(desk.again(), Ok(1));
    assert_eq!(desk.draft().text("scenario"), "The lamp has burst.");
    // A third one, and the next thing that is said settles it.
    replies(&mut desk, "Three.", "write_field", json!({ "field": "personality", "text": "Kind." }));
    desk.say("Good.").unwrap();
    assert!(heard(&desk).contains("It says now:\n<text>\nThe lamp has burst.\n"), "{}", heard(&desk));
    assert_eq!((desk.turns()[0].takes(), desk.turns()[0].shown, desk.turns()[1].takes()), (3, 2, 1));
}

#[test]
fn undo_goes_back_step_by_step_and_forth_again() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    done(&mut desk, "edit_field", scenario("gone out", "died"));
    desk.change("name", vec![desk.draft().changing("name", "Wrenna").unwrap()]).unwrap();
    done(&mut desk, "edit_field", scenario("died", "failed"));
    let last = desk.draft().clone();
    for (edit, scenario, name) in
        [(3, "The lamp has died.", "Wrenna"), (2, "The lamp has died.", "Wren"), (1, "The lamp has gone out.", "Wren")]
    {
        assert_eq!(desk.undoable(), Some(edit));
        desk.undo(edit).unwrap();
        assert_eq!((desk.draft().text("scenario"), desk.draft().text("name")), (scenario, name));
    }
    assert_eq!(desk.undoable(), None);
    while let Some(undo) = desk.redoable() {
        desk.undo(undo).unwrap();
    }
    assert_eq!((desk.draft(), desk.undoable()), (&last, Some(3)));
    desk.undo(3).unwrap();
    desk.change("name", vec![desk.draft().changing("name", "Wren").unwrap()]).unwrap();
    assert_eq!(desk.redoable(), None, "something else was changed since");
}

#[test]
fn either_of_two_new_things_can_be_undone() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let before = desk.draft().clone();
    done(&mut desk, "write_entry", json!({ "entry": "The lamp", "keys": ["lamp"], "text": "Older than the point." }));
    done(&mut desk, "write_entry", json!({ "entry": "The dog", "keys": ["dog"], "text": "Afraid of gulls." }));
    done(&mut desk, "write_field", json!({ "field": "greeting", "text": "Fog." }));
    done(&mut desk, "write_field", json!({ "field": "greeting", "text": "Rain." }));
    desk.undo(1).unwrap();
    desk.undo(3).unwrap();
    let entries: Vec<_> = desk.draft().entries().map(|entry| entry.label().to_owned()).collect();
    assert_eq!(entries, ["The dog"]);
    let says = |id: &str| desk.draft().text(&format!("greeting/{id}")).to_owned();
    let greetings: Vec<_> = desk.draft().list("greetings").into_iter().map(says).collect();
    assert_eq!(greetings, ["The harbour is empty.", "Rain on the glass.", "Rain."]);
    desk.undo(2).unwrap();
    desk.undo(4).unwrap();
    assert!(before.differences(desk.draft()).is_empty());
}

#[test]
fn a_replys_marks_say_what_would_stand_there_without_it() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    done(&mut desk, "edit_field", scenario("gone out", "died"));
    done(&mut desk, "edit_field", scenario("The lamp", "Her lamp"));
    done(&mut desk, "write_field", json!({ "field": "personality", "text": "Dry." }));
    let marks = desk.marks();
    let mark = |place: &str, before: Value, edits: &[u32], undone: &[u32]| Mark {
        place: place.into(),
        before,
        edits: edits.into(),
        undone: undone.into(),
    };
    let first = mark("scenario", json!("The lamp has gone out."), &[1, 2], &[]);
    assert_eq!(marks, [first, mark("personality", Value::Null, &[3], &[])]);
    // Both at once, or neither.
    desk.change("scenario", vec![desk.draft().changing("scenario", "Her lamp has burst.").unwrap()]).unwrap();
    let before = desk.draft().clone();
    assert_eq!(desk.undo_all(&[1, 2]), Err("Something newer changed the same words. Undo that first.".into()));
    assert_eq!(*desk.draft(), before);
    desk.undo(4).unwrap();
    desk.undo_all(&[1, 2]).unwrap();
    assert_eq!(desk.draft().text("scenario"), "The lamp has gone out.");
    assert_eq!(desk.marks()[0], mark("scenario", json!("The lamp has gone out."), &[1, 2], &[1, 2]));
    desk.say("Good.").unwrap();
    assert!(desk.marks().is_empty(), "that is settled");
}

#[test]
fn a_session_knows_its_file_and_what_was_set() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("session.jsonl");
    let mut desk = Desk::create(&path, Kind::Card, Some("Wren.png"), wren(), CARD, Vec::new()).unwrap();
    assert_eq!((desk.file(), desk.base()), (Some("Wren.png"), &wren()));
    desk.say("Warmer.").unwrap();
    done(&mut desk, "edit_field", scenario("gone out", "died"));
    let draft = desk.draft().clone();
    desk.saved("Wren1.png", draft.clone(), [("3".to_owned(), "new-1".to_owned())].into()).unwrap();
    desk.set("model", json!({ "model": "m" })).unwrap();
    desk.set("examples", json!(["a"])).unwrap();
    desk.set("examples", Value::Null).unwrap();
    let lines = desk.entries().len();
    desk.set("examples", Value::Null).unwrap();
    assert_eq!(desk.entries().len(), lines, "nothing new");
    let mut again = reopened(&folder);
    assert_eq!((again.file(), again.base(), again.names().len()), (Some("Wren1.png"), &draft, 1));
    assert_eq!((again.setting("model"), again.setting("examples")), (Some(&json!({ "model": "m" })), None));
    again.moved(None).unwrap();
    assert_eq!((again.file(), reopened(&folder).file()), (None, None));
}

#[test]
fn a_card_is_shown_field_by_field() {
    let shown = card::show(&wren());
    assert!(
        shown.starts_with("<field name=\"name\">\nWren\n</field>\n<field name=\"description\">\nWren keeps"),
        "{shown}"
    );
    assert!(shown.contains("<field name=\"greeting\" number=\"3\">\nRain on the glass.\n</field>"));
    assert!(shown.contains("<field name=\"tags\">\nsea, slow burn\n</field>"));
    assert!(
        shown.ends_with(
            "Empty: personality, example_dialogue, creator_notes, system_prompt, post_history_instructions, lorebook_entry, update, creator, version, nickname, source."
        ),
        "{shown}"
    );
}

/// What the model is told of the person's part, one note for each time it writes.
fn note(desk: &mut Desk) -> String {
    let before = desk.entries().len();
    desk.brief().unwrap();
    match &desk.entries()[before..] {
        [] => String::new(),
        [Entry::Note { text, .. }] => {
            text.trim_start_matches("<app-note>\n").trim_end_matches("\n</app-note>").to_owned()
        }
        other => panic!("{other:?}"),
    }
}

fn by_hand(desk: &mut Desk, place: &str, value: impl Into<Value>) {
    let change = desk.draft().changing(place, value);
    desk.change(place, change.into_iter().collect()).unwrap();
}

#[test]
fn the_model_is_told_what_others_did_and_nothing_of_its_own() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    assert_eq!(note(&mut desk), "", "it was just shown everything");

    done(&mut desk, "edit_field", json!({ "field": "description", "old_text": "and tired", "new_text": "and awake" }));
    assert_eq!(note(&mut desk), "");
    let now = desk.draft().text("description").replace("Farrow Point", "Gull Point");
    by_hand(&mut desk, "description", now);
    assert_eq!(
        note(&mut desk),
        "The user changed description.\nWas: Wren keeps the lamp at Farrow Point.\nNow: Wren keeps the lamp at Gull Point."
    );
    assert_eq!(note(&mut desk), "", "once is enough");

    desk.undo(1).unwrap();
    assert_eq!(note(&mut desk), "The user undid your edit 1 (description).");
    assert!(desk.is_undone(1));
    // Taking back the undo brings the edit back.
    desk.undo(3).unwrap();
    assert!(!desk.is_undone(1) && desk.draft().text("description").contains("and awake"));
    assert_eq!(note(&mut desk), "The user brought your edit 1 back (description).");
    desk.undo(1).unwrap();
    assert!(desk.undo(1).unwrap_err().contains("undone already"));
    by_hand(&mut desk, "scenario", Value::Null);
    by_hand(&mut desk, "personality", "Dry.");
    by_hand(&mut desk, "tags", json!(["sea"]));
    assert_eq!(
        note(&mut desk),
        "The user undid your edit 1 (description).\nThe user wrote personality. It says now:\n<text>\nDry.\n</text>\n\
         The user emptied scenario.\nThe user changed the tags. They are now: sea"
    );

    // Something done and undone again is no news.
    by_hand(&mut desk, "scenario", "Night.");
    by_hand(&mut desk, "scenario", Value::Null);
    assert_eq!(note(&mut desk), "");
}

#[test]
fn the_model_is_told_what_became_of_the_blocks() {
    let (_folder, mut desk) = begun(Kind::Preset, preset());
    by_hand(&mut desk, "prompt/a1/on", false);
    by_hand(&mut desk, "prompt/a1/name", "Voice");
    by_hand(&mut desk, "prompt/a3/depth", 1);
    by_hand(&mut desk, "temperature", 1);
    let mut order: Vec<String> = desk.draft().list("prompts").into_iter().map(str::to_owned).collect();
    order.swap(0, 1);
    order.retain(|id| id != "a2");
    by_hand(&mut desk, "prompts", order);
    let note = note(&mut desk);
    let lines: Vec<&str> = note.lines().collect();
    assert_eq!(lines[0], "The user removed “Notes” (id a2).");
    assert_eq!(lines[1], "The user renamed “✒️ Style” to “Voice”.");
    assert_eq!(
        lines[2],
        "The user changed how “Voice” is set up. It is now <block name=\"Voice\" off role=\"system\">."
    );
    assert_eq!(
        lines[3],
        "The user changed how “Notes” is set up. It is now <block name=\"Notes\" on role=\"system\" depth=\"1\">."
    );
    assert!(
        lines[4]
            .starts_with("The user moved blocks. The order is now: “Voice”, “Main Prompt”, “Notes”, “Chat History”"),
        "{note}"
    );
    assert_eq!(lines[5], "The user changed temperature from 0.9 to 1.");
}

#[test]
fn nothing_the_person_just_wrote_is_written_over() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    by_hand(&mut desk, "scenario", "The lamp burns blue.");
    let told = refused(&mut desk, "write_field", json!({ "field": "scenario", "text": "Dawn." }));
    assert!(told.contains("just changed something there, so this wasn't done: scenario."), "{told}");
    // Words it quotes are found in what is there now, or shown to it.
    let told = refused(
        &mut desk,
        "edit_field",
        json!({ "field": "scenario", "old_text": "The lamp has gone out.", "new_text": "Dawn." }),
    );
    assert!(told.contains("Nothing like") || told.contains("The lamp burns blue."), "{told}");
    assert!(note(&mut desk).contains("The lamp burns blue."));
    done(&mut desk, "write_field", json!({ "field": "scenario", "text": "Dawn." }));
}

/// The person can go on while a model writes, so what it calls the second may be another one by the
/// time it is done.
#[test]
fn a_number_means_what_the_model_was_shown_under_it() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let texts = |desk: &Desk| -> Vec<String> {
        let draft = desk.draft();
        let places = draft.list("greetings").into_iter().map(|id| format!("greeting/{id}"));
        std::iter::once("first_mes".to_owned()).chain(places).map(|place| draft.text(&place).to_owned()).collect()
    };
    let swap = |desk: &mut Desk, list: &str| {
        let mut order: Vec<String> = desk.draft().list(list).into_iter().map(str::to_owned).collect();
        order.reverse();
        by_hand(desk, list, order);
    };
    let late = "“You’re late,” she says.";
    swap(&mut desk, "greetings");
    assert_eq!(texts(&desk), [late, "Rain on the glass.", "The harbour is empty."]);
    let told = done(&mut desk, "write_field", json!({ "field": "greeting", "number": 2, "text": "A full harbour." }));
    assert!(told.starts_with("Edit 2: greeting 3 written. The user has moved"), "{told}");
    assert_eq!(texts(&desk), [late, "Rain on the glass.", "A full harbour."]);
    let edit = json!({ "field": "greeting", "number": 3, "old_text": "glass", "new_text": "roof" });
    done(&mut desk, "edit_field", edit);
    assert_eq!(texts(&desk)[1], "Rain on the roof.");
    let told = refused(&mut desk, "move_greeting", json!({ "number": 2, "to": 3 }));
    assert!(told.starts_with("The user has just changed the greetings"), "{told}");
    // Another one is the last, however many there are by now.
    by_hand(&mut desk, "greeting/own", "Mine.");
    by_hand(&mut desk, "greetings", json!(["2", "1", "own"]));
    done(&mut desk, "write_field", json!({ "field": "greeting", "number": 4, "text": "Fog." }));
    assert_eq!(texts(&desk)[3..], ["Mine.", "Fog."]);
    done(&mut desk, "remove_greeting", json!({ "number": 3 }));
    assert_eq!(texts(&desk), [late, "A full harbour.", "Mine.", "Fog."]);
    let fog = desk.draft().list("greetings").pop().unwrap().to_owned();
    by_hand(&mut desk, "greetings", json!(["own", fog]));
    let told = refused(&mut desk, "write_field", json!({ "field": "greeting", "number": 2, "text": "Late." }));
    assert!(told.starts_with("The user has just taken out greeting 2"), "{told}");

    // The first message has no name of its own, so another one can come to stand where it did.
    let (_folder, mut desk) = begun(Kind::Card, wren());
    by_hand(&mut desk, "first_mes", "The harbour is empty.");
    by_hand(&mut desk, "greeting/1", late);
    for (tool, input) in [
        ("write_field", json!({ "field": "greeting", "number": 2, "text": "A full harbour." })),
        ("write_field", json!({ "field": "first_message", "text": "“Oh.”" })),
        ("remove_greeting", json!({ "number": 2 })),
        ("move_greeting", json!({ "number": 2, "to": 3 })),
    ] {
        let told = refused(&mut desk, tool, input);
        assert!(told.starts_with("The user has just changed"), "{told}");
    }

    // The newest update is the first, so one more on top gives every other another number.
    done(&mut desk, "write_update", json!({ "label": "1.0", "text": "She is here." }));
    let id = desk.draft().list("updates")[0].to_owned();
    by_hand(&mut desk, "update/own/text", "Mine.");
    by_hand(&mut desk, "updates", json!(["own", id]));
    done(&mut desk, "write_update", json!({ "number": 1, "label": "1.1" }));
    let labels: Vec<_> = desk.draft().updates().map(|update| (update.label, update.text)).collect();
    assert_eq!(labels, [("", "Mine."), ("1.1", "She is here.")]);
    done(&mut desk, "remove_update", json!({ "number": 1 }));
    assert_eq!(desk.draft().list("updates"), ["own"]);
}

#[test]
fn a_letter_that_was_on_its_way_undoes_nothing_the_model_wrote() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let dog = json!({ "field": "scenario", "old_text": "gone out.", "new_text": "gone out. A dog barks." });
    desk.type_into("scenario", json!("The old lamp has gone out.")).unwrap();
    done(&mut desk, "edit_field", dog);
    assert_eq!(desk.draft().text("scenario"), "The old lamp has gone out. A dog barks.");
    desk.type_into("scenario", json!("The older lamp has gone out.")).unwrap();
    assert_eq!(desk.typed_draft().text("scenario"), "The older lamp has gone out. A dog barks.");
    desk.type_into("scenario", json!("The oldest lamp has gone out. A dog barks.")).unwrap();
    assert_eq!(desk.typed_draft().text("scenario"), "The oldest lamp has gone out. A dog barks.");
    desk.settle_typing().unwrap();
    // Each of them did something of its own, and can be taken back alone.
    desk.undo(2).unwrap();
    assert_eq!(desk.draft().text("scenario"), "The oldest lamp has gone out.");
    assert_eq!(
        desk.edits().iter().map(|edit| edit.by).collect::<Vec<_>>(),
        [By::Person, By::Model, By::Person, By::Person]
    );
}

#[test]
fn nothing_the_person_just_changed_is_taken_out_or_set_back() {
    let late = |told: String| assert!(told.starts_with("The user has just changed something there"), "{told}");
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let entry = |name: &str| json!({ "entry": name, "keys": ["wreck"], "text": "Off the point." });
    done(&mut desk, "write_entry", entry("The wreck"));
    done(&mut desk, "write_entry", entry("The mill"));
    by_hand(&mut desk, "entry/new-1/text", "Mine.");
    late(refused(&mut desk, "remove_entry", json!({ "entry": "The wreck" })));
    by_hand(&mut desk, "entry/new-2/keys", json!(["mill", "sails"]));
    late(refused(&mut desk, "write_entry", json!({ "entry": "The mill", "keys": ["mill"] })));
    done(&mut desk, "write_entry", json!({ "entry": "The mill", "always": true }));
    by_hand(&mut desk, "greeting/1", "Mine too.");
    late(refused(&mut desk, "remove_greeting", json!({ "number": 2 })));
    // Once it has heard of that, it knows what it does.
    note(&mut desk);
    done(&mut desk, "remove_entry", json!({ "entry": "The wreck" }));
    done(&mut desk, "remove_greeting", json!({ "number": 2 }));

    let (_folder, mut desk) = begun(Kind::Preset, preset());
    by_hand(&mut desk, "prompt/a1/content", "Mine.");
    late(refused(&mut desk, "remove_block", json!({ "block": "Style" })));
    by_hand(&mut desk, "prompt/a1/on", false);
    late(refused(&mut desk, "set_block", json!({ "block": "Style", "on": true })));
    done(&mut desk, "set_block", json!({ "block": "Style", "role": "user" }));
    by_hand(&mut desk, "temperature", 1.2);
    late(refused(&mut desk, "change_setting", json!({ "setting": "temperature", "value": "0.4" })));
    note(&mut desk);
    done(&mut desk, "change_setting", json!({ "setting": "temperature", "value": "0.4" }));
    done(&mut desk, "remove_block", json!({ "block": "Style" }));
}

fn connection() -> Connection {
    Connection::read(&json!({ "id": "c", "name": "Test", "provider": "openrouter", "baseUrl": OPENROUTER })).unwrap()
}

fn claude() -> Model {
    Model::new(&connection(), None, "anthropic/claude-opus-5.6").unwrap()
}

fn writer<'a>(model: &'a Model, provider: &'a ScriptedProvider) -> Writer<'a> {
    Writer { model, provider, effort: Effort::Auto, sampling: None }
}

impl Desk {
    /// The whole conversation in one string.
    pub(super) fn messages_sent(&self) -> String {
        let model = claude();
        let provider = ScriptedProvider::default();
        let sent = self.asking(&writer(&model, &provider));
        sent.request.messages.iter().map(|message| format!("{message:?}\n")).collect()
    }
}

/// Runs a script to its end, and gives what was seen of it.
async fn play(desk: &Mutex<Desk>, steps: Vec<Step>) -> (Result<Ending>, Vec<Event>, ScriptedProvider) {
    let (model, provider) = (claude(), ScriptedProvider::new(steps));
    let seen = Mutex::new(Vec::new());
    let tell = |event| lock(&seen).push(event);
    let ending = run(desk, &writer(&model, &provider), &CancellationToken::new(), &tell).await;
    let mut seen = std::mem::take(&mut *lock(&seen));
    // Every request that goes off comes back.
    let count = |is: fn(&Event) -> bool| seen.iter().filter(|event| is(event)).count();
    let (asked, came) =
        (count(|event| matches!(event, Event::Asked(_))), count(|event| matches!(event, Event::Came { .. })));
    assert_eq!((asked, came), (provider.requests().len(), asked));
    seen.retain(|event| !matches!(event, Event::Asked(_) | Event::Came { .. }));
    (ending, seen, provider)
}

fn texts(message: &Message) -> Vec<String> {
    message
        .content
        .iter()
        .map(|block| match block {
            Block::Text { text } => text.clone(),
            Block::ToolUse { name, .. } => format!("[{name}]"),
            Block::ToolResult { content, is_error, .. } => format!("{}{content}", if *is_error { "! " } else { "= " }),
            other => format!("{other:?}"),
        })
        .collect()
}

#[tokio::test]
async fn a_turn_ends_when_there_is_nothing_left_to_do() {
    let (folder, mut desk) = desk(Kind::Card, wren());
    desk.say("She should be older.").unwrap();
    let desk = Mutex::new(desk);
    let edit = json!({ "field": "description", "old_text": "thirty-four", "new_text": "fifty" });
    let wrong = json!({ "field": "description", "old_text": "seventy", "new_text": "fifty" });
    let (ending, seen, provider) =
        play(&desk, vec![call(&[("a", "edit_field", edit), ("b", "edit_field", wrong)]), say("She is fifty now.")])
            .await;
    assert_eq!(ending, Ok(Ending::Done));
    let ran: Vec<_> = seen.iter().filter(|event| matches!(event, Event::Ran { .. })).cloned().collect();
    assert_eq!(
        ran,
        [
            Event::Ran { call: "a".into(), edit: Some(1), failed: false },
            Event::Ran { call: "b".into(), edit: None, failed: true }
        ]
    );

    let requests = provider.requests();
    let last = &requests[1].messages;
    assert_eq!(last.len(), 3);
    assert!(texts(&last[0])[0].ends_with("</app-note>\n\nShe should be older."));
    assert_eq!(texts(&last[1]), ["[edit_field]", "[edit_field]"]);
    let answers = texts(&last[2]);
    assert!(answers[0] == "= Edit 1: description changed." && answers[1].starts_with("! "), "{answers:?}");
    assert_eq!(requests[1].messages[..1], requests[0].messages, "a request is the one before it and something more");
    assert_eq!((&requests[0].system, &requests[0].tools), (&requests[1].system, &requests[1].tools));

    let mut desk = desk.into_inner().unwrap();
    assert!(desk.draft().text("description").contains("She’s fifty"));
    desk.say("Good.").unwrap();
    assert_eq!(texts(desk.now.messages.last().unwrap()), ["Good."]);
    same_when_reopened(&folder, &desk);
}

/// A session that is opened again would send the same request and know the same things.
fn same_when_reopened(folder: &TempDir, desk: &Desk) {
    let again = reopened(folder);
    let (model, provider) = (claude(), ScriptedProvider::default());
    let writer = writer(&model, &provider);
    assert_eq!(again.asking(&writer), desk.asking(&writer));
    assert_eq!(again.now, desk.now);
    assert_eq!(again.entries(), desk.entries());
}

#[tokio::test(start_paused = true)]
async fn a_reply_that_breaks_off_is_asked_for_again() {
    let (_folder, desk) = begun(Kind::Card, wren());
    let desk = Mutex::new(desk);
    let dropped = || LlmError::new(ErrorKind::Network, "The connection dropped.");
    let steps =
        vec![Step::Fail(dropped()), Step::FailAfter { text: "Hel".into(), error: dropped() }, say("Hello there.")];
    let (ending, seen, provider) = play(&desk, steps).await;
    assert_eq!(ending, Ok(Ending::Done));
    let requests = provider.requests();
    assert!(requests.len() == 3 && requests[0] == requests[2]);
    assert!(matches!(&seen[1..], [Event::Said(_), Event::Again { attempt: 3, .. }, ..]), "{seen:?}");
    assert_eq!(texts(&lock(&desk).now.messages[1]), ["Hello there."]);

    // When it never comes, what was said is kept, and the person can go on from there.
    lock(&desk).say("Go on.").unwrap();
    let fatal = LlmError::new(ErrorKind::Invalid, "The provider refused the key.");
    let (ending, ..) = play(&desk, vec![Step::FailAfter { text: "Wel".into(), error: fatal }]).await;
    assert_eq!(ending, Err("The provider refused the key.".into()));
    assert!(matches!(lock(&desk).entries().last(), Some(Entry::Reply { unfinished: true, .. })));
    let (ending, ..) = play(&desk, vec![]).await;
    assert_eq!(ending, Ok(Ending::Done), "nobody has said anything since");
}

#[tokio::test]
async fn a_stop_keeps_what_was_said_and_answers_what_was_asked() {
    let (_folder, desk) = begun(Kind::Card, wren());
    let desk = Mutex::new(desk);
    let (model, provider) = (claude(), ScriptedProvider::new([Step::Hang { text: "Well, I".into() }]));
    let stop = CancellationToken::new();
    let tell = |event| {
        if matches!(event, Event::Said(_)) {
            // Somebody who talks into the middle of a reply is asked to wait. They can edit, though.
            assert!(lock(&desk).say("Wait.").is_err());
            by_hand(&mut lock(&desk), "scenario", "Dusk.");
            stop.cancel();
        }
    };
    assert_eq!(run(&desk, &writer(&model, &provider), &stop, &tell).await, Ok(Ending::Stopped));
    assert_eq!(texts(&lock(&desk).now.messages[1]), ["Well, I"]);
    assert!(!lock(&desk).busy);

    // Stopped between two calls: the first was run, and the second is told why it wasn't.
    lock(&desk).say("Go on.").unwrap();
    let edit = |text: &str| json!({ "field": "scenario", "text": text });
    let provider =
        ScriptedProvider::new([call(&[("a", "write_field", edit("One.")), ("b", "write_field", edit("Two."))])]);
    let stop = CancellationToken::new();
    let tell = |event| {
        if matches!(event, Event::Ran { .. }) {
            stop.cancel();
        }
    };
    assert_eq!(run(&desk, &writer(&model, &provider), &stop, &tell).await, Ok(Ending::Stopped));
    let mut desk = desk.into_inner().unwrap();
    desk.say("Never mind.").unwrap();
    let last = texts(desk.now.messages.last().unwrap());
    assert_eq!(
        last,
        ["= Edit 2: scenario written.", "! The user stopped you before this ran, so nothing was done.", "Never mind."]
    );
}

fn reply(content: Vec<Block>, stop: StopReason) -> Step {
    Step::Reply(Response { message: Message { role: Role::Assistant, content }, stop, usage: None })
}

#[tokio::test]
async fn calls_of_half_a_reply_are_never_run() {
    let (_folder, desk) = begun(Kind::Card, wren());
    let before = desk.draft().clone();
    let desk = Mutex::new(desk);
    let write = Block::ToolUse {
        id: "a".into(),
        name: "write_field".into(),
        input: json!({ "field": "scenario", "text": "One" }),
    };
    let (ending, ..) = play(&desk, vec![reply(vec![write.clone()], StopReason::MaxTokens), say("I'll do less.")]).await;
    assert_eq!(ending, Ok(Ending::Done));
    assert!(texts(&lock(&desk).now.messages[2])[0].starts_with("! Your reply was cut off"));

    lock(&desk).say("Again.").unwrap();
    let half = vec![Block::Text { text: "I can't".into() }, write];
    let (ending, ..) = play(&desk, vec![reply(half, StopReason::Refusal)]).await;
    assert_eq!(ending, Ok(Ending::Refused));
    assert_eq!(texts(lock(&desk).now.messages.last().unwrap()), ["I can't"]);
    assert_eq!(*lock(&desk).draft(), before);

    lock(&desk).say("Again.").unwrap();
    let (ending, ..) =
        play(&desk, vec![reply(vec![Block::Text { text: "All of".into() }], StopReason::MaxTokens)]).await;
    assert_eq!(ending, Ok(Ending::CutOff));
    lock(&desk).say("Again.").unwrap();
    let (ending, ..) = play(&desk, vec![reply(vec![], StopReason::EndTurn)]).await;
    assert_eq!(ending, Err("The model sent an empty reply.".into()));
    let read = call(&[("c", "read_field", json!({}))]);
    let (ending, ..) = play(&desk, vec![read, reply(vec![], StopReason::EndTurn)]).await;
    assert_eq!(ending, Ok(Ending::Done), "it did something, and had nothing to add");
}

#[tokio::test]
async fn a_model_works_for_as_long_as_it_wants() {
    let (_folder, desk) = begun(Kind::Card, wren());
    let desk = Mutex::new(desk);
    let read = || call(&[("c", "read_field", json!({ "field": "scenario" }))]);
    let steps = (0..300).map(|_| read()).chain([say("That was a lot of work.")]);
    let (ending, _, provider) = play(&desk, steps.collect()).await;
    assert_eq!((ending, provider.requests().len()), (Ok(Ending::Done), 301));
    let asked = provider.requests().iter().filter_map(|request| request.max_output_tokens).count();
    assert_eq!(asked, 0, "and none of its replies was capped");
}

#[test]
fn a_call_the_app_closed_on_is_answered_when_it_is_opened() {
    let (folder, mut desk) = begun(Kind::Card, wren());
    let write = |id: &str, text: &str| Block::ToolUse {
        id: id.into(),
        name: "write_field".into(),
        input: json!({ "field": "scenario", "text": text }),
    };
    let message = Message { role: Role::Assistant, content: vec![write("a", "One."), write("b", "Two.")] };
    desk.reply(message, "m", None, false).unwrap();
    desk.run("a", "write_field", &json!({ "field": "scenario", "text": "One." })).unwrap();
    drop(desk);
    let mut desk = reopened(&folder);
    assert_eq!(desk.draft().text("scenario"), "One.");
    desk.say("What happened?").unwrap();
    let last = texts(desk.now.messages.last().unwrap());
    assert_eq!(
        last,
        ["= Edit 1: scenario written.", "! The app was closed before this ran, so nothing was done.", "What happened?"]
    );
}

#[tokio::test]
async fn a_long_conversation_goes_on_from_a_summary() {
    let (folder, mut desk) = desk(Kind::Card, wren());
    desk.say("Make her older.").unwrap();
    let desk = Mutex::new(desk);
    let thought = |text: &str| Block::Thinking { text: text.into(), signature: Some("s".into()) };
    let edit = |id: &str, old: &str, new: &str| Block::ToolUse {
        id: id.into(),
        name: "edit_field".into(),
        input: json!({ "field": "description", "old_text": old, "new_text": new }),
    };
    let full = |content: Vec<Block>, stop, input| {
        let usage = Some(Usage { input, output: 100, ..Usage::default() });
        Step::Reply(Response { message: Message { role: Role::Assistant, content }, stop, usage })
    };
    let steps =
        vec![full(vec![thought("Hm."), edit("a", "thirty-four", "fifty")], StopReason::ToolUse, 1_000), say("Done.")];
    assert_eq!(play(&desk, steps).await.0, Ok(Ending::Done));

    // The second turn grows past the limit in the middle of its work.
    lock(&desk).say("And awake.").unwrap();
    let steps = vec![
        full(vec![thought("So."), edit("b", "and tired", "and awake")], StopReason::ToolUse, 980_000),
        say("Goal: an older Wren."),
        say("She is awake."),
    ];
    let (ending, seen, provider) = play(&desk, steps).await;
    assert_eq!(ending, Ok(Ending::Done));
    assert!(seen.contains(&Event::Folding) && seen.contains(&Event::Folded(Ok(()))));
    let requests = provider.requests();
    let asked = requests[1].messages[0].text();
    assert!(asked.contains("Make her older.") && asked.contains("Done.") && !asked.contains("<field"), "{asked}");
    assert!(!asked.contains("So."), "what stays word for word isn't summarised");
    let after = &requests[2].messages;
    let opening = after[0].text();
    assert!(
        opening.contains("She’s fifty, and awake.")
            && opening.contains("Goal: an older Wren.")
            && opening.contains("<said>\nMake her older.\n</said>"),
        "{opening}"
    );
    assert_eq!(after.len(), 3);
    assert_eq!(texts(&after[1]), ["[edit_field]"], "without its thought, which was about another conversation");
    assert_eq!(texts(&after[2]), ["= Edit 2: description changed."]);
    assert_eq!(requests[0].messages.len(), 5, "and it was sent whole until then");

    // An edit from before the summary is told in full when it is undone, as nobody remembers it.
    let mut desk = desk.into_inner().unwrap();
    desk.undo(1).unwrap();
    let note = note(&mut desk);
    assert!(note.contains("Now: She’s thirty-four, and awake.") && !note.contains("your edit"), "{note}");
    same_when_reopened(&folder, &desk);

    // And again, on top of the first summary.
    desk.say("Thank you.").unwrap();
    let foldable = desk.foldable().unwrap();
    assert_eq!((foldable.kept, foldable.summary.as_deref()), (1, Some("Goal: an older Wren.")));
    assert_eq!(foldable.messages[0].text(), "");
    desk.fold("Goal: still that.".into(), foldable.kept, None).unwrap();
    let last = desk.messages_sent();
    assert!(
        last.contains("Goal: still that.") && !last.contains("an older Wren") && last.contains("And awake."),
        "{last}"
    );
    assert_eq!(desk.now.messages.len(), 1);
    assert!(desk.now.messages[0].text().ends_with("</app-note>\n\nThank you."));
    assert!(desk.foldable().is_none(), "one step can't be made shorter");
    same_when_reopened(&folder, &desk);
}

#[tokio::test]
async fn a_word_is_summarised_too() {
    let (_folder, desk) = begun(Kind::Card, wren());
    let desk = Mutex::new(desk);
    assert_eq!(play(&desk, vec![say("No.")]).await.0, Ok(Ending::Done));
    lock(&desk).say("Why not?").unwrap();
    let model = claude();
    let provider = ScriptedProvider::new([say("The model declined.")]);
    let ending = sum_up(&desk, &writer(&model, &provider), &CancellationToken::new(), &|_| {}).await;
    assert_eq!(ending, Ok(Ending::Done));
    let asked = provider.requests()[0].messages[0].text();
    assert!(asked.contains("[assistant]\nNo.\n"), "{asked}");
}

/// A summary is paid for like anything else, so whoever counts hears of its requests too.
#[tokio::test(start_paused = true)]
async fn every_request_for_a_summary_is_told_of() {
    let (_folder, desk) = begun(Kind::Card, wren());
    let desk = Mutex::new(desk);
    assert_eq!(play(&desk, vec![say("No.")]).await.0, Ok(Ending::Done));
    let model = claude();
    let sum_up = async |steps: Vec<Step>, stop: CancellationToken, stops: bool| {
        let provider = ScriptedProvider::new(steps);
        let seen = Mutex::new(Vec::new());
        let tell = |event: Event| {
            if stops && matches!(event, Event::Said(_)) {
                stop.cancel();
            }
            lock(&seen).push(event);
        };
        let ending = sum_up(&desk, &writer(&model, &provider), &stop, &tell).await;
        (ending, std::mem::take(&mut *lock(&seen)), provider)
    };
    let Step::Reply(response) = say("The model declined.") else { panic!() };
    let mut answer = Answer::from(response);
    answer.details.cost = Some(0.25);
    let busy = LlmError::new(ErrorKind::Unavailable, "Busy.");
    let steps = vec![Step::Fail(busy.clone()), Step::Answer(Box::new(answer.clone()))];
    let (ending, seen, provider) = sum_up(steps, CancellationToken::new(), false).await;
    assert_eq!(ending, Ok(Ending::Done));
    let asked: Vec<_> =
        seen.iter().filter_map(|event| if let Event::Asked(asked) = event { Some(asked) } else { None }).collect();
    assert_eq!(asked.iter().map(|asked| asked.request.clone()).collect::<Vec<_>>(), provider.requests());
    let came: Vec<_> = seen.iter().filter(|event| matches!(event, Event::Came { .. })).cloned().collect();
    let failed = Event::Came { details: Details::default(), outcome: Outcome::Failed };
    assert_eq!(came, [failed, Event::Came { details: answer.details, outcome: Outcome::Finished }]);
    assert!(matches!((&seen[0], seen.last()), (Event::Folding, Some(Event::Folded(Ok(()))))), "{seen:?}");

    // One that somebody stops was paid for up to there.
    lock(&desk).say("Why not?").unwrap();
    assert_eq!(play(&desk, vec![say("Because.")]).await.0, Ok(Ending::Done));
    let (ending, seen, _) = sum_up(vec![Step::Hang { text: "The".into() }], CancellationToken::new(), true).await;
    assert_eq!(ending, Ok(Ending::Stopped));
    let end = &seen[seen.len() - 2..];
    assert!(matches!(end, [Event::Came { outcome: Outcome::Stopped, .. }, Event::Folded(Err(_))]), "{seen:?}");
    let (stop, provider) = (CancellationToken::new(), ScriptedProvider::new([Step::Fail(busy)]));
    let waits = async {
        tokio::time::sleep(Duration::from_millis(1)).await;
        stop.cancel();
    };
    let writer = writer(&model, &provider);
    let (ending, ()) = tokio::join!(super::sum_up(&desk, &writer, &stop, &|_| {}), waits);
    assert_eq!((ending, provider.requests().len()), (Ok(Ending::Stopped), 1), "without another request");
}

/// How hard to think was picked for designing.
#[tokio::test]
async fn a_summary_isnt_thought_about_as_hard_as_the_card() {
    let (_folder, desk) = begun(Kind::Card, wren());
    let desk = Mutex::new(desk);
    assert_eq!(play(&desk, vec![say("No.")]).await.0, Ok(Ending::Done));
    let own = |id: &str, level| Model::new(&connection(), None, id).unwrap().with_effort(Some(Own::At(level)));
    let asked = async |model: Model| {
        lock(&desk).say("Why?").unwrap();
        assert_eq!(play(&desk, vec![say("Because.")]).await.0, Ok(Ending::Done));
        let provider = ScriptedProvider::new([say("The model declined.")]);
        sum_up(&desk, &writer(&model, &provider), &CancellationToken::new(), &|_| {}).await.unwrap();
        (provider.requests()[0].effort, provider.extras()[0].clone().unwrap().thinking)
    };
    let (level, thinking) = asked(own("anthropic/claude-haiku-4.5", Level::High)).await;
    assert_eq!((level, thinking.budget, thinking.off), (None, None, false));
    let (level, thinking) = asked(own("moonshotai/kimi-k3", Level::Off)).await;
    assert_eq!((level, thinking.off), (None, true), "one that isn't to think at all doesn't");
}

/// A summary costs a request, so it has to make room. Here the draft alone is more than the model
/// was made for, and nothing that is said about it can change that.
#[tokio::test]
async fn a_draft_too_large_for_the_model_isnt_summarised_over_and_over() {
    let mut large = wren();
    let change = large.changing("description", "The stairs creak at night. ".repeat(1_500)).unwrap();
    large.make(&change);
    let (_folder, desk) = begun(Kind::Card, large);
    let desk = Mutex::new(desk);
    let small = Listing { context: Some(12_000), ..Listing::default() };
    let model = Model::known(&connection(), None, "a/small-one", Some(small)).unwrap();
    let read = || call(&[("c", "read_field", json!({ "field": "scenario" }))]);
    let provider = ScriptedProvider::new((0..9).map(|_| read()).chain([say("Done.")]));
    let ending = run(&desk, &writer(&model, &provider), &CancellationToken::new(), &|_| {}).await;
    assert_eq!((ending, provider.requests().len()), (Ok(Ending::Done), 10), "no summary among them");
}

#[test]
fn what_the_person_said_outlives_a_summary_whole() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let long = format!("Here is all of her past. {}That was it.", "She walked on. ".repeat(4_000));
    for words in ["Hi.", &long, "Hello."] {
        desk.reply(Message::assistant("Go on."), "m", None, false).unwrap();
        desk.say(words).unwrap();
    }
    desk.fold("A summary.".into(), 1, None).unwrap();
    assert!(desk.now.messages[0].text().contains(&format!("<said>\n{long}\n</said>")));
}

#[tokio::test]
async fn a_conversation_the_provider_finds_too_long_is_summarised_once() {
    let (_folder, desk) = begun(Kind::Card, wren());
    let desk = Mutex::new(desk);
    let too_long = || Step::Fail(LlmError::new(ErrorKind::ContextOverflow, "Too long."));
    let (ending, ..) = play(&desk, vec![too_long()]).await;
    assert!(ending.unwrap_err().contains("larger context"), "there is nothing to leave out yet");
    assert_eq!(play(&desk, vec![say("Hi.")]).await.0, Ok(Ending::Done));
    lock(&desk).say("More.").unwrap();
    let (ending, _, provider) = play(&desk, vec![too_long(), say("A summary."), say("Here.")]).await;
    assert_eq!(ending, Ok(Ending::Done));
    assert_eq!(provider.requests()[2].messages.len(), 1);
    lock(&desk).say("More.").unwrap();
    let (ending, ..) = play(&desk, vec![too_long(), say("A summary."), too_long()]).await;
    assert_eq!(ending, Err("Too long.".into()));
}

#[test]
fn a_session_from_another_version_is_told_apart() {
    let (folder, mut desk) = begun(Kind::Card, wren());
    let thought = Block::Thinking { text: "Hm.".into(), signature: Some("s".into()) };
    let message = Message { role: Role::Assistant, content: vec![thought, Block::Text { text: "Hi.".into() }] };
    desk.reply(message, "m", None, false).unwrap();
    assert!(desk.messages_sent().contains("Hm."));
    // Other instructions stand before what it thought then, so that can't be sent back.
    let path = folder.path().join("session.jsonl");
    let file = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, file.replacen(&desk.now.print.to_string(), "7", 1)).unwrap();
    let desk = reopened(&folder);
    assert!(!desk.messages_sent().contains("Hm.") && desk.messages_sent().contains("Hi."));
    assert!(matches!(desk.entries().last(), Some(Entry::Setup { .. })));

    let [this, next] = [desk::VERSION, desk::VERSION + 1].map(|version| format!("\"version\":{version}"));
    let newer = std::fs::read_to_string(&path).unwrap().replacen(&this, &next, 1);
    std::fs::write(&path, newer).unwrap();
    let error = Desk::open(&path, Vec::new()).unwrap_err();
    assert_eq!(error, "This session can't be opened: a newer WackChatter wrote it.");
}

#[test]
fn what_is_being_written_can_be_read_already() {
    let (_folder, mut desk) = begun(Kind::Card, wren());
    let pen = |desk: &Desk, tool: &str, json: &str| {
        let Pen { place, changes, afresh, .. } = desk.writing(&[("a".into(), tool.into(), json.into())]).remove(0);
        let mut draft = desk.draft().clone();
        changes.iter().for_each(|change| draft.make(change));
        let says = place.as_deref().filter(|_| !changes.is_empty()).map(|place| draft.text(place).to_owned());
        (place.unwrap_or_default(), says, afresh)
    };
    let nothing = || (String::new(), None, false);
    assert_eq!(pen(&desk, "write_field", r#"{"field": "first_"#), nothing());
    assert_eq!(pen(&desk, "write_field", r#"{"field": "first_message", "#), ("first_mes".into(), None, true));
    assert_eq!(
        pen(&desk, "write_field", r#"{"field": "first_message", "text": "“Now."#),
        ("first_mes".into(), Some("“Now.".into()), true)
    );
    let half = r#"{"field":"scenario","old_text":"gone out","new_text":"gone b"#;
    assert_eq!(pen(&desk, "edit_field", half), ("scenario".into(), Some("The lamp has gone b.".into()), false));
    let greeting = r#"{"field":"greeting","text":"Fog"#;
    assert_eq!(pen(&desk, "write_field", greeting), ("greeting/new-1".into(), Some("Fog".into()), true));
    let entry = r#"{"entry":"The mill","keys":["mill"],"text":"It tur"#;
    assert_eq!(pen(&desk, "write_entry", entry), ("entry/new-1/text".into(), Some("It tur".into()), true));
    // In whichever order it writes them.
    let entry = r#"{"entry":"The mill","text":"It tur"#;
    assert_eq!(pen(&desk, "write_entry", entry), ("entry/new-1/text".into(), Some("It tur".into()), true));
    assert_eq!(pen(&desk, "remove_greeting", r#"{"number": 2}"#).1, None, "there is nothing to read of it");
    assert_eq!(*desk.draft(), wren(), "nothing of it is kept");
    done(&mut desk, "write_field", json!({ "field": "greeting", "text": "Fog." }));
    assert_eq!(desk.draft().text("greeting/new-1"), "Fog.", "it has the name it had while it was written");

    let (_folder, desk) = begun(Kind::Preset, preset());
    let block = r#"{"name":"Pacing","after":"Notes (id a2)","text":"Let a sce"#;
    let shown = pen(&desk, "add_block", block);
    assert_eq!(shown, ("prompt/being-written/content".into(), Some("Let a sce".into()), true));
    assert_eq!(shown, pen(&desk, "add_block", block));

    // It is called what it will be before there is a word of it.
    let label = |desk: &Desk, tool: &str, json: &str| {
        desk.writing(&[("a".into(), tool.into(), json.into())]).remove(0).label.unwrap_or_default()
    };
    assert_eq!(label(&desk, "add_block", r#"{"name":"Pacing","#), "Pacing");
    assert_eq!(label(&desk, "write_block", r#"{"block":"Style","#), "✒️ Style");
    let (_folder, desk) = begun(Kind::Card, wren());
    assert_eq!(label(&desk, "write_entry", r#"{"entry":"The mill","keys":["mill"],"#), "The mill");
    assert_eq!(label(&desk, "write_field", r#"{"field":"greeting","#), "Greeting 4");
}
