//! The characters: everybody in their folders, and a page about each of them.

use rune::Key;
use serde_json::json;
use wackchatter_library::sample::{self, LAMP_ROOM};

use super::replies::Real;
use crate::app::App;
use crate::margin::Tool;

const HOURS: &str = "Small hours";

impl Real {
    /// A chat with Mira, and the characters beside it.
    fn meeting() -> Self {
        let mut real = Self::sized(LAMP_ROOM, &json!({ "revealReplies": "live" }), (1280.0, 860.0));
        real.open(Tool::Characters);
        real.draw(60);
        real
    }

    /// Everybody and every folder on the list, from the top down.
    fn listed(&self) -> Vec<String> {
        let elements = self.window.elements();
        let buttons = elements.iter().filter(|one| one.role == "button" && !one.exiting);
        let mut lines: Vec<_> = buttons
            .filter_map(|one| {
                let label = one.label.as_deref()?;
                let folder = one.path.contains("unfold ").then(|| format!("[{label}]"));
                Some((one.rect[1], folder.or_else(|| label.strip_prefix("Chat with ").map(str::to_owned))?))
            })
            .collect();
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        lines.into_iter().map(|(_, line)| line).collect()
    }

    #[track_caller]
    fn until_listed(&mut self, lines: &[&str]) {
        let is = lines.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>();
        for _ in 0..200 {
            self.until(|_| true);
            if self.listed() == is {
                self.draw(30);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{:?}, and not {is:?}", self.listed());
    }

    /// The middle of the button with this name.
    fn middle(&self, button: &str) -> [f32; 2] {
        let elements = self.window.elements();
        let one = elements.iter().find(|one| one.role == "button" && one.label.as_deref() == Some(button));
        let [left, top, wide, tall] = one.unwrap_or_else(|| panic!("no {button}")).rect;
        [left + wide / 2.0, top + tall / 2.0]
    }

    /// Picks something from the menu of a folder.
    fn do_with(&mut self, folder: &str, what: &str) {
        self.click(&format!("Actions for {folder}"));
        self.window.click_by_role("menuitem", what);
        self.draw(2);
    }

    fn folder_of(&self, card: &str) -> String {
        self.window.state.person(card).expect("somebody").facts.folder.clone()
    }
}

#[test]
fn everybody_is_in_their_folder() {
    let mut real = Real::meeting();
    assert!(real.says("Characters") && real.says("3 in your library"));
    assert_eq!(real.listed(), ["[Small hours, 1]", "The Archivist", "Mira Vale", "Orsolya Reed"]);
    real.click("Small hours, 1");
    real.until_listed(&["[Small hours, 1]", "Mira Vale", "Orsolya Reed"]);

    real.window.click("search characters");
    real.type_in("#archive");
    real.draw(30);
    // Found, somebody says where they are, and no folder hides them.
    assert_eq!(real.listed(), ["The Archivist"]);
    assert!(real.says("Small hours · made up · archive"));
    real.type_in(" nobody");
    real.draw(30);
    assert!(real.says("No characters match “#archive nobody”."));
    real.key(Key::Escape, false);
    real.draw(30);
    assert!(real.window.state.margin.tool.is_some());
    assert_eq!(real.listed().len(), 3);

    real.click("Chat with Orsolya Reed");
    real.until_chat(|chat| *chat.card == *"Orsolya Reed.png");
    assert!(real.window.state.margin.tool.is_some(), "the list stays");
}

#[test]
fn back_from_a_card_keeps_the_list_in_place() {
    let mut real = Real::prepared(LAMP_ROOM, &json!({}), (1280.0, 670.0), |root| sample::village(root).unwrap());
    real.open(Tool::Characters);
    real.draw(60);
    let button = "About Dagny Holt";
    let top = real.middle(button);
    real.window.wheel(180.0, 350.0, -250.0);
    real.draw(60);
    let here = real.middle(button);
    assert!(here[1] < top[1] - 100.0, "{top:?} to {here:?}");
    for escape in [false, true] {
        real.press_at(here[0], here[1]);
        real.until(|app| app.view.sheet.is_some());
        real.draw(60);
        if escape {
            real.key(Key::Escape, false);
        } else {
            let [x, y] = real.middle("All characters");
            real.press_at(x, y);
        }
        real.draw(60);
        assert_eq!(real.middle(button), here);
    }

    real.window.wheel(180.0, 350.0, 60.0);
    real.draw(60);
    let here = real.middle(button);
    real.click("Close Characters");
    real.draw(60);
    real.open(Tool::Characters);
    real.draw(60);
    assert_eq!(real.middle(button), here);

    // Editing the card in Studio temporarily closes the chat and its panel.
    real.press_at(here[0], here[1]);
    real.until(|app| app.view.sheet.is_some());
    real.draw(60);
    real.window.wheel(180.0, 350.0, -1e8);
    real.draw(60);
    real.click("Open in Studio");
    real.until(|app| app.crafted().is_some());
    real.draw(60);
    real.button("Back to chat");
    real.until_chat(|chat| *chat.chat == *LAMP_ROOM);
    real.open(Tool::Characters);
    real.draw(60);
    assert_eq!(real.middle(button), here);
}

#[test]
fn a_card_is_dropped_into_a_folder() {
    let mut real = Real::meeting();
    let from = real.middle("Chat with Mira Vale");
    let to = real.middle("Small hours, 1");
    let carried = |real: &Real| real.window.active_app_drag().is_some();
    real.window.pointer_down(from[0], from[1]);
    real.window.pointer_move(from[0] + 2.0, from[1]);
    real.draw(1);
    assert!(!carried(&real));
    real.window.pointer_move(from[0] + 8.0, from[1]);
    real.draw(1);
    assert!(carried(&real) && !real.says("Move to top level"), "she is at the top already");
    real.window.pointer_move(to[0], to[1]);
    real.draw(2);
    real.window.pointer_up(to[0], to[1]);
    real.until(|app| app.person("Mira Vale.png").is_some_and(|person| person.facts.folder == HOURS));
    real.until_listed(&["[Small hours, 2]", "Mira Vale", "The Archivist", "Orsolya Reed"]);
    assert!(real.window.state.view.chat.is_some());

    // And out again, over what is only there meanwhile.
    let from = real.middle("Chat with Mira Vale");
    real.window.pointer_down(from[0], from[1]);
    real.window.pointer_move(from[0] + 8.0, from[1]);
    real.draw(30);
    let [left, top, wide, tall] = real.place("to the top").expect("a way out");
    let to = [left + wide / 2.0, top + tall / 2.0];
    real.window.pointer_move(to[0], to[1]);
    real.draw(2);
    real.window.pointer_up(to[0], to[1]);
    real.until_listed(&["[Small hours, 1]", "The Archivist", "Mira Vale", "Orsolya Reed"]);
    assert_eq!(real.folder_of("Mira Vale.png"), "");
    assert!(real.place("to the top").is_none());
}

#[test]
fn a_folder_is_made_named_and_taken_apart() {
    let mut real = Real::meeting();
    real.click("New folder");
    real.until(|app| app.view.cabinet.folders.len() == 2);
    real.draw(30);
    real.type_in("Harbour");
    real.key(Key::Enter, false);
    real.until_listed(&["[Harbour, 0]", "[Small hours, 1]", "The Archivist", "Mira Vale", "Orsolya Reed"]);

    real.do_with("Harbour", "New subfolder");
    real.until(|app| app.view.cabinet.folders.len() == 3);
    real.draw(30);
    // Escape leaves the name it has.
    real.type_in("Nothing");
    real.key(Key::Escape, false);
    real.draw(30);
    let all = ["[Harbour, 0]", "[New folder, 0]", "[Small hours, 1]", "The Archivist", "Mira Vale", "Orsolya Reed"];
    assert_eq!(real.listed(), all);

    real.do_with(HOURS, "Delete folder");
    assert!(real.says("Really delete folder?"));
    real.window.click_by_role("menuitem", "Really delete folder?");
    // Whoever was in it comes out.
    real.until_listed(&["[Harbour, 0]", "[New folder, 0]", "Mira Vale", "Orsolya Reed", "The Archivist"]);
}

#[test]
fn a_page_says_what_is_on_a_card() {
    let mut real = Real::meeting();
    real.click("About The Archivist");
    let card = "The Archivist.png";
    real.until(|app| app.view.sheet.is_some());
    real.draw(60);
    assert!(real.says("The Archivist") && real.says("Unrated") && real.says("FROM THE CREATOR"));
    assert!(real.says("UPDATES") && real.says("THE CARD") && real.says("Lorebook · 2 entries"));
    // The chat is still the one with Mira.
    assert_eq!(real.chat().card.as_ref(), "Mira Vale.png");

    // Four stars, and none again.
    let rating = |app: &App| app.person(card).expect("somebody").rating;
    real.click("4 stars");
    assert!(real.says("4 of 5"), "it is seen at once");
    real.until(|app| rating(app) == Some(4));
    real.click("4 stars");
    real.until(|app| rating(app).is_none());
    assert!(real.says("Unrated"));

    // The arrows move the crop, and it goes back to where everybody's is.
    let crop = |app: &App| app.person(card).expect("somebody").crop;
    real.window.focus_by_role("slider", "Where The Archivist's strip is cut");
    real.key(Key::Down, false);
    real.until(|app| crop(app) == Some(22.0));
    real.draw(30);
    real.click("Reset");
    real.until(|app| crop(app).is_none());

    // A colour that is picked is theirs, and nobody else's.
    real.click("Use Teal colour");
    real.until(|app| app.person(card).expect("somebody").colors.colors.is_some());
    assert!(real.window.state.person("Mira Vale.png").expect("somebody").colors.colors.is_none());

    real.key(Key::Escape, false);
    real.draw(60);
    assert!(real.says("3 in your library"));
}
