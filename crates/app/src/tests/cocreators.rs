//! A session with a Co-Creator, played in the window: something is said, the model answers with an
//! edit, and only saving changes the library.

use std::sync::Arc;

use rune::Key;
use serde_json::{Map, Value, json};
use wackchatter_engine::session::Session;
use wackchatter_library::Library;
use wackchatter_story::card::Card;

use super::common::Home;
use super::replies::Real;
use crate::app::App;

const MIRA: &str = "Mira Vale.png";
const SIZE: (f32, f32) = (1440.0, 900.0);

fn on_screen(app: &App) -> Option<&Arc<Session>> {
    app.session()
}

impl Real {
    /// The app as it opens, and a session about somebody's card begun in it.
    fn about(card: Option<&str>) -> Self {
        let home = Home::new(&json!({}));
        let mut real = Self::begun(home.root(), home, |folders| folders, SIZE);
        real.until(|app| !app.view.people.is_empty());
        let card = card.map(str::to_owned);
        real.window.update_if(|app, tx| {
            app.create_card(card, tx);
            true
        });
        real.until(|app| on_screen(app).is_some());
        real.draw(30);
        real
    }

    #[track_caller]
    fn until_session(&mut self, ready: impl Fn(&Session) -> bool) -> Arc<Session> {
        self.until(|app| app.follows_draft() && on_screen(app).is_some_and(|session| ready(session)));
        // Its words are on the page a frame later.
        self.draw(20);
        Arc::clone(on_screen(&self.window.state).unwrap())
    }

    fn writes(&mut self, words: &str) {
        self.window.click("what you want");
        self.type_in(words);
        self.key(Key::Enter, false);
    }

    /// Has the model answer with one call, and a few words after it.
    fn answers(&mut self, tool: &str, input: &Value, says: &str) -> Arc<Session> {
        let mut asked = self.home.provider.asked();
        asked.call(tool, &input.to_string());
        asked.end("tool_calls");
        let mut asked = self.home.provider.asked();
        asked.say(says);
        asked.end("stop");
        self.until_session(|session| session.live.is_none())
    }

    /// Writes something else in a field, wherever on the card it is.
    fn rewrite(&mut self, field: &str, text: &str) {
        let elements = self.window.elements();
        let top = elements.iter().find(|one| one.path.ends_with(field)).expect("a field").rect[1];
        self.window.wheel_xy(1000.0, 500.0, 0.0, 300.0 - top);
        self.draw(60);
        self.retype(field, text);
    }

    fn library(&self) -> Library {
        Library::open(self.home.root()).unwrap()
    }

    fn card(&self) -> Card {
        self.library().character(MIRA).unwrap().unwrap().card
    }
}

#[test]
fn a_card_is_worked_on_in_the_window_and_saved() {
    let mut real = Real::about(Some(MIRA));
    let before = real.card();
    assert_eq!(real.reads("field scenario"), before.text("scenario"));

    real.writes("Put the lamp out.");
    assert_eq!(real.reads("what you want"), "", "what was said is gone from the field");
    let session = real.answers("write_field", &json!({ "field": "scenario", "text": "The lamp is out." }), "Done.");
    assert_eq!(session.changes, 1);
    assert_eq!(real.reads("field scenario"), "The lamp is out.");
    assert!(real.says("Put the lamp out.") && real.says("Done."));

    // What it did is taken back where it stands, and comes back the same way.
    real.press("part scenario", "Undo");
    real.until_session(|session| session.changes == 0);
    assert_eq!(real.reads("field scenario"), before.text("scenario"));
    real.press("part scenario", "Put back");
    real.until_session(|session| session.changes == 1);
    assert_eq!(real.reads("field scenario"), "The lamp is out.");

    // What somebody types counts as well, and nothing of it is in the library yet.
    real.rewrite("field personality", "Patient.");
    real.until_session(|session| session.draft.text("personality") == "Patient.");
    assert_eq!(real.card().text("scenario"), before.text("scenario"));

    real.window.click_by_role("button", "Save to Mira Vale");
    real.until_session(|session| session.saved);
    let card = real.card();
    assert_eq!((card.text("scenario"), card.text("personality")), ("The lamp is out.", "Patient."));
}

#[test]
fn going_back_takes_two_presses_and_undoes_what_came_of_it() {
    let mut real = Real::about(Some(MIRA));
    let before = real.card();
    real.writes("Put the lamp out.");
    real.answers("write_field", &json!({ "field": "scenario", "text": "The lamp is out." }), "Done.");

    real.window.click_by_role("button", "Go back to before this");
    real.draw(2);
    assert_eq!(on_screen(&real.window.state).unwrap().talk.len(), 2, "the first press only asks");
    real.window.click("back");
    let session = real.until_session(|session| session.talk.is_empty());
    assert_eq!(session.changes, 0);
    assert_eq!(real.reads("field scenario"), before.text("scenario"));
}

#[test]
fn somebody_chooses_between_two_versions_before_it_is_saved() {
    let mut real = Real::about(Some(MIRA));
    real.rewrite("field scenario", "The lamp is out.");
    real.until_session(|session| session.draft.text("scenario") == "The lamp is out.");

    // Somebody else writes to the same card meanwhile.
    let library = real.library();
    let character = library.character(MIRA).unwrap().unwrap();
    let card = character.card.with(Map::from_iter([("scenario".to_owned(), json!("The lamp is lit."))]));
    library.save_character(&character, &card, None).unwrap();

    real.window.click_by_role("button", "Save to Mira Vale");
    let session = real.until_session(|session| !session.clashes.is_empty());
    assert!(!session.saved);
    assert_eq!(real.card().text("scenario"), "The lamp is lit.");
    assert!(real.says("The lamp is lit."), "both are shown");

    real.window.click("the library’s");
    real.draw(4);
    real.window.click("save");
    real.until_session(|session| session.saved && session.clashes.is_empty());
    assert_eq!(real.card().text("scenario"), "The lamp is lit.");
    assert_eq!(real.reads("field scenario"), "The lamp is lit.");
}
