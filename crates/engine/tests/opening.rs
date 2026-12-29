//! The engine on a made-up library, with nobody looking.

mod common;

use common::{Window, library};
use wackchatter_engine::{Act, Command, Folders, HiddenBy, Library, View};
use wackchatter_library::sample;
use wackchatter_story::palette::Speech;

#[test]
fn a_library_opens_with_everybody_and_no_chat() {
    let folder = library();
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("library")));
    let view = window.until(|view| view.heard > 0).clone();
    assert_eq!(view.library, Library::Open(folder.path().join("library")));
    assert!(view.chat.is_none() && view.beginning.is_none());
    assert_eq!((view.chats.len(), view.people.len()), (4, 3));
    // The one last used comes first, and each says what was said in it last.
    assert!(view.chats.iter().map(|line| line.chat.modified).is_sorted_by(|a, b| a >= b));
    let said = |chat: &str| &*view.chats.iter().find(|line| line.chat.id == chat).unwrap().said;
    assert!(said(sample::FERRY_LOG).starts_with("Seal it. "), "{}", said(sample::FERRY_LOG));
    assert_eq!(said(sample::FORM), "", "nobody says anything there");
    let hello = &view.people[0].hello;
    assert!(hello.starts_with("You're late, Sam. Which means the tide is early"), "{hello}");
}

#[test]
fn somebody_new_finds_out_what_could_come_along() {
    let folder = library();
    let (old, new) = (folder.path().join("library"), folder.path().join("Library of mine"));
    let mut window = Window::with(Folders { older: Some(old.clone()), ..Folders::default() });
    window.engine.send(Command::OpenLibrary(new.clone()));
    // One with nobody in it is made there, and works.
    let held = |view: &View| view.beginning.as_ref().and_then(|new| new.from_3x.as_ref()?.holds);
    let view = window.until(|view| held(view).is_some());
    assert_eq!((view.library.clone(), held(view)), (Library::Open(new.clone()), Some((3, 4))));
    assert_eq!(view.bench.name.as_deref(), Some("Default"));
    window.engine.send(Command::Set { place: "zoom".into(), value: 1.5.into() });
    window.engine.send(Command::CopyLibrary { from: old, to: new.clone() });
    let view = window.until(|view| view.chats.len() == 4 && view.library == Library::Open(new.clone()));
    assert!(view.beginning.is_none() && view.problem.is_none() && (view.desk.zoom - 1.5).abs() < 0.01);
}

#[test]
fn sillytavern_comes_along() {
    let folder = library();
    let (from, tavern) = (folder.path().join("library"), folder.path().join("SillyTavern"));
    let user = tavern.join("data/default-user");
    let put = |from: &str, to: &str| {
        let to = user.join(to);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(folder.path().join("library").join(from), to).unwrap();
    };
    put("characters/Mira Vale.png", "characters/Mira Vale.png");
    put("characters/Orsolya Reed.png", "characters/Orsolya Reed.png");
    put("backgrounds/harbour.png", "characters/no card.png");
    put(&format!("presets/{}.json", sample::LONG_EVENINGS), "OpenAI Settings/Mine.json");
    put(&format!("lorebooks/{}.json", sample::CAUSEWAY), "worlds/Sea.json");

    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("mine")));
    window.until(|view| view.beginning.as_ref().is_some_and(|new| new.from_3x.is_none()));
    window.engine.send(Command::ComeFromTavern(from.join("personas/avatars")));
    window.until(|view| view.problem.as_ref().is_some_and(|why| why.contains("no SillyTavern cards in avatars")));
    window.engine.send(Command::ComeFromTavern(tavern));
    let view = window.until(|view| view.arrived.is_some() && view.problem.is_some());
    assert_eq!(view.problem.as_deref(), Some("Not everything could be read: no card.png."));
    assert_eq!((view.arrived.as_ref().unwrap().parcels.len(), view.people.len()), (4, 2));
    assert!(view.beginning.is_none() && view.chats.is_empty());
    assert_eq!(*view.bench.names, ["Default".to_owned(), "Mine".into()]);
    assert_eq!((view.bench.name.as_deref(), &*view.desk.books), (Some("Default"), &["Sea".to_owned()][..]));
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
    // A folder that has something in it isn't written over, and can be tried again elsewhere.
    let (from, to) = (folder.path().join("library"), folder.path().join("copy"));
    std::fs::create_dir(&to).unwrap();
    std::fs::write(to.join("mine.txt"), "mine").unwrap();
    window.engine.send(Command::OpenLibrary(to.clone()));
    let taken = "already has something in it";
    let failed = |view: &View| matches!(&view.library, Library::Failed(why) if why.contains(taken));
    window.until(failed);
    window.engine.send(Command::CopyLibrary { from: from.clone(), to: to.clone() });
    let view = window.until(|view| view.problem.is_some());
    assert!(view.problem.as_ref().unwrap().contains(taken) && failed(view));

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
