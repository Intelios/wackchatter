//! Inspect: how long every reply took and where the time went, and what was sent for it.
//!
//! A take keeps its own times for good, in `extra.trace`. What was sent is kept for the last few
//! replies since the app was started.

mod sheet;

use std::sync::Arc;

use serde_json::Value;
use wackchatter_story::chat::{Message, Swipe};

use crate::transcript::milliseconds;

pub use self::sheet::{Block, Change, Gone, Line, Mark, Sheet, Sign, Source};
pub(crate) use self::sheet::{name, source};

/// Which try at a reply somebody is looking at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// Always the newest, so that a reply comes into view as it begins.
    #[default]
    Newest,
    /// The one with this key.
    At(Arc<str>),
}

/// Every reply of a chat.
#[derive(Clone, Debug, Default)]
pub struct Inspection {
    /// The chat's id.
    pub chat: Arc<str>,
    /// What was asked to be looked at. Until this is what somebody picked, `sheet` is of another.
    pub look: Look,
    /// The oldest first.
    pub turns: Arc<[Turn]>,
    /// What was sent for the one that is looked at, while that is kept.
    pub sheet: Option<Arc<Sheet>>,
}

impl Inspection {
    /// The try to look at, and the turn it belongs to. One that is gone leaves the newest.
    pub fn at(&self, look: &Look) -> Option<(&Turn, &Try)> {
        let find = |key: &Arc<str>| {
            self.turns.iter().find_map(|turn| Some((turn, turn.tries.iter().find(|one| one.key == *key)?)))
        };
        let found = if let Look::At(key) = look { find(key) } else { None };
        found.or_else(|| self.turns.last().map(|turn| (turn, turn.main())))
    }
}

/// A reply, with everything that was tried for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    /// Counted from 1. A try that left no message has none.
    pub number: Option<usize>,
    /// The oldest first, and never empty.
    pub tries: Vec<Try>,
    /// The one that stands for all of them: being written, or on screen, or the newest.
    main: usize,
}

/// One attempt at a reply.
#[derive(Clone, Debug, PartialEq)]
pub struct Try {
    /// Its reply's id, if it has one. It is the same while it is written and afterwards.
    pub key: Arc<str>,
    /// Which of the message's takes it became.
    pub take: Option<usize>,
    /// It was to be your own next message.
    pub yours: bool,
    /// When it was asked for, in milliseconds since 1970.
    pub at: Option<i64>,
    /// How long it took, in milliseconds. Nobody knows while it is written.
    pub total: Option<f64>,
    pub outcome: Outcome,
    /// Missing on whatever was written before times were kept.
    pub trace: Option<Trace>,
    /// Why it failed.
    pub failure: Option<Arc<str>>,
    pub model: Option<Arc<str>>,
    pub read: Option<Tokens>,
    pub written: Option<Tokens>,
    /// It is the one on screen.
    showing: bool,
}

/// A number of tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub count: u64,
    /// It is our own count, and the provider's may be another.
    pub guessed: bool,
}

/// What became of a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    Finished,
    /// The provider's token limit cut it off.
    Length,
    Stopped,
    Failed,
    /// The provider's own filter ended it.
    Filtered,
    /// It was cut off when nobody wrote down by what.
    Cut,
    /// It is still being written.
    Live,
}

/// When each part of a reply began, in milliseconds from when it was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    /// The prompt was ready and went off.
    pub sent: f64,
    /// How often it was asked for, when once wasn't enough.
    pub tries: Option<u64>,
    pub lore: Option<Search>,
    pub memory: Option<Search>,
    pub thinking: Option<f64>,
    pub writing: Option<f64>,
    pub end: f64,
    pub outcome: Outcome,
    /// Tokens the provider counted.
    pub thought: Option<u64>,
    pub cached: Option<u64>,
}

