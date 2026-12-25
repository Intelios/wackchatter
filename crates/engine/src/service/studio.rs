//! What becomes of a card in the Studio.
//!
//! It is worked on in memory and written down once somebody stops typing. Whatever something else wrote
//! to it meanwhile stays, as with a lorebook. A card is known by its file and its file is called after
//! it, so another name has more to it: everything that knows somebody by the file is told.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use wackchatter_library::{self as library, Character, Error, Job};
use wackchatter_story::card::Card;
use wackchatter_story::card::work::{Edit, Part, Work};
use wackchatter_story::chat::Chat;
use wackchatter_story::js;
use wackchatter_story::lore::Book;
use wackchatter_story::markdown::read;
use wackchatter_story::preset::Preset;
use wackchatter_story::scene::Scene;

use super::characters::called;
use super::saving::{DRAFTS, cut};
use super::sessions::NAMELESS;
use super::{Service, now};
use crate::cocreator::{Desk, Kind};
use crate::pictures::Pictures;
use crate::portrait::Portraits;
use crate::reply::End;
use crate::studio::{Crafted, Greeting, Saving, Studio};

/// How long somebody stops typing before a card is written. Its picture goes with it every time.
const CALM: Duration = Duration::from_millis(700);

/// What can be done in the Studio. Each card goes by the name of its file.
#[derive(Clone, Debug, PartialEq)]
pub enum Craft {
    /// Somebody comes in, or goes.
    Look(bool),
    /// Work on this card, or put it away. One that can't be written down stays.
    Open(Option<String>),
    /// Make a new one, and work on that. So do the next two.
    New,
    Import {
        files: Vec<PathBuf>,
        folder: String,
    },
    Duplicate(String),
    /// Write it to a file for somebody else, as a picture or as JSON.
    Export {
        card: String,
        to: PathBuf,
    },
    /// Change something about the card that is worked on.
    Edit(Edit),
    /// Give it another name.
    Rename(String),
    Place(String),
    /// Give it the picture in this file.
    Face(PathBuf),
    /// Have it as it was when it was opened.
    PutBack,
    /// Read one of its greetings as a chat would show it.
    Read(Option<Greeting>),
    /// Delete a card for good. Every chat with it goes into the bin.
    Delete(String),
}

/// The card that is worked on.
pub(super) struct Held {
    turn: u64,
    /// As its file last was.
    character: Character,
    opened: Work,
    opened_in: String,
    /// What of it is on the disk.
    saved: Work,
    now: Work,
    touched: Instant,
    refused: Option<Arc<str>>,
    reads: Option<Greeting>,
}

/// What this thread knows of the Studio.
#[derive(Default)]
pub(super) struct Crafting {
    looks: bool,
    held: Option<Held>,
    /// How many cards were opened so far.
    turns: u64,
    /// Something is another than what is shown.
    pub stale: bool,
}

impl Held {
    fn new(character: Character, turn: u64) -> Self {
        let opened = Work::new(character.card.clone());
        Self {
            turn,
            opened_in: character.file.folder.clone(),
            saved: opened.clone(),
            now: opened.clone(),
            opened,
            character,
            touched: Instant::now(),
            refused: None,
            reads: None,
        }
    }

    fn card(&self) -> &str {
        &self.character.file.avatar
    }

    fn is_saved(&self) -> bool {
        self.now == self.saved
    }

    /// Takes in its file as it is now. What isn't in there yet stays on top of it.
    fn take_in(&mut self, character: Character) {
        if character.card != self.character.card {
            let theirs = Work::new(character.card.clone());
            if self.is_saved() {
                self.now = theirs.clone();
            } else {
                self.now = Work::new(self.now.onto(&self.saved, &character.card));
            }
            self.saved = theirs;
        }
        self.character = character;
    }
}

impl Crafting {
    /// Whatever was worked on is in a library that is closed.
    pub fn put_away(&mut self) {
        (self.held, self.stale) = (None, true);
    }

    /// The lorebook in the card that is worked on, and what it is called.
    pub fn book(&self) -> Option<(Arc<str>, Arc<Book>)> {
        let held = self.held.as_ref()?;
        let name = match held.now.book().name() {
            "" => format!("{}'s Lorebook", held.now.name()),
            name => name.to_owned(),
        };
        Some((name.into(), Arc::new(held.now.book().clone())))
    }

    /// Changes that book, and says whether it is another one now.
    pub fn revise(&mut self, change: impl FnOnce(&mut Book)) -> bool {
        let Some(held) = &mut self.held else { return false };
        let before = held.now.book().clone();
        change(held.now.book_mut());
        let changed = *held.now.book() != before;
        if changed {
            (held.touched, self.stale) = (Instant::now(), true);
        }
        changed
    }
}

