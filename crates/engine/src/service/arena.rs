//! What becomes of the Arena: who plays in it, what the rounds have to say, and the tournaments.
//!
//! The rounds are read when somebody comes in. Everything the board shows is worked out from them again
//! whenever one is added, and how sure the ratings are on another thread, because that takes longest.

mod bouts;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use wackchatter_library::{self as library, ArenaSettings, Connection, Contender, Cue, Pick};
use wackchatter_story::arena::bracket::{Bracket, Stage, Tournament, shuffle};
use wackchatter_story::arena::figures::{self, Lately, Matchups, Votes, best_per_card, form, lately, lengths, upsets};
use wackchatter_story::arena::intervals::{Interval, intervals};
use wackchatter_story::arena::ladder::ladder;
use wackchatter_story::arena::merges::Merges;
use wackchatter_story::arena::ratings::{Replay, Row};
use wackchatter_story::arena::series::colours;
use wackchatter_story::arena::{Round, Verdict, in_order};
use wackchatter_story::js;
use wackchatter_story::random::Random;

use self::bouts::Bouts;
use super::{Service, Step, now};
use crate::arena::{Arena, Blind, Blocked, Board, Cup, Cups, Entrant, Fix, Line, Reread, Ring, Sitting, Who};
use crate::models::{Price, known_as};
use crate::people::Person;

/// How many points a trend is drawn with, more or less.
const TREND: usize = 60;
/// How many of them are held against each other.
const MEET: usize = 9;

/// What can be done in the Arena. Contenders, cues and tournaments go by their ids.
#[derive(Clone, Debug, PartialEq)]
pub enum Play {
    /// Somebody comes in, or goes. What is being written goes on.
    Look(bool),
    /// Have the board be about this card alone.
    Only(Option<Arc<str>>),
    /// Look at a round again.
    Reread(Option<Arc<str>>),
    /// Put a model into the pool.
    Add(Pick),
    Draw {
        contender: Arc<str>,
        on: bool,
    },
    /// Take somebody out of the pool. Their rounds stay.
    Leave(Arc<str>),
    /// Take them out, and every round they played.
    Erase(Arc<str>),
    /// Have the rounds of one count as another's.
    Merge {
        from: Arc<str>,
        to: Arc<str>,
    },
    Split(Arc<str>),
    /// These two may look alike, and aren't.
    KeepApart(Arc<str>, Arc<str>),
    /// Have rounds played with this card, or not.
    Card {
        card: Arc<str>,
        on: bool,
    },
    /// Forget the cards that aren't in the library any more.
    Tidy,
    /// Have somebody say this, which is a new cue if there is none with this id.
    Say {
        cue: Arc<str>,
        text: String,
    },
    Use {
        cue: Arc<str>,
        on: bool,
    },
    Drop(Arc<str>),
    Preset(String),
    Persona(Option<String>),
    /// Whether both replies of a blind round are held back until they are there.
    Hold(bool),
    /// Erase every round.
    Clear,
    /// Draw the next blind round.
    Round,
    /// Say which was the better one, of a blind round or of a match.
    Vote(Ring, Verdict),
    /// Have these answer a line, with their names showing.
    Compare {
        card: Arc<str>,
        cue: String,
        who: Vec<Arc<str>>,
    },
    /// Have one of them written again.
    Again {
        ring: Ring,
        bout: Arc<str>,
        side: usize,
    },
    Stop,
    /// Draw up a tournament. Whoever plays whom is up to chance.
    Found {
        name: String,
        entrants: Vec<Arc<str>>,
        stages: Vec<(Arc<str>, String)>,
    },
    Rename {
        cup: Arc<str>,
        name: String,
    },
    /// Give a tournament up, or go on with it.
    Halt {
        cup: Arc<str>,
        halt: bool,
    },
    Delete(Arc<str>),
    Fight {
        cup: Arc<str>,
        stage: usize,
        place: usize,
    },
    /// Go back from a match to its tournament.
    Back,
}

