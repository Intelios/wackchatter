//! Looking after a library as a whole: backups, the bin, and moving it.

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{Desk, Window};
use serde_json::json;
use wackchatter_engine::{Act, Care, Command, Folders, Library, Safe};
use wackchatter_library::sample::{FERRY_LOG, LAMP_ROOM};
use wackchatter_library::{self as library, Spot, Whereabouts};

fn care(desk: &mut Desk, what: Care) -> Arc<Safe> {
    let number = desk.window.engine.send(Command::Library(what));
    Arc::clone(&desk.window.until(|view| view.heard >= number).safe)
}

fn folder_of(desk: &Desk) -> PathBuf {
    desk.root().parent().unwrap().to_owned()
}

#[test]
fn a_backup_is_made_while_everything_goes_on() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    assert_eq!(desk.window.view.desk.backed_up, None);
    let to = folder_of(&desk).join("Backup.zip");
    desk.window.act(Act::Rename("Only just renamed".into()));
    care(&mut desk, Care::BackUp { to: to.clone(), keys: false });
    let view = desk.window.until(|view| view.desk.backed_up.is_some());
    assert_eq!((view.safe.backing_up, &view.problem), (None, &None));
    let out = folder_of(&desk).join("out");
    assert!(std::process::Command::new("unzip").arg("-q").arg(&to).arg("-d").arg(&out).status().unwrap().success());
    let back = library::Library::open(out.join("Backup")).unwrap();
    assert_eq!(back.chats().unwrap().get(LAMP_ROOM).unwrap().unwrap().title, "Only just renamed");
    assert!(!out.join("Backup/secrets.json").exists());

    let to = desk.root().join("inside.zip");
    care(&mut desk, Care::BackUp { to, keys: false });
    desk.window.until(|view| view.problem.is_some() && view.safe.backing_up.is_none());
}

#[test]
fn a_deleted_chat_comes_back() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({ "memoryMode": "classic" }));
    let before = desk.stored(FERRY_LOG);
    assert_eq!(desk.window.view.safe.bin, None, "nobody asked yet");
    care(&mut desk, Care::Look);
    let safe = Arc::clone(&desk.window.until(|view| view.safe.size.is_some()).safe);
    assert!(safe.bin.as_ref().is_some_and(|bin| bin.is_empty()) && safe.size.unwrap().0 > 100_000);

    for chat in [FERRY_LOG, "the-form"] {
        desk.window.engine.send(Command::DeleteChat(chat.into()));
    }
    let bin = desk.window.until(|view| view.safe.bin.as_ref().is_some_and(|bin| bin.len() == 2)).safe.bin.clone();
    let bin = bin.unwrap();
    let ferry = bin.iter().find(|one| one.title == before.title).unwrap();
    assert_eq!((ferry.messages, &ferry.character), (before.messages.len(), &before.character));

    care(&mut desk, Care::Restore(ferry.id.clone()));
    let view = desk.window.until(|view| view.safe.bin.as_ref().is_some_and(|bin| bin.len() == 1));
    let chat = view.chat.as_ref().unwrap();
    assert_eq!((&*chat.title, chat.rows.len()), (&*before.title, before.messages.len()));
    assert_ne!(&*chat.chat, FERRY_LOG, "it is a chat of its own");
    care(&mut desk, Care::Discard(None));
    desk.window.until(|view| view.safe.bin.as_ref().is_some_and(|bin| bin.is_empty()));
}

#[test]
fn a_chat_goes_out_as_a_file_and_comes_back() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let to = folder_of(&desk).join("Lamp room.json");
    desk.window.engine.send(Command::ExportChat { chat: LAMP_ROOM.into(), to: to.clone() });
    let number = desk.window.engine.send(Command::ImportChat { card: "Orsolya Reed.png".into(), from: to });
    let view = desk.window.until(|view| view.heard >= number);
    let chat = view.chat.as_ref().unwrap();
    assert_eq!((&*chat.card, view.chats.len()), ("Orsolya Reed.png", 5));
    let wrong = folder_of(&desk).join("wrong.json");
    std::fs::write(&wrong, "[]").unwrap();
    desk.window.engine.send(Command::ImportChat { card: "Orsolya Reed.png".into(), from: wrong });
    let view = desk.window.until(|view| view.problem.is_some());
    assert_eq!(view.problem.as_deref(), Some("The file is not a WackChatter chat export."));
}

