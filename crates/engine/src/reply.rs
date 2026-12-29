//! A reply, from the moment it is asked for to what is kept of it.
//!
//! It is written on another thread, and the chat it belongs to doesn't change until it has ended.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use wackchatter_story::chat::{Place, Reply, ended};
use wackchatter_story::js;
use wackchatter_story::prompt::Kind;
use wackchatter_story::random::Random;
use wackchatter_story::tokens::Counter;
use wackcore::providers::{Arrivals, MAX_ATTEMPTS, RetryNotice, answer_with_retry};
use wackcore::{Answer, Block, Delta, Details, Response, StopReason, Usage};

use crate::cast::Ready;
use crate::cocreator::Outcome;
use crate::ledger::Used;
use crate::model::{Model, Outgoing};
use crate::transcript::Again;

/// What a provider reads of a request, as each of them calls it.
const READ: [&str; 5] = ["system", "systemInstruction", "tools", "messages", "contents"];

/// How often it is told that there is more. A screen shows sixty pictures a second, and nobody sees
/// what happens between two.
pub(crate) const BEAT: Duration = Duration::from_millis(16);

/// Where a reply lands as it comes in.
#[derive(Debug, Default)]
pub(crate) struct Arriving {
    so_far: Mutex<Arrived>,
    news: Notify,
}

/// What there is of a reply.
#[derive(Clone, Debug, Default)]
pub(crate) struct Arrived {
    pub text: String,
    pub thoughts: String,
    /// When the first of each came. Thoughts after the first words keep nobody waiting, so they
    /// have no time of their own.
    pub thinking: Option<Instant>,
    pub writing: Option<Instant>,
    pub details: Option<Details>,
    /// The last time it had to be asked for again.
    pub again: Option<Again>,
}

impl Arrived {
    /// How often it was asked for until `now`, when once wasn't enough.
    fn tries(&self, now: Instant) -> Option<u32> {
        let again = self.again.as_ref()?;
        Some(again.attempt - u32::from(again.at > now)).filter(|tries| *tries > 1)
    }
}

impl Arriving {
    fn lock(&self) -> MutexGuard<'_, Arrived> {
        self.so_far.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn so_far(&self) -> Arrived {
        self.lock().clone()
    }

    fn again(&self, notice: RetryNotice) {
        let RetryNotice { attempt, max_attempts: of, wait, reason } = notice;
        self.lock().again = Some(Again { attempt, of, at: Instant::now() + wait, why: reason.into() });
        self.news.notify_one();
    }
}

impl Arrivals for Arriving {
    fn delta(&self, delta: Delta) {
        {
            let mut so_far = self.lock();
            match delta {
                Delta::Text(text) if !text.is_empty() => {
                    so_far.writing.get_or_insert_with(Instant::now);
                    so_far.text.push_str(&text);
                }
                Delta::Thinking(text) if !text.is_empty() => {
                    if so_far.writing.is_none() {
                        so_far.thinking.get_or_insert_with(Instant::now);
                    }
                    so_far.thoughts.push_str(&text);
                }
                _ => return,
            }
        }
        self.news.notify_one();
    }

    fn details(&self, details: &Details) {
        self.lock().details = Some(details.clone());
    }
}

/// How a reply came to its end.
#[derive(Debug)]
pub(crate) enum End {
    Whole(Box<Answer>),
    Stopped,
    /// Why, in words for whoever is waiting for it.
    Failed(String),
}

/// Asks for a reply and waits until it has ended. A provider that fails before any of it came is asked
/// again, for about a minute. `tell` hears of news, no more often than is worth drawing.
pub(crate) async fn listen(
    model: &Model,
    outgoing: &Outgoing,
    arriving: &Arriving,
    stop: &CancellationToken,
    tell: impl Fn(),
) -> End {
    let news = async {
        loop {
            arriving.news.notified().await;
            tell();
            tokio::time::sleep(BEAT).await;
        }
    };
    let Outgoing { request, extras } = outgoing;
    let again = |notice| arriving.again(notice);
    tokio::select! {
        biased;
        () = stop.cancelled() => End::Stopped,
        answer = answer_with_retry(model.provider(), request, extras, arriving, &again, MAX_ATTEMPTS, None) => match answer {
            Ok(answer) => End::Whole(Box::new(answer)),
            Err(error) => End::Failed(error.message),
        },
        never = news => never,
    }
}

