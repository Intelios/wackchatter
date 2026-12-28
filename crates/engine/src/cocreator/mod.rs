//! The Co-Creators: a model that works on a card or a preset together with a person.
//!
//! The conversation only ever grows. The draft is shown once, in full. After that the model's own
//! edits, and a note of what others did, keep it current, so all but the newest part of a request is
//! what the provider has read before and still has in its cache. When it gets long, a summary takes
//! the place of what is old and the draft is shown again as it is by then.
//!
//! The rest is what keeps a provider and a session's file from ever disagreeing: every call gets
//! exactly one answer, a reply is saved before its calls are run, and an edit is saved together with
//! its answer.

mod card;
mod desk;
pub(crate) mod older;
mod pen;
mod preset;
pub mod side;
#[cfg(test)]
mod tests;
mod thread;
mod tools;
mod words;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use wackchatter_story::draft::Draft;
use wackchatter_story::preset::{Effort, Preset};
use wackcore::agent::Compactor;
use wackcore::agent::compaction::compact_threshold;
use wackcore::providers::{Arrivals, DeltaSink, MAX_ATTEMPTS, next_wait};
use wackcore::{
    Answer, Delta, Details, ErrorKind, Extras, LlmError, Message, Provider, Request, Response, StopReason, ToolDef,
};

pub use desk::{By, Desk, Edit, Entry, Given, Mark, Result, Room};
pub use pen::Pen;
pub use thread::Turn;
pub use tools::{Reference, Test};
pub use words::{ANALYSIS, CARD};

use crate::model::{Model, Outgoing};

/// What is being worked on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Card,
    Preset,
}

impl Kind {
    fn thing(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::Preset => "preset",
        }
    }

    fn tools(self) -> Vec<ToolDef> {
        match self {
            Self::Card => card::tools(),
            Self::Preset => preset::tools(),
        }
    }

    fn show(self, draft: &Draft) -> String {
        match self {
            Self::Card => card::show(draft),
            Self::Preset => preset::show(draft),
        }
    }

    /// What somebody other than the model changed.
    fn news(self, seen: &Draft, now: &Draft) -> Vec<String> {
        match self {
            Self::Card => card::news(seen, now),
            Self::Preset => preset::news(seen, now),
        }
    }
}

/// Who answers, and how.
#[derive(Clone, Copy)]
pub struct Writer<'a> {
    pub model: &'a Model,
    /// The model's own, or a script in its place in a test.
    pub provider: &'a dyn Provider,
    pub effort: Effort,
    /// The preset whose samplers it writes with. Without one they are the provider's.
    pub sampling: Option<&'a Preset>,
}

/// What happens while a model works, for whoever is watching. What stays of it is in the desk.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A request goes off, the first of a reply or another try. Between [`Self::Folding`] and
    /// [`Self::Folded`] it is for the summary, and so is what comes of it.
    Asked(Arc<Outgoing>),
    /// More of what it says.
    Said(String),
    /// More of what it thinks before that.
    Thought(String),
    /// It begins to call a tool.
    Calling { call: String, tool: String },
    /// More of the JSON it calls it with.
    Writing { call: String, json: String },
    /// A call was run. What came of it is the desk's latest entry.
    Ran { call: String, edit: Option<u32>, failed: bool },
    /// The reply never came, or broke off. What there was of it is forgotten, and after `wait` it is
    /// asked for again.
    Again { attempt: u32, wait: Duration, why: String },
    /// The older part of the conversation is being summarised.
    Folding,
    /// It was, and the conversation goes on from there. Or it wasn't, for this reason.
    Folded(Result<()>),
    /// The last request is over, with what the provider said about it.
    Came { details: Details, outcome: Outcome },
}

/// How one request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    Stopped,
    Failed,
}

/// How a run ended, when nothing went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// It has said all it had to say.
    Done,
    Stopped,
    /// The reply ran into the model's own limit.
    CutOff,
    /// The model, or a filter in front of it, declined.
    Refused,
}

/// An example as a model is shown it, for counting.
pub(crate) fn example(card: &Reference) -> String {
    card::show(&card.draft)
}

type Tell<'a> = &'a (dyn Fn(Event) + Send + Sync);

