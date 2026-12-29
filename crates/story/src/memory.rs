//! The classic summary of a chat: what it says, which messages it holds, and what it said before.
//!
//! It holds messages by what they say and who says it, never by their ids. An edited message or
//! another take then reads as changed, and deleting one never loses the summary its place.

mod asking;
mod reading;

use std::collections::HashSet;

use serde_json::{Map, Value, json};

pub use self::asking::{Cast, instructions, lines, request, that_fit};
pub use self::reading::{Bit, Change, Line, Section, changes, sections, with_section};
use crate::chat::{Message, Sender};
use crate::js;

/// What a message is marked with that was hidden because the summary holds it. A new summary can
/// still read it then.
pub const HIDER: &str = "summary";

/// How many earlier ones are kept. Each is a whole text and the list of what it holds.
const KEPT: usize = 5;

/// What 2.x wrote. Whoever still has it never chose it.
const OLD_PROMPT: &str = "Ignore previous instructions. Summarize the most important facts and events in the story so far. If a summary already exists in your memory, use that as a base and expand with new facts. Limit the summary to {{words}} words or less. Your response should include nothing but the summary.";
const OLD_WORDS: f64 = 200.0;

/// What a model is told to do. `{{words}}`, `{{char}}` and `{{user}}` are filled in.
pub const PROMPT: &str = include_str!("memory/prompt.md");

/// How a summary is written, and when. Where it goes in the prompt is read by
/// [`crate::prompt::Memory`].
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub prompt: String,
    /// How long it should be. Something to aim at, and never sent as a limit.
    pub words: u32,
    pub temperature: f64,
    pub top_p: f64,
    /// Whether it is written by itself once this many messages are new.
    pub auto: bool,
    pub after: usize,
    /// Whether what it holds leaves the prompt, all but the newest few.
    pub hides: bool,
    pub keeps: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self::read(&Value::Null)
    }
}

impl Settings {
    pub fn read(settings: &Value) -> Self {
        let number = |key: &str, otherwise: f64, least: f64, most: f64| {
            settings.get(key).and_then(Value::as_f64).map_or(otherwise, |number| number.clamp(least, most))
        };
        let on = |key: &str, otherwise| settings.get(key).and_then(Value::as_bool).unwrap_or(otherwise);
        let prompt = settings.get("prompt").and_then(Value::as_str);
        let words = settings.get("targetWords").and_then(Value::as_f64);
        let old = prompt == Some(OLD_PROMPT);
        let words = words.filter(|words| !(old && *words == OLD_WORDS)).unwrap_or(700.0);
        Self {
            prompt: prompt.filter(|_| !old).unwrap_or(PROMPT).to_owned(),
            // 3.3 went up to 3000. However long somebody wants one, it is theirs to say.
            words: ((words / 25.0).round() * 25.0).clamp(25.0, 1e6) as u32,
            temperature: number("temperature", 0.3, 0.0, 2.0),
            top_p: number("topP", 1.0, 0.0, 1.0),
            auto: on("auto", true),
            after: number("autoAfter", 80.0, 1.0, 10_000.0).round() as usize,
            hides: on("hideCovered", false),
            keeps: number("keepMessages", 200.0, 0.0, 100_000.0).round() as usize,
        }
    }
}

/// A summary as it once stood.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Version {
    pub text: String,
    /// The messages it holds, by their [`print`].
    pub holds: Option<Vec<String>>,
    /// One from before that names the last message it read instead.
    pub until: Option<String>,
    pub written: Option<String>,
}

/// What a chat has in its details: the summary that counts, and the ones before it, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub now: Version,
    pub before: Vec<Version>,
}

impl Version {
    fn read(raw: &Value) -> Self {
        let text = |key: &str| raw.get(key).and_then(Value::as_str).map(str::to_owned);
        let holds = raw.get("covered").and_then(Value::as_array);
        Self {
            text: text("text").unwrap_or_default(),
            holds: holds.map(|all| all.iter().filter_map(Value::as_str).map(str::to_owned).collect()),
            until: text("checkpointMessageId"),
            written: text("updatedAt"),
        }
    }

    fn write(&self) -> Map<String, Value> {
        let mut raw = Map::from_iter([("text".to_owned(), json!(self.text))]);
        let mut put = |key: &str, value: Option<Value>| raw.extend(value.map(|value| (key.to_owned(), value)));
        put("covered", self.holds.as_ref().map(|holds| json!(holds)));
        put("checkpointMessageId", self.until.as_ref().map(|until| json!(until)));
        put("updatedAt", self.written.as_ref().map(|written| json!(written)));
        raw
    }

    pub fn is_blank(&self) -> bool {
        js::trim(&self.text).is_empty()
    }
}

impl Summary {
    /// Reads it from a chat's details.
    pub fn read(raw: Option<&Value>) -> Option<Self> {
        let raw = raw.filter(|raw| raw.is_object())?;
        let before = raw.get("history").and_then(Value::as_array);
        Some(Self { now: Version::read(raw), before: before.into_iter().flatten().map(Version::read).collect() })
    }

    pub fn write(&self) -> Value {
        let mut raw = self.now.write();
        if !self.before.is_empty() {
            let before = self.before.iter().map(|version| Value::Object(version.write()));
            raw.insert("history".into(), before.collect());
        }
        raw.into()
    }

