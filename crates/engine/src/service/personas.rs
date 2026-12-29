//! Who you can be: making personas, and working on them.
//!
//! What somebody types counts at once, in every chat, and is written down a moment later.

use std::path::PathBuf;

use serde_json::{Map, Value};
use wackchatter_library as library;
use wackchatter_story::js;
use wackchatter_story::palette::Choice;
use wackchatter_story::prompt::PersonaPlace;

use super::Service;
use super::chats::Stocked;
use crate::people::you;

/// What can be done with a persona.
#[derive(Clone, Debug, PartialEq)]
pub enum Recast {
    /// Make somebody new.
    New {
        name: String,
        description: String,
        /// The character whose picture they get, by the name of their card's file.
        like: Option<String>,
    },
    /// Make another version of the persona with this id.
    Vary(String),
    Name(String),
    Describe(String),
    /// What sets this version apart.
    Label(String),
    Place(PersonaPlace),
    /// The lorebook that is on with them.
    Book(Option<String>),
    /// Have them be nobody's version any more.
    Unlink,
    /// Give them the picture in this file.
    Face(PathBuf),
    Color(Choice),
    Remove,
}

impl Stocked {
    /// Writes down what was changed about the personas. What can't be written is kept for the next
    /// time.
    pub(super) fn save_personas(&mut self) {
        self.refused = None;
        for (id, changes) in std::mem::take(&mut self.altered) {
            let Some(persona) = self.shelf.personas.iter_mut().find(|persona| persona.id == id) else { continue };
            match self.shelf.library.change_persona(persona, &changes) {
                Ok(written) => *persona = written,
                Err(error) => {
                    self.refused = Some(error.to_string().into());
                    self.altered.insert(id, changes);
                }
            }
        }
    }

    /// Lays what isn't written down yet over personas that were read from the disk again.
    pub(super) fn remember_personas(&mut self) {
        for persona in &mut self.shelf.personas {
            if let Some(changes) = self.altered.get(&persona.id) {
                *persona = persona.with(changes);
            }
        }
    }
}

impl Service {
    pub(super) fn recast(&mut self, id: &str, what: Recast) -> library::Result<()> {
        let field = |key: &str, value: Value| Map::from_iter([(key.to_owned(), value)]);
        match what {
            Recast::Name(name) => self.rewrite(id, field("name", name.into())),
            Recast::Describe(text) => self.rewrite(id, field("description", text.into())),
            Recast::Label(label) => self.rewrite(id, field("variantLabel", label.into())),
            Recast::Place(place) => self.rewrite(id, place.write()),
            Recast::Book(book) => self.rewrite(id, field("lorebookId", book.into())),
            Recast::Unlink => self.rewrite(id, field("variantOf", Value::Null)),
            Recast::Color(choice) => {
                let Some(stock) = &mut self.stock else { return Ok(()) };
                if stock.shelf.settings.set_persona_color(id, &choice) {
                    stock.settled = false;
                    self.later();
                    self.recast = true;
                }
            }
            Recast::New { name, description, like } => {
                let Some(stock) = &mut self.stock else { return Ok(()) };
                let library = &stock.shelf.library;
                let mut made = library.add_persona(id, js::trim(&name))?;
                if !description.is_empty() {
                    made = library.change_persona(&made, &field("description", description.into()))?;
                }
                let card = like.map(|card| library.character(&card)).transpose()?.flatten();
                if let Some(card) = card {
                    made = library.set_face(&made, &card.file.path)?;
                }
                stock.shelf.personas.push(made);
                self.fetch_faces();
                self.recast = true;
            }
            Recast::Vary(of) => {
                let Some(stock) = &mut self.stock else { return Ok(()) };
                let Some(of) = stock.shelf.personas.iter().find(|persona| persona.id == of) else { return Ok(()) };
                let made = stock.shelf.library.vary_persona(id, of)?;
                // It looks like them too, until somebody says otherwise.
                let colors = stock.shelf.settings.persona_color(&of.id);
                stock.settled &= !stock.shelf.settings.set_persona_color(id, &colors);
                stock.shelf.personas.push(made);
                self.later();
                self.fetch_faces();
                self.recast = true;
            }
            Recast::Face(path) => {
                let Some(stock) = &mut self.stock else { return Ok(()) };
                let Some(persona) = stock.shelf.personas.iter_mut().find(|persona| persona.id == id) else {
                    return Ok(());
                };
                *persona = stock.shelf.library.set_face(persona, &path)?;
                self.fetch_faces();
                self.recast = true;
            }
            Recast::Remove => {
                let Some(stock) = &mut self.stock else { return Ok(()) };
                let Some(at) = stock.shelf.personas.iter().position(|persona| persona.id == id) else {
                    return Ok(());
                };
                stock.shelf.library.remove_persona(&stock.shelf.personas[at])?;
                stock.shelf.personas.remove(at);
                stock.altered.remove(id);
                stock.settled &= !stock.shelf.settings.set_persona_color(id, &Choice::default());
                let yours = stock.shelf.settings.persona() == Some(id);
                let recent = stock.shelf.settings.recent_personas().into_iter().filter(|recent| recent != id);
                let recent: Vec<String> = recent.collect();
                stock.settled &= !stock.shelf.settings.set("recentPersonaIds", recent);
                self.recast = true;
                self.later();
                // A chat goes on naming them, and has nobody of that name.
                if yours {
                    self.renamed = true;
                    self.become_somebody(None, false);
                }
            }
        }
        Ok(())
    }

    /// Changes what a persona's file says, here and now, and in the file once nobody is typing.
    pub(super) fn rewrite(&mut self, id: &str, changes: Map<String, Value>) {
        let Some(stock) = &mut self.stock else { return };
        let before = you(&stock.shelf.personas, &stock.shelf.settings);
        let Some(persona) = stock.shelf.personas.iter_mut().find(|persona| persona.id == id) else { return };
        *persona = persona.with(&changes);
        stock.altered.entry(id.to_owned()).or_default().extend(changes);
        self.renamed |= before != you(&stock.shelf.personas, &stock.shelf.settings);
        self.recast = true;
        self.later();
    }

    /// Shows what became of the personas wherever one is seen. It is done once for all that was
    /// asked for in the meantime, so typing fast doesn't fall behind.
    pub(super) fn follow(&mut self) {
        if !std::mem::take(&mut self.recast) {
            return;
        }
        let Some(stock) = &mut self.stock else { return };
        let personas = &mut stock.shelf.personas;
        personas.sort_by_cached_key(|persona| (persona.name.to_lowercase(), persona.id.clone()));
        for open in &mut self.open {
            open.recast(&stock.shelf, &self.portraits, &mut self.patterns);
        }
        // Cards and the ends of chats can say what you are called.
        if std::mem::take(&mut self.renamed) {
            self.show_people();
        } else {
            self.show_desk();
        }
        self.show();
    }
}
