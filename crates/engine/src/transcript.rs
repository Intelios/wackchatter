//! A chat, ready to draw.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use wackchatter_library::{Character, Library, Persona, Settings};
use wackchatter_story::card::{Card, intro};
use wackchatter_story::chat::{Chat, Message, Sender};
use wackchatter_story::js;
use wackchatter_story::macros::Moment;
use wackchatter_story::palette::{Choice, SpeakerColors};
use wackchatter_story::preset::Preset;
use wackchatter_story::regex::{Patterns, Script};
use wackchatter_story::scene::{Scene, Shown};

use crate::pieces::{Pieces, cut_all};
use crate::portrait::{Portrait, Portraits};

/// A chat as it stands. Snapshots share everything that didn't change between them.
#[derive(Clone, Debug)]
pub struct Transcript {
    /// The chat's id.
    pub chat: Arc<str>,
    pub title: Arc<str>,
    /// Which card this is a chat with: its filename.
    pub card: Arc<str>,
    /// Who is on the cover and speaks every reply.
    pub character: Arc<Speaker>,
    /// One line about them, or nothing.
    pub intro: Arc<str>,
    /// Who you are here, when you are somebody.
    pub persona: Option<Arc<Speaker>>,
    /// Every message, the oldest first.
    pub rows: Arc<[Arc<Row>]>,
}

/// Somebody who says things in a chat.
#[derive(Clone, Debug, Default)]
pub struct Speaker {
    pub name: String,
    pub portrait: Option<Arc<Portrait>>,
    pub colors: SpeakerColors,
}

impl PartialEq for Speaker {
    fn eq(&self, other: &Self) -> bool {
        // A picture is read once and shared, so the same one is the same place in memory. Every row
        // of a chat is compared by this.
        self.name == other.name
            && self.colors == other.colors
            && self.portrait.as_ref().map(Arc::as_ptr) == other.portrait.as_ref().map(Arc::as_ptr)
    }
}

/// One message.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: Arc<str>,
    /// Different whenever anything below is. A row that hasn't changed keeps its number, so
    /// whatever was made of it can be kept too.
    pub revision: u64,
    pub yours: bool,
    /// The name it was said under, which its speaker may have changed since.
    pub name: String,
    pub speaker: Arc<Speaker>,
    /// What is on screen: macros filled in, scripts run.
    pub text: Arc<str>,
    /// The same, as blocks to draw.
    pub pieces: Pieces,
    pub reasoning: Option<Reasoning>,
    /// Which take is showing, and how many there are.
    pub swipe: usize,
    pub swipes: usize,
    /// Set for a message that is shown and never sent.
    pub hidden: Option<HiddenBy>,
    pub ending: Option<Ending>,
    /// Milliseconds since 1970.
    pub sent: Option<i64>,
    pub model: Option<String>,
    /// What answered, in words.
    pub provider: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reasoning {
    pub text: Arc<str>,
    pub pieces: Pieces,
    pub words: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HiddenBy {
    Hand,
    Summary,
    Memory,
}

/// An ending that wasn't the reply's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    CutShort,
    Filtered,
}

/// The parts of a library every chat draws on.
pub(crate) struct Shelf<'l> {
    pub library: &'l Library,
    pub settings: &'l Settings,
    pub personas: &'l [Persona],
    pub scripts: &'l [Script],
}