/// How sure everybody's rating is.
pub(super) type Ranges = Vec<(Arc<str>, Interval)>;

/// What a million tokens cost, read and written, by connection and model. Nothing where nobody knows.
struct Prices(HashMap<(String, String), (f64, f64)>);

impl Prices {
    fn of(&self, connection: &str, model: &str) -> Option<(f64, f64)> {
        self.0.get(&(connection.to_owned(), model.to_owned())).copied()
    }
}

/// What this thread knows of the Arena.
#[derive(Default)]
pub(super) struct Floor {
    looks: bool,
    only: Option<Arc<str>>,
    reads: Option<Arc<Reread>>,
    /// In the order they were played.
    rounds: Vec<Arc<Round>>,
    cups: Vec<Tournament>,
    /// Counted up whenever either is another.
    turn: u64,
    /// Something is another than what is shown.
    pub stale: bool,
    /// What the rounds came to, and what that was worked out from.
    played: Option<(Basis, Played)>,
    /// How sure the ratings are, of which rounds that is, and whether somebody is working it out.
    ranges: (u64, Option<Ranges>),
    /// What models are called that nobody has in the pool.
    known: HashMap<Arc<str>, Arc<str>>,
    /// Everything but what is being written, as it was last shown.
    shown: Arena,
    bouts: Bouts,
}

/// What the board is worked out from.
#[derive(Clone, Debug, PartialEq)]
struct Basis {
    turn: u64,
    only: Option<Arc<str>>,
    pool: Vec<Arc<str>>,
    merged: Vec<(String, String)>,
}

struct Played {
    merges: Merges,
    /// All rounds as they count, whatever the board is about.
    rounds: Vec<Arc<Round>>,
    all: Arc<Replay>,
    lately: Option<Lately>,
    board: Arc<Board>,
}

impl Floor {
    fn changed(&mut self) {
        self.turn += 1;
        self.stale = true;
    }

    /// Whatever goes on is in a library that is closed.
    pub fn put_away(&mut self) {
        *self = Self { looks: self.looks, turn: self.turn, stale: true, ..Self::default() };
    }

    /// Reads what was played.
    fn read(&mut self, chats: &mut library::Chats) -> library::Result<()> {
        let arena = chats.arena()?;
        (self.rounds, self.cups) = (in_order(&arena.rounds()?), arena.tournaments()?);
        self.changed();
        Ok(())
    }

    fn cup(&self, id: &str) -> Option<&Tournament> {
        self.cups.iter().find(|cup| *cup.id == *id)
    }
}

/// Why a contender can't play, in a few words, or the connection it plays on.
fn connection<'c>(contender: &Contender, all: &'c [Connection]) -> Result<&'c Connection, &'static str> {
    let pick = contender.pick.as_ref().ok_or("No model is picked")?;
    let on = all.iter().find(|one| one.id == pick.connection).ok_or("Its connection was deleted")?;
    if on.address.is_empty() { Err("Its connection has no address") } else { Ok(on) }
}

/// What two providers would both call a model.
fn bare(model: &str) -> String {
    let name = model.rsplit('/').next().unwrap_or(model).to_lowercase();
    name.split([':', '@']).next().unwrap_or_default().to_owned()
}

/// Two in the pool that look like one model through two connections.
fn twins(settings: &ArenaSettings) -> Option<(Arc<str>, Arc<str>)> {
    let merged = |id: &str| settings.merged.iter().any(|(from, _)| from == id);
    let roots: Vec<(&str, &Pick)> = settings
        .contenders
        .iter()
        .filter(|one| !merged(&one.id))
        .filter_map(|one| Some((&*one.id, one.pick.as_ref()?)))
        .collect();
    let apart = |a: &str, b: &str| settings.apart.iter().any(|(x, y)| (&**x, &**y) == (a, b) || (&**x, &**y) == (b, a));
    roots.iter().enumerate().find_map(|(at, (a, mine))| {
        let same = |(b, theirs): &&(&str, &Pick)| {
            mine.connection != theirs.connection && bare(&mine.model) == bare(&theirs.model) && !apart(a, b)
        };
        roots[at + 1..].iter().find(same).map(|(b, _)| ((*a).into(), (*b).into()))
    })
}

