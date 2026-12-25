//! A chat that is held open: the one on screen, and every other one a reply is being written in.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use wackchatter_library::{Character, Chats, Persona, Settings};
use wackchatter_story::card::intro;
use wackchatter_story::chat::{Chat, Message, Place, Sender};
use wackchatter_story::js;
use wackchatter_story::lore::{Book, Owner};
use wackchatter_story::palette::{Choice, SpeakerColors};
use wackchatter_story::prompt::Kind;
use wackchatter_story::random::Random;
use wackchatter_story::regex::{Patterns, Script};
use wackchatter_story::scene::Scene;
use wackchatter_story::snippets::Snippet;

use crate::books::Drawn;
use crate::cast::{Cast, Shelf};
use crate::memory::{Remembered, Run};
use crate::pieces::cut_arriving;
use crate::portrait::{Portrait, Portraits};
use crate::reply::Writing;
use crate::service::{State, blocked};
use crate::sheet::{Notes, Reading};
use crate::transcript::{
    Cached, Drafted, Live, Reasoning, Row, Speaker, Stage, Transcript, numbered, read, row, unique,
};

/// Every message of a chat, as rows. The list is another one whenever any of them is.
pub(crate) type Rows = Arc<[Arc<Row>]>;

pub(crate) struct Open {
    pub chat: Chat,
    /// Everybody in it, as they were when their files were last read.
    cast: Cast,
    pub scene: Scene,
    speakers: Speakers,
    intro: Arc<str>,
    reading: Arc<Reading>,
    notes: Option<Arc<Notes>>,
    books: Arc<[Drawn]>,
    rows: Rows,
    /// The rows that are shown: without the last, while a reply is taking its place.
    shown: Rows,
    /// What isn't stored as it is here. The messages it is about are named, and there can be none.
    unsaved: Option<HashSet<String>>,
    /// Why it couldn't be stored.
    refused: Option<Arc<str>>,
    pub reply: Option<Writing>,
    live: Option<Arc<Live>>,
    pub trouble: Option<Arc<str>>,
    pub drafted: Option<Drafted>,
    /// What there can be no reply without, of the chat's own.
    lacks: Option<&'static str>,
    /// Why nothing can be sent.
    blocked: Option<Arc<str>>,
    /// What it goes on without, because it couldn't be read.
    pub problem: Option<Arc<str>>,
    /// Something came of a reply while nobody was looking.
    pub unseen: bool,
    /// The summary that is being written. There is never a reply at the same time.
    pub run: Option<Run>,
    pub remembered: Option<Arc<Remembered>>,
    /// How many messages there were when it was opened, or when the last reply ended.
    pub seen: usize,
    /// The last summary failed, and the next one waits until somebody asks for it.
    pub gave_up: bool,
}

#[derive(Default)]
struct Speakers {
    character: Arc<Speaker>,
    /// Who the chat is played as.
    you: Option<String>,
    personas: HashMap<String, Arc<Speaker>>,
    nobody: Arc<Speaker>,
}

impl Speakers {
    fn of(&self, message: &Message) -> Arc<Speaker> {
        if !message.yours {
            return Arc::clone(&self.character);
        }
        // A message keeps the face it was said with. One from before that was written down has the
        // chat's, and a persona that was deleted is nobody.
        let id = match &message.sender {
            Sender::NotRecorded => self.you.as_ref(),
            Sender::NoPersona => None,
            Sender::Persona(id) => Some(id),
        };
        Arc::clone(id.and_then(|id| self.personas.get(id)).unwrap_or(&self.nobody))
    }
}

