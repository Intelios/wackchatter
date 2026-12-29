//! The Arena from the window's side: rounds, comparing, tournaments and the pool.

mod common;

use std::sync::Arc;

use common::{Asked, Desk, Home};
use serde_json::{Value, json};
use wackchatter_engine::arena::{Arena, Bout, Fix, Progress, Ring};
use wackchatter_engine::{Command, Craft, Play, Tune, View};
use wackchatter_library::{Library, Pick, sample};
use wackchatter_story::arena::Verdict;
use wackchatter_story::markdown::Block;

const MIRA: &str = "Mira Vale.png";

struct Hall {
    desk: Desk,
}

/// Four models on the one connection there is.
fn pool(names: &[&str]) -> Value {
    let one = |name: &&str| {
        json!({ "id": name, "name": "", "model": { "connectionId": "here", "modelId": format!("maker/{name}") },
                "enabled": true })
    };
    names.iter().map(one).collect()
}

impl Hall {
    fn new(arena: &Value) -> Self {
        Self::at(Home::new(&json!({ "arena": arena })))
    }

    fn at(home: Home) -> Self {
        let mut hall = Self { desk: Desk::at(home, sample::LAMP_ROOM) };
        hall.until(|view| view.people.len() == 3);
        hall.play(Play::Look(true));
        hall
    }

    /// One with a pool of four, one cue and one card.
    fn ready() -> Self {
        Self::new(&json!({
            "contenders": pool(&["a", "b", "c", "d"]),
            "probes": [{ "id": "p", "text": "*waves* Well, {{char}}?" }],
            "cardPool": [MIRA],
            "personaId": "sam",
        }))
    }

    fn until(&mut self, ready: impl Fn(&View) -> bool) -> &View {
        self.desk.window.until(ready)
    }

    /// Has something done, and waits until it is.
    fn play(&mut self, what: Play) -> Arc<Arena> {
        let sent = self.desk.window.engine.send(Command::Arena(what));
        self.until(|view| view.heard >= sent);
        self.desk.window.view.arena.clone().unwrap_or_default()
    }

    fn when(&mut self, ready: impl Fn(&Arena) -> bool) -> Arc<Arena> {
        self.until(|view| view.arena.as_ref().is_some_and(|arena| ready(arena))).arena.clone().unwrap()
    }

    /// Has the last one asked answered with this, and the others with that.
    fn answer(&self, says: &[&str]) {
        for text in says {
            let mut asked = self.desk.provider.asked();
            asked.say(text);
            asked.end("stop");
        }
    }

    fn rounds(&self) -> Vec<Arc<wackchatter_story::arena::Round>> {
        Library::open(self.desk.root()).unwrap().chats().unwrap().arena().unwrap().rounds().unwrap()
    }
}

fn text(bout: &Bout, side: usize) -> String {
    let words = |block: &Block| match block {
        Block::Paragraph(words) | Block::Line(words) => words.text.clone(),
        other => format!("{other:?}"),
    };
    bout.sides[side].pieces.iter().flatten().map(words).collect::<Vec<_>>().join("\n")
}

fn model(asked: &Asked) -> String {
    asked.body["model"].as_str().unwrap().to_owned()
}