/// A rating since its first round, with no more points than a small picture has room for.
fn trend(replay: &Replay, contender: &str) -> Vec<i32> {
    let first = replay.rounds.iter().position(|round| round.mark(contender).is_some());
    let line = replay.lines.iter().find(|line| *line.contender == *contender);
    let (Some(first), Some(line)) = (first, line) else { return Vec::new() };
    let points = &line.points[first..];
    let step = (points.len() / TREND).max(1);
    let kept = points.iter().enumerate().filter(|(at, _)| at % step == 0 || at + 1 == points.len());
    if points.len() < 3 { Vec::new() } else { kept.map(|(_, point)| point.rating).collect() }
}

impl Played {
    fn new(basis: &Basis, rounds: &[Arc<Round>], now: i64) -> Self {
        let merges = Merges::new(basis.merged.iter().map(|(from, to)| (&**from, &**to)));
        let (rounds, _) = merges.view(rounds);
        // Whoever counts as somebody else has no line of their own.
        let pool: Vec<_> = basis.pool.iter().filter(|id| merges.is_own(id)).cloned().collect();
        let all = Arc::new(Replay::new(&rounds, &pool));
        let lately = lately(&all, now);
        let replay = match &basis.only {
            None => Arc::clone(&all),
            Some(card) => Arc::new(Replay::new(&figures::with_card(&rounds, Some(card)), &pool)),
        };
        let line = |row: &Row| {
            let gone = !pool.contains(&row.contender);
            let sat = lately.iter().flat_map(|lately| &lately.everybody).find(|sat| sat.contender == row.contender);
            Line {
                contender: Arc::clone(&row.contender),
                rating: row.rating,
                record: row.record,
                provisional: row.provisional,
                gone,
                trend: trend(&replay, &row.contender),
                range: None,
                form: form(&replay.rounds, &row.contender, 10),
                change: sat.map_or(0, |sat| sat.change),
            }
        };
        let listed =
            replay.rows.iter().map(line).filter(|line| !line.gone || line.record.played() + line.record.rejected > 0);
        let (played, waiting): (Vec<Line>, Vec<Line>) = listed.partition(|line| line.record.played() > 0);
        let settled: Vec<Arc<str>> =
            played.iter().filter(|line| !line.provisional).map(|line| Arc::clone(&line.contender)).collect();
        let against = Matchups::of(&replay.rounds);
        let first = &settled[..settled.len().min(MEET)];
        let meet = |one: &Arc<str>| first.iter().map(|other| against.between(one, other)).collect();
        let mut faces: Vec<(Arc<str>, usize)> = Vec::new();
        for round in &rounds {
            match faces.iter_mut().find(|(card, _)| *card == round.card) {
                Some((_, count)) => *count += 1,
                None => faces.push((Arc::clone(&round.card), 1)),
            }
        }
        faces.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let board = Board {
            only: basis.only.clone(),
            faces: faces.into_iter().map(|(card, _)| card).collect(),
            lines: played.into_iter().chain(waiting).collect(),
            sure: false,
            meetings: first.iter().map(meet).collect(),
            best: best_per_card(&replay.rounds),
            lengths: lengths(&replay.rounds),
            votes: Votes::of(&replay.rounds),
            upsets: upsets(&replay, 3, 0),
            settled,
            replay,
        };
        Self { merges, rounds, all, lately, board: Arc::new(board) }
    }
}