/// A reply that is being written, and all that will be wanted once it has ended.
#[derive(Debug)]
pub(crate) struct Writing {
    /// What it goes by in its chat and in the usage log.
    pub id: String,
    /// Different for every reply since the app was started.
    pub number: u64,
    pub kind: Kind,
    /// Where it goes. Your own next message goes into the composer, and has none.
    pub place: Option<Place>,
    /// What it goes on from, and what joins the two.
    before: String,
    pub join: String,
    /// Nobody wants to read it before it is finished.
    pub whole: bool,
    /// When it was asked for, by the clock that is only good for lengths of time and by the other.
    pub began: Instant,
    pub started: i64,
    pub arriving: Arc<Arriving>,
    pub stop: CancellationToken,
    pub asked: Option<Asked>,
}

/// What was asked, and of whom.
#[derive(Clone)]
pub(crate) struct Asked {
    pub model: Arc<Model>,
    pub preset: Option<String>,
    pub ready: Arc<Ready>,
    pub sent: Instant,
}

impl std::fmt::Debug for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Asked").field("model", &self.model.id()).field("sent", &self.sent).finish_non_exhaustive()
    }
}

/// What is left of a reply that has ended.
#[derive(Debug)]
pub(crate) struct Settled {
    pub reply: Reply,
    /// Why it isn't what was asked for, when neither the person nor the model wanted that.
    pub trouble: Option<String>,
    /// What it used. `None` when nothing came of it and nothing is known.
    pub used: Option<Used>,
}

/// How a reply's end is written down.
struct Verdict {
    /// The provider's word for it, unless it was an ordinary one.
    word: Option<String>,
    /// It could have gone on.
    cut: bool,
    outcome: &'static str,
}

/// What came of a request, by the time that there will be no more of it.
struct Came {
    text: String,
    verdict: Verdict,
    /// Why it isn't what was asked for, when neither the person nor the model wanted that.
    trouble: Option<String>,
    others: Vec<Response>,
    details: Details,
}

impl Came {
    fn of(end: End, arrived: &Arrived) -> Self {
        let seen = arrived.details.clone().unwrap_or_default();
        let broken_off = |outcome, trouble| Self {
            text: arrived.text.clone(),
            verdict: Verdict::broken_off(outcome),
            trouble,
            others: Vec::new(),
            details: seen,
        };
        let mut came = match end {
            End::Whole(answer) => {
                let Answer { response, others, details } = *answer;
                let verdict = Verdict::of(&response.stop, details.stop.as_deref());
                Self { text: response.message.text(), verdict, trouble: None, others, details }
            }
            End::Stopped => broken_off("stopped", None),
            End::Failed(why) => broken_off("failed", Some(why)),
        };
        if js::trim(&came.text).is_empty() && js::trim(&arrived.thoughts).is_empty() {
            let why = match came.verdict.outcome {
                "finished" | "length" => Some("The model sent an empty reply."),
                "filtered" => Some("The provider's safety filter stopped this reply before it began."),
                _ => None,
            };
            came.trouble = came.trouble.or_else(|| why.map(Into::into));
        }
        came
    }
}

/// A request, as far as the usage log is concerned.
pub(crate) struct Sent<'a> {
    pub id: &'a str,
    pub feature: &'static str,
    pub model: &'a Model,
    pub outgoing: &'a Outgoing,
    pub at: Instant,
}

/// Something a model is asked for that is no reply in a chat, while nobody has the answer yet.
pub(crate) struct Errand {
    pub id: String,
    /// One of the same row of numbers as [`Writing::number`].
    pub number: u64,
    /// What the usage log calls it.
    pub feature: &'static str,
    pub model: Arc<Model>,
    pub outgoing: Arc<Outgoing>,
    pub sent: Instant,
    pub arriving: Arc<Arriving>,
    pub stop: CancellationToken,
}

impl Errand {
    pub fn new(feature: &'static str, model: Arc<Model>, outgoing: Outgoing) -> Self {
        Self {
            id: Random::new().uuid(),
            number: next(),
            feature,
            model,
            outgoing: Arc::new(outgoing),
            sent: Instant::now(),
            arriving: Arc::default(),
            stop: CancellationToken::new(),
        }
    }

