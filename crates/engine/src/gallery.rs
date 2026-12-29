//! The backgrounds there are to pick from, and what moves over each of them.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use wackchatter_library::{Library, Settings};

use crate::background::{BUILT_IN, BUILT_INS};

/// Everything that can hang behind a chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gallery {
    /// Those that come with the app first.
    pub pictures: Vec<Hung>,
    /// The one that hangs there, by its id.
    pub chosen: Option<Arc<str>>,
    /// Whether anything moves over any of them.
    pub moves: bool,
    /// Whether that is in front of the chat.
    pub in_front: bool,
    /// What came of the last import, in a sentence.
    pub told: Option<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hung {
    /// As the settings have it: `builtin:<id>` or `user:<file>`.
    pub id: Arc<str>,
    pub name: Arc<str>,
    /// Where [`Pictures`](crate::Pictures) finds it.
    pub path: PathBuf,
    pub changed: Option<i64>,
    pub effect: Option<Effect>,
}

impl Hung {
    /// The name of its file, for one of the user's own.
    pub fn file(&self) -> Option<&str> {
        self.id.strip_prefix("user:")
    }
}

impl Gallery {
    /// The picture that hangs there.
    pub fn picture(&self) -> Option<&Hung> {
        self.pictures.iter().find(|picture| Some(&picture.id) == self.chosen.as_ref())
    }

    pub(crate) fn new(library: &Library, settings: &Settings, told: Option<Arc<str>>) -> Self {
        let effect = |id: &str| settings.effects()?.get(id)?.as_str().and_then(Effect::read);
        let hung = |id: String, name: &str, path, changed| Hung {
            effect: effect(&id),
            id: id.into(),
            name: name.into(),
            path,
            changed,
        };
        let come = BUILT_INS.iter().map(|(id, name)| {
            let id = format!("{BUILT_IN}{id}");
            hung(id.clone(), name, id.into(), None)
        });
        // Without them there is still what comes with the app.
        let own = library.backgrounds().unwrap_or_default();
        let own = own.into_iter().map(|file| hung(format!("user:{}", file.name), &file.name, file.path, file.modified));
        Self {
            pictures: come.chain(own).collect(),
            chosen: settings.background().map(Into::into),
            moves: settings.effects_on(),
            in_front: settings.effects_in_front(),
            told,
        }
    }
}

/// Something that moves over a background.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Effect {
    Rain,
    Snow,
    Leaves,
    Petals,
    Dust,
    Embers,
    Fireflies,
}

impl Effect {
    pub const ALL: [Self; 7] =
        [Self::Rain, Self::Snow, Self::Leaves, Self::Petals, Self::Dust, Self::Embers, Self::Fireflies];

    /// As the settings have it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Rain => "rain",
            Self::Snow => "snow",
            Self::Leaves => "leaves",
            Self::Petals => "petals",
            Self::Dust => "dust",
            Self::Embers => "embers",
            Self::Fireflies => "fireflies",
        }
    }

    /// One this version doesn't know is none.
    pub(crate) fn read(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|effect| effect.word() == word)
    }
}

/// What to do with the backgrounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hang {
    /// Take these pictures into the library, and hang the last one.
    Add(Vec<PathBuf>),
    /// Throw one of the user's own away, by the name of its file.
    Remove(String),
    /// Take in the backgrounds of the SillyTavern in this folder.
    Import(PathBuf),
    /// Have this move over the one that hangs there.
    Pair(Option<Effect>),
}

/// What moves over which background, once this is what moves over that one. The others stay.
pub(crate) fn pair(old: Option<&Value>, background: &str, effect: Option<Effect>) -> Value {
    let mut all = old.and_then(Value::as_object).cloned().unwrap_or_default();
    match effect {
        Some(effect) => _ = all.insert(background.to_owned(), effect.word().into()),
        None => _ = all.shift_remove(background),
    }
    all.into()
}
