//! The engine on a made-up library, with nobody looking.

mod common;

use common::{Window, library};
use wackchatter_engine::{Act, Command, HiddenBy, Library};
use wackchatter_library::sample;
use wackchatter_story::palette::Speech;

#[test]
fn a_library_opens_on_the_chat_last_used() {
    let folder = library();
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("library")));
    let view = window.until(|view| !view.chats.is_empty()).clone();
    assert_eq!(view.library, Library::Open(folder.path().join("library")));
    let first = &view.chats[0];
    let chat = view.chat.unwrap();
    assert_eq!((&*chat.chat, &*chat.title), (first.chat.id.as_str(), first.chat.title.as_str()));
    assert_eq!((chat.rows.len(), &*chat.character.name), (first.chat.messages, &*first.character.name));
    assert!(view.chats.iter().any(|line| line.character.name == "The Archivist"));
}

#[test]
fn the_background_follows_when_it_is_ready() {
    let folder = library();
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("library")));
    let background = window.until(|view| view.background.picture.is_some()).background.clone();
    let (width, height) = background.picture.unwrap().size();
    assert!(width > height && background.dim > 0.0);
}

#[test]
fn rows_are_ready_to_draw() {
    let folder = library();
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("library")));
    let chat = window.chat(sample::LAMP_ROOM);

    let greeting = &chat.rows[0];
    assert!(!greeting.yours && greeting.swipes > 1);
    assert!(!greeting.text.contains("{{"), "{}", greeting.text);
    assert!(chat.intro.starts_with("Mira Vale keeps the Candlewick Light"), "{}", chat.intro);
    assert_eq!(chat.persona.as_ref().unwrap().name, "Wren");

    let mira = &chat.character;
    let (width, height) = mira.portrait.as_ref().unwrap().picture.size();
    assert!(width == height && width > 80);
    assert!(matches!(&mira.colors.speech, Speech::Colors(colors) if colors.len() == 1));
    assert!(chat.rows.iter().filter(|row| !row.yours).all(|row| std::sync::Arc::ptr_eq(&row.speaker, mira)));
    assert!(chat.rows.iter().any(|row| row.reasoning.as_ref().is_some_and(|thinking| thinking.words > 3)));
    assert!(chat.rows.iter().any(|row| row.hidden == Some(HiddenBy::Hand)));
    assert!(chat.rows.iter().any(|row| row.ending.is_some()));
    assert!(chat.rows.iter().all(|row| row.sent.is_some()));
    assert!(chat.rows.iter().all(|row| row.pieces.iter().any(|piece| !piece.is_empty())));
    let thoughts = chat.rows.iter().filter_map(|row| row.reasoning.as_ref());
    assert!(thoughts.into_iter().all(|thoughts| !thoughts.pieces[0].is_empty()));
}

#[test]
fn everybody_is_listed_with_a_line_about_them() {
    let folder = library();
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("library")));
    // Names come first and faces when they have been read.
    let view = window.until(|view| view.people.len() == 3 && view.people.iter().all(|one| one.who.portrait.is_some()));
    let names: Vec<_> = view.people.iter().map(|one| (&*one.card, one.who.name.as_str())).collect();
    let [mira, orsolya, archivist] = [0, 1, 2].map(|at| &view.people[at]);
    assert_eq!(names[..2], [("Mira Vale.png", "Mira Vale"), ("Orsolya Reed.png", "Orsolya Reed")]);
    assert_eq!(&*orsolya.intro, "Orsolya Reed captains the night ferry and has never once been early.");
    assert_eq!((&*mira.facts.creator, &*mira.facts.version, mira.facts.tags.len()), ("WackChatter", "1.2", 3));
    assert_eq!((&*archivist.facts.folder, archivist.facts.book), ("Small hours", true));
    assert!(mira.facts.modified.is_some_and(|at| at > 1_700_000_000_000));

    let line = view.chats.iter().find(|line| line.chat.id == sample::FORM).unwrap();
    assert_eq!(line.chat.last, "The form is already on the desk. It has your name on it, Sam.");
    assert!(std::sync::Arc::ptr_eq(&line.character, &archivist.who));

    // Whoever you are is by the chat that opened.
    let desk = window.until(|view| view.desk.personas.iter().filter(|one| one.who.portrait.is_some()).count() == 2);
    let desk = &desk.desk;
    assert_eq!(desk.persona.as_deref(), Some("sam"));
    let sam = desk.personas.iter().find(|one| &*one.id == "sam").unwrap();
    assert_eq!((&*sam.title(), &*sam.intro), ("Sam", "Sam rows out with the post twice a week."));
    assert_eq!(desk.model, None);
}