/// Something that was looked for on the way: how long that took, and how much was found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Search {
    pub took: f64,
    pub found: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Putting the prompt together. Lore and memory are looked for inside it.
    Prompt,
    Lore,
    Memory,
    Waiting,
    Thinking,
    Writing,
    /// All of it, when nothing more is known.
    Whole,
}

/// A stretch of a reply's time, in milliseconds from when it was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub phase: Phase,
    pub from: f64,
    pub long: f64,
}

/// A reply of this session, as far as it matters here.
#[derive(Clone, Debug)]
pub(crate) struct Known {
    pub id: Arc<str>,
    /// Where it goes. Your own next message has no place among the others.
    pub message: Option<String>,
    pub asked: i64,
    pub model: Arc<str>,
    /// How long its prompt is, by our own count.
    pub tokens: usize,
    /// Its end, and why it failed. It is being written until then.
    pub end: Option<(Trace, Option<Arc<str>>)>,
}

impl Outcome {
    fn read(word: &str) -> Option<Self> {
        Some(match word {
            "finished" => Self::Finished,
            "length" => Self::Length,
            "stopped" => Self::Stopped,
            "failed" => Self::Failed,
            "filtered" => Self::Filtered,
            _ => return None,
        })
    }

    /// Something ended it before it was done.
    pub fn is_broken_off(self) -> bool {
        matches!(self, Self::Stopped | Self::Failed | Self::Filtered)
    }
}

impl Trace {
    pub(crate) fn read(trace: &Value) -> Option<Self> {
        let number = |key| trace.get(key).and_then(Value::as_f64);
        let whole = |key| number(key).filter(|count| *count > 0.0).map(|count| count as u64);
        let search = |key, found| {
            let search = trace.get(key)?;
            Some(Search {
                took: search.get("ms")?.as_f64()?,
                found: search.get(found).and_then(Value::as_u64).unwrap_or(0),
            })
        };
        let end = number("end")?;
        Some(Self {
            sent: number("sent").unwrap_or(0.0),
            tries: whole("tries").filter(|tries| *tries > 1),
            lore: search("lore", "fired"),
            memory: search("memory", "recalled"),
            thinking: number("thinking"),
            writing: number("writing"),
            end,
            outcome: trace.get("outcome").and_then(Value::as_str).and_then(Outcome::read).unwrap_or(Outcome::Cut),
            thought: whole("thinkingTokens"),
            cached: whole("cachedTokens"),
        })
    }

    /// When the first word of anything came.
    pub fn first(&self) -> Option<f64> {
        self.thinking.or(self.writing)
    }

    /// Its time, part by part. Lore and memory lie inside building the prompt.
    pub fn lanes(&self) -> Vec<Span> {
        let span = |phase, from: f64, to: f64| Span { phase, from, long: (to - from).max(0.0) };
        let search = |phase, from, search: Search| span(phase, from, from + search.took);
        let mut lanes = vec![span(Phase::Prompt, 0.0, self.sent)];
        lanes.extend(self.lore.map(|lore| search(Phase::Lore, 0.0, lore)));
        let after = self.lore.map_or(0.0, |lore| lore.took);
        lanes.extend(self.memory.map(|memory| search(Phase::Memory, after, memory)));
        if self.outcome == Outcome::Failed && self.sent >= self.end {
            // It never went off.
            return lanes;
        }
        lanes.push(span(Phase::Waiting, self.sent, self.first().unwrap_or(self.end)));
        lanes.extend(self.thinking.map(|from| span(Phase::Thinking, from, self.writing.unwrap_or(self.end))));
        lanes.extend(self.writing.map(|from| span(Phase::Writing, from, self.end)));
        lanes
    }
}

impl Try {
    /// Where its time went, one part after the other.
    pub fn phases(&self) -> Vec<Span> {
        match (&self.trace, self.total) {
            (Some(trace), _) => {
                let mut lanes = trace.lanes();
                lanes.retain(|lane| !matches!(lane.phase, Phase::Lore | Phase::Memory));
                lanes
            }
            (None, Some(total)) => vec![Span { phase: Phase::Whole, from: 0.0, long: total }],
            (None, None) => Vec::new(),
        }
    }

