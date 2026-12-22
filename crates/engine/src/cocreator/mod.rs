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
mod preset;
#[cfg(test)]
mod tests;
mod tools;
mod words;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use wackchatter_story::draft::Draft;
use wackchatter_story::preset::{Effort, Preset};
use wackcore::agent::Compactor;
use wackcore::agent::compaction::compact_threshold;
use wackcore::providers::{Arrivals, MAX_ATTEMPTS, next_wait};
use wackcore::{Answer, Delta, Details, ErrorKind, LlmError, Message, Provider, StopReason, ToolDef};

pub use desk::{By, Desk, Edit, Entry, Result};
pub use tools::{Reference, Test};
pub use words::CARD;

use crate::model::{Model, Outgoing};

/// What is being worked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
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
    /// What a provider says one request used.
    Used(Details),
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
    /// It has gone on for so long that somebody should have a look.
    Paused,
}

/// How many requests a model may make before it has to finish its turn.
const MOST_REQUESTS: usize = 30;

/// A conversation is summarised at this length even when a model could hold more. Every request
/// reads all of it again, and models get worse at following one long before they are full.
const LONG: u64 = 200_000;

type Tell<'a> = &'a (dyn Fn(Event) + Send + Sync);

/// Lets the model work until it has nothing left to do. The person can go on changing the draft and
/// undoing edits meanwhile: the desk is never held for longer than it takes to write something down.
pub async fn run(desk: &Mutex<Desk>, writer: &Writer<'_>, stop: &CancellationToken, tell: Tell<'_>) -> Result<Ending> {
    if std::mem::replace(&mut lock(desk).busy, true) {
        return Err(desk::BUSY.into());
    }
    let _turn = Turn(desk);
    let model = writer.model.id();
    lock(desk).settle()?;
    let mut may_fold = true;
    let mut worked = false;
    for _ in 0..MOST_REQUESTS {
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
            desk.asking(writer)
        };
        let answer = match ask(writer, &outgoing, stop, tell).await {
            Ok(answer) => answer,
            Err(broken) => {
                if may_fold && broken.error.as_ref().is_some_and(|error| error.kind == ErrorKind::ContextOverflow) {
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
    Ok(Ending::Paused)
}

/// The desk is the model's until this is dropped, however the run ends.
struct Turn<'a>(&'a Mutex<Desk>);

impl Drop for Turn<'_> {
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

/// Asks for a reply, and again when it fails to come for a reason that may pass.
async fn ask(
    writer: &Writer<'_>,
    outgoing: &Outgoing,
    stop: &CancellationToken,
    tell: Tell<'_>,
) -> Result<Answer, Broken> {
    let mut attempt = 1;
    loop {
        let watch = Watch { tell, said: Mutex::default(), used: Mutex::default() };
        let answer = tokio::select! {
            biased;
            () = stop.cancelled() => None,
            answer = writer.provider.answer(&outgoing.request, &outgoing.extras, &watch) => Some(answer),
        };
        // One that broke off was paid for too.
        if let Some(used) = lock(&watch.used).take() {
            tell(Event::Used(used));
        }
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

fn due(desk: &Mutex<Desk>, writer: &Writer<'_>) -> bool {
    writer.model.context().is_some_and(|window| lock(desk).context() >= compact_threshold(window.min(LONG)))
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
    let window = writer.model.context().unwrap_or(context).min(LONG);
    let mut compactor = Compactor::new(writer.model.id(), window, words::remember(kind));
    compactor.keep_tokens = 0;
    // How hard to think is left to the model: it was picked for designing, not for this.
    compactor.extras = Some(writer.model.converse(Effort::Auto, None, "").extras);
    let summary = compactor.compact(writer.provider, foldable.summary.as_deref(), &foldable.messages, &|_| {});
    let folded = tokio::select! {
        biased;
        () = stop.cancelled() => Err("It was stopped.".into()),
        summary = summary => match summary {
            Ok(Some(done)) => lock(desk).fold(done.summary, foldable.kept, done.usage),
            Ok(None) => Err("There is nothing to summarise.".into()),
            Err(error) => Err(error.message),
        },
    };
    tell(Event::Folded(folded.clone()));
    folded
}