#[test]
fn a_character_is_gone_to_where_they_were_left() {
    let folder = library();
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("library")));
    window.chat(sample::LAMP_ROOM);
    window.engine.send(Command::GoTo("Orsolya Reed.png".into()));
    let last = window.until(|view| view.people.len() == 3 && !view.chats.is_empty()).chats.clone();
    let last = last.iter().find(|line| &*line.chat.character == "Orsolya Reed.png").unwrap().chat.id.clone();
    window.until_chat(|chat| *chat.chat == *last);

    // Somebody new starts with their greeting, as whoever you are now.
    window.engine.send(Command::CloseChat);
    window.until(|view| view.chat.is_none());
    window.engine.send(Command::PlayAs(Some("sam".into())));
    window.until(|view| view.desk.persona.as_deref() == Some("sam") && *view.desk.recent == ["sam"]);
    window.engine.send(Command::DeleteChat(sample::FORM.into()));
    window.engine.send(Command::GoTo("The Archivist.png".into()));
    let chat = window.until_chat(|chat| &*chat.card == "The Archivist.png");
    assert_eq!((chat.you.as_deref(), chat.persona.as_ref().unwrap().name.as_str()), (Some("sam"), "Sam"));
    window.engine.send(Command::GoTo("Nobody at all.png".into()));
    window.until(|view| view.problem.is_some());
}

#[test]
fn only_a_row_that_changed_gets_a_new_number() {
    let folder = library();
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("library")));
    let before = window.chat(sample::LAMP_ROOM);
    let (at, row) = before.rows.iter().enumerate().rfind(|(_, row)| row.swipes > 1).unwrap();
    let to = (row.swipe + 1) % row.swipes;
    window.act(Act::Take { message: row.id.clone(), to });
    let after = window.until(|view| view.chat.as_ref().unwrap().rows[at].swipe == to).chat.clone().unwrap();
    for (i, (old, new)) in before.rows.iter().zip(after.rows.iter()).enumerate() {
        assert_eq!(std::sync::Arc::ptr_eq(old, new), i != at, "row {i}");
    }
    assert_ne!(after.rows[at].text, row.text);
}

#[test]
fn problems_are_told_in_words() {
    let folder = library();
    let mut window = Window::new();
    let empty = folder.path().join("nothing");
    window.engine.send(Command::OpenLibrary(empty.clone()));
    window.until(|view| matches!(&view.library, Library::Missing { root, .. } if *root == empty));

    // A folder that has something in it isn't overwritten, and can be tried again elsewhere.
    let (from, to) = (folder.path().join("library"), folder.path().join("copy"));
    std::fs::create_dir(&to).unwrap();
    std::fs::write(to.join("mine.txt"), "mine").unwrap();
    window.engine.send(Command::CopyLibrary { from: from.clone(), to: to.clone() });
    let view = window.until(|view| view.problem.is_some());
    assert!(view.problem.as_ref().unwrap().contains("already has something in it"));
    assert!(matches!(view.library, Library::Missing { .. }));

    std::fs::remove_file(to.join("mine.txt")).unwrap();
    window.engine.send(Command::CopyLibrary { from, to: to.clone() });
    let view = window.until(|view| view.library == Library::Open(to.clone()));
    assert!(view.problem.is_none());
}

#[test]
fn what_a_chat_goes_on_without_is_told_when_it_opens() {
    let folder = library();
    let root = folder.path().join("library");
    let damage = |file: &str| {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), "{ not json").unwrap();
    };
    let settings: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("settings.json")).unwrap()).unwrap();
    let mut settings = settings.as_object().unwrap().clone();
    settings.insert("globalLorebooks".into(), serde_json::json!(["Rumours"]));
    std::fs::write(root.join("settings.json"), serde_json::Value::Object(settings.clone()).to_string()).unwrap();
    damage("lorebooks/Rumours.json");

    // A book is missed, and nothing stops because of it.
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(root.clone()));
    let chat = window.chat(sample::LAMP_ROOM);
    let view = window.until(|view| view.problem.is_some());
    assert!(view.problem.as_ref().unwrap().contains("Rumours.json is damaged"), "{:?}", view.problem);
    assert_eq!(chat.blocked.as_deref(), Some("Choose a chat model to start writing."));

    // Without its preset or its card there is nothing to send, and it says which of them it is.
    let preset = settings["presetId"].as_str().unwrap();
    damage(&format!("presets/{preset}.json"));
    window.act(Act::Reload);
    let chat = window.until_chat(|chat| chat.blocked.as_deref() != Some("Choose a chat model to start writing."));
    assert_eq!(chat.blocked.as_deref(), Some("Your preset can't be read. Choose another one."));
    window.until(|view| view.problem.as_ref().is_some_and(|told| told.contains(preset) && told.contains("Rumours")));
    damage(&format!("characters/{}", chat.card));
    window.act(Act::Reload);
    window.until_chat(|chat| chat.blocked.as_deref() == Some("This character's card can't be read."));

    // Another chat has nothing to do with the card, and what is told follows the chat.
    window.chat(sample::FERRY_LOG);
    window.until(|view| view.problem.as_ref().is_some_and(|told| !told.contains(&*chat.card)));
}