#[test]
fn nobody_knows_who_wrote_what_before_the_vote() {
    let mut hall = Hall::ready();
    let arena = hall.play(Play::Round);
    let bout = arena.blind.bout.clone().expect("a round");
    assert_eq!((&*bout.card, &*bout.cue), (MIRA, "*waves* Well, Mira Vale?"));

    // Both get the same, whatever they are.
    let (mut one, mut other) = (hall.desk.provider.asked(), hall.desk.provider.asked());
    assert_ne!(model(&one), model(&other));
    assert_eq!(one.body["messages"], other.body["messages"]);
    assert_eq!(one.last("user"), "*waves* Well, Mira Vale?");
    assert!(!one.body.to_string().contains("cache_control"), "nobody would ever read it from there");

    // One is there long before the other, which nobody may see.
    one.say("I have *so* much to say.");
    let quick = model(&one);
    one.end("stop");
    other.say("Hm");
    hall.when(|arena| arena.busy && arena.blind.bout.as_ref().is_some_and(|bout| bout.sides.len() == 2));
    std::thread::sleep(std::time::Duration::from_millis(80));
    let arena = hall.play(Play::Vote(Ring::Blind, Verdict::Left));
    let bout = arena.blind.bout.clone().unwrap();
    assert!(arena.blind.verdict.is_none(), "there is nothing to choose from yet");
    for side in &bout.sides {
        assert_eq!((side.state, side.pieces.len()), (Progress::Writing, 0));
        assert!(side.by.is_none());
    }
    other.end("stop");
    let arena = hall.when(|arena| !arena.busy);
    let bout = arena.blind.bout.clone().unwrap();
    assert!(bout.can_be_judged() && bout.sides.iter().all(|side| side.by.is_none()));
    // Everything the window has of it says nothing about who they are.
    let seen = format!("{:?}{:?}", arena.blind, bout);
    assert!(!seen.contains("maker/") && !seen.contains(&quick), "{seen}");

    let winner = if text(&bout, 0).starts_with("I have") { Verdict::Left } else { Verdict::Right };
    let arena = hall.play(Play::Vote(Ring::Blind, winner));
    let bout = arena.blind.bout.clone().unwrap();
    let won = &bout.sides[usize::from(winner == Verdict::Right)].by.as_ref().unwrap();
    assert_eq!((format!("maker/{}", won.contender), won.words), (quick.clone(), 6));
    assert!(won.took.is_some() && won.why.is_none());
    assert_eq!((arena.blind.verdict, &*arena.blind.visit), (Some(winner), &[winner][..]));
    let [left, right] = arena.blind.moves.unwrap();
    let (up, down) = if winner == Verdict::Left { (left, right) } else { (right, left) };
    assert_eq!((up.before, up.after, down.before, down.after), (1500, 1516, 1500, 1484));

    // Once is enough, however often somebody presses.
    let arena = hall.play(Play::Vote(Ring::Blind, Verdict::Bad));
    assert_eq!((arena.rounds, arena.blind.visit.len()), (1, 1));
    assert_eq!(arena.board.lines[0].rating, 1516);
    assert_eq!(arena.name(&arena.board.lines[0].contender), quick.trim_start_matches("maker/"));
    let rounds = hall.rounds();
    let usage = rounds[0].left.usage.as_ref().unwrap();
    assert_eq!((usage.read, usage.written, &*usage.connection), (Some(1000), Some(40), "here"));
    assert_eq!(&*rounds[0].cue, "*waves* Well, {{char}}?", "what was asked, and not how it was filled in");
    // How sure that is comes a moment later.
    let arena = hall.when(|arena| arena.board.sure);
    assert!(arena.board.lines[0].range.is_some_and(|range| range.low <= range.high));
    // Two lines for TokenTrail, which belong together.
    let used = hall.desk.usage();
    assert_eq!(used.len(), 2);
    assert!(used.iter().all(|line| line["feature"] == "arena" && line["session_id"] == *bout.id));

    // And the next one, with somebody else.
    let arena = hall.play(Play::Round);
    assert!(arena.blind.verdict.is_none() && arena.blind.bout.as_ref().unwrap().id != bout.id);
    // Whoever goes and comes back finds it as it was.
    hall.play(Play::Look(false));
    assert!(hall.desk.window.view.arena.is_none());
    hall.answer(&["One.", "Two."]);
    hall.play(Play::Look(true));
    let arena = hall.when(|arena| !arena.busy);
    assert!(arena.blind.bout.as_ref().unwrap().can_be_judged());
    assert_eq!(arena.blind.visit.len(), 1);
}