impl Service {
    pub(super) fn craft(&mut self, what: Craft) -> library::Result<()> {
        self.crafting.stale = true;
        match what {
            Craft::Look(looks) => self.crafting.looks = looks,
            Craft::Open(card) => self.take_up(card.as_deref())?,
            Craft::New => {
                let card = Card::blank().with(Map::from_iter([("name".to_owned(), json!(NAMELESS))]));
                self.take_in_card(|library| library.add_character(&card, None, DRAFTS))?;
            }
            Craft::Import { files, folder } => {
                let mut failed = Vec::new();
                let mut last = None;
                let Some(stock) = &self.stock else { return Ok(()) };
                for file in &files {
                    match stock.shelf.library.import_character(file, &folder) {
                        Ok(character) => last = Some(character),
                        Err(Error::Damaged { why, .. }) => failed.push(format!("{}: {why}", called(file))),
                        Err(why) => failed.push(format!("{}: {why}", called(file))),
                    }
                }
                if let Some(last) = last {
                    self.take_in_card(|_| Ok(last))?;
                }
                if !failed.is_empty() {
                    self.refuse(&failed.join("\n"));
                }
            }
            Craft::Duplicate(card) => {
                self.save_craft(true);
                self.take_in_card(|library| {
                    let Some(of) = library.character(&card)? else { return Err(Error::NoName(card)) };
                    let picture = std::fs::read(&of.file.path)
                        .map_err(|error| Error::File { path: of.file.path.clone(), error })?;
                    library.add_character(&of.card, Some(&picture), &of.file.folder)
                })?;
            }
            Craft::Export { card, to } => {
                self.save_craft(true);
                let Some(stock) = &self.stock else { return Ok(()) };
                stock.shelf.library.export_character(&card, &to)?;
            }
            Craft::Edit(Edit::PutBack(Part::Name)) => {
                let name = self.crafting.held.as_ref().map(|held| held.opened.name().to_owned());
                self.call_card(&name.unwrap_or_default())?;
            }
            Craft::Edit(Edit::PutBack(Part::Folder)) => {
                let folder = self.crafting.held.as_ref().map(|held| held.opened_in.clone());
                self.place_card(&folder.unwrap_or_default())?;
            }
            Craft::Edit(edit) => {
                let Some(held) = &mut self.crafting.held else { return Ok(()) };
                held.now.edit(edit, &held.opened);
                held.touched = Instant::now();
                self.lectern.stale = true;
                self.later();
            }
            Craft::Rename(name) => self.call_card(&name)?,
            Craft::Place(folder) => self.place_card(&folder)?,
            Craft::Face(path) => self.give_card_a_face(&path)?,
            Craft::PutBack => {
                let Some(held) = &mut self.crafting.held else { return Ok(()) };
                let (name, folder) = (held.opened.name().to_owned(), held.opened_in.clone());
                for since in held.now.since(&held.opened, ["", ""]) {
                    if since.part != Part::Name {
                        held.now.edit(Edit::PutBack(since.part), &held.opened);
                    }
                }
                self.lectern.stale = true;
                self.save_craft(true);
                self.place_card(&folder)?;
                // The file goes by the name, so it comes last.
                self.call_card(&name)?;
            }
            Craft::Read(greeting) => {
                if let Some(held) = &mut self.crafting.held {
                    held.reads = greeting;
                }
            }
            Craft::Delete(card) => self.delete_card(&card)?,
        }
        Ok(())
    }

    /// Works on another card, once this one is on the disk.
    fn take_up(&mut self, card: Option<&str>) -> library::Result<()> {
        if card.is_some() && self.crafting.held.as_ref().map(Held::card) == card {
            return Ok(());
        }
        self.save_craft(true);
        if let Some(why) = self.crafting.held.as_ref().and_then(|held| held.refused.clone()) {
            self.refuse(&why);
            return Ok(());
        }
        let Some(stock) = &self.stock else { return Ok(()) };
        let character = match card {
            Some(card) => {
                let character = stock.shelf.library.character(card)?;
                if character.is_none() {
                    self.refuse("This character's card isn't in your library any more.");
                    return Ok(());
                }
                character
            }
            None => None,
        };
        self.crafting.turns += 1;
        self.crafting.held = character.map(|character| Held::new(character, self.crafting.turns));
        self.lectern.stale = true;
        Ok(())
    }

