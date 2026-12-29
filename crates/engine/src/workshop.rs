//! How the Co-Creators work in every session, and what they learn from in one.

use std::sync::Arc;

use serde_json::{Map, Value};
use wackchatter_story::js;
use wackchatter_story::snippets::Snippet;

use crate::cocreator::{ANALYSIS, CARD, Kind};
use crate::service::Picked;
use crate::transcript::Speaker;

/// What somebody set for all of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workshop {
    /// What there is to say to them with a click.
    pub commands: Vec<Snippet>,
    pub sets: Arc<[ExampleSet]>,
    /// The preset whose samplers they write with. Without one, characters are written as freely as the chats,
    /// and presets are changed with a steady hand.
    pub samplers: Option<Arc<str>>,
    /// What they are told about cards, about presets, and what is asked when examples are to be
    /// analysed.
    pub card: Told,
    pub preset: Told,
    pub analysis: Told,
    /// Whether what they write is shown while they do.
    pub reveals: bool,
    /// Presets that are only there to learn from.
    pub kept: Arc<[String]>,
    /// Who answers in a side chat.
    pub side: Option<Picked>,
    /// The same on the bench, unless that is whoever answers in chats.
    pub bench: Option<Picked>,
}

/// Words for a model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    pub text: Arc<str>,
    /// Somebody wrote them.
    pub own: bool,
}

/// A few cards somebody likes to learn from together, and which parts of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExampleSet {
    pub id: Arc<str>,
    pub name: Arc<str>,
    pub cards: Vec<String>,
    pub parts: Vec<&'static str>,
}

/// The parts of a card there are to learn from, what they are called, and whether most would want them.
pub const PARTS: [(&str, &str, bool); 9] = [
    ("description", "Description", true),
    ("personality", "Personality", true),
    ("scenario", "Scenario", true),
    ("first_mes", "First message", true),
    ("tags", "Tags", true),
    ("alternate_greetings", "Alternate greetings", false),
    ("mes_example", "Example dialogue", false),
    ("creator_notes", "Creator’s notes", false),
    ("character_book", "Lorebook", false),
];

/// What the model of one session learns from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Examples {
    pub picked: Arc<[Example]>,
    /// Which parts of a card it is shown.
    pub parts: Vec<&'static str>,
    /// What all of them come to. A model reads of a preset what it wants to, so there they have none.
    pub tokens: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Example {
    /// The card's file, or the preset's name.
    pub id: Arc<str>,
    /// A preset that is only there to learn from.
    pub kept: bool,
    pub who: Arc<Speaker>,
    /// `None` when it isn't there any more.
    pub tokens: Option<usize>,
}

/// Which parts of a card are switched on here, with what was said elsewhere for those nothing is said
/// about.
pub(crate) fn parts(here: Option<&Value>, elsewhere: Option<&Value>) -> Vec<&'static str> {
    let said = |all: Option<&Value>, part: &str| all.and_then(|all| all.get(part)).and_then(Value::as_bool);
    let on = |(part, _, usual): &(&str, &str, bool)| said(here, part).or(said(elsewhere, part)).unwrap_or(*usual);
    PARTS.iter().filter(|part| on(part)).map(|(part, ..)| *part).collect()
}

/// The same as settings hold it.
pub fn switched(parts: &[&str]) -> Value {
    let all = PARTS.iter().map(|(part, ..)| ((*part).to_owned(), Value::Bool(parts.contains(part))));
    Value::Object(all.collect())
}

impl ExampleSet {
    fn read(set: &Value) -> Option<Self> {
        let text = |key: &str| set.get(key).and_then(Value::as_str);
        let cards = set.get("cards")?.as_array()?;
        Some(Self {
            id: text("id")?.into(),
            name: text("name").unwrap_or("Set").into(),
            cards: cards.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
            parts: parts(set.get("fields"), None),
        })
    }

    pub fn write(&self) -> Value {
        serde_json::json!({
            "id": *self.id, "name": *self.name, "cards": self.cards, "fields": switched(&self.parts),
        })
    }
}

/// What somebody wrote at this place, unless it is empty.
fn text<'a>(all: Option<&'a Map<String, Value>>, place: &str) -> Option<&'a str> {
    all?.get(place)?.as_str().filter(|text| !js::trim(text).is_empty())
}

/// Whose instructions the model gets: the ones somebody wrote, or the app's own.
pub(crate) fn told(all: Option<&Map<String, Value>>, kind: Kind) -> Told {
    let own = match kind {
        Kind::Preset => text(all, "presetInstructions").map(str::to_owned),
        Kind::Card => {
            let own = text(all, "instructions").map(str::to_owned);
            own.or_else(|| from_3x(text(all, "systemPrompt")?)).filter(|own| js::trim(own) != CARD.trim())
        }
    };
    let usual = if kind == Kind::Card { CARD.trim() } else { "" };
    Told { own: own.is_some(), text: own.map_or_else(|| usual.into(), Into::into) }
}

/// What a model is asked when it is to look closely at the examples before it writes anything.
pub(crate) fn analysis(all: Option<&Map<String, Value>>) -> Told {
    let usual = ANALYSIS.trim();
    let own = text(all, "analysisPrompt").map(js::trim).filter(|own| *own != usual);
    Told { own: own.is_some(), text: own.unwrap_or(usual).into() }
}

/// What somebody wrote for the Co-Creator of 3.x, without what that said about its own ways of
/// handing something over. `None` for what 3.x came with.
pub(crate) fn from_3x(text: &str) -> Option<String> {
    /// The hashes of every text it ever came with.
    const ITS_OWN: [u32; 3] = [1_727_302_161, 824_899_137, 1_749_588_886];
    let text = js::trim(text);
    if ITS_OWN.contains(&js::hash(text)) {
        return None;
    }
    let (before, handing) = text.split_once("## Handing over content").unwrap_or((text, ""));
    let after = handing.split_once("\n## ").map(|(_, after)| format!("\n\n## {after}")).unwrap_or_default();
    Some(format!("{}{after}", before.trim_end())).filter(|text| !text.is_empty())
}

impl Workshop {
    /// What the settings say of it. The rest is filled in by whoever knows the library.
    pub(crate) fn read(all: Option<&Value>) -> Self {
        let all = all.and_then(Value::as_object);
        let sets = all.and_then(|all| all.get("exampleSets")).and_then(Value::as_array).into_iter().flatten();
        Self {
            commands: Snippet::list(all.and_then(|all| all.get("quickCommands"))),
            sets: sets.filter_map(ExampleSet::read).collect(),
            samplers: text(all, "presetId").map(Into::into),
            card: told(all, Kind::Card),
            preset: told(all, Kind::Preset),
            analysis: analysis(all),
            reveals: all.and_then(|all| all.get("streaming")).and_then(Value::as_bool).unwrap_or(true),
            ..Self::default()
        }
    }
}
