//! A card, set out to be read while a chat goes on: what colour is her hair?
//!
//! It is a list of sections. A text with sections of its own is cut into those, and any other is one
//! section under the name of its field. Every letter of the card is in exactly one of them, so
//! whatever is guessed wrong, nothing is out of reach.

use std::collections::HashMap;
use std::ops::Range;

use serde_json::Value;

use super::Card;
use super::outline::split;
use crate::find::Haystack;
use crate::js;

/// A part of a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// Made from the field and the label, so that it stays the same when something is written above.
    pub id: String,
    /// The author's own word for it.
    pub label: String,
    pub text: String,
}

/// The texts worth reading again, in their order, and whether one may have sections. The examples and
/// the lorebook are full of `{{char}}: Hello`, which looks like any number of headings.
const FIELDS: [(&str, &str, bool); 6] = [
    ("description", "Description", true),
    ("personality", "Personality", true),
    ("scenario", "Scenario", true),
    ("mes_example", "Examples", false),
    ("lorebook", "Lorebook", false),
    ("updates", "Updates", false),
];

/// What people call the part about what somebody looks like.
const APPEARANCE: [&str; 8] = [
    "appearance",
    "appearances",
    "physical-appearance",
    "physical-description",
    "physical",
    "looks",
    "body",
    "features",
];

/// A card's sections. There is always one, even when nothing is in it. `fill` puts what is meant in
/// place of the macros.
pub fn sections(card: &Card, fill: impl Fn(&str) -> String) -> Vec<Section> {
    let mut sections = Vec::new();
    for (field, name, divides) in FIELDS {
        let text = match field {
            "lorebook" => fill(&book(card)),
            "updates" => fill(&updates(card)),
            field => fill(card.text(field)),
        };
        if js::trim(&text).is_empty() {
            continue;
        }
        let Some(parts) = divides.then(|| split(&text, name)).flatten() else {
            sections.push(Section { id: format!("field:{field}"), label: name.to_owned(), text });
            continue;
        };
        sections.extend(parts.into_iter().map(|part| {
            let id = match &*plain(&part.label) {
                "" => format!("{field}:section"),
                label => format!("{field}:{label}"),
            };
            Section { id, label: part.label, text: text[part.range].to_owned() }
        }));
    }
    if sections.len() < 2 {
        // With only one there is nothing to choose from, and nothing it has to be called.
        let text = sections.pop().map(|section| section.text).unwrap_or_default();
        return vec![Section { id: "card".into(), label: "Card".into(), text }];
    }
    // Somebody can look one way by day and another by night.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for section in &mut sections {
        let count = seen.entry(section.id.clone()).or_default();
        *count += 1;
        if *count > 1 {
            section.id = format!("{}-{count}", section.id);
        }
    }
    sections
}

/// The section to begin with: the one that was open last, or what they look like, which is what most
/// people open a card for.
pub fn first(sections: &[Section], last: Option<&str>) -> usize {
    let last = last.and_then(|last| sections.iter().position(|section| section.id == last));
    let looks = || sections.iter().position(|section| APPEARANCE.contains(&&*plain(&section.label)));
    last.or_else(looks).unwrap_or(0)
}

/// `Physical Description:` as `physical-description`.
fn plain(label: &str) -> String {
    let small = label.to_lowercase();
    let words = small.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit())).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join("-")
}

/// The card's own lorebook as one text. What sets an entry off is in it: one about a scar may never
/// say so. So are those that are switched off, because this is for reading.
fn book(card: &Card) -> String {
    let entries = card.data().get("character_book").and_then(|book| book.get("entries")?.as_array());
    let texts = entries.into_iter().flatten().map(|entry| {
        let text = |key: &str| js::trim(entry.get(key).and_then(Value::as_str).unwrap_or_default());
        let keys = entry.get("keys").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        let keys = joined(keys.map(js::trim), ", ");
        joined([&*joined([text("comment"), &keys], " — "), text("content")], "\n")
    });
    let texts: Vec<String> = texts.collect();
    joined(texts.iter().map(String::as_str), "\n\n")
}

