//! What can be done with the characters, and reading their cards.

mod common;

use std::sync::Arc;

use common::{Home, Window};
use serde_json::json;
use wackchatter_engine::{Arrange, Command, Cut, Person, Recast, View};
use wackchatter_library::sample;
use wackchatter_story::markdown::Block;
use wackchatter_story::palette::Choice;

const MIRA: &str = "Mira Vale.png";
const ARCHIVIST: &str = "The Archivist.png";

fn desk() -> (Home, Window) {
    let home = Home::new(&json!({}));
    let mut window = Window::with(home.folders());
    window.engine.send(Command::OpenLibrary(home.root()));
    window.until(|view| view.people.len() == 3 && view.people.iter().all(|one| one.who.portrait.is_some()));
    (home, window)
}

impl Window {
    /// Does something, and waits until it is done.
    fn arrange(&mut self, what: Arrange) -> &View {
        let number = self.engine.send(Command::Characters(what));
        self.until(|view| view.heard >= number)
    }

    fn person(&self, card: &str) -> Arc<Person> {
        Arc::clone(self.view.people.iter().find(|person| &*person.card == card).unwrap())
    }
}

#[test]
fn what_somebody_thinks_of_a_character_is_kept() {
    let (home, mut window) = desk();
    window.chat(sample::LAMP_ROOM);
    let orsolya = window.person("Orsolya Reed.png");
    window.arrange(Arrange::Rate { card: MIRA.into(), stars: Some(4) });
    window.arrange(Arrange::Crop { card: MIRA.into(), at: Some(33.33) });
    window.arrange(Arrange::ByRating(true));
    window.arrange(Arrange::Fold(vec!["Small hours".into()]));
    let violet = Choice { colors: Some(vec![[120.0, 90.0, 220.0]]), ..Choice::default() };
    window.arrange(Arrange::Color { card: MIRA.into(), choice: violet.clone() });

    let mira = window.person(MIRA);
    assert_eq!((mira.rating, mira.crop, &mira.colors), (Some(4), Some(33.3), &violet));
    assert!(Arc::ptr_eq(&orsolya, &window.person("Orsolya Reed.png")), "nothing about them changed");
    let cabinet = &window.view.cabinet;
    assert!(cabinet.by_rating && *cabinet.folded == ["Small hours"] && *cabinet.folders == ["Small hours"]);
    // Wherever they are seen, and at once.
    let chat = window.view.chat.as_ref().unwrap();
    let line = window.view.chats.iter().find(|line| *line.chat.id == *sample::LAMP_ROOM).unwrap();
    assert_eq!((&chat.character.colors, &line.character.colors), (&mira.who.colors, &mira.who.colors));
    assert_eq!(mira.who.colors.aura, [[120.0, 90.0, 220.0]]);

    window.engine.stop();
    let settings = home.settings();
    assert_eq!(settings["characterRatings"][MIRA], 4);
    assert_eq!(settings["characterCrops"][MIRA], 33.3);
    assert_eq!(
        (&settings["characterListSort"], &settings["collapsedCharacterFolders"][0]),
        (&json!("rating"), &json!("Small hours"))
    );
}

#[test]
fn a_card_can_be_somewhere_else_while_it_is_played() {
    let (home, mut window) = desk();
    let chat = window.chat(sample::LAMP_ROOM);
    let face = chat.character.portrait.clone().unwrap();
    window.arrange(Arrange::AddFolder("Harbour/Night shift".into()));
    assert_eq!(*window.view.cabinet.folders, ["Harbour", "Small hours", "Harbour/Night shift"]);
    window.arrange(Arrange::Fold(vec!["Harbour".into(), "Harbour/Night shift".into(), "Small hours".into()]));
    window.arrange(Arrange::Place { card: MIRA.into(), folder: "Harbour/Night shift".into() });
    let is_there = |window: &Window, folder: &str| {
        let (mira, chat) = (window.person(MIRA), window.view.chat.clone().unwrap());
        assert_eq!(mira.facts.folder, folder);
        assert!(home.root().join("characters").join(folder).join(MIRA).exists());
        // The picture isn't read again for it, and nobody has to wait for one.
        assert!(Arc::ptr_eq(mira.who.portrait.as_ref().unwrap(), &face));
        assert!(Arc::ptr_eq(chat.character.portrait.as_ref().unwrap(), &face));
        assert_eq!((chat.blocked.clone(), chat.reading.sections.is_empty()), (None, false));
    };
    is_there(&window, "Harbour/Night shift");
    window.arrange(Arrange::RenameFolder { from: "Harbour".into(), to: "Quay".into() });
    is_there(&window, "Quay/Night shift");
    assert_eq!(*window.view.cabinet.folded, ["Quay", "Quay/Night shift", "Small hours"]);

    let trouble = |window: &Window| window.view.cabinet.trouble.as_deref().map(str::to_owned);
    window.arrange(Arrange::RenameFolder { from: "Quay".into(), to: "Small hours".into() });
    assert_eq!(trouble(&window).unwrap(), "There is a folder called “Small hours” already.");
    window.arrange(Arrange::RemoveFolder("Quay".into()));
    is_there(&window, "");
    assert_eq!((trouble(&window), &*window.view.cabinet.folded), (None, &["Small hours".to_owned()][..]));
    assert_eq!(*window.view.cabinet.folders, ["Small hours"]);
}