impl Service {
    pub(super) fn play(&mut self, play: Play) -> library::Result<()> {
        match play {
            Play::Look(looks) => {
                self.floor.looks = looks;
                if !looks {
                    (self.floor.rounds, self.floor.cups) = (Vec::new(), Vec::new());
                    (self.floor.only, self.floor.reads, self.floor.played) = (None, None, None);
                } else if let Some(stock) = &mut self.stock {
                    self.floor.read(&mut stock.chats)?;
                    self.come_in();
                }
            }
            Play::Only(card) => self.floor.only = card,
            Play::Reread(round) => self.floor.reads = round.and_then(|round| self.reread(&round)),
            Play::Add(pick) => self.arrange_arena(|arena| {
                match arena.contenders.iter_mut().find(|one| one.pick.as_ref() == Some(&pick)) {
                    Some(there) => there.drawn = true,
                    None => arena.contenders.push(Contender {
                        id: Random::new().uuid(),
                        name: String::new(),
                        pick: Some(pick),
                        drawn: true,
                    }),
                }
            }),
            Play::Draw { contender, on } => self.arrange_arena(|arena| {
                arena.contenders.iter_mut().filter(|one| *one.id == *contender).for_each(|one| one.drawn = on);
            }),
            Play::Leave(contender) => {
                self.arrange_arena(|arena| arena.contenders.retain(|one| *one.id != *contender));
            }
            Play::Erase(contender) => {
                // A link that led to them would lead to nobody, and whoever counts as them is called
                // nothing any more.
                self.arrange_arena(|arena| {
                    arena.contenders.retain(|one| *one.id != *contender);
                    arena.merged.retain(|(from, to)| **from != *contender && **to != *contender);
                });
                if let Some(stock) = &mut self.stock {
                    stock.chats.arena()?.remove_contender(&contender)?;
                    self.floor.read(&mut stock.chats)?;
                }
            }
            Play::Merge { from, to } => self.arrange_arena(|arena| {
                arena.merged.retain(|(other, _)| **other != *from);
                arena.merged.push((from.to_string(), to.to_string()));
            }),
            Play::Split(from) => self.arrange_arena(|arena| arena.merged.retain(|(other, _)| **other != *from)),
            Play::KeepApart(a, b) => self.arrange_arena(|arena| arena.apart.push((a.to_string(), b.to_string()))),
            Play::Card { card, on } => {
                let all: Vec<String> = self.everybodys_cards().iter().map(ToString::to_string).collect();
                self.arrange_arena(|arena| {
                    // None at all means everybody, so the first one to leave names all the others.
                    if arena.cards.is_empty() {
                        arena.cards = all;
                    }
                    arena.cards.retain(|other| **other != *card);
                    if on {
                        arena.cards.push(card.to_string());
                    }
                });
            }
            Play::Tidy => {
                let all = self.everybodys_cards();
                self.arrange_arena(|arena| arena.cards.retain(|card| all.iter().any(|other| **other == **card)));
            }
            Play::Say { cue, text } => {
                self.arrange_arena(|arena| match arena.cues.iter_mut().find(|other| *other.id == *cue) {
                    Some(there) => there.text = text,
                    None => arena.cues.push(Cue { id: cue.to_string(), text, on: true }),
                });
            }
            Play::Use { cue, on } => self.arrange_arena(|arena| {
                arena.cues.iter_mut().filter(|other| *other.id == *cue).for_each(|other| other.on = on);
            }),
            Play::Drop(cue) => self.arrange_arena(|arena| arena.cues.retain(|other| *other.id != *cue)),
            Play::Preset(id) => self.arrange_arena(|arena| arena.preset = Some(id)),
            Play::Persona(id) => self.arrange_arena(|arena| arena.persona = id),
            Play::Hold(holds) => {
                self.arrange_arena(|arena| arena.holds = holds);
                self.hold_back();
            }
            Play::Clear => {
                if let Some(stock) = &mut self.stock {
                    stock.chats.arena()?.clear_rounds()?;
                    self.floor.read(&mut stock.chats)?;
                }
            }
            Play::Round => self.next_round(),
            Play::Vote(Ring::Cup, verdict) => self.decide(verdict),
            Play::Vote(_, verdict) => self.vote(verdict),
            Play::Compare { card, cue, who } => self.compare(&card, &cue, &who),
            Play::Again { ring, bout, side } => self.write_again(ring, &bout, side),
            Play::Stop => self.stop_bouts(|_| true),
            Play::Found { name, mut entrants, stages } => {
                let mut random = Random::new();
                shuffle(&mut entrants, &random.uuid());
                let cup = Tournament {
                    id: random.uuid().into(),
                    created: now(),
                    name,
                    abandoned: false,
                    size: entrants.len(),
                    entrants,
                    stages: stages.into_iter().map(|(card, cue)| Stage { card, cue: cue.into() }).collect(),
                    matches: Vec::new(),
                };
                self.change_cups(|arena| arena.add_tournament(&cup))?;
            }
            Play::Rename { cup, name } => {
                let halted = self.floor.cup(&cup).is_some_and(|cup| cup.abandoned);
                self.change_cups(|arena| arena.set_tournament(&cup, &name, halted))?;
            }
            Play::Halt { cup, halt } => {
                let name = self.floor.cup(&cup).map(|cup| cup.name.clone()).unwrap_or_default();
                self.change_cups(|arena| arena.set_tournament(&cup, &name, halt))?;
            }
            Play::Delete(cup) => {
                self.leave_match(Some(&cup));
                self.change_cups(|arena| arena.remove_tournament(&cup))?;
            }
            Play::Fight { cup, stage, place } => self.fight(&cup, stage, place),
            Play::Back => self.leave_match(None),
        }
        self.floor.stale = true;
        Ok(())
    }

