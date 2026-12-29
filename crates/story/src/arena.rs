//! The Arena: which model writes somebody's characters best.
//!
//! A round is two replies to the same line, and which of them somebody liked better before they knew
//! who wrote it. Rounds are written down once and never changed. Whatever is said about a model is
//! worked out from all of them each time, so nothing can disagree with the rounds behind it, and one
//! that is taken out is simply gone.

pub mod bracket;
pub mod figures;
pub mod intervals;
pub mod ladder;
pub mod merges;
pub mod pairing;
pub mod ratings;
pub mod series;

use std::collections::HashMap;
use std::sync::Arc;

/// What somebody said of a round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    Left,
    Right,
    Tie,
    /// Neither is any good. That compares nothing, so it moves no rating.
    Bad,
}

impl Verdict {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Tie, Self::Bad];

    pub fn word(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Tie => "tie",
            Self::Bad => "bad",
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|verdict| verdict.word() == word)
    }

    /// How the two came out of it.
    fn marks(self) -> [Mark; 2] {
        match self {
            Self::Left => [Mark::Won, Mark::Lost],
            Self::Right => [Mark::Lost, Mark::Won],
            Self::Tie => [Mark::Tie; 2],
            Self::Bad => [Mark::Bad; 2],
        }
    }
}

/// What a reply used, for its price and its speed. Rounds from before 3.0 don't have it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub connection: Arc<str>,
    pub read: Option<u64>,
    pub written: Option<u64>,
    /// How long all of it took in milliseconds, and how long until it began.
    pub took: Option<u64>,
    pub began: Option<u64>,
}

/// One of the two replies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    /// Its id in the pool. It may not be there any more, and then the model says who it was.
    pub contender: Arc<str>,
    pub model: Arc<str>,
    pub provider: Arc<str>,
    pub text: Arc<str>,
    pub usage: Option<Usage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Round {
    pub id: Arc<str>,
    pub created: i64,
    /// The card's file name.
    pub card: Arc<str>,
    /// What was said to both.
    pub cue: Arc<str>,
    pub left: Side,
    pub right: Side,
    pub verdict: Verdict,
}

impl Round {
    pub fn sides(&self) -> [&Side; 2] {
        [&self.left, &self.right]
    }

    /// Who won and who lost, if anybody did.
    pub fn decided(&self) -> Option<(&Side, &Side)> {
        match self.verdict {
            Verdict::Left => Some((&self.left, &self.right)),
            Verdict::Right => Some((&self.right, &self.left)),
            Verdict::Tie | Verdict::Bad => None,
        }
    }

    /// Both sides, and how each came out of it.
    pub fn marked(&self) -> [(&Side, Mark); 2] {
        let [left, right] = self.verdict.marks();
        [(&self.left, left), (&self.right, right)]
    }

    /// How a contender came out of it, if they were in it.
    pub fn mark(&self, contender: &str) -> Option<Mark> {
        self.marked().into_iter().find(|(side, _)| *side.contender == *contender).map(|(_, mark)| mark)
    }
}

/// A round as one contender saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Won,
    Lost,
    Tie,
    /// Both were thrown out.
    Bad,
}

/// How many of each there were.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub wins: u32,
    pub losses: u32,
    pub ties: u32,
    /// Thrown out, and never part of a share.
    pub rejected: u32,
}

impl Record {
    pub fn count(&mut self, mark: Mark) {
        match mark {
            Mark::Won => self.wins += 1,
            Mark::Lost => self.losses += 1,
            Mark::Tie => self.ties += 1,
            Mark::Bad => self.rejected += 1,
        }
    }

    /// The rounds that compared anything.
    pub fn played(&self) -> u32 {
        self.wins + self.losses + self.ties
    }

    /// How much of it was won, a tie counting half. `None` when nothing was compared, which isn't the
    /// same as nothing won.
    pub fn share(&self) -> Option<f64> {
        let played = self.played();
        (played > 0).then(|| (f64::from(self.wins) + f64::from(self.ties) / 2.0) / f64::from(played))
    }
}

/// Oldest first. Ratings depend on the order, and so does all that is read off them.
pub fn in_order(rounds: &[Arc<Round>]) -> Vec<Arc<Round>> {
    let mut rounds = rounds.to_vec();
    rounds.sort_by_key(|round| round.created);
    rounds
}

/// Something for each of several ids, in the order they first came up.
#[derive(Clone, Debug)]
struct Each<T> {
    list: Vec<(Arc<str>, T)>,
    at: HashMap<Arc<str>, usize>,
}

impl<T> Default for Each<T> {
    fn default() -> Self {
        Self { list: Vec::new(), at: HashMap::new() }
    }
}

impl<T: Default> Each<T> {
    fn index(&mut self, id: &Arc<str>) -> usize {
        if let Some(at) = self.at.get(id) {
            return *at;
        }
        self.list.push((Arc::clone(id), T::default()));
        self.at.insert(Arc::clone(id), self.list.len() - 1);
        self.list.len() - 1
    }

    fn of(&mut self, id: &Arc<str>) -> &mut T {
        let at = self.index(id);
        &mut self.list[at].1
    }
}

/// As JavaScript rounds: a half goes up, below zero as well.
fn rounded(number: f64) -> i32 {
    (number + 0.5).floor() as i32
}

#[cfg(test)]
mod tests;
