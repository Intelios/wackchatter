//! The wing, the margin beside the chat, and Inspect in it.

use rune::Key;
use serde_json::json;
use wackchatter_engine::Command;
use wackchatter_library::sample::{LAMP_ROOM, LONG, LONG_EVENINGS};

use super::replies::Real;
use super::{copied, place, select};
use crate::margin::Tool;
use crate::popup::{Pane, Popup};

/// The reply before last of the long chat, and one from long ago.
const NEWEST: &str = "m598:0";
const OLD: &str = "m58:0";

impl Real {
    /// The long chat, with Inspect beside it.
    pub fn inspecting() -> Self {
        Self::inspecting_in((1680.0, 1050.0))
    }

    fn inspecting_in(size: (f32, f32)) -> Self {
        let mut real = Self::sized(LONG, &json!({ "revealReplies": "live", "presetId": LONG_EVENINGS }), size);
        real.open(Some(Tool::Inspect));
        real.until(|app| app.view.inspection.is_some());
        real.draw(60);
        real
    }

    pub fn open(&mut self, tool: impl Into<Option<Tool>>) {
        let tool = tool.into();
        self.window.update(|app, tx| app.open_tool(tool, tx));
    }

    /// Presses the first button whose name starts like this.
    fn press_like(&mut self, name: &str) {
        let elements = self.window.elements();
        let names = elements.iter().filter(|one| one.role == "button").filter_map(|one| one.label.as_deref());
        let name = names.into_iter().find(|label| label.starts_with(name)).expect("a button").to_owned();
        self.window.click_by_role("button", &name);
        self.draw(2);
    }

    /// Points at the middle of this.
    fn point_at(&mut self, key: &str) -> [f32; 2] {
        let [left, top, wide, tall] = self.place(key).unwrap_or_else(|| panic!("no {key}"));
        let at = [left + wide / 2.0, top + tall / 2.0];
        self.window.pointer_move(at[0], at[1]);
        self.draw(1);
        at
    }

    fn press_on(&mut self, key: &str) {
        let [x, y] = self.point_at(key);
        self.press_at(x, y);
    }

    pub fn tool(&self) -> Option<Tool> {
        self.window.state.margin.tool
    }

    /// The reply that is opened up.
    fn shown(&self) -> String {
        let elements = self.window.elements();
        let mut names = elements.iter().filter_map(|one| one.path.rsplit('/').next());
        names
            .find_map(|name| name.strip_prefix("reply ").filter(|name| !name.ends_with("-scroll-area")))
            .expect("one")
            .into()
    }
}

#[test]
fn a_tool_is_a_wing_of_the_island_while_somebody_is_there() {
    let mut real = Real::new(LONG);
    let [left, top, wide, tall] = real.place("island at rest").unwrap();
    let middle = top + tall / 2.0;
    // Folded away, nobody can mean it, and coming past where it lies brings nothing out.
    let folded = real.point_at("Inspect");
    assert!(folded[0] < left + wide + 24.0, "{folded:?}");
    real.window.pointer_move(left + wide + 14.0, middle);
    real.draw(60);
    assert!(real.place("Inspect").unwrap()[2] < 20.0);
    real.window.pointer_move(200.0, 600.0);
    real.draw(60);
    real.press_at(left + wide + 27.0, middle);
    assert_eq!(real.tool(), None);

    real.window.pointer_move(left + wide / 2.0, middle);
    real.draw(40);
    let out = real.place("Inspect").unwrap();
    assert!(out[0] > left + wide && out[2] == 38.0, "{out:?}");
    // It stays for as long as it takes to get there, even past the island's edge.
    real.window.pointer_move(left + wide + 4.0, top + tall + 20.0);
    real.draw(20);
    real.press_on("Inspect");
    assert_eq!(real.tool(), Some(Tool::Inspect));

    // Beside its tool it stays, and otherwise it folds.
    real.window.pointer_move(100.0, 600.0);
    real.draw(120);
    assert_eq!(real.place("Inspect").unwrap()[2], 38.0);
    real.press_on("Inspect");
    assert_eq!(real.tool(), None);
    real.window.pointer_move(100.0, 600.0);
    real.draw(20);
    assert_eq!(real.place("Inspect").unwrap()[2], 38.0);
    real.draw(60);
    assert!(real.place("Inspect").unwrap()[2] < 20.0);
}

