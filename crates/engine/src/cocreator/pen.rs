//! What a model is writing into the draft, while it is still at it.
//!
//! A call comes in as JSON, a few letters at a time. What there is of it is run as if it were all, on
//! the draft as it stands, and nothing of that is kept: the real edit is made once the call is whole.

use serde_json::{Map, Value, json};
use wackchatter_story::draft::Change;

use super::Desk;
use super::tools::{self, Bench, Done, other_names, plain};
use crate::session::called;

/// The arguments that are texts to be read as they are written. Half of any other says nothing.
const TEXTS: [&str; 2] = ["new_text", "text"];
/// What a new block goes by until it is there, and a number after the first.
const NEW: &str = "being-written";

/// What a call would do if this were all of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pen {
    /// The text it is about, by its place in the draft, once that is known.
    pub place: Option<String>,
    /// What it comes to so far. Nothing before the first words are there.
    pub changes: Vec<Change>,
    /// It writes the whole text, and doesn't change a part of it.
    pub afresh: bool,
    /// What people would call that place, once this is done.
    pub label: Option<String>,
}

impl Desk {
    /// What the model is writing with calls that weren't run yet: the id, the tool and the JSON of each, as
    /// far as that goes. Every one finds what those before it did.
    pub fn writing(&self, calls: &[(String, String, String)]) -> Vec<Pen> {
        // Where somebody types, nothing of it will be written.
        let (mut draft, mut seen) = (self.typed_draft(), self.now.told.draft.clone());
        let mut edit = self.now.next_edit();
        let mut pens: Vec<Pen> = Vec::new();
        for (at, (_, tool, json)) in calls.iter().enumerate() {
            let bench = Bench { draft: &draft, seen: &seen, references: &[], edit, half: true, ..self.bench() };
            let new = if at == 0 { NEW.to_owned() } else { format!("{NEW}-{}", at + 1) };
            let pen = self.pen(tool, json, &bench, &new);
            for change in &pen.changes {
                draft.make(change);
                seen.follow(change);
            }
            edit += u32::from(!pen.changes.is_empty());
            pens.push(pen);
        }
        pens
    }

    fn pen(&self, tool: &str, json: &str, bench: &Bench<'_>, new: &str) -> Pen {
        let mut args = so_far(json);
        let begun = TEXTS.iter().any(|text| args.keys().any(|key| is(key, text)));
        if !begun {
            // Which place it is about can be known before the first word is there.
            args.extend(TEXTS.map(|text| (text.to_owned(), json!("…"))));
        }
        let Ok(Done::Edit { mut changes, .. }) = tools::run(self.kind(), tool, &Value::Object(args), bench) else {
            return Pen::default();
        };
        rename(&mut changes, new);
        let is_text = |place: &str| !["/name", "/role", "/keys", "/label"].iter().any(|part| place.ends_with(part));
        let place = changes.iter().find(|change| change.after.is_string() && is_text(&change.place));
        let place = place.or_else(|| changes.first()).map(|change| change.place.clone());
        let label = place.as_deref().map(|place| {
            let mut then = bench.draft.clone();
            changes.iter().for_each(|change| then.make(change));
            called(self.kind(), &then, place)
        });
        let changes = if begun { changes } else { Vec::new() };
        Pen { place, changes, afresh: !plain(tool).contains("edit"), label }
    }
}

/// A new block gets another id every time it is made up, and here that is with every few letters.
fn rename(changes: &mut [Change], name: &str) {
    let new = changes.iter().find(|change| change.before.is_null() && change.place.ends_with("/name"));
    let Some(id) =
        new.and_then(|change| change.place.strip_prefix("prompt/")?.strip_suffix("/name")).map(str::to_owned)
    else {
        return;
    };
    for change in changes {
        change.place = change.place.replace(&id, name);
        for item in change.after.as_array_mut().into_iter().flatten().filter(|item| **item == *id) {
            *item = name.into();
        }
    }
}

fn is(key: &str, name: &str) -> bool {
    std::iter::once(name).chain(other_names(name).iter().copied()).any(|name| plain(name) == plain(key))
}

/// The arguments in the beginning of an object. The one it breaks off in is left out, unless it is a
/// text to be read as it is written.
fn so_far(json: &str) -> Map<String, Value> {
    let mut args = Map::new();
    let mut rest = json.trim_start().strip_prefix('{').unwrap_or_default();
    loop {
        rest = rest.trim_start_matches(|letter: char| letter.is_whitespace() || letter == ',');
        let Some((key, true, after)) = string(rest) else { return args };
        rest = after.trim_start().strip_prefix(':').unwrap_or_default().trim_start();
        if let Some((text, whole, after)) = string(rest) {
            if !whole && !TEXTS.iter().any(|text| is(&key, text)) {
                return args;
            }
            args.insert(key, text.into());
            rest = after;
            continue;
        }
        // Anything else is read once it is whole.
        let mut values = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
        match values.next() {
            // A number may go on.
            Some(Ok(value)) if values.byte_offset() < rest.len() => {
                rest = &rest[values.byte_offset()..];
                args.insert(key, value);
            }
            _ => return args,
        }
    }
}

/// The text `json` begins with, whether that is all of it, and what comes after.
fn string(json: &str) -> Option<(String, bool, &str)> {
    let body = json.strip_prefix('"')?;
    let mut escaped = false;
    let end = body.char_indices().find(|(_, letter)| match letter {
        _ if escaped => {
            escaped = false;
            false
        }
        '\\' => {
            escaped = true;
            false
        }
        letter => *letter == '"',
    });
    if let Some((end, _)) = end {
        let text = serde_json::from_str(&json[..end + 2]).unwrap_or_else(|_| body[..end].to_owned());
        return Some((text, true, &body[end + 1..]));
    }
    // Half of an escape is left for the next time: the longest is one of two halves of an emoji.
    for cut in 0..=12 {
        let Some(text) = body.len().checked_sub(cut).and_then(|end| body.get(..end)) else { continue };
        if let Ok(text) = serde_json::from_str(&format!("\"{text}\"")) {
            return Some((text, false, ""));
        }
    }
    Some((body.to_owned(), false, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_call_says_what_it_can() {
        let args = |json: &str| Value::Object(so_far(json));
        assert_eq!(args(r#"{"field": "first_mes"#), json!({}));
        assert_eq!(args(r#"{"field": "first_message", "te"#), json!({ "field": "first_message" }));
        assert_eq!(args(r#"{"field":"tags","number":1"#), json!({ "field": "tags" }));
        assert_eq!(args(r#"{"number":12, "text":"She said \"n"#), json!({ "number": 12, "text": "She said \"n" }));
        assert_eq!(args(r#"{"text":"a\"#), json!({ "text": "a" }));
        assert_eq!(args(r#"{"text":"a\ud83d\ude"#), json!({ "text": "a" }));
        assert_eq!(
            args(r#"{"keys":["a","b"],"text":"","on":true,"#),
            json!({ "keys": ["a", "b"], "text": "", "on": true })
        );
        assert_eq!(args(r#"{"old_text":"half of i"#), json!({}));
        assert_eq!(args(""), json!({}));
    }
}
