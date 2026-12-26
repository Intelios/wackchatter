//! The Arena: models answer the same line, and somebody who doesn't know which wrote what picks the reply
//! they would keep.
//!
//! What nobody may know yet isn't in here at all, so whoever draws it can't give it away.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use wackchatter_library::ArenaSettings;
use wackchatter_story::arena::bracket::Tournament;
use wackchatter_story::arena::figures::{Best, Lately, Length, Spend, Upset, Votes};
use wackchatter_story::arena::intervals::Interval;
use wackchatter_story::arena::ladder::Rung;
use wackchatter_story::arena::ratings::{Move, Replay};
use wackchatter_story::arena::{Mark, Record, Round, Verdict};

use crate::pieces::{Pieces, cut_arriving, marked};

/// What there is to see of it, for as long as somebody is there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arena {
    pub settings: Arc<ArenaSettings>,
    /// Everybody in the pool, in its order, and then whoever isn't in it any more and has played.
    pub everybody: Arc<[Entrant]>,
    pub who: Arc<HashMap<Arc<str>, Who>>,
    /// The cards rounds are drawn from, by name.
    pub cards: Arc<[Arc<str>]>,
    /// The preset replies are written with, by its name.
    pub preset: Option<Arc<str>>,
    /// How many rounds there are, whatever the board shows of them.
    pub rounds: usize,
    pub board: Arc<Board>,
    pub sitting: Option<Arc<Sitting>>,
    /// One model that is in the pool through two connections, and nobody has said anything about.
    pub twins: Option<(Arc<str>, Arc<str>)>,
    /// A round somebody looks at again.
    pub reads: Option<Arc<Reread>>,
    pub blind: Blind,
    /// What was compared with its names showing, the last one last.
    pub bench: Arc<[Arc<Bout>]>,
    /// Why nothing can be compared at all.
    pub blocked: Option<Blocked>,
    pub cups: Cups,
    /// What went wrong the last time something was compared, by where that was.
    pub trouble: Option<(Ring, Arc<str>)>,
    /// Something is being written.
    pub busy: bool,
}

impl Arena {
    /// What somebody is called, whether they are in the pool or not.
    pub fn name(&self, contender: &str) -> &str {
        self.who.get(contender).map_or("Removed model", |who| &who.name)
    }

    /// The number of their colour.
    pub fn colour(&self, contender: &str) -> usize {
        self.who.get(contender).map_or(0, |who| who.colour)
    }

    pub fn pool(&self) -> impl Iterator<Item = &Entrant> {
        self.everybody.iter().filter(|entrant| entrant.in_pool)
    }

    /// Whoever can be drawn for a round.
    pub fn drawn(&self) -> impl Iterator<Item = &Entrant> {
        self.pool().filter(|entrant| entrant.drawn && entrant.can_play() && entrant.counts_as.is_none())
    }
}

/// How somebody is told apart from the others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Who {
    pub name: Arc<str>,
    pub colour: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entrant {
    pub id: Arc<str>,
    /// The id of the model, or nothing when none is picked.
    pub model: Arc<str>,
    pub in_pool: bool,
    /// Whether they are switched on.
    pub drawn: bool,
    /// Why they can't play, in a few words.
    pub blocked: Option<&'static str>,
    /// Whose rounds theirs count as.
    pub counts_as: Option<Arc<str>>,
    /// Their rating, and whether it is still settling. `None` before their first round.
    pub rating: Option<(i32, bool)>,
}

impl Entrant {
    pub fn can_play(&self) -> bool {
        self.blocked.is_none()
    }
}

/// The leaderboard, and everything the rounds say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    /// The card it is only about.
    pub only: Option<Arc<str>>,
    /// The cards that were played with, the one with the most rounds first.
    pub faces: Vec<Arc<str>>,
    /// The best first, and whoever has no rounds last.
    pub lines: Vec<Line>,
    /// Whether it is known yet how sure the ratings are.
    pub sure: bool,
    pub replay: Arc<Replay>,
    /// Everybody whose rating has settled, the best first.
    pub settled: Vec<Arc<str>>,
    /// How the first nine of them did against each other.
    pub meetings: Vec<Vec<Record>>,
    pub best: Vec<Best>,
    pub lengths: Vec<Length>,
    pub votes: Votes,
    pub upsets: Vec<Upset>,
}

