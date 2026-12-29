//! What everybody has won in tournaments, all of them together.
//!
//! A win gives points, more the later it comes, and a loss takes none away: whoever lost a final got
//! far. That is why this isn't a rating.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::Each;
use super::bracket::{Bracket, Match, Tournament, points};

/// A line of the ladder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rung {
    pub contender: Arc<str>,
    pub points: u32,
    pub wins: u32,
    pub losses: u32,
    /// How many they played in.
    pub tournaments: u32,
    /// The ones they won, by id, the first one first.
    pub titles: Vec<Arc<str>>,
    /// What they last ran on, for when they aren't in the pool any more.
    pub model: Arc<str>,
    pub provider: Arc<str>,
    /// The latest stage they won a match in.
    pub furthest: Option<usize>,
    pub first_win: Option<i64>,
    /// Where the points came from: the tournament, how many, and with how many wins.
    pub from: Vec<(Arc<str>, u32, u32)>,
    seen: Option<i64>,
}

/// Everybody in the pool and everybody who ever played, the best first.
pub fn ladder(tournaments: &[Tournament], pool: &[Arc<str>]) -> Vec<Rung> {
    let mut rungs: Each<Rung> = Each::default();
    for contender in pool {
        rungs.index(contender);
    }
    let brackets: Vec<_> = tournaments.iter().map(|tournament| (tournament, Bracket::of(tournament))).collect();
    // Only what has a place in a bracket counts.
    let played =
        |bracket: &Bracket<'_>| -> Vec<Match> { bracket.slots().filter_map(|slot| slot.played.cloned()).collect() };
    let mut all = Vec::new();
    for (tournament, bracket) in &brackets {
        for entrant in tournament.entrants.iter().collect::<HashSet<_>>() {
            rungs.of(entrant).tournaments += 1;
        }
        if let Some(champion) = bracket.champion() {
            rungs.of(champion).titles.push(Arc::clone(&tournament.id));
        }
        for one in played(bracket) {
            let worth = points(one.stage);
            let winner = rungs.of(&one.winner().contender);
            winner.points += worth;
            winner.wins += 1;
            winner.furthest = winner.furthest.max(Some(one.stage));
            winner.first_win = Some(winner.first_win.map_or(one.created, |first| first.min(one.created)));
            match winner.from.iter_mut().find(|(id, ..)| *id == tournament.id) {
                Some((_, points, wins)) => (*points, *wins) = (*points + worth, *wins + 1),
                None => winner.from.push((Arc::clone(&tournament.id), worth, 1)),
            }
            rungs.of(&one.loser().contender).losses += 1;
            for side in [one.winner(), one.loser()] {
                let rung = rungs.of(&side.contender);
                if rung.seen.is_none_or(|seen| one.created >= seen) {
                    (rung.model, rung.provider) = (Arc::clone(&side.model), Arc::clone(&side.provider));
                    rung.seen = Some(one.created);
                }
            }
            all.push((Arc::clone(&one.winner().contender), Arc::clone(&one.loser().contender)));
        }
    }
    let list = rungs.list.into_iter().map(|(contender, rung)| Rung { contender, ..rung });
    let mut list: Vec<Rung> = list.collect();
    list.sort_by_key(|rung| Reverse(rung.points));
    // Among those with as many points, whoever beat the others stands higher, and then whoever won first.
    for tied in list.chunk_by_mut(|a, b| a.points == b.points) {
        let group: HashSet<&Arc<str>> = tied.iter().map(|rung| &rung.contender).collect();
        let mut beat: HashMap<Arc<str>, u32> = HashMap::new();
        for (winner, _) in all.iter().filter(|(winner, loser)| group.contains(winner) && group.contains(loser)) {
            *beat.entry(Arc::clone(winner)).or_default() += 1;
        }
        tied.sort_by(|a, b| {
            let beat = |rung: &Rung| beat.get(&rung.contender).copied().unwrap_or_default();
            let first = |rung: &Rung| rung.first_win.unwrap_or(i64::MAX);
            beat(b).cmp(&beat(a)).then(first(a).cmp(&first(b))).then(a.contender.cmp(&b.contender))
        });
    }
    list
}
