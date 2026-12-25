//! Who meets whom next, on which card, about what.
//!
//! Left to chance alone, most rounds would settle again what is settled, and two models might never
//! meet. So those who have met least go first.

use std::collections::HashMap;
use std::sync::Arc;

use super::Round;
use crate::random::Dice;

/// A round to play, by the places of everything in the lists it was drawn from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Draw {
    pub card: usize,
    pub cue: usize,
    pub left: usize,
    pub right: usize,
}

/// One of those that cost least. It always takes a number, so that a seed means the same whatever has
/// been played.
fn least(costs: &[u64], dice: &mut Dice) -> Option<usize> {
    let best = costs.iter().min()?;
    let tied: Vec<usize> = (0..costs.len()).filter(|&at| costs[at] == *best).collect();
    Some(tied[dice.index(tied.len())])
}

fn ordered<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a < b { (a, b) } else { (b, a) }
}

/// The two that have met least often, and of those the ones who have played least.
pub fn pair(pool: &[Arc<str>], rounds: &[Arc<Round>], dice: &mut Dice) -> Option<(usize, usize)> {
    let (mut met, mut played): (HashMap<_, u64>, HashMap<&str, u64>) = Default::default();
    let there = |id: &str| pool.iter().any(|other| **other == *id);
    for round in rounds {
        let (left, right) = (&*round.left.contender, &*round.right.contender);
        // What was played against somebody who is gone says nothing about who should meet next.
        if there(left) && there(right) {
            *met.entry(ordered(left, right)).or_default() += 1;
            *played.entry(left).or_default() += 1;
            *played.entry(right).or_default() += 1;
        }
    }
    // However much two have played, never having met weighs more.
    let scale = 2 * rounds.len() as u64 + 1;
    let pairs: Vec<_> = (0..pool.len()).flat_map(|a| (a + 1..pool.len()).map(move |b| (a, b))).collect();
    let costs: Vec<u64> = pairs
        .iter()
        .map(|&(a, b)| {
            let (a, b) = (&*pool[a], &*pool[b]);
            let count = |id| played.get(id).copied().unwrap_or_default();
            met.get(&ordered(a, b)).copied().unwrap_or_default() * scale + count(a) + count(b)
        })
        .collect();
    Some(pairs[least(&costs, dice)?])
}

/// The card that came up least often.
pub fn card(cards: &[Arc<str>], rounds: &[Arc<Round>], dice: &mut Dice) -> Option<usize> {
    let mut used: HashMap<&str, u64> = HashMap::new();
    rounds.iter().for_each(|round| *used.entry(&round.card).or_default() += 1);
    let costs: Vec<u64> = cards.iter().map(|card| used.get(&**card).copied().unwrap_or_default()).collect();
    least(&costs, dice)
}

/// Draws a round. `None` where there is nothing to draw from.
pub fn draw(pool: &[Arc<str>], cards: &[Arc<str>], cues: usize, rounds: &[Arc<Round>], seed: &str) -> Option<Draw> {
    if cues == 0 {
        return None;
    }
    let mut dice = Dice::new(seed);
    let card = card(cards, rounds, &mut dice)?;
    let cue = dice.index(cues);
    let (a, b) = pair(pool, rounds, &mut dice)?;
    // People tend to like what they read first, and that mustn't always be the same one.
    let (left, right) = if dice.roll() < 0.5 { (b, a) } else { (a, b) };
    Some(Draw { card, cue, left, right })
}