    /// Works on a card that has only just come into the library.
    fn take_in_card(
        &mut self,
        make: impl FnOnce(&library::Library) -> library::Result<Character>,
    ) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let made = make(&stock.shelf.library)?;
        self.cards_changed()?;
        self.take_up(Some(&made.file.avatar))
    }

    /// Lists everybody as they are now, and shows whoever is new.
    fn cards_changed(&mut self) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        stock.meet_everybody(&self.portraits)?;
        self.fetch_faces();
        self.show_people();
        self.crafting.stale = true;
        Ok(())
    }

    /// The same after a change to this one, whom somebody may be talking to.
    fn card_changed(&mut self, card: &str) -> library::Result<()> {
        self.cards_changed()?;
        let mut played = false;
        for at in 0..self.open.len() {
            if self.open[at].chat.character == card {
                self.read_again(at);
                self.open[at].hear();
                played = true;
            }
        }
        if played {
            self.show();
        }
        Ok(())
    }

    /// Writes the card down, unless somebody is in the middle of a word. `all` for one that has to be on
    /// the disk now.
    pub(super) fn save_craft(&mut self, all: bool) {
        let Some(held) = self.crafting.held.as_mut().filter(|held| !held.is_saved()) else { return };
        let due = held.touched + CALM;
        if !all && due > Instant::now() {
            self.due = Some(self.due.map_or(due, |before| before.min(due)));
            return;
        }
        let Some(stock) = &self.stock else { return };
        let library = &stock.shelf.library;
        let (portraits, pictures) = (&self.portraits, &self.pictures);
        let written = || {
            let Some(there) = library.character(held.card())? else { return Ok(None) };
            let card = held.now.onto(&held.saved, &there.card);
            // What only this page knows of, such as an update that says nothing yet, is nothing to write.
            let written =
                if card == there.card { there.clone() } else { library.save_character(&there, &card, None)? };
            same_picture(portraits, pictures, &there, &written);
            Ok::<_, Error>(Some((there, written)))
        };
        match written() {
            Ok(Some((there, written))) => {
                if there.card == held.character.card {
                    held.saved = held.now.clone();
                } else {
                    // Somebody else wrote to it.
                    held.now = Work::new(written.card.clone());
                    held.saved = held.now.clone();
                    self.lectern.stale = true;
                }
                let changed = written.card != there.card;
                (held.character, held.refused) = (written, None);
                let card = held.card().to_owned();
                if changed && let Err(error) = self.card_changed(&card) {
                    self.refuse(&error.to_string());
                }
            }
            Ok(None) => held.refused = Some("This card isn't in your library any more.".into()),
            Err(error) => held.refused = Some(error.to_string().into()),
        }
        self.crafting.stale = true;
    }

    /// Takes in what something else did to the card: a Co-Creator, another folder, a book with another
    /// name.
    pub(super) fn craft_again(&mut self) {
        let (Some(stock), Some(held)) = (&self.stock, &mut self.crafting.held) else { return };
        let Some(person) = stock.people.iter().find(|person| *person.card == *held.card()) else { return };
        let modified = held.character.modified.and_then(crate::people::since);
        if person.facts.path == held.character.file.path && person.facts.modified == modified {
            return;
        }
        if let Ok(Some(character)) = stock.shelf.library.character(held.card()) {
            held.take_in(character);
            (self.crafting.stale, self.lectern.stale) = (true, true);
        }
    }

    /// Gives the card another name, and its file with it.
    fn call_card(&mut self, name: &str) -> library::Result<()> {
        let name = js::trim(name);
        let same = self.crafting.held.as_ref().is_none_or(|held| held.now.name() == name);
        if name.is_empty() || same {
            return Ok(());
        }
        self.save_craft(true);
        let (Some(stock), Some(held)) = (&mut self.stock, &mut self.crafting.held) else { return Ok(()) };
        if let Some(why) = held.refused.clone() {
            self.refuse(&why);
            return Ok(());
        }
        let library = &stock.shelf.library;
        let from = held.card().to_owned();
        let mut called = held.now.clone();
        called.rename(name);
        let renamed = library.rename_character(&held.character, &called.onto(&held.saved, &held.character.card))?;
        let to = renamed.file.avatar.clone();
        same_picture(&self.portraits, &self.pictures, &held.character, &renamed);
        (held.now, held.saved, held.character) = (called.clone(), called, renamed);
        if to != from {
            self.follow_card(&from, Some(&to))?;
        }
        self.lectern.stale = true;
        self.card_changed(&to)
    }

    fn place_card(&mut self, folder: &str) -> library::Result<()> {
        let (Some(stock), Some(held)) = (&self.stock, &self.crafting.held) else { return Ok(()) };
        if held.character.file.folder == folder {
            return Ok(());
        }
        let card = held.card().to_owned();
        stock.shelf.library.place_character(&card, folder)?;
        if let Some(placed) = stock.shelf.library.character(&card)? {
            same_picture(&self.portraits, &self.pictures, &held.character, &placed);
        }
        self.card_changed(&card)
    }

    fn give_card_a_face(&mut self, path: &Path) -> library::Result<()> {
        self.save_craft(true);
        let bytes = std::fs::read(path).map_err(|error| Error::File { path: path.to_owned(), error })?;
        let picture = match cut(&bytes) {
            Ok(picture) => picture,
            Err(why) => {
                self.refuse(&format!("This picture can't be used: {}.", why.0));
                return Ok(());
            }
        };
        let (Some(stock), Some(held)) = (&self.stock, &mut self.crafting.held) else { return Ok(()) };
        let library = &stock.shelf.library;
        let Some(there) = library.character(held.card())? else { return Ok(()) };
        let given = library.save_character(&there, &there.card, Some(&picture))?;
        held.take_in(given);
        let card = held.card().to_owned();
        self.card_changed(&card)
    }

    /// Deletes a card. Its chats go where deleted chats go, and can be taken out again.
    fn delete_card(&mut self, card: &str) -> library::Result<()> {
        let of_it = |open: &crate::open::Open| open.chat.character == card;
        for at in 0..self.open.len() {
            if of_it(&self.open[at]) {
                self.settle(at, End::Stopped);
                self.stop_memory(at);
            }
        }
        // What is in the bin is each chat as it was last seen.
        self.save();
        let Some(stock) = &mut self.stock else { return Ok(()) };
        for chat in stock.chats.with(card)? {
            stock.chats.delete(&chat, now())?;
            self.inspector.forget(Some(&chat));
        }
        stock.shelf.library.remove_character(card)?;
        let on_screen = self.open.iter().any(|open| of_it(open) && self.current.as_ref() == Some(&open.chat.id));
        self.open.retain(|open| !of_it(open));
        if on_screen {
            self.current = None;
            self.show();
        }
        if self.crafting.held.as_ref().is_some_and(|held| held.card() == card) {
            self.crafting.held = None;
            self.lectern.stale = true;
        }
        self.studied = self.studied.take().filter(|studied| studied != card);
        self.show_sheet();
        self.follow_card(card, None)?;
        self.cards_changed()?;
        self.binned();
        Ok(())
    }

    /// Tells everything that knows a character by their file what that is called now, or that it is gone.
    fn follow_card(&mut self, from: &str, to: Option<&str>) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        if let Some(to) = to {
            // Whatever isn't in the file yet goes there under the old name.
            for open in self.open.iter_mut().filter(|open| open.chat.character == from) {
                to.clone_into(&mut open.chat.character);
            }
            stock.chats.follow(from, to)?;
            if self.studied.as_deref() == Some(from) {
                self.studied = Some(to.to_owned());
            }
        }
        if stock.shelf.settings.follow_character(from, to) {
            stock.settled = false;
            self.soon();
        }
        let Some(stock) = &self.stock else { return Ok(()) };
        for folder in stock.shelf.library.sessions()? {
            if let Some(at) = self.sittings.iter().position(|sitting| sitting.id == folder.id) {
                self.sittings[at].follow_card(from, to);
                continue;
            }
            // Most have nothing to do with it, and reading one whole takes a while.
            let named = |path: &Path| std::fs::read_to_string(path).ok().filter(|text| text.contains(from));
            if named(&folder.journal()).is_some()
                && let Ok(mut desk) = Desk::open(&folder.journal(), Vec::new())
            {
                follow_in(&mut desk, from, to);
            }
            if let Some(tests) = named(&folder.tests()).and_then(|text| js::parse(&text).ok()) {
                let mut now = tests.clone();
                follow_in_tests(&mut now, from, to);
                if now != tests {
                    folder.write(&folder.tests(), &js::stringify(&now)).ok();
                }
            }
        }
        self.arena_moved(from, to)?;
        self.show_session();
        self.list_sessions()
    }

    /// Shows the Studio as it is now, if somebody is there and anything is another.
    pub(super) fn show_studio(&mut self) {
        if !std::mem::take(&mut self.crafting.stale) {
            return;
        }
        let model = self.stock.as_ref().and_then(|stock| stock.shelf.settings.pick(Job::Chat));
        let counter = self.counter(model.as_ref().map_or("", |pick| &pick.model));
        let reads = self.read_greeting();
        let Some(stock) = self.stock.as_ref().filter(|_| self.crafting.looks || self.crafting.held.is_some()) else {
            return self.shared.show(|view| view.studio = Studio::default());
        };
        // The first of several, as they are listed: a library that was copied has many from the same moment.
        let last = stock.people.iter().rev().max_by_key(|person| person.facts.modified);
        let last = last.map(|person| {
            let card = stock.shelf.library.character(&person.card).ok().flatten();
            let tokens = card.map_or(0, |character| counter.text(character.card.text("description")));
            (Arc::clone(&person.card), tokens)
        });
        let open = self.crafting.held.as_ref().map(|held| {
            let folder = &held.character.file.folder;
            Arc::new(Crafted {
                turn: held.turn,
                card: held.card().into(),
                folder: folder.as_str().into(),
                cost: Arc::new(held.now.cost(|text| counter.text(text))),
                problems: held.now.problems().into(),
                since: held.now.since(&held.opened, [&held.opened_in, folder]).into(),
                work: Arc::new(held.now.clone()),
                saving: match &held.refused {
                    Some(why) => Saving::Failed(Arc::clone(why)),
                    None if held.is_saved() => Saving::Done,
                    None => Saving::Soon,
                },
                reads,
            })
        });
        self.shared.show(|view| view.studio = Studio { last, open });
    }

    /// The greeting somebody reads, as a chat that begins with it would show it.
    fn read_greeting(&mut self) -> Option<Arc<(Greeting, Vec<wackchatter_story::markdown::Block>)>> {
        let (stock, held) = (self.stock.as_ref()?, self.crafting.held.as_ref()?);
        let reads = held.reads?;
        let greeting = json!([reads.of(&held.now)?]);
        let card = held.now.card();
        let alone = Map::from_iter([
            ("first_mes".to_owned(), greeting[0].clone()),
            ("alternate_greetings".to_owned(), Value::Array(Vec::new())),
        ]);
        let settings = &stock.shelf.settings;
        let you = settings.persona().and_then(|id| stock.persona(id));
        let chat = Chat::start(held.card(), &card.with(alone), you.map(|you| &*you.id), "off", (0, ""));
        let persona = you.map(|you| (&*you.name, &*you.description));
        let mut scene = Scene::new(Some(&card), persona, &chat, &Preset::default());
        scene.now = crate::cast::now();
        let shown = scene.show(&chat.messages, &stock.shelf.scripts, &mut self.patterns);
        Some(Arc::new((reads, read(&shown.first()?.text))))
    }
}

