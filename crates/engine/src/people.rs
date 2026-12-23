//! Characters and personas, as lists show them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use serde_json::Value;
use wackchatter_library::{Character, Persona, Settings};
use wackchatter_story::card::{intro, named};
use wackchatter_story::scene::SOMEBODY;

use crate::open::{character, speaker};
use crate::portrait::Portraits;
use crate::transcript::Speaker;

/// Enough of a description to find its first sentence in.
const BEGINNING: usize = 1_000;
/// How many personas are remembered as used last, as in 3.x.
const RECENT: usize = 8;

/// A character.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// Their card's file, which is who they are.
    pub card: Arc<str>,
    pub who: Arc<Speaker>,
    /// One line about them, or nothing.
    pub intro: Arc<str>,
    pub facts: Arc<Facts>,
}

/// What is on somebody's card, as far as a list goes by it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub path: PathBuf,
    /// The folder it is in, `/` between its parts and empty at the top.
    pub folder: String,
    pub creator: String,
    pub version: String,
    pub tags: Vec<String>,
    /// It has a lorebook of its own.
    pub book: bool,
    /// The lorebook it names.
    pub linked: Option<String>,
    /// When it was changed, in milliseconds since 1970.
    pub modified: Option<i64>,
    /// How the description starts, its macros as they are.
    beginning: String,
}

/// A persona.
#[derive(Clone, Debug, PartialEq)]
pub struct Somebody {
    pub id: Arc<str>,
    pub who: Arc<Speaker>,
    /// What sets this version of them apart.
    pub label: Option<String>,
    pub intro: Arc<str>,
    /// The persona this is another version of, while there is one.
    pub base: Option<Arc<str>>,
}

impl Somebody {
    /// The name with what tells it from others of that name, for people only.
    pub fn title(&self) -> String {
        match &self.label {
            Some(label) => format!("{} ({label})", self.who.name),
            None => self.who.name.clone(),
        }
    }
}

fn beginning(text: &str) -> &str {
    text.char_indices().nth(BEGINNING).map_or(text, |(end, _)| &text[..end])
}

impl Facts {
    pub(crate) fn of(character: &Character) -> Self {
        let Character { file, card, modified } = character;
        let since = modified.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        let book = card.data().get("character_book").and_then(Value::as_object);
        let linked = card.data().get("extensions").and_then(|more| more.get("world")?.as_str());
        Self {
            path: file.path.clone(),
            folder: file.folder.clone(),
            creator: card.text("creator").to_owned(),
            version: card.text("character_version").to_owned(),
            tags: card.texts("tags").map(str::to_owned).collect(),
            book: book.is_some_and(|book| !book.is_empty()),
            linked: linked.filter(|name| !name.is_empty()).map(str::to_owned),
            modified: since.and_then(|since| i64::try_from(since.as_millis()).ok()),
            beginning: beginning(card.text("description")).to_owned(),
        }
    }
}

/// What people look like, and who is looking.
pub(crate) struct Eyes<'a> {
    pub portraits: &'a Portraits,
    pub settings: &'a Settings,
    /// What you are called.
    pub you: String,
}

impl Person {
    pub(crate) fn new(card: Arc<str>, name: &str, facts: Arc<Facts>, eyes: &Eyes<'_>) -> Self {
        let who = character(&card, name, eyes.portraits.known(&facts.path), eyes.settings);
        let intro = intro(&named(&facts.beginning, name, &eyes.you)).into();
        Self { card, who, intro, facts }
    }
}

