//! The window as a whole, drawn without a screen.

mod arena;
mod characters;
mod cocreators;
#[path = "../../engine/tests/common/mod.rs"]
mod common;
mod cost;
mod find;
mod home;
mod inspect;
mod island;
mod line;
mod links;
mod lorebooks;
mod memory;
mod menu;
mod models;
mod personas;
mod preset;
mod reader;
mod replies;
mod settings;
mod spelling;
mod studio;
mod window;

use std::sync::Arc;

use rune::text::{RichLayoutOptions, measure_lines_styled, measure_styled};
use rune::{Env, Key, KeyEvent, Mods, Runtime, TextStyle};
use wackchatter_engine::{Row, View};

use crate::app::App;
use crate::chat::{Way, balanced};
use crate::scenes::SCENES;
use crate::theme::{body, display};

/// How long a frame takes, which is what a window without a screen has to be told.
const FRAME: f64 = 1.0 / 60.0;

/// The window showing a scene, settled.
fn window(scene: &str, size: (f32, f32)) -> Runtime<App> {
    let (_, make) = SCENES.iter().find(|(name, _)| *name == scene).expect("a scene");
    let mut app = App::new();
    make(&mut app);
    let window = crate::wired(crate::spec().with_init(move || app));
    let mut window = window.headless_runtime(size, Env::new(true, 2.0));
    for _ in 0..90 {
        window.frame(FRAME);
    }
    window
}

/// How tall every message of a scene's chat is, all its pieces together.
fn heights(scene: &str) -> Vec<f32> {
    // Tall enough for the whole chat, so every row is there to measure.
    let window = window(scene, (1680.0, 12_000.0));
    let chat = window.state.view.chat.clone().expect("a chat");
    let elements = window.elements();
    let height = |name: String| {
        let found = elements.iter().find(|element| element.key.as_deref() == Some(&*name));
        found.unwrap_or_else(|| panic!("no {name}")).target[3]
    };
    let whole = |row: &Arc<Row>| {
        let rest = (1..row.pieces.len()).map(|piece| height(format!("{}/{piece}", row.id)));
        height(row.id.to_string()) + rest.sum::<f32>()
    };
    chat.rows.iter().map(whole).collect()
}

