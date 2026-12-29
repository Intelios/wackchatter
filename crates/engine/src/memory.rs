//! The memory of a chat as it is shown, and one that is being written.

use std::ops::Range;
use std::sync::Arc;

use serde_json::{Value, json};
use wackchatter_library::Settings;
use wackchatter_story::chat::Chat;
use wackchatter_story::memory::{self, Bit, Cast, Change, Coverage, Summary, Tick, Version, sections};
use wackchatter_story::preset::Preset;
use wackchatter_story::prompt::{self, Place, Role};
use wackchatter_story::tokens::Counter;

use crate::model::Model;
use crate::transcript::{milliseconds, unique};

/// What a chat has for a memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Summary,
    Nothing,
}

impl Kind {
    const ALL: [Self; 2] = [Self::Summary, Self::Nothing];

    /// What it is called in a chat's details and in the settings.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Summary => "classic",
            Self::Nothing => "off",
        }
    }

    fn read(word: Option<&Value>) -> Option<Self> {
        let word = word?.as_str()?;
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }

    /// What new chats have.
    pub(crate) fn starts(settings: &Settings) -> Self {
        Self::read(settings.get(MODE)).unwrap_or_default()
    }

    /// What a chat has. It says so itself, or it goes by the settings.
    pub(crate) fn of(chat: &Chat, settings: &Settings) -> Self {
        let kind = || Self::read(chat.metadata.get(MODE)).unwrap_or_else(|| Self::starts(settings));
        if had_nexus(chat) { Self::Nothing } else { kind() }
    }
}

/// Where the kind of a memory stands, in a chat's details and in the settings.
pub(crate) const MODE: &str = "memoryMode";

/// Whether a chat's memory was 3.3's Nexus, which there is none of here. What it knew stays in the
/// chat, and nothing reads it. Somebody who had one gets a summary only once they choose it.
pub(crate) fn had_nexus(chat: &Chat) -> bool {
    chat.metadata.get(MODE).is_some_and(|mode| mode == "nexus")
}

/// What kind of memory new chats have, how a summary is written, and where it goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Habits {
    pub starts: Kind,
    pub style: memory::Settings,
    pub place: Whereabouts,
}

/// Where a memory goes in a prompt, and what goes around it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Whereabouts {
    pub template: String,
    pub place: Place,
    /// How many messages from the end, when it goes among them. Kept while it goes somewhere else.
    pub depth: i64,
    pub role: Role,
}

impl Habits {
    pub(crate) fn read(settings: &Settings) -> Self {
        let summary = settings.get("summary").unwrap_or(&Value::Null);
        let memory = prompt::Memory::summary(&json!({ "text": "." }), summary);
        let around = memory.map(|memory| (memory.template, memory.place, memory.role)).unwrap_or_default();
        Self {
            starts: Kind::starts(settings),
            style: memory::Settings::read(summary),
            place: Whereabouts {
                template: around.0,
                place: around.1,
                depth: summary.get("depth").and_then(Value::as_i64).unwrap_or(2).clamp(0, 10_000),
                role: around.2,
            },
        }
    }
}

/// The memory of the chat on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub chat: Arc<str>,
    pub kind: Kind,
    /// It was 3.3's Nexus, and nobody has chosen another since.
    pub was_nexus: bool,
    /// What the summary says, and what it said before that, newest first. The first one always is
    /// what counts, and may be empty.
    pub versions: Vec<Recollection>,
    pub covers: Covers,
    /// Why there can't be another.
    pub blocked: Option<Arc<str>>,
}

/// A version of a summary, taken apart for whoever reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recollection {
    pub text: Arc<str>,
    pub sections: Vec<Section>,
    /// How many messages it holds, if that was written down.
    pub holds: Option<usize>,
    pub written: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub title: Option<Arc<str>>,
    pub body: Arc<str>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// One of a list, rather than a sentence of its own.
    pub item: bool,
    pub text: Arc<str>,
    pub bits: Vec<(Range<usize>, Bit)>,
    /// What became of it since the version before.
    pub change: Option<Change>,
}

/// Where the messages of a chat stand with its summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Covers {
    /// Every message, in order.
    pub ticks: Vec<Tick>,
    /// Those in a row that stand the same.
    pub runs: Vec<(Tick, usize)>,
    /// How many messages there are up to the last one the summary hides.
    pub cut: usize,
    pub inside: usize,
    pub fresh: usize,
    pub changed: usize,
    pub hidden: usize,
    /// What the summary takes in a prompt, and what it spares by hiding messages.
    pub tokens: usize,
    pub spares: usize,
}

impl Recollection {
    fn new(version: &Version, before: Option<&Version>) -> Self {
        let parts = sections(&version.text);
        let changes = before.map(|before| memory::changes(&parts, &sections(&before.text)));
        let section = |(n, section): (usize, &memory::Section)| {
            let line = |(at, line): (usize, memory::Line)| {
                let (text, bits) = line.drawn();
                let change = changes.as_ref().and_then(|changes| changes[n][at]);
                Line { item: line.item, text: text.into(), bits, change }
            };
            Section {
                title: section.title.as_deref().map(Into::into),
                body: section.body.as_str().into(),
                lines: section.lines().into_iter().enumerate().map(line).collect(),
            }
        };
        Self {
            text: version.text.as_str().into(),
            sections: parts.iter().enumerate().map(section).collect(),
            holds: version.holds.as_ref().map(Vec::len),
            written: version.written.as_deref().and_then(milliseconds),
        }
    }

