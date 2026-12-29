//! Replies to the same line, from the moment it is said until somebody has chosen.
//!
//! The prompt is put together once and every model gets that one, or they wouldn't have been asked the
//! same thing: chance, lore and the time on the wall are in it. Nothing any of them writes is ever sent.

use std::sync::Arc;
use std::time::Duration;

use wackchatter_library::{Job, Thinks};
use wackchatter_story::arena::bracket::{Bracket, Match};
use wackchatter_story::arena::figures::cost;
use wackchatter_story::arena::pairing::draw;
use wackchatter_story::arena::{Round, Side, Usage, Verdict};
use wackchatter_story::chat::{Chat, Message, Sender, Swipe};
use wackchatter_story::js;
use wackchatter_story::preset::Preset;
use wackchatter_story::prompt::{self, Kind};
use wackchatter_story::random::Random;
use wackchatter_story::regex::{Patterns, Script};
use wackchatter_story::scene::Scene;
use wackcore::Keep;

use super::super::{Service, Step, now};
use super::{Floor, Prices};
use crate::arena::{Bout, By, Fight, Progress, Reply, Reread, Ring};
use crate::cast::{self, Cast, Wanted};
use crate::ledger::Whose;
use crate::model::{Ask, Model};
use crate::pieces::{Pieces, cut_all, cut_arriving, marked};
use crate::reply::{End, Errand, listen};
use crate::session::trials::called;
use wackchatter_story::arena::ratings::Move;

/// The two messages of a scene always go by the same names, or chance would draw other lore for every
/// round with the same card.
const OPENING: &str = "arena-opening";
const CUE: &str = "arena-probe";

/// Everything that is written, or was since the app was started.
#[derive(Default)]
pub(super) struct Bouts {
    blind: Option<Run>,
    /// What was picked in that one, and what that did.
    verdict: Option<(Verdict, Option<[Move; 2]>)>,
    visit: Vec<Verdict>,
    bench: Vec<Run>,
    fight: Option<Bracketed>,
    trouble: Option<(Ring, Arc<str>)>,
}

/// A match, and the replies it is decided by.
struct Bracketed {
    cup: Arc<str>,
    stage: usize,
    place: usize,
    again: bool,
    verdict: Option<Verdict>,
    run: Run,
}

struct Run {
    id: Arc<str>,
    card: Arc<str>,
    cue: Arc<str>,
    /// The same with the names filled in.
    said: Arc<str>,
    preset: Arc<Preset>,
    prompt: Vec<prompt::Message>,
    scene: Scene,
    sides: Vec<Column>,
}

struct Column {
    contender: Arc<str>,
    model: Arc<Model>,
    errand: Option<Errand>,
    state: Progress,
    text: String,
    why: Option<Arc<str>>,
    usage: Option<Usage>,
    pieces: Pieces,
    marks: Arc<[u64]>,
}

/// Whether anybody may see who wrote what, and whether anything is seen before all of it is there.
#[derive(Clone, Copy)]
struct Mask {
    hides: bool,
    holds: bool,
}

const OPENLY: Mask = Mask { hides: false, holds: false };

impl Column {
    fn new(contender: Arc<str>, model: Arc<Model>) -> Self {
        Self {
            contender,
            model,
            errand: None,
            state: Progress::Waiting,
            text: String::new(),
            why: None,
            usage: None,
            pieces: Pieces::default(),
            marks: Arc::default(),
        }
    }

    /// Has it read again, as a chat would show it.
    fn read(&mut self, scene: &Scene, scripts: &[Script], patterns: &mut Patterns) {
        let text = shown(scene, &self.text, scripts, patterns);
        let pieces =
            if self.state.is_going_on() { cut_arriving(&text) } else { cut_all(&[(text.into(), false)]).remove(0) };
        self.marks = marked(Some((&self.pieces, &self.marks)), &pieces, true);
        self.pieces = pieces;
    }

    fn side(&self) -> Side {
        Side {
            contender: Arc::clone(&self.contender),
            model: self.model.id().into(),
            provider: self.model.connection().kind.word().into(),
            text: self.text.as_str().into(),
            usage: self.usage.clone(),
        }
    }
}

