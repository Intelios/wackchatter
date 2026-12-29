//! Files let go over the window, whatever they are.

mod common;

use std::path::{Path, PathBuf};

use common::Desk;
use serde_json::json;
use wackchatter_engine::{Command, View};
use wackchatter_library::Parcel;
use wackchatter_library::sample::{CAUSEWAY, FERRY_LOG, LAMP_ROOM};

/// Takes them in, and shows what is there then.
fn takes(desk: &mut Desk, files: &[PathBuf]) -> View {
    let number = desk.window.engine.send(Command::TakeIn(files.to_vec()));
    desk.window.until(|view| view.heard >= number).clone()
}

fn arrived(view: &View) -> Vec<(Parcel, &str)> {
    let parcels = view.arrived.as_ref().map(|arrived| &arrived.parcels[..]).unwrap_or_default();
    parcels.iter().map(|(kind, name)| (*kind, &**name)).collect()
}

fn export(desk: &mut Desk, chat: &str, to: &Path, character: Option<&str>) {
    let number = desk.window.engine.send(Command::ExportChat { chat: chat.into(), to: to.to_owned() });
    desk.window.until(|view| view.heard >= number);
    if let Some(character) = character {
        common::change(to, &json!({ "characterId": character }));
    }
}

#[test]
fn cards_come_in_together_and_a_broken_one_keeps_nobody_out() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let mira = desk.root().join("characters/Mira Vale.png");
    let folder = desk.root().parent().unwrap().to_owned();
    // It says it is a card, and has nothing to be one with.
    let broken = folder.join("Broken.json");
    std::fs::write(&broken, r#"{ "scriptName": " " }"#).unwrap();
    let book = desk.root().join(format!("lorebooks/{CAUSEWAY}.json"));

    let people = desk.window.view.people.len();
    let view = takes(&mut desk, &[mira.clone(), broken, book, mira]);
    assert_eq!(view.people.len(), people + 2);
    let kinds = [(Parcel::Character, "Mira Vale"), (Parcel::Character, "Mira Vale"), (Parcel::Lorebook, CAUSEWAY)];
    assert_eq!(arrived(&view), kinds);
    assert_eq!(view.problem.as_deref(), Some("Broken.json is nothing WackChatter can read."));
    assert!(view.offer.is_none());
}

#[test]
fn a_chat_opens_with_whoever_it_was_with() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let folder = desk.root().parent().unwrap().to_owned();
    let (known, unknown) = (folder.join("ferry.json"), folder.join("stranger.json"));
    export(&mut desk, FERRY_LOG, &known, None);
    export(&mut desk, FERRY_LOG, &unknown, Some("Nobody Here.png"));

    let view = takes(&mut desk, &[known]);
    let chat = view.chat.as_ref().unwrap();
    assert_eq!((&*chat.card, &view.problem), ("Orsolya Reed.png", &None));
    assert_ne!(&*chat.chat, FERRY_LOG, "it is a chat of its own");
    assert_eq!(arrived(&view)[0].0, Parcel::Chat);

    // Whoever isn't in the library is taken for whoever is on screen.
    let number = desk.window.engine.send(Command::OpenChat(LAMP_ROOM.into()));
    desk.window.until(|view| view.heard >= number && view.chat.as_ref().is_some_and(|chat| *chat.chat == *LAMP_ROOM));
    let view = takes(&mut desk, &[unknown]);
    assert_eq!(&*view.chat.as_ref().unwrap().card, "Mira Vale.png");
}
