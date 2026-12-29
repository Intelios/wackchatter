//! What a browser gave for nothing: zoom, the menu under a right click, and files let go anywhere.

use std::path::PathBuf;

use rune::Key;
use serde_json::json;
use wackchatter_library::Parcel;
use wackchatter_library::sample::{self, LAMP_ROOM, LONG};

use super::replies::Real;
use crate::app::App;
use crate::margin::Tool;

/// The middle of the chat, over nothing that takes files itself.
const MIDDLE: (f32, f32) = (640.0, 500.0);

impl Real {
    pub fn secondary(&mut self, key: &str) -> Vec<String> {
        let (x, y) = self.window.find(key).unwrap_or_else(|| panic!("{key} isn't there"));
        self.window.secondary_down(x, y);
        self.window.secondary_up(x, y);
        self.draw(1);
        let menu = self.window.popup_menu().expect("a menu");
        let offers =
            ["copy message", "edit", "reply", "another", "continue", "new", "about", "branch", "hide", "delete"];
        offers
            .iter()
            .filter(|id| menu.find(id).is_some_and(|item| item.is_enabled()))
            .map(|&id| id.to_owned())
            .collect()
    }

    pub fn picks(&mut self, id: &str) {
        self.window.resolve_popup(Some(id)).expect("an open menu");
        self.draw(1);
    }

    fn holds(&mut self, files: &[PathBuf], at: Option<(f32, f32)>) {
        match at {
            Some(at) => self.window.drag_files(files.to_vec(), Some(at)),
            None => self.window.drag_files(Vec::new(), None),
        }
        self.draw(1);
    }
}

#[test]
fn everything_is_drawn_larger_and_as_it_was_again() {
    let mut real = Real::sized(LAMP_ROOM, &json!({}), (1280.0, 860.0));
    let width = |real: &Real| real.window.state.window.get();
    assert_eq!(width(&real), 1280.0);
    real.key(Key::Command('='), true);
    real.until(|app| app.view.desk.zoom == 1.1);
    real.draw(1);
    assert!((width(&real) - 1280.0 / 1.1).abs() < 0.5, "it is as wide as it is at once: {}", width(&real));
    assert!(real.says("110%"));
    for _ in 0..3 {
        real.key(Key::Command('='), true);
        real.draw(5);
    }
    real.until(|app| app.view.desk.zoom == 1.75);
    real.draw(60);
    // Nothing is left of the chat with less room than this.
    real.key(Key::Command('='), true);
    real.until(|app| app.view.desk.zoom == 2.0);
    real.key(Key::Command('='), true);
    real.draw(30);
    assert_eq!(real.window.state.view.desk.zoom, 2.0);
    real.key(Key::Command('0'), true);
    real.until(|app| app.view.desk.zoom == 1.0);
    real.draw(1);
    assert_eq!(width(&real), 1280.0);
}

#[test]
fn a_window_that_gets_narrow_is_drawn_smaller_and_not_cut_off() {
    let mut real = Real::sized(LAMP_ROOM, &json!({ "zoom": 2.0 }), (1280.0, 860.0));
    assert_eq!(real.window.state.window.get(), 640.0);
    real.window.set_viewport((760.0, 860.0), 2.0);
    real.draw(3);
    assert!((real.window.state.window.get() - 560.0).abs() < 0.5, "{}", real.window.state.window.get());
}

#[test]
fn a_right_click_offers_what_the_buttons_do() {
    let mut real = Real::new(LAMP_ROOM);
    let last = real.chat().rows.last().unwrap().clone();
    let id = last.id.to_string();
    let all = ["copy message", "edit", "reply", "another", "continue", "branch", "hide", "delete"];
    assert!(!last.yours);
    assert_eq!(real.secondary(&id), all);
    real.picks("hide");
    real.until_chat(|chat| chat.rows.last().unwrap().hidden.is_some());
    real.secondary(&id);
    real.picks("hide");
    real.until_chat(|chat| chat.rows.last().unwrap().hidden.is_none());
    real.secondary(&id);
    let before = real.chat().rows.len();
    real.picks("delete");
    real.until_chat(|chat| chat.rows.len() == before - 1);
}

#[test]
fn files_go_where_they_belong() {
    let mut real = Real::new(LAMP_ROOM);
    let folder = tempfile::tempdir().unwrap();
    let from = folder.path().join("library");
    sample::write(&from, false).unwrap();
    let card = from.join("characters/Mira Vale.png");
    let book = from.join(format!("lorebooks/{}.json", sample::CAUSEWAY));
    let letter = folder.path().join("letter.txt");
    std::fs::write(&letter, "Dear Ada,").unwrap();

    let files = [card.clone(), book.clone(), letter.clone()];
    real.holds(&files, Some(MIDDLE));
    real.until(|app| app.view.offer.is_some());
    real.draw(30);
    let offer = real.window.state.view.offer.clone().unwrap();
    let kinds: Vec<_> = offer.parcels.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(kinds, [Parcel::Character, Parcel::Lorebook, Parcel::Unknown]);
    assert!(real.says("Joins your characters") && real.says("Nothing WackChatter can read"));

    // Taken away again, nothing has happened.
    real.holds(&files, None);
    real.until(|app| app.view.offer.is_none());
    real.draw(30);
    assert!(!real.says("Joins your characters"));
    let people = real.window.state.view.people.len();

    real.holds(&files, Some(MIDDLE));
    real.window.drop_files(files.to_vec(), Some(MIDDLE));
    real.until(|app| app.view.people.len() == people + 1 && app.view.arrived.is_some());
    real.draw(30);
    assert!(real.says("letter.txt is nothing WackChatter can read."));
    assert!(real.says("Imported 1 character, 1 lorebook"));
    assert!(!real.window.state.drops.over && real.window.state.view.offer.is_none());
}