    fn arrange_arena(&mut self, change: impl FnOnce(&mut ArenaSettings)) {
        let Some(stock) = &mut self.stock else { return };
        let mut arena = stock.shelf.settings.arena();
        change(&mut arena);
        if stock.shelf.settings.set_arena(&arena) {
            stock.settled = false;
            self.later();
        }
    }

    fn change_cups(
        &mut self,
        change: impl FnOnce(&mut library::Arena<'_>) -> library::Result<()>,
    ) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        change(&mut stock.chats.arena()?)?;
        self.floor.read(&mut stock.chats)
    }

    /// A card is called something else now, also in rounds that were played with it, or it is gone.
    pub(super) fn arena_moved(&mut self, from: &str, to: Option<&str>) -> library::Result<()> {
        if self.floor.only.as_deref() == Some(from) {
            self.floor.only = to.map(Into::into);
        }
        if let Some(to) = to {
            self.floor.bouts.follow_card(from, to);
        }
        match &mut self.stock {
            Some(stock) if self.floor.looks => self.floor.read(&mut stock.chats),
            _ => Ok(()),
        }
    }

    fn everybodys_cards(&self) -> Vec<Arc<str>> {
        let people = self.stock.iter().flat_map(|stock| stock.people.iter());
        people.map(|person: &Arc<Person>| Arc::clone(&person.card)).collect()
    }

    /// The cards rounds are drawn from: those that were chosen and are still there, or all of them.
    fn cards_in_play(&self, arena: &ArenaSettings) -> Vec<Arc<str>> {
        let mut all = self.everybodys_cards();
        all.retain(|card| arena.cards.is_empty() || arena.cards.iter().any(|other| **other == **card));
        all
    }

    /// How sure the ratings are, once that was worked out.
    pub(super) fn ranged(&mut self, turn: u64, ranges: Ranges) {
        if self.floor.ranges.0 == turn {
            self.floor.ranges.1 = Some(ranges);
            self.floor.stale = true;
        }
    }