/// The card's changelog as one text, the newest first.
fn updates(card: &Card) -> String {
    let updates = card.data().get("updates").and_then(Value::as_array).into_iter().flatten().map(|update| {
        let text = |key: &str| js::trim(update.get(key).and_then(Value::as_str).unwrap_or_default());
        joined([text("label"), text("text")], "\n")
    });
    let updates: Vec<String> = updates.collect();
    joined(updates.iter().map(String::as_str), "\n\n")
}

fn joined<'t>(texts: impl IntoIterator<Item = &'t str>, between: &str) -> String {
    texts.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(between)
}

/// Where somebody's words are in a card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hits {
    /// For each section, where in its text.
    pub places: Vec<Vec<Range<usize>>>,
    /// For each section, whether its label has the words.
    pub labels: Vec<bool>,
}

/// One letter is in half of any card.
const SHORTEST: usize = 2;

impl Hits {
    /// `None` when there is too little to look for.
    pub fn of(words: &str, sections: &[Section]) -> Option<Self> {
        let words = js::trim(words);
        if words.encode_utf16().count() < SHORTEST {
            return None;
        }
        let find = |text: &str| Haystack::new(text).find(words);
        Some(Self {
            places: sections.iter().map(|section| find(&section.text)).collect(),
            labels: sections.iter().map(|section| !find(&section.label).is_empty()).collect(),
        })
    }

    pub fn count(&self) -> usize {
        self.places.iter().map(Vec::len).sum()
    }

    /// The section to go to when the one that is open has none of them.
    pub fn elsewhere(&self, open: usize) -> Option<usize> {
        if self.places.get(open).is_some_and(|places| !places.is_empty()) {
            return None;
        }
        self.places.iter().position(|places| !places.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(data: Value) -> Vec<Section> {
        sections(&Card::read(json!({ "spec": "chara_card_v2", "data": data })).unwrap(), str::to_owned)
    }

    fn ids(sections: &[Section]) -> Vec<&str> {
        sections.iter().map(|section| &*section.id).collect()
    }

    #[test]
    fn a_card_is_its_fields_and_their_sections() {
        let all = read(json!({
            "description": "Past:\nThe coast.\n\nPhysical Description:\nDark hair.\n\nPast:\nAnother.",
            "personality": "Dry.", "scenario": "  ", "mes_example": "## One\nHm.\n\n## Two\nHm.",
            "character_book": { "entries": [
                { "keys": ["scar ", "", "seam"], "comment": " The dive ", "content": " Deep water.\n" },
                { "keys": [], "content": "" }, { "keys": ["lamp"], "content": "Brass.", "enabled": false }
            ] },
            "updates": [{ "label": "1.1", "text": "A lamp." }, { "text": "The first." }]
        }));
        assert_eq!(
            ids(&all),
            [
                "description:past",
                "description:physical-description",
                "description:past-2",
                "field:personality",
                "field:mes_example",
                "field:lorebook",
                "field:updates"
            ]
        );
        assert_eq!(all[5].text, "The dive — scar, seam\nDeep water.\n\nlamp\nBrass.");
        assert_eq!(all[6].text, "1.1\nA lamp.\n\nThe first.");
        assert_eq!(first(&all, None), 1, "what they look like");
        assert_eq!(first(&all, Some("field:lorebook")), 5);
        assert_eq!(first(&all, Some("description:gone")), 1);
    }

    #[test]
    fn one_section_is_the_card() {
        let one = read(json!({ "personality": "Dry." }));
        assert_eq!((ids(&one), &*one[0].text), (vec!["card"], "Dry."));
        assert_eq!(read(json!({}))[0].text, "");
    }

    #[test]
    fn words_are_found_in_every_section() {
        let all = read(
            json!({ "description": "Raven hair.", "personality": "Hates it when her HAIR is touched.", "scenario": "Late." }),
        );
        assert_eq!(Hits::of(" h ", &all), None);
        let hits = Hits::of("hair ", &all).unwrap();
        assert_eq!((hits.count(), hits.elsewhere(0), hits.elsewhere(2)), (2, None, Some(0)));
        assert_eq!(&all[1].text[hits.places[1][0].clone()], "HAIR");
        let hits = Hits::of("scenario", &all).unwrap();
        assert_eq!((hits.count(), &*hits.labels, hits.elsewhere(0)), (0, &[false, false, true][..], None));
    }
}
