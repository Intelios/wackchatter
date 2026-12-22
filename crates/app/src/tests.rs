//! The window as a whole, drawn without a screen.

mod cost;

use std::sync::Arc;

use rune::{Env, Runtime};
use wackchatter_engine::Row;

use crate::app::App;
use crate::scenes::SCENES;

/// The window showing a scene, settled.
fn window(scene: &str, size: (f32, f32)) -> Runtime<App> {
    let (_, make) = SCENES.iter().find(|(name, _)| *name == scene).expect("a scene");
    let mut app = App::new();
    make(&mut app);
    let mut window = crate::spec().with_init(move || app).headless_runtime(size, Env::new(true, 2.0));
    for frame in 0..90 {
        window.frame(f64::from(frame) / 60.0);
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