#[test]
fn a_reply_that_failed_can_be_written_again() {
    let mut hall = Hall::ready();
    hall.play(Play::Hold(false));
    hall.play(Play::Round);
    let (mut one, other) = (hall.desk.provider.asked(), hall.desk.provider.asked());
    let gone = model(&other);
    other.refuse("400 Bad Request", &format!("{gone} is not available."));
    // Nothing is held back now, so the one that writes can be read.
    one.say("Well.");
    let arena = hall.when(|arena| {
        let bout = arena.blind.bout.as_ref().unwrap();
        let states: Vec<_> = bout.sides.iter().map(|side| side.state).collect();
        states.contains(&Progress::Failed) && bout.sides.iter().any(|side| side.pieces.iter().flatten().count() > 0)
    });
    let bout = arena.blind.bout.clone().unwrap();
    assert!(!format!("{bout:?}").contains("not available"), "an error says who it was");
    one.end("stop");
    hall.when(|arena| !arena.busy);
    let arena = hall.play(Play::Vote(Ring::Blind, Verdict::Left));
    assert!(arena.blind.verdict.is_none(), "one reply isn't a choice");

    let side = bout.sides.iter().position(|side| side.state == Progress::Failed).unwrap();
    hall.play(Play::Again { ring: Ring::Blind, bout: Arc::clone(&bout.id), side });
    let mut again = hall.desk.provider.asked();
    assert_eq!(model(&again), gone);
    // Stopping keeps what there is, and it is still no choice.
    again.say("Half a");
    hall.when(|arena| arena.blind.bout.as_ref().is_some_and(|bout| text(bout, side) == "Half a"));
    let arena = hall.play(Play::Stop);
    assert!(again.hung_up());
    let bout = arena.blind.bout.clone().unwrap();
    assert_eq!((bout.sides[side].state, text(&bout, side)), (Progress::Stopped, "Half a".into()));
    // So there may be another round without a vote.
    let arena = hall.play(Play::Round);
    assert_ne!(arena.blind.bout.as_ref().unwrap().id, bout.id);
    hall.answer(&["One.", "Two."]);
    assert!(hall.when(|arena| !arena.busy).blind.bout.as_ref().unwrap().can_be_judged());
}

#[test]
fn models_are_compared_with_their_names_showing() {
    let mut hall = Hall::ready();
    let who: Vec<Arc<str>> = ["c", "a", "b"].map(Into::into).to_vec();
    let compare = |cue: &str| Play::Compare { card: MIRA.into(), cue: cue.into(), who: who.clone() };
    let arena = hall.play(compare("  Hello.  "));
    let bout = Arc::clone(&arena.bench[0]);
    let names: Vec<_> = bout.sides.iter().map(|side| side.by.as_ref().unwrap().contender.to_string()).collect();
    assert_eq!((names, &*bout.cue), (vec!["c".to_owned(), "a".into(), "b".into()], "Hello."));
    // A second one has to wait for the first.
    assert_eq!(hall.play(compare("Again.")).bench.len(), 1);
    for _ in 0..3 {
        let mut asked = hall.desk.provider.asked();
        if model(&asked) == "maker/a" {
            asked.refuse("400 Bad Request", "No such model.");
        } else {
            asked.say("Hello yourself.");
            asked.end("length");
        }
    }
    let arena = hall.when(|arena| !arena.busy);
    let by = |side: usize| arena.bench[0].sides[side].by.clone().unwrap();
    assert_eq!(arena.bench[0].sides.iter().map(|side| side.state).collect::<Vec<_>>(), {
        // One that was cut short is a reply all the same.
        [Progress::Done, Progress::Failed, Progress::Done]
    });
    assert!(by(1).why.unwrap().contains("No such model."));
    assert_eq!(by(0).words, 2);
    hall.play(compare("Again."));
    hall.answer(&["1", "2", "3"]);
    let arena = hall.when(|arena| !arena.busy);
    assert_eq!((arena.bench.len(), arena.rounds), (2, 0), "none of it is scored");
    assert_eq!(arena.sitting, None);
}

