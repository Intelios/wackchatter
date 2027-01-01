//! What becomes of a card in the Studio.
//!
//! It is worked on in memory, and the library has none of it until somebody saves: neither what they
//! wrote nor another name, folder or picture. Until then all of it lies beside the library's cards, so
//! that somebody can go away from it or quit. Whatever something else writes to the card meanwhile
//! stays, as with a lorebook. A card is known by its file and its file is called after it, so another
//! name has more to it: everything that knows somebody by the file is told.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use wackchatter_library::{self as library, Character, Error, Job};
use wackchatter_story::card::Card;
use wackchatter_story::card::work::{Edit, How, Part, Since, Work};
use wackchatter_story::chat::Chat;
use wackchatter_story::js;
use wackchatter_story::lore::Book;
use wackchatter_story::markdown::read;
use wackchatter_story::preset::Preset;
use wackchatter_story::scene::Scene;

use super::characters::called;
use super::saving::{DRAFTS, cut};
use super::sessions::{NAMELESS, changed};
use super::{Service, now};
use crate::cocreator::{Desk, Kind};
use crate::pictures::Pictures;
use crate::portrait::Portraits;
use crate::reply::End;
use crate::session::Face;
use crate::studio::{Crafted, Greeting, Saving, Studio};

/// What can be done in the Studio. Each card goes by the name of its file.
#[derive(Clone, Debug, PartialEq)]
pub enum Craft {
    /// Somebody comes in, or goes.
    Look(bool),
    /// Work on this card, or put it away. What isn't saved of it waits until it is opened again.
    Open(Option<String>),
    /// Make a new one, and work on that. So do the next two, but for somebody who duplicates a card from another place
    /// than here: they stay where they are.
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
    /// Have the library say all of it.
    Save,
    /// Have it as it is in the library.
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
    /// The same, to compare and to put back.
    saved: Work,
    now: Work,
    /// The folder it goes into, if that is another one.
    folder: Option<String>,
    /// The picture it gets.
    face: Option<Face>,
    /// What isn't saved is on the disk as well, or nothing waits there because all of it is.
    is_kept: bool,
    refused: Option<Arc<str>>,
    reads: Option<Greeting>,
}

