//! Chat-completion presets, in SillyTavern's format.
//!
//! Only the sizes and the sampling settings are read so far.

use serde_json::{Map, Value};

/// A preset, held as the JSON it came as.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preset(Map<String, Value>);

/// SillyTavern's context for a preset that names none.
const CONTEXT: u64 = 4095;
/// And its reply.
const REPLY: u64 = 300;
/// A reply with no cap still needs some of the context kept free for it: this much at most...
const UNCAPPED: u64 = 8192;
/// ...and this share, so that a small context has room for history too.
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

impl Preset {
    pub fn read(raw: Value) -> Option<Self> {
        if let Value::Object(preset) = raw { Some(Self(preset)) } else { None }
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

    pub fn effort(&self) -> Effort {
        self.0.get("reasoning_effort").and_then(Value::as_str).and_then(Effort::read).unwrap_or_default()
    }

    /// How many replies to ask for at once. The others become further takes on the message.
    pub fn completions(&self) -> u32 {
        self.number("n").map_or(1, |n| n.clamp(1.0, 128.0) as u32)
    }

    fn whole(&self, key: &str) -> Option<u64> {
        self.0.get(key).and_then(Value::as_f64).map(|n| n.max(0.0) as u64)
    }

    /// The most a whole request may hold, in tokens.
    pub fn context(&self) -> u64 {
        self.whole("openai_max_context").unwrap_or(CONTEXT)
    }

    /// The reply's cap, or `None` when the preset asks for none.
    pub fn reply_cap(&self) -> Option<u64> {
        let uncapped = self.0.get("openai_max_tokens_unlimited").and_then(Value::as_bool).unwrap_or(false);
        (!uncapped).then(|| self.whole("openai_max_tokens").unwrap_or(REPLY))
    }

    /// How much of the context is kept free for the reply.
    pub fn reply_reserve(&self) -> u64 {
        self.reply_cap().unwrap_or_else(|| UNCAPPED.min(self.context() / UNCAPPED_SHARE))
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
            (preset.context(), preset.reply_cap(), preset.reply_reserve())
        };
        assert_eq!(sizes(json!({})), (4095, Some(300), 300));
        assert_eq!(sizes(json!({ "openai_max_context": 32000, "openai_max_tokens": 900 })), (32000, Some(900), 900));
        let uncapped = |context: u64| json!({ "openai_max_context": context, "openai_max_tokens": 900, "openai_max_tokens_unlimited": true });
        assert_eq!(sizes(uncapped(200_000)), (200_000, None, 8192));
        assert_eq!(sizes(uncapped(8000)), (8000, None, 2000));
        assert_eq!(Preset::read(json!([])), None);
    }
}
