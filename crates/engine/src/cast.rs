//! Everybody and everything a chat is played with, and the request for its next reply.
//!
//! Reading the files is one thing and putting a request together another. The first happens when a
//! chat is opened or something it uses was changed, the second for every reply.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jiff::Zoned;
use serde_json::{Map, Value};
use wackchatter_library::{Character, CharacterFile, Error, Library, Persona, Result, Settings};
use wackchatter_story::card::Card;
use wackchatter_story::chat::{Chat, Message, Sender};
use wackchatter_story::lore::{Book, Lore, Owner, Search, Source};
use wackchatter_story::macros::{Moment, Variables};
use wackchatter_story::preset::Preset;
use wackchatter_story::prompt::{
    Fitted, Guide, Kind, Memory, Note, Parts, PersonaPlace, Prompt, cache_marks, fit, marks_end,
};
use wackchatter_story::regex::Script;
use wackchatter_story::scene::Scene;
use wackchatter_story::tokens::Counter;
use wackcore::Keep;

use crate::bench::Working;
use crate::books::Books;
use crate::model::{Ask, Model, Outgoing, replies};

/// A library, with the parts every chat draws on read once.
pub struct Shelf {
    pub library: Library,
    pub settings: Settings,
    pub personas: Vec<Persona>,
    pub scripts: Vec<Script>,
    /// The preset in use as it stands, saved or not. `None` when it isn't there or can't be read.
    pub working: Option<Working>,
    /// The lorebooks as they stand, saved or not.
    pub(crate) books: Books,
}

impl Shelf {
    pub fn new(library: Library) -> Result<Self> {
        let settings = library.settings()?;
        let working = settings.preset().and_then(|id| Working::read(&library, id).ok()?);
        Ok(Self {
            personas: library.personas()?,
            scripts: settings.regex_scripts(),
            working,
            books: Books::default(),
            settings,
            library,
        })
    }
}

/// Who and what one chat is played with, as their files have them.
#[derive(Debug, Default)]
pub struct Cast {
    /// A chat can outlive its character. It is still worth reading.
    pub character: Option<Character>,
    pub persona: Option<Persona>,
    pub preset: Option<Arc<Preset>>,
    /// The card's own book, and what it is called.
    own: Option<(String, Arc<Book>)>,
    books: Vec<(Owner, String, Arc<Book>)>,
    /// What couldn't be read. A chat goes on without it, and nobody should have to guess why.
    pub problems: Vec<Error>,
    /// What there can be no reply without, in words for whoever would like one.
    pub lacks: Option<&'static str>,
    /// It is only for trying a preset, and this is what it goes by.
    trial: Option<Trial>,
}

/// What a chat a preset is tried in has of its own, where every other one goes by the settings.
#[derive(Clone, Debug, Default)]
pub(crate) struct Trial {
    /// The lorebooks that are on, whoever plays.
    pub books: Vec<String>,
    /// Whether the regex scripts run.
    pub scripts: bool,
    /// Nothing that is only tried changes the variables all chats share.
    pub global: Variables,
}

/// In place of a character's file, where a preset is tried with nobody's card.
pub const NO_CARD: &str = "no card";
/// What the model is called then.
const NOBODY: &str = "Assistant";

/// A card with a name and nothing else, so that only the preset says anything.
fn nobody() -> Character {
    let card = Card::blank().with(Map::from_iter([("name".to_owned(), NOBODY.into())]));
    let file = CharacterFile { avatar: NO_CARD.into(), folder: String::new(), path: PathBuf::new() };
    Character { file, card, modified: None }
}

impl Cast {
    pub fn read(chat: &Chat, shelf: &Shelf) -> Self {
        let mut cast = Self::default();
        let character = match &*chat.character {
            NO_CARD => Ok(Some(nobody())),
            card => shelf.library.character(card),
        };
        let preset = match &shelf.working {
            Some(working) => Ok(Some(Arc::clone(working.preset()))),
            // Read once more, for what there is to say about it.
            None => {
                let read = shelf.settings.preset().map_or(Ok(None), |id| shelf.library.preset(id));
                read.map(|preset| preset.map(Arc::new))
            }
        };
        cast.lacks = match (&character, &preset) {
            (Err(_), _) => Some("This character's card can't be read."),
            (Ok(None), _) => Some("This character's card isn't in your library any more."),
            (_, Err(_)) => Some("Your preset can't be read. Choose another one."),
            (_, Ok(None)) => Some("Choose a preset to start writing."),
            _ => None,
        };
        (cast.character, cast.preset) = (cast.found(character), cast.found(preset));
        cast.own = cast.own_lorebook();
        cast.recast(chat, shelf);
        cast
    }

    /// The same for a chat that a preset is tried in.
    pub(crate) fn trying(chat: &Chat, shelf: &Shelf, preset: Arc<Preset>, trial: Trial) -> Self {
        let mut cast = Self::read(chat, shelf);
        (cast.preset, cast.trial) = (Some(preset), Some(trial));
        // Whether the preset in use can be read is of no matter here.
        cast.lacks = cast.lacks.filter(|_| cast.character.is_none());
        cast.recast(chat, shelf);
        cast
    }