#[test]
fn the_keyboard_gets_to_every_button() {
    let mut real = Real::new(LONG);
    let focused = |real: &Real| {
        let elements = real.window.elements();
        elements.iter().find(|one| one.focus_visible).and_then(|one| one.label.clone()).unwrap_or_default()
    };
    let field = real.field();
    real.window.click(&field);
    // On from the composer, and around to the island, which brings its wings out.
    let island = ["Chats", "Model: up. Change it", "Switch persona", "Search everything"];
    for name in ["Send"].into_iter().chain(island).chain([
        "Home",
        "Characters",
        "Lorebooks",
        "Personas",
        "Preset",
        "Memory",
        "Settings",
        "Inspect",
    ]) {
        real.key(Key::Tab, false);
        real.draw(40);
        assert_eq!(focused(&real), name);
    }
    real.key(Key::Enter, false);
    real.draw(2);
    assert_eq!(real.tool(), Some(Tool::Inspect));
}

#[test]
fn a_press_under_a_message_leaves_the_caret_where_it_was() {
    let mut real = Real::new(LONG);
    real.write("a");
    let [left, top, wide, tall] =
        real.window.elements().iter().find(|one| one.path.ends_with("/m599/#1/#1/Copy")).unwrap().rect;
    real.press_at(left + wide / 2.0, top + tall / 2.0);
    assert!(real.says("Copied"));
    real.type_in("b");
    assert_eq!(real.written(), "ab");
}

#[test]
fn the_chat_makes_room_for_a_tool_and_takes_it_back() {
    let mut real = Real::new(LONG);
    let composer = real.field();
    let places = |real: &Real| ["island at rest", "m599", &composer].map(|key| real.place(key).expect("it is there"));
    let middle = |[left, _, wide, _]: [f32; 4]| left + wide / 2.0;
    let before = places(&real);
    real.open(Some(Tool::Inspect));
    real.draw(1);
    // It is laid out for its new place at once, and drawn where it was.
    let start = places(&real);
    assert!((middle(start[0]) - middle(before[0])).abs() < 12.0, "{start:?} {before:?}");
    assert!((start[1][0] - before[1][0]).abs() < 12.0 && start[1][2] < before[1][2], "{start:?} {before:?}");
    real.draw(60);
    let after = places(&real);
    assert_eq!(real.place("margin"), Some([800.0, 0.0, 880.0, 1050.0]));
    // It is in the middle of the chat, or as near to that as the tools on its left let it be.
    let [left, _, wide, _] = after[0];
    let tools = real.place("Personas").map(|[left, _, wide, _]| left + wide).expect("the last of them");
    assert!(
        left >= 400.0 - wide / 2.0 - 1.0 && (left - tools < 30.0 || (middle(after[0]) - 400.0).abs() < 1.0),
        "{after:?}"
    );
    assert!(after.iter().all(|[left, _, wide, _]| *left >= 0.0 && left + wide <= 800.0), "{after:?}");

    real.window.click_by_role("button", "Close Inspect");
    real.draw(60);
    assert_eq!((real.tool(), real.place("margin")), (None, None));
    // Far down a long chat, the last bits of a number are lost on the way.
    let same = |(one, other): (&f32, &f32)| (one - other).abs() < 0.1;
    assert!(before.as_flattened().iter().zip(places(&real).as_flattened()).all(same), "{before:?}");
}

#[test]
fn the_chat_is_the_same_one_beside_a_tool() {
    let mut real = Real::new(LONG);
    real.write("a");
    real.window.wheel_xy(800.0, 500.0, 0.0, 2000.0);
    real.draw(60);
    // What is replaced fades away, and would be seen twice.
    let going = |real: &Real| {
        let elements = real.window.elements();
        elements.iter().find(|one| one.exiting && one.path.contains("chat-long-watch")).map(|one| one.path.clone())
    };
    // The messages on screen, from the top.
    let read = |real: &Real| -> Vec<String> {
        let elements = real.window.elements();
        let seen = elements.iter().filter(|one| one.rect[1] < 1050.0 && one.rect[1] + one.rect[3] > 60.0);
        seen.filter_map(|one| one.path.rsplit_once("/messages/")?.1.split('/').next().map(Into::into)).collect()
    };
    let before = read(&real);
    for tool in [Some(Tool::Inspect), None] {
        real.open(tool);
        real.draw(2);
        assert_eq!(going(&real), None);
        real.draw(60);
        let now = read(&real);
        assert!(before.iter().any(|message| now.contains(message)), "{before:?} {now:?}");
    }
    real.type_in("b");
    assert_eq!(real.written(), "ab");
}

