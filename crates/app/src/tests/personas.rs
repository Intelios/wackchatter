//! The personas: who you are, everybody else you can be, and a page for each of them.

use rune::Key;
use serde_json::json;
use wackchatter_engine::{Command, Recast, Somebody};
use wackchatter_library::sample::{CAUSEWAY, LAMP_ROOM};
use wackchatter_story::palette::{Choice, Treatment};
use wackchatter_story::prompt::{PersonaPlace, Role};

use super::replies::Real;
use crate::margin::Tool;
use crate::theme::tint;

const NAME: &str = "persona name";
const DESCRIPTION: &str = "persona description";

impl Real {
    /// A chat that Wren is in, with the personas beside it, in a window that shows all of a page.
    fn among() -> Self {
        let mut real = Self::sized(LAMP_ROOM, &json!({ "revealReplies": "live" }), (1680.0, 1900.0));
        real.open(Tool::Personas);
        real.draw(60);
        real
    }

    fn persona(&self, id: &str) -> Option<&Somebody> {
        self.window.state.view.desk.personas.iter().find(|one| *one.id == *id)
    }

    /// Goes on until this is so about a persona.
    #[track_caller]
    fn until_persona(&mut self, id: &str, ready: impl Fn(&Somebody) -> bool) {
        self.until(|app| app.view.desk.personas.iter().any(|one| *one.id == *id && ready(one)));
        self.draw(60);
    }

    #[track_caller]
    fn until_you(&mut self, id: Option<&str>) {
        self.until_chat(|chat| chat.you.as_deref() == id);
        self.draw(60);
    }

    /// The one that wasn't there before.
    fn newest(&mut self) -> String {
        self.until(|app| app.view.desk.personas.len() == 4);
        self.draw(60);
        let known = ["sam", "wren", "nobody"];
        let new = self.window.state.view.desk.personas.iter().find(|one| !known.contains(&&*one.id));
        new.expect("somebody new").id.to_string()
    }
}

#[test]
fn whoever_is_picked_comes_onto_the_card() {
    let mut real = Real::among();
    assert!(real.says("3 personas") && real.says("EVERYONE ELSE"));
    assert!(real.has_button("Edit Wren") && !real.has_button("Wren") && real.has_button("Sam"));
    real.click("Sam");
    real.until_you(Some("sam"));
    assert!(!real.has_button("Sam") && real.has_button("Wren"));
    real.click("Write as no persona");
    real.until_you(None);
    assert!(real.says("No persona") && real.has_button("Sam") && real.has_button("Wren"));

    real.window.click("search personas");
    real.type_in("sister");
    real.draw(30);
    assert!(real.says("MATCHES") && real.has_button("Wren") && !real.has_button("Sam"));
    real.type_in(" of nobody");
    real.draw(30);
    assert!(real.says("No persona matches “sister of nobody”."));
}

#[test]
fn somebody_new_is_named_and_described() {
    let mut real = Real::among();
    real.click("New persona");
    real.click("Blank");
    let ada = real.newest();
    // Their name is waiting to be typed over.
    real.type_in("Ada ");
    real.until_persona(&ada, |one| one.who.name == "Ada");
    real.type_in("B.");
    real.until_persona(&ada, |one| one.who.name == "Ada B.");
    assert_eq!(real.reads(NAME), "Ada B.");
    real.key(Key::Enter, false);
    real.type_in("Keeps {{char}}'s bees.");
    real.until_persona(&ada, |one| &*one.description == "Keeps {{char}}'s bees." && one.tokens > 0);

    // Nobody is without a name.
    real.retype(NAME, " ");
    assert_eq!(real.reads(NAME), " ");
    real.key(Key::Tab, false);
    real.draw(2);
    assert_eq!(real.reads(NAME), "Ada B.");

    real.click("Write as this");
    real.until_you(Some(&ada));
    assert!(real.says("Writing as this"));
    real.click("All personas");
    real.draw(60);
    assert!(real.says("Ada B.") && real.says("Keeps {{char}}'s bees.") && real.says("4 personas"));
}