    /// What the model answered, or why there is no answer, and what it used.
    pub fn settle(&self, end: End, now: i64, counter: &Counter) -> (Result<String, String>, Option<Used>) {
        let Finished { text, trouble, cut, used, .. } = self.finish(end, now, counter);
        // Half of an answer to a question is none.
        let cut = || cut.then(|| "The reply was cut short by the provider.".to_owned());
        let answer = match trouble.or_else(cut) {
            Some(why) => Err(why),
            None => Ok(text),
        };
        (answer, used)
    }

    /// The same where whatever came of it is worth reading.
    pub fn finish(&self, end: End, now: i64, counter: &Counter) -> Finished {
        let ended_at = Instant::now();
        let arrived = self.arriving.so_far();
        let came = Came::of(end, &arrived);
        let Self { id, feature, model, outgoing, sent, .. } = self;
        let sent = Sent { id, feature, model, outgoing, at: *sent };
        let used = sent.used(&arrived, &came.text, &came.details, &came.verdict, (ended_at, now), counter);
        let counted = came.details.usage.filter(|usage| usage.context_tokens() > 0);
        Finished {
            read: counted.map(|usage| usage.context_tokens()),
            text: came.text,
            trouble: came.trouble,
            cut: came.verdict.cut,
            used,
        }
    }
}

/// What came of an errand.
pub(crate) struct Finished {
    pub text: String,
    /// Why it isn't what was asked for.
    pub trouble: Option<String>,
    /// The model could have gone on.
    pub cut: bool,
    /// How many tokens the provider says it read, out of its cache included.
    pub read: Option<u64>,
    pub used: Option<Used>,
}

/// A number nothing else a model was asked for has, since the app was started.
pub(crate) fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Writing {
    /// `before` is what it goes on from. Any other reply starts with nothing.
    pub fn new(kind: Kind, place: Option<Place>, before: String, now: i64) -> Self {
        Self {
            id: Random::new().uuid(),
            number: next(),
            kind,
            place,
            before,
            join: String::new(),
            whole: false,
            began: Instant::now(),
            started: now,
            arriving: Arc::default(),
            stop: CancellationToken::new(),
            asked: None,
        }
    }

    /// All of the message as it stands, going by what has come of the reply.
    pub fn text(&self, arrived: &str) -> String {
        let Self { before, join, .. } = self;
        if arrived.is_empty() || before.is_empty() {
            format!("{before}{arrived}")
        } else {
            format!("{before}{join}{arrived}")
        }
    }

    /// Makes of it what is kept.
    pub fn settle(&self, end: End, now: i64, counter: &Counter) -> Settled {
        let ended_at = Instant::now();
        let arrived = self.arriving.so_far();
        let Came { text, verdict, trouble, others, details } = Came::of(end, &arrived);
        let (said, thought) = (!js::trim(&text).is_empty(), !js::trim(&arrived.thoughts).is_empty());
        let nothing = !said && !thought;

        let trace = self.trace(&arrived, &details, ended_at, verdict.outcome);
        let others: Vec<_> = others
            .into_iter()
            .map(|other| {
                let thoughts: String = other.message.content.iter().filter_map(thinking).collect();
                (other.message.text(), thoughts, Verdict::of(&other.stop, None))
            })
            .filter(|(text, ..)| !js::trim(text).is_empty())
            .collect();
        // One count for several replies says nothing about any of them.
        let counted = details.usage.filter(|_| others.is_empty() && verdict.is_the_end());

        let known = self.known(&details);
        let mut extra = known.clone();
        if let Some(usage) = details.usage.filter(|usage| usage.context_tokens() > 0) {
            extra.insert("prompt_tokens".into(), usage.context_tokens().into());
            // No word about the cache isn't the same as a miss.
            if details.cache_reported {
                extra.insert("cached_tokens".into(), usage.cache_read.into());
            }
        }
        if thought {
            extra.insert("reasoning".into(), arrived.thoughts.as_str().into());
        }
        let tokens = counted.map_or_else(|| counter.text(&text) as u64, |usage| usage.output);
        extra.insert("token_count".into(), tokens.into());
        extra.insert("generation_id".into(), self.id.as_str().into());
        if counted.is_some() {
            extra.insert("usage_reported".into(), true.into());
        }
        extra.insert("trace".into(), trace.clone());
        ended(&mut extra, verdict.word.as_deref(), verdict.cut);

        let others = others.into_iter().map(|(text, thoughts, verdict)| {
            let mut extra = known.clone();
            if !thoughts.is_empty() {
                extra.insert("reasoning".into(), thoughts.into());
            }
            extra.insert("token_count".into(), counter.text(&text).into());
            extra.insert("trace".into(), trace.clone());
            ended(&mut extra, verdict.word.as_deref(), verdict.cut);
            (text, extra)
        });
        let reply = Reply {
            // Nothing new means nothing at all: a message that was to go on stays as it is.
            text: if nothing { String::new() } else { self.text(if said { &text } else { "" }) },
            started: js::date(self.started),
            finished: js::date(now),
            others: others.collect(),
            extra,
        };
        let feature = if self.kind == Kind::Impersonate { "impersonate" } else { "chat" };
        let used = self.asked.as_ref().and_then(|asked| {
            let (model, outgoing) = (&asked.model, &asked.ready.outgoing);
            let sent = Sent { id: &self.id, feature, model, outgoing, at: asked.sent };
            sent.used(&arrived, &text, &details, &verdict, (ended_at, now), counter)
        });
        Settled { reply, trouble, used }
    }

    /// What is true of every reply a request brings.
    fn known(&self, details: &Details) -> Map<String, Value> {
        let mut known = Map::new();
        let Some(asked) = &self.asked else { return known };
        let connection = asked.model.connection();
        known.insert("api".into(), connection.kind.word().into());
        known.insert("model".into(), details.model.as_deref().unwrap_or(asked.model.id()).into());
        known.insert("connection_id".into(), connection.id.as_str().into());
        if let Some(preset) = &asked.preset {
            known.insert("preset_id".into(), preset.as_str().into());
        }
        known
    }

    /// How long each part of it took, in milliseconds from when it was asked for.
    fn trace(&self, arrived: &Arrived, details: &Details, end: Instant, outcome: &str) -> Value {
        let at = |moment: Instant| milliseconds(moment.saturating_duration_since(self.began));
        let mut trace = Map::new();
        let mut note = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                trace.insert(name.into(), value);
            }
        };
        let asked = self.asked.as_ref();
        note("sent", Some(at(asked.map_or(end, |asked| asked.sent)).into()));
        note("tries", arrived.tries(end).map(Value::from));
        note(
            "lore",
            asked.and_then(|asked| {
                let took = milliseconds(asked.ready.searched?);
                Some(json!({ "ms": took, "fired": asked.ready.lore.fired.len() }))
            }),
        );
        note("thinking", arrived.thinking.map(|first| at(first).into()));
        note("writing", arrived.writing.map(|first| at(first).into()));
        note("end", Some(at(end).into()));
        note("outcome", Some(outcome.into()));
        note("thinkingTokens", details.reasoning_tokens.filter(|tokens| *tokens > 0).map(Value::from));
        let cached = details.usage.map(|usage| usage.cache_read).filter(|tokens| *tokens > 0);
        note("cachedTokens", cached.map(Value::from));
        Value::Object(trace)
    }
}