#[test]
fn the_island_stays_clear_of_the_buttons_that_close_the_window() {
    let mut real = Real::inspecting_in((1280.0, 860.0));
    let left = |real: &Real, key: &str| real.place(key).expect("it is there")[0];
    // There is no room for it in the middle of what is left of the chat, and the left wing comes before it.
    let clear = |real: &Real, key: &str| {
        let (wing, island) = (left(real, "Home") - 8.0, left(real, key));
        assert!((wing - 92.0).abs() < 1.5 && island > wing + 50.0, "{wing} {island}");
    };
    clear(&real, "island at rest");
    real.window.click("chats");
    real.draw(60);
    clear(&real, "island of chats");
    real.key(Key::Escape, false);
    real.send("Go on.");
    let _asked = real.home.provider.asked();
    real.until_chat(|chat| chat.live.is_some());
    real.draw(60);
    clear(&real, "island writing");
    let writing = left(&real, "island writing");
    // It only ever glides from where it was.
    real.open(None);
    real.draw(1);
    assert!((left(&real, "island writing") - writing).abs() < 8.0, "{}", left(&real, "island writing"));
}

#[test]
fn escape_closes_the_nearest_thing_first() {
    let mut real = Real::inspecting();
    real.press("m599", "Edit");
    real.key(Key::Escape, false);
    assert!(real.window.state.edits.is_empty() && real.tool().is_some());
    real.window.click("chats");
    real.draw(2);
    assert_eq!(real.window.state.popup, Some(Popup::Island(Pane::Cast)));
    real.key(Key::Escape, false);
    assert!(real.window.state.popup.is_none() && real.tool().is_some());
    real.write("/");
    assert!(real.has_button("Close Inspect"));
    real.key(Key::Escape, false);
    assert!(real.tool().is_some());
    real.key(Key::Escape, false);
    assert_eq!(real.tool(), None);
}

#[test]
fn a_reply_is_picked_from_the_list_and_from_the_strip() {
    let mut real = Real::inspecting();
    assert_eq!(real.shown(), NEWEST);
    real.press_on("try m580:0");
    real.until(|app| {
        app.view.inspection.as_ref().is_some_and(|one| one.look != wackchatter_engine::inspect::Look::Newest)
    });
    assert_eq!(real.shown(), "m580:0");
    // A column of the strip lights up under the pointer.
    real.point_at("column 29");
    assert_eq!(real.window.state.inspect.pointed(), Some(29));
    real.window.pointer_move(100.0, 600.0);
    real.draw(1);
    assert_eq!(real.window.state.inspect.pointed(), None);
    // The rows are the ones around it, wherever it is.
    real.press_like("#30, ");
    assert_eq!(real.shown(), OLD);
    for one in real.window.elements() {
        let name = one.path.rsplit('/').next().unwrap();
        if name.starts_with("try ") {}
    }
    assert!(real.place(&format!("try {OLD}")).is_some() && real.place(&format!("try {NEWEST}")).is_none());

    // It stays while others are written, and the newest one is followed.
    let count = real.chat().rows.len();
    real.send("Go on.");
    let mut asked = real.home.provider.asked();
    real.until_chat(|chat| chat.live.is_some());
    real.draw(2);
    assert_eq!(real.shown(), OLD);
    asked.say("There.");
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none() && chat.rows.len() == count + 2);
    real.press_like("#301, ");
    assert_ne!(real.shown(), OLD);
}

#[test]
fn a_reply_can_be_looked_at_while_it_is_written() {
    let mut real = Real::inspecting();
    real.send("Go on.");
    let mut asked = real.home.provider.asked();
    real.until(|app| app.view.inspection.as_ref().is_some_and(|one| one.turns.len() == 301 && one.sheet.is_some()));
    real.draw(2);
    assert!(real.says("Reply 301 · Orsolya Reed") && real.says("being written…"));
    assert!(real.says("Its timeline appears when it finishes.") && real.has_button("Main prompt, 308 tokens"));
    let shown = real.shown();
    asked.say("There.");
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());
    real.until(|app| {
        app.view.inspection.as_ref().is_some_and(|one| one.turns.last().is_some_and(|turn| turn.main().total.is_some()))
    });
    real.draw(2);
    // It is the same one, with everything that was unfolded.
    assert_eq!(real.shown(), shown);
    assert!(real.says("finished") && !real.says("being written…") && real.says("Building the prompt"));
    assert!(!real.says("fired"), "there is no book to look in");
}

