//! Who there is: everybody in the library, what they look like, and who you are.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use wackchatter_library::{self as library, CharacterFile, Connection, Job, Pick, Thinks};
use wackchatter_story::alphabet::Alphabetical;
use wackchatter_story::snippets::Snippet;
use wackchatter_story::tokens::Counter;

use super::chats::{Named, Stocked};
use super::{Desk, Picked, Service, Step};
use crate::almanac::Almanac;
use crate::memory::Habits;
use crate::model::{Model, Own};
use crate::models::offer;
use crate::people::{Eyes, Person, personas, with_recent, you};
use crate::portrait::Portraits;
use crate::transcript::milliseconds;

/// How many models are remembered by name.
const NAMED: usize = 4;

impl Stocked {
    fn eyes<'a>(&'a self, portraits: &'a Portraits) -> Eyes<'a> {
        let settings = &self.shelf.settings;
        Eyes { portraits, settings, you: you(&self.shelf.personas, settings) }
    }

    /// Looks who there is, and reads the cards that are new or were changed. One that can't be read is
    /// nobody.
    pub fn meet_everybody(&mut self, portraits: &Portraits) -> library::Result<()> {
        self.folders = self.shelf.library.character_folders()?.into();
        let cards = self.shelf.library.character_files()?;
        let workers = std::thread::available_parallelism().map_or(4, usize::from);
        let eyes = self.eyes(portraits);
        let known: HashMap<&str, &Arc<Person>> = self.people.iter().map(|person| (&*person.card, person)).collect();
        let mut people: Vec<Arc<Person>> = std::thread::scope(|threads| {
            let read = |files: &[CharacterFile]| -> Vec<Arc<Person>> {
                let meet = |file: &CharacterFile| Person::meet(file, known.get(&*file.avatar).copied(), &eyes);
                files.iter().filter_map(meet).collect()
            };
            let share = cards.len().div_ceil(workers).max(1);
            let reading: Vec<_> = cards.chunks(share).map(|files| threads.spawn(move || read(files))).collect();
            reading.into_iter().flat_map(|thread| thread.join().unwrap_or_default()).collect()
        });
        people.sort_by_cached_key(|person| (Alphabetical::of(&person.who.name), Arc::clone(&person.card)));
        self.people = people.into();
        Ok(())
    }

    /// Works out who everybody is again, keeping those who came out the same.
    pub(super) fn look_again(&mut self, portraits: &Portraits) {
        let eyes = self.eyes(portraits);
        let people = self.people.iter().map(|old| {
            let person = Person::new(Arc::clone(&old.card), &old.who.name, Arc::clone(&old.facts), &eyes);
            if person == **old { Arc::clone(old) } else { Arc::new(person) }
        });
        self.people = people.collect();
    }

    fn desk(&mut self, portraits: &Portraits, almanac: &Almanac, counter: &Counter) -> Desk {
        let model = self.shelf.settings.pick(Job::Chat).map(|pick| self.picked(pick, Thinks::Chat, almanac));
        let summarizer = self.shelf.settings.pick(Job::Summary).map(|pick| {
            let connection = self.connection(&pick);
            Arc::clone(&self.named(&pick, connection.as_ref(), almanac).name)
        });
        let creator = self.shelf.settings.pick(Job::Cocreator).or_else(|| self.shelf.settings.pick(Job::Chat));
        let creator = creator.map(|pick| self.picked(pick, Thinks::Card, almanac));
        let workshop = Arc::new(self.workshop(almanac));
        let settings = &self.shelf.settings;
        Desk {
            workshop,
            commands: Snippet::list(settings.get("quickCommands")),
            guidance: settings.guidance(),
            personas: personas(&self.shelf.personas, portraits, settings, counter),
            recent: settings.recent_personas(),
            persona: settings.persona().map(Into::into),
            refused: self.refused.clone(),
            books: Arc::clone(&self.books),
            coloured: settings.dialogue_colors(),
            reveals: self.reveals(),
            tokenizer: settings.tokenizer().into(),
            zoom: settings.zoom(),
            spells: settings.spells(),
            logs: self.logs(),
            backed_up: settings.get("lastBackupAt").and_then(|at| at.as_str()).and_then(milliseconds),
            hidden_tags: settings.hidden_tags().map(str::to_owned).collect(),
            model,
            summarizer,
            creator,
            habits: Arc::new(Habits::read(settings)),
        }
    }

    fn connection(&self, pick: &Pick) -> Option<Connection> {
        self.shelf.settings.connections().into_iter().find(|one| one.id == pick.connection)
    }

    /// What is known of a model somebody picked. It is looked up once for each.
    fn named(&mut self, pick: &Pick, connection: Option<&Connection>, almanac: &Almanac) -> &Named {
        let same = |named: &Named| (&named.pick, named.connection.as_ref()) == (pick, connection);
        let at = self.named.iter().position(same).unwrap_or_else(|| {
            let address = connection.map_or("", |connection| &connection.address);
            let listing = almanac.lookup(&pick.model, address);
            // A model keeps its name when its connection is gone.
            let nowhere = Connection::default();
            let mut name = offer(&almanac.get(), connection.unwrap_or(&nowhere), &pick.model).name;
            if *name == *pick.model {
                // Whoever made one that nobody knows says nothing here.
                name = pick.model.rsplit('/').next().unwrap_or(&pick.model).into();
            }
            // How hard it thinks has nothing to do with the key.
            let model = connection.and_then(|it| Model::known(it, None, &pick.model, listing).ok());
            self.named.truncate(NAMED - 1);
            self.named.insert(0, Named { pick: pick.clone(), connection: connection.cloned(), name, model });
            0
        });
        &self.named[at]
    }