impl Board {
    /// The place of a round, counted from one.
    pub fn number(&self, round: &str) -> Option<usize> {
        self.replay.rounds.iter().position(|other| *other.id == *round).map(|at| at + 1)
    }
}

/// Somebody on the board.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub contender: Arc<str>,
    pub rating: i32,
    pub record: Record,
    pub provisional: bool,
    /// They aren't in the pool any more.
    pub gone: bool,
    /// Their rating since they joined, thinned out. Nothing before it can be called a line.
    pub trend: Vec<i32>,
    /// What the same rounds could just as well have come to.
    pub range: Option<Interval>,
    /// How their last ten went, the oldest first.
    pub form: Vec<Mark>,
    /// What this sitting did to them.
    pub change: i32,
}

/// The rounds somebody is in the middle of.
#[derive(Clone, Debug, PartialEq)]
pub struct Sitting {
    pub lately: Lately,
    pub spend: Spend,
}

/// A round somebody looks at again.
#[derive(Clone, Debug, PartialEq)]
pub struct Reread {
    pub round: Arc<Round>,
    /// The line as it was said.
    pub cue: Arc<str>,
    pub sides: [Pieces; 2],
}

/// Which of the three places something is compared in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ring {
    #[default]
    Blind,
    Bench,
    Cup,
}

/// Why something can't begin, and where that can be changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub why: Arc<str>,
    pub fix: Option<Fix>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fix {
    Pool,
    Cards,
    Cues,
    /// There are some, and all of them are off.
    CueOff,
}

/// The blind rounds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blind {
    pub bout: Option<Arc<Bout>>,
    pub blocked: Option<Blocked>,
    /// What was picked, which is when it is known who wrote what.
    pub verdict: Option<Verdict>,
    /// What that did to the two. Nothing when both count as one.
    pub moves: Option<[Move; 2]>,
    /// What was picked since somebody came in.
    pub visit: Arc<[Verdict]>,
}

/// Replies to the same line.
#[derive(Clone, Debug, PartialEq)]
pub struct Bout {
    pub id: Arc<str>,
    pub card: Arc<str>,
    /// The line, with the names filled in.
    pub cue: Arc<str>,
    pub sides: Vec<Arc<Reply>>,
}

impl Bout {
    /// Nothing more comes of it by itself.
    pub fn is_settled(&self) -> bool {
        !self.sides.iter().any(|side| side.state.is_going_on())
    }

    /// Whether there is something to choose from.
    pub fn can_be_judged(&self) -> bool {
        self.sides.iter().all(|side| side.state == Progress::Done)
    }
}

/// One of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub state: Progress,
    pub pieces: Pieces,
    /// A number for each piece, which stays while the piece does.
    pub marks: Arc<[u64]>,
    /// Who wrote it, once that may be known.
    pub by: Option<By>,
}

impl Reply {
    /// Has it say this much so far, as one does that is being written.
    pub fn arrive(&mut self, so_far: &str) {
        let pieces = cut_arriving(so_far);
        self.marks = marked(Some((&self.pieces, &self.marks)), &pieces, true);
        self.pieces = pieces;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct By {
    pub contender: Arc<str>,
    pub model: Arc<str>,
    pub words: usize,
    pub took: Option<Duration>,
    pub dollars: Option<f64>,
    /// Why there is no reply. An error names the model more often than not.
    pub why: Option<Arc<str>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Progress {
    #[default]
    Waiting,
    Writing,
    Done,
    Failed,
    Stopped,
}

impl Progress {
    pub fn is_going_on(self) -> bool {
        matches!(self, Self::Waiting | Self::Writing)
    }
}

/// The tournaments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cups {
    /// The last one first.
    pub list: Arc<[Arc<Cup>]>,
    /// Everybody with points, the best first.
    pub ladder: Arc<[Rung]>,
    /// Why there can't be another.
    pub blocked: Option<Arc<str>>,
    /// The match that is being played.
    pub fight: Option<Arc<Fight>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cup {
    pub tournament: Arc<Tournament>,
    /// The matches that could be played now, by stage and place, or why they can't.
    pub open: Vec<(usize, usize, Option<Arc<str>>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fight {
    pub cup: Arc<str>,
    pub stage: usize,
    pub place: usize,
    /// It was a tie, or both were bad. Now one of them has to win.
    pub again: bool,
    pub bout: Arc<Bout>,
    pub verdict: Option<Verdict>,
}
