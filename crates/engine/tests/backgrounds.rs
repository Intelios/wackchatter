//! What hangs behind a chat, and what moves over it.

mod common;

use std::sync::Arc;

use common::Desk;
use serde_json::json;
use wackchatter_engine::{Command, Effect, Gallery, Hang};
use wackchatter_library::sample::LAMP_ROOM;

fn send(desk: &mut Desk, command: Command) -> Arc<Gallery> {
    let number = desk.window.engine.send(command);
    Arc::clone(&desk.window.until(|view| view.heard >= number).gallery)
}

fn hang(desk: &mut Desk, what: Hang) -> Arc<Gallery> {
    send(desk, Command::Gallery(what))
}

fn set(desk: &mut Desk, place: &str, value: impl Into<serde_json::Value>) -> Arc<Gallery> {
    send(desk, Command::Set { place: place.into(), value: value.into() })
}

#[test]
fn a_background_hangs_as_soon_as_it_is_picked() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({ "background": null }));
    assert_eq!(desk.window.view.gallery.chosen, None);
    let gallery = set(&mut desk, "background", "builtin:stargazer");
    assert_eq!(gallery.picture().map(|hung| &*hung.name), Some("Stargazer"));
    let view = desk.window.until(|view| view.background.picture.is_some());
    assert!(!view.background.comes);

    // What moves over it belongs to it, and not to the next one.
    let gallery = hang(&mut desk, Hang::Pair(Some(Effect::Snow)));
    assert_eq!(gallery.picture().unwrap().effect, Some(Effect::Snow));
    assert_eq!(desk.window.view.background.effect, Some(Effect::Snow));
    let gallery = set(&mut desk, "background", "builtin:neon-alley");
    assert_eq!((gallery.picture().unwrap().effect, desk.window.view.background.effect), (None, None));
    set(&mut desk, "background", "builtin:stargazer");
    assert_eq!(desk.window.view.background.effect, Some(Effect::Snow));
    set(&mut desk, "backgroundEffectEnabled", false);
    assert_eq!(desk.window.view.background.effect, None);
    let gallery = hang(&mut desk, Hang::Pair(None));
    assert_eq!(gallery.picture().unwrap().effect, None);

    let gallery = set(&mut desk, "background", serde_json::Value::Null);
    assert!(gallery.picture().is_none() && desk.window.view.background.picture.is_none());
}

#[test]
fn a_picture_of_ones_own_is_added_and_thrown_away() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({ "background": null }));
    let folder = tempfile::tempdir().unwrap();
    let (moor, words) = (folder.path().join("Moor.png"), folder.path().join("Words.png"));
    let any = desk.window.view.gallery.pictures.iter().find(|hung| hung.file().is_some()).unwrap().path.clone();
    std::fs::copy(any, &moor).unwrap();
    std::fs::write(&words, "not a picture at all").unwrap();
    let gallery = hang(&mut desk, Hang::Add(vec![moor, words]));
    assert_eq!(gallery.chosen.as_deref(), Some("user:Moor.png"), "the last one that is a picture hangs there");
    assert!(gallery.pictures.iter().all(|hung| hung.file() != Some("Words.png")));
    assert!(desk.window.view.problem.as_ref().is_some_and(|problem| problem.contains("Words.png")));
    desk.window.until(|view| view.background.picture.is_some());

    let gallery = hang(&mut desk, Hang::Remove("Moor.png".into()));
    assert!(gallery.pictures.iter().all(|hung| hung.file() != Some("Moor.png")));
    assert!(gallery.chosen.is_none() && desk.window.view.background.picture.is_none());

    let gallery = hang(&mut desk, Hang::Import(folder.path().to_owned()));
    assert!(gallery.told.as_ref().is_some_and(|told| told.starts_with("Imported ")), "{:?}", gallery.told);
}
