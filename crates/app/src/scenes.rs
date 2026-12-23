//! What `--snap` and the tests draw: made-up chats, read by the real engine.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::time::Duration;

use wackchatter_engine::{Command, Engine, Folders, View};
use wackchatter_library::sample;

use crate::app::App;

pub type Scene = (&'static str, fn(&mut App));

pub const SCENES: &[Scene] = &[
    ("chat", |app| app.show(read(sample::LAMP_ROOM, false))),
    ("unfolded", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        let rows = app.view.chat.iter().flat_map(|chat| chat.rows.iter());
        app.unfolded = rows.filter(|row| row.reasoning.is_some()).map(|row| row.id.clone()).collect();
    }),
    ("chats", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.picking = true;
    }),
    ("ferry", |app| app.show(read(sample::FERRY_LOG, false))),
    ("long", |app| app.show(read(sample::LONG, false))),
    ("endless", |app| app.show(read(sample::ENDLESS, true))),
];

/// A made-up library with this chat open, and everything about it ready.
fn read(chat: &str, endless: bool) -> View {
    // Tests draw several at once.
    static SCENES: AtomicU32 = AtomicU32::new(0);
    let name = format!("wackchatter-scene-{}-{}", std::process::id(), SCENES.fetch_add(1, Ordering::Relaxed));
    let root = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&root);
    sample::write(&root, endless).expect("a made-up library");
    let (wake, woken) = channel();
    let engine = Engine::start(Folders::default(), move || _ = wake.send(()));
    engine.send(Command::OpenLibrary(root.clone()));
    engine.send(Command::OpenChat(chat.into()));
    let (mut seen, mut view) = (0, View::default());
    while !(view.background.picture.is_some()
        && !view.chats.is_empty()
        && view.chat.as_ref().is_some_and(|open| *open.chat == *chat))
    {
        woken.recv_timeout(Duration::from_secs(30)).expect("the engine went quiet");
        if let Some(newer) = engine.newer(seen) {
            (seen, view) = newer;
        }
    }
    // It writes down what it still has to on its way out.
    drop(engine);
    let _ = std::fs::remove_dir_all(&root);
    view
}