/// What waits for somebody to come back to a card.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// As its file was then.
    card: Card,
    saved: Work,
    now: Work,
    folder: Option<String>,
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
        let saved = Work::new(character.card.clone());
        Self {
            turn,
            now: saved.clone(),
            saved,
            character,
            folder: None,
            face: None,
            is_kept: true,
            refused: None,
            reads: None,
        }
    }

    /// Goes on where somebody left off, whatever became of the card in between.
    fn go_on(&mut self, kept: Kept, face: Option<Face>) {
        let there = std::mem::replace(&mut self.character.card, kept.card);
        (self.saved, self.now, self.face) = (kept.saved, kept.now, face);
        self.goes_into(kept.folder);
        self.take_in(Character { card: there, ..self.character.clone() });
    }

    fn card(&self) -> &str {
        &self.character.file.avatar
    }

    fn folder(&self) -> &str {
        self.folder.as_deref().unwrap_or(&self.character.file.folder)
    }

    fn goes_into(&mut self, folder: Option<String>) {
        self.folder = folder.filter(|folder| *folder != self.character.file.folder);
    }

    fn is_saved(&self) -> bool {
        self.now == self.saved && self.folder.is_none() && self.face.is_none()
    }

    /// The card with everything on it, as it would be written.
    fn whole(&self) -> Card {
        self.now.onto(&self.saved, &self.character.card)
    }

    /// What is another than in the library.
    fn since(&self) -> Vec<Since> {
        let mut all = self.now.since(&self.saved, [&self.character.file.folder, self.folder()]);
        if self.face.is_some() {
            let at = all.iter().take_while(|since| matches!(since.part, Part::Name | Part::Folder)).count();
            let how = How::Plain("Another picture");
            all.insert(at, Since { part: Part::Portrait, label: "Portrait".into(), how });
        }
        all
    }

    /// Takes in its file as it is now. What isn't in there yet stays on top of it.
    fn take_in(&mut self, character: Character) {
        if character.card != self.character.card {
            let theirs = Work::new(character.card.clone());
            if self.now == self.saved {
                self.now = theirs.clone();
            } else {
                self.now = Work::new(self.now.onto(&self.saved, &character.card));
            }
            (self.saved, self.is_kept) = (theirs, false);
        }
        self.character = character;
        let folder = self.folder.take();
        self.goes_into(folder);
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
            (held.is_kept, self.stale) = (false, true);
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
                let Some((of, folder, picture)) = self.as_it_is_here(&card)? else { return Err(Error::Gone) };
                let picture = std::fs::read(&picture).map_err(|error| Error::File { path: picture, error })?;
                let add = |library: &library::Library| library.add_character(&of, Some(&picture), &folder);
                if self.crafting.looks {
                    self.take_in_card(add)?;
                } else if let Some(stock) = &self.stock {
                    add(&stock.shelf.library)?;
                    self.cards_changed()?;
                }
            }
            Craft::Export { card, to } => {
                let Some((card, _, picture)) = self.as_it_is_here(&card)? else { return Ok(()) };
                let Some(stock) = &self.stock else { return Ok(()) };
                stock.shelf.library.export_card(&card, &picture, &to)?;
            }
            Craft::Edit(Edit::PutBack(Part::Portrait)) => {
                self.give_card_a_face(None)?;
                self.recrafted();
            }
            Craft::Edit(edit) => {
                let Some(held) = &mut self.crafting.held else { return Ok(()) };
                if matches!(edit, Edit::PutBack(Part::Folder)) {
                    held.folder = None;
                }
                held.now.edit(edit, &held.saved);
                self.recrafted();
            }
            Craft::Rename(name) => {
                let name = js::trim(&name);
                if let Some(held) = self.crafting.held.as_mut().filter(|_| !name.is_empty()) {
                    held.now.rename(name);
                    self.recrafted();
                }
            }
            Craft::Place(folder) => {
                if let Some(held) = &mut self.crafting.held {
                    held.goes_into(Some(folder));
                    self.recrafted();
                }
            }
            Craft::Face(path) => {
                self.give_card_a_face(Some(&path))?;
                self.recrafted();
            }
            Craft::Save => self.save_craft()?,
            Craft::PutBack => {
                self.give_card_a_face(None)?;
                let Some(held) = &mut self.crafting.held else { return Ok(()) };
                (held.now, held.folder) = (held.saved.clone(), None);
                self.recrafted();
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

    /// Something about the card is another than before.
    fn recrafted(&mut self) {
        if let Some(held) = &mut self.crafting.held {
            (held.is_kept, held.refused) = (false, None);
        }
        self.lectern.stale = true;
        self.later();
    }

    /// A card with what somebody only just did to it, the folder it is in or goes into, and the file with
    /// its picture.
    fn as_it_is_here(&self, card: &str) -> library::Result<Option<(Card, String, PathBuf)>> {
        if let Some(held) = self.crafting.held.as_ref().filter(|held| held.card() == card) {
            let picture = held.face.as_ref().map_or(&held.character.file.path, |face| &face.path);
            return Ok(Some((held.whole(), held.folder().to_owned(), picture.clone())));
        }
        let Some(stock) = &self.stock else { return Ok(None) };
        let there = stock.shelf.library.character(card)?;
        Ok(there.map(|there| (there.card, there.file.folder, there.file.path)))
    }

    /// Works on another card. What isn't saved of this one has to be on the disk before that.
    fn take_up(&mut self, card: Option<&str>) -> library::Result<()> {
        if card.is_some() && self.crafting.held.as_ref().map(Held::card) == card {
            return Ok(());
        }
        self.keep_craft();
        if self.crafting.held.as_ref().is_some_and(|held| !held.is_kept) {
            return Ok(());
        }
        let Some(stock) = &self.stock else { return Ok(()) };
        let library = &stock.shelf.library;
        self.crafting.turns += 1;
        let held = match card {
            None => None,
            Some(card) => {
                let Some(character) = library.character(card)? else {
                    self.refuse("This character's card isn't in your library any more.");
                    return Ok(());
                };
                let mut held = Held::new(character, self.crafting.turns);
                match library.waiting(card).map(|kept| kept.map(serde_json::from_value::<Kept>)) {
                    Ok(None) => {}
                    Ok(Some(Ok(kept))) => held.go_on(kept, library.waiting_face(card).map(face)),
                    // The card itself is all right. Nothing takes the file away before there is another.
                    Ok(Some(Err(_))) | Err(_) => {
                        self.refuse("The changes you hadn’t saved can’t be read. This is the card as it was before.");
                    }
                }
                Some(held)
            }
        };
        self.crafting.held = held;
        self.lectern.stale = true;
        // It may be on top of something newer now.
        self.later();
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

    /// Writes down what isn't saved, for whoever comes back to it.
    pub(super) fn keep_craft(&mut self) {
        let (Some(stock), Some(held)) = (&self.stock, &mut self.crafting.held) else { return };
        if held.is_kept {
            return;
        }
        let waits = (!held.is_saved()).then(|| {
            let (card, folder) = (held.character.card.clone(), held.folder.clone());
            json!(Kept { card, saved: held.saved.clone(), now: held.now.clone(), folder })
        });
        match stock.shelf.library.keep_waiting(held.card(), waits.as_ref()) {
            Ok(()) => held.is_kept = true,
            Err(error) => self.refuse(&error.to_string()),
        }
    }

    /// Has the library say everything somebody did to the card.
    fn save_craft(&mut self) -> library::Result<()> {
        let Some(held) = self.crafting.held.as_ref().filter(|held| !held.is_saved()) else { return Ok(()) };
        let from = held.card().to_owned();
        let refused = self.write_craft().err().map(|error| error.to_string().into());
        let Some(held) = &mut self.crafting.held else { return Ok(()) };
        // Some of it may be there, though the rest couldn't be.
        (held.refused, held.is_kept) = (refused, false);
        let to = held.card().to_owned();
        self.lectern.stale = true;
        if to != from {
            self.follow_card(&from, Some(&to))?;
        }
        self.card_changed(&to)?;
        self.keep_craft();
        Ok(())
    }

    /// Writes the card, its picture and where it is, one after another. Each is done with once it is there.
    fn write_craft(&mut self) -> library::Result<()> {
        let (Some(stock), Some(held)) = (&self.stock, &mut self.crafting.held) else { return Ok(()) };
        let library = &stock.shelf.library;
        let Some(there) = library.character(held.card())? else { return Err(Error::Gone) };
        let alone = there.card == held.character.card;
        let card = held.now.onto(&held.saved, &there.card);
        let written = if held.now.name() != held.saved.name() {
            library.rename_character(&there, &card)?
        } else if card != there.card {
            library.save_character(&there, &card, None)?
        } else {
            // What only this page knows of, such as an update that says nothing yet, is nothing to write.
            there.clone()
        };
        same_picture(&self.portraits, &self.pictures, &there, &written);
        if !alone {
            // Somebody else wrote to it.
            held.now = Work::new(written.card.clone());
        }
        (held.saved, held.character) = (held.now.clone(), written);
        if let Some(face) = &held.face {
            let picture = std::fs::read(&face.path).map_err(|error| Error::File { path: face.path.clone(), error })?;
            held.character = library.save_character(&held.character, &held.character.card, Some(&picture))?;
            held.face = None;
        }
        if let Some(folder) = &held.folder {
            library.place_character(held.card(), folder)?;
            if let Some(placed) = library.character(held.card())? {
                same_picture(&self.portraits, &self.pictures, &held.character, &placed);
                held.character = placed;
            }
            held.folder = None;
        }
        Ok(())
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
            self.later();
        }
    }

    /// Has the card get this picture when it is saved, or keep the one it has.
    fn give_card_a_face(&mut self, path: Option<&Path>) -> library::Result<()> {
        let picture = match path {
            Some(path) => {
                let bytes = std::fs::read(path).map_err(|error| Error::File { path: path.to_owned(), error })?;
                match cut(&bytes) {
                    Ok(picture) => Some(picture),
                    Err(why) => {
                        self.refuse(&format!("This picture can't be used: {}.", why.0));
                        return Ok(());
                    }
                }
            }
            None => None,
        };
        let (Some(stock), Some(held)) = (&self.stock, &mut self.crafting.held) else { return Ok(()) };
        let library = &stock.shelf.library;
        library.set_waiting_face(held.card(), picture.as_deref())?;
        held.face = library.waiting_face(held.card()).map(face);
        Ok(())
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
        stock.shelf.library.follow_waiting(from, to)?;
        if let Some(held) = self.crafting.held.as_mut().filter(|held| held.face.is_some()) {
            held.face = stock.shelf.library.waiting_face(held.card()).map(face);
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
        let Some(stock) = &self.stock else {
            return self.shared.show(|view| view.studio = Studio::default());
        };
        let since = crate::people::since;
        let waiting = if self.crafting.held.is_none() { stock.shelf.library.waiting_cards() } else { Ok(Vec::new()) };
        let waiting = waiting.unwrap_or_default().into_iter();
        let waiting: Arc<[(Arc<str>, i64)]> =
            waiting.map(|(card, at)| (card.into(), at.and_then(since).unwrap_or_default())).collect();
        if !self.crafting.looks && self.crafting.held.is_none() {
            // Whoever has just left is told whether something waits for them.
            return self.shared.show(|view| view.studio = Studio { waiting, ..Studio::default() });
        }
        // The first of several, as they are listed: a library that was copied has many from the same moment.
        let changed = |person: &&Arc<crate::people::Person>| {
            let waits = waiting.iter().find(|(card, _)| *card == person.card).map(|(_, at)| *at);
            waits.or(person.facts.modified)
        };
        let last = stock.people.iter().rev().max_by_key(changed);
        let last = last.map(|person| {
            let card = stock.shelf.library.character(&person.card).ok().flatten();
            let tokens = card.map_or(0, |character| counter.text(character.card.text("description")));
            (Arc::clone(&person.card), tokens)
        });
        let open = self.crafting.held.as_ref().map(|held| {
            Arc::new(Crafted {
                turn: held.turn,
                card: held.card().into(),
                folder: held.folder().into(),
                face: held.face.clone(),
                cost: Arc::new(held.now.cost(|text| counter.text(text))),
                problems: held.now.problems().into(),
                since: held.since().into(),
                work: Arc::new(held.now.clone()),
                saving: match &held.refused {
                    Some(why) => Saving::Failed(Arc::clone(why)),
                    None if held.is_saved() => Saving::Done,
                    None => Saving::Waits,
                },
                reads,
            })
        });
        self.shared.show(|view| view.studio = Studio { last, waiting, open });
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

/// The picture in this file, as it is now.
fn face(path: PathBuf) -> Face {
    Face { changed: changed(&path), path }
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