#[test]
fn a_library_goes_where_somebody_puts_it() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let (usual, folder) = (desk.root(), std::fs::canonicalize(folder_of(&desk)).unwrap());
    let there = folder.join("My stories");
    desk.window.engine.send(Command::OpenChat(FERRY_LOG.into()));
    care(&mut desk, Care::Consider(there.display().to_string()));
    let view = desk.window.until(|view| view.safe.verdict.is_some());
    let verdict = Arc::clone(view.safe.verdict.as_ref().unwrap());
    assert_eq!(verdict.1.spot, Spot::Free { same_disk: true });
    let safe = care(&mut desk, Care::Settle(verdict.1.path.clone()));
    assert_eq!((&safe.root, safe.usual.as_ref(), safe.told.as_deref()), (&there, Some(&usual), Some("Moved.")));
    let view = &desk.window.view;
    assert_eq!((&view.library, view.chats.len()), (&Library::Open(there.clone()), 4));
    assert_eq!(&*view.chat.as_ref().unwrap().chat, FERRY_LOG, "the same chat is still open");
    assert!(!usual.exists());

    // The next start finds it there. When its disk is gone, nobody is offered another library.
    let place = Whereabouts::new(usual.clone(), Some(folder.join("library.json")));
    assert_eq!(place.root(), there);
    let away = folder.join("unplugged");
    drop(std::mem::replace(&mut desk.window, Window::new()));
    std::fs::rename(&there, &away).unwrap();
    desk.window = Window::with(desk.folders());
    desk.window.engine.send(Command::OpenLibrary(place.root()));
    desk.window.until(|view| view.library == Library::Away(there.clone()));
    std::fs::rename(&away, &there).unwrap();
    desk.window.engine.send(Command::OpenLibrary(place.root()));
    desk.window.until(|view| view.library == Library::Open(there.clone()));

    // One that is there already is used, and the other one stays.
    std::fs::create_dir(&usual).unwrap();
    library::sample::write(&usual, false).unwrap();
    care(&mut desk, Care::Settle(usual.clone()));
    let real = std::fs::canonicalize(&usual).unwrap();
    assert_eq!(desk.window.view.library, Library::Open(real));
    assert!(there.join("chats.db").exists());
}

#[test]
fn nothing_moves_while_a_reply_is_written() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    desk.window.act(Act::Say("Hello?".into()));
    let asked = desk.provider.asked();
    let there = folder_of(&desk).join("Elsewhere");
    care(&mut desk, Care::Settle(there.clone()));
    assert!(desk.window.view.problem.as_ref().is_some_and(|why| why.contains("still being written")));
    assert!(desk.root().exists() && !there.exists());
    drop(asked);
}

#[test]
fn a_copy_is_brought_up_to_date() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    assert_eq!(desk.window.view.safe.origin, None, "a made-up one comes from nowhere");
    let from = folder_of(&desk).join("theirs");
    drop(std::mem::replace(&mut desk.window, Window::new()));
    std::fs::rename(desk.root(), &from).unwrap();
    std::fs::remove_file(from.join("wackchatter.json")).unwrap();
    library::copy(&from, &desk.root(), |_| ()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    desk.window = Window::with(desk.folders());
    desk.window.engine.send(Command::OpenLibrary(desk.root()));
    desk.window.engine.send(Command::OpenChat(LAMP_ROOM.into()));
    desk.window.until(|view| view.chat.as_ref().is_some_and(|chat| &*chat.chat == LAMP_ROOM));
    desk.window.act(Act::Rename("Renamed here".into()));
    std::fs::write(from.join("presets/New there.json"), "{}").unwrap();
    let safe = care(&mut desk, Care::Renew);
    let told = safe.told.as_deref().unwrap();
    assert!(told.starts_with("Up to date with WackChatter 3. Kept 1 chat you worked on here."), "{told}");
    assert!(safe.origin.as_ref().is_some_and(|(root, _)| root.ends_with("theirs")));
    let view = &desk.window.view;
    assert_eq!(&*view.chat.as_ref().unwrap().title, "Renamed here");
    assert!(view.bench.names.iter().any(|name| &**name == "New there"));
}

/// Nobody has to know that theirs is a copy.
#[test]
fn a_copy_catches_up_when_the_app_starts() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let from = folder_of(&desk).join("theirs");
    drop(std::mem::replace(&mut desk.window, Window::new()));
    std::fs::rename(desk.root(), &from).unwrap();
    std::fs::remove_file(from.join("wackchatter.json")).unwrap();
    library::copy(&from, &desk.root(), |_| ()).unwrap();
    let starts = |folders| {
        let mut window = Window::with(folders);
        window.engine.send(Command::OpenLibrary(desk.root()));
        window.until(|view| matches!(view.library, Library::Open(_)) && view.safe.origin.is_some());
        // The number comes a moment after the library.
        let heard = window.engine.send(Command::Offer(None));
        let view = window.until(|view| view.heard >= heard);
        assert_eq!(view.problem, None);
        let titles: Vec<String> = view.chats.iter().map(|line| line.chat.title.clone()).collect();
        (view.safe.fetched, titles.contains(&"Went on there".to_owned()))
    };
    let beside = || std::fs::read_dir(folder_of(&desk)).unwrap().flatten().filter(|one| one.path().is_dir()).count();
    let folders = beside();
    assert_eq!(starts(desk.folders()), (0, false));

    std::thread::sleep(std::time::Duration::from_millis(20));
    // Only so that it can be written in here at all: this app opens nothing of 3.x's.
    let marker = from.join("wackchatter.json");
    std::fs::write(&marker, r#"{ "made": 0 }"#).unwrap();
    let mut chats = library::Library::open(&from).unwrap().chats().unwrap();
    let mut chat = chats.get(LAMP_ROOM).unwrap().unwrap();
    chat.title = "Went on there".into();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    chats.save(&mut chat, &std::collections::HashSet::new(), i64::try_from(now).unwrap()).unwrap();
    drop(chats);
    std::fs::remove_file(&marker).unwrap();
    // Somebody who named the library themselves has it as it is.
    let tried = Folders { place: Some(Whereabouts::new(desk.root(), None)), ..desk.folders() };
    assert_eq!(starts(tried), (0, false));
    assert_eq!(starts(desk.folders()), (1, true));
    assert_eq!(starts(desk.folders()), (0, true), "once");
    assert_eq!(beside(), folders, "and leaves nothing lying around");
}