impl Sent<'_> {
    /// The same for one of a Co-Creator's. `arrived` holds what it wrote into its calls as well.
    pub fn tally(
        &self,
        arrived: &Arrived,
        outcome: Outcome,
        details: &Details,
        now: i64,
        counter: &Counter,
    ) -> Option<Used> {
        let verdict = match outcome {
            Outcome::Finished => Verdict { word: None, cut: false, outcome: "finished" },
            Outcome::Stopped => Verdict::broken_off("stopped"),
            Outcome::Failed => Verdict::broken_off("failed"),
        };
        self.used(arrived, &arrived.text, details, &verdict, (Instant::now(), now), counter)
    }

    /// What goes in the usage log. What the provider didn't count is counted here, and marked.
    fn used(
        &self,
        arrived: &Arrived,
        text: &str,
        details: &Details,
        verdict: &Verdict,
        (end, now): (Instant, i64),
        counter: &Counter,
    ) -> Option<Used> {
        let reported = details.usage.filter(|usage| *usage != Usage::default());
        if reported.is_none() && js::trim(text).is_empty() && js::trim(&arrived.thoughts).is_empty() {
            return None;
        }
        let usage = reported.unwrap_or_default();
        // A provider counts as it goes, so before it has said that this is the end, what it wrote
        // may be more than it has counted.
        let written = reported.filter(|_| verdict.is_the_end() || details.stop.is_some()).map(|usage| usage.output);
        let read = (usage.context_tokens() > 0).then_some(usage.input);
        let first = arrived.thinking.into_iter().chain(arrived.writing).min();
        // The tries that came to nothing were requests of their own.
        let sent = arrived.again.as_ref().map_or(self.at, |again| again.at);
        let since = |moment: Instant| milliseconds(moment.saturating_duration_since(sent));
        let connection = self.model.connection();
        Some(Used {
            id: self.id.to_owned(),
            ts: js::date(now),
            feature: self.feature,
            outcome: match verdict.outcome {
                "stopped" => "cancelled",
                "failed" => "failed",
                _ => "completed",
            },
            provider: connection.kind.word(),
            provider_name: connection.name.clone(),
            connection_id: connection.id.clone(),
            model: details.model.clone().unwrap_or_else(|| self.model.id().to_owned()),
            input_tokens: read.unwrap_or_else(|| {
                let body = self.model.body(self.outgoing);
                let parts = READ.iter().filter_map(|part| body.get(part));
                parts.map(|part| counter.text(&js::stringify(part)) as u64).sum()
            }),
            output_tokens: written.unwrap_or_else(|| (counter.text(text) + counter.text(&arrived.thoughts)) as u64),
            reasoning_tokens: details.reasoning_tokens.unwrap_or(0),
            cache_read_tokens: usage.cache_read,
            cache_write_tokens: usage.cache_write,
            cost_usd: details.cost,
            duration_ms: since(end),
            ttft_ms: first.map(since),
            estimated: read.is_none() || written.is_none(),
            aborted: verdict.outcome == "stopped",
        })
    }
}