/// A chat held open.
pub(crate) struct Open {
    chat: Chat,
    scene: Scene,
    speakers: Speakers,
    title: Arc<str>,
    intro: Arc<str>,
    rows: Arc<[Arc<Row>]>,
}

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
    pub(crate) fn new(chat: Chat, shelf: &Shelf<'_>, portraits: &mut Portraits, patterns: &mut Patterns) -> Self {
        // A chat can outlive its character. It is still worth reading.
        let character = shelf.library.character(&chat.character).ok().flatten();
        let preset = shelf.settings.preset().and_then(|id| shelf.library.preset(id).ok().flatten()).unwrap_or_default();
        let you = if let Sender::Persona(id) = chat.persona() { Some(id) } else { None };
        let speakers = speakers(&chat, character.as_ref(), you, shelf, portraits);
        let card = character.as_ref().map(|character| &character.card);
        let scene = scene(&chat, card, &speakers, &preset, shelf);
        let mut open = Self {
            intro: intro(&scene.fill(&scene.environment.description, "description")).into(),
            scene,
            title: chat.title.as_str().into(),
            speakers,
            chat,
            rows: Arc::default(),
        };
        open.draw(shelf.scripts, patterns);
        open
    }

    /// Shows another of a message's takes. Nothing is written down yet.
    pub(crate) fn swipe(&mut self, id: &str, index: usize, scripts: &[Script], patterns: &mut Patterns) {
        if let Some(message) = self.chat.messages.iter_mut().find(|message| message.id == id) {
            message.select(index);
            self.scene.remember(&self.chat.messages);
            self.draw(scripts, patterns);
        }
    }

    /// Works out every row again, keeping the ones that came out the same.
    fn draw(&mut self, scripts: &[Script], patterns: &mut Patterns) {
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
        self.rows = rows
            .into_iter()
            .map(|(mut row, old)| match old {
                Some(old) => {
                    row.revision = old.revision;
                    if **old == row { Arc::clone(old) } else { Arc::new(numbered(row)) }
                }
                None => Arc::new(numbered(row)),
            })
            .collect();
    }

    pub(crate) fn transcript(&self) -> Transcript {
        Transcript {
            chat: self.chat.id.as_str().into(),
            title: Arc::clone(&self.title),
            card: self.chat.character.as_str().into(),
            character: Arc::clone(&self.speakers.character),
            intro: Arc::clone(&self.intro),
            persona: self.speakers.you.as_ref().and_then(|id| self.speakers.personas.get(id)).cloned(),
            rows: Arc::clone(&self.rows),
        }
    }
}

/// Reads the markdown of every row, but for what its old one had read already.
fn read(rows: &mut [(Row, Option<&Arc<Row>>)]) {
    let mut unread = Vec::new();
    for (row, old) in &mut *rows {
        match old {
            Some(old) if old.text == row.text => row.pieces = Arc::clone(&old.pieces),
            _ => unread.push((Arc::clone(&row.text), row.yours)),
        }
        if let Some(reasoning) = &mut row.reasoning {
            match old.and_then(|old| old.reasoning.as_ref()) {
                Some(old) if old.text == reasoning.text => reasoning.pieces = Arc::clone(&old.pieces),
                _ => unread.push((Arc::clone(&reasoning.text), false)),
            }
        }
    }
    let mut read = cut_all(&unread).into_iter();
    // Whatever was read has at least one piece, and what wasn't has none.
    for (row, _) in rows {
        let pieces =
            std::iter::once(&mut row.pieces).chain(row.reasoning.as_mut().map(|reasoning| &mut reasoning.pieces));
        for (pieces, read) in pieces.filter(|pieces| pieces.is_empty()).zip(&mut read) {
            *pieces = read;
        }
    }
}

fn numbered(mut row: Row) -> Row {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    row.revision = NEXT.fetch_add(1, Ordering::Relaxed);
    row
}

fn row(message: &Message, shown: Shown, speaker: Arc<Speaker>) -> Row {
    let swipe = message.current();
    Row {
        id: message.id.as_str().into(),
        revision: 0,
        yours: message.yours,
        name: message.name.clone(),
        speaker,
        text: shown.text.into(),
        pieces: Pieces::default(),
        reasoning: shown.reasoning.map(|text| Reasoning {
            words: js::words(&text),
            text: text.into(),
            pieces: Pieces::default(),
        }),
        swipe: message.selected(),
        swipes: message.swipes().len(),
        hidden: match message.hidden_by.as_deref() {
            _ if !message.hidden => None,
            None => Some(HiddenBy::Hand),
            Some("summary") => Some(HiddenBy::Summary),
            Some(_) => Some(HiddenBy::Memory),
        },
        ending: if swipe.cut_short() { Some(Ending::CutShort) } else { swipe.filtered().then_some(Ending::Filtered) },
        sent: milliseconds(swipe.sent()),
        model: swipe.model().map(str::to_owned),
        provider: match swipe.extra("api").and_then(|api| api.as_str()) {
            Some("openrouter") => Some("OpenRouter"),
            Some("custom") => Some("OpenAI-compatible"),
            _ => None,
        },
    }
}

