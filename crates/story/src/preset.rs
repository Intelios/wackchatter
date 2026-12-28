//! Chat-completion presets, in SillyTavern's format.
//!
//! A preset is a list of prompts, the order they go in, and the settings of a request. It is held as
//! the JSON it came as, with the gaps SillyTavern would fill filled the same way, so that whatever
//! else its author's tools keep in there is still in there when it is saved.

mod normal;

pub(crate) use normal::live as is_live;

use serde_json::{Map, Value};

use crate::js;

/// A preset, always with every built-in prompt and each of them in the order.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset(pub(crate) Map<String, Value>);

/// Whose order a preset's live one is, in a format that once had an order for each character.
const LIVE: f64 = 100_001.0;

/// The prompts the app writes itself when a request is made. They hold no text.
pub const FILLED: [&str; 8] = [
    "dialogueExamples",
    "chatHistory",
    "worldInfoBefore",
    "worldInfoAfter",
    "charDescription",
    "charPersonality",
    "scenario",
    "personaDescription",
];
/// The built-in prompts with a text of their own.
pub const WRITTEN: [&str; 4] = ["main", "nsfw", "jailbreak", "enhanceDefinitions"];

/// Whether this is one of the twelve prompts every preset has to have.
pub fn built_in(id: &str) -> bool {
    FILLED.contains(&id) || WRITTEN.contains(&id)
}

/// What SillyTavern's own preset has under this key.
pub(crate) fn usual(key: &str) -> &'static Value {
    normal::usual(key)
}

/// SillyTavern's context for a preset that names none.
const CONTEXT: u64 = 4095;
/// And its reply.
const REPLY: u64 = 300;
/// What 3.3 says of a reply with no cap: this much at most, and no more than a share of the context.
const UNCAPPED: u64 = 8192;
const UNCAPPED_SHARE: u64 = 4;

/// How words are picked. The numbers a preset leaves out are the ones that change nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sampling {
    pub temperature: f64,
    pub top_p: f64,
    pub frequency_penalty: f64,
    pub presence_penalty: f64,
    pub top_k: f64,
    pub min_p: f64,
    pub top_a: f64,
    pub repetition_penalty: f64,
    /// Nought is a seed like any other. -1 is SillyTavern's word for none.
    pub seed: Option<u64>,
}

/// How hard a model is asked to think, in SillyTavern's words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Effort {
    /// Whatever the model does by itself: nothing is said about it.
    #[default]
    Auto,
    /// The least the model has.
    Min,
    Low,
    Medium,
    High,
    /// The most it has.
    Max,
}

impl Effort {
    pub fn read(word: &str) -> Option<Self> {
        Some(match word {
            "auto" => Self::Auto,
            "min" => Self::Min,
            "low" => Self::Low,
            "medium" => Self::Medium,
            "high" => Self::High,
            "max" => Self::Max,
            _ => return None,
        })
    }
}

impl Default for Preset {
    /// SillyTavern's own, as it comes.
    fn default() -> Self {
        Self(normal::normal(Map::new()))
    }
}

impl Preset {
    pub fn read(raw: Value) -> Option<Self> {
        if let Value::Object(preset) = raw { Some(Self(normal::normal(preset))) } else { None }
    }

    /// Reads what somebody took for a preset. `None` for anything that has nothing of one, such as a
    /// card or a lorebook.
    pub fn import(raw: Value) -> Option<Self> {
        let knows = |fields: &Map<String, Value>| fields.keys().any(|key| normal::is_ours(key));
        let is_one =
            raw.as_object().is_some_and(knows) || raw.get("data").and_then(Value::as_object).is_some_and(knows);
        is_one.then(|| Self::read(raw))?
    }

    /// The file SillyTavern would write: four spaces, and no line end after the last bracket.
    pub fn to_json(&self) -> String {
        js::stringify_pretty(&self.0)
    }