    /// What a take says of itself. One without any times, like a greeting, was never a reply.
    fn of(message: &Message, take: usize, swipe: &Swipe, known: Option<&Known>) -> Option<Self> {
        let moment = |key| swipe.info.get(key).and_then(Value::as_str).and_then(milliseconds);
        let (started, finished) = (moment("gen_started"), moment("gen_finished"));
        let trace = swipe.extra("trace").and_then(Trace::read);
        let between = || Some((finished? - started?) as f64);
        let total = trace.map(|trace| trace.end).or_else(between).filter(|total| *total >= 0.0)?;
        let number = |key| swipe.extra(key).and_then(Value::as_u64);
        let counted = swipe.extra("usage_reported").is_some_and(wackchatter_story::js::truthy);
        Some(Self {
            key: generation(swipe).map_or_else(|| format!("{}:{take}", message.id).into(), Into::into),
            take: Some(take),
            yours: false,
            at: started.or(finished),
            total: Some(total),
            outcome: trace.map_or_else(
                || {
                    // From before times were kept. The provider's own word still tells of its filter.
                    if swipe.filtered() {
                        Outcome::Filtered
                    } else if swipe.cut_short() {
                        Outcome::Cut
                    } else {
                        Outcome::Finished
                    }
                },
                |trace| trace.outcome,
            ),
            trace,
            failure: None,
            model: swipe.model().map(Into::into).or_else(|| known.map(|known| Arc::clone(&known.model))),
            read: number("prompt_tokens")
                .map(|count| Tokens { count, guessed: false })
                .or_else(|| known.map(Known::read)),
            written: number("token_count").map(|count| Tokens { count, guessed: !counted }),
            showing: take == message.selected(),
        })
    }

    /// One that left no take of its own.
    fn without(known: &Known) -> Self {
        let trace = known.end.as_ref().map(|(trace, _)| *trace);
        Self {
            key: Arc::clone(&known.id),
            take: None,
            yours: known.message.is_none(),
            at: Some(known.asked),
            total: trace.map(|trace| trace.end),
            outcome: trace.map_or(Outcome::Live, |trace| trace.outcome),
            trace,
            failure: known.end.as_ref().and_then(|(_, failure)| failure.clone()),
            model: Some(Arc::clone(&known.model)),
            read: Some(known.read()),
            written: None,
            showing: false,
        }
    }
}

impl Known {
    fn read(&self) -> Tokens {
        Tokens { count: self.tokens as u64, guessed: true }
    }
}

impl Turn {
    fn new(mut tries: Vec<Try>) -> Self {
        tries.sort_by_key(|one| one.at);
        let main = tries
            .iter()
            .position(|one| one.outcome == Outcome::Live)
            .or_else(|| tries.iter().position(|one| one.showing))
            .unwrap_or(tries.len() - 1);
        Self { number: None, tries, main }
    }

    pub fn main(&self) -> &Try {
        &self.tries[self.main]
    }

    /// When the first of it was asked for.
    fn at(&self) -> Option<i64> {
        self.tries[0].at
    }
}