/// A reply as a chat shows it: it is the last message, so scripts for old ones leave it alone.
fn shown(scene: &Scene, text: &str, scripts: &[Script], patterns: &mut Patterns) -> String {
    let said = |yours, text: &str| Message::new(CUE, "", yours, Swipe::new(text, ""));
    let shown = scene.show(&[said(true, ""), said(false, text)], scripts, patterns);
    shown.into_iter().next_back().map(|shown| shown.text).unwrap_or_default()
}

impl Run {
    fn is_busy(&self) -> bool {
        self.sides.iter().any(|side| side.state.is_going_on())
    }

    fn can_be_judged(&self) -> bool {
        self.sides.iter().all(|side| side.state == Progress::Done)
    }

    fn at(&self, number: u64) -> Option<usize> {
        self.sides.iter().position(|side| side.errand.as_ref().is_some_and(|errand| errand.number == number))
    }

    fn show(&self, mask: Mask, prices: &Prices) -> Arc<Bout> {
        let held = mask.holds && mask.hides && self.is_busy();
        let sides = self.sides.iter().map(|side| {
            let by = || By {
                contender: Arc::clone(&side.contender),
                model: side.model.id().into(),
                words: js::words(&side.text),
                took: side.usage.as_ref().and_then(|usage| usage.took).map(Duration::from_millis),
                dollars: cost(&side.side(), |on, model| prices.of(on, model)),
                why: side.why.clone(),
            };
            Arc::new(Reply {
                // One that is there already would say that its writer is the quicker one.
                state: if held { Progress::Writing } else { side.state },
                pieces: if held { Pieces::default() } else { Arc::clone(&side.pieces) },
                marks: if held { Arc::default() } else { Arc::clone(&side.marks) },
                by: (!mask.hides).then(by),
            })
        });
        Arc::new(Bout {
            id: Arc::clone(&self.id),
            card: Arc::clone(&self.card),
            cue: Arc::clone(&self.said),
            sides: sides.collect(),
        })
    }
}

impl Bouts {
    /// Every run, by where it is.
    fn all(&mut self) -> impl Iterator<Item = (Ring, &mut Run)> {
        let blind = self.blind.iter_mut().map(|run| (Ring::Blind, run));
        let bench = self.bench.iter_mut().map(|run| (Ring::Bench, run));
        blind.chain(bench).chain(self.fight.iter_mut().map(|fight| (Ring::Cup, &mut fight.run)))
    }

    pub fn follow_card(&mut self, from: &str, to: &str) {
        self.all().filter(|(_, run)| *run.card == *from).for_each(|(_, run)| run.card = to.into());
    }

    fn is_busy(&self, ring: Ring) -> bool {
        match ring {
            Ring::Blind => self.blind.as_ref().is_some_and(Run::is_busy),
            Ring::Bench => self.bench.iter().any(Run::is_busy),
            Ring::Cup => self.fight.as_ref().is_some_and(|fight| fight.run.is_busy()),
        }
    }

    fn fail(&mut self, ring: Ring, why: impl Into<Arc<str>>) {
        self.trouble = Some((ring, why.into()));
    }

    fn cheer_up(&mut self, ring: Ring) {
        self.trouble = self.trouble.take().filter(|(other, _)| *other != ring);
    }
}

impl Service {
    /// Somebody came in. What was decided the last time is over, and what wasn't is still there.
    pub(super) fn come_in(&mut self) {
        let bouts = &mut self.floor.bouts;
        bouts.trouble = None;
        if bouts.blind.is_none() || bouts.verdict.is_some() {
            (bouts.blind, bouts.verdict) = (None, None);
            bouts.visit.clear();
        }
        if bouts.fight.as_ref().is_some_and(|fight| fight.verdict.is_some()) {
            bouts.fight = None;
        }
    }

