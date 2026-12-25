//! How good each one is, from everybody they met (Elo).

use std::sync::Arc;

use super::{Each, Record, Round, Verdict, in_order, rounded};

/// Everybody starts level.
pub const START: i32 = 1500;
/// How far one round can move a rating. It is much for a rating, because somebody plays tens of these
/// and not thousands: with less, everybody would still stand at the start after twenty.
const STEP: f64 = 32.0;
/// With fewer rounds than this behind it, a rating is mostly luck.
pub const PROVISIONAL: u32 = 10;
/// What a tie gives to both. Counted as half a win each, it would cost the better of the two points
/// for a round in which both were good.
const TIE: f64 = 1.0;

/// What a round does to the two ratings.
pub(super) fn moves(left: f64, right: f64, verdict: Verdict) -> (f64, f64) {
    let expected = |rating: f64, against: f64| 1.0 / (1.0 + 10f64.powf((against - rating) / 400.0));
    let won = match verdict {
        Verdict::Bad => return (0.0, 0.0),
        Verdict::Tie => return (TIE, TIE),
        Verdict::Left => 1.0,
        Verdict::Right => 0.0,
    };
    (STEP * (won - expected(left, right)), STEP * (1.0 - won - expected(right, left)))
}

/// A line of the leaderboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub contender: Arc<str>,
    /// What it last ran on. Empty for one that hasn't played.
    pub model: Arc<str>,
    pub provider: Arc<str>,
    pub rating: i32,
    pub record: Record,
    pub provisional: bool,
}

/// A rating after so many rounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub rating: i32,
    /// What the last of them did to it, going by the two numbers as they are shown.
    pub change: i32,
}

/// A rating through all rounds, whoever played them, so that lines can be held against each other. The
/// first point is before any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub contender: Arc<str>,
    pub points: Vec<Point>,
}

/// What a round did, or would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub before: i32,
    pub after: i32,
}

/// All rounds played again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Replay {
    /// The best first, whoever has too few rounds behind them last.
    pub rows: Vec<Row>,
    /// In the same order.
    pub lines: Vec<Line>,
    pub rounds: Vec<Arc<Round>>,
    /// The ratings before they were rounded, in the same order as well.
    exact: Vec<f64>,
}

struct Tally {
    rating: f64,
    points: Vec<Point>,
    model: Arc<str>,
    provider: Arc<str>,
    record: Record,
}

impl Default for Tally {
    fn default() -> Self {
        let nothing: Arc<str> = "".into();
        let first = Point { rating: START, change: 0 };
        Self {
            rating: f64::from(START),
            points: vec![first],
            model: Arc::clone(&nothing),
            provider: nothing,
            record: Record::default(),
        }
    }
}

impl Replay {
    /// `pool` gets a row each, whether they have played or not. So does whoever isn't in it any more.
    pub fn new(rounds: &[Arc<Round>], pool: &[Arc<str>]) -> Self {
        let rounds = in_order(rounds);
        let mut all: Each<Tally> = Each::default();
        for contender in pool {
            all.index(contender);
        }
        for (played, round) in rounds.iter().enumerate() {
            let known = all.list.len();
            let [left, right] = round.sides().map(|side| {
                let at = all.index(&side.contender);
                let tally = &mut all.list[at].1;
                (tally.model, tally.provider) = (Arc::clone(&side.model), Arc::clone(&side.provider));
                at
            });
            for (_, tally) in &mut all.list[known..] {
                // Unrated until now, like everybody who hasn't played.
                tally.points = vec![tally.points[0]; played + 1];
            }
            for (at, mark) in [left, right].into_iter().zip(round.verdict.marks()) {
                all.list[at].1.record.count(mark);
            }
            let (mine, theirs) = moves(all.list[left].1.rating, all.list[right].1.rating, round.verdict);
            all.list[left].1.rating += mine;
            all.list[right].1.rating += theirs;
            for (_, tally) in &mut all.list {
                let (before, rating) = (tally.points[played].rating, rounded(tally.rating));
                tally.points.push(Point { rating, change: rating - before });
            }
        }
        let mut all: Vec<_> = all
            .list
            .into_iter()
            .map(|(contender, tally)| {
                let Tally { rating: exact, points, model, provider, record } = tally;
                let provisional = record.played() < PROVISIONAL;
                let line = Line { contender: Arc::clone(&contender), points };
                (Row { contender, model, provider, rating: rounded(exact), record, provisional }, line, exact)
            })
            .collect();
        // One lucky win isn't worth more than forty rounds.
        all.sort_by(|(a, ..), (b, ..)| {
            a.provisional
                .cmp(&b.provisional)
                .then(b.rating.cmp(&a.rating))
                .then(b.record.played().cmp(&a.record.played()))
                .then(a.contender.cmp(&b.contender))
        });
        let mut replay = Self { rounds, ..Self::default() };
        for (row, line, exact) in all {
            replay.rows.push(row);
            replay.lines.push(line);
            replay.exact.push(exact);
        }
        replay
    }

    fn at(&self, contender: &str) -> Option<usize> {
        self.rows.iter().position(|row| *row.contender == *contender)
    }

    pub fn row(&self, contender: &str) -> Option<&Row> {
        self.rows.get(self.at(contender)?)
    }

    /// What somebody was rated after so many of the rounds.
    pub fn rating_after(&self, contender: &str, rounds: usize) -> i32 {
        let line = self.at(contender).map(|at| &self.lines[at]);
        line.and_then(|line| line.points.get(rounds)).map_or(START, |point| point.rating)
    }

    /// What a verdict on these two would do to them.
    pub fn preview(&self, left: &str, right: &str, verdict: Verdict) -> (Move, Move) {
        let exact = |contender| self.at(contender).map_or(f64::from(START), |at| self.exact[at]);
        let (mine, theirs) = (exact(left), exact(right));
        let change = moves(mine, theirs, verdict);
        let to = |from: f64, change| Move { before: rounded(from), after: rounded(from + change) };
        (to(mine, change.0), to(theirs, change.1))
    }
}