    /// A character with nobody across from them, for whatever isn't a chat.
    pub(crate) fn alone(character: Character, preset: Option<Arc<Preset>>) -> Self {
        Self { character: Some(character), preset, ..Self::default() }
    }

    /// Takes in what has become of your persona and of the lorebooks. The card and the preset stay
    /// closed, and so does a book that is still the same.
    pub(crate) fn recast(&mut self, chat: &Chat, shelf: &Shelf) {
        self.persona = match chat.persona() {
            Sender::Persona(id) => shelf.personas.iter().find(|persona| persona.id == id).cloned(),
            _ => None,
        };
        self.books = self.lorebooks(shelf);
    }

    fn found<T>(&mut self, read: Result<Option<T>>) -> Option<T> {
        read.unwrap_or_else(|problem| {
            // Once is enough, however often something is looked for.
            let said = problem.to_string();
            if !self.problems.iter().any(|problem| problem.to_string() == said) {
                self.problems.push(problem);
            }
            None
        })
    }

    fn own_lorebook(&self) -> Option<(String, Arc<Book>)> {
        let character = self.character.as_ref()?;
        let book = Book::from_card(character.card.data().get("character_book")?.as_object()?);
        let name = if book.name().is_empty() { character.name() } else { book.name() }.to_owned();
        (!book.is_empty()).then(|| (name, Arc::new(book)))
    }

    /// Every book it draws on, the card's own included.
    pub(crate) fn books(&self) -> &[(Owner, String, Arc<Book>)] {
        &self.books
    }

    /// The persona's book, the card's own, the one it names, and those that are on everywhere. Of
    /// two entries that weigh the same, the one from the earlier book comes in first and stands
    /// nearer the chat. A book that is asked for twice counts once.
    fn lorebooks(&mut self, shelf: &Shelf) -> Vec<(Owner, String, Arc<Book>)> {
        let mut books: Vec<(Owner, String, Arc<Book>)> = Vec::new();
        let card = self.character.as_ref().map(|character| &character.card);
        let named = card.and_then(|card| card.data().get("extensions")?.get("world")?.as_str());
        let everywhere: Vec<String> = match &self.trial {
            Some(trial) => trial.books.clone(),
            None => shelf.settings.lorebooks().map(str::to_owned).collect(),
        };
        let wanted: Vec<(Owner, String)> = self
            .persona
            .iter()
            .filter_map(|persona| Some((Owner::Persona, persona.lorebook()?.to_owned())))
            .chain(named.map(|name| (Owner::Linked, name.to_owned())))
            .chain(everywhere.into_iter().map(|id| (Owner::Everywhere, id)))
            .collect();
        for (owner, id) in wanted {
            // A card can name a book nobody ever gave us.
            if !books.iter().any(|(_, name, _)| *name == id)
                && let Some(book) = self.found(shelf.books.get(&shelf.library, &id))
            {
                books.push((owner, id, book));
            }
        }
        if let Some((name, book)) = self.own.clone() {
            let after = books.iter().take_while(|(owner, ..)| *owner == Owner::Persona).count();
            books.insert(after, (Owner::Card, name, book));
        }
        books
    }

    /// The character's name. Without a card, the one its messages were said under.
    pub fn name<'a>(&'a self, chat: &'a Chat) -> &'a str {
        if let Some(character) = &self.character {
            return character.name();
        }
        let said = chat.messages.iter().find(|message| !message.yours).map(|message| message.name.as_str());
        let file = || chat.character.rsplit_once('.').map_or(chat.character.as_str(), |(stem, _)| stem);
        said.unwrap_or_else(file)
    }

    pub(crate) fn names(&self, chat: &Chat, preset: &Preset) -> Names {
        let prompts = preset.prompts().filter_map(|(prompt, _)| {
            let word = |key| Some(prompt.get(key)?.as_str()?.to_owned());
            Some((word("identifier")?, word("name")?))
        });
        Names {
            character: self.name(chat).to_owned(),
            persona: self.persona.as_ref().map(|persona| persona.name.clone()),
            prompts: prompts.collect(),
        }
    }

    /// The chat as macros see it, now.
    pub fn scene(&self, chat: &Chat, settings: &Settings) -> Scene {
        let persona = self.persona.as_ref().map(|persona| (persona.name.as_str(), persona.description.as_str()));
        let card = self.character.as_ref().map(|character| &character.card);
        let preset = self.preset.clone().unwrap_or_default();
        let mut scene = Scene::new(card, persona, chat, &preset);
        self.name(chat).clone_into(&mut scene.environment.character);
        scene.global = self.trial.as_ref().map_or_else(|| settings.variables(), |trial| trial.global.clone());
        scene.now = now();
        scene
    }
}

