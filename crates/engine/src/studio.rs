//! The Studio: cards that somebody works on by hand.

use std::sync::Arc;

use wackchatter_story::card::work::{Cost, Problem, Since, Work};
use wackchatter_story::markdown::Block;

/// What there is to see of it, for as long as somebody is there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Studio {
    /// The card that was changed last, and how many tokens its description has.
    pub last: Option<(Arc<str>, usize)>,
    pub open: Option<Arc<Crafted>>,
}

/// The card that is worked on.
#[derive(Clone, Debug, PartialEq)]
pub struct Crafted {
    /// Another one every time a card is opened, and the same for as long as one stays open.
    pub turn: u64,
    /// Its file, which is another one once it is renamed.
    pub card: Arc<str>,
    /// The folder it is in, empty at the top.
    pub folder: Arc<str>,
    pub work: Arc<Work>,
    pub cost: Arc<Cost>,
    /// The few things that are really wrong with it.
    pub problems: Arc<[Problem]>,
    /// What is another than when it was opened.
    pub since: Arc<[Since]>,
    pub saving: Saving,
    /// The greeting somebody reads, as a chat would show it.
    pub reads: Option<Arc<(Greeting, Vec<Block>)>>,
}

/// Whether the file says the same.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Saving {
    #[default]
    Done,
    /// It will in a moment.
    Soon,
    /// It couldn't be written, and is kept here until it can.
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