    /// Everything the app reads from a preset but its prompts, by the format's own names.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key).filter(|value| !value.is_null())
    }

    /// The prompts in the order they go in, and whether each is switched on. That is kept beside
    /// the order: the `enabled` in a prompt itself means nothing.
    pub fn prompts(&self) -> impl Iterator<Item = (&Map<String, Value>, bool)> {
        let all = || self.0.get("prompts").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object);
        self.order().filter_map(move |entry| {
            let id = entry.get("identifier")?;
            let prompt = all().find(|prompt| prompt.get("identifier") == Some(id))?;
            Some((prompt, entry.get("enabled").is_some_and(js::truthy)))
        })
    }

    fn order(&self) -> impl Iterator<Item = &Map<String, Value>> {
        let lists = self.0.get("prompt_order").and_then(Value::as_array).into_iter().flatten();
        let live = lists.filter(|list| is_live(list)).take(1);
        live.filter_map(|list| list.get("order")?.as_array()).flatten().filter_map(Value::as_object)
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.0.get(key).and_then(Value::as_f64)
    }

    pub fn sampling(&self) -> Sampling {
        let or = |key, neutral| self.number(key).unwrap_or(neutral);
        Sampling {
            temperature: or("temperature", 1.0),
            top_p: or("top_p", 1.0),
            frequency_penalty: or("frequency_penalty", 0.0),
            presence_penalty: or("presence_penalty", 0.0),
            top_k: or("top_k", 0.0),
            min_p: or("min_p", 0.0),
            top_a: or("top_a", 0.0),
            repetition_penalty: or("repetition_penalty", 1.0),
            seed: self.number("seed").filter(|seed| *seed >= 0.0).map(|seed| seed as u64),
        }
    }

    /// The same preset without what keeps a model from saying a word again. Whoever has to quote is punished
    /// for every word of it.
    #[must_use]
    pub fn without_penalties(&self) -> Self {
        let mut raw = self.0.clone();
        raw.retain(|key, _| !["frequency_penalty", "presence_penalty", "repetition_penalty"].contains(&&**key));
        Self(raw)
    }

    /// The same for a task that has to be done to the letter, in which nothing is to be thought up.
    #[must_use]
    pub fn steady(&self) -> Self {
        let Self(mut raw) = self.without_penalties();
        raw.retain(|key, _| !["top_p", "top_k", "min_p", "top_a", "seed"].contains(&&**key));
        raw.insert("temperature".into(), 0.2.into());
        Self(raw)
    }

    pub fn effort(&self) -> Effort {
        self.0.get("reasoning_effort").and_then(Value::as_str).and_then(Effort::read).unwrap_or_default()
    }

    /// How many replies to ask for at once. The others become further takes on the message.
    pub fn completions(&self) -> u32 {
        self.number("n").map_or(1, |n| n.clamp(1.0, 128.0) as u32)
    }

    /// What goes between a reply and more of it.
    pub fn join(&self) -> &str {
        self.0.get("continue_postfix").and_then(Value::as_str).unwrap_or(" ")
    }

    /// Whether a reply may be read while it is being written.
    pub fn streams(&self) -> bool {
        self.0.get("stream_openai") != Some(&Value::Bool(false))
    }

    /// Whether every message begins with the name of who said it.
    pub fn names_in_text(&self) -> bool {
        self.number("names_behavior") == Some(2.0)
    }

    /// Whether the name goes beside the message instead, for the few models that have a place for it.
    pub fn names_beside(&self) -> bool {
        self.number("names_behavior") == Some(1.0)
    }

    fn whole(&self, key: &str) -> Option<u64> {
        self.0.get(key).and_then(Value::as_f64).map(|n| n.max(0.0) as u64)
    }

    /// The most a whole request may hold, in tokens.
    pub fn context(&self) -> u64 {
        self.whole("openai_max_context").unwrap_or(CONTEXT)
    }

    /// What `{{maxResponse}}` says, as in 3.3 and SillyTavern. It is only ever words in a prompt: a
    /// preset's cap stays in its file, for SillyTavern to read, and never reaches a model.
    pub fn max_response(&self) -> u64 {
        if self.0.get("openai_max_tokens_unlimited") == Some(&Value::Bool(true)) {
            return UNCAPPED.min(self.context() / UNCAPPED_SHARE);
        }
        self.whole("openai_max_tokens").unwrap_or(REPLY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_a_preset_leaves_out_changes_nothing() {
        let preset = |raw| Preset::read(raw).unwrap();
        let plain = preset(json!({})).sampling();
        assert_eq!((plain.temperature, plain.top_p, plain.repetition_penalty, plain.min_p), (1.0, 1.0, 1.0, 0.0));
        let seed = |seed: Value| preset(json!({ "seed": seed })).sampling().seed;
        assert_eq!((seed(json!(-1)), seed(json!(0)), seed(json!(7)), seed(json!("7"))), (None, Some(0), Some(7), None));
        assert_eq!(preset(json!({ "temperature": null })).sampling().temperature, 1.0);
        let effort = |word: &str| preset(json!({ "reasoning_effort": word })).effort();
        assert_eq!((effort("max"), effort("auto"), effort("tremendous")), (Effort::Max, Effort::Auto, Effort::Auto));
        let completions = |n: Value| preset(json!({ "n": n })).completions();
        assert_eq!((completions(json!(null)), completions(json!(0)), completions(json!(3.7))), (1, 1, 3));
    }

    #[test]
    fn sizes() {
        let sizes = |raw| {
            let preset = Preset::read(raw).unwrap();
            (preset.context(), preset.max_response())
        };
        assert_eq!(sizes(json!({})), (4095, 300));
        assert_eq!(sizes(json!({ "openai_max_context": 32000, "openai_max_tokens": 900 })), (32000, 900));
        let uncapped = |context: u64| json!({ "openai_max_context": context, "openai_max_tokens": 900, "openai_max_tokens_unlimited": true });
        assert_eq!(sizes(uncapped(200_000)), (200_000, 8192));
        assert_eq!(sizes(uncapped(8000)), (8000, 2000));
        assert_eq!(Preset::read(json!([])), None);
        let is_one = |raw| Preset::import(raw).is_some();
        assert!(is_one(json!({ "temperature": 1 })) && is_one(json!({ "prompts": [] })));
        assert!(is_one(json!({ "version": 1, "type": "full", "data": { "prompts": [], "prompt_order": [] } })));
        assert!(!is_one(json!({ "name": "Mira", "data": { "description": "" } })) && !is_one(json!({ "entries": {} })));
        assert!(!is_one(json!({ "temp": 0.7, "rep_pen": 1.1 })), "one for models that complete text");
    }
}
