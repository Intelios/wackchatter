//! Characters and personas, as lists show them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use wackchatter_library::{Character, CharacterFile, Persona, Settings};
use wackchatter_story::card::{intro, named};
use wackchatter_story::palette::Choice;
use wackchatter_story::prompt::{PersonaPlace, Role};
use wackchatter_story::quote::quote;
use wackchatter_story::scene::SOMEBODY;
use wackchatter_story::tokens::Counter;

use crate::open::{character, speaker};
use crate::portrait::Portraits;
use crate::transcript::Speaker;

/// Enough of a description to find its first sentence in, and of a greeting for what is said in it.
const BEGINNING: usize = 1_000;
/// How much of what somebody says is quoted, in letters.
pub(crate) const QUOTE: usize = 150;
/// How many personas are remembered as used last, as in 3.x.
const RECENT: usize = 8;
/// Where the strip behind somebody in the list is cut out of their portrait unless they say
/// otherwise, in percent of what doesn't fit: where most have their eyes.
pub const CROP: f64 = 20.0;

/// A character.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// Their card's file, which is who they are.
    pub card: Arc<str>,
    pub who: Arc<Speaker>,
    /// One line about them, or nothing.
    pub intro: Arc<str>,
    /// The first thing they say to anybody, or nothing.
    pub hello: Arc<str>,
    pub facts: Arc<Facts>,
    /// From one star to five, once somebody gave them any.
    pub rating: Option<u8>,
    /// Where the strip behind them is cut, when that isn't at [`CROP`].
    pub crop: Option<f64>,
    /// The colours that were chosen for them.
    pub colors: Choice,
}

/// How the characters are laid out in their list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cabinet {
    /// Every folder, `/` between its parts. There can be nobody in one.
    pub folders: Arc<[String]>,
    /// The ones that are folded.
    pub folded: Arc<[String]>,
    /// The best come first, and not whoever is first by name.
    pub by_rating: bool,
    /// What couldn't be done the last time something was to be changed about them, a line each.
    pub trouble: Option<Arc<str>>,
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
    /// The same of the greeting.
    greeting: String,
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
    pub description: Arc<str>,
    /// What the description takes of every request.
    pub tokens: usize,
    pub place: PersonaPlace,
    /// How deep in the chat it goes and as whose words, for when that is where it goes.
    pub deep: (i64, Role),
    /// The lorebook that is on with it. There may be no such book.
    pub book: Option<Arc<str>>,
    /// The colours that were chosen for it.
    pub colors: Choice,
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