    /// Puts together what everybody is asked, for these contenders.
    fn set_scene(&mut self, card: &str, cue: &str, who: &[Arc<str>]) -> Result<Run, String> {
        let Some(stock) = &self.stock else { return Err("There is no library open.".into()) };
        let settings = stock.shelf.settings.arena();
        let mut sides = Vec::new();
        for id in who {
            let pick = settings.contenders.iter().find(|one| *one.id == **id).and_then(|one| one.pick.clone());
            let pick = pick.ok_or("One of the models isn't in the pool any more.")?;
            // Thinking as hard as it would in a chat.
            let model = self.model_at(Job::Bench, Some(pick), Some(Thinks::Chat))?;
            sides.push(Column::new(Arc::clone(id), model));
        }
        let first = sides.first().filter(|_| sides.len() > 1).ok_or("Choose at least two models to compare.")?;
        // One counter for all. It only has to be about right, and the same.
        let counter = self.counter(first.model.id());
        let window = sides.iter().filter_map(|side| side.model.context()).min();

        let Some(stock) = &self.stock else { return Err("There is no library open.".into()) };
        let shelf = &stock.shelf;
        let own = settings.preset.as_ref().filter(|id| self.scales.names.iter().any(|name| name == *id));
        let working = shelf.working.as_ref();
        let preset = match own.filter(|id| working.is_none_or(|working| working.id != **id)) {
            Some(id) => shelf.library.preset(id).map_err(|error| error.to_string())?.map(Arc::new),
            None => working.map(|working| Arc::clone(working.preset())),
        };
        let preset = preset.ok_or("No preset is loaded.")?;
        let character = shelf.library.character(card).map_err(|error| error.to_string())?;
        let character = character.ok_or("This character's card isn't in your library any more.")?;

        let you = settings.persona.as_ref().and_then(|id| stock.persona(id));
        let name = called(you.map(|you| &*you.name)).to_owned();
        let mut chat = Chat::start(card, &character.card, you.map(|you| &*you.id), "off", (0, ""));
        chat.id = format!("arena:{card}");
        chat.messages.retain(|opening| !js::trim(opening.text()).is_empty());
        chat.messages.iter_mut().for_each(|opening| OPENING.clone_into(&mut opening.id));
        let mut asked = Message::new(CUE, &*name, true, Swipe::new(cue, ""));
        asked.sender = you.map_or(Sender::NoPersona, |you| Sender::Persona(you.id.clone()));
        chat.messages.push(asked);
        let trial = cast::Trial {
            books: shelf.settings.lorebooks().map(str::to_owned).collect(),
            scripts: true,
            global: shelf.settings.variables(),
        };
        let cast = Cast::trying(&chat, shelf, Arc::clone(&preset), trial);
        let wanted = Wanted { kind: Kind::Send, ..Wanted::default() };
        // Which model it is for is left out: there are several.
        let ready = cast.fit(&chat, &wanted, shelf, ("", window), &counter);
        let (_, ready) = ready.ok_or_else(|| cast.lacks.unwrap_or("There is nothing to reply to."))?;
        Ok(Run {
            id: Random::new().uuid().into(),
            card: card.into(),
            cue: cue.into(),
            said: named(cue, cast.name(&chat), &name),
            scene: cast.scene(&chat, &shelf.settings),
            preset,
            prompt: ready.prompt.messages,
            sides,
        })
    }

    /// Asks one of them.
    fn ask_column(&self, run: &mut Run, at: usize) {
        let Run { id, preset, prompt, sides, .. } = run;
        let Some(side) = sides.get_mut(at) else { return };
        // Nobody asks the same again before the cache has forgotten it, so nothing is marked for it.
        let ask = Ask { preset, replies: 1, marks: &[], keep: Keep::FiveMinutes, conversation: id };
        let errand = Errand::new("arena", Arc::clone(&side.model), side.model.ask(prompt, &ask));
        *side = Column::new(Arc::clone(&side.contender), Arc::clone(&side.model));
        match &self.runtime {
            Ok(runtime) => {
                let (number, model, outgoing) =
                    (errand.number, Arc::clone(&errand.model), Arc::clone(&errand.outgoing));
                let (arriving, stop, steps) = (Arc::clone(&errand.arriving), errand.stop.clone(), self.steps.clone());
                runtime.spawn(async move {
                    // The queue is only gone when the app is.
                    let tell = || _ = steps.send(Step::More(number));
                    let end = listen(&model, &outgoing, &arriving, &stop, tell).await;
                    let _ = steps.send(Step::Ended(number, end));
                });
                side.errand = Some(errand);
            }
            Err(why) => (side.state, side.why) = (Progress::Failed, Some(why.to_string().into())),
        }
    }