    /// All there is of a chat's summary.
    pub(crate) fn all(summary: Option<&Summary>) -> Vec<Self> {
        let Some(Summary { now, before }) = summary else { return vec![Self::default()] };
        let earlier = before.iter().map(|version| Self::new(version, None));
        std::iter::once(Self::new(now, before.first())).chain(earlier).collect()
    }
}

impl Covers {
    pub(crate) fn new(coverage: Coverage) -> Self {
        let hidden = coverage.count(Tick::Hidden);
        Self {
            runs: coverage.runs(),
            cut: coverage.cut(),
            inside: coverage.count(Tick::In) + hidden,
            fresh: coverage.fresh().len(),
            changed: coverage.count(Tick::Changed),
            hidden,
            ticks: coverage.ticks,
            tokens: 0,
            spares: 0,
        }
    }
}

/// How far a summary has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Remembering {
    pub done: usize,
    pub of: usize,
}

/// What came of the last one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remembered {
    /// Another one each time.
    pub number: u64,
    /// How many messages went into it.
    pub messages: usize,
    /// It began again from the first message.
    pub anew: bool,
    /// Why there isn't more of it.
    pub trouble: Option<Arc<str>>,
}

impl Remembered {
    pub(crate) fn new(messages: usize, anew: bool, trouble: Option<String>) -> Self {
        Self { number: unique(), messages, anew, trouble: trouble.map(Into::into) }
    }
}

/// A summary that is being written, as many messages at a time as its model can read.
pub(crate) struct Run {
    /// The errand that is out for it.
    pub number: u64,
    pub anew: bool,
    /// By what each message is known that goes into it.
    pub messages: Vec<String>,
    /// How many of them have.
    pub done: usize,
    /// How many will have with the answer that is waited for.
    pub next: usize,
    /// The messages written out, by where each is among them. Some leave no line.
    pub lines: Vec<(usize, String)>,
    pub written: usize,
    pub cast: Cast,
    pub told: String,
    /// What it says by now, and the versions before it.
    pub summary: Summary,
    /// What it says for whoever writes the next part. Not what the chat has while it begins again.
    pub text: String,
    pub holds: Vec<String>,
    /// How many of the newest messages stay in the prompt, if the others are to leave it.
    pub keeps: Option<usize>,
    pub model: Arc<Model>,
    pub counter: Arc<Counter>,
    /// What says how it is written: its own numbers, and nothing of the preset in use.
    pub preset: Preset,
    /// How many tokens a request may take, when somebody knows.
    pub room: Option<usize>,
}

impl Run {
    /// The next request, and what it has in it is taken note of. `None` when no message that is left
    /// says anything. An error when not even one more fits.
    pub fn go_on(&mut self) -> Result<Option<Vec<prompt::Message>>, String> {
        let left: Vec<&str> = self.lines[self.written..].iter().map(|(_, line)| &**line).collect();
        if left.is_empty() {
            self.next = self.messages.len();
            return Ok(None);
        }
        let build = |lines: &[&str]| memory::request(&self.told, &self.cast, &self.text, lines);
        let fit = match self.room {
            Some(room) => memory::that_fit(
                &left,
                room,
                |text| self.counter.text(text),
                |lines| self.counter.request(&build(lines)),
            ),
            None => left.len(),
        };
        if fit == 0 {
            let holds = self.model.context().unwrap_or_default();
            return Err(format!(
                "The next message doesn’t fit beside the memory so far in the model’s {} tokens. Lower the summary’s \
                 length.",
                grouped(holds)
            ));
        }
        let asked = build(&left[..fit]);
        self.written += fit;
        // One that a script emptied goes along with those around it.
        self.next =
            if self.written == self.lines.len() { self.messages.len() } else { self.lines[self.written - 1].0 + 1 };
        Ok(Some(asked))
    }

    /// Takes in what came back.
    pub fn take(&mut self, text: &str, now: String) {
        for print in &self.messages[self.done..self.next] {
            if !self.holds.contains(print) {
                self.holds.push(print.clone());
            }
        }
        self.done = self.next;
        self.text = text.to_owned();
        self.summary.take(text.to_owned(), self.holds.clone(), now);
    }

    pub fn is_done(&self) -> bool {
        self.done == self.messages.len()
    }

    pub fn progress(&self) -> Remembering {
        Remembering { done: self.done, of: self.messages.len() }
    }
}

/// `200,000`
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let first = digits.len() % 3;
    let (head, rest) = digits.split_at(first);
    let rest = rest.as_bytes().chunks(3).map(|three| str::from_utf8(three).unwrap_or_default());
    std::iter::once(head).filter(|head| !head.is_empty()).chain(rest).collect::<Vec<_>>().join(",")
}

/// "Previously on…", as far as it is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recap {
    /// Another one each time.
    pub number: u64,
    pub chat: Arc<str>,
    pub title: Arc<str>,
    pub model: Option<Arc<str>>,
    pub text: Arc<str>,
    /// How many of the oldest messages there was no room for.
    pub dropped: usize,
    /// Whether there will be no more of it, and why it broke off if it did.
    pub ended: Option<Result<(), Arc<str>>>,
}