    /// What these cost: models, each on a connection.
    fn prices(&mut self, of: HashSet<(String, String)>) -> Prices {
        let connections = self.stock.as_ref().map(|stock| stock.shelf.settings.connections()).unwrap_or_default();
        let catalog = self.almanac.get();
        let price = |pair: (String, String)| {
            let on = connections.iter().find(|one| one.id == pair.0)?;
            let price = match self.shop.offer(&catalog, on, &pair.1).price {
                Price::Unknown => return None,
                Price::Free => (0.0, 0.0),
                Price::Of { read, written } => (read, written),
            };
            Some((pair, price))
        };
        Prices(of.into_iter().filter_map(price).collect())
    }

    /// Shows the Arena as it is now, if somebody is there and anything is another.
    pub(super) fn show_arena(&mut self) {
        if !std::mem::take(&mut self.floor.stale) {
            return;
        }
        if !self.floor.looks || self.stock.is_none() {
            return self.shared.show(|view| view.arena = None);
        }
        self.work_out();
        self.show_bouts();
    }

    /// Everything there is to see beside what is being written.
    fn work_out(&mut self) {
        let Some(stock) = &self.stock else { return };
        let settings = stock.shelf.settings.arena();
        let connections = stock.shelf.settings.connections();
        let has_preset = stock.shelf.working.is_some();
        let named = |id: &String| self.scales.names.iter().any(|name| name == id);
        let preset =
            settings.preset.clone().filter(named).or_else(|| stock.shelf.working.as_ref().map(|it| it.id.clone()));

        let pool: Vec<Arc<str>> = settings.contenders.iter().map(|one| (*one.id).into()).collect();
        let basis =
            Basis { turn: self.floor.turn, only: self.floor.only.clone(), pool, merged: settings.merged.clone() };
        if self.floor.played.as_ref().is_none_or(|(before, _)| *before != basis) {
            let played = Played::new(&basis, &self.floor.rounds, now());
            self.floor.ranges = (self.floor.ranges.0 + 1, None);
            let (turn, rounds, steps) = (self.floor.ranges.0, Arc::clone(&played.board.replay), self.steps.clone());
            let work = move || _ = steps.send(Step::Ranged(turn, intervals(&rounds.rounds)));
            // Without it the board doesn't say how sure it is.
            let _ = std::thread::Builder::new().name("ranges".into()).spawn(work);
            self.floor.played = Some((basis, played));
        }
        let who = Arc::new(self.names(&settings, &connections));
        let sitting = self.this_sitting();
        let Some((_, played)) = &mut self.floor.played else { return };
        if let Some(ranges) = self.floor.ranges.1.as_ref().filter(|_| !played.board.sure) {
            let board = Arc::make_mut(&mut played.board);
            board.sure = true;
            for line in &mut board.lines {
                line.range = ranges.iter().find(|(id, _)| *id == line.contender).map(|(_, range)| *range);
            }
        }

        let entrant = |one: &Contender| {
            let root = played.merges.of(&one.id);
            let row = played.all.row(root).filter(|row| row.record.played() > 0);
            Entrant {
                id: (*one.id).into(),
                model: one.pick.as_ref().map(|pick| (*pick.model).into()).unwrap_or_default(),
                in_pool: true,
                drawn: one.drawn,
                blocked: connection(one, &connections).err(),
                counts_as: (root != one.id).then(|| root.into()),
                rating: row.map(|row| (row.rating, row.provisional)),
            }
        };
        let mut everybody: Vec<Entrant> = settings.contenders.iter().map(entrant).collect();
        let stays: Vec<&str> = everybody.iter().map(|one| one.counts_as.as_deref().unwrap_or(&one.id)).collect();
        let gone = played
            .all
            .rows
            .iter()
            .filter(|row| !stays.contains(&&*row.contender) && row.record.played() + row.record.rejected > 0);
        let gone: Vec<Entrant> = gone
            .map(|row| Entrant {
                id: Arc::clone(&row.contender),
                model: Arc::clone(&row.model),
                in_pool: false,
                drawn: false,
                blocked: Some("It isn't in the pool"),
                counts_as: None,
                rating: Some((row.rating, row.provisional)),
            })
            .collect();
        everybody.extend(gone);
        let board = Arc::clone(&played.board);
        let cards = self.cards_in_play(&settings);

        let usable = everybody.iter().filter(|one| one.in_pool && one.can_play()).count();
        let drawn = everybody.iter().filter(|one| one.drawn && one.can_play() && one.counts_as.is_none()).count();
        let says = |why: &str, fix| Some(Blocked { why: why.into(), fix });
        let blocked = if !has_preset && preset.is_none() {
            says("No preset is loaded.", None)
        } else if connections.is_empty() {
            says("Add a connection before comparing models.", None)
        } else if usable < 2 {
            says("Add at least two models to the pool that can be used.", Some(Fix::Pool))
        } else {
            None
        };
        let cannot_draw = blocked.clone().or_else(|| {
            if drawn < 2 {
                says("Switch on at least two models in the pool.", Some(Fix::Pool))
            } else if cards.is_empty() {
                says("No characters to draw from.", Some(Fix::Cards))
            } else if settings.cues.is_empty() {
                says("No cues yet. A cue is the line both models answer.", Some(Fix::Cues))
            } else if !settings.cues.iter().any(|cue| cue.on) {
                says("Every cue is switched off.", Some(Fix::CueOff))
            } else {
                None
            }
        });
        let no_cup: Option<Arc<str>> = if let Some(blocked) = &blocked {
            Some(Arc::clone(&blocked.why))
        } else if self.everybodys_cards().is_empty() {
            Some("Add a character first.".into())
        } else if drawn < 4 {
            Some(format!("A tournament needs at least 4 models switched on in the pool. You have {drawn}.").into())
        } else {
            None
        };

        let called = |id: &Arc<str>| who.get(id).map_or("Somebody", |who| &*who.name).to_owned();
        let cannot = |id: &Arc<str>| -> Option<Arc<str>> {
            match everybody.iter().find(|one| one.id == *id && one.in_pool) {
                None => Some(format!("{} isn't in the pool any more.", called(id)).into()),
                Some(one) => one.blocked.map(|why| format!("{} can't play: {}.", called(id), lowered(why)).into()),
            }
        };
        let cup = |cup: &Tournament| {
            let bracket = Bracket::of(cup);
            let ready = bracket.slots().filter_map(|slot| Some((slot.stage, slot.place, slot.ready()?)));
            let open = ready.filter(|_| !cup.abandoned).map(|(stage, place, (left, right))| {
                let why = blocked.as_ref().map(|blocked| Arc::clone(&blocked.why));
                (stage, place, why.or_else(|| cannot(left)).or_else(|| cannot(right)))
            });
            Arc::new(Cup { open: open.collect(), tournament: Arc::new(cup.clone()) })
        };
        let mut list: Vec<Arc<Cup>> = self.floor.cups.iter().map(cup).collect();
        list.sort_by_key(|cup| std::cmp::Reverse(cup.tournament.created));
        let ids: Vec<Arc<str>> = settings.contenders.iter().map(|one| (*one.id).into()).collect();
        let rungs = ladder(&self.floor.cups, &ids).into_iter().filter(|rung| rung.points > 0);

        self.floor.shown = Arena {
            twins: twins(&settings),
            settings: Arc::new(settings),
            everybody: everybody.into(),
            who,
            cards: cards.into(),
            preset: preset.map(Into::into),
            rounds: self.floor.rounds.len(),
            board,
            sitting,
            blocked,
            cups: Cups { list: list.into(), ladder: rungs.collect(), blocked: no_cup, fight: None },
            blind: Blind { blocked: cannot_draw, ..Blind::default() },
            ..Arena::default()
        };
    }