impl Open {
    pub fn new(chat: Chat, shelf: &Shelf, portraits: &Portraits, patterns: &mut Patterns) -> Self {
        let cast = Cast::read(&chat, shelf);
        let mut open = Self {
            scene: cast.scene(&chat, &shelf.settings),
            chat,
            cast: Cast::default(),
            speakers: Speakers::default(),
            intro: Arc::default(),
            reading: Arc::default(),
            notes: None,
            books: Arc::default(),
            rows: Arc::default(),
            shown: Arc::default(),
            unsaved: None,
            refused: None,
            reply: None,
            live: None,
            trouble: None,
            drafted: None,
            lacks: None,
            blocked: None,
            problem: None,
            unseen: false,
            run: None,
            remembered: None,
            seen: 0,
            gave_up: false,
        };
        open.seen = open.chat.messages.len();
        open.meet(cast, shelf, portraits);
        open.draw(&shelf.scripts, patterns);
        open
    }

    /// Reads everybody in it from their files, and draws it with them.
    pub fn read_again(&mut self, shelf: &Shelf, portraits: &Portraits, patterns: &mut Patterns) {
        self.meet(Cast::read(&self.chat, shelf), shelf, portraits);
        self.draw(&shelf.scripts, patterns);
    }

    /// The same when only a persona or somebody's colours changed, and no file has to be read.
    pub fn recast(&mut self, shelf: &Shelf, portraits: &Portraits, patterns: &mut Patterns) {
        let mut cast = std::mem::take(&mut self.cast);
        cast.recast(&self.chat, shelf);
        self.meet(cast, shelf, portraits);
        self.draw(&shelf.scripts, patterns);
        if self.reply.is_some() {
            self.hear();
        }
    }

    /// Takes note of who is in it.
    fn meet(&mut self, cast: Cast, shelf: &Shelf, portraits: &Portraits) {
        self.scene = cast.scene(&self.chat, &shelf.settings);
        self.lacks = cast.lacks;
        self.check(shelf);
        let problems = cast.problems.iter().map(ToString::to_string);
        self.problem = problems.reduce(|all, one| format!("{all} {one}")).map(Into::into);
        self.speakers = speakers(&self.chat, &cast, shelf, portraits);
        self.intro = intro(&self.scene.fill(&self.scene.environment.description, "description")).into();
        let card = cast.character.as_ref().map(|character| &character.card);
        let reading = card.map(|card| Reading::of(card, &self.scene)).unwrap_or_default();
        let notes = card.and_then(|card| Notes::of(card, &self.scene));
        // Somebody may be reading it, and has it as it was as long as nothing in it is another.
        if *self.reading != reading {
            self.reading = Arc::new(reading);
        }
        if self.notes.as_deref() != notes.as_ref() {
            self.notes = notes.map(Arc::new);
        }
        self.cast = cast;
        self.note_books();
    }

    fn note_books(&mut self) {
        let books = self.cast.books().iter();
        let books: Vec<Drawn> = books
            .map(|(owner, name, book)| Drawn { owner: *owner, name: name.as_str().into(), entries: book.len() })
            .collect();
        if *self.books != *books {
            self.books = books.into();
        }
    }

    /// Draws on the lorebooks as they are now.
    pub fn restock(&mut self, shelf: &Shelf) {
        self.cast.recast(&self.chat, shelf);
        self.note_books();
    }

    /// The book in the character's card, and what it is called.
    pub fn own_book(&self) -> Option<(Arc<str>, Arc<Book>)> {
        let own = self.cast.books().iter().find(|(owner, ..)| *owner == Owner::Card);
        own.map(|(_, name, book)| (name.as_str().into(), Arc::clone(book)))
    }

    /// Whether the character's card isn't where it was read, if there was one at all.
    pub fn has_lost_card(&self) -> bool {
        self.cast.character.as_ref().is_none_or(|character| !character.file.path.exists())
    }

    /// Works out whether anything can be sent.
    pub fn check(&mut self, shelf: &Shelf) {
        self.blocked = blocked(self.lacks, shelf).map(Into::into);
    }

    /// Something other than a message isn't stored as it is.
    pub fn touch(&mut self) {
        self.unsaved.get_or_insert_default();
    }

    pub fn changed(&mut self, messages: impl IntoIterator<Item = String>) {
        for message in messages {
            self.unsaved.get_or_insert_default().insert(message);
        }
    }

    pub fn rows(&self) -> &Rows {
        &self.rows
    }

