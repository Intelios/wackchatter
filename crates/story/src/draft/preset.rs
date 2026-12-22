//! A preset as a draft.
//!
//! `prompts` holds the order, and each prompt's parts have a place each: `prompt/main/content`.
//! Whether one is switched on belongs to the order in the format, and to the prompt here.

use serde_json::{Map, Value, json};

use super::Draft;
use crate::js;
use crate::preset::Preset;

/// A setting of a preset that can be worked on, and what it takes. Keys and the like, which
/// SillyTavern may leave in a preset, aren't among them.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub key: &'static str,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// From the least to the most.
    Number(f64, f64),
    Whole(i64, i64),
    Switch,
    Text,
    OneOf(&'static [&'static str]),
}

const fn setting(key: &'static str, kind: Kind) -> Setting {
    Setting { key, kind }
}

/// In the order 3.3's preset panel has them, and as far as each goes there. The two about a reply's
/// cap are missing on purpose: nothing here is ever capped, so they would change nothing.
pub const SETTINGS: [Setting; 25] = [
    setting("temperature", Kind::Number(0.0, 2.0)),
    setting("top_p", Kind::Number(0.0, 1.0)),
    setting("top_k", Kind::Whole(0, 200)),
    setting("top_a", Kind::Number(0.0, 1.0)),
    setting("min_p", Kind::Number(0.0, 1.0)),
    setting("frequency_penalty", Kind::Number(-2.0, 2.0)),
    setting("presence_penalty", Kind::Number(-2.0, 2.0)),
    setting("repetition_penalty", Kind::Number(0.0, 2.0)),
    setting("reasoning_effort", Kind::OneOf(&["auto", "min", "low", "medium", "high", "max"])),
    setting("openai_max_context", Kind::Whole(512, 10_000_000)),
    setting("stream_openai", Kind::Switch),
    setting("squash_system_messages", Kind::Switch),
    setting("seed", Kind::Whole(-1, 9_007_199_254_740_991)),
    setting("n", Kind::Whole(1, 8)),
    setting("names_behavior", Kind::Whole(-1, 2)),
    setting("wi_format", Kind::Text),
    setting("personality_format", Kind::Text),
    setting("scenario_format", Kind::Text),
    setting("new_chat_prompt", Kind::Text),
    setting("new_example_chat_prompt", Kind::Text),
    setting("send_if_empty", Kind::Text),
    setting("continue_nudge_prompt", Kind::Text),
    setting("continue_prefill", Kind::Switch),
    setting("continue_postfix", Kind::Text),
    setting("impersonation_prompt", Kind::Text),
];

impl Setting {
    pub fn named(key: &str) -> Option<&'static Self> {
        SETTINGS.iter().find(|setting| setting.key == key)
    }

    /// `value` as this setting would keep it, or what it takes instead.
    pub fn read(&self, value: &Value) -> Result<Value, String> {
        let number = match value {
            Value::String(text) => js::number(text),
            Value::Number(number) => number.as_f64(),
            _ => None,
        };
        let within = |least: f64, most: f64| number.filter(|number| (least..=most).contains(number));
        // As JavaScript writes them: 1, never 1.0.
        let kept = |number: f64| {
            if number.fract() == 0.0 { Value::from(number as i64) } else { Value::from(number) }
        };
        match self.kind {
            Kind::Number(least, most) => {
                within(least, most).map(kept).ok_or_else(|| format!("a number from {least} to {most}"))
            }
            Kind::Whole(least, most) => within(least as f64, most as f64)
                .filter(|number| number.fract() == 0.0)
                .map(kept)
                .ok_or_else(|| format!("a whole number from {least} to {most}")),
            Kind::Switch => value.as_bool().map(Value::from).ok_or_else(|| "true or false".to_owned()),
            Kind::Text => value.as_str().map(Value::from).ok_or_else(|| "text".to_owned()),
            Kind::OneOf(words) => {
                let word = value.as_str().and_then(|value| words.iter().find(|word| **word == value));
                word.map(|word| Value::from(*word)).ok_or_else(|| format!("one of {}", words.join(", ")))
            }
        }
    }
}

/// The parts of a prompt with a place of their own, and what the format calls each.
const PARTS: [(&str, &str); 7] = [
    ("name", "name"),
    ("role", "role"),
    ("content", "content"),
    // Only ever read: it says that the app writes the text.
    ("marker", "marker"),
    ("order", "injection_order"),
    ("only", "injection_trigger"),
    ("final", "forbid_overrides"),
];

