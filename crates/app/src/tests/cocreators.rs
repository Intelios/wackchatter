//! A session with a Co-Creator, played in the window: something is said, the model answers with an
//! edit, and only saving changes the library.

use std::sync::Arc;

use rune::{Key, Tx};
use serde_json::{Map, Value, json};
use wackchatter_engine::session::Session;
use wackchatter_engine::session::trials::Trials;
use wackchatter_engine::{Choose, Command, State, Work};
use wackchatter_library::{Job, Library, sample};
use wackchatter_story::card::Card;

use super::common::Home;
use super::replies::Real;
use crate::app::App;
use crate::popup::{Pane, Popup};

pub const MIRA: &str = "Mira Vale.png";
const SIZE: (f32, f32) = (1440.0, 900.0);

fn on_screen(app: &App) -> Option<&Arc<Session>> {
    app.session()
}

impl Real {
    /// The app as it opens, and a session about somebody's card begun in it.
    pub fn about(card: Option<&str>) -> Self {
        let card = card.map(str::to_owned);
        Self::sitting(|app, tx| app.create_card(card, tx))
    }

    fn sitting(begin: impl FnOnce(&mut App, &mut Tx)) -> Self {
        let home = Home::new(&json!({}));
        let mut real = Self::begun(home.root(), home, |folders| folders, SIZE);
        real.until(|app| !app.view.people.is_empty());
        real.window.update_if(|app, tx| {
            begin(app, tx);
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

    pub fn writes(&mut self, words: &str) {
        self.window.click("what you want");
        self.type_in(words);
        self.key(Key::Enter, false);
    }

    /// Has the model answer with one call, and a few words after it.
    pub fn answers(&mut self, tool: &str, input: &Value, says: &str) -> Arc<Session> {
        let mut asked = self.home.provider.asked();
        asked.call(tool, &input.to_string());
        asked.end("tool_calls");
        let mut asked = self.home.provider.asked();
        asked.say(says);
        asked.end("stop");
        self.until_session(|session| session.live.is_none())
    }

    /// Scrolls the card to something on it.
    fn bring(&mut self, field: &str) {
        let elements = self.window.elements();
        let ends = field.replace('/', "%2F");
        let top = elements.iter().find(|one| one.path.ends_with(&ends)).expect("a field").rect[1];
        self.window.wheel_xy(1000.0, 500.0, 0.0, 300.0 - top);
        self.draw(60);
    }

    /// Writes something else in a field, wherever on the card it is.
    fn rewrite(&mut self, field: &str, text: &str) {
        self.bring(field);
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

fn bench(session: &Session) -> &Trials {
    session.trials.as_ref().expect("a preset has a bench")
}

#[test]
fn a_preset_is_worked_on_tried_and_saved_in_the_window() {
    let mut real = Real::sitting(|app, tx| app.work_on_preset(sample::LONG_EVENINGS.into(), tx));
    let session = Arc::clone(on_screen(&real.window.state).unwrap());
    let pacing = session.draft.prompts().find(|prompt| prompt.name == "Pacing").unwrap().id.to_owned();
    let place = format!("prompt/{pacing}/content");

    // What the model changed is what is open, with what was there before.
    real.writes("It never knows where to end.");
    real.until_session(|session| !session.talk.is_empty());
    let first = real.window.elements().iter().find(|one| one.key.as_deref() == Some("said")).unwrap().rect[1];
    assert!((80.0..90.0).contains(&first), "a conversation begins at the top, and not at {first}");
    let edit = json!({
        "block": "Pacing",
        "old_text": "Keep the Pacing rules in mind above all else.",
        "new_text": "End on a sound.",
    });
    real.answers("edit_block", &edit, "Done.");
    let field = format!("field {place}");
    let marked =
        |real: &Real| real.window.elements().iter().find(|one| one.path.ends_with("marked words")).map(|one| one.rect);
    let [x, y, ..] = marked(&real).expect("the block with its marks");
    assert!(real.says("Keep the Pacing rules") && real.says("End on a sound."));

    // Whoever clicks into it writes there, and what was there before is out of the way.
    real.press_at(x + 3.0, y + 8.0);
    real.draw(20);
    assert!(marked(&real).is_none());
    assert!(real.reads(&field).starts_with("These rules are about pacing. End on a sound."));
    real.type_in("Mind: ");
    real.until_session(|session| session.draft.text(&place).starts_with("Mind: These rules"));

    // On the bench, somebody answers with it. Nobody has to be picked first.
    real.window.click("say on the bench");
    real.type_in("Is the lamp lit?");
    real.key(Key::Enter, false);
    let mut asked = real.home.provider.asked();
    assert!(asked.body.to_string().contains("End on a sound."));
    asked.say("The bell rings.");
    asked.end("stop");
    real.until_session(|session| bench(session).ran.len() == 1);
    assert!(real.says("The bell rings.") && marked(&real).is_some());

    real.window.click_by_role("radio", "Before the changes");
    real.draw(20);
    assert!(!real.says("The bell rings."), "that is the other side");
    real.window.click_by_role("button", "Run");
    let mut asked = real.home.provider.asked();
    assert!(!asked.body.to_string().contains("End on a sound."));
    asked.say("What will you do?");
    asked.end("stop");
    real.until_session(|session| bench(session).ran.len() == 2);
    assert!(real.says("What will you do?"));
    real.window.click_by_role("radio", "With them");
    real.until_session(|session| bench(session).showing == 0);

    // The Co-Creator is told of it.
    real.window.click("give it");
    real.draw(20);
    real.type_in("That works.");
    real.key(Key::Enter, false);
    let mut asked = real.home.provider.asked();
    let shown = asked.last("user").to_owned();
    assert!(shown.contains("That works.") && shown.contains("The bell rings."), "{shown}");
    asked.say("Good.");
    asked.end("stop");
    let session = real.until_session(|session| session.live.is_none() && session.talk.len() == 4);
    let who = bench(&session).list[0].who.name.clone();
    assert!(real.says(&format!("With {who}’s reply from the bench")));

    let was = real.library().preset(sample::LONG_EVENINGS).unwrap().unwrap().to_json();
    assert!(!was.contains("End on a sound."));
    real.window.click_by_role("button", "Save to Long Evenings");
    real.until_session(|session| session.saved);
    assert!(real.library().preset(sample::LONG_EVENINGS).unwrap().unwrap().to_json().contains("End on a sound."));
}

#[test]
fn somebody_picks_whom_a_preset_is_tried_with() {
    let mut real = Real::sitting(|app, tx| app.work_on_preset(sample::LONG_EVENINGS.into(), tx));
    real.window.click("new test");
    real.draw(20);
    real.window.click("with nobody");
    real.draw(4);
    real.window.click_by_role("button", "Start");
    let session = real.until_session(|session| bench(session).list.len() == 1);
    assert_eq!(bench(&session).setup.as_ref().unwrap().card, None);
    assert!(real.says("Say something"));

    // It takes two presses to throw it away.
    for left in [1, 0] {
        real.window.click("remove");
        real.draw(4);
        real.until_session(|session| bench(session).list.len() == left);
    }
}

/// Many of the models people write stories with can only talk. Nobody has to find that out by asking.
#[test]
fn a_model_that_can_only_talk_is_told_from_the_others() {
    let mut real = Real::about(Some(MIRA));
    let says = |real: &Real, words: &str| {
        real.window.elements().iter().any(|one| one.text.as_deref().is_some_and(|text| text.contains(words)))
    };
    assert!(!says(&real, "can’t use tools"));
    real.window.update_if(|app, _| {
        let to = json!({ "connectionId": "here", "modelId": "anthracite-org/magnum-v4-72b" });
        app.work(Work::Set { what: "model".into(), to });
        true
    });
    real.until_session(|session| session.model.as_ref().is_some_and(|model| model.no_tools));
    assert!(says(&real, "can’t use tools, so it can talk about the card but not change it."));
    real.window.click_by_role("button", "Choose another");
    real.draw(20);
    assert_eq!(real.window.state.popup, Some(Popup::Island(Pane::Model(Job::Cocreator))));
}

/// What it wrote first stays on the page while it writes the next thing, and nobody can type into it.
#[test]
fn a_text_that_is_written_stays_until_it_is_there() {
    let mut real = Real::about(Some(MIRA));
    real.writes("Put the lamp out.");
    let mut asked = real.home.provider.asked();
    let next = |asked: &mut crate::tests::common::Asked, at: u32, tool: &str, json: &str| {
        let call = json!({ "index": at, "id": format!("c{at}"), "function": { "name": tool, "arguments": json } });
        asked.send(&json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [call] } }] }));
    };
    next(&mut asked, 0, "write_field", r#"{"field":"scenario","text":"The lamp is out."}"#);
    next(&mut asked, 1, "write_field", r#"{"field":"personality","text":"Dry, and "#);
    real.until_session(|session| session.draft.text("personality") == "Dry, and");
    let texts =
        |real: &Real| -> Vec<String> { real.window.elements().iter().filter_map(|one| one.text.clone()).collect() };
    let shown = texts(&real);
    assert!(
        shown.iter().any(|text| text == "The lamp is out.") && shown.iter().any(|text| text.starts_with("Dry, and"))
    );
    next(&mut asked, 1, "", r#"patient."}"#);
    asked.end("tool_calls");
    let mut asked = real.home.provider.asked();
    asked.say("It is dark.");
    asked.end("stop");
    real.until_session(|session| session.live.is_none());
    assert_eq!(
        (real.reads("field scenario"), real.reads("field personality")),
        ("The lamp is out.".into(), "Dry, and patient.".into())
    );
}

#[test]
fn what_is_asked_on_the_side_can_go_onto_the_card() {
    let mut real = Real::about(Some(MIRA));
    real.window.click_by_role("button", "Side chat");
    real.draw(20);
    // Nobody has picked a model for it, and it takes no other one by itself.
    assert!(on_screen(&real.window.state).unwrap().side.model.is_none());
    real.window.update_if(|app, _| {
        let pick = app.session().unwrap().model.as_ref().map(|model| model.pick.clone());
        app.send(Command::Models(Choose::Pick { job: Job::SideChat, pick }));
        true
    });
    real.until(|app| app.session().is_some_and(|session| session.side.model.is_some()));
    real.draw(20);

    real.window.click("ask on the side");
    real.type_in("A better line for the scenario?");
    real.key(Key::Enter, false);
    let mut asked = real.home.provider.asked();
    assert!(asked.last("user").ends_with("A better line for the scenario?") && asked.body.get("tools").is_none());
    asked.say("Try this:\n\n```\nThe lamp is out.\n```\n");
    asked.end("stop");
    real.until_session(|session| session.side.live.is_none() && session.side.said.len() == 2);
    assert!(on_screen(&real.window.state).unwrap().talk.is_empty(), "the Co-Creator knows nothing of it");

    real.choose("Use this as", "Scenario, in place of what’s there");
    real.until_session(|session| session.draft.text("scenario") == "The lamp is out.");
    assert_eq!(real.reads("field scenario"), "The lamp is out.");
}

#[test]
fn a_card_to_write_like_goes_along_until_somebody_takes_it_away() {
    let mut real = Real::about(None);
    real.window.click_by_role("button", "Cards to write like");
    real.draw(30);
    real.type_in("mira");
    real.key(Key::Enter, false);
    let session = real.until_session(|session| session.examples.picked.len() == 1);
    assert!(session.examples.tokens > 0);

    real.window.click_by_role("button", "Analyse them");
    let mut asked = real.home.provider.asked();
    assert!(asked.body.to_string().contains("Mira Vale"));
    asked.say("She is written from what she does with her hands.");
    asked.end("stop");
    real.until_session(|session| session.live.is_none() && session.talk.len() == 2);

    // As a set, it is there for every other session.
    real.window.click_by_role("button", "Cards to write like");
    real.draw(30);
    real.window.click_by_role("button", "Save as a set");
    real.draw(20);
    real.type_in("Quiet ones");
    real.key(Key::Enter, false);
    real.until(|app| app.view.desk.workshop.sets.iter().any(|set| &*set.name == "Quiet ones"));
    real.draw(20);
    real.window.click_by_role("radio", "Cards");
    real.draw(20);
    real.window.click_by_role("button", "Don’t learn from this");
    real.until_session(|session| session.examples.picked.is_empty());
    real.window.click_by_role("radio", "Sets");
    real.draw(20);
    real.window.click_by_role("button", "Use Quiet ones");
    real.until_session(|session| session.examples.picked.len() == 1);
}

#[test]
fn home_leads_to_the_co_creators_and_the_island_says_what_goes_on_there() {
    let mut real = Real::about(Some(MIRA));
    real.writes("Put the lamp out.");
    let asked = real.home.provider.asked();
    let id = Arc::clone(&on_screen(&real.window.state).unwrap().id);
    real.window.click_by_role("button", "Home");
    real.until(|app| app.view.session.is_none());
    real.draw(30);
    // It goes on meanwhile, and the island has a way back to it.
    assert!(real.window.state.busy_elsewhere().any(|other| *other == *id));
    asked.end("stop");
    real.until(|app| app.view.sessions.iter().any(|line| line.state == State::Unread));

    // Whoever comes for a preset finds none of the characters there, and a way to them.
    let finds = |real: &Real, names: [&str; 4]| names.map(|name| real.window.find_by_role("button", name).is_ok());
    let all = ["New card", "Edit an existing character", "Work on a preset", "Keep going with Mira Vale"];
    real.window.click_by_role("button", "Preset Co-Creator");
    real.until(|app| app.is_creating());
    real.draw(20);
    assert_eq!(finds(&real, all), [false, false, true, false]);
    real.window.click_by_role("radio", "Characters");
    real.draw(4);
    assert_eq!(finds(&real, all), [true, true, false, true]);
    real.window.click_by_role("radio", "All");
    real.draw(4);
    assert_eq!(finds(&real, all), [true; 4]);

    // From a session, there is one way back to the list as it was.
    real.window.click_by_role("radio", "Characters");
    real.draw(4);
    real.window.click_by_role("button", "Keep going with Mira Vale");
    real.until_session(|session| session.id == id);
    real.window.click_by_role("button", "Back to sessions");
    real.until(|app| app.view.session.is_none());
    real.draw(20);
    assert_eq!(finds(&real, all), [true, true, false, true]);
    // The search knows it too, by whom it is about.
    real.key(Key::Command('k'), true);
    real.draw(20);
    real.type_in("session");
    real.draw(2);
    real.key(Key::Enter, false);
    real.until_session(|session| session.id == id);
}

#[test]
fn a_changelog_is_written_by_both_of_them() {
    let mut real = Real::about(Some(MIRA));
    let updates = |card: &Card| card.data().get("updates").and_then(Value::as_array).cloned().unwrap_or_default();
    assert!(updates(&real.card()).is_empty());
    real.writes("Note down that the lamp is out.");
    let session = real.answers("write_update", &json!({ "label": "1.1", "text": "The lamp is out." }), "Noted.");
    assert_eq!(session.changes, 1);
    let first = session.draft.list("updates")[0].to_owned();
    assert_eq!(real.reads(&format!("field update/{first}/text")), "The lamp is out.");

    // Somebody adds one of their own, for today and on top, and changes what the other is called.
    real.bring("new update");
    real.window.click("new update");
    let session = real.until_session(|session| session.draft.list("updates").len() == 2);
    let second = session.draft.list("updates")[0].to_owned();
    real.type_in("The gate sticks.");
    real.rewrite(&format!("field update/{first}/label"), "1.2");
    real.until_session(|session| {
        let label = session.draft.text(&format!("update/{first}/label")) == "1.2";
        label && session.draft.text(&format!("update/{second}/text")) == "The gate sticks."
    });
    real.does(|app, _| app.save_what_is_open());
    real.until_session(|session| session.saved);
    let all = updates(&real.card());
    let today = real.window.state.dates.borrow().stamp();
    assert_eq!(
        all,
        [json!({ "label": today, "text": "The gate sticks." }), json!({ "label": "1.2", "text": "The lamp is out." }),]
    );

    // It goes again after two presses, and what the card says about itself is written the same way.
    real.press(&format!("part update/{second}"), "Delete this update");
    assert_eq!(on_screen(&real.window.state).unwrap().draft.list("updates").len(), 2, "the first press only asks");
    real.press(&format!("part update/{second}"), "Click again to delete this update");
    real.until_session(|session| session.draft.list("updates").len() == 1);
    assert!(real.says("Details"), "her card says which version it is");
    real.rewrite("field creator", "Sam");
    real.rewrite("field source", "a dream, a map");
    real.until_session(|session| session.draft.list("source").len() == 2);
    real.key(Key::Command('s'), true);
    real.until_session(|session| session.changes == 0);
    let card = real.card();
    assert_eq!((updates(&card).len(), card.text("creator")), (1, "Sam"));
    assert_eq!(card.texts("source").collect::<Vec<_>>(), ["a dream", "a map"]);
}

#[test]
fn whatever_is_new_is_written_in_at_once() {
    let mut real = Real::about(Some(MIRA));
    let new = [("another greeting", "greetings", 2, "Come in."), ("blank entries", "entries", 1, "The gate")];
    for (button, list, many, says) in new {
        real.bring(button);
        real.window.click(button);
        real.draw(20);
        if real.there("button", "Write it yourself") {
            real.window.click_by_role("button", "Write it yourself");
        }
        // As soon as it is on the page, and not once everything typed before is in the draft as well.
        real.until(|app| on_screen(app).is_some_and(|session| session.draft.list(list).len() == many));
        real.draw(3);
        real.type_in(says);
    }
    let session = real.until_session(|session| session.draft.list("entries").len() == 1);
    let (greeting, entry) = (session.draft.list("greetings")[1], session.draft.list("entries")[0]);
    let says = |place: String| session.draft.text(&place).to_owned();
    assert_eq!(says(format!("greeting/{greeting}")), "Come in.");
    assert_eq!(says(format!("entry/{entry}/name")), "The gate");
}

#[test]
fn a_greeting_has_the_number_the_model_calls_it_by() {
    let mut real = Real::about(Some(MIRA));
    let first = real.card().text("first_mes").to_owned();
    real.writes("Another way in.");
    let session =
        real.answers("write_field", &json!({ "field": "greeting", "text": "Come in." }), "Greeting 3 is new.");
    let ids = session.draft.list("greetings");
    assert_eq!(ids.len(), 2, "there was one beside the first message");
    assert!(
        real.there("tab", "Greeting 3, changed") || real.there("tab", "Greeting 3"),
        "{:?}",
        real.window.elements()
    );

    real.writes("Shorter.");
    let edit = json!({ "field": "greeting", "number": 1, "text": "Oh." });
    let session = real.answers("write_field", &edit, "Greeting 1 is shorter.");
    assert_eq!((session.draft.text("first_mes"), first == "Oh."), ("Oh.", false));
}

#[test]
fn the_name_of_a_part_stays_beside_a_text_of_thousands_of_characters() {
    let mut real = Real::about(Some(MIRA));
    real.writes("Tell me everything.");
    let long = "She trims the wick, and says nothing about the sea. ".repeat(240);
    real.answers("write_field", &json!({ "field": "description", "text": long }), "That is everything.");
    let place = |real: &Real, ends: &str| {
        let elements = real.window.elements();
        elements
            .iter()
            .find(|one| one.path.contains("part description") && one.path.ends_with(ends))
            .map(|one| one.rect)
    };
    let page = |real: &Real| real.window.elements().iter().find(|one| one.path.ends_with("the card")).unwrap().rect;
    real.window.wheel_xy(1000.0, 500.0, 0.0, -2_000.0);
    real.draw(60);
    let (page, words) = (page(&real), place(&real, "field description").unwrap());
    assert!(words[1] < page[1] - 1_000.0 && words[1] + words[3] > page[1] + page[3], "in the middle of it: {words:?}");
    let name = place(&real, "its name").unwrap();
    assert!((name[1] - page[1] - 22.0).abs() < 2.0, "{name:?} on {page:?}");
    assert!(name[0] + name[2] < words[0], "beside it, not over it");
}

#[test]
fn a_card_goes_on_in_the_studio() {
    let mut real = Real::about(Some(MIRA));
    real.rewrite("field personality", "Patient.");
    real.until_session(|session| session.changes == 1);
    real.window.click("to the studio");
    real.draw(20);
    assert!(real.there("button", "Open without them"), "it asks what becomes of the change");
    real.window.click_by_role("button", "Save and open");
    real.until(|app| app.is_crafting() && app.crafted().is_some());
    real.draw(30);
    let open = real.window.state.crafted().unwrap();
    assert_eq!((open.work.text("personality"), open.since.len()), ("Patient.", 0));

    // A card nobody has saved yet has nowhere to go before it is.
    let mut real = Real::about(None);
    assert!(!real.there("button", "Open in Studio"));
    real.writes("Somebody who rows.");
    real.answers("write_field", &json!({ "field": "name", "text": "Tobias" }), "There he is.");
    real.window.click("to the studio");
    real.draw(20);
    assert!(!real.there("button", "Open without them"));
    real.window.click_by_role("button", "Save and open");
    real.until(|app| app.crafted().is_some_and(|open| *open.card == *"Tobias.png"));
}

#[test]
fn somebody_writes_instructions_of_their_own() {
    let mut real = Real::sitting(|app, tx| app.create_card(Some(MIRA.into()), tx));
    real.does(App::back_to_sessions);
    real.until(|app| app.is_creating() && app.session().is_none());
    real.draw(30);
    // Right on the page where sessions begin.
    real.window.click_by_role("button", "Instructions");
    real.draw(30);
    real.retype("instructions of all sessions", "Short cards. Never a tragic past.");
    real.window.click_by_role("button", "Apply");
    real.until(|app| app.view.desk.workshop.card.own);
    real.key(Key::Escape, false);
    real.does(|app, tx| app.create_card(Some(MIRA.into()), tx));
    real.until(|app| on_screen(app).is_some());
    real.draw(30);

    real.writes("Go on.");
    let mut asked = real.home.provider.asked();
    let sent = asked.body.to_string();
    asked.say("Yes.");
    asked.end("stop");
    assert!(sent.contains("Never a tragic past.") && sent.contains("write_field"), "and how to work is still in there");
    assert!(!sent.contains("character-card design partner"));
    real.until_session(|session| session.live.is_none());

    // It is under the message as well, where one session can have others.
    real.window.click_by_role("button", "Instructions");
    real.draw(30);
    assert_eq!(real.reads("instructions of all sessions"), "Short cards. Never a tragic past.");
    real.window.click_by_role("button", "Back to the built-in ones");
    real.until(|app| !app.view.desk.workshop.card.own);
}