#[test]
fn cards_are_taken_in_one_by_one() {
    let (home, mut window) = desk();
    let outside = home.folder.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let mira = std::fs::read(home.root().join("characters").join(MIRA)).unwrap();
    std::fs::write(outside.join("somebody.png"), &mira).unwrap();
    std::fs::write(outside.join("notes.json"), "[]").unwrap();
    let bare = json!({ "spec": "chara_card_v2", "data": { "name": "Bare", "description": "Nothing on." } });
    std::fs::write(outside.join("bare.json"), bare.to_string()).unwrap();
    let files = ["somebody.png", "notes.json", "bare.json", "gone.png"].map(|file| outside.join(file));
    window.arrange(Arrange::Import(files.into()));
    let trouble = window.view.cabinet.trouble.clone().unwrap();
    let lines: Vec<&str> = trouble.lines().collect();
    assert!(
        lines.len() == 2 && lines[0].starts_with("notes.json: ") && lines[1].starts_with("gone.png: "),
        "{lines:?}"
    );

    window.until(|view| view.people.iter().filter(|one| one.who.portrait.is_some()).count() == 4);
    let cards: Vec<&str> = window.view.people.iter().map(|one| &*one.card).collect();
    assert_eq!(cards, ["Bare.png", MIRA, "Mira Vale1.png", "Orsolya Reed.png", ARCHIVIST]);
    // It had to be a picture, and there is nothing to see on it.
    let bare = window.person("Bare.png");
    assert!(bare.who.portrait.is_none() && &*bare.intro == "Nothing on.");
    let pictures = Arc::clone(window.engine.pictures());
    let strip = Cut::strip([382.0, 58.0], 20.0);
    let facts = &window.person("Mira Vale1.png").facts;
    assert!(pictures.get(&facts.path, facts.modified, strip).is_none(), "nobody has asked before");
    window.until(|_| pictures.made() > 0);
    assert!(pictures.get(&facts.path, facts.modified, strip).is_some());
}

#[test]
fn a_card_is_there_to_be_read() {
    let (_home, mut window) = desk();
    window.engine.send(Command::Study(Some(ARCHIVIST.into())));
    let sheet = window.until(|view| view.sheet.is_some()).sheet.clone().unwrap();
    assert_eq!((&*sheet.card, sheet.entries), (ARCHIVIST, 2));
    let updates: Vec<&str> = sheet.updates.iter().map(|update| &*update.label).collect();
    assert_eq!(updates, ["1.2", "1.1", ""]);
    assert!(matches!(&sheet.notes[..], [Block::Paragraph(_), Block::List(_)]), "{:?}", sheet.notes);
    let labels: Vec<&str> = sheet.folds.iter().map(|fold| &*fold.label).collect();
    assert_eq!(
        labels,
        ["Description", "Personality", "Scenario", "First message", "Alternate greetings · 2", "Example dialogue"]
    );
    let first = &sheet.folds[3];
    assert!(first.texts[0].begins[0].contains("Sam") && first.tokens > 5, "{first:?}");
    let greetings = &sheet.folds[4];
    assert_eq!((greetings.texts.len(), greetings.texts.iter().map(|text| text.tokens).sum()), (2, greetings.tokens));

    // Whoever you are is called by their new name there, too.
    window.engine.send(Command::PlayAs(Some("sam".into())));
    window.engine.send(Command::Persona { id: "sam".into(), what: Recast::Name("Sam Wells".into()) });
    let says =
        |view: &View| view.sheet.as_ref().is_some_and(|sheet| sheet.folds[3].texts[0].text.contains("Sam Wells"));
    window.until(says);
    window.engine.send(Command::Study(None));
    window.until(|view| view.sheet.is_none());
}

#[test]
fn a_chat_has_its_card_beside_it() {
    let (_home, mut window) = desk();
    let chat = window.chat(sample::FORM);
    let labels: Vec<&str> = chat.reading.sections.iter().map(|section| &*section.label).collect();
    assert_eq!(
        labels,
        [
            "Description",
            "Appearance",
            "Manner",
            "The archive",
            "Personality",
            "Scenario",
            "Examples",
            "Lorebook",
            "Updates"
        ]
    );
    assert!(chat.reading.blocks.iter().all(|blocks| !blocks.is_empty()));
    let notes = chat.notes.as_ref().unwrap();
    assert_eq!((notes.lines.len(), notes.before.len(), notes.after.len()), (3, 1, 0));
    assert!(window.chat(sample::FERRY_LOG).reading.sections.iter().all(|section| !section.text.contains("{{")));

    // Nothing somebody types about themselves makes it another card.
    let before = window.chat(sample::FORM);
    window.engine.send(Command::PlayAs(Some("sam".into())));
    window.engine.send(Command::Persona { id: "sam".into(), what: Recast::Describe("Taller.".into()) });
    window.until(|view| view.desk.personas.iter().any(|one| &*one.description == "Taller."));
    assert!(Arc::ptr_eq(&before.reading, &window.view.chat.as_ref().unwrap().reading));
}