impl super::sessions::Sitting {
    /// A card this session may know is called something else now, or is gone.
    fn follow_card(&mut self, from: &str, to: Option<&str>) {
        follow_in(&mut self.desk(), from, to);
        self.bench.follow_card(from, to);
        self.forget_examples();
        self.touch();
    }
}

/// The picture on a card is the same after this, though it may be in another file. Nobody has to wait for
/// it, or see it come and go.
fn same_picture(portraits: &Portraits, pictures: &Pictures, from: &Character, to: &Character) {
    let at = |one: &Character| one.modified.and_then(crate::people::since);
    if (&from.file.path, from.modified) != (&to.file.path, to.modified) {
        portraits.rewritten(&from.file.path, &to.file.path);
        pictures.also((&from.file.path, at(from)), (&to.file.path, at(to)));
    }
}

fn follow_in(desk: &mut Desk, from: &str, to: Option<&str>) {
    if desk.kind() == Kind::Card && desk.file() == Some(from) {
        desk.moved(to).ok();
    }
    let Some(mut examples) = desk.setting("examples").cloned() else { return };
    let Some(cards) = examples.get_mut("cards").and_then(Value::as_array_mut) else { return };
    if cards.iter().any(|card| card == from) {
        match to {
            Some(to) => cards.iter_mut().filter(|card| *card == from).for_each(|card| *card = to.into()),
            None => cards.retain(|card| card != from),
        }
        desk.set("examples", examples).ok();
    }
}

/// A test goes on without its card, and says that it is gone.
fn follow_in_tests(tests: &mut Value, from: &str, to: Option<&str>) {
    let Some(to) = to else { return };
    for test in tests.get_mut("tests").and_then(Value::as_array_mut).into_iter().flatten() {
        for place in ["/setup/card", "/chat/characterId"] {
            if let Some(card) = test.pointer_mut(place).filter(|card| *card == from) {
                *card = to.into();
            }
        }
    }
}