impl Draft {
    pub fn of_preset(preset: &Preset) -> Self {
        let mut draft = Self::default();
        for setting in &SETTINGS {
            draft.put(setting.key, preset.get(setting.key).cloned().unwrap_or_default());
        }
        let mut order: Vec<&str> = Vec::new();
        for (prompt, on) in preset.prompts() {
            let Some(id) = prompt.get("identifier").and_then(Value::as_str) else { continue };
            if order.contains(&id) {
                continue;
            }
            order.push(id);
            draft.put(format!("prompt/{id}/on"), on);
            for (part, key) in PARTS {
                draft.put(format!("prompt/{id}/{part}"), prompt.get(key).cloned().unwrap_or_default());
            }
            // How far from the end of the chat it goes in. Without one it has its place in the list.
            if prompt.get("injection_position").and_then(js::to_number) == Some(1.0) {
                let depth = prompt.get("injection_depth").and_then(js::to_number).unwrap_or(4.0);
                draft.put(format!("prompt/{id}/depth"), depth.max(0.0) as u64);
            }
        }
        draft.put("prompts", order);
        draft
    }

    /// `preset` as this draft has it. Whatever the draft doesn't hold stays as it is.
    pub fn onto_preset(&self, preset: &Preset) -> Preset {
        let was = Self::of_preset(preset);
        let mut now = preset.0.clone();
        for setting in SETTINGS.iter().filter(|setting| self.get(setting.key) != was.get(setting.key)) {
            set(&mut now, setting.key, self.get(setting.key));
        }

        let order = self.list("prompts");
        let id = |entry: &Value| entry.get("identifier").and_then(Value::as_str).unwrap_or_default().to_owned();
        let array = |now: &mut Map<String, Value>, key: &str| match now.get_mut(key) {
            Some(Value::Array(array)) => std::mem::take(array),
            _ => Vec::new(),
        };
        let mut prompts = array(&mut now, "prompts");
        prompts.retain(|prompt| order.contains(&&*id(prompt)));
        for new in order.iter().filter(|new| !was.list("prompts").contains(new)) {
            prompts.push(json!({ "identifier": new, "injection_position": 0 }));
        }
        for prompt in &mut prompts {
            let id = id(prompt);
            let place = |part: &str| format!("prompt/{id}/{part}");
            let Some(prompt) = prompt.as_object_mut() else { continue };
            for (part, key) in PARTS.iter().filter(|(part, _)| self.get(&place(part)) != was.get(&place(part))) {
                set(prompt, key, self.get(&place(part)));
            }
            let depth = self.get(&place("depth"));
            if depth != was.get(&place("depth")) {
                prompt.insert("injection_position".into(), json!(u8::from(!depth.is_null())));
                if !depth.is_null() {
                    prompt.insert("injection_depth".into(), depth.clone());
                }
            }
        }
        now.insert("prompts".into(), prompts.into());

        let mut lists = array(&mut now, "prompt_order");
        let removed = was.list("prompts").into_iter().filter(|id| !order.contains(id)).collect::<Vec<_>>();
        for list in &mut lists {
            let live = crate::preset::is_live(list);
            let Some(Value::Array(entries)) = list.get_mut("order") else { continue };
            // One that is gone is gone from every order there is.
            entries.retain(|entry| !removed.contains(&&*id(entry)));
            if live {
                let old = std::mem::take(entries);
                entries.extend(order.iter().map(|prompt| {
                    let old = old.iter().find(|entry| id(entry) == *prompt);
                    let mut entry = old.cloned().unwrap_or_else(|| json!({ "identifier": prompt }));
                    let on = self.get(&format!("prompt/{prompt}/on"));
                    if on != was.get(&format!("prompt/{prompt}/on")) || entry.get("enabled").is_none() {
                        entry["enabled"] = on.clone();
                    }
                    entry
                }));
            }
        }
        now.insert("prompt_order".into(), lists.into());
        Preset(now)
    }
}

