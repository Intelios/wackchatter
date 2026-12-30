//! Working on cards by hand, from the window's side.

mod common;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use common::Desk;
use serde_json::{Map, Value, json};
use wackchatter_engine::studio::{Crafted, Greeting, Saving};
use wackchatter_engine::{Arrange, Command, Craft, Leaf, OpenBook, Shelve, Sit, Tome, View, Work};
use wackchatter_library::{Character, Library, sample};
use wackchatter_story::card::Card;
use wackchatter_story::card::work::{Edit, Part, Section, Update};
use wackchatter_story::markdown::Block;

const MIRA: &str = "Mira Vale.png";
const ARCHIVIST: &str = "The Archivist.png";

struct Studio {
    desk: Desk,
}

impl Studio {
    fn new() -> Self {
        let desk = Desk::new(sample::LAMP_ROOM, &json!({}));
        let mut studio = Self { desk };
        studio.until(|view| view.people.len() == 3);
        studio.craft(Craft::Look(true));
        studio
    }

    fn open(card: &str) -> Self {
        let mut studio = Self::new();
        studio.craft(Craft::Open(Some(card.into())));
        studio
    }

    fn until(&mut self, ready: impl Fn(&View) -> bool) -> &View {
        self.desk.window.until(ready)
    }

    /// Has something done, and waits until it is.
    fn done(&mut self, command: Command) -> &View {
        let sent = self.desk.window.engine.send(command);
        self.until(|view| view.heard >= sent)
    }

    fn craft(&mut self, what: Craft) -> &View {
        self.done(Command::Studio(what))
    }

    fn edit(&mut self, edit: Edit) -> Arc<Crafted> {
        self.craft(Craft::Edit(edit));
        self.card()
    }

    fn card(&self) -> Arc<Crafted> {
        Arc::clone(self.desk.window.view.studio.open.as_ref().expect("no card is open"))
    }

    /// Has the library say all of it.
    fn saved(&mut self) -> Arc<Crafted> {
        self.craft(Craft::Save);
        let card = self.card();
        assert_eq!((card.saving.clone(), card.since.len()), (Saving::Done, 0));
        assert!(self.library().waiting(&card.card).unwrap().is_none(), "nothing is left over");
        card
    }

    fn library(&self) -> Library {
        Library::open(self.desk.root()).unwrap()
    }

    fn file(&self, card: &str) -> Option<Character> {
        Library::open(self.desk.root()).unwrap().character(card).unwrap()
    }

    fn view(&self) -> &View {
        &self.desk.window.view
    }

    fn read(&mut self, entry: Option<u64>) -> Option<Arc<OpenBook>> {
        let look = Shelve::Look(Some(Leaf { book: Some(Tome::Studio), entry }));
        self.done(Command::Lore(look)).books.open.clone()
    }
}

fn labels(card: &Crafted) -> Vec<&str> {
    card.since.iter().map(|since| &*since.label).collect()
}