/// A reply somebody wants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    pub kind: Kind,
    /// What was typed to steer this one reply.
    pub steer: String,
    /// What Nexus found that has to do with it.
    pub recalled: String,
}

/// The request for a reply, and what went into it.
#[derive(Clone, Debug)]
pub struct Ready {
    /// What it is really asked for as: replacing a reply that isn't there is asking for a new one.
    pub kind: Kind,
    pub prompt: Prompt,
    pub lore: Arc<Lore>,
    /// How long looking for it took, if there was any book to look in.
    pub searched: Option<Duration>,
    pub outgoing: Outgoing,
    pub names: Names,
}

/// What the parts of a prompt are called, for the people who look at one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub character: String,
    pub persona: Option<String>,
    /// The preset's own prompts, by what it calls them by.
    pub prompts: HashMap<String, String>,
}

impl Cast {
    /// Puts a prompt together, for a model by its id and how much it can read. `None` when there is
    /// nobody to reply, no preset to ask with, or nothing to take again or carry on. The first of the
    /// two is what it is really asked for as.
    pub(crate) fn fit(
        &self,
        chat: &Chat,
        wanted: &Wanted,
        shelf: &Shelf,
        (model, window): (&str, Option<u64>),
        counter: &Counter,
    ) -> Option<(Kind, Fitted)> {
        let (Some(_), Some(preset)) = (&self.character, &self.preset) else { return None };
        let settings = &shelf.settings;
        let (kind, messages) = wanted.kind.basis(&chat.messages)?;
        let mut scene = self.scene(chat, settings);
        model.clone_into(&mut scene.environment.model);
        if window.is_some() {
            scene.environment.max_context = window;
        }

        let detail = |key| chat.metadata.get(key).unwrap_or(&Value::Null);
        let parts = Parts {
            kind,
            preset,
            scene: &scene,
            messages,
            persona: self.persona.as_ref().map(|persona| PersonaPlace::read(&persona.stored)).unwrap_or_default(),
            note: Note::read(detail("authorNote")),
            memory: memory(chat, settings, &wanted.recalled),
            guides: Guide::read(detail("guides")),
            steer: wanted.steer.clone(),
            guidance: settings.guidance(),
            scripts: if self.trial.as_ref().is_none_or(|trial| trial.scripts) { &shelf.scripts } else { &[] },
        };
        let sources = self.books.iter().map(|(owner, name, book)| Source { owner: *owner, name, book });
        let search = Search {
            sources: &sources.collect::<Vec<_>>(),
            messages,
            settings: settings.lore(),
            names: preset.names_in_text(),
            seed: format!("{}:{}", chat.id, turn(messages)),
            counter,
        };
        Some((kind, fit(&parts, &search, window, counter)))
    }

    /// Puts the request for a reply together, or `None` as [`Self::fit`] does.
    pub fn ask(&self, chat: &Chat, wanted: &Wanted, shelf: &Shelf, model: &Model, counter: &Counter) -> Option<Ready> {
        let preset = self.preset.as_ref()?;
        let about = (model.id(), model.context());
        let (kind, Fitted { prompt, lore, searched }) = self.fit(chat, wanted, shelf, about, counter)?;
        let marks = cache_marks(&prompt.messages, marks_end(kind, &chat.messages));
        let ask = Ask {
            preset,
            replies: replies(kind, preset),
            marks: &marks,
            keep: Keep::FiveMinutes,
            conversation: &chat.id,
        };
        let outgoing = model.ask(&prompt.messages, &ask);
        let searched = (!self.books.is_empty()).then_some(searched);
        Some(Ready { kind, prompt, lore: Arc::new(lore), searched, outgoing, names: self.names(chat, preset) })
    }
}

/// What chance is seeded with, so that every take of a reply sees the same lore: your last message.
fn turn(messages: &[Message]) -> &str {
    messages.iter().rfind(|message| message.yours).map_or("start", |message| &message.id)
}

/// The one memory a chat uses. It says which itself, or the settings do.
fn memory(chat: &Chat, settings: &Settings, recalled: &str) -> Option<Memory> {
    let of = |key| settings.get(key).unwrap_or(&Value::Null);
    let kind = chat.metadata.get("memoryMode").and_then(Value::as_str).or_else(|| of("memoryMode").as_str());
    match kind {
        Some("nexus") => Memory::recalled(recalled, of("nexus")),
        Some("off") => None,
        _ => Memory::summary(chat.metadata.get("summary")?, of("summary")),
    }
}

/// The time on the wall, for macros.
pub(crate) fn now() -> Moment {
    let now = Zoned::now();
    Moment {
        year: i32::from(now.year()),
        month: now.month() as u8,
        day: now.day() as u8,
        weekday: now.weekday().to_sunday_zero_offset() as u8,
        hour: now.hour() as u8,
        minute: now.minute() as u8,
        second: now.second() as u8,
    }
}