    /// Sets a scene and asks everybody.
    fn begin_bout(&mut self, card: &str, cue: &str, who: &[Arc<str>]) -> Result<Run, String> {
        let mut run = self.set_scene(card, cue, who)?;
        (0..run.sides.len()).for_each(|at| self.ask_column(&mut run, at));
        Ok(run)
    }

    pub(super) fn next_round(&mut self) {
        let bouts = &self.floor.bouts;
        // One that can still be judged was paid for.
        let undecided = bouts.blind.as_ref().is_some_and(|run| run.is_busy() || run.can_be_judged());
        if undecided && bouts.verdict.is_none() {
            return;
        }
        let shown = &self.floor.shown;
        if shown.blind.blocked.is_some() {
            return;
        }
        let Some((_, played)) = &self.floor.played else { return };
        let pool: Vec<Arc<str>> = shown.drawn().map(|one| Arc::clone(&one.id)).collect();
        let cues: Vec<Arc<str>> =
            shown.settings.cues.iter().filter(|cue| cue.on).map(|cue| cue.text.as_str().into()).collect();
        let seed = Random::new().uuid();
        let Some(next) = draw(&pool, &shown.cards, cues.len(), &played.rounds, &seed) else { return };
        let (card, who) = (Arc::clone(&shown.cards[next.card]), [&pool[next.left], &pool[next.right]].map(Arc::clone));
        self.floor.bouts.cheer_up(Ring::Blind);
        match self.begin_bout(&card, &cues[next.cue], &who) {
            Ok(run) => (self.floor.bouts.blind, self.floor.bouts.verdict) = (Some(run), None),
            Err(why) => self.floor.bouts.fail(Ring::Blind, why),
        }
    }

    pub(super) fn vote(&mut self, verdict: Verdict) {
        let Some(run) = self.floor.bouts.blind.as_ref().filter(|run| run.can_be_judged()) else { return };
        if self.floor.bouts.verdict.is_some() {
            return;
        }
        let round = Round {
            id: Random::new().uuid().into(),
            created: now(),
            card: Arc::clone(&run.card),
            cue: Arc::clone(&run.cue),
            left: run.sides[0].side(),
            right: run.sides[1].side(),
            verdict,
        };
        let moves = self.floor.played.as_ref().and_then(|(_, played)| {
            let [left, right] = round.sides().map(|side| played.merges.of(&side.contender));
            // Two that count as one don't move each other.
            let (left, right) = (left != right).then(|| played.all.preview(left, right, verdict))?;
            Some([left, right])
        });
        let floor = &mut self.floor;
        floor.bouts.verdict = Some((verdict, moves));
        floor.bouts.visit.push(verdict);
        let Some(stock) = &mut self.stock else { return };
        match stock.chats.arena().and_then(|mut arena| arena.add_round(&round)) {
            Ok(()) => {
                floor.rounds.push(Arc::new(round));
                floor.changed();
            }
            Err(why) => floor.bouts.fail(Ring::Blind, format!("This round was not recorded: {why}")),
        }
    }

    pub(super) fn compare(&mut self, card: &str, cue: &str, who: &[Arc<str>]) {
        if self.floor.bouts.is_busy(Ring::Bench) || js::trim(cue).is_empty() {
            return;
        }
        self.floor.bouts.cheer_up(Ring::Bench);
        match self.begin_bout(card, js::trim(cue), who) {
            Ok(run) => self.floor.bouts.bench.push(run),
            Err(why) => self.floor.bouts.fail(Ring::Bench, why),
        }
    }