#[test]
fn a_card_stays_as_it_is_until_somebody_saves() {
    let mut studio = Studio::open(MIRA);
    let before = studio.file(MIRA).unwrap();
    let card = studio.card();
    assert_eq!((&*card.card, &*card.folder, card.saving.clone()), (MIRA, "", Saving::Done));
    assert!(card.since.is_empty() && card.problems.is_empty() && card.cost.total > 0);

    for text in ["D", "Dr", "Dry."] {
        let card = studio.edit(Edit::Text("personality", text.into()));
        assert_eq!((card.work.text("personality"), card.saving.clone()), (text, Saving::Waits));
    }
    assert_eq!(labels(&studio.card()), ["Personality"]);
    // It is on the disk a moment later, and the card has none of it.
    let began = Instant::now();
    while studio.library().waiting(MIRA).unwrap().is_none() {
        assert!(began.elapsed().as_secs() < 20, "nobody kept it");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let now = studio.file(MIRA).unwrap();
    assert_eq!((&now.card, now.modified), (&before.card, before.modified));
    assert!(!format!("{:?}", studio.desk.window.chat(sample::LAMP_ROOM).reading).contains("Dry."));

    studio.saved();
    let after = studio.file(MIRA).unwrap();
    let expected = before.card.with(Map::from_iter([("personality".to_owned(), json!("Dry."))]));
    assert_eq!(after.card, expected, "and nothing else is any other");
    // Whoever is talked to is who they are now.
    assert!(format!("{:?}", studio.desk.window.chat(sample::LAMP_ROOM).reading).contains("Dry."));

    // An update that says nothing yet is only somewhere to write.
    studio.edit(Edit::AddUpdate(Update { label: "Today".into(), text: String::new() }));
    assert_eq!(studio.saved().work.updates()[0].1.label, "Today");
    assert_eq!(studio.file(MIRA).unwrap().modified, after.modified);

    studio.edit(Edit::Text("scenario", "Elsewhere.".into()));
    let card = studio.edit(Edit::Text("personality", "Loud.".into()));
    assert_eq!(labels(&card), ["Personality", "Scenario"]);
    let card = studio.edit(Edit::PutBack(Part::Text("personality")));
    assert_eq!((labels(&card), card.work.text("personality")), (vec!["Scenario"], "Dry."), "as it was saved last");
    studio.craft(Craft::PutBack);
    let card = studio.card();
    assert_eq!((card.since.len(), card.saving.clone()), (0, Saving::Done));
    assert_eq!(studio.file(MIRA).unwrap().modified, after.modified);
}

#[test]
fn what_is_not_saved_waits_for_whoever_comes_back() {
    let mut studio = Studio::open(MIRA);
    let before = studio.file(MIRA).unwrap();
    let was = std::fs::read(&before.file.path).unwrap();
    let face = |view: &View| view.people.iter().find(|one| *one.card == *MIRA).unwrap().facts.modified;
    let modified = face(studio.view());
    let first = before.card.texts("alternate_greetings").count();
    studio.edit(Edit::Text("personality", "Dry.".into()));
    studio.edit(Edit::AddGreeting("Come in.".into()));
    studio.done(Command::Lore(Shelve::Look(Some(Leaf { book: Some(Tome::Studio), entry: None }))));
    studio.done(Command::Lore(Shelve::Add(Tome::Studio)));
    studio.craft(Craft::Rename("Mira of the Light".into()));
    studio.craft(Craft::Place("Harbour".into()));
    let picture = studio.file(ARCHIVIST).unwrap().file.path;
    studio.craft(Craft::Face(picture));
    let left = studio.card();
    assert_eq!(
        labels(&left)[..5],
        ["Name", "Folder", "Portrait", "Personality", "Alternate greetings"],
        "{:?}",
        left.since
    );
    assert!(left.since.len() == 6 && left.face.as_ref().is_some_and(|face| face.path.is_file()));
    assert_eq!((&*left.card, &*left.folder), (MIRA, "Harbour"));

    // Somebody goes away from it.
    studio.craft(Craft::Open(None));
    let view = studio.view();
    let waiting: Vec<&str> = view.studio.waiting.iter().map(|(card, _)| &**card).collect();
    assert_eq!((waiting, &*view.studio.last.as_ref().unwrap().0), (vec![MIRA], MIRA), "it is what they did last");
    // They come back, and quit in the middle of it.
    let now = studio.file(MIRA).unwrap();
    assert_eq!((now.card, face(studio.view()), now.file.folder.as_str()), (before.card.clone(), modified, ""));
    studio.craft(Craft::Open(Some(MIRA.into())));
    studio.edit(Edit::Text("post_history_instructions", "Short.".into()));
    studio.desk.restart(sample::LAMP_ROOM);
    studio.until(|view| view.people.len() == 3);
    studio.craft(Craft::Look(true));

    // Meanwhile something else wrote to the card.
    let theirs =
        Map::from_iter([("scenario".to_owned(), json!("Theirs.")), ("personality".to_owned(), json!("Loud."))]);
    let there = studio.file(MIRA).unwrap();
    studio.library().save_character(&there, &there.card.with(theirs), None).unwrap();

    studio.craft(Craft::Open(Some(MIRA.into())));
    let back = studio.card();
    assert_eq!(back.since.len(), left.since.len() + 1);
    assert_eq!(back.work.text("post_history_instructions"), "Short.");
    assert_eq!((back.work.text("personality"), back.work.text("scenario")), ("Dry.", "Theirs."));
    assert_eq!((back.work.name(), back.work.greetings().len()), ("Mira of the Light", first + 1));
    assert_eq!((&back.face, &*back.folder), (&left.face, "Harbour"));

    let card = studio.saved();
    assert_eq!((&*card.card, &*card.folder, &card.face), ("Mira of the Light.png", "Harbour", &None));
    let file = studio.file("Mira of the Light.png").unwrap();
    assert_eq!((file.card.text("personality"), file.card.text("scenario")), ("Dry.", "Theirs."));
    assert_eq!((file.file.folder.as_str(), file.card.texts("alternate_greetings").count()), ("Harbour", first + 1));
    let dots = |bytes: &[u8]| {
        let at = bytes.windows(4).position(|four| four == b"IDAT").unwrap();
        bytes[at..].iter().take(400).copied().collect::<Vec<u8>>()
    };
    assert_ne!(dots(&std::fs::read(&file.file.path).unwrap()), dots(&was), "it has the other picture");
    assert!(studio.library().waiting_cards().unwrap().is_empty() && studio.library().waiting_face(MIRA).is_none());
}

#[test]
fn another_name_takes_everything_along() {
    let mut studio = Studio::open(MIRA);
    let person = |view: &View, card: &str| view.people.iter().find(|one| *one.card == *card).cloned();
    studio.until(|view| person(view, MIRA).is_some_and(|mira| mira.who.portrait.is_some()));
    let face = person(studio.view(), MIRA).unwrap().who.portrait.clone().unwrap();
    studio.done(Command::Characters(Arrange::Rate { card: MIRA.into(), stars: Some(5) }));
    // A session that is open, and one that isn't.
    studio.done(Command::Sessions(Sit::Look));
    for _ in 0..2 {
        studio.done(Command::Sessions(Sit::Card(Some(MIRA.into()))));
    }
    let id = Arc::clone(&studio.view().session.as_ref().unwrap().id);
    let learns = json!({ "cards": [ARCHIVIST, MIRA], "fields": {} });
    studio.done(Command::Session { id, work: Work::Set { what: "examples".into(), to: learns } });
    let chat = studio.desk.window.chat(sample::LAMP_ROOM);
    let count = studio.view().chats.iter().filter(|line| line.chat.character == MIRA).count();
    assert!(count > 0);

    studio.edit(Edit::Text("personality", "Dry.".into()));
    studio.craft(Craft::Rename("Mira: of the Light ".into()));
    const LIGHT: &str = "Mira of the Light.png";
    let card = studio.card();
    assert_eq!((&*card.card, card.work.name(), card.saving.clone()), (MIRA, "Mira: of the Light", Saving::Waits));
    assert_eq!(labels(&card), ["Name", "Personality"]);
    let card = studio.saved();
    assert_eq!((&*card.card, card.work.name()), (LIGHT, "Mira: of the Light"));
    assert!(studio.file(MIRA).is_none());
    assert_eq!(studio.file(LIGHT).unwrap().card.text("personality"), "Dry.");

    let view = studio.view();
    let mira = person(view, LIGHT).unwrap();
    assert_eq!((mira.rating, &*mira.who.name), (Some(5), "Mira: of the Light"));
    assert!(Arc::ptr_eq(mira.who.portrait.as_ref().unwrap(), &face), "the picture isn't read again for it");
    assert_eq!(view.chats.iter().filter(|line| line.chat.character == LIGHT).count(), count);
    let open = view.chat.as_ref().unwrap();
    assert_eq!((&open.chat, &*open.character.name, open.blocked.clone()), (&chat.chat, "Mira: of the Light", None));
    let files: Vec<_> = view.sessions.iter().map(|line| line.about.file.as_deref()).collect();
    assert_eq!(files, [Some(LIGHT), Some(LIGHT)]);
    let root = studio.desk.root();
    let journals = Library::open(root).unwrap().sessions().unwrap().into_iter();
    let journals: Vec<String> = journals.map(|session| std::fs::read_to_string(session.journal()).unwrap()).collect();
    assert!(journals.iter().any(|text| text.contains(&format!(r#""cards":["{ARCHIVIST}","{LIGHT}"]"#))));

    // It is said in a chat that is open, which is saved under the new name.
    studio.desk.window.act(wackchatter_engine::Act::Rename("Still here".into()));
    let stored = studio.desk.stored_when(sample::LAMP_ROOM, |chat| chat.title == "Still here");
    assert_eq!(stored.character, LIGHT);

    // It gets its own name again the same way.
    studio.craft(Craft::Rename("Mira Vale".into()));
    assert_eq!(*studio.saved().card, *MIRA);
    assert_eq!(studio.view().chats.iter().filter(|line| line.chat.character == MIRA).count(), count);
    // Nothing is no name, and the same one is nothing to do.
    studio.craft(Craft::Rename("  ".into()));
    studio.craft(Craft::Rename("Mira Vale".into()));
    assert_eq!((studio.card().work.name(), studio.card().saving.clone()), ("Mira Vale", Saving::Done));
}

#[test]
fn a_deleted_card_leaves_its_chats_in_the_bin() {
    let mut studio = Studio::open(MIRA);
    studio.done(Command::Sessions(Sit::Look));
    studio.done(Command::Sessions(Sit::Card(Some(MIRA.into()))));
    studio.done(Command::Characters(Arrange::Rate { card: MIRA.into(), stars: Some(5) }));
    studio.desk.window.chat(sample::LAMP_ROOM);
    let count = studio.view().chats.iter().filter(|line| line.chat.character == MIRA).count();
    studio.edit(Edit::Text("personality", "Dry.".into()));
    studio.craft(Craft::Delete(MIRA.into()));
    let view = studio.view();
    assert!(view.studio.open.is_none() && view.chat.is_none() && view.people.len() == 2);
    assert!(view.chats.iter().all(|line| line.chat.character != MIRA));
    assert!(view.sessions.iter().all(|line| line.about.file.is_none()));
    assert!(studio.file(MIRA).is_none());
    let library = studio.library();
    assert!(library.waiting_cards().unwrap().is_empty());
    assert_eq!(library.bin().unwrap().iter().filter(|chat| chat.character == MIRA).count(), count);
    studio.desk.window.engine.stop();
    assert_eq!(studio.desk.settings()["characterRatings"], json!({}));
}

#[test]
fn new_cards_come_in_and_go_out() {
    let mut studio = Studio::new();
    studio.craft(Craft::New);
    let card = studio.card();
    assert_eq!((&*card.card, &*card.folder), ("Untitled Character.png", "Drafts"));
    let wrong: Vec<Section> = card.problems.iter().map(|problem| problem.section).collect();
    assert_eq!(wrong, [Section::Greetings], "there is nothing to begin a chat with yet");
    studio.craft(Craft::Place("Harbour".into()));
    assert_eq!((&*studio.card().folder, labels(&studio.card())), ("Harbour", vec!["Folder"]));
    assert_eq!(studio.file("Untitled Character.png").unwrap().file.folder, "Drafts");
    studio.craft(Craft::PutBack);
    assert_eq!(&*studio.card().folder, "Drafts");

    studio.craft(Craft::Duplicate(ARCHIVIST.into()));
    let (copy, first) = (studio.card(), studio.file(ARCHIVIST).unwrap());
    assert_eq!((&*copy.card, &*copy.folder), ("The Archivist1.png", "Small hours"));
    assert_eq!(studio.file("The Archivist1.png").unwrap().card, first.card);
    let last = studio.view().studio.last.clone().unwrap();
    assert!(*last.0 == *copy.card && last.1 > 0);

    let folder = studio.desk.folder.path().to_owned();
    let outside = |name: &str| folder.join(name);
    let (picture, text) = (outside("out.png"), outside("out.json"));
    studio.edit(Edit::Text("scenario", "Midnight.".into()));
    studio.craft(Craft::Export { card: "The Archivist1.png".into(), to: picture.clone() });
    studio.craft(Craft::Export { card: "The Archivist1.png".into(), to: text.clone() });
    let json: Value = serde_json::from_str(&std::fs::read_to_string(&text).unwrap()).unwrap();
    assert_eq!(Card::read(json.clone()).unwrap().text("scenario"), "Midnight.", "with what was only just typed");
    assert_eq!(json["data"]["extensions"]["fav"], json!(false));
    // So has a copy, and the card itself still waits for somebody to save it.
    studio.craft(Craft::Duplicate("The Archivist1.png".into()));
    let card = studio.card();
    assert_eq!((&*card.card, card.saving.clone()), ("The Archivist2.png", Saving::Done));
    assert_eq!(studio.file("The Archivist2.png").unwrap().card.text("scenario"), "Midnight.");
    assert_ne!(studio.file("The Archivist1.png").unwrap().card.text("scenario"), "Midnight.");
    assert!(studio.library().waiting("The Archivist1.png").unwrap().is_some());

    std::fs::write(outside("notes.json"), "[]").unwrap();
    let files = vec![picture, outside("notes.json")];
    let view = studio.craft(Craft::Import { files, folder: "Harbour".into() });
    assert!(view.problem.as_deref().is_some_and(|why| why.starts_with("notes.json")), "{:?}", view.problem);
    let card = studio.card();
    assert_eq!((&*card.card, &*card.folder), ("The Archivist3.png", "Harbour"));
    assert_eq!(card.work.text("scenario"), "Midnight.");
}

#[test]
fn a_card_that_is_duplicated_from_elsewhere_doesnt_open() {
    let mut studio = Studio::new();
    studio.craft(Craft::Look(false));
    let before = studio.view().people.len();
    let view = studio.craft(Craft::Duplicate(ARCHIVIST.into()));
    assert!(view.studio.open.is_none() && view.problem.is_none());
    assert_eq!(view.people.len(), before + 1);
    assert!(view.people.iter().any(|person| *person.card == *"The Archivist1.png"));
}

#[test]
fn a_card_has_its_own_lorebook_to_work_on() {
    let mut studio = Studio::open(MIRA);
    assert_eq!(studio.read(None).unwrap().entries.len(), 0);
    studio.done(Command::Lore(Shelve::Add(Tome::Studio)));
    let book = studio.view().books.open.clone().unwrap();
    let uid = book.entry.expect("a new one is open");
    let put =
        |field: &'static str, value: Value| Command::Lore(Shelve::Put { book: Tome::Studio, entry: uid, field, value });
    studio.done(put("content", json!("The gate sticks.")));
    let card = studio.card();
    assert_eq!(card.problems.len(), 1, "nothing sets it off");
    studio.done(put("key", json!(["gate"])));
    let card = studio.card();
    assert!(card.problems.is_empty() && card.cost.lore[0].tokens > 0);
    assert_eq!(labels(&card), ["Lore: gate"]);
    studio.saved();
    let file = studio.file(MIRA).unwrap();
    let written = &file.card.data()["character_book"];
    assert_eq!((&written["name"], &written["entries"][0]["keys"]), (&json!("Mira Vale's Lorebook"), &json!(["gate"])));

    studio.done(put("content", json!("The gate is stuck.")));
    assert_eq!(labels(&studio.card()), ["Lore: gate"]);
    let card = studio.edit(Edit::PutBack(Part::Entry(uid)));
    let entries = &studio.view().books.open.as_ref().unwrap().entries;
    assert_eq!((entries[0].text("content"), card.since.len()), ("The gate sticks.", 0));
    studio.craft(Craft::Open(None));
    assert!(studio.library().waiting(MIRA).unwrap().is_none(), "what was put back is nothing to keep");
}

#[test]
fn a_greeting_is_read_as_a_chat_shows_it() {
    let mut studio = Studio::open(MIRA);
    studio.edit(Edit::Text("first_mes", "Hello {{user}}, I am {{char}}. *waves*".into()));
    studio.craft(Craft::Read(Some(Greeting::First)));
    let reads = studio.card().reads.clone().unwrap();
    let [Block::Paragraph(words)] = &reads.1[..] else { panic!("one paragraph: {reads:?}") };
    let said = format!("{words:?}");
    assert!(said.contains("Mira Vale") && !said.contains("{{") && reads.0 == Greeting::First, "{said}");
    studio.craft(Craft::Read(None));
    assert!(studio.card().reads.is_none());
}

#[test]
fn what_a_co_creator_saves_into_an_open_card_is_taken_in() {
    let mut studio = Studio::open(MIRA);
    studio.done(Command::Sessions(Sit::Card(Some(MIRA.into()))));
    let id = Arc::clone(&studio.view().session.as_ref().unwrap().id);
    let work = |work: Work| Command::Session { id: Arc::clone(&id), work };
    studio.done(work(Work::Type { place: "scenario".into(), value: "Theirs.".into() }));
    studio.edit(Edit::Text("personality", "Mine.".into()));
    studio.done(work(Work::Save { choices: HashMap::new(), new: None }));
    let card = studio.card();
    assert_eq!((card.work.text("scenario"), card.work.text("personality")), ("Theirs.", "Mine."));
    assert_eq!(labels(&card), ["Personality"]);
    studio.saved();
    let file = studio.file(MIRA).unwrap();
    assert_eq!((file.card.text("scenario"), file.card.text("personality")), ("Theirs.", "Mine."));
}

#[test]
fn a_card_that_cannot_be_written_is_kept_until_it_can() {
    let mut studio = Studio::open(MIRA);
    let path = studio.file(MIRA).unwrap().file.path;
    let away = path.with_extension("away");
    std::fs::rename(&path, &away).unwrap();
    studio.edit(Edit::Text("personality", "Dry.".into()));
    studio.craft(Craft::Save);
    assert!(matches!(studio.card().saving, Saving::Failed(_)));
    assert_eq!(labels(&studio.card()), ["Personality"]);
    std::fs::rename(&away, &path).unwrap();
    // Somebody who goes on without saving again loses nothing either.
    studio.craft(Craft::Open(None));
    studio.craft(Craft::Open(Some(MIRA.into())));
    assert_eq!(studio.card().saving, Saving::Waits);
    studio.saved();
    assert_eq!(studio.file(MIRA).unwrap().card.text("personality"), "Dry.");
}