    pub fn is_saved(&self) -> bool {
        self.unsaved.is_none()
    }

    /// Whether it could be put away without anybody missing anything.
    pub fn is_done(&self) -> bool {
        self.reply.is_none() && self.run.is_none() && self.is_saved() && !self.unseen
    }

    pub fn state(&self) -> State {
        if self.reply.is_some() {
            State::Writing
        } else if self.unseen {
            State::Unread
        } else {
            State::Quiet
        }
    }

    /// Stores what isn't stored yet.
    pub fn save(&mut self, chats: &mut Chats, now: i64) {
        let Some(changed) = &self.unsaved else { return };
        match chats.save(&mut self.chat, changed, now) {
            Ok(()) => (self.unsaved, self.refused) = (None, None),
            // It is still here, and the next save tries again with all of it.
            Err(error) => self.refused = Some(error.to_string().into()),
        }
    }

    /// Whether a reply is being written into this message. Until it has ended, nobody else may
    /// change it.
    pub fn is_being_written(&self, message: &str) -> bool {
        match self.reply.as_ref().and_then(|reply| reply.place.as_ref()) {
            Some(Place::Take { message: at } | Place::Instead { message: at, .. } | Place::Further { message: at }) => {
                at == message
            }
            Some(Place::New { .. }) | None => false,
        }
    }

    /// Works out every row again, keeping the ones that came out the same.
    pub fn draw(&mut self, scripts: &[Script], patterns: &mut Patterns) {
        self.scene.remember(&self.chat.messages);
        let shown = self.scene.show(&self.chat.messages, scripts, patterns);
        let mut before = self.rows.iter();
        let mut rows: Vec<(Row, Option<&Arc<Row>>)> = self
            .chat
            .messages
            .iter()
            .zip(shown)
            .map(|(message, shown)| {
                let row = row(message, shown, self.speakers.of(message));
                // Messages are added and removed at the end far more than anywhere else, so the row
                // with this id is almost always the next one.
                let old = match before.clone().next().filter(|old| *old.id == *row.id) {
                    Some(old) => {
                        before.next();
                        Some(old)
                    }
                    None => before.clone().find(|old| *old.id == *row.id),
                };
                (row, old)
            })
            .collect();
        read(&mut rows);
        let rows: Rows = rows
            .into_iter()
            .map(|(mut row, old)| match old {
                Some(old) => {
                    row.revision = old.revision;
                    if **old == row { Arc::clone(old) } else { Arc::new(numbered(row)) }
                }
                None => Arc::new(numbered(row)),
            })
            .collect();
        // Whoever draws them goes by which list it is, so the same rows stay the same list.
        if rows.len() != self.rows.len() || rows.iter().zip(self.rows.iter()).any(|(new, old)| !Arc::ptr_eq(new, old)) {
            self.rows = rows;
        }
        self.arrange();
    }

    /// Makes room for a reply. `false` when there is nothing to take again or to carry on.
    pub fn begin(&mut self, kind: Kind, now: i64) -> bool {
        // Another take of what isn't there is a new reply.
        let Some((asked, _)) = kind.basis(&self.chat.messages) else { return false };
        let last = self.chat.messages.last();
        let id = || Random::new().uuid();
        let place = match (asked, last) {
            (Kind::Impersonate, _) => None,
            (Kind::Swipe, Some(last)) => Some(Place::Take { message: last.id.clone() }),
            (Kind::Regenerate, Some(last)) => Some(Place::Instead { message: last.id.clone(), id: id() }),
            (Kind::Continue, Some(last)) => Some(Place::Further { message: last.id.clone() }),
            _ => Some(Place::New { id: id(), name: self.scene.environment.character.clone() }),
        };
        let before = match (asked, last) {
            (Kind::Continue, Some(last)) => last.text().to_owned(),
            _ => String::new(),
        };
        self.trouble = None;
        self.reply = Some(Writing::new(asked, place, before, now));
        self.arrange();
        self.hear();
        true
    }

