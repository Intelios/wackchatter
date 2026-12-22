//! The engine on a made-up library, with nobody looking.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use wackchatter_engine::{Command, Engine, HiddenBy, Library, Picture, Transcript, View};
use wackchatter_library::sample;
use wackchatter_story::palette::Speech;

struct Window {
    engine: Engine,
    woken: Receiver<()>,
    seen: u64,
    view: View,
}

impl Window {
    fn new() -> Self {
        let (wake, woken) = channel();
        Self { engine: Engine::start(None, move || _ = wake.send(())), woken, seen: 0, view: View::default() }
    }

    /// Waits until the view is what a test is after.
    fn until(&mut self, ready: impl Fn(&View) -> bool) -> &View {
        while !ready(&self.view) {
            self.woken.recv_timeout(Duration::from_secs(20)).expect("the engine went quiet");
            if let Some((number, view)) = self.engine.newer(self.seen) {
                assert!(number > self.seen);
                (self.seen, self.view) = (number, view);
            }
        }
        &self.view
    }

    fn chat(&mut self, id: &str) -> std::sync::Arc<Transcript> {
        self.engine.send(Command::OpenChat(id.into()));
        let wanted = |view: &View| view.chat.as_ref().is_some_and(|chat| *chat.chat == *id);
        self.until(wanted).chat.clone().unwrap()
    }
}

fn library() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    sample::write(&folder.path().join("library"), false).unwrap();
    folder
}

#[test]
fn a_library_opens_on_the_chat_last_used() {
    let folder = library();
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("library")));
    let view = window.until(|view| !view.chats.is_empty()).clone();
    assert_eq!(view.library, Library::Open(folder.path().join("library")));
    assert!(matches!(&view.background.picture, Picture::File(path) if path.ends_with("harbour.png")));
    let first = &view.chats[0];
    let chat = view.chat.unwrap();
    assert_eq!((&*chat.chat, &*chat.title), (first.chat.id.as_str(), first.chat.title.as_str()));
    assert_eq!((chat.rows.len(), &*chat.character.name), (first.chat.messages, &*first.name));
    assert!(view.chats.iter().any(|line| &*line.name == "The Archivist"));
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
    let portrait = mira.portrait.as_ref().unwrap();
    assert_eq!(portrait.pixels.len(), (portrait.side * portrait.side * 4) as usize);
    assert!(matches!(&mira.colors.speech, Speech::Colors(colors) if colors.len() == 1));
    assert!(chat.rows.iter().filter(|row| !row.yours).all(|row| std::sync::Arc::ptr_eq(&row.speaker, mira)));
    assert!(chat.rows.iter().any(|row| row.reasoning.as_ref().is_some_and(|thinking| thinking.words > 3)));
    assert!(chat.rows.iter().any(|row| row.hidden == Some(HiddenBy::Hand)));
    assert!(chat.rows.iter().any(|row| row.ending.is_some()));
    assert!(chat.rows.iter().all(|row| row.sent.is_some()));
}

#[test]
fn only_a_row_that_changed_gets_a_new_number() {
    let folder = library();
    let mut window = Window::new();
    window.engine.send(Command::OpenLibrary(folder.path().join("library")));
    let before = window.chat(sample::LAMP_ROOM);
    let (at, row) = before.rows.iter().enumerate().rfind(|(_, row)| row.swipes > 1).unwrap();
    let to = (row.swipe + 1) % row.swipes;
    window.engine.send(Command::Swipe { message: row.id.clone(), to });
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