#[test]
fn a_version_becomes_a_persona_of_its_own() {
    let mut real = Real::among();
    real.click("Edit Wren");
    real.draw(60);
    real.click("Add a variant");
    let sea = real.newest();
    real.type_in("At sea");
    real.until_persona(&sea, |one| one.label.as_deref() == Some("At sea") && one.base.as_deref() == Some("wren"));
    assert!(real.says("At sea · a variant"));

    real.click("All personas");
    real.draw(60);
    real.click("At sea");
    real.until_you(Some(&sea));
    real.click("Edit Wren (At sea)");
    real.draw(60);
    real.click("Make it its own persona");
    assert!(real.persona(&sea).unwrap().base.is_some());
    real.click("Click again to unlink");
    real.until_persona(&sea, |one| one.base.is_none());

    real.click("Delete persona");
    assert!(real.has_button("Click again to delete"));
    // Somebody who goes elsewhere has thought better of it.
    real.window.click(DESCRIPTION);
    real.draw(2);
    assert!(!real.has_button("Click again to delete"));
    real.click("Delete persona");
    real.click("Click again to delete");
    real.until_you(None);
    assert!(real.persona(&sea).is_none() && real.says("3 personas"));
}

#[test]
fn escape_goes_back_to_the_list_first() {
    let mut real = Real::among();
    real.click("Edit Sam");
    real.draw(60);
    assert_eq!(real.reads(NAME), "Sam");
    real.key(Key::Escape, false);
    real.draw(60);
    assert!(real.place(NAME).is_none() && real.window.state.margin.tool == Some(Tool::Personas));
    real.key(Key::Escape, false);
    assert_eq!(real.window.state.margin.tool, None);

    real.open(Tool::Personas);
    real.draw(60);
    real.click("Edit Sam");
    real.click("Close Personas");
    real.draw(60);
    real.open(Tool::Personas);
    real.draw(60);
    assert!(real.place(NAME).is_none(), "it opens where it begins");
}

#[test]
fn where_a_description_goes_is_a_sentence() {
    let mut real = Real::among();
    real.click("Edit Wren");
    real.draw(60);
    real.choose("Where the description goes", "into the chat");
    real.until_persona("wren", |one| one.place == PersonaPlace::Depth(2, Role::System));
    real.choose("Role", "user");
    real.until_persona("wren", |one| one.place == PersonaPlace::Depth(2, Role::User));
    real.choose("Depth", "after the last message");
    real.until_persona("wren", |one| one.place == PersonaPlace::Depth(0, Role::User));
    real.choose("Where the description goes", "nowhere");
    real.until_persona("wren", |one| one.place == PersonaPlace::Nowhere);
    assert!(real.says("Only {{persona}} reads it."));
    // It goes back to where it was.
    real.choose("Where the description goes", "into the chat");
    real.until_persona("wren", |one| one.place == PersonaPlace::Depth(0, Role::User));

    real.choose("Persona lorebook", CAUSEWAY);
    real.until_persona("wren", |one| one.book.as_deref() == Some(CAUSEWAY));
    real.choose("Persona lorebook", "None");
    real.until_persona("wren", |one| one.book.is_none());
}

#[test]
fn colours_are_picked_typed_and_moved() {
    const RED: [f64; 3] = [255.0, 0.0, 0.0];
    let mut real = Real::among();
    real.click("Edit Wren");
    real.draw(60);
    let of = |real: &Real| real.persona("wren").unwrap().colors.clone();
    assert_eq!(of(&real), Choice::default());
    real.click("Custom");
    real.until_persona("wren", |one| one.colors.colors.is_some());
    let theirs = of(&real).colors.unwrap();
    assert!(theirs.len() > 1, "it begins with those of the portrait");

    // Half a code is on its way to another.
    real.retype("colour code 0", "#ff");
    assert_eq!(of(&real).colors.unwrap(), theirs);
    real.type_in("0000");
    real.until_persona("wren", |one| one.colors.colors.as_ref().is_some_and(|colors| colors[0] == RED));
    assert_eq!(real.window.state.look.theme.you, tint(&[RED]), "it counts at once");
    real.retype("colour code 0", "blue");
    real.key(Key::Tab, false);
    real.draw(2);
    assert_eq!(real.reads("colour code 0"), "#ff0000");

    real.click("Move later: colour 1");
    real.until_persona("wren", |one| one.colors.colors.as_ref().is_some_and(|colors| colors[1] == RED));
    assert_eq!(real.reads("colour code 1"), "#ff0000");
    real.click("Remove colour 1");
    real.until_persona("wren", |one| one.colors.colors == Some(vec![RED]));
    // One has to stay.
    assert!(real.window.try_click_by_role("button", "Remove colour 1").is_err() || of(&real).colors == Some(vec![RED]));
    real.click("Dialogue: Gradient");
    real.until_persona("wren", |one| one.colors.speech == Treatment::Gradient);
    assert!(real.says("A gradient needs two different colours. Until then, it uses a single colour."));

    real.click("Pick colour 1");
    real.window.focus_by_role("slider", "Hue");
    real.key(Key::Right, false);
    real.until_persona("wren", |one| one.colors.colors.as_ref().is_some_and(|colors| colors[0] != RED));
    real.key(Key::Escape, false);
    real.draw(60);
    assert!(real.place("colour picker").is_none() && real.place(NAME).is_some());

    real.click("From portrait");
    real.until_persona("wren", |one| one.colors.colors.is_none() && one.colors.speech == Treatment::Gradient);
}

