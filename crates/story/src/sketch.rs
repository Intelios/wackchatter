//! A persona made out of a character's card: what a model is asked, and what is made of its answer.
//!
//! What a card doesn't say is left out and never made up. A persona goes into every request, so a
//! wrong fact in one is true for as long as somebody plays it. That is why the model is asked for
//! single facts, which can be looked through here, and not for a finished text.

use std::collections::HashSet;

use serde_json::Value;

use crate::js;
use crate::loose;
use crate::prompt::{Message, Role};

/// What of a card says who somebody is, with its macros filled in. The scenario isn't part of it: a
/// persona goes from one story to the next.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    pub description: String,
    pub personality: String,
    /// Often the only place that says what they look like.
    pub greeting: String,
}

/// A persona as a model had it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sketch {
    pub name: String,
    pub description: String,
}

/// What a description says about somebody, in this order.
const LABELS: [&str; 10] =
    ["Name", "Age", "Gender", "Species", "Nationality", "Height", "Body", "Hair", "Eyes", "Physical"];

/// Other words for them. Only words that mean the same: ethnicity isn't nationality, and stays a
/// line of its own.
const OTHER_WORDS: [(&str, &str); 19] = [
    ("full name", "Name"),
    ("character name", "Name"),
    ("sex", "Gender"),
    ("race", "Species"),
    ("origin", "Nationality"),
    ("build", "Body"),
    ("figure", "Body"),
    ("physique", "Body"),
    ("body type", "Body"),
    ("hair colour", "Hair"),
    ("hair color", "Hair"),
    ("hairstyle", "Hair"),
    ("eye colour", "Eyes"),
    ("eye color", "Eyes"),
    ("distinguishing features", "Physical"),
    ("distinguishing marks", "Physical"),
    ("notable features", "Physical"),
    ("features", "Physical"),
    ("marks", "Physical"),
];

/// What the model was asked to leave out: how somebody is, and what became of them, is up to whoever
/// plays them.
const LEFT_OUT: [&str; 36] = [
    "personality",
    "traits",
    "temperament",
    "demeanour",
    "demeanor",
    "backstory",
    "background",
    "history",
    "story",
    "scenario",
    "setting",
    "situation",
    "plot",
    "relationships",
    "likes",
    "dislikes",
    "quirks",
    "habits",
    "motivation",
    "motivations",
    "goals",
    "fears",
    "secrets",
    "speech",
    "voice",
    "dialogue",
    "example",
    "examples",
    "greeting",
    "first message",
    "abilities",
    "powers",
    "skills",
    "equipment",
    "inventory",
    "occupation",
];

/// The same, for a whole text where a fact should be.
const NOT_A_FACT: [&str; 2] = ["summary", "description"];

const STYLE: &str = "You are given a roleplay character. Reduce them to a short player profile — the handful of plain facts someone would need in order to play as this character: who they are and what they look like.

Write only what the source states or shows directly. If it never says how old they are, leave age out. If it never gives their nationality, leave it out. Do not estimate, do not infer from context, and do not fill a gap because the gap looks untidy — an omitted fact costs the reader nothing, and a guessed one is read as true forever.

Keep every value to a short phrase, not a sentence. Record appearance and identity: age, gender, species, where they are from, height, build, hair, eyes, and any distinguishing physical feature. Do not record temperament, manner, backstory, relationships, abilities, possessions, or the situation they happen to be in — none of that belongs in a player profile, and the profile is reused across completely different stories.";

const CONTRACT: &str = r#"Reply with a single JSON object and nothing else. No prose before or after it, no code fence.

{
  "name": "Iris",
  "fields": [
    { "label": "Name", "value": "Iris Benedetti" },
    { "label": "Age", "value": "23" },
    { "label": "Gender", "value": "Female" },
    { "label": "Nationality", "value": "Italian" },
    { "label": "Height", "value": "5'6\"" },
    { "label": "Hair", "value": "Long flowing natural golden blonde" },
    { "label": "Eyes", "value": "One emerald green, one sapphire blue" }
  ]
}

