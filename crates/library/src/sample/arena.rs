//! A made-up Arena: six models that have met seventy-odd times, one tournament that is over and one that
//! isn't.

use std::sync::Arc;

use wackchatter_story::arena::bracket::{Bracket, Match, Stage, Tournament, stages};
use wackchatter_story::arena::{Round, Side, Usage, Verdict, pairing};
use wackchatter_story::random::Random;

use super::{ARCHIVIST, MIRA, ORSOLYA};
use crate::settings::{ArenaSettings, Contender, Cue};
use crate::{Connection, Library, Pick, Result};

/// Their ids, what they are called, their connection, their model, and how good they are here.
const POOL: [(&str, &str, &str, &str, f64); 6] = [
    ("opus", "", "router", "anthropic/claude-opus-5.6", 0.9),
    ("glm", "", "cloud", "glm-5.4", 0.66),
    ("flash", "", "router", "deepseek/deepseek-v4.1-flash", 0.55),
    ("tune", "My finetune", "mac", "my-own-finetune", 0.32),
    ("grok", "", "router", "x-ai/grok-4.7", 0.48),
    ("gemini", "", "router", "google/gemini-3.5-flash", 0.5),
];

const CUES: [&str; 4] = [
    "*pushes the door open and stops* You kept the lamp on.",
    "\"Tell me what really happened out there.\"",
    "*says nothing, and holds out the letter*",
    "\"Would you do it again?\"",
];

const REPLIES: [&str; 5] = [
    "*A long breath.* \"Someone had to.\"",
    "\"You took your time,\" and that is all, for a while. The stove ticks. *Outside, the buoy answers itself twice, and then thinks better of it.*",
    "*The cup goes down on the table, very carefully, as if the table were asleep.*\n\n\"I counted the steps this time. There was one more on the way down.\"",
    "\"Sit. Your hands are blue.\"\n\n*A blanket lands somewhere near the chair. It smells of tar and oranges, and of somebody who is not here any more.* \"We can be brave after soup. I have never seen it work the other way round, and I have seen it tried.\"",
    "\"No.\" *A look at the window.* \"Yes.\" *A look at you.* \"Ask me when the tide is out.\"",
];

/// Puts it all into the library in `library`. `now` is the end of the last round.
pub fn arena(library: &Library, now: i64) -> Result<()> {
    // Four sittings: the last of them a moment ago, the others days before.
    played(library, now, &[(41, 22), (24, 18), (9, 20), (0, 14)])
}

/// The same with 1,500 rounds, which is more than anybody has patience for.
pub fn endless_arena(library: &Library, now: i64) -> Result<()> {
    let sittings: Vec<_> = (0..30).rev().map(|days| (days, 50)).collect();
    played(library, now, &sittings)
}

