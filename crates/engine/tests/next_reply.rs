//! A chat's next request, from the files up. What goes where in it is `wackchatter_story`'s to test.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use wackchatter_engine::cast::{Cast, Ready, Shelf, Wanted};
use wackchatter_engine::model::Model;
use wackchatter_library::{Connection, Library, sample};
use wackchatter_story::chat::{Chat, Message, Swipe};
use wackchatter_story::lore::Owner;
use wackchatter_story::prompt::Kind;
use wackchatter_story::tokens::{Counter, Encoding};
use wackcore::catalog::Listing;

struct Desk {
    folder: tempfile::TempDir,
    chat: Chat,
    counter: Counter,
}

impl Desk {
    fn new(chat: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let library = sample::write(folder.path(), false).unwrap();
        let chat = library.chats().unwrap().get(chat).unwrap().unwrap();
        Self { folder, chat, counter: Counter::new(Encoding::Cl100k) }
    }

    /// Writes a JSON file over with something changed in it, or a new one.
    fn change(&self, file: &str, change: Value) {
        let path = self.folder.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut json: Value = fs::read_to_string(&path).map_or(json!({}), |text| serde_json::from_str(&text).unwrap());
        json.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        fs::write(path, json.to_string()).unwrap();
    }

    fn say(&mut self, text: &str) {
        self.chat.messages.push(Message::new("new", "Sam", true, Swipe::new(text, "")));
    }

    /// The request to a model that can read so many tokens.
    fn ask(&self, kind: Kind, window: Option<u64>) -> Option<Ready> {
        let shelf = Shelf::new(Library::open(self.folder.path()).unwrap()).unwrap();
        let cast = Cast::read(&self.chat, &shelf);
        assert!(cast.problems.is_empty(), "{:?}", cast.problems);
        let connection = Connection::read(&json!({ "id": "a", "baseUrl": "https://example.com/v1" })).unwrap();
        let listing = Listing { context: window, ..Listing::default() };
        let model = Model::known(&connection, None, "made/up", Some(listing)).unwrap();
        cast.ask(&self.chat, &Wanted { kind, ..Wanted::default() }, &shelf, &model, &self.counter)
    }
}

/// A lorebook with one entry that is always on.
fn book(text: &str) -> Value {
    json!({ "entries": { "0": { "uid": 0, "key": [], "constant": true, "content": text, "position": 0, "order": 100 } } })
}

#[test]
fn everything_a_chat_has_goes_into_its_request() {
    let mut desk = Desk::new(sample::LAMP_ROOM);
    desk.change("lorebooks/Harbour.json", book("Lore of the harbour."));
    desk.change("lorebooks/Sam.json", book("Lore of Sam."));
    desk.change("settings.json", json!({ "globalLorebooks": ["Harbour", "Sam", "Never written"] }));
    desk.change("personas/sam.json", json!({ "lorebookId": "Sam", "position": "atDepth", "depth": 0 }));
    let details = json!({
        "persona": "sam", "authorNote": { "text": "Keep {{user}} dry." }, "summary": { "text": "They met." },
        "memoryMode": "classic",
        "guides": [{ "id": "g", "name": "G", "text": "Mention the tide.", "enabled": true }],
    });
    desk.chat.metadata.extend(details.as_object().unwrap().clone());
    desk.say("The lamp is out.");

    let ready = desk.ask(Kind::Send, Some(1_000_000)).unwrap();
    let said = |text: &str| ready.prompt.messages.iter().filter(|message| message.text.contains(text)).count();
    for text in [
        "Lore of the harbour.\nLore of Sam.",
        "Keep Sam dry.",
        "[Summary: They met.]",
        "Mention the tide.",
        "lamp is out",
    ] {
        assert_eq!(said(text), 1, "{text}");
    }
    let newest = ready.prompt.messages.iter().position(|message| message.text == "The lamp is out.").unwrap();
    assert!(ready.prompt.messages[newest + 1].text.starts_with("Sam rows out"), "the persona, at depth 0");
    let owners: Vec<Owner> = ready.lore.fired.iter().map(|fired| fired.entry.owner).collect();
    assert_eq!(owners, [Owner::Persona, Owner::Everywhere], "a book asked for twice comes in once");
    assert_eq!(ready.outgoing.request.messages.len(), ready.prompt.messages.len());
    assert_eq!((ready.prompt.dropped, &ready.prompt.warnings), (0, &Vec::new()));

    desk.chat.metadata.insert("memoryMode".into(), json!("off"));
    let ready = desk.ask(Kind::Send, None).unwrap();
    assert!(!ready.prompt.messages.iter().any(|message| message.text.contains("They met.")));
}

