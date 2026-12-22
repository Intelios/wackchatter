//! Chat-completion presets, in SillyTavern's format.
//!
//! Only the sizes are read so far.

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

impl Preset {
    pub fn read(raw: Value) -> Option<Self> {
        if let Value::Object(preset) = raw { Some(Self(preset)) } else { None }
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