    pub(super) fn write_again(&mut self, ring: Ring, bout: &str, side: usize) {
        let bouts = &mut self.floor.bouts;
        let decided = match ring {
            Ring::Blind => bouts.verdict.is_some(),
            Ring::Bench => false,
            Ring::Cup => bouts.fight.as_ref().is_some_and(|fight| fight.verdict.is_some()),
        };
        if decided || bouts.is_busy(ring) {
            return;
        }
        // Out of the way for a moment, so that somebody can be asked.
        let mut bouts = std::mem::take(&mut self.floor.bouts);
        if let Some((_, run)) = bouts.all().find(|(other, run)| *other == ring && *run.id == *bout) {
            self.ask_column(run, side);
        }
        self.floor.bouts = bouts;
    }

    pub(super) fn fight(&mut self, cup: &str, stage: usize, place: usize) {
        if self.floor.bouts.is_busy(Ring::Cup) {
            return;
        }
        let open = self.floor.shown.cups.list.iter().find(|one| *one.tournament.id == *cup);
        let open = open.and_then(|one| one.open.iter().find(|(s, p, _)| (*s, *p) == (stage, place)));
        if open.is_none_or(|(_, _, why)| why.is_some()) {
            return;
        }
        let Some(tournament) = self.floor.cup(cup) else { return };
        let Some(plan) = tournament.stages.get(stage).cloned() else { return };
        let bracket = Bracket::of(tournament);
        let Some((left, right)) = bracket.slot(stage, place).and_then(|slot| slot.ready()) else { return };
        // Whoever is above in the bracket isn't always A.
        let mut who = [Arc::clone(left), Arc::clone(right)];
        if Random::new().unit() < 0.5 {
            who.reverse();
        }
        let cup = Arc::clone(&tournament.id);
        self.floor.bouts.cheer_up(Ring::Cup);
        match self.begin_bout(&plan.card, &plan.cue, &who) {
            Ok(run) => {
                self.floor.bouts.fight = Some(Bracketed { cup, stage, place, again: false, verdict: None, run });
            }
            Err(why) => self.floor.bouts.fail(Ring::Cup, why),
        }
    }

    /// Says who won a match. A tie has both written again, once.
    pub(super) fn decide(&mut self, verdict: Verdict) {
        let Some(mut fight) = self.floor.bouts.fight.take() else { return };
        if fight.verdict.is_none() && fight.run.can_be_judged() {
            match verdict {
                Verdict::Tie | Verdict::Bad if fight.again => {}
                Verdict::Tie | Verdict::Bad => {
                    fight.again = true;
                    (0..fight.run.sides.len()).for_each(|at| self.ask_column(&mut fight.run, at));
                }
                Verdict::Left | Verdict::Right => {
                    let side = |at: usize| Side { usage: None, ..fight.run.sides[at].side() };
                    let played = Match {
                        id: Random::new().uuid().into(),
                        created: now(),
                        stage: fight.stage,
                        place: fight.place,
                        card: Arc::clone(&fight.run.card),
                        cue: Arc::clone(&fight.run.cue),
                        left: side(0),
                        right: side(1),
                        left_won: verdict == Verdict::Left,
                        again: fight.again,
                    };
                    fight.verdict = Some(verdict);
                    let cup = Arc::clone(&fight.cup);
                    if let Err(why) = self.change_cups(|arena| arena.add_match(&cup, &played)) {
                        self.floor.bouts.fail(Ring::Cup, format!("This match was not recorded: {why}"));
                    }
                }
            }
        }
        self.floor.bouts.fight = Some(fight);
    }

    /// Goes away from a match, or only from one of this tournament.
    pub(super) fn leave_match(&mut self, cup: Option<&str>) {
        if self.floor.bouts.fight.as_ref().is_some_and(|fight| cup.is_none_or(|cup| *fight.cup == *cup)) {
            self.stop_bouts(|ring| ring == Ring::Cup);
            self.floor.bouts.fight = None;
        }
    }