#[test]
fn the_model_says_how_much_fits_and_not_the_preset() {
    let mut desk = Desk::new(sample::LONG);
    let preset = format!("presets/{}.json", sample::LONG_EVENINGS);
    desk.change(&preset, json!({ "openai_max_context": 4095, "openai_max_tokens": 300 }));
    // More than a quarter of the smaller window below.
    desk.change("lorebooks/Long.json", book(&"The tide came in. ".repeat(3_000)));
    desk.change("settings.json", json!({ "globalLorebooks": ["Long"] }));
    desk.say("And then?");

    for roomy in [Some(1_000_000), None] {
        let ready = desk.ask(Kind::Send, roomy).unwrap();
        assert_eq!((ready.prompt.short, ready.prompt.dropped, ready.lore.fired.len()), (false, 0, 1));
        assert!(ready.prompt.tokens > 40_000, "{}", ready.prompt.tokens);
    }
    let tight = desk.ask(Kind::Send, Some(40_000)).unwrap();
    assert!(tight.prompt.short && tight.prompt.dropped > 0 && tight.prompt.tokens <= 30_000);
    assert!(tight.lore.fired.is_empty(), "past its share once room is short");
    assert_eq!(tight.prompt.messages.iter().filter(|message| message.text == "And then?").count(), 1);
}

#[test]
fn a_reply_goes_on_from_what_it_replaces() {
    let mut desk = Desk::new(sample::LAMP_ROOM);
    let count = |ready: &Ready| ready.prompt.messages.iter().filter(|message| message.is_history()).count();
    assert!(!desk.chat.messages.last().unwrap().yours);
    let all = count(&desk.ask(Kind::Impersonate, None).unwrap());
    assert_eq!(count(&desk.ask(Kind::Continue, None).unwrap()), all);
    for kind in [Kind::Swipe, Kind::Regenerate] {
        let ready = desk.ask(kind, None).unwrap();
        assert_eq!((ready.kind, count(&ready)), (kind, all - 1), "without the reply itself");
    }

    desk.say("Well?");
    assert_eq!(desk.ask(Kind::Regenerate, None).unwrap().kind, Kind::Send, "there is nothing to replace");
    assert!(desk.ask(Kind::Swipe, None).is_none() && desk.ask(Kind::Continue, None).is_none());

    fs::remove_dir_all(desk.folder.path().join("characters")).unwrap();
    assert!(desk.ask(Kind::Send, None).is_none(), "nobody is left to reply");
}

#[test]
fn what_cannot_be_read_is_told() {
    let desk = Desk::new(sample::LAMP_ROOM);
    desk.change("settings.json", json!({ "globalLorebooks": ["Broken"] }));
    let folder: &Path = desk.folder.path();
    fs::create_dir_all(folder.join("lorebooks")).unwrap();
    fs::write(folder.join("lorebooks/Broken.json"), "{ not json").unwrap();
    let shelf = Shelf::new(Library::open(folder).unwrap()).unwrap();
    let cast = Cast::read(&desk.chat, &shelf);
    assert!(cast.character.is_some() && cast.preset.is_some());
    assert!(matches!(&*cast.problems, [problem] if problem.to_string().contains("Broken")), "{:?}", cast.problems);
}