/// Lets the model work until it has nothing left to do, however long that takes: only the person
/// stops it. They can go on changing the draft and undoing edits meanwhile, as the desk is never held
/// for longer than it takes to write something down.
pub async fn run(desk: &Mutex<Desk>, writer: &Writer<'_>, stop: &CancellationToken, tell: Tell<'_>) -> Result<Ending> {
    if std::mem::replace(&mut lock(desk).busy, true) {
        return Err(desk::BUSY.into());
    }
    let _busy = Busy(desk);
    let model = writer.model.id();
    lock(desk).settle()?;
    let mut may_fold = true;
    let mut worked = false;
    loop {
        if may_fold && due(desk, writer) {
            // It isn't full yet, so a summary that fails only costs the room it would have made.
            may_fold = fold(desk, writer, stop, tell).await.is_ok();
        }
        if stop.is_cancelled() {
            return Ok(Ending::Stopped);
        }
        let outgoing = {
            let mut desk = lock(desk);
            if !desk.waits_for_model() {
                return Ok(Ending::Done);
            }
            desk.brief()?;
            Arc::new(desk.asking(writer))
        };
        let answer = match ask(writer, &outgoing, stop, tell).await {
            Ok(answer) => answer,
            Err(broken) => {
                let may_fold_now = may_fold && lock(desk).sums_up();
                if may_fold_now && broken.error.as_ref().is_some_and(|error| error.kind == ErrorKind::ContextOverflow) {
                    may_fold = false;
                    fold(desk, writer, stop, tell).await?;
                    continue;
                }
                if !broken.said.trim().is_empty() {
                    lock(desk).reply(Message::assistant(broken.said), model, None, true)?;
                }
                return broken.error.map_or(Ok(Ending::Stopped), |error| Err(error.message));
            }
        };

        let (message, usage) = (answer.response.message, answer.response.usage);
        let said = message.text();
        if answer.response.stop == StopReason::Refusal {
            if !said.trim().is_empty() {
                lock(desk).reply(Message::assistant(said), model, usage, true)?;
            }
            return Ok(Ending::Refused);
        }
        let calls: Vec<_> =
            message.tool_uses().map(|(id, tool, input)| (id.to_owned(), tool.to_owned(), input.clone())).collect();
        if calls.is_empty() && said.trim().is_empty() {
            // With its work done, a model may have nothing to add.
            return if worked { Ok(Ending::Done) } else { Err("The model sent an empty reply.".into()) };
        }
        let cut_off = answer.response.stop == StopReason::MaxTokens;
        lock(desk).reply(message, model, usage, cut_off)?;
        if calls.is_empty() {
            return Ok(if cut_off { Ending::CutOff } else { Ending::Done });
        }
        worked = true;
        if cut_off {
            // Nobody can tell which of them are whole.
            lock(desk)
                .refuse("Your reply was cut off before this call was whole, so nothing was done. Do less at once.")?;
            continue;
        }
        for (call, tool, input) in calls {
            if stop.is_cancelled() {
                lock(desk).refuse("The user stopped you before this ran, so nothing was done.")?;
                return Ok(Ending::Stopped);
            }
            let (edit, failed) = lock(desk).run(&call, &tool, &input)?;
            tell(Event::Ran { call, edit, failed });
        }
    }
}

/// Has what was said so far summed up, because somebody asked for it.
pub async fn sum_up(
    desk: &Mutex<Desk>,
    writer: &Writer<'_>,
    stop: &CancellationToken,
    tell: Tell<'_>,
) -> Result<Ending> {
    if std::mem::replace(&mut lock(desk).busy, true) {
        return Err(desk::BUSY.into());
    }
    let _busy = Busy(desk);
    lock(desk).settle()?;
    if !lock(desk).can_fold() {
        return Err("There is nothing to sum up yet.".into());
    }
    let folded = fold(desk, writer, stop, tell).await;
    if stop.is_cancelled() { Ok(Ending::Stopped) } else { folded.map(|()| Ending::Done) }
}

/// The desk is the model's until this is dropped, however the run ends.
struct Busy<'a>(&'a Mutex<Desk>);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        lock(self.0).busy = false;
    }
}

/// A panic elsewhere leaves nothing half done in there: the file is written first.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A reply that never got to its end.
struct Broken {
    /// What it had said by then.
    said: String,
    /// `None` when somebody stopped it.
    error: Option<LlmError>,
}

/// Passes on what arrives, and keeps what would be missed if nothing more did.
struct Watch<'a> {
    tell: Tell<'a>,
    said: Mutex<String>,
    used: Mutex<Option<Details>>,
}

impl<'a> Watch<'a> {
    fn new(tell: Tell<'a>) -> Self {
        Self { tell, said: Mutex::default(), used: Mutex::default() }
    }
}

impl Arrivals for Watch<'_> {
    fn delta(&self, delta: Delta) {
        (self.tell)(match delta {
            Delta::Text(text) => {
                lock(&self.said).push_str(&text);
                Event::Said(text)
            }
            Delta::Thinking(text) => Event::Thought(text),
            Delta::ToolStart { id, name } => Event::Calling { call: id, tool: name },
            Delta::ToolInput { id, json } => Event::Writing { call: id, json },
        });
    }

    fn details(&self, details: &Details) {
        *lock(&self.used) = Some(details.clone());
    }
}

/// Asks once, and tells of that and of what came of it. `None` when somebody stopped it.
async fn once(
    provider: &dyn Provider,
    outgoing: &Arc<Outgoing>,
    watch: &Watch<'_>,
    stop: &CancellationToken,
) -> Option<Result<Answer, LlmError>> {
    (watch.tell)(Event::Asked(Arc::clone(outgoing)));
    let answer = tokio::select! {
        biased;
        () = stop.cancelled() => None,
        answer = provider.answer(&outgoing.request, &outgoing.extras, watch) => Some(answer),
    };
    // One that broke off was paid for too.
    (watch.tell)(Event::Came {
        details: lock(&watch.used).take().unwrap_or_default(),
        outcome: match &answer {
            Some(Ok(_)) => Outcome::Finished,
            Some(Err(_)) => Outcome::Failed,
            None => Outcome::Stopped,
        },
    });
    answer
}