/// Every persona, by name.
pub(crate) fn personas(personas: &[Persona], portraits: &Portraits, settings: &Settings) -> Vec<Somebody> {
    let base = |id: &str| personas.iter().any(|one| one.id == id && one.variant_of.is_none());
    let somebody = |persona: &Persona| {
        let portrait = persona.face.as_ref().and_then(|face| portraits.known(face));
        let choice = settings.persona_color(&persona.id);
        Somebody {
            id: persona.id.as_str().into(),
            who: speaker(&persona.name, portrait, &choice, settings.dialogue_colors()),
            label: persona.variant_label.clone(),
            intro: intro(&named(beginning(&persona.description), "{{char}}", &persona.name)).into(),
            // One level deep: whoever belongs to somebody's version stands alone.
            base: persona.variant_of.as_deref().filter(|id| base(id)).map(Into::into),
        }
    };
    personas.iter().map(somebody).collect()
}

/// What you are called, for whoever asks outside of a chat.
pub(crate) fn you(personas: &[Persona], settings: &Settings) -> String {
    let current = settings.persona().and_then(|id| personas.iter().find(|persona| persona.id == id));
    current.map_or(SOMEBODY, |persona| &persona.name).to_owned()
}

/// The personas used last with this one before them. They are kept by person: whoever uses another
/// version of somebody finds it with the others.
pub(crate) fn with_recent(recent: &[String], personas: &[Persona], id: &str) -> Vec<String> {
    let base = |id: &str| {
        let of = personas.iter().find(|persona| persona.id == id).and_then(|persona| persona.variant_of.clone());
        of.filter(|of| personas.iter().any(|persona| persona.id == *of)).unwrap_or_else(|| id.to_owned())
    };
    let first = base(id);
    let others = recent.iter().filter(|other| **other != first).cloned();
    std::iter::once(first.clone()).chain(others).take(RECENT).collect()
}

/// The list with those used last at its head, in that order.
pub fn by_use<'a>(personas: &'a [Somebody], recent: &[String]) -> Vec<&'a Somebody> {
    let mut first: Vec<&Somebody> = Vec::new();
    for id in recent {
        let found = personas.iter().find(|one| *one.id == **id);
        // One that was deleted is still on the list of recent ones.
        first.extend(found.filter(|one| !first.iter().any(|other| other.id == one.id)));
    }
    let rest = personas.iter().filter(|one| !first.iter().any(|other| other.id == one.id)).collect::<Vec<_>>();
    first.into_iter().chain(rest).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn persona(id: &str, name: &str, of: Option<&str>, label: Option<&str>) -> Persona {
        Persona {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            face: None,
            variant_of: of.map(Into::into),
            variant_label: label.map(Into::into),
            stored: Value::Null,
        }
    }

    #[test]
    fn the_last_ones_used_are_people_and_not_their_versions() {
        let all = [
            persona("ada", "Ada", None, None),
            persona("sea", "Ada", Some("ada"), Some("At sea")),
            persona("bo", "Bo", None, None),
            persona("lost", "Cy", Some("gone"), Some("Lost")),
        ];
        let before = ["bo".to_owned(), "ada".to_owned()];
        assert_eq!(with_recent(&before, &all, "sea"), ["ada", "bo"]);
        assert_eq!(with_recent(&before, &all, "lost"), ["lost", "bo", "ada"], "nobody is left to stand for it");
        let many: Vec<String> = (0..RECENT).map(|n| n.to_string()).collect();
        assert_eq!(with_recent(&many, &all, "ada").len(), RECENT);

        let all = personas(&all, &Portraits::new(None), &Settings::default());
        assert_eq!(all.iter().map(Somebody::title).collect::<Vec<_>>(), ["Ada", "Ada (At sea)", "Bo", "Cy (Lost)"]);
        assert_eq!((all[1].base.as_deref(), all[3].base.as_deref()), (Some("ada"), None));
        let ids = |recent: &[&str]| {
            let recent: Vec<String> = recent.iter().map(|id| (*id).to_owned()).collect();
            by_use(&all, &recent).into_iter().map(|one| one.id.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(ids(&["bo", "deleted", "bo"]), ["bo", "ada", "sea", "lost"]);
        assert_eq!(ids(&[]), ["ada", "sea", "bo", "lost"]);
    }
}
