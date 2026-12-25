//! What rounds say beyond the rating: sittings, form, who is best on which card, whether long replies
//! win, how somebody votes, upsets, and what it all cost.

use std::sync::Arc;

use super::ratings::Replay;
use super::{Each, Mark, Record, Round, Side, Verdict, in_order};
use crate::js;

/// A pause longer than this between two rounds ends a sitting, in milliseconds.
const PAUSE: i64 = 45 * 60_000;
/// For as long after it as this, the last sitting is still worth telling.
const FRESH: i64 = 18 * 60 * 60_000;

/// Rounds played without a long pause, by their places in the order they were played in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sitting {
    pub from: usize,
    /// One past the last.
    pub to: usize,
    pub start: i64,
    pub end: i64,
}

/// `rounds` have to be in order, as in [`Replay::rounds`].
pub fn sittings(rounds: &[Arc<Round>]) -> Vec<Sitting> {
    let mut all: Vec<Sitting> = Vec::new();
    for (at, round) in rounds.iter().enumerate() {
        match all.last_mut().filter(|last| round.created - last.end <= PAUSE) {
            Some(last) => (last.to, last.end) = (at + 1, round.created),
            None => all.push(Sitting { from: at, to: at + 1, start: round.created, end: round.created }),
        }
    }
    all
}

/// Somebody in a sitting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sat {
    pub contender: Arc<str>,
    /// What it did to their rating.
    pub change: i32,
    pub record: Record,
}

/// The last sitting.
#[derive(Clone, Debug, PartialEq)]
pub struct Lately {
    pub sitting: Sitting,
    /// Everybody who played in it.
    pub everybody: Vec<Sat>,
    pub upset: Option<Upset>,
}

/// The last sitting, unless it is too long ago to be the one somebody is in.
pub fn lately(replay: &Replay, now: i64) -> Option<Lately> {
    let sitting = sittings(&replay.rounds).pop().filter(|sitting| now - sitting.end <= FRESH)?;
    let mut everybody: Each<Record> = Each::default();
    for (side, mark) in replay.rounds[sitting.from..sitting.to].iter().flat_map(|round| round.marked()) {
        everybody.of(&side.contender).count(mark);
    }
    let everybody = everybody.list.into_iter().map(|(contender, record)| {
        let after = |rounds| replay.rating_after(&contender, rounds);
        Sat { change: after(sitting.to) - after(sitting.from), contender, record }
    });
    Some(Lately { sitting, everybody: everybody.collect(), upset: upsets(replay, 1, sitting.from).pop() })
}

/// How somebody's last rounds went, the oldest first.
pub fn form(rounds: &[Arc<Round>], contender: &str, count: usize) -> Vec<Mark> {
    let mut marks: Vec<Mark> = rounds.iter().rev().filter_map(|round| round.mark(contender)).take(count).collect();
    marks.reverse();
    marks
}

/// A card, and who wins on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Best {
    pub card: Arc<str>,
    pub rounds: usize,
    /// The best first.
    pub leaders: Vec<(Arc<str>, Record)>,
}

/// Who wins most on each card, the one with the most rounds first. Whoever has played fewer than
/// three there could lead by luck alone, and is left out.
pub fn best_per_card(rounds: &[Arc<Round>]) -> Vec<Best> {
    let mut cards: Each<Each<Record>> = Each::default();
    for round in rounds.iter().filter(|round| round.verdict != Verdict::Bad) {
        let table = cards.of(&round.card);
        round.marked().into_iter().for_each(|(side, mark)| table.of(&side.contender).count(mark));
    }
    let mut cards: Vec<Best> = cards
        .list
        .into_iter()
        .map(|(card, table)| {
            let rounds = rounds.iter().filter(|round| round.card == card).count();
            let mut leaders: Vec<_> = table.list.into_iter().filter(|(_, record)| record.played() >= 3).collect();
            leaders.sort_by(|(_, a), (_, b)| {
                let share = |record: &Record| record.share().unwrap_or_default();
                share(b).total_cmp(&share(a)).then(b.wins.cmp(&a.wins))
            });
            Best { card, rounds, leaders }
        })
        .filter(|best| !best.leaders.is_empty())
        .collect();
    cards.sort_by_key(|best| std::cmp::Reverse(best.rounds));
    cards
}

/// How long somebody's replies are, and how often they win.
#[derive(Clone, Debug, PartialEq)]
pub struct Length {
    pub contender: Arc<str>,
    /// In a reply of theirs, on the average.
    pub words: u32,
    pub record: Record,
}

/// Everybody with at least five rounds that counted.
pub fn lengths(rounds: &[Arc<Round>]) -> Vec<Length> {
    let mut all: Each<(usize, Record)> = Each::default();
    for (side, mark) in rounds.iter().flat_map(|round| round.marked()) {
        let (words, record) = all.of(&side.contender);
        *words += js::words(&side.text);
        record.count(mark);
    }
    let all = all.list.into_iter().filter(|(_, (_, record))| record.played() >= 5);
    all.map(|(contender, (words, record))| {
        let replies = f64::from(record.played() + record.rejected);
        Length { contender, words: (words as f64 / replies + 0.5) as u32, record }
    })
    .collect()
}