    /// Leaves out the row whose place a reply is taking.
    pub fn arrange(&mut self) {
        let last = self.rows.last().is_some_and(|last| self.is_being_written(&last.id));
        let count = self.rows.len() - usize::from(last);
        let same = self.shown.len() == count
            && self.shown.iter().zip(self.rows.iter()).all(|(shown, row)| Arc::ptr_eq(shown, row));
        if !same {
            self.shown = if last { self.rows[..count].into() } else { Arc::clone(&self.rows) };
        }
    }

    /// Takes in what has come of the reply by now.
    pub fn hear(&mut self) {
        let Some(reply) = &self.reply else {
            self.live = None;
            return;
        };
        let arrived = reply.arriving.so_far();
        let stage = if arrived.writing.is_some() {
            Stage::Writing
        } else if arrived.thinking.is_some() {
            Stage::Thinking
        } else {
            Stage::Waiting
        };
        let old = self.live.as_ref().filter(|live| live.number == reply.number);
        let row = reply.place.as_ref().map(|place| {
            let mut row = self.beginning(place, reply.started);
            let text = reply.text(&arrived.text);
            row.pieces = cut_arriving(&text);
            row.text = text.into();
            row.source = Arc::clone(&row.text);
            // Nobody unfolds these before the reply is there, so they are only words.
            if !js::trim(&arrived.thoughts).is_empty() {
                row.reasoning = Some(Reasoning::new(arrived.thoughts.clone(), &arrived.thoughts));
            }
            row
        });
        let marks = row.iter().flat_map(|row| {
            let before = old.and_then(|live| Some((live.row.as_ref()?, &live.marks)));
            row.pieces.iter().enumerate().map(move |(n, piece)| {
                let kept = before.filter(|(old, _)| {
                    // The first one has the thoughts above it.
                    old.pieces.get(n) == Some(piece) && (n > 0 || old.reasoning == row.reasoning)
                });
                kept.map_or_else(unique, |(_, marks)| marks[n])
            })
        });
        let marks = marks.collect();
        self.live = Some(Arc::new(Live {
            number: reply.number,
            kind: reply.kind,
            marks,
            row: row.map(|row| Arc::new(numbered(row))),
            draft: reply.place.is_none().then(|| reply.text(&arrived.text).into()),
            stage,
            words: js::words(if stage == Stage::Thinking { &arrived.thoughts } else { &arrived.text }),
            whole: reply.whole,
            since: reply.began,
            again: arrived.again.clone(),
            lore: match (old, &reply.asked) {
                (Some(old), _) if !old.lore.is_empty() => Arc::clone(&old.lore),
                (_, Some(asked)) => {
                    asked.ready.lore.fired.iter().map(|fired| fired.entry.label.as_str().into()).collect()
                }
                _ => Arc::default(),
            },
        }));
    }

    /// The row a reply begins with: nothing said yet, and everything else as it will be.
    fn beginning(&self, place: &Place, started: i64) -> Row {
        let (id, message) = match place {
            Place::New { id, .. } => (id, None),
            Place::Instead { id, message } => (id, Some(message)),
            Place::Take { message } | Place::Further { message } => (message, Some(message)),
        };
        let old = message.and_then(|id| self.rows.iter().rfind(|row| *row.id == **id));
        let name = match place {
            Place::New { name, .. } => name.clone(),
            _ => old.map(|old| old.name.clone()).unwrap_or_default(),
        };
        let (swipe, swipes) = match (place, old) {
            (Place::Take { .. }, Some(old)) => (old.swipes, old.swipes + 1),
            (Place::Further { .. }, Some(old)) => (old.swipe, old.swipes),
            _ => (0, 1),
        };
        let further = old.filter(|_| matches!(place, Place::Further { .. }));
        Row {
            id: id.as_str().into(),
            revision: 0,
            yours: false,
            name,
            speaker: Arc::clone(&self.speakers.character),
            text: Arc::default(),
            source: Arc::default(),
            pieces: Arc::default(),
            reasoning: further.and_then(|old| old.reasoning.clone()),
            swipe,
            swipes,
            hidden: further.and_then(|old| old.hidden),
            ending: None,
            sent: further.map_or(Some(started), |old| old.sent),
            model: further.and_then(|old| old.model.clone()),
            provider: further.and_then(|old| old.provider),
        }
    }

