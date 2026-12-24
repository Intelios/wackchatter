//! Regex scripts, SillyTavern's: find and replace on the way to the screen, on the way to the
//! model, or both.
//!
//! Which of those a script does is decided by two badly named switches. `markdownOnly` means "runs
//! on the transcript" and `promptOnly` means "runs on the prompt"; both on does both, and both off
//! does neither here. In SillyTavern both off rewrites the saved chat for good, which this app has
//! no way to do. The names are the file format, so they stay.
//!
//! Several behaviours look like bugs and are what shared scripts are written against:
//!
//! - A bare pattern has no flags, so `foo` replaces the first match only. `/foo/g` replaces all.
//! - Flags nobody knows make the whole text the pattern, slashes included.
//! - Only `$1` and `$<name>` are captures. `$&` and `$$` are ordinary text.
//! - A capture that matched nothing and one that didn't take part are the same: empty.
//! - Trim strings are taken out of captures, never out of the text around them.

mod engine;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use engine::{Compiled, Patterns, escape, find_pattern, run};

/// What a script can be pointed at. These numbers are the file format.
pub mod placement {
    pub const USER: i64 = 1;
    pub const CHARACTER: i64 = 2;
    /// Not wired: no slash command here writes a message.
    pub const SLASH_COMMAND: i64 = 3;
    /// Not wired.
    pub const LORE: i64 = 5;
    pub const REASONING: i64 = 6;
}

/// What happens to macros in a script's pattern.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Substitute {
    /// `{{char}}` matches the eight characters `{{char}}`.
    #[default]
    None,
    /// The name goes in as it is, and a dot in it matches anything.
    Raw,
    /// The name goes in escaped.
    Escaped,
}

/// One script, with SillyTavern's thirteen fields in the order it writes them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Script {
    /// Opaque. Nothing refers to a script by its name, so renaming one is free.
    pub id: String,
    pub script_name: String,
    /// `/pattern/flags`, or a bare pattern.
    pub find_regex: String,
    pub replace_string: String,
    pub trim_strings: Vec<String>,
    /// Kept as numbers, including the ones this app has no use for: a script from someone else has
    /// to survive being saved here.
    pub placement: Vec<i64>,
    pub disabled: bool,
    pub markdown_only: bool,
    pub prompt_only: bool,
    /// Decided when SillyTavern rewrote the chat file. Kept, never read.
    pub run_on_edit: bool,
    #[serde(with = "substitute_number")]
    pub substitute_regex: Substitute,
    /// The newest message is 0. Both ends count, and `None` has no limit.
    pub min_depth: Option<i64>,
    pub max_depth: Option<i64>,
}

mod substitute_number {
    use super::Substitute;
    use serde::{Deserialize, Deserializer, Serializer};

    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
    pub fn serialize<S: Serializer>(mode: &Substitute, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(match mode {
            Substitute::None => 0,
            Substitute::Raw => 1,
            Substitute::Escaped => 2,
        })
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Substitute, D::Error> {
        Ok(super::substitute_of(&serde_json::Value::deserialize(deserializer)?))
    }
}

fn substitute_of(value: &Value) -> Substitute {
    // `Number(value)`, which reads "2" and true as well as 2.
    let number = match value {
        Value::Number(n) => n.as_f64(),
        Value::String(text) => crate::js::number(text),
        Value::Bool(on) => Some(f64::from(u8::from(*on))),
        _ => None,
    };
    match number {
        Some(1.0) => Substitute::Raw,
        Some(2.0) => Substitute::Escaped,
        _ => Substitute::None,
    }
}

impl Script {
    /// Reads whatever is there and refuses nothing. A half-written script is still a script, and
    /// dropping one because a box is empty for a moment would delete someone's work.
    pub fn read(raw: &Value, id: impl Into<String>) -> Self {
        let text = |key: &str| raw.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        let on = |key: &str, otherwise: bool| raw.get(key).and_then(Value::as_bool).unwrap_or(otherwise);
        let list = |key: &str| raw.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        // SillyTavern holds an empty box as NaN, which JSON writes as null.
        let depth =
            |key: &str| raw.get(key).and_then(Value::as_f64).filter(|n| n.is_finite()).map(|n| n.trunc() as i64);
        Self {
            id: id.into(),
            script_name: text("scriptName"),
            find_regex: text("findRegex"),
            replace_string: text("replaceString"),
            trim_strings: list("trimStrings").iter().filter_map(|entry| entry.as_str().map(str::to_owned)).collect(),
            placement: list("placement").iter().filter_map(|entry| entry.as_f64().map(|n| n as i64)).collect(),
            disabled: on("disabled", false),
            markdown_only: on("markdownOnly", false),
            prompt_only: on("promptOnly", false),
            run_on_edit: on("runOnEdit", true),
            substitute_regex: raw.get("substituteRegex").map(substitute_of).unwrap_or_default(),
            min_depth: depth("minDepth"),
            max_depth: depth("maxDepth"),
        }
    }