/// As 3.3 measured them in Chromium, in a window as wide, with
///     [...document.querySelectorAll('.w3-msg')].map((row) => row.getBoundingClientRect().height)
#[test]
fn a_message_takes_the_room_it_did_in_3_x() {
    const LAMP_ROOM: [f32; 17] = [
        321.91, 181.95, 328.91, 155.07, 469.82, 155.07, 500.28, 220.02, 473.66, 155.07, 256.96, 155.07, 127.07, 208.82,
        359.98, 155.07, 386.85,
    ];
    const FERRY_LOG: [f32; 6] = [928.76, 155.07, 1073.21, 273.77, 2316.2, 127.07];
    let mut wrong = Vec::new();
    for (scene, before) in [("chat", &LAMP_ROOM[..]), ("ferry", &FERRY_LOG)] {
        for (row, (now, before)) in heights(scene).into_iter().zip(before).enumerate() {
            if (now - before).abs() > 0.6 {
                wrong.push(format!("in {scene}, message {row} is {now:.2} tall and was {before:.2}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A family that Rune can't find is one it says nothing about. Measured in Chromium.
#[test]
fn names_are_set_in_their_own_letters() {
    let _fonts = window("ferry", (1680.0, 1050.0));
    let wide = |style| measure_styled("Orsolya Reed", &[], &[], style, None, RichLayoutOptions::new()).0;
    let small = wide(display(15.0, 650.0));
    let large = wide(TextStyle { tracking: -0.45, ..display(30.0, 750.0) });
    assert!((small - 96.76).abs() < 0.2 && (large - 186.73).abs() < 0.2, "{small} and {large}");
}

/// Chromium breaks it at the same place.
#[test]
fn the_lines_of_a_heading_are_about_as_long_as_each_other() {
    let _fonts = window("ferry", (1680.0, 1050.0));
    let text = "Mira Vale keeps the lamp room of a lighthouse that no ship has needed for thirty years, \
                and she lights it anyway.";
    let style = body(14.5, 400.0);
    let width = balanced(text, style, 579.42);
    let lines = measure_lines_styled(text, &[], style, Some(width), RichLayoutOptions::new());
    let lines: Vec<_> = lines.into_iter().map(|(line, _)| text[line].trim_end()).collect();
    assert_eq!(
        lines,
        [
            "Mira Vale keeps the lamp room of a lighthouse that no",
            "ship has needed for thirty years, and she lights it anyway."
        ]
    );
}

/// A view with another take of a message showing, as the engine sends it.
fn with_take(view: &View, message: &str, take: usize) -> View {
    let mut view = view.clone();
    let chat = view.chat.as_mut().map(Arc::make_mut).expect("a chat");
    let turned = |row: &Arc<Row>| {
        let mut row = Row::clone(row);
        if *row.id == *message {
            (row.swipe, row.revision) = (take, u64::MAX - take as u64);
        }
        Arc::new(row)
    };
    chat.rows = chat.rows.iter().map(turned).collect();
    view
}

#[test]
fn another_take_comes_in_from_its_side_when_it_was_asked_for() {
    let mut app = App::new();
    (SCENES[0].1)(&mut app);
    let first = with_take(&app.view, "lamp-16", 0);
    let second = with_take(&app.view, "lamp-16", 1);
    let id: Arc<str> = "lamp-16".into();
    let turned = |app: &App| app.turned("lamp-16").map(|turn| ("lamp-16".to_owned(), turn.count, turn.way));

    // One that turns up on its own is only shown.
    app.show(first.clone());
    app.show(second.clone());
    assert_eq!(turned(&app), None);

    app.unfold(&id);
    app.turn(&id, 1, 0);
    app.show(second.clone());
    assert_eq!(turned(&app), None, "it isn't there yet");
    assert!(app.unfolded.contains(&id));
    app.show(first.clone());
    assert_eq!(turned(&app), Some(("lamp-16".into(), 1, Way::Previous)));
    assert!(!app.unfolded.contains(&id), "another take has other thoughts");
    app.turn(&id, 0, 1);
    app.show(second);
    assert_eq!(turned(&app), Some(("lamp-16".into(), 2, Way::Next)));

    let mut another = first;
    another.chat.as_mut().map(Arc::make_mut).expect("a chat").chat = "another".into();
    app.show(another);
    assert_eq!(turned(&app), None);
}

/// Where a text of a message is: its left, its top, its width and its height.
fn place(window: &Runtime<App>, row: &str, text: &str) -> [f32; 4] {
    let elements = window.elements();
    let found = elements.iter().find(|element| {
        let mut path = element.path.rsplit('/');
        path.next() == Some(text) && element.path.split('/').any(|part| part == row)
    });
    found.unwrap_or_else(|| panic!("no {text} in {row}")).rect
}

/// Selects from the start of the first line of one text to the end of another's.
fn select(window: &mut Runtime<App>, from: [f32; 4], to: [f32; 4]) {
    window.pointer_down(from[0] + 1.0, from[1] + 12.0);
    window.frame(FRAME);
    window.pointer_move(to[0] + to[2] - 1.0, to[1] + 12.0);
    window.frame(FRAME);
    window.pointer_up(to[0] + to[2] - 1.0, to[1] + 12.0);
    window.frame(FRAME);
}

fn copied(window: &mut Runtime<App>) -> String {
    let clipboard = rune::clipboard::memory();
    window.use_clipboard(&clipboard);
    window.key(KeyEvent { key: Key::Text("c".into()), mods: Mods { cmd: true, ..Mods::default() } });
    window.frame(FRAME);
    clipboard.text().map(|text| text.to_string()).unwrap_or_default()
}

#[test]
fn copying_across_messages_says_who_spoke() {
    const BOTH: &str = "Wren: 😶‍🌫️ \"Is it polite?\" 灯台守は、静かに笑った。 «Да», שלום 🏴󠁧󠁢󠁷󠁬󠁳󠁿\n\n\
         Mira Vale: \"Polite,\" Mira repeats, trying it out. \"It wiped its feet.\"";
    let mut window = window("chat", (1680.0, 1050.0));
    let (question, answer) = (place(&window, "lamp-15", "t0"), place(&window, "lamp-16", "t0"));
    select(&mut window, question, answer);
    assert_eq!(copied(&mut window), BOTH);

    // What is selected stays so while the chat changes elsewhere, as it does while a reply is written.
    let view = with_take(&window.state.view, "lamp-2", 0);
    window.update(|app, _| app.show(view));
    window.frame(FRAME);
    assert_eq!(copied(&mut window), BOTH);

    // Out of one message, only the words. A drag that starts inside an existing selection drags it out, so clear first.
    window.update(|_, tx| tx.clear_text_selection());
    window.frame(FRAME);
    select(&mut window, answer, answer);
    assert_eq!(copied(&mut window), "\"Polite,\" Mira repeats, trying it out. \"It wiped its feet.\"");
}

#[test]
fn the_list_of_chats_closes_on_escape_and_on_a_press_beside_it() {
    let mut window = window("chat", (1680.0, 1050.0));
    window.click("chats");
    window.frame(FRAME);
    assert!(window.state.popup.is_some());
    window.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    window.frame(FRAME);
    assert!(window.state.popup.is_none());
    window.click("chats");
    window.frame(FRAME);
    window.pointer_down(200.0, 800.0);
    window.pointer_up(200.0, 800.0);
    window.frame(FRAME);
    assert!(window.state.popup.is_none());
}

#[test]
fn a_still_window_draws_nothing() {
    for scene in ["chat", "ferry", "unfolded", "home of a few", "welcome"] {
        assert!(!window(scene, (1680.0, 1050.0)).animating(), "{scene} goes on moving");
    }
}