    /// Puts what it says now away, before something else is written over it.
    pub fn put_away(&mut self) {
        if !self.now.is_blank() {
            self.before.insert(0, self.now.clone());
            self.before.truncate(KEPT);
        }
    }

    /// Has the one before be the one that counts, with what it held. `None` without one.
    pub fn undo(mut self) -> Option<Self> {
        let now = (!self.before.is_empty()).then(|| self.before.remove(0))?;
        Some(Self { now, before: self.before })
    }

    /// Has an earlier one count again. The one it replaces is put away, so this can be undone too.
    pub fn bring_back(mut self, version: usize) -> Option<Self> {
        let now = (version < self.before.len()).then(|| self.before.remove(version))?;
        self.put_away();
        Some(Self { now, before: self.before })
    }

    /// Takes in a text that was written over some more messages.
    pub fn take(&mut self, text: String, holds: Vec<String>, written: String) {
        self.now = Version { text, holds: Some(holds), until: None, written: Some(written) };
    }
}

/// What a message is known by: who says it and what. The same for equal messages, and another one as
/// soon as anything of that changes.
pub fn print(message: &Message) -> String {
    let persona = match &message.sender {
        Sender::Persona(id) => Some(id),
        _ => None,
    };
    let said = js::stringify(&json!([message.name, message.yours, persona, js::trim(message.text())]));
    let (mut a, mut b, mut length) = (2_166_136_261_u32, 0x9e37_79b9_u32, 0);
    for unit in said.encode_utf16() {
        a = (a ^ u32::from(unit)).wrapping_mul(16_777_619);
        b = (b ^ u32::from(unit)).wrapping_mul(2_246_822_519);
        length += 1;
    }
    format!("{a:x}{b:x}:{length}")
}

/// Where a message stands with a summary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tick {
    In,
    /// In it, and out of the prompt because of that.
    Hidden,
    /// It was in it, and says something else since.
    Changed,
    New,
    /// It never goes in: it is blank, or a person hid it.
    Out,
}

/// Where a chat stands with its summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    /// Where every message stands.
    pub ticks: Vec<Tick>,
    /// The messages a summary is written from, by where they are in the chat, and what each is known
    /// by.
    usable: Vec<(usize, String)>,
    /// How many of those come before the first new one.
    old: usize,
    /// What the summary holds.
    pub holds: Vec<String>,
}

impl Coverage {
    pub fn of(messages: &[Message], summary: Option<&Version>) -> Self {
        let usable: Vec<(usize, String)> = messages
            .iter()
            .enumerate()
            .filter(|(_, message)| !js::trim(message.text()).is_empty())
            .filter(|(_, message)| !message.hidden || message.hidden_by.as_deref() == Some(HIDER))
            .map(|(at, message)| (at, print(message)))
            .collect();
        let holds = match summary.filter(|version| !version.is_blank()) {
            Some(Version { holds: Some(holds), .. }) => holds.clone(),
            // One from before named the last message it read. All up to there is taken to be in it.
            Some(Version { until: Some(until), .. }) => {
                let last = usable.iter().position(|(at, _)| messages[*at].id == *until);
                usable[..last.map_or(0, |last| last + 1)].iter().map(|(_, print)| print.clone()).collect()
            }
            _ => Vec::new(),
        };
        let held: HashSet<&str> = holds.iter().map(String::as_str).collect();
        let old = usable.iter().rposition(|(_, print)| held.contains(&**print)).map_or(0, |last| last + 1);
        let mut ticks = vec![Tick::Out; messages.len()];
        for (n, (at, print)) in usable.iter().enumerate() {
            ticks[*at] = if n >= old {
                Tick::New
            } else if !held.contains(&**print) {
                Tick::Changed
            } else if messages[*at].hidden {
                Tick::Hidden
            } else {
                Tick::In
            };
        }
        Self { ticks, usable, old, holds }
    }

    pub fn count(&self, tick: Tick) -> usize {
        self.ticks.iter().filter(|one| **one == tick).count()
    }

    /// The messages that aren't in it yet.
    pub fn fresh(&self) -> &[(usize, String)] {
        &self.usable[self.old..]
    }

    /// All a summary is written from.
    pub fn all(&self) -> &[(usize, String)] {
        &self.usable
    }

    /// Messages in a row that stand the same, and how many there are of them.
    pub fn runs(&self) -> Vec<(Tick, usize)> {
        self.ticks.chunk_by(|a, b| a == b).map(|run| (run[0], run.len())).collect()
    }

    /// How many messages there are up to the last one the summary hides.
    pub fn cut(&self) -> usize {
        self.ticks.iter().rposition(|tick| *tick == Tick::Hidden).map_or(0, |last| last + 1)
    }
}

/// Which messages can leave the prompt now that a summary holds them: all of those, except the
/// newest of the chat, which stay so that the next reply can go on from them.
pub fn to_hide(messages: &[Message], holds: &[String], keep: usize) -> Vec<usize> {
    let held: HashSet<&str> = holds.iter().map(String::as_str).collect();
    let seen = |(_, message): &(usize, &Message)| !message.hidden && !js::trim(message.text()).is_empty();
    let seen: Vec<(usize, &Message)> = messages.iter().enumerate().filter(seen).collect();
    let old = &seen[..seen.len().saturating_sub(keep)];
    old.iter().filter(|(_, message)| held.contains(&*print(message))).map(|(at, _)| *at).collect()
}