#[test]
fn a_tie_in_a_tournament_is_played_again() {
    let mut hall = Hall::ready();
    let entrants: Vec<Arc<str>> = ["a", "b", "c", "d"].map(Into::into).to_vec();
    let stages = vec![(MIRA.into(), "One".into()), (Arc::from(MIRA), "Two".into())];
    let arena = hall.play(Play::Found { name: "The cup".into(), entrants, stages });
    let cup = Arc::clone(&arena.cups.list[0]);
    let id = Arc::clone(&cup.tournament.id);
    assert_eq!(cup.open, [(0, 0, None), (0, 1, None)], "the final waits for its two");
    let fight = |stage, place| Play::Fight { cup: Arc::clone(&id), stage, place };
    assert!(hall.play(fight(1, 0)).cups.fight.is_none());

    hall.play(fight(0, 0));
    hall.answer(&["One.", "Two."]);
    let arena = hall.when(|arena| !arena.busy);
    assert!(arena.cups.fight.as_ref().unwrap().bout.sides.iter().all(|side| side.by.is_none()));
    let arena = hall.play(Play::Vote(Ring::Cup, Verdict::Tie));
    assert!(arena.busy && arena.cups.fight.as_ref().unwrap().again);
    hall.answer(&["Three.", "Four."]);
    hall.when(|arena| !arena.busy);
    let arena = hall.play(Play::Vote(Ring::Cup, Verdict::Bad));
    assert!(arena.cups.fight.as_ref().unwrap().verdict.is_none(), "now one of them has to win");
    let arena = hall.play(Play::Vote(Ring::Cup, Verdict::Left));
    let done = arena.cups.fight.clone().unwrap();
    let winner = done.bout.sides[0].by.clone().unwrap().contender;
    let played = &arena.cups.list[0].tournament.matches[0];
    assert_eq!((&played.winner().contender, played.again), (&winner, true));
    assert_eq!(arena.cups.ladder.iter().map(|rung| (&rung.contender, rung.points)).collect::<Vec<_>>(), [(&winner, 1)]);
    assert_eq!(arena.rounds, 0, "a ladder of its own");
    assert!(hall.play(Play::Back).cups.fight.is_none());

    // A second tie where one of them fails: nothing is decided, and it can be played again.
    hall.play(fight(0, 1));
    hall.answer(&["One.", "Two."]);
    hall.when(|arena| !arena.busy);
    hall.play(Play::Vote(Ring::Cup, Verdict::Bad));
    hall.answer(&["Three."]);
    hall.desk.provider.asked().refuse("400 Bad Request", "No.");
    let arena = hall.when(|arena| arena.cups.fight.is_none());
    assert_eq!(arena.trouble.as_ref().map(|(ring, _)| *ring), Some(Ring::Cup));
    assert!(arena.cups.list[0].open.iter().any(|(stage, place, why)| (*stage, *place) == (0, 1) && why.is_none()));

    // Nobody can fight who isn't there, and a tournament that was given up waits.
    let loser = if done.bout.sides[1].by.is_some() { &arena.cups.list[0] } else { unreachable!() };
    let next = Arc::clone(&loser.tournament.entrants[2]);
    let arena = hall.play(Play::Leave(Arc::clone(&next)));
    let why = arena.cups.list[0].open[0].2.clone().unwrap();
    assert!(why.ends_with("isn't in the pool any more."), "{why}");
    let arena = hall.play(Play::Halt { cup: Arc::clone(&id), halt: true });
    assert!(arena.cups.list[0].open.is_empty() && arena.cups.list[0].tournament.abandoned);
    let arena = hall.play(Play::Rename { cup: Arc::clone(&id), name: "Another".into() });
    assert!(arena.cups.list[0].tournament.abandoned && arena.cups.list[0].tournament.name == "Another");
    assert!(hall.play(Play::Delete(id)).cups.list.is_empty());
}

#[test]
fn the_pool_says_why_somebody_cannot_play() {
    let mut hall = Hall::new(&json!({}));
    let fix = |arena: &Arena| arena.blind.blocked.as_ref().map(|blocked| blocked.fix);
    let arena = hall.play(Play::Look(true));
    assert_eq!(fix(&arena), Some(Some(Fix::Pool)));
    let pick = |on: &str, model: &str| Play::Add(Pick::new(on, model));
    hall.play(pick("here", "maker/writes-well"));
    let arena = hall.play(pick("gone", "writes-well:free"));
    let everybody = &arena.everybody;
    assert_eq!(everybody[1].blocked, Some("Its connection was deleted"));
    assert_eq!(fix(&arena), Some(Some(Fix::Pool)));
    // The same model on two connections may count as one.
    let (a, b) = arena.twins.clone().expect("they look alike");
    let merged = hall.play(Play::Merge { from: Arc::clone(&b), to: Arc::clone(&a) });
    assert_eq!((merged.twins.clone(), merged.everybody[1].counts_as.clone()), (None, Some(Arc::clone(&a))));
    assert!(hall.play(Play::Split(Arc::clone(&b))).twins.is_some());
    assert!(hall.play(Play::KeepApart(a, b)).twins.is_none());

    // The same one twice is still one, and switched on again.
    let first = Arc::clone(&arena.everybody[0].id);
    hall.play(Play::Draw { contender: Arc::clone(&first), on: false });
    let arena = hall.play(pick("here", "maker/writes-well"));
    assert!(arena.everybody.len() == 2 && arena.everybody[0].drawn);
    let arena = hall.play(pick("here", "maker/other"));
    assert_eq!(fix(&arena), Some(Some(Fix::Cues)));
    let arena = hall.play(Play::Say { cue: "p".into(), text: "Hm?".into() });
    assert_eq!(fix(&arena), None);
    assert_eq!(fix(&hall.play(Play::Use { cue: "p".into(), on: false })), Some(Some(Fix::CueOff)));

    // Everybody is in until somebody is taken out.
    assert_eq!((arena.cards.len(), arena.settings.cards.len()), (3, 0));
    let arena = hall.play(Play::Card { card: MIRA.into(), on: false });
    assert_eq!((arena.cards.len(), arena.settings.cards.len()), (2, 2));
    assert_eq!(hall.play(Play::Card { card: MIRA.into(), on: true }).cards.len(), 3);
    let kept = hall.desk.settings();
    assert!(kept["arena"]["contenders"].as_array().is_none_or(|all| all.len() <= 3));
}