/// A date as JavaScript writes one. Without a zone it means this one, and anything else is no date.
fn milliseconds(date: &str) -> Option<i64> {
    let at = date.parse::<Timestamp>().ok();
    let local = || Some(date.parse::<DateTime>().ok()?.to_zoned(TimeZone::system()).ok()?.timestamp());
    at.or_else(local).map(Timestamp::as_millisecond)
}

/// Everybody who has said something in this chat, their pictures read together.
fn speakers(
    chat: &Chat,
    character: Option<&Character>,
    you: Option<String>,
    shelf: &Shelf<'_>,
    portraits: &mut Portraits,
) -> Speakers {
    let said = chat.messages.iter().filter_map(|message| match &message.sender {
        Sender::Persona(id) => Some(id),
        _ => None,
    });
    let mut ids: Vec<&String> = you.iter().chain(said).collect();
    ids.sort_unstable();
    ids.dedup();
    let personas: Vec<&Persona> = shelf.personas.iter().filter(|persona| ids.contains(&&persona.id)).collect();

    let faces: Vec<PathBuf> = character
        .map(|character| character.file.path.clone())
        .into_iter()
        .chain(personas.iter().filter_map(|persona| persona.face.clone()))
        .collect();
    let mut read = portraits.get(&faces).into_iter();
    let coloured = shelf.settings.dialogue_colors();
    let speaker = |name: &str, portrait: Option<Arc<Portrait>>, choice: &Choice| {
        let palette = portrait.as_ref().and_then(|portrait| portrait.palette.as_ref());
        Arc::new(Speaker { name: name.to_owned(), colors: SpeakerColors::new(coloured, choice, palette), portrait })
    };
    Speakers {
        character: match character {
            Some(character) => {
                let portrait = read.next().flatten();
                speaker(character.name(), portrait, &shelf.settings.character_color(&character.file.avatar))
            }
            None => {
                let said = chat.messages.iter().find(|message| !message.yours).map(|message| message.name.as_str());
                let file = chat.character.rsplit_once('.').map_or(chat.character.as_str(), |(stem, _)| stem);
                speaker(said.unwrap_or(file), None, &Choice::default())
            }
        },
        personas: personas
            .into_iter()
            .map(|persona| {
                let portrait = persona.face.as_ref().and_then(|_| read.next().flatten());
                let color = shelf.settings.persona_color(&persona.id);
                (persona.id.clone(), speaker(&persona.name, portrait, &color))
            })
            .collect(),
        nobody: speaker("", None, &Choice::default()),
        you,
    }
}

fn scene(chat: &Chat, card: Option<&Card>, speakers: &Speakers, preset: &Preset, shelf: &Shelf<'_>) -> Scene {
    let persona = speakers.you.as_ref().and_then(|id| shelf.personas.iter().find(|persona| persona.id == *id));
    let persona = persona.map(|persona| (persona.name.as_str(), persona.description.as_str()));
    let mut scene = Scene::new(card, persona, chat, preset);
    scene.environment.character.clone_from(&speakers.character.name);
    scene.global = shelf.settings.variables();
    scene.now = now();
    scene
}

/// The time on the wall, for macros.
fn now() -> Moment {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(milliseconds("2026-10-05T18:30:00.250Z"), Some(1_791_225_000_250));
        assert_eq!(milliseconds("2026-10-05T18:30:00+02:00"), Some(1_791_217_800_000));
        assert!(milliseconds("2026-10-05T18:30:00").is_some());
        for odd in ["", "yesterday", "June 5, 2024 3:04pm"] {
            assert_eq!(milliseconds(odd), None, "{odd}");
        }
    }
}
