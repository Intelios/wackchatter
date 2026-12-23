//! What `--snap` and the tests draw: made-up chats, read by the real engine.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use rune::Tx;
use wackchatter_engine::{ChatLine, Command, Engine, Folders, Live, Reasoning, Row, Stage, State, Transcript, View};
use wackchatter_library::sample;
use wackchatter_story::markdown::read_arriving;
use wackchatter_story::prompt::Kind;
use wackchatter_story::snippets::Snippet;

use crate::app::App;
use crate::chat::Part;
use crate::popup::Popup;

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
        app.popup = Some(Popup::Chats);
    }),
    ("waiting", |app| app.show(arriving(Stage::Waiting))),
    ("thinking", |app| app.show(arriving(Stage::Thinking))),
    ("writing", |app| app.show(arriving(Stage::Writing))),
    ("others", |app| app.show(elsewhere(read(sample::LAMP_ROOM, false)))),
    ("others in the list", |app| {
        app.show(elsewhere(read(sample::LAMP_ROOM, false)));
        app.popup = Some(Popup::Chats);
    }),
    ("lore", |app| {
        let mut view = elsewhere(arriving(Stage::Thinking));
        let live = open(&mut view).live.as_mut().map(Arc::make_mut).expect("a reply");
        live.lore = ["The thirteenth step", "Lamp oil", "The keeper's log", "Fog"].map(Into::into).into();
        app.show(view);
    }),
    ("editing", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        for (message, part) in [("lamp-14", Part::Words), ("lamp-15", Part::Words), ("lamp-16", Part::Thoughts)] {
            app.edit(&message.into(), part, &mut Tx::default());
            app.unfolded.insert(message.into());
        }
    }),
    ("more", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.popup = Some(Popup::More("lamp-16".into()));
        app.armed = Some("lamp-16".into());
    }),
    ("failed", |app| {
        let mut view = read(sample::LAMP_ROOM, false);
        let chat = open(&mut view);
        chat.rows = chat.rows[..chat.rows.len() - 1].into();
        chat.trouble = Some("OpenRouter took too long to answer (504). Try again in a moment.".into());
        chat.unsaved = Some("database or disk is full".into());
        app.show(view);
    }),
    ("line", |app| {
        compose(app, "*He sets the {{random::mug::lamp}} down.* \"Who else has a key? `4`, you said.\"", |_| ())
    }),
    ("commands", |app| compose(app, "/r", |chat| chat.guides = Arc::default())),
    ("macros", |app| compose(app, "Good {{ti", |chat| chat.guides = Arc::default())),
    ("refused", |app| {
        compose(app, "/persona Bram", |_| ());
        app.line.refuse("No persona matches \"Bram\".");
    }),
    ("impersonating", |app| {
        compose(app, "He goes up.", |chat| {
            chat.live = Some(Arc::new(Live {
                number: 1,
                kind: Kind::Impersonate,
                row: None,
                draft: Some("*He takes the stairs two at a time.* \"Mira?".into()),
                marks: Arc::default(),
                stage: Stage::Writing,
                words: 9,
                whole: false,
                since: Instant::now(),
                lore: Arc::default(),
            }));
        });
    }),
    ("quick commands", |app| {
        compose(app, "", |_| ());
        app.open_sheet(Popup::Commands, &mut Tx::default());
    }),
    ("quick command editor", |app| {
        compose(app, "", |_| ());
        app.open_sheet(Popup::EditCommands, &mut Tx::default());
    }),
    ("guides", |app| {
        compose(app, "", |_| ());
        app.open_sheet(Popup::Guides, &mut Tx::default());
    }),
    ("guidance", |app| {
        compose(app, "", |chat| chat.guides = [chat.guides[0].clone()].into());
        app.open_sheet(Popup::Guides, &mut Tx::default());
        app.line.unfold_guidance(&app.view.desk);
    }),
    ("ferry", |app| app.show(read(sample::FERRY_LOG, false))),
    ("long", |app| app.show(read(sample::LONG, false))),
    ("endless", |app| app.show(read(sample::ENDLESS, true))),
];

/// A chat somebody writes in, with this much written.
fn compose(app: &mut App, text: &str, change: fn(&mut Transcript)) {
    let snippet = |id: &str, name: &str, text: &str, on: bool| Snippet {
        id: id.into(),
        name: name.into(),
        text: text.into(),
        on,
    };
    let mut view = read(sample::LAMP_ROOM, false);
    let desk = Arc::make_mut(&mut view.desk);
    desk.commands = vec![
        snippet("1", "An ending", "Write an ending for this evening. Leave the lamp lit.", true),
        snippet("2", "", "[The weather turns. Say how it sounds from inside.]", true),
    ];
    let chat = open(&mut view);
    chat.blocked = None;
    chat.guides = [
        snippet("1", "Short replies", "Two paragraphs at most.", true),
        snippet("2", "Mira is tired", "{{char}} hasn't slept, and it shows in how she talks.", true),
        snippet("3", "Rain", "It is raining.", false),
    ]
    .into();
    change(chat);
    app.show(view);
    app.line.begin(text);
}

fn open(view: &mut View) -> &mut Transcript {
    Arc::make_mut(view.chat.as_mut().expect("a chat"))
}

/// With something going on in other chats.
fn elsewhere(mut view: View) -> View {
    let state = |chat: &str| match chat {
        sample::FERRY_LOG => State::Writing,
        sample::LONG => State::Unread,
        _ => State::Quiet,
    };
    view.chats = view.chats.iter().map(|line| ChatLine { state: state(&line.chat.id), ..line.clone() }).collect();
    view
}

/// The last reply of a chat, while it is still being written.
fn arriving(stage: Stage) -> View {
    const THOUGHTS: &str = "The user has been asked whether it is polite. Mira would take the question seriously, \
         because she takes everything about the thing on the stairs seriously.\n\nShe has seen it wipe its feet. \
         That detail should come first, before anything frightening.\n\nThen the lamp. It is nearly out, and she \
         has noticed, and she won't say so until Wren does. I should keep her calm and a little amused, and let the";
    let mut view = read(sample::LAMP_ROOM, false);
    let chat = open(&mut view);
    let mut rows = chat.rows.to_vec();
    let last = rows.pop().expect("a message");
    chat.rows = rows.into();
    let end = last.text.char_indices().map(|(at, _)| at).take_while(|at| *at < 430).last().unwrap_or_default();
    let written = if stage == Stage::Writing { &last.text[..end] } else { "" };
    let thought = Reasoning {
        text: THOUGHTS.into(),
        source: THOUGHTS.into(),
        pieces: Arc::default(),
        words: THOUGHTS.split_whitespace().count(),
    };
    let row = Row {
        text: written.into(),
        source: written.into(),
        pieces: [read_arriving(written)].into(),
        reasoning: (stage != Stage::Waiting).then_some(thought),
        ..Row::clone(&last)
    };
    chat.live = Some(Arc::new(Live {
        number: 1,
        kind: Kind::Send,
        row: Some(Arc::new(row)),
        draft: None,
        marks: [1].into(),
        stage,
        words: if stage == Stage::Writing { written.split_whitespace().count() } else { 34 },
        whole: false,
        since: Instant::now(),
        lore: Arc::default(),
    }));
    view
}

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
