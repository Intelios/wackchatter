//! How far a rating could be off.
//!
//! The rounds are drawn again at random, as many as there are, and played as if that had been all of
//! them. Three hundred times over, that shows how much of a rating was luck. The numbers for it always
//! start the same, or the bands would move each time somebody looks.
//!
//! The bands don't close as rounds are added: every round can still move a rating, so that is what
//! there is to say.

use std::sync::Arc;

use super::ratings::{START, moves};
use super::{Each, Round, Verdict, in_order, rounded};
use crate::random::Dice;

const TIMES: usize = 300;
const SEED: &str = "wackchatter arena intervals";
/// How much of what came out lies inside.
const SHARE: f64 = 0.95;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub low: i32,
    pub high: i32,
}

/// The band for everybody who played a round that counted, in no order that means anything. It takes
/// about ten milliseconds for a thousand rounds, so no window should wait for it.
pub fn intervals(rounds: &[Arc<Round>]) -> Vec<(Arc<str>, Interval)> {
    let mut ids: Each<()> = Each::default();
    let rounds: Vec<(usize, usize, Verdict)> = in_order(rounds)
        .iter()
        .filter(|round| round.verdict != Verdict::Bad)
        .map(|round| (ids.index(&round.left.contender), ids.index(&round.right.contender), round.verdict))
        .collect();
    if rounds.is_empty() {
        return Vec::new();
    }
    let mut dice = Dice::new(SEED);
    let mut ends: Vec<Vec<f64>> = vec![Vec::with_capacity(TIMES); ids.list.len()];
    for _ in 0..TIMES {
        // Whoever doesn't come up isn't rated this time.
        let mut ratings: Vec<Option<f64>> = vec![None; ids.list.len()];
        for _ in 0..rounds.len() {
            let (left, right, verdict) = rounds[dice.index(rounds.len())];
            let of = |at: usize| ratings[at].unwrap_or(f64::from(START));
            let (mine, theirs) = moves(of(left), of(right), verdict);
            ratings[left] = Some(of(left) + mine);
            ratings[right] = Some(ratings[right].unwrap_or(f64::from(START)) + theirs);
        }
        for (ends, rating) in ends.iter_mut().zip(ratings) {
            ends.extend(rating);
        }
    }
    let tail = (1.0 - SHARE) / 2.0;
    let all = ids.list.into_iter().zip(ends).filter(|(_, ends)| !ends.is_empty());
    all.map(|((id, ()), mut ends)| {
        ends.sort_by(f64::total_cmp);
        let at = |share: f64| rounded(ends[((share * ends.len() as f64) as usize).min(ends.len() - 1)]);
        (id, Interval { low: at(tail), high: at(1.0 - tail) })
    })
    .collect()
}