    /// Ends what is being written there, with what there is of it.
    pub(in super::super) fn stop_bouts(&mut self, at: impl Fn(Ring) -> bool) {
        let writing = self.floor.bouts.all().filter(|(ring, _)| at(*ring)).flat_map(|(_, run)| &run.sides);
        let numbers: Vec<u64> = writing.filter_map(|side| Some(side.errand.as_ref()?.number)).collect();
        for number in numbers {
            self.column_ended(number, End::Stopped);
        }
    }

    /// Reads again what isn't held back any more.
    pub(super) fn hold_back(&mut self) {
        let numbers = self.floor.bouts.all().flat_map(|(_, run)| &run.sides);
        let numbers: Vec<u64> = numbers.filter_map(|side| Some(side.errand.as_ref()?.number)).collect();
        for number in numbers {
            self.more_of_a_bout(number);
        }
    }

    /// Takes in what more there is of a reply here. `false` when it isn't one.
    pub(in super::super) fn more_of_a_bout(&mut self, number: u64) -> bool {
        let Service { floor, stock, patterns, .. } = self;
        let Some((run, at)) = floor.bouts.all().find_map(|(_, run)| run.at(number).map(|at| (run, at))) else {
            return false;
        };
        let side = &mut run.sides[at];
        let Some(errand) = &side.errand else { return true };
        let arrived = errand.arriving.so_far();
        if arrived.writing.is_some() || arrived.thinking.is_some() {
            side.state = Progress::Writing;
        }
        if side.text != arrived.text {
            side.text = arrived.text;
            let scripts = stock.as_ref().map_or(&[][..], |stock| &stock.shelf.scripts);
            side.read(&run.scene, scripts, patterns);
        }
        if floor.looks {
            self.show_bouts();
        }
        true
    }

    /// The same when there is no more of it. What isn't one is given back.
    pub(in super::super) fn bout_ended(&mut self, number: u64, end: End) -> Option<End> {
        if !self.floor.bouts.all().any(|(_, run)| run.at(number).is_some()) {
            return Some(end);
        }
        self.column_ended(number, end);
        // Without two replies nobody can win, and it can be played again.
        let bouts = &mut self.floor.bouts;
        if bouts.fight.as_ref().is_some_and(|it| it.again && !it.run.is_busy() && !it.run.can_be_judged()) {
            bouts.fight = None;
            bouts.fail(Ring::Cup, "One of the replies failed, so the match begins again. Fight it when you are ready.");
        }
        self.floor.stale = true;
        None
    }

    fn column_ended(&mut self, number: u64, end: End) {
        let Some((run, at)) = self.floor.bouts.all().find_map(|(_, run)| run.at(number).map(|at| (run, at))) else {
            return;
        };
        let (id, model) = (Arc::clone(&run.id), Arc::clone(&run.sides[at].model));
        let Some(errand) = run.sides[at].errand.take() else { return };
        errand.stop.cancel();
        let stopped = matches!(end, End::Stopped);
        let counter = self.counter(model.id());
        let came = errand.finish(end, now(), &counter);
        if let (Some(used), Some(stock)) = (&came.used, &self.stock)
            && stock.logs()
        {
            self.ledger.add(Whose { library_id: &stock.identity, session_id: &id, character: "" }, used);
        }
        let Service { floor, stock, patterns, .. } = self;
        let found = floor.bouts.all().find(|(_, run)| run.id == id);
        let Some((run, side)) = found.and_then(|(_, run)| {
            let Run { scene, sides, .. } = run;
            Some((scene, sides.get_mut(at)?))
        }) else {
            return;
        };
        side.state = match (&came.trouble, stopped) {
            (_, true) => Progress::Stopped,
            (Some(_), _) => Progress::Failed,
            (None, _) => Progress::Done,
        };
        side.usage = came.used.map(|used| Usage {
            connection: used.connection_id.into(),
            read: came.read,
            written: Some(used.output_tokens),
            took: Some(used.duration_ms),
            began: used.ttft_ms,
        });
        side.why = came.trouble.map(Into::into);
        side.text = came.text;
        side.read(run, stock.as_ref().map_or(&[][..], |stock| &stock.shelf.scripts), patterns);
    }