    /// A model by the name people have for it, and what can be set for it.
    pub(super) fn picked(&mut self, pick: Pick, at: Thinks, almanac: &Almanac) -> Picked {
        let connection = self.connection(&pick);
        let effort = self.effort();
        let own = self.shelf.settings.effort(at, &pick).and_then(Own::read);
        let named = self.named(&pick, connection.as_ref(), almanac);
        let model = named.model.as_ref();
        Picked {
            name: Arc::clone(&named.name),
            connection: connection.map(|one| one.name),
            levels: model.map(Model::levels).unwrap_or_default().into(),
            own: own.map(|own| model.map_or(own, |model| model.settle(own))),
            preset: (effort, model.map_or(Own::Auto, |model| model.means(effort))),
            no_tools: model.is_some_and(Model::no_tools),
            pick,
        }
    }
}

impl Service {
    /// What somebody writes with, as things are now.
    pub(super) fn desk(&mut self) -> Arc<Desk> {
        let model = self.stock.as_ref().and_then(|stock| stock.shelf.settings.pick(Job::Chat));
        let counter = self.counter(model.as_ref().map_or("", |pick| &pick.model));
        let stock = self.stock.as_mut();
        stock.map(|stock| Arc::new(stock.desk(&self.portraits, &self.almanac, &counter))).unwrap_or_default()
    }

    /// Shows what somebody writes with as it is now.
    pub(super) fn show_desk(&mut self) {
        let desk = self.desk();
        self.shared.show(|view| view.desk = desk);
        self.name_everybody();
    }

    /// Reads everybody's portrait, on a thread of its own: their names can be read without them.
    pub(super) fn fetch_faces(&self) {
        let Some(stock) = &self.stock else { return };
        let (steps, portraits, root) =
            (self.steps.clone(), Arc::clone(&self.portraits), stock.shelf.library.root().to_owned());
        // Yours first: they are small, and one of them is on screen.
        let yours = stock.shelf.personas.iter().filter_map(|persona| persona.face.clone());
        let faces: Vec<PathBuf> = yours.chain(stock.people.iter().map(|person| person.facts.path.clone())).collect();
        let fetch = move || {
            let workers = std::thread::available_parallelism().map_or(4, usize::from);
            // A few at a time: a card can be several megabytes, and its picture ten times that.
            for faces in faces.chunks(workers * 2) {
                portraits.get(faces);
                if steps.send(Step::Faces(root.clone())).is_err() {
                    return;
                }
            }
        };
        let _ = std::thread::Builder::new().name("faces".into()).spawn(fetch);
    }

    /// Puts faces to the names, as far as they have been read.
    pub(super) fn meet(&mut self, root: &Path) {
        // Another library may have been opened meanwhile.
        if self.stock.as_ref().is_some_and(|stock| stock.shelf.library.root() == root) {
            self.show_people();
        }
    }

    /// Shows everybody as they are now, wherever they are listed.
    pub(super) fn show_people(&mut self) {
        let desk = self.desk();
        let Some(stock) = &mut self.stock else { return };
        stock.look_again(&self.portraits);
        let (people, cabinet) = (Arc::clone(&stock.people), Arc::new(stock.cabinet()));
        match self.lines() {
            Ok(chats) => {
                self.shared.show(|view| {
                    (view.people, view.cabinet, view.desk, view.chats) = (people, cabinet, desk, chats);
                });
                self.see_who_is_here();
                self.name_everybody();
            }
            Err(error) => self.refuse(&error.to_string()),
        }
        if self.studied.is_some() {
            self.show_sheet();
        }
        self.craft_again();
    }

    /// Makes somebody who you are from here on. `picked` when that is what was asked for, rather than
    /// what came with a chat.
    pub(super) fn become_somebody(&mut self, id: Option<String>, picked: bool) {
        let Some(stock) = &mut self.stock else { return };
        if let Some(id) = id.as_deref().filter(|_| picked) {
            let recent = with_recent(&stock.shelf.settings.recent_personas(), &stock.shelf.personas, id);
            self.set("recentPersonaIds", |_| recent.into());
        }
        let Some(stock) = &self.stock else { return };
        let settings = &stock.shelf.settings;
        if settings.persona() == id.as_deref() {
            return;
        }
        let before = you(&stock.shelf.personas, settings);
        self.set("personaId", |_| id.into());
        let Some(stock) = &self.stock else { return };
        // Some cards say what they are to you. Until they are read, nobody has to hear another name.
        if !stock.people.is_empty() && before != you(&stock.shelf.personas, &stock.shelf.settings) {
            self.show_people();
        }
    }
}