/// Every reply in a chat, the oldest first. `replaced` is the message that a reply is taking the
/// place of, and `session` everything this session still knows of.
pub(crate) fn turns(messages: &[Message], replaced: Option<&str>, session: &[&Known]) -> Vec<Turn> {
    let there = || messages.iter().filter(|message| Some(&*message.id) != replaced);
    let mut turns = Vec::new();
    // Whatever became a take is listed as that.
    let mut left: Vec<&Known> = session.to_vec();
    for message in there().filter(|message| !message.yours) {
        let mut tries = Vec::new();
        for (take, swipe) in message.swipes().iter().enumerate() {
            let known = generation(swipe).and_then(|id| left.iter().position(|known| *known.id == *id));
            let known = known.map(|at| left.remove(at));
            tries.extend(Try::of(message, take, swipe, known));
        }
        left.retain(|known| {
            let here = known.message.as_ref() == Some(&message.id);
            if here {
                tries.push(Try::without(known));
            }
            !here
        });
        if !tries.is_empty() {
            turns.push(Turn::new(tries));
        }
    }
    let (live, ended): (Vec<_>, Vec<_>) = left.into_iter().partition(|known| known.end.is_none());
    // One that is written for you goes nowhere, so there is nothing to show until it is there.
    turns.extend(
        live.into_iter().filter(|known| known.message.is_some()).map(|known| Turn::new(vec![Try::without(known)])),
    );
    for (n, turn) in turns.iter_mut().enumerate() {
        turn.number = Some(n + 1);
    }
    // Then the ones that left no message at all, each where it was in time.
    for known in ended {
        let turn = Turn::new(vec![Try::without(known)]);
        let at = turns.iter().position(|other| other.at() > turn.at()).unwrap_or(turns.len());
        turns.insert(at, turn);
    }
    turns
}

