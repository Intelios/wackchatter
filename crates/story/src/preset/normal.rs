//! Filling a preset's gaps the way SillyTavern does when it opens one.
//!
//! Old names become new ones, a prompt export becomes a preset, and built-in prompts that are
//! missing come back. Nothing is refused or thrown away for being unknown.

use std::collections::HashSet;
use std::sync::LazyLock;

use serde_json::{Map, Value, json};

use super::LIVE;
use crate::js;

/// SillyTavern's own preset.
static DEFAULT: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("default.json")).expect("a file of our own"));

pub(super) fn normal(raw: Map<String, Value>) -> Map<String, Value> {
    let named = renamed(lifted(raw));
    let mut prompts = named.get("prompts").and_then(Value::as_array).cloned().unwrap_or_default();
    let known: HashSet<Value> = prompts.iter().filter_map(identifier).cloned().collect();
    let missing = defaults("prompts").iter().filter(|prompt| identifier(prompt).is_none_or(|id| !known.contains(id)));
    prompts.extend(missing.cloned());
    let order = ordered(named.get("prompt_order").and_then(Value::as_array).cloned().unwrap_or_default(), &prompts);

    let mut preset = DEFAULT["settings"].as_object().cloned().unwrap_or_default();
    preset.extend(named);
    preset.insert("prompts".into(), prompts.into());
    preset.insert("prompt_order".into(), order.into());
    preset
}

pub(super) fn usual(key: &str) -> &'static Value {
    &DEFAULT["settings"][key]
}

/// Whether this is the name of something only a preset has.
pub(super) fn is_ours(key: &str) -> bool {
    matches!(key, "prompts" | "prompt_order") || DEFAULT["settings"].get(key).is_some()
}

fn defaults(part: &str) -> &'static [Value] {
    DEFAULT[part].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn identifier(entry: &Value) -> Option<&Value> {
    entry.get("identifier").filter(|id| id.is_string())
}

/// Whether this is the order that counts. One for 100000 is from an older version: kept, never read.
pub(crate) fn live(list: &Value) -> bool {
    list.get("character_id").and_then(js::to_number) == Some(LIVE)
}

/// SillyTavern has two export buttons. The Prompt Manager's writes the prompts alone, one level
/// down, and people call that a preset too.
fn lifted(mut raw: Map<String, Value>) -> Map<String, Value> {
    let export = raw.get("data").and_then(Value::as_object).is_some_and(|data| {
        !data.is_empty()
            && data.keys().all(|key| key == "prompts" || key == "prompt_order")
            && data.values().any(Value::is_array)
    });
    if !export {
        return raw;
    }
    let Some(Value::Object(mut data)) = raw.shift_remove("data") else { return raw };
    raw.shift_remove("version");
    raw.shift_remove("type");
    if let Some(prompts) = data.shift_remove("prompts").filter(Value::is_array) {
        raw.insert("prompts".into(), prompts);
    }
    if let Some(order) = data.shift_remove("prompt_order").filter(Value::is_array) {
        // The export has the order itself where a preset has a list of them.
        let listed = order.get(0).is_some_and(|first| first.get("order").is_some());
        let order = if listed { order } else { json!([{ "character_id": LIVE as u64, "order": order }]) };
        raw.insert("prompt_order".into(), order);
    }
    raw
}

/// Settings that go by another name now: from, to, the value it applies to, and what it becomes.
/// `None` is any value, and the value it had.
///
/// SillyTavern drops an old name after the first line about it, so that the ones below it never
/// count. Every line counts here, which is what they are for.
type Renamed = (&'static str, &'static str, Option<Value>, Option<Value>);

fn renamed(mut preset: Map<String, Value>) -> Map<String, Value> {
    let (yes, no) = (Some(json!(true)), Some(json!(false)));
    let rules: [Renamed; 11] = [
        ("names_in_completion", "names_behavior", yes.clone(), Some(json!(1))),
        ("chat_completion_source", "chat_completion_source", Some(json!("palm")), Some(json!("makersuite"))),
        ("custom_prompt_post_processing", "custom_prompt_post_processing", Some(json!("claude")), Some(json!("merge"))),
        ("image_inlining", "media_inlining", no.clone(), no),
        ("image_inlining", "media_inlining", yes.clone(), yes.clone()),
        ("video_inlining", "media_inlining", yes.clone(), yes.clone()),
        ("audio_inlining", "media_inlining", yes.clone(), yes.clone()),
        ("claude_use_sysprompt", "use_sysprompt", yes.clone(), yes.clone()),
        ("use_makersuite_sysprompt", "use_sysprompt", yes.clone(), yes.clone()),
        ("openrouter_sort_models", "sort_models", None, None),
        ("openrouter_group_models", "group_models", yes.clone(), yes),
    ];
    let mut old: Vec<&str> = Vec::new();
    for (from, to, when, becomes) in rules {
        let Some(value) = preset.get(from).cloned() else { continue };
        if when.is_none_or(|when| when == value) {
            preset.insert(to.into(), becomes.unwrap_or(value));
        }
        if from != to {
            old.push(from);
        }
    }
    for name in old {
        preset.shift_remove(name);
    }
    if preset.get("ai21_model").and_then(Value::as_str).is_some_and(|model| model.starts_with("j2-")) {
        preset.insert("ai21_model".into(), json!("jamba-large"));
    }
    preset
}

/// The orders, with a live one that has each prompt in it. One nobody listed goes to the end, or it
/// would be nowhere to be seen.
fn ordered(mut orders: Vec<Value>, prompts: &[Value]) -> Vec<Value> {
    if !orders.iter().any(live) {
        orders.push(json!({ "character_id": LIVE as u64, "order": defaults("order") }));
    }
    let known: HashSet<&Value> = prompts.iter().filter_map(identifier).collect();
    let Some(live) = orders.iter_mut().find(|list| live(list)).and_then(Value::as_object_mut) else { return orders };
    let mut order = live.get("order").and_then(Value::as_array).cloned().unwrap_or_default();
    order.retain(|entry| identifier(entry).is_some_and(|id| known.contains(id)));
    let listed: HashSet<Value> = order.iter().filter_map(identifier).cloned().collect();
    let forgotten = prompts.iter().filter_map(identifier).filter(|id| !listed.contains(*id));
    order.extend(forgotten.map(|id| json!({ "identifier": id, "enabled": true })));
    live.insert("order".into(), order.into());
    orders
}