/// Asks for a reply, and again when it fails to come for a reason that may pass.
async fn ask(
    writer: &Writer<'_>,
    outgoing: &Arc<Outgoing>,
    stop: &CancellationToken,
    tell: Tell<'_>,
) -> Result<Answer, Broken> {
    let mut attempt = 1;
    loop {
        let watch = Watch::new(tell);
        let answer = once(writer.provider, outgoing, &watch, stop).await;
        let said = std::mem::take(&mut *lock(&watch.said));
        match answer {
            Some(Ok(answer)) => return Ok(answer),
            None => return Err(Broken { said, error: None }),
            Some(Err(error)) if attempt < MAX_ATTEMPTS && error.retryable() => {
                let wait = next_wait(attempt, error.retry_after);
                attempt += 1;
                tell(Event::Again { attempt, wait, why: error.message });
                tokio::select! {
                    () = stop.cancelled() => return Err(Broken { said: String::new(), error: None }),
                    () = tokio::time::sleep(wait) => {}
                }
            }
            Some(Err(error)) => return Err(Broken { said, error: Some(error) }),
        }
    }
}

/// Whether the conversation has outgrown the model, and a summary would make room. When it is the
/// draft that fills it, one after the other would be paid for and none would help.
fn due(desk: &Mutex<Desk>, writer: &Writer<'_>) -> bool {
    let Some(window) = writer.model.context() else { return false };
    let desk = lock(desk);
    let context = desk.context();
    desk.sums_up() && context >= compact_threshold(window) && context.saturating_sub(desk.beginning()) >= window / 8
}

const STOPPED: &str = "It was stopped.";

/// A provider whose requests are told of. Whoever writes the summary asks by themselves, as often as it
/// takes, and all of that is paid for.
struct Overheard<'a> {
    provider: &'a dyn Provider,
    stop: &'a CancellationToken,
    tell: Tell<'a>,
}

#[async_trait]
impl Provider for Overheard<'_> {
    async fn stream(&self, request: &Request, deltas: DeltaSink<'_>) -> Result<Response, LlmError> {
        self.provider.stream(request, deltas).await
    }

    async fn answer(&self, request: &Request, extras: &Extras, arrivals: &dyn Arrivals) -> Result<Answer, LlmError> {
        let outgoing = Arc::new(Outgoing { request: request.clone(), extras: extras.clone() });
        let watch = Watch::new(self.tell);
        let answer = once(self.provider, &outgoing, &watch, self.stop).await;
        // Nobody reads along, but one that broke off half way isn't asked for again.
        let said = std::mem::take(&mut *lock(&watch.said));
        if !said.is_empty() {
            arrivals.delta(Delta::Text(said));
        }
        answer.unwrap_or_else(|| Err(LlmError::new(ErrorKind::Invalid, STOPPED)))
    }
}

/// Has the older part of the conversation summarised, and goes on from there.
async fn fold(desk: &Mutex<Desk>, writer: &Writer<'_>, stop: &CancellationToken, tell: Tell<'_>) -> Result<()> {
    let (kind, foldable, context) = {
        let desk = lock(desk);
        (desk.kind(), desk.foldable(), desk.context())
    };
    let Some(foldable) = foldable else {
        return Err("This is more than the model can hold at once. Pick one with a larger context.".into());
    };
    tell(Event::Folding);
    // Nobody knows the size of some models, only that this was too much for it.
    let window = writer.model.context().unwrap_or(context);
    let mut compactor = Compactor::new(writer.model.id(), window, words::remember(kind));
    compactor.keep_tokens = 0;
    compactor.output_limit = writer.model.most();
    compactor.extras = Some(writer.model.in_passing());
    let overheard = Overheard { provider: writer.provider, stop, tell };
    let summary = compactor.compact(&overheard, foldable.summary.as_deref(), &foldable.messages, &|_| {});
    let mut summary = std::pin::pin!(summary);
    let summary = tokio::select! {
        biased;
        summary = &mut summary => Some(summary),
        // A request that is out gets to say what it used. There is none while it waits to ask again.
        () = stop.cancelled() => tokio::select! {
            biased;
            summary = &mut summary => Some(summary),
            () = std::future::ready(()) => None,
        },
    };
    let folded = match summary {
        Some(Ok(Some(done))) => lock(desk).fold(done.summary, foldable.kept, done.usage),
        Some(Ok(None)) => Err("There is nothing to summarise.".into()),
        Some(Err(error)) => Err(error.message),
        None => Err(STOPPED.into()),
    };
    tell(Event::Folded(folded.clone()));
    folded
}
