//! JSON as models write it: with thoughts, a sentence or a code fence around it, and a comma too
//! many.

use std::sync::LazyLock;

use regress::Regex;
use serde_json::{Map, Value};

/// The object in a reply that was to be nothing else. `None` when there is none that can be read.
pub fn object(reply: &str) -> Option<Map<String, Value>> {
    // Some write their thoughts into the reply. One of those may try out what the object could look
    // like, and nothing would begin or end where it seems to.
    static THOUGHTS: LazyLock<Regex> = LazyLock::new(|| pattern(r"<think(?:ing)?\s*>[\s\S]*?</think(?:ing)?>"));
    static COMMAS: LazyLock<Regex> = LazyLock::new(|| pattern(r",\s*(?=[}\]])"));
    let reply = THOUGHTS.replace_all(reply, " ");
    let object = reply.get(reply.find('{')?..=reply.rfind('}')?)?;
    let read = |text: &str| serde_json::from_str(text).ok();
    read(object).or_else(|| read(&COMMAS.replace_all(object, "")))
}

fn pattern(pattern: &str) -> Regex {
    Regex::with_flags(pattern, "iu").expect("a pattern of ours")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn whatever_is_around_it() {
        let read = |reply: &str| object(reply).map(Value::Object);
        let mira = Some(json!({ "name": "Mira", "of": [1, 2] }));
        for reply in [
            r#"{ "name": "Mira", "of": [1, 2] }"#,
            "Here you are:\n```json\n{ \"name\": \"Mira\", \"of\": [1, 2] }\n```\nAnything else?",
            r#"{ "name": "Mira", "of": [1, 2, ], }"#,
            r#"<think>Maybe { "name": "Bo" }?</think>{ "name": "Mira", "of": [1, 2] }"#,
            r#"<Thinking >{</THINKING> { "name": "Mira", "of": [1, 2] }"#,
        ] {
            assert_eq!(read(reply), mira, "{reply}");
        }
        for nothing in ["", "I can't.", "}{", "{ name: Mira }", "[1, 2]"] {
            assert_eq!(read(nothing), None, "{nothing}");
        }
    }
}