/// How many days ago each sitting was, and how many rounds it had.
fn played(library: &Library, now: i64, sittings: &[(i64, i64)]) -> Result<()> {
    let mut random = Random::seeded(26);
    let cards: [Arc<str>; 3] = [MIRA, ORSOLYA, ARCHIVIST].map(Into::into);
    let ids: Vec<Arc<str>> = POOL.iter().map(|(id, ..)| (*id).into()).collect();
    let side = |at: usize, random: &mut Random| {
        let (id, _, connection, model, skill) = POOL[at];
        let text = REPLIES[random.index(REPLIES.len()).unwrap_or_default()];
        let more = if skill > 0.6 { REPLIES[1] } else { "" };
        let written = 60 + (random.unit() * 240.0) as u64;
        Side {
            contender: id.into(),
            model: model.into(),
            provider: if connection == "router" { "openrouter" } else { "openai-compatible" }.into(),
            text: format!("{text} {more}").trim().into(),
            usage: Some(Usage {
                connection: connection.into(),
                read: Some(3_200 + (random.unit() * 2_400.0) as u64),
                written: Some(written),
                took: Some(1_800 + written * 21),
                began: Some(500 + (random.unit() * 1_500.0) as u64),
            }),
        }
    };
    let better = |left: usize, right: usize, random: &mut Random| {
        let (a, b) = (POOL[left].4, POOL[right].4);
        random.unit() < a / (a + b)
    };

    let mut chats = library.chats()?;
    let mut arena = chats.arena()?;
    let mut rounds: Vec<Arc<Round>> = Vec::new();
    for &(days, count) in sittings {
        for left in (0..count).rev() {
            let seed = format!("round {}", rounds.len());
            let Some(draw) = pairing::draw(&ids, &cards, CUES.len(), &rounds, &seed) else { continue };
            let verdict = match random.unit() {
                roll if roll < 0.08 => Verdict::Bad,
                roll if roll < 0.2 => Verdict::Tie,
                _ if better(draw.left, draw.right, &mut random) => Verdict::Left,
                _ => Verdict::Right,
            };
            let round = Arc::new(Round {
                id: random.uuid().into(),
                created: now - days * 86_400_000 - left * 150_000,
                card: Arc::clone(&cards[draw.card]),
                cue: CUES[draw.cue].into(),
                left: side(draw.left, &mut random),
                right: side(draw.right, &mut random),
                verdict,
            });
            arena.add_round(&round)?;
            rounds.push(round);
        }
    }

    for (name, created, matches) in
        [("The harbour cup", now - 20 * 86_400_000, 3), ("After the storm", now - 3_600_000, 1)]
    {
        let plan = |at: usize| Stage { card: Arc::clone(&cards[at % 3]), cue: CUES[at].into() };
        let mut cup = Tournament {
            id: random.uuid().into(),
            created,
            name: name.into(),
            abandoned: false,
            size: 4,
            entrants: [0, 3, 2, 1].map(|at| Arc::clone(&ids[at])).to_vec(),
            stages: (0..stages(4)).map(plan).collect(),
            matches: Vec::new(),
        };
        for played in 0..matches {
            let bracket = Bracket::of(&cup);
            let Some((stage, place, (left, right))) =
                bracket.next().and_then(|slot| Some((slot.stage, slot.place, slot.ready()?)))
            else {
                break;
            };
            let at = |id: &Arc<str>| ids.iter().position(|other| other == id).unwrap_or_default();
            let (left, right) = (at(left), at(right));
            let mut played = Match {
                id: random.uuid().into(),
                created: created + 120_000 * (played + 1),
                stage,
                place,
                card: Arc::clone(&cup.stages[stage].card),
                cue: Arc::clone(&cup.stages[stage].cue),
                left: side(left, &mut random),
                right: side(right, &mut random),
                left_won: better(left, right, &mut random),
                again: played == 1,
            };
            (played.left.usage, played.right.usage) = (None, None);
            cup.matches.push(played);
        }
        arena.add_tournament(&cup)?;
    }

    let mut settings = library.settings()?;
    // Nobody answers there. It only has to look as if somebody could.
    let there = [
        ("router", "Router", "https://router.example/v1"),
        ("cloud", "Cloud", "https://cloud.example/v1"),
        ("mac", "My Mac", "http://127.0.0.1:9/v1"),
    ];
    for (id, name, address) in there {
        let (id, name, address) = (id.into(), name.into(), address.into());
        settings.put_connection(&Connection { id, name, address, ..Connection::default() });
    }
    settings.set_arena(&ArenaSettings {
        contenders: POOL
            .iter()
            .map(|(id, name, connection, model, _)| Contender {
                id: (*id).into(),
                name: (*name).into(),
                pick: Some(Pick::new(*connection, *model)),
                drawn: true,
            })
            .collect(),
        cues: CUES
            .iter()
            .zip(1..)
            .map(|(text, n)| Cue { id: format!("cue-{n}"), text: (*text).into(), on: true })
            .collect(),
        persona: Some("sam".into()),
        ..ArenaSettings::default()
    });
    library.save_settings(&settings)
}