/// What somebody votes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Votes {
    /// By [`Verdict::ALL`].
    pub each: [usize; 4],
    /// How much of a contender's rounds both replies were thrown out of, the most first. Only those
    /// with at least five.
    pub thrown_out: Vec<(Arc<str>, f64)>,
}

impl Votes {
    pub fn of(rounds: &[Arc<Round>]) -> Self {
        let mut per: Each<Record> = Each::default();
        for (side, mark) in rounds.iter().flat_map(|round| round.marked()) {
            per.of(&side.contender).count(mark);
        }
        let per =
            per.list.into_iter().map(|(contender, record)| (contender, record, record.played() + record.rejected));
        let mut thrown_out: Vec<_> = per
            .filter(|(.., rounds)| *rounds >= 5)
            .map(|(contender, record, rounds)| (contender, f64::from(record.rejected) / f64::from(rounds)))
            .collect();
        thrown_out.sort_by(|(_, a), (_, b)| b.total_cmp(a));
        let each = Verdict::ALL.map(|verdict| rounds.iter().filter(|round| round.verdict == verdict).count());
        Self { each, thrown_out }
    }
}

/// Somebody beat somebody who was rated higher.
#[derive(Clone, Debug, PartialEq)]
pub struct Upset {
    pub round: Arc<Round>,
    /// Which one it was, counting from 1.
    pub number: usize,
    /// How much higher.
    pub gap: i32,
}

impl Upset {
    /// Who won, and who should have.
    pub fn sides(&self) -> (&Side, &Side) {
        self.round.decided().unwrap_or((&self.round.left, &self.round.right))
    }
}

/// The largest of them first, from this round on, by the ratings everybody went in with.
pub fn upsets(replay: &Replay, count: usize, from: usize) -> Vec<Upset> {
    let mut found: Vec<Upset> = Vec::new();
    for (at, round) in replay.rounds.iter().enumerate().skip(from) {
        let Some((winner, loser)) = round.decided() else { continue };
        let gap = replay.rating_after(&loser.contender, at) - replay.rating_after(&winner.contender, at);
        if gap > 0 {
            found.push(Upset { round: Arc::clone(round), number: at + 1, gap });
        }
    }
    found.sort_by_key(|upset| std::cmp::Reverse(upset.gap));
    found.truncate(count);
    found
}

/// Who beat whom: everybody's record against everybody they met.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Matchups(std::collections::HashMap<(Arc<str>, Arc<str>), Record>);

impl Matchups {
    pub fn of(rounds: &[Arc<Round>]) -> Self {
        let mut all = Self::default();
        for round in rounds {
            let [(left, mine), (right, theirs)] = round.marked();
            if left.contender != right.contender {
                let pair = |a: &Side, b: &Side| (Arc::clone(&a.contender), Arc::clone(&b.contender));
                all.0.entry(pair(left, right)).or_default().count(mine);
                all.0.entry(pair(right, left)).or_default().count(theirs);
            }
        }
        all
    }

    /// What `contender` did against `other`. Empty where they never met.
    pub fn between(&self, contender: &Arc<str>, other: &Arc<str>) -> Record {
        self.0.get(&(Arc::clone(contender), Arc::clone(other))).copied().unwrap_or_default()
    }
}

/// What rounds cost, going by what they used and what their models take today.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spend {
    pub dollars: f64,
    pub tokens: u64,
    /// At least one reply has a price, and whether all have.
    pub priced: bool,
    pub complete: bool,
}

/// `price` says what a million tokens cost, read and written, for a model on a connection.
pub fn spend<'a>(
    rounds: impl IntoIterator<Item = &'a Arc<Round>>,
    price: impl Fn(&str, &str) -> Option<(f64, f64)>,
) -> Spend {
    let (mut spend, mut priced, mut sides) = (Spend::default(), 0, 0);
    for side in rounds.into_iter().flat_map(|round| round.sides()) {
        sides += 1;
        spend.tokens += side.usage.as_ref().map_or(0, |usage| usage.read.unwrap_or(0) + usage.written.unwrap_or(0));
        if let Some(cost) = cost(side, &price) {
            spend.dollars += cost;
            priced += 1;
        }
    }
    Spend { priced: priced > 0, complete: sides > 0 && priced == sides, ..spend }
}

/// What one reply cost. `None` where nobody knows.
pub fn cost(side: &Side, price: impl Fn(&str, &str) -> Option<(f64, f64)>) -> Option<f64> {
    let usage = side.usage.as_ref()?;
    let (read, written) = price(&usage.connection, &side.model)?;
    if usage.read.is_none() && usage.written.is_none() {
        return None;
    }
    let million = |tokens: Option<u64>| tokens.unwrap_or(0) as f64 / 1_000_000.0;
    Some(million(usage.read) * read + million(usage.written) * written)
}

/// The rounds with this card, or all of them.
pub fn with_card(rounds: &[Arc<Round>], card: Option<&str>) -> Vec<Arc<Round>> {
    let mut rounds = in_order(rounds);
    rounds.retain(|round| card.is_none_or(|card| *round.card == *card));
    rounds
}
