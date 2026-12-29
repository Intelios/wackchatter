//! How long the longest chats of a library take to get ready. Prints counts and times, never words.
//!
//!     WACKCHATTER_LIBRARY=<copy> cargo run --release -p wackchatter-engine --example opening_time

use std::sync::mpsc::channel;
use std::time::Instant;

use wackchatter_engine::{Command, Engine, Folders, Library, View};
use wackchatter_library::Whereabouts;

fn main() {
    let root = Whereabouts::find().map(|place| place.root()).expect("say which library in WACKCHATTER_LIBRARY");
    // Somewhere of its own, so that a run can be timed with and without it.
    let cache = std::env::var_os("WACKCHATTER_CACHE").map(std::path::PathBuf::from);
    let (wake, woken) = channel();
    let engine = Engine::start(Folders { cache, ..Folders::default() }, move || _ = wake.send(()));
    let mut seen = 0;
    let mut until = |ready: &dyn Fn(&View) -> bool| loop {
        if let Some((number, view)) = engine.newer(seen) {
            seen = number;
            if ready(&view) {
                return view;
            }
        }
        woken.recv().expect("the engine is running");
    };

    let start = Instant::now();
    engine.send(Command::OpenLibrary(root));
    until(&|view| matches!(view.library, Library::Open(_)));
    println!("open after {:.1?}", start.elapsed());
    let view = until(&|view| !view.chats.is_empty());
    println!("{} chats listed after {:.1?}", view.chats.len(), start.elapsed());

    let mut chats: Vec<_> = view.chats.iter().map(|line| &line.chat).collect();
    chats.sort_by_key(|chat| std::cmp::Reverse(chat.messages));
    for chat in chats.iter().take(6) {
        let times: Vec<_> = (0..3)
            .map(|_| {
                let start = Instant::now();
                engine.send(Command::OpenChat(chat.id.clone()));
                until(&|view| view.chat.as_ref().is_some_and(|open| *open.chat == *chat.id));
                format!("{:.1?}", start.elapsed())
            })
            .collect();
        println!("{:>6} messages: {}", chat.messages, times.join(", "));
    }
}
