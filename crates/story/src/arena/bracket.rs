//! A tournament.
//!
//! What is written down is the plan, and each match once it is over. Who goes on to where follows from
//! the matches, so a place in the bracket can't disagree with the match that earned it.

use std::sync::Arc;

use super::Side;
use crate::random::Dice;

/// How many can play in one. Only these come out even.
pub const SIZES: [usize; 3] = [4, 8, 16];

/// What a stage is played with. Everybody in it answers the same line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    /// The card's file name.
    pub card: Arc<str>,
    pub cue: Arc<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tournament {
    pub id: Arc<str>,
    pub created: i64,
    pub name: String,
    /// Somebody gave it up. What was played in it still counts, and it can go on.
    pub abandoned: bool,
    /// One of [`SIZES`].
    pub size: usize,
    /// In the order of the bracket.
    pub entrants: Vec<Arc<str>>,
    /// The final comes last.
    pub stages: Vec<Stage>,
    /// The first one played first.
    pub matches: Vec<Match>,
}

/// A match that is over. Somebody always won: where nobody did, it was played again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub id: Arc<str>,
    pub created: i64,
    pub stage: usize,
    pub place: usize,
    /// What it was really played with. Neither of the two has [`Side::usage`].
    pub card: Arc<str>,
    pub cue: Arc<str>,
    pub left: Side,
    pub right: Side,
    /// The one on the left won.
    pub left_won: bool,
    /// It took a second go.
    pub again: bool,
}

impl Match {
    pub fn winner(&self) -> &Side {
        if self.left_won { &self.left } else { &self.right }
    }

    pub fn loser(&self) -> &Side {
        if self.left_won { &self.right } else { &self.left }
    }
}

/// How many stages there are.
pub fn stages(size: usize) -> usize {
    size.max(2).ilog2() as usize
}

/// How many matches one of them has.
pub fn matches_in(size: usize, stage: usize) -> usize {
    size >> (stage + 1)
}

/// What a win is worth: twice as much with every stage.
pub fn points(stage: usize) -> u32 {
    1 << stage
}

pub fn stage_name(size: usize, stage: usize) -> String {
    match size >> stage {
        2 => "Final".into(),
        4 => "Semi-finals".into(),
        8 => "Quarter-finals".into(),
        left => format!("Round of {left}"),
    }
}

/// Shuffles them into the order of the bracket. Somebody picks who plays, and this who meets whom.
pub fn shuffle(entrants: &mut [Arc<str>], seed: &str) {
    let mut dice = Dice::new(seed);
    for at in (1..entrants.len()).rev() {
        entrants.swap(at, dice.index(at + 1));
    }
}

/// A place in the bracket.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot<'a> {
    pub stage: usize,
    pub place: usize,
    /// Nobody, until the match before it is over.
    pub left: Option<&'a Arc<str>>,
    pub right: Option<&'a Arc<str>>,
    /// The match, once it was played.
    pub played: Option<&'a Match>,
}

impl<'a> Slot<'a> {
    pub fn winner(&self) -> Option<&'a Arc<str>> {
        self.played.map(|played| &played.winner().contender)
    }

    /// The two, if they can meet now.
    pub fn ready(&self) -> Option<(&'a Arc<str>, &'a Arc<str>)> {
        if self.played.is_some() { None } else { self.left.zip(self.right) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bracket<'a> {
    pub stages: Vec<Vec<Slot<'a>>>,
}

impl<'a> Bracket<'a> {
    pub fn of(tournament: &'a Tournament) -> Self {
        let mut all: Vec<Vec<Slot<'a>>> = Vec::new();
        for stage in 0..stages(tournament.size) {
            let slot = |place: usize| {
                let who = |at: usize| match all.last() {
                    None => tournament.entrants.get(at),
                    Some(before) => before.get(at).and_then(Slot::winner),
                };
                let played = tournament.matches.iter().rev().find(|one| (one.stage, one.place) == (stage, place));
                Slot { stage, place, left: who(place * 2), right: who(place * 2 + 1), played }
            };
            let row = (0..matches_in(tournament.size, stage)).map(slot).collect();
            all.push(row);
        }
        Self { stages: all }
    }

    pub fn slots(&self) -> impl Iterator<Item = &Slot<'a>> {
        self.stages.iter().flatten()
    }

    pub fn slot(&self, stage: usize, place: usize) -> Option<&Slot<'a>> {
        self.stages.get(stage)?.get(place)
    }

    pub fn champion(&self) -> Option<&'a Arc<str>> {
        self.stages.last()?.first()?.winner()
    }

    /// The first match that can be played.
    pub fn next(&self) -> Option<&Slot<'a>> {
        self.slots().find(|slot| slot.ready().is_some())
    }

    /// How many were played, and of how many.
    pub fn progress(&self) -> (usize, usize) {
        (self.slots().filter(|slot| slot.played.is_some()).count(), self.slots().count())
    }
}