#[test]
fn a_picture_let_go_on_a_personas_portrait_is_the_portrait() {
    let mut real = Real::new(LAMP_ROOM);
    let folder = tempfile::tempdir().unwrap();
    let from = folder.path().join("library");
    sample::write(&from, false).unwrap();
    let picture = from.join("backgrounds/harbour.png");
    real.open(Tool::Personas);
    real.draw(60);
    real.click("Edit Wren");
    real.draw(60);
    let portrait = |app: &App| {
        let wren = app.view.desk.personas.iter().find(|one| *one.id == *"wren").unwrap();
        wren.who.portrait.as_ref().map(std::sync::Arc::as_ptr)
    };
    let at = real.window.find("portrait").expect("a portrait");
    let hung = real.window.state.view.background.name.clone();
    let was = portrait(&real.window.state);
    real.holds(std::slice::from_ref(&picture), Some(at));
    real.draw(5);
    assert!(!real.window.state.drops.over, "the window leaves it to the portrait");
    real.window.drop_files(vec![picture], Some(at));
    real.until(|app| portrait(app) != was);
    assert_eq!(real.window.state.view.background.name, hung);
}

/// Nothing is drawn there, so nobody can see that it is missing.
#[test]
fn the_ways_out_stand_on_one_line_with_the_macs_buttons() {
    let mut real = Real::new(LAMP_ROOM);
    real.window.update(|app, tx| app.list_sessions(None, tx));
    for zooms_in in [false, true, true] {
        if zooms_in {
            real.window.update(|app, tx| app.zoom_by(1, tx));
        }
        real.draw(60);
        let [_, y, _, tall] = real.rect("way Home");
        let zoom = real.window.state.zoomed.get();
        assert!(((y + tall / 2.0) * zoom - crate::BAR / 2.0).abs() < 0.6, "at {zoom}: {y}");
    }
    assert!(real.window.state.zoomed.get() > 1.0);
}

#[test]
fn the_scroll_bar_can_be_taken_at_the_very_top_too() {
    let mut real = Real::sized(LONG, &json!({}), (1680.0, 1050.0));
    // Where the chat's own is, not the one of what stands beside it.
    let bar = |real: &Real| {
        let elements = real.window.elements();
        let ours = elements.iter().find(|one| one.path.contains("/chat-") && one.path.ends_with("/thumb"));
        ours.map(|one| one.rect).expect("a bar")
    };
    for tool in [None, Some(Tool::Settings), Some(Tool::Characters)] {
        real.open(tool);
        real.draw(60);
        let (left, room) = real.window.state.margin.room(1680.0);
        let middle = left + room / 2.0;
        real.window.wheel(middle, 500.0, 1e8);
        real.draw(5);
        let x = left + room - 6.0;
        real.window.pointer_move(x, 14.0);
        real.draw(20);
        assert!(bar(&real)[1] < 14.0, "at the top: {:?}", bar(&real));
        real.window.pointer_down(x, 14.0);
        for step in 1..=20 {
            real.window.pointer_move(x, 14.0 + 20.0 * step as f32);
            real.draw(1);
        }
        real.window.pointer_up(x, 414.0);
        real.draw(5);
        assert!(bar(&real)[1] > 300.0, "beside {tool:?}: {:?}", bar(&real));
        assert_eq!(real.window.take_titlebar_action(), None, "the window stays where it is");
        real.window.pointer_move(middle, 500.0);
        real.draw(5);
    }
}

#[test]
fn the_top_of_the_window_is_its_title_bar() {
    let mut real = Real::new(LAMP_ROOM);
    let twice = |real: &mut Real, x: f32| {
        // Not the second click of the one before.
        real.draw(60);
        for _ in 0..2 {
            real.window.pointer_down(x, 14.0);
            real.window.pointer_up(x, 14.0);
        }
        real.window.take_titlebar_action()
    };
    let zooms = Some(rune::TitlebarAction::DoubleClick);
    for x in [120.0, 400.0, 1500.0] {
        assert_eq!(twice(&mut real, x), zooms, "in a chat, at {x}");
    }
    // Whatever stands beside the chat has the window's top too.
    for (tool, x) in [(Tool::Characters, 200.0), (Tool::Settings, 1500.0)] {
        real.open(tool);
        real.draw(60);
        assert_eq!(twice(&mut real, x), zooms, "above {tool:?}");
    }
    real.open(None);
    real.window.update(|app, tx| app.go_home(tx));
    real.draw(60);
    assert_eq!(twice(&mut real, 300.0), zooms, "at home");
    // A press that goes somewhere takes the window along.
    real.draw(60);
    real.window.pointer_down(300.0, 14.0);
    real.window.pointer_move(330.0, 40.0);
    assert_eq!(real.window.take_titlebar_action(), Some(rune::TitlebarAction::Drag));
}