    /// Reads an exported file: one script, or a list of them. Anything without a name isn't a
    /// script at all, which is SillyTavern's own test. `mint` gives each a fresh id, because two
    /// people's exports would otherwise collide.
    pub fn read_file(raw: &Value, mut mint: impl FnMut() -> String) -> Vec<Self> {
        let entries = match raw {
            Value::Array(entries) => entries.as_slice(),
            one => std::slice::from_ref(one),
        };
        entries
            .iter()
            .filter(|entry| {
                entry.get("scriptName").and_then(Value::as_str).is_some_and(|name| !crate::js::trim(name).is_empty())
            })
            .map(|entry| Self::read(entry, mint()))
            .collect()
    }

    /// One that does nothing yet. It is for the screen only: whatever becomes of a half-written
    /// pattern, a model never hears of it.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            script_name: name.into(),
            placement: vec![placement::USER, placement::CHARACTER],
            markdown_only: true,
            ..Self::read(&Value::Null, id)
        }
    }

    /// What a file with a script in it says, or with a list of them, letter for letter as SillyTavern
    /// writes it.
    pub fn to_file(what: &(impl Serialize + ?Sized)) -> String {
        serde_json::to_value(what).map(|json| crate::js::stringify_pretty(&json)).unwrap_or_default()
    }

    /// What SillyTavern would call that file.
    pub fn file_name(&self) -> String {
        let safe = |letter: char| {
            let not = letter.is_ascii_control() || crate::js::is_space(letter) || r#".<>:"/\|?*"#.contains(letter);
            if not { '_' } else { letter }
        };
        let name = self.script_name.chars().map(safe).collect::<String>().to_lowercase();
        format!("regex-{}.json", if name.is_empty() { "script" } else { &name })
    }

    /// Whether this script runs here. SillyTavern's test, in its order.
    pub fn applies(&self, at: At) -> bool {
        if self.disabled || !((self.markdown_only && at.on == On::Screen) || (self.prompt_only && at.on == On::Prompt))
        {
            return false;
        }
        if let Some(depth) = at.depth {
            // A limit below its own floor counts as not set, rather than as impossible.
            if self.min_depth.is_some_and(|min| min >= -1 && depth < min)
                || self.max_depth.is_some_and(|max| max >= 0 && depth > max)
            {
                return false;
            }
        }
        self.placement.contains(&at.placement)
    }
}

/// Where a piece of text is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Screen,
    Prompt,
}

/// The text a script is about to see.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub on: On,
    pub placement: i64,
    /// How far from the newest message, or `None` for text that isn't a message with a place.
    pub depth: Option<i64>,
}

/// Fills in the macros of what the script's author wrote: the pattern, the trim strings and the
/// replacement. Never of the message, which has been through the macros by then.
pub trait Macros {
    fn expand(&mut self, text: &str, source: &str) -> String;
    /// Each value escaped on its way in, so a name full of punctuation stays a name.
    fn expand_escaped(&mut self, text: &str, source: &str) -> String;
}

/// No macros: the text as it was written.
impl Macros for () {
    fn expand(&mut self, text: &str, _: &str) -> String {
        text.to_owned()
    }
    fn expand_escaped(&mut self, text: &str, _: &str) -> String {
        text.to_owned()
    }
}

/// Every script that applies, each working on what the one before it left. That is why their order
/// matters: one shared pair adds a name to each line and a later script hides it again.
pub fn apply(text: &str, scripts: &[Script], at: At, macros: &mut dyn Macros, patterns: &mut Patterns) -> String {
    let mut text = text.to_owned();
    for script in scripts {
        if text.is_empty() {
            break;
        }
        if script.applies(at)
            && let Some(next) = run(script, &text, macros, patterns)
        {
            text = next;
        }
    }
    text
}

/// How far each message is from the end, 0 for the newest. A hidden message and a blank one have
/// no place: neither reaches the model, and a reply that hasn't started yet mustn't push every
/// real message one further away.
///
/// `continued` is for a reply being carried on. The message it carries on is then at -1, past the
/// end, which is the only way a script can reach it.
pub fn depths<'m>(
    messages: impl DoubleEndedIterator<Item = (bool, &'m str)> + ExactSizeIterator,
    continued: bool,
) -> Vec<Option<i64>> {
    let mut depths = vec![None; messages.len()];
    let mut next = if continued { -1 } else { 0 };
    for (slot, (hidden, text)) in depths.iter_mut().rev().zip(messages.rev()) {
        if !hidden && !crate::js::trim(text).is_empty() {
            *slot = Some(next);
            next += 1;
        }
    }
    depths
}

#[cfg(test)]
mod tests;