"name" is the short name to file the profile under, usually the first name. The "Name" field is the full name as the source gives it."#;

/// The request for one. No preset is in it: its prompts are about writing a story.
pub fn ask(source: &Source) -> Vec<Message> {
    let labels = LABELS.join(", ");
    let rules = format!(
        "Use these labels, in this order, and only these: {labels}. Omit any the source does not state — do not \
         write the label with an empty value, and never write \"unknown\" or \"unspecified\". One fact per field, \
         on one line."
    );
    let parts = [
        ("Description", &source.description),
        ("Personality", &source.personality),
        (
            "Opening message (prose in the character's voice — read it only for physical details the description \
             does not state)",
            &source.greeting,
        ),
    ];
    let mut about = format!("Name: {}", js::trim(&source.name));
    for (title, text) in parts {
        let text = js::trim(text);
        if !text.is_empty() {
            about.push_str(&format!("\n\n{title}:\n{text}"));
        }
    }
    let message = |role, text| Message { role, text, name: None, from: Vec::new() };
    vec![message(Role::System, format!("{STYLE}\n\n{CONTRACT}\n\n{rules}")), message(Role::User, about)]
}

/// On one line. The lines are what holds a description together.
fn on_one_line(text: &str) -> String {
    text.split(js::is_space).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Whether this is a way to say that the card didn't.
fn is_nothing(value: &str) -> bool {
    let value = value.to_lowercase();
    let signs = |sign: char| !value.is_empty() && value.chars().all(|c| c == sign);
    let not = ["stated", "specified", "given", "mentioned", "said"];
    matches!(&*value, "" | "unknown" | "undisclosed" | "unspecified" | "na" | "n/a" | "none" | "null" | "nil")
        || value.strip_prefix("not ").is_some_and(|rest| not.contains(&rest))
        || signs('-')
        || signs('—')
        || signs('?')
}

/// Makes a persona of the model's answer. `called` is the name on the card, for when it gives none.
/// The error is a sentence for whoever is waiting.
pub fn read(answer: &str, called: &str) -> Result<Sketch, &'static str> {
    let answer = loose::object(answer).ok_or("The model did not return readable JSON.")?;
    let fields = answer.get("fields").and_then(Value::as_array);
    let fields = fields.ok_or("The model returned JSON without a “fields” list.")?;
    let mut known: [Option<String>; LABELS.len()] = Default::default();
    let (mut others, mut seen) = (Vec::new(), HashSet::new());
    for field in fields {
        // A number where a label belongs means that it lost the thread.
        let text = |key: &str| field.get(key).and_then(Value::as_str).map(on_one_line);
        let (Some(label), Some(value)) = (text("label"), text("value")) else { continue };
        let label = label.trim_end_matches(':').trim_end();
        let key = label.to_lowercase();
        if is_nothing(&value) || key.is_empty() || LEFT_OUT.contains(&&*key) || NOT_A_FACT.contains(&&*key) {
            continue;
        }
        let same = OTHER_WORDS.iter().find(|(word, _)| *word == key).map(|(_, label)| *label);
        let ours =
            LABELS.iter().position(|label| same.map_or_else(|| label.to_lowercase() == key, |same| same == *label));
        // The first word on something is the one that counts.
        match ours {
            Some(at) => _ = known[at].get_or_insert(value),
            None if seen.insert(key) => others.push(format!("{label}: {value}")),
            None => {}
        }
    }
    if known.iter().all(Option::is_none) && others.is_empty() {
        return Err("The model returned no usable details for this card.");
    }
    let name = answer.get("name").and_then(Value::as_str).map(on_one_line).filter(|name| !name.is_empty());
    let name = name.or_else(|| known[0].clone()).unwrap_or_else(|| called.to_owned());
    known[0].get_or_insert_with(|| name.clone());
    let known = LABELS.iter().zip(known).filter_map(|(label, value)| Some(format!("{label}: {}", value?)));
    Ok(Sketch { name, description: known.chain(others).collect::<Vec<_>>().join("\n\n") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn made(name: Value, fields: &[(&str, &str)]) -> Result<Sketch, &'static str> {
        let fields: Vec<Value> =
            fields.iter().map(|(label, value)| json!({ "label": label, "value": value })).collect();
        read(&json!({ "name": name, "fields": fields }).to_string(), "Iris of the card")
    }

    fn lines(fields: &[(&str, &str)]) -> String {
        made("Iris".into(), fields).unwrap().description.replace("\n\n", " | ")
    }

    #[test]
    fn a_line_for_each_fact_in_one_order() {
        let sketch =
            made("Iris".into(), &[("eyes:", "Green"), ("AGE", "23"), ("Full  name", "Iris\nBenedetti")]).unwrap();
        assert_eq!(sketch.name, "Iris");
        assert_eq!(sketch.description, "Name: Iris Benedetti\n\nAge: 23\n\nEyes: Green");
        // Another word for something it has said already is the same thing again.
        assert_eq!(lines(&[("Hair colour", "Red"), ("Hair", "Blue")]), "Name: Iris | Hair: Red");
    }

    #[test]
    fn nothing_the_model_said_is_cut_short() {
        let long = "a scar from the left ear to the corner of the mouth ".repeat(12);
        let all: Vec<(&str, &str)> = LABELS.iter().map(|label| (*label, "yes")).collect();
        let more =
            [("Ethnicity", "Roma"), ("Tattoos", "Two"), ("Clothes", "Grey"), ("Scent", "Salt"), ("Scar", &*long)];
        let said = lines(&all.into_iter().chain(more).collect::<Vec<_>>());
        assert_eq!(said.split(" | ").count(), 15);
        assert!(said.ends_with(&format!("Scent: Salt | Scar: {}", long.trim())));
    }

    #[test]
    fn what_the_card_didnt_say_is_no_line() {
        for nothing in ["unknown", "N/A", "not stated", "Not specified", "—", "--", "??", " ", "None"] {
            assert_eq!(lines(&[("Age", nothing), ("Eyes", "Grey")]), "Name: Iris | Eyes: Grey", "{nothing}");
        }
        assert_eq!(
            lines(&[("Personality", "Kind"), ("Backstory:", "Long"), ("Eyes", "Grey")]),
            "Name: Iris | Eyes: Grey"
        );
    }

    #[test]
    fn a_persona_always_has_a_name() {
        assert_eq!(made(Value::Null, &[("Name", "Iris B.")]).unwrap().name, "Iris B.");
        let nameless = made(json!("  "), &[("Age", "23")]).unwrap();
        assert_eq!(
            (&*nameless.name, &*nameless.description),
            ("Iris of the card", "Name: Iris of the card\n\nAge: 23")
        );
    }

    #[test]
    fn an_answer_that_is_none_says_why() {
        assert!(read("I would rather not.", "I").unwrap_err().contains("readable JSON"));
        assert!(read("{\"name\": \"Iris\"}", "I").unwrap_err().contains("fields"));
        assert!(made("Iris".into(), &[("Age", "unknown")]).unwrap_err().contains("no usable details"));
        let odd = read(r#"{"fields": [7, null, {"label": 7, "value": "x"}, {"label": "Age", "value": "23"}]}"#, "Iris");
        assert_eq!(odd.unwrap().description, "Name: Iris\n\nAge: 23");
    }

    #[test]
    fn the_request_has_all_of_the_card_that_matters() {
        let greeting = "She looks up. ".repeat(400);
        let source = Source { name: " Iris ".into(), description: "Tall.".into(), greeting, ..Source::default() };
        let asked = ask(&source);
        assert_eq!(asked.iter().map(|message| message.role).collect::<Vec<_>>(), [Role::System, Role::User]);
        assert!(asked[0].text.contains("single JSON object") && asked[0].text.contains("Species, Nationality"));
        let about = &asked[1].text;
        assert!(
            about.starts_with("Name: Iris\n\nDescription:\nTall.\n\nOpening message") && !about.contains("Personality")
        );
        assert_eq!(about.matches("She looks up.").count(), 400);
    }
}