    /// The sitting somebody is in, and what it cost so far.
    fn this_sitting(&mut self) -> Option<Arc<Sitting>> {
        let (_, played) = self.floor.played.as_ref()?;
        let lately = played.lately.clone()?;
        let rounds = played.all.rounds[lately.sitting.from..lately.sitting.to].to_vec();
        let used = rounds.iter().flat_map(|round| round.sides());
        let used = used.filter_map(|side| Some((side.usage.as_ref()?.connection.to_string(), side.model.to_string())));
        let prices = self.prices(used.collect());
        Some(Arc::new(Sitting { spend: figures::spend(&rounds, |on, model| prices.of(on, model)), lately }))
    }

    /// What everybody is called and which colour they have: those in the pool, and whoever ever played.
    fn names(&mut self, settings: &ArenaSettings, connections: &[Connection]) -> HashMap<Arc<str>, Who> {
        let catalog = self.almanac.get();
        let mut names: Vec<(Arc<str>, String)> = Vec::new();
        for one in &settings.contenders {
            let own = js::trim(&one.name);
            let name = match (&one.pick, own.is_empty()) {
                (_, false) => own.to_owned(),
                (None, _) => "Unnamed model".to_owned(),
                (Some(pick), _) => {
                    let nowhere = Connection::default();
                    let on = connections.iter().find(|other| other.id == pick.connection).unwrap_or(&nowhere);
                    let name = self.shop.offer(&catalog, on, &pick.model).name;
                    if *name == *pick.model {
                        pick.model.rsplit('/').next().unwrap_or(&name).to_owned()
                    } else {
                        name.to_string()
                    }
                }
            };
            names.push(((*one.id).into(), name));
        }
        let on = |at: usize| settings.contenders[at].pick.as_ref().map(|pick| &*pick.connection);
        let told_apart: Vec<String> = names
            .iter()
            .enumerate()
            .map(|(at, (_, name))| {
                let same: Vec<usize> = (0..names.len()).filter(|other| names[*other].1 == *name).collect();
                if same.len() < 2 {
                    return name.clone();
                }
                // The same model on two connections says on which it is, and otherwise which one it is.
                let via = connections.iter().find(|one| Some(&*one.id) == on(at)).map(|one| &one.name);
                let alone = same.iter().filter(|other| on(**other) == on(at)).count() < 2;
                match via.filter(|_| alone) {
                    Some(via) => format!("{name} · {via}"),
                    None => format!("{name} · {}", same.iter().position(|other| *other == at).unwrap_or(0) + 1),
                }
            })
            .collect();
        for ((_, name), told) in names.iter_mut().zip(told_apart) {
            *name = told;
        }

        // Whoever isn't there any more goes by the last model they played with.
        let mut ran: HashMap<Arc<str>, Arc<str>> = HashMap::new();
        let matches = self.floor.cups.iter().flat_map(|cup| &cup.matches).flat_map(|one| [&one.left, &one.right]);
        for side in matches.chain(self.floor.rounds.iter().flat_map(|round| round.sides())) {
            if !js::trim(&side.model).is_empty() {
                ran.insert(Arc::clone(&side.contender), Arc::clone(&side.model));
            }
        }
        let known = &mut self.floor.known;
        for (id, model) in ran {
            if !names.iter().any(|(other, _)| *other == id) {
                let name = known.entry(model).or_insert_with_key(|model| known_as(&catalog, model));
                names.push((id, name.to_string()));
            }
        }
        for id in self.floor.cups.iter().flat_map(|cup| &cup.entrants) {
            if !names.iter().any(|(other, _)| other == id) {
                names.push((Arc::clone(id), "Removed model".to_owned()));
            }
        }

        let pool: Vec<&str> = settings.contenders.iter().map(|one| &*one.id).collect();
        let merges = Merges::new(settings.merged.iter().map(|(from, to)| (&**from, &**to)));
        let who = names.into_iter().map(|(id, name)| {
            // Each by themselves: a colour is somebody's own wherever they are seen.
            let colour = colours(&[merges.of(&id)], &pool)[0];
            (id, Who { name: name.into(), colour })
        });
        who.collect()
    }
}

/// The same to go on a sentence with.
fn lowered(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default()
}