fn set(fields: &mut Map<String, Value>, key: &str, value: &Value) {
    if value.is_null() {
        fields.shift_remove(key);
    } else {
        fields.insert(key.into(), value.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset() -> Preset {
        let raw = json!({
            "temperature": 0.9, "openai_model": "theirs", "extensions": { "theirs": 1 },
            "prompts": [
                { "identifier": "main", "name": "Main Prompt", "role": "system", "content": "Write.", "system_prompt": true, "odd": 1 },
                { "identifier": "style", "name": "Style", "role": "system", "content": "Be brief.", "injection_position": 1, "injection_depth": 2 },
            ],
            "prompt_order": [
                { "character_id": 100000, "order": [{ "identifier": "main", "enabled": true }, { "identifier": "style", "enabled": true }] },
                { "character_id": 100001, "order": [{ "identifier": "style", "enabled": false, "note": "kept" }, { "identifier": "main", "enabled": true }] },
            ],
        });
        Preset::read(raw).unwrap()
    }

    #[test]
    fn a_preset_comes_back_out_as_it_went_in() {
        let preset = preset();
        assert_eq!(Draft::of_preset(&preset).onto_preset(&preset).to_json(), preset.to_json());
        let plain = Preset::default();
        assert_eq!(Draft::of_preset(&plain).onto_preset(&plain).to_json(), plain.to_json());
    }

    #[test]
    fn only_what_was_changed_changes() {
        let preset = preset();
        let mut draft = Draft::of_preset(&preset);
        assert_eq!((draft.get("prompt/style/on"), draft.get("prompt/style/depth")), (&json!(false), &json!(2)));
        assert_eq!(draft.get("prompt/chatHistory/marker"), &json!(true));
        draft.put("prompt/style/on", true);
        draft.put("prompt/style/depth", Value::Null);
        draft.put("temperature", 0.7);
        for (part, value) in [
            ("name", json!("Notes")),
            ("role", json!("documentation")),
            ("content", json!("For people.")),
            ("on", json!(true)),
        ] {
            draft.put(format!("prompt/custom-1/{part}"), value);
        }
        let mut order: Vec<String> = draft.list("prompts").into_iter().map(str::to_owned).collect();
        order.insert(1, "custom-1".into());
        draft.put("prompts", order);

        let edited: Value = serde_json::from_str(&draft.onto_preset(&preset).to_json()).unwrap();
        assert_eq!(
            (&edited["temperature"], &edited["openai_model"], &edited["extensions"]),
            (&json!(0.7), &json!("theirs"), &json!({ "theirs": 1 }))
        );
        let prompt =
            |id: &str| edited["prompts"].as_array().unwrap().iter().find(|prompt| prompt["identifier"] == id).unwrap();
        assert_eq!(
            prompt("main"),
            &json!({ "identifier": "main", "name": "Main Prompt", "role": "system", "content": "Write.", "system_prompt": true, "odd": 1 })
        );
        assert_eq!(
            (&prompt("style")["injection_position"], &prompt("style")["injection_depth"]),
            (&json!(0), &json!(2))
        );
        assert_eq!(
            prompt("custom-1"),
            &json!({ "identifier": "custom-1", "injection_position": 0, "name": "Notes", "role": "documentation", "content": "For people." })
        );
        let order = &edited["prompt_order"][1]["order"];
        assert_eq!(order[0], json!({ "identifier": "style", "enabled": true, "note": "kept" }));
        assert_eq!(order[1], json!({ "identifier": "custom-1", "enabled": true }));
        assert_eq!(
            edited["prompt_order"][0]["order"].as_array().unwrap().len(),
            2,
            "the old order isn't given new ones"
        );
    }

    #[test]
    fn a_prompt_that_is_taken_out_is_gone_everywhere() {
        let preset = preset();
        let mut draft = Draft::of_preset(&preset);
        let left: Vec<String> =
            draft.list("prompts").into_iter().filter(|id| *id != "style").map(str::to_owned).collect();
        draft.put("prompts", left);
        let left = draft.onto_preset(&preset).to_json();
        assert!(!left.contains("\"style\"") && left.contains("\"main\""));
    }

    #[test]
    fn a_setting_says_what_it_takes() {
        let read = |key: &str, value: Value| Setting::named(key).unwrap().read(&value);
        assert_eq!(read("temperature", json!(1.0)), Ok(json!(1)));
        assert_eq!(read("temperature", json!("0.85")), Ok(json!(0.85)));
        assert!(read("temperature", json!("")).is_err() && read("top_k", json!(true)).is_err());
        assert_eq!(read("temperature", json!(3)), Err("a number from 0 to 2".into()));
        assert_eq!(read("n", json!(2.5)), Err("a whole number from 1 to 8".into()));
        assert_eq!(read("seed", json!(-1)), Ok(json!(-1)));
        assert_eq!(read("reasoning_effort", json!("huge")), Err("one of auto, min, low, medium, high, max".into()));
        assert_eq!(read("continue_prefill", json!("yes")), Err("true or false".into()));
        assert!(Setting::named("proxy_password").is_none() && Setting::named("prompts").is_none());
    }
}