#[test]
fn a_model_drafts_somebody_and_every_take_is_kept() {
    let mut real = Real::among();
    real.click("New persona");
    real.click("From a character");
    real.draw(60);
    // The search is waiting.
    real.type_in("#lighthouse");
    real.draw(2);
    assert!(!real.has_button("Orsolya Reed"));
    real.click("Mira Vale");
    let mut asked = real.home.provider.asked();
    real.draw(2);
    assert!(real.says("Reading Mira Vale’s card with up…"));
    asked.say("{\"name\": \"Mira\", \"fields\": [{\"label\": \"Eyes\", \"value\": \"Grey\"}]}");
    asked.end("stop");
    real.until(|app| app.view.sketch.as_ref().is_some_and(|sketch| sketch.came.is_some()));
    real.draw(60);
    assert_eq!(
        (real.reads("draft name"), real.reads("draft description")),
        ("Mira".into(), "Name: Mira\n\nEyes: Grey".into())
    );
    real.retype("draft description", "Keeps the light.");

    real.click("Ask again");
    let asked = real.home.provider.asked();
    asked.refuse("401 Unauthorized", "Who are you?");
    real.until(|app| app.view.sketch.as_ref().is_some_and(|sketch| matches!(sketch.came, Some(Err(_)))));
    real.draw(60);
    assert_eq!(real.reads("draft description"), "Keeps the light.");
    real.click("Try again");
    let mut asked = real.home.provider.asked();
    asked.say("{\"name\": \"Mira V.\", \"fields\": [{\"label\": \"Hair\", \"value\": \"Short\"}]}");
    asked.end("stop");
    real.until(|app| app.view.sketch.as_ref().is_some_and(|sketch| matches!(sketch.came, Some(Ok(_)))));
    real.draw(60);
    assert_eq!(real.reads("draft name"), "Mira V.");
    real.click("Take 1, edited");
    assert_eq!(real.reads("draft description"), "Keeps the light.");

    // They are there when somebody comes back.
    real.key(Key::Escape, false);
    real.click("New persona");
    real.click("From a character");
    real.draw(60);
    assert!(real.has_button("Take 1, edited") && real.has_button("Take 2"));
    real.click("Save as persona");
    let mira = real.newest();
    assert_eq!((real.reads(NAME), real.reads(DESCRIPTION)), ("Mira".into(), "Keeps the light.".into()));
    real.until_persona(&mira, |one| one.who.name == "Mira" && one.who.portrait.is_some());
}

#[test]
fn there_are_ways_to_the_personas() {
    let mut real = Real::new(LAMP_ROOM);
    real.write("/persona");
    real.key(Key::Enter, false);
    real.draw(2);
    assert_eq!(real.window.state.margin.tool, Some(Tool::Personas));
    real.open(None);
    real.draw(60);
    real.click("Switch persona");
    real.click("Manage personas");
    assert_eq!((real.window.state.margin.tool, real.window.state.popup.is_none()), (Some(Tool::Personas), true));
    real.open(None);

    // With nobody to switch to, it is where somebody is made.
    for id in ["sam", "wren", "nobody"] {
        real.window.state.send(Command::Persona { id: id.into(), what: Recast::Remove });
    }
    real.until(|app| app.view.desk.personas.is_empty());
    real.draw(60);
    real.click("Switch persona");
    assert_eq!(real.window.state.margin.tool, Some(Tool::Personas));
    real.draw(60);
    assert!(real.says("No personas yet. Make one with New persona."));
}