    /// Shows what is being written, and what was.
    pub(super) fn show_bouts(&mut self) {
        let used = self.floor.bouts.all().flat_map(|(_, run)| &run.sides);
        let used =
            used.filter_map(|side| Some((side.usage.as_ref()?.connection.to_string(), side.model.id().to_owned())));
        let used = used.collect();
        let prices = self.prices(used);

        let Floor { shown, bouts, reads, .. } = &mut self.floor;
        let mask = |decided: bool| Mask { hides: !decided, holds: shown.settings.holds };
        shown.blind.bout = bouts.blind.as_ref().map(|run| run.show(mask(bouts.verdict.is_some()), &prices));
        shown.blind.verdict = bouts.verdict.map(|(verdict, _)| verdict);
        shown.blind.moves = bouts.verdict.and_then(|(_, moves)| moves);
        shown.blind.visit = bouts.visit.as_slice().into();
        shown.bench = bouts.bench.iter().map(|run| run.show(OPENLY, &prices)).collect();
        shown.cups.fight = bouts.fight.as_ref().map(|fight| {
            Arc::new(Fight {
                cup: Arc::clone(&fight.cup),
                stage: fight.stage,
                place: fight.place,
                again: fight.again,
                bout: fight.run.show(mask(fight.verdict.is_some()), &prices),
                verdict: fight.verdict,
            })
        });
        shown.trouble.clone_from(&bouts.trouble);
        shown.busy = [Ring::Blind, Ring::Bench, Ring::Cup].into_iter().any(|ring| bouts.is_busy(ring));
        shown.reads.clone_from(reads);
        let shown = Arc::new(shown.clone());
        self.shared.show(|view| view.arena = Some(shown));
    }

    /// A round that was played, to look at again.
    pub(super) fn reread(&mut self, id: &str) -> Option<Arc<Reread>> {
        let (_, played) = self.floor.played.as_ref()?;
        let round = Arc::clone(played.rounds.iter().find(|round| *round.id == *id)?);
        let stock = self.stock.as_ref()?;
        let shelf = &stock.shelf;
        let you = shelf.settings.arena().persona.and_then(|id| stock.persona(&id));
        let mut chat =
            Chat { id: format!("arena:{}", round.card), character: round.card.to_string(), ..Chat::default() };
        chat.play_as(&you.map_or(Sender::NoPersona, |you| Sender::Persona(you.id.clone())));
        let cast = Cast::read(&chat, shelf);
        let scene = cast.scene(&chat, &shelf.settings);
        let texts =
            round.sides().map(|side| (shown(&scene, &side.text, &shelf.scripts, &mut self.patterns).into(), false));
        let sides: [Pieces; 2] = cut_all(&texts).try_into().ok()?;
        let cue = named(&round.cue, cast.name(&chat), called(you.map(|you| &*you.name)));
        Some(Arc::new(Reread { round, cue, sides }))
    }
}

/// A line with the two names in it filled in. Whatever else is in braces was up to chance when it was
/// said, and stays.
fn named(cue: &str, character: &str, you: &str) -> Arc<str> {
    let mut out = String::with_capacity(cue.len());
    let mut rest = cue;
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let is = |word: &str| rest.get(..word.len()).is_some_and(|start| start.eq_ignore_ascii_case(word));
        let (name, skip) = match () {
            () if is("{{char}}") => (character, 8),
            () if is("{{user}}") => (you, 8),
            () => ("{{", 2),
        };
        out.push_str(name);
        rest = &rest[skip..];
    }
    out.push_str(rest);
    out.into()
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn a_line_has_its_names_in_it() {
        let named = |cue| named(cue, "Mira", "Sam").to_string();
        assert_eq!(named("{{Char}} looks at {{user}}. {{user}}?"), "Mira looks at Sam. Sam?");
        assert_eq!(named("{{random::a::b}} {{ch"), "{{random::a::b}} {{ch");
        assert_eq!(named(""), "");
    }
}