#[test]
fn what_was_sent_unfolds_and_is_copied() {
    let mut real = Real::inspecting();
    real.send("Go on.");
    let mut asked = real.home.provider.asked();
    asked.say("There.");
    asked.end("stop");
    real.until(|app| app.view.inspection.as_ref().is_some_and(|one| one.sheet.is_some()));
    real.until_chat(|chat| chat.live.is_none());
    real.draw(60);

    // A long part is cut into pieces, and copied as one text.
    let sheet = real.window.state.view.inspection.as_ref().and_then(|one| one.sheet.clone()).unwrap();
    let block = sheet.blocks.iter().position(|block| block.name == "Worn-out Phrases").unwrap();
    let words = &*sheet.blocks[block].lines[0].text;
    assert!(words.len() > 5000);
    real.press_on(&format!("part {block}"));
    real.draw(30);
    real.window.wheel_xy(1300.0, 800.0, 0.0, -300.0);
    real.draw(60);
    let texts: Vec<_> = real
        .window
        .elements()
        .iter()
        .filter_map(|one| {
            let name = one.path.split('/').find(|name| name.starts_with(&format!("text {block} ")))?;
            Some(name.to_owned())
        })
        .collect();
    let (first, second) = (&texts[0], texts.iter().find(|name| **name != texts[0]).expect("a second piece"));
    let [from, to] = [first, second].map(|row| place(&real.window, row, &row.replace("text", "piece")));
    select(&mut real.window, from, to);
    let copied_words = copied(&mut real.window);
    let cut: usize = second.rsplit(' ').next().and_then(|at| at.parse().ok()).expect("where it begins");
    assert!(words.starts_with(&copied_words) && copied_words.len() > cut, "{copied_words}");

    let clipboard = rune::clipboard::memory();
    real.window.use_clipboard(&clipboard);
    real.press("margin", "Copy");
    assert!(real.has_button("Copied"));
    let all = clipboard.text().unwrap().to_string();
    assert!(
        all.starts_with("[system]\n") && all.contains("\n\n[user]\nGo on.\n\n[system]\n"),
        "{}",
        &all[all.len() - 200..]
    );
    real.draw(100);
    assert!(!real.has_button("Copied"));
    real.press("margin", "Raw");
    real.press("margin", "Copy");
    assert_eq!(clipboard.text().unwrap().to_string(), *sheet.raw);
}

#[test]
fn another_chat_has_its_own_replies() {
    let mut real = Real::inspecting();
    real.press_on("try m580:0");
    real.draw(2);
    real.window.state.send(Command::OpenChat(LAMP_ROOM.into()));
    real.until_chat(|chat| *chat.chat == *LAMP_ROOM);
    real.draw(2);
    assert!(real.says("No replies yet.") && real.says("0 replies in this chat"));
    real.window.state.send(Command::OpenChat(LONG.into()));
    real.until_chat(|chat| *chat.chat == *LONG);
    real.until(|app| app.view.inspection.as_ref().is_some_and(|one| !one.turns.is_empty()));
    real.draw(2);
    assert_eq!(real.shown(), NEWEST);
}

/// Rune slides what a click changes, and so do we. With both, everything began as far on the wrong side as it had
/// to go.
#[test]
fn what_makes_room_for_a_tool_goes_there_by_the_shortest_way() {
    for home in [false, true] {
        for tool in [Tool::Characters, Tool::Settings] {
            let mut real = Real::sized(LAMP_ROOM, &json!({}), (1280.0, 860.0));
            if home {
                real.window.update(|app, tx| app.go_home(tx));
            }
            let island = real.place("island at rest").unwrap();
            real.window.pointer_move(island[0] + island[2] / 2.0, island[1] + 20.0);
            real.draw(90);
            let moves = ["island at rest", if home { "in front" } else { "messages" }];
            for opens in [true, false] {
                let before = moves.map(|key| real.place(key).unwrap()[0]);
                let [x, y, ..] = real.place(tool.name()).unwrap();
                real.window.pointer_move(x + 19.0, y + 19.0);
                real.window.pointer_down(x + 19.0, y + 19.0);
                real.window.pointer_up(x + 19.0, y + 19.0);
                let went: Vec<_> = (0..90)
                    .map(|_| {
                        real.draw(1);
                        moves.map(|key| real.place(key).unwrap()[0])
                    })
                    .collect();
                assert_eq!(real.tool(), opens.then_some(tool));
                for (at, key) in moves.iter().enumerate() {
                    let (from, to) = (before[at], went[89][at]);
                    let mut last = from;
                    for step in &went {
                        // Never back, and never past the end.
                        let on = (step[at] - last) * (to - from).signum();
                        let past = (step[at] - to) * (to - from).signum();
                        assert!(on > -1.0 && past < 1.0, "{key} from {from} to {to} was at {last}, then {}", step[at]);
                        last = step[at];
                    }
                }
            }
        }
    }
}