#[test]
fn what_was_played_survives_whatever_happens_to_its_cards_and_models() {
    let home = Home::new(&json!({}));
    sample::arena(&Library::open(home.root()).unwrap(), jiff::Timestamp::now().as_millisecond()).unwrap();
    let mut hall = Hall::at(home);
    let arena = hall.play(Play::Look(true));
    let sitting = arena.sitting.as_ref().expect("somebody just played");
    assert_eq!(sitting.lately.sitting.to - sitting.lately.sitting.from, 14);
    assert!(arena.rounds > 60 && arena.board.lines.len() == 6 && arena.board.faces.len() == 3);
    assert_eq!(arena.name("opus"), "Claude Opus 5.6");
    assert_eq!((arena.name("tune"), arena.board.meetings.len()), ("My finetune", arena.board.settled.len()));

    let only = hall.play(Play::Only(Some(MIRA.into())));
    assert!(only.board.replay.rounds.len() < only.rounds && only.board.faces.len() == 3);
    assert!(only.board.replay.rounds.iter().all(|round| *round.card == *MIRA));
    let round = Arc::clone(&only.board.replay.rounds[2]);
    let arena = hall.play(Play::Reread(Some(Arc::clone(&round.id))));
    assert!(arena.reads.as_ref().is_some_and(|reads| reads.round == round && !reads.sides[0][0].is_empty()));

    // A card with another name, a preset with another name, and a model that is taken out.
    let craft = |what| Command::Studio(what);
    hall.desk.window.engine.send(craft(Craft::Open(Some(MIRA.into()))));
    hall.desk.window.engine.send(craft(Craft::Rename("Mira".into())));
    hall.desk.window.engine.send(craft(Craft::Save));
    hall.until(|view| view.people.iter().any(|person| *person.card == *"Mira.png"));
    let arena = hall.when(|arena| arena.board.faces.iter().any(|card| **card == *"Mira.png"));
    assert!(arena.cups.list.iter().flat_map(|cup| &cup.tournament.stages).all(|stage| *stage.card != *MIRA));
    let preset = arena.preset.clone().unwrap();
    hall.play(Play::Preset(preset.to_string()));
    hall.desk.window.engine.send(Command::Preset(Tune::Rename("Else".into())));
    let arena = hall.when(|arena| arena.preset.as_deref() == Some("Else"));
    assert_eq!(arena.settings.preset.as_deref(), Some("Else"));

    let arena = hall.play(Play::Leave("grok".into()));
    let gone = arena.board.lines.iter().find(|line| *line.contender == *"grok").unwrap();
    assert!(gone.gone && !arena.everybody.last().unwrap().in_pool);
    assert!(arena.name("grok").starts_with("Grok"), "{}", arena.name("grok"));
    let before = arena.rounds;
    let arena = hall.play(Play::Erase("grok".into()));
    assert!(arena.rounds < before && arena.board.lines.len() == 5);
    let arena = hall.play(Play::Clear);
    assert_eq!((arena.rounds, arena.sitting.is_none(), arena.cups.list.len()), (0, true, 2));
}
