//! Regex scripts: working on them while a chat is open.

mod common;

use std::sync::Arc;

use common::Desk;
use serde_json::json;
use wackchatter_engine::{Amend, Command, Rules, Tried};
use wackchatter_library::sample::LAMP_ROOM;
use wackchatter_story::regex::Script;

fn amend(desk: &mut Desk, what: Amend) -> Arc<Rules> {
    let number = desk.window.engine.send(Command::Script(what));
    Arc::clone(&desk.window.until(|view| view.heard >= number).rules)
}

fn names(rules: &Rules) -> Vec<&str> {
    rules.scripts.iter().map(|script| &*script.script_name).collect()
}

/// Whether anything in the chat on screen reads like this.
fn reads(desk: &Desk, words: &str) -> bool {
    desk.window.view.chat.as_ref().unwrap().rows.iter().any(|row| row.text.contains(words))
}

#[test]
fn a_script_works_as_soon_as_it_is_written() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({ "regexScripts": [] }));
    assert!(reads(&desk, "Mira") && desk.window.view.rules.scripts.is_empty());
    let rules = amend(&mut desk, Amend::New("a".into()));
    assert_eq!((names(&rules), rules.scripts[0].placement.as_slice()), (vec!["Script 1"], &[1, 2][..]));
    let put = |script: &Script, find: &str| {
        Amend::Put(Box::new(Script { find_regex: find.into(), replace_string: "somebody".into(), ..script.clone() }))
    };
    let rules = amend(&mut desk, put(&rules.scripts[0], "/Mira/g"));
    assert!(rules.broken.is_empty() && reads(&desk, "somebody") && !reads(&desk, "Mira"));

    // One that can't be a pattern does nothing, and is known by that.
    let rules = amend(&mut desk, put(&rules.scripts[0], "/Mira(/g"));
    assert_eq!((&*rules.broken, reads(&desk, "Mira")), (&["a".to_owned()][..], true));
    let rules = amend(&mut desk, put(&rules.scripts[0], "/Mira/g"));

    let rules = {
        amend(&mut desk, Amend::Copy { script: "a".into(), id: "b".into() });
        amend(&mut desk, Amend::New("c".into()));
        amend(&mut desk, Amend::Move { script: "c".into(), to: 0 });
        drop(rules);
        Arc::clone(&desk.window.view.rules)
    };
    assert_eq!(names(&rules), ["Script 2", "Script 1", "Script 1 copy"]);
    let rules = amend(&mut desk, Amend::Drop("a".into()));
    assert_eq!(names(&rules), ["Script 2", "Script 1 copy"]);

    let rules = amend(&mut desk, Amend::Try(Some(("b".into(), "Mira waits.".into()))));
    let came =
        |came: Option<&str>| Some(Tried { script: "b".into(), text: "Mira waits.".into(), came: came.map(Into::into) });
    assert_eq!(rules.tried, came(Some("somebody waits.")));
    let copy = rules.scripts[1].clone();
    assert_eq!(amend(&mut desk, put(&copy, "nobody")).tried, came(None), "it follows the script");
    assert_eq!(amend(&mut desk, Amend::Try(None)).tried, None);

    let start = std::time::Instant::now();
    while desk.settings()["regexScripts"][1]["findRegex"] != "nobody" {
        assert!(start.elapsed().as_secs() < 20, "it was never written down");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn scripts_come_and_go_as_files() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let folder = tempfile::tempdir().unwrap();
    let (one, all, wrong) =
        (folder.path().join("one.json"), folder.path().join("all.json"), folder.path().join("wrong.json"));
    let before = Arc::clone(&desk.window.view.rules);
    let first = before.scripts[0].clone();
    assert_eq!(first.file_name(), "regex-hide_status_tags.json");
    amend(&mut desk, Amend::Export { script: Some(first.id.clone()), to: one.clone() });
    amend(&mut desk, Amend::Export { script: None, to: all.clone() });
    let written = std::fs::read_to_string(&one).unwrap();
    assert!(written.starts_with("{\n    \"id\": ") && written.ends_with("\"maxDepth\": null\n}"));

    let rules = amend(&mut desk, Amend::Import(one));
    assert_eq!(rules.scripts.len(), 3);
    assert!(rules.scripts[2].id != first.id && Script { id: first.id.clone(), ..rules.scripts[2].clone() } == first);
    assert_eq!(amend(&mut desk, Amend::Import(all)).scripts.len(), 5);
    std::fs::write(&wrong, "{}").unwrap();
    assert_eq!(amend(&mut desk, Amend::Import(wrong.clone())).scripts.len(), 5);
    assert_eq!(desk.window.view.problem.as_deref(), Some("wrong.json does not contain a regex script."));
}

#[test]
fn a_setting_changes_only_what_it_is_about() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({ "dialogueColors": { "enabled": true, "odd": 1 } }));
    let set = |place: &str, value: serde_json::Value| Command::Set { place: place.into(), value };
    assert!(desk.window.view.desk.coloured);
    desk.window.engine.send(set("dialogueColors/enabled", false.into()));
    desk.window.engine.send(set("hiddenTags", json!(["lighthouse"])));
    desk.window.until(|view| !view.desk.coloured && *view.desk.hidden_tags == ["lighthouse".to_owned()]);
    let start = std::time::Instant::now();
    while desk.settings()["dialogueColors"] != json!({ "enabled": false, "odd": 1 }) {
        assert!(start.elapsed().as_secs() < 20, "it was never written down");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