impl Verdict {
    fn of(stop: &StopReason, word: Option<&str>) -> Self {
        let said = |otherwise: &str| Some(word.unwrap_or(otherwise).to_owned());
        match stop {
            StopReason::EndTurn => Self { word: None, cut: false, outcome: "finished" },
            StopReason::MaxTokens => Self { word: said("length"), cut: true, outcome: "length" },
            StopReason::Refusal => Self { word: said("content_filter"), cut: false, outcome: "filtered" },
            StopReason::ToolUse => Self { word: said("tool_calls"), cut: false, outcome: "finished" },
            StopReason::Other(other) => Self { word: said(other), cut: false, outcome: "finished" },
        }
    }

    fn broken_off(outcome: &'static str) -> Self {
        Self { word: None, cut: true, outcome }
    }

    /// Whether the provider had said all it had to say.
    fn is_the_end(&self) -> bool {
        !matches!(self.outcome, "stopped" | "failed")
    }
}

fn thinking(block: &Block) -> Option<&str> {
    if let Block::Thinking { text, .. } = block { Some(text) } else { None }
}

fn milliseconds(time: Duration) -> u64 {
    (time.as_secs_f64() * 1000.0).round() as u64
}

#[cfg(test)]
mod tests {
    use wackchatter_library::{Connection, Kind};
    use wackchatter_story::tokens::Encoding;
    use wackcore::{Message, ToolDef};

    use super::*;

    /// Each has its own names for what it is sent.
    #[test]
    fn all_of_a_request_is_counted_when_the_provider_counts_nothing() {
        let counter = Counter::new(Encoding::of("gpt-6.1-sol", ""));
        let counted = |kind: Kind, id: &str, whole: bool| {
            let connection = Connection { kind, address: kind.address().into(), ..Connection::default() };
            let model = Model::new(&connection, None, id).unwrap();
            let mut outgoing = model.outgoing(crate::model::Thought::default(), "");
            outgoing.request.messages.push(Message::user("Put the lamp out. ".repeat(100)));
            if whole {
                outgoing.request = outgoing.request.system("Mind the stairs. ".repeat(100));
                outgoing.request.tools = vec![ToolDef::new("look", "Look around. ".repeat(100), json!({}))];
            }
            let sent = Sent { id: "g", feature: "chat", model: &model, outgoing: &outgoing, at: Instant::now() };
            let arrived = Arrived { text: "Dark.".into(), ..Arrived::default() };
            sent.tally(&arrived, Outcome::Finished, &Details::default(), 0, &counter).unwrap().input_tokens
        };
        for (kind, id) in [
            (Kind::Anthropic, "claude-opus-5-6"),
            (Kind::Google, "gemini-4-neon"),
            (Kind::Compatible, "gpt-6.1-sol"),
            (Kind::OpenRouter, "anthropic/claude-opus-5.6"),
        ] {
            let (said, whole) = (counted(kind, id, false), counted(kind, id, true));
            assert!(said > 400 && whole > said + 600, "{id}: {said} of {whole}");
        }
    }
}