/// Milliseconds since 1970.
pub(crate) fn since(at: SystemTime) -> Option<i64> {
    i64::try_from(at.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

fn beginning(text: &str) -> &str {
    text.char_indices().nth(BEGINNING).map_or(text, |(end, _)| &text[..end])
}

impl Facts {
    pub(crate) fn of(character: &Character) -> Self {
        let Character { file, card, modified } = character;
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
            modified: modified.and_then(since),
            beginning: beginning(card.text("description")).to_owned(),
            greeting: beginning(card.text("first_mes")).to_owned(),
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
        let settings = eyes.settings;
        let who = character(&card, name, eyes.portraits.known(&facts.path), settings);
        let intro = intro(&named(&facts.beginning, name, &eyes.you)).into();
        let hello = quote(&facts.greeting, name, &eyes.you, QUOTE).into();
        let (rating, crop, colors) = (settings.rating(&card), settings.crop(&card), settings.character_color(&card));
        Self { card, who, intro, hello, facts, rating, crop, colors }
    }

    /// Whoever's card this file is, if it can be read. `before` is who they were when it was last
    /// read: a file that wasn't changed since says the same, wherever it is now.
    pub(crate) fn meet(file: &CharacterFile, before: Option<&Arc<Self>>, eyes: &Eyes<'_>) -> Option<Arc<Self>> {
        let changed = || since(std::fs::metadata(&file.path).ok()?.modified().ok()?);
        if let Some(before) = before
            && before.facts.modified.is_some()
            && before.facts.modified == changed()
        {
            if before.facts.path == file.path {
                return Some(Arc::clone(before));
            }
            eyes.portraits.moved(&before.facts.path, &file.path);
            let facts = Facts { path: file.path.clone(), folder: file.folder.clone(), ..(*before.facts).clone() };
            return Some(Arc::new(Self::new(Arc::clone(&before.card), &before.who.name, Arc::new(facts), eyes)));
        }
        let read = file.clone().read().ok()?;
        let facts = Arc::new(Facts::of(&read));
        Some(Arc::new(Self::new(read.file.avatar.as_str().into(), read.name(), facts, eyes)))
    }
}

/// Every persona, by name.
pub(crate) fn personas(
    personas: &[Persona],
    portraits: &Portraits,
    settings: &Settings,
    counter: &Counter,
) -> Vec<Somebody> {
    let base = |id: &str| personas.iter().any(|one| one.id == id && one.variant_of.is_none());
    let somebody = |persona: &Persona| {
        let portrait = persona.face.as_ref().and_then(|face| portraits.known(face));
        let choice = settings.persona_color(&persona.id);
        Somebody {
            id: persona.id.as_str().into(),
            who: speaker(&persona.name, portrait, &choice, settings.dialogue_colors()),
            colors: choice,
            label: persona.variant_label.clone(),
            description: persona.description.as_str().into(),
            tokens: counter.text(&persona.description),
            place: persona.place(),
            deep: persona.deep(),
            book: persona.lorebook().map(Into::into),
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
pub fn by_use<'a>(personas: impl IntoIterator<Item = &'a Somebody>, recent: &[String]) -> Vec<&'a Somebody> {
    let mut rest: Vec<&Somebody> = personas.into_iter().collect();
    let mut first = Vec::new();
    for id in recent {
        // One that was deleted is still on the list of recent ones.
        if let Some(at) = rest.iter().position(|one| *one.id == **id) {
            first.push(rest.remove(at));
        }
    }
    first.extend(rest);
    first
}

/// What somebody looks for among the characters: words, and tags after a `#`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sought {
    words: String,
    tags: Vec<String>,
}

impl Sought {
    /// `#vampire seraph` is a seraph who is tagged as a vampire. A `#` on its own, or inside a word,
    /// is only a letter.
    pub fn read(query: &str) -> Self {
        let query = query.to_lowercase();
        let (tags, words): (Vec<&str>, Vec<&str>) =
            query.split_whitespace().partition(|word| word.len() > 1 && word.starts_with('#'));
        Self { words: words.join(" "), tags: tags.into_iter().map(|tag| tag[1..].to_owned()).collect() }
    }

    /// Whether this is somebody who is looked for. Whoever looks for nothing finds everybody.
    pub fn finds(&self, person: &Person) -> bool {
        let tags: Vec<String> = person.facts.tags.iter().map(|tag| tag.to_lowercase()).collect();
        let tagged = |wanted: &str| tags.iter().any(|tag| tag.contains(wanted));
        self.tags.iter().all(|tag| tagged(tag))
            && (person.who.name.to_lowercase().contains(&self.words)
                || person.facts.creator.to_lowercase().contains(&self.words)
                || tagged(&self.words))
    }
}

#[cfg(test)]
mod tests {
    use wackchatter_story::tokens::Encoding;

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

        let all = personas(&all, &Portraits::new(None), &Settings::default(), &Counter::new(Encoding::Cl100k));
        assert_eq!(all.iter().map(Somebody::title).collect::<Vec<_>>(), ["Ada", "Ada (At sea)", "Bo", "Cy (Lost)"]);
        assert_eq!((all[1].base.as_deref(), all[3].base.as_deref()), (Some("ada"), None));
        let ids = |recent: &[&str]| {
            let recent: Vec<String> = recent.iter().map(|id| (*id).to_owned()).collect();
            by_use(&all, &recent).into_iter().map(|one| one.id.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(ids(&["bo", "deleted", "bo"]), ["bo", "ada", "sea", "lost"]);
        assert_eq!(ids(&[]), ["ada", "sea", "bo", "lost"]);
    }

    #[test]
    fn a_character_is_found_by_name_maker_and_tag() {
        let facts = Facts { creator: "Ink & Co".into(), tags: vec!["Vampire".into(), "C#".into()], ..Facts::default() };
        let who = Arc::new(Speaker { name: "Seraph Vale".into(), ..Speaker::default() });
        let person = Person {
            card: "a.png".into(),
            who,
            intro: "".into(),
            hello: "".into(),
            facts: Arc::new(facts),
            rating: None,
            crop: None,
            colors: Choice::default(),
        };
        let finds = |query: &str| Sought::read(query).finds(&person);
        assert!(
            ["", "  ", "seraph", "RAPH v", "ink", "vamp", "#vampire", "#VAMP seraph", "c#", "#"].into_iter().all(finds)
        );
        assert!(!["#ink", "#vampire bo", "#elf", "seraph  #x"].into_iter().any(finds));
    }
}