    pub fn transcript(&self) -> Transcript {
        Transcript {
            chat: self.chat.id.as_str().into(),
            title: self.chat.title.as_str().into(),
            card: self.chat.character.as_str().into(),
            character: Arc::clone(&self.speakers.character),
            intro: Arc::clone(&self.intro),
            reading: Arc::clone(&self.reading),
            notes: self.notes.clone(),
            persona: self.speakers.you.as_ref().and_then(|id| self.speakers.personas.get(id)).cloned(),
            you: self
                .speakers
                .you
                .as_ref()
                .filter(|id| self.speakers.personas.contains_key(*id))
                .map(|id| (**id).into()),
            rows: Arc::clone(&self.shown),
            live: self.live.clone(),
            books: Arc::clone(&self.books),
            lore: None,
            guides: Snippet::list(self.chat.metadata.get("guides")).into(),
            remembering: self.run.as_ref().map(Run::progress),
            remembered: self.remembered.clone(),
            blocked: self.blocked.clone(),
            cached: Cached::of(&self.chat.messages),
            trouble: self.trouble.clone(),
            unsaved: self.refused.clone(),
            drafted: self.drafted.clone(),
        }
    }
}

/// Somebody, with the colours that go with their picture.
pub(crate) fn speaker(name: &str, portrait: Option<Arc<Portrait>>, choice: &Choice, coloured: bool) -> Arc<Speaker> {
    let palette = portrait.as_ref().and_then(|portrait| portrait.palette.as_ref());
    Arc::new(Speaker { name: name.to_owned(), colors: SpeakerColors::new(coloured, choice, palette), portrait })
}

/// A character, by the name of their file and what they are called.
pub(crate) fn character(
    avatar: &str,
    name: &str,
    portrait: Option<Arc<Portrait>>,
    settings: &Settings,
) -> Arc<Speaker> {
    speaker(name, portrait, &settings.character_color(avatar), settings.dialogue_colors())
}

/// Everybody who has said something in this chat, their pictures read together.
fn speakers(chat: &Chat, cast: &Cast, shelf: &Shelf, portraits: &Portraits) -> Speakers {
    // Not only while there is such a persona: whoever was deleted is nobody, and not the default.
    let you = if let Sender::Persona(id) = chat.persona() { Some(id) } else { None };
    let said = chat.messages.iter().filter_map(|message| match &message.sender {
        Sender::Persona(id) => Some(id),
        _ => None,
    });
    let mut ids: Vec<&String> = you.iter().chain(said).collect();
    ids.sort_unstable();
    ids.dedup();
    let personas: Vec<&Persona> = shelf.personas.iter().filter(|persona| ids.contains(&&persona.id)).collect();

    let card = cast.character.as_ref();
    let faces: Vec<PathBuf> = card
        .iter()
        .map(|character| character.file.path.clone())
        .chain(personas.iter().filter_map(|persona| persona.face.clone()))
        .collect();
    let mut read = portraits.get(&faces).into_iter();
    let settings = &shelf.settings;
    let portrait = card.and_then(|_| read.next().flatten());
    let avatar = card.map_or("", |Character { file, .. }| &file.avatar);
    Speakers {
        character: character(avatar, cast.name(chat), portrait, settings),
        personas: personas
            .into_iter()
            .map(|persona| {
                let portrait = persona.face.as_ref().and_then(|_| read.next().flatten());
                let choice = settings.persona_color(&persona.id);
                (persona.id.clone(), speaker(&persona.name, portrait, &choice, settings.dialogue_colors()))
            })
            .collect(),
        nobody: speaker("", None, &Choice::default(), settings.dialogue_colors()),
        you,
    }
}