/// The id a take's reply went by.
fn generation(swipe: &Swipe) -> Option<&str> {
    swipe.extra("generation_id").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wackchatter_story::js;

    use super::*;

    const START: i64 = 1_793_966_400_000;

    fn trace(change: &Value) -> Value {
        let mut trace = json!({ "sent": 300, "thinking": 1300, "writing": 4300, "end": 7300, "outcome": "finished" });
        for (key, value) in change.as_object().unwrap() {
            trace[key] = value.clone();
        }
        trace
    }

    fn take(info: Value) -> Swipe {
        let mut info = info;
        for key in ["gen_started", "gen_finished"] {
            if let Some(ms) = info.get(key).and_then(Value::as_i64) {
                info[key] = js::date(START + ms).into();
            }
        }
        let Value::Object(info) = info else { unreachable!() };
        Swipe { text: "text".into(), info }
    }

    fn reply(id: &str, takes: Vec<Swipe>, showing: usize) -> Message {
        let mut takes = takes.into_iter();
        let mut message = Message::new(id, "Mika", false, takes.next().unwrap());
        takes.for_each(|take| message.push(take));
        message.select(showing);
        message
    }

    fn known(id: &str, message: Option<&str>, asked: i64, end: Option<Value>) -> Known {
        Known {
            id: id.into(),
            message: message.map(Into::into),
            asked: START + asked,
            model: "made/up".into(),
            tokens: 1200,
            end: end.map(|end| (Trace::read(&end).unwrap(), Some("No such model.".into()))),
        }
    }

    fn chat() -> [Message; 5] {
        let greeting = reply("g", vec![take(json!({}))], 0);
        let old = reply("r1", vec![take(json!({ "gen_started": 1000, "gen_finished": 7200 }))], 0);
        let stopped = trace(&json!({ "outcome": "stopped", "end": 3000 }));
        let traced = vec![
            take(json!({ "gen_started": 20000, "extra": { "generation_id": "a", "trace": stopped } })),
            take(json!({ "gen_started": 30000, "extra": { "generation_id": "b", "trace": trace(&json!({})),
                "prompt_tokens": 900, "token_count": 40, "usage_reported": true } })),
        ];
        let yours = |id| Message::new(id, "Wren", true, take(json!({})));
        [greeting, yours("u1"), old, yours("u2"), reply("r2", traced, 1)]
    }

    #[test]
    fn a_greeting_is_no_reply_and_an_old_reply_has_only_its_total() {
        let turns = turns(&chat(), None, &[]);
        let brief: Vec<_> = turns.iter().map(|turn| (turn.number, turn.main().total, turn.tries.len())).collect();
        assert_eq!(brief, [(Some(1), Some(6200.0), 1), (Some(2), Some(7300.0), 2)]);
        assert_eq!(turns[0].main().phases(), [Span { phase: Phase::Whole, from: 0.0, long: 6200.0 }]);
        assert_eq!((&*turns[0].main().key, &*turns[1].main().key), ("r1:0", "b"));
        assert_eq!(turns[1].tries[0].outcome, Outcome::Stopped);
        let main = turns[1].main();
        assert_eq!(main.read, Some(Tokens { count: 900, guessed: false }));
        assert_eq!(main.written, Some(Tokens { count: 40, guessed: false }));
    }

    #[test]
    fn a_try_that_left_no_message_is_listed_where_it_was_in_time() {
        let failed = trace(&json!({ "outcome": "failed", "thinking": null, "writing": null, "end": 900 }));
        let failed = known("f", Some("gone"), 10_000, Some(failed));
        let turns = turns(&chat(), None, &[&failed]);
        assert_eq!(turns.iter().map(|turn| turn.number).collect::<Vec<_>>(), [Some(1), None, Some(2)]);
        let one = turns[1].main();
        assert_eq!((one.outcome, one.failure.as_deref()), (Outcome::Failed, Some("No such model.")));
        assert_eq!(one.read, Some(Tokens { count: 1200, guessed: true }));

        // Your own next message is one of these, and is only listed once it is there.
        let yours = known("y", None, 40_000, Some(trace(&json!({}))));
        let listed = super::turns(&chat(), None, &[&yours]);
        assert!(listed.last().unwrap().main().yours && listed.len() == 3);
        assert_eq!(super::turns(&chat(), None, &[&known("y", None, 40_000, None)]).len(), 2);
    }

    #[test]
    fn a_reply_that_is_written_is_live_wherever_it_goes() {
        let live = |message| known("l", Some(message), 40_000, None);
        // Of its own.
        let new = turns(&chat(), None, &[&live("r3")]);
        assert_eq!((new.len(), new[2].number, new[2].main().outcome), (3, Some(3), Outcome::Live));
        assert_eq!((new[2].main().total, new[2].main().trace), (None, None));
        // Another take, on its message.
        let another = turns(&chat(), None, &[&live("r2")]);
        assert_eq!((another.len(), another[1].tries.len(), another[1].main().outcome), (2, 3, Outcome::Live));
        // In place of one, which is gone from the list as it is from the chat.
        let instead = turns(&chat(), Some("r2"), &[&live("r3")]);
        assert_eq!((instead.len(), instead[1].number, instead[1].main().outcome), (2, Some(2), Outcome::Live));
    }

    #[test]
    fn a_reply_the_provider_filtered_says_so() {
        let filtered = take(json!({ "gen_started": 50000, "gen_finished": 53000,
            "extra": { "generation_id": "c", "finish_reason": "content_filter" } }));
        let cut = take(json!({ "gen_started": 50000, "gen_finished": 53000, "extra": { "truncated": true } }));
        for (take, outcome) in [(filtered, Outcome::Filtered), (cut, Outcome::Cut)] {
            assert_eq!(turns(&[reply("r4", vec![take], 0)], None, &[])[0].main().outcome, outcome);
        }
    }

    #[test]
    fn a_reply_is_split_at_its_marks() {
        let trace =
            Trace::read(&trace(&json!({ "lore": { "ms": 12, "fired": 3 }, "memory": { "ms": 180.5, "recalled": 5 } })));
        let lanes: Vec<_> = trace.unwrap().lanes().iter().map(|lane| (lane.phase, lane.from, lane.long)).collect();
        assert_eq!(
            lanes,
            [
                (Phase::Prompt, 0.0, 300.0),
                (Phase::Lore, 0.0, 12.0),
                (Phase::Memory, 12.0, 180.5),
                (Phase::Waiting, 300.0, 1000.0),
                (Phase::Thinking, 1300.0, 3000.0),
                (Phase::Writing, 4300.0, 3000.0),
            ]
        );
        let unsent = json!({ "sent": 40, "end": 40, "outcome": "failed" });
        assert_eq!(Trace::read(&unsent).unwrap().lanes().len(), 1);
        assert_eq!(Trace::read(&json!({ "sent": 40 })), None);
    }
}
