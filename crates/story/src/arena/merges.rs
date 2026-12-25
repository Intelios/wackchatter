//! One model from two providers, counted as one.
//!
//! A contender is a model on a connection. The board is about models, though, and one that comes from
//! two providers would be ranked against itself with half its rounds each. Rounds keep saying who
//! really played them, so taking a merge back is as good as never having made it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{Round, Side};

/// Whose rounds count as whose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merges(HashMap<Arc<str>, Arc<str>>);

impl Merges {
    /// `links` say of an id which other one it counts as, which may count as another in turn.
    pub fn new<'a>(links: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let links: HashMap<&str, &str> = links.into_iter().filter(|(from, to)| !to.is_empty() && from != to).collect();
        let end = |start: &'a str| {
            let (mut way, mut seen, mut at) = (vec![start], HashSet::from([start]), start);
            while let Some(&next) = links.get(at) {
                if !seen.insert(next) {
                    // Round in a circle, which only somebody's own editing makes. Whoever enters it
                    // anywhere has to come out at the same one.
                    let circle = way.iter().skip_while(|id| **id != next);
                    return circle.min().copied().unwrap_or(next);
                }
                way.push(next);
                at = next;
            }
            at
        };
        Self(links.keys().map(|&from| (from.into(), end(from).into())).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The id a contender's rounds count under.
    pub fn of<'a>(&'a self, id: &'a str) -> &'a str {
        self.0.get(id).map_or(id, |to| to)
    }

    /// Whether they stand for themselves. Whoever counts as somebody else isn't drawn for a round: the
    /// model would play against itself.
    pub fn is_own(&self, id: &str) -> bool {
        self.of(id) == id
    }

    fn side(&self, side: &Side) -> Side {
        match self.0.get(&side.contender) {
            Some(to) => Side { contender: Arc::clone(to), ..side.clone() },
            None => side.clone(),
        }
    }

    /// The rounds as the board reads them, and how many fell out because a model met itself in them.
    pub fn view(&self, rounds: &[Arc<Round>]) -> (Vec<Arc<Round>>, usize) {
        if self.is_empty() {
            return (rounds.to_vec(), 0);
        }
        let folded: Vec<_> = rounds
            .iter()
            .filter(|round| self.of(&round.left.contender) != self.of(&round.right.contender))
            .map(|round| {
                if round.sides().iter().all(|side| self.is_own(&side.contender)) {
                    return Arc::clone(round);
                }
                let (left, right) = (self.side(&round.left), self.side(&round.right));
                Arc::new(Round { left, right, ..Round::clone(round) })
            })
            .collect();
        let gone = rounds.len() - folded.len();
        (folded, gone)
    }
}
