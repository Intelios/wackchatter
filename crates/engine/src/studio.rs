//! The Studio: cards that somebody works on by hand.

use std::sync::Arc;

use wackchatter_story::card::work::{Cost, Problem, Since, Work};
use wackchatter_story::markdown::Block;

use crate::session::Face;

/// What there is to see of it, for as long as somebody is there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Studio {
    /// The card that was changed last, and how many tokens its description has.
    pub last: Option<(Arc<str>, usize)>,
    /// The cards with changes that aren't saved, and when somebody made the last of them, in
    /// milliseconds since 1970. It is only looked up while no card is open.
    pub waiting: Arc<[(Arc<str>, i64)]>,
    pub open: Option<Arc<Crafted>>,
}

/// The card that is worked on.
#[derive(Clone, Debug, PartialEq)]
pub struct Crafted {
    /// Another one every time a card is opened, and the same for as long as one stays open.
    pub turn: u64,
    /// Its file, which is another one once it is saved under another name.
    pub card: Arc<str>,
    /// The folder it is in or goes into, empty at the top.
    pub folder: Arc<str>,
    /// The picture it gets, if that is another one.
    pub face: Option<Face>,
    pub work: Arc<Work>,
    pub cost: Arc<Cost>,
    /// The few things that are really wrong with it.
    pub problems: Arc<[Problem]>,
    /// What is another than in the library.
    pub since: Arc<[Since]>,
    pub saving: Saving,
    /// The greeting somebody reads, as a chat would show it.
    pub reads: Option<Arc<(Greeting, Vec<Block>)>>,
}

/// Whether the library says the same.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Saving {
    #[default]
    Done,
    /// It does once somebody saves.
    Waits,
    /// Somebody did, and it couldn't be written. It is kept here all the same.
    Failed(Arc<str>),
}

/// One of a card's greetings: the first message, or an alternate one by its number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Greeting {
    #[default]
    First,
    Other(u32),
}

impl Greeting {
    pub fn of(self, work: &Work) -> Option<&str> {
        match self {
            Self::First => Some(work.text("first_mes")),
            Self::Other(id) => work.greetings().iter().find(|(own, _)| *own == id).map(|(_, text)| &**text),
        }
    }
}
