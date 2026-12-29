//! What a card costs a chat, and the few things that are really wrong with one.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Section, TEXTS, Work};
use crate::js;
use crate::lore::Entry;
use crate::macros::{Environment, Extra, Moment, Runtime, Variables, next_macro, substitute};
use crate::random::Random;

/// Something that breaks a card. Style, and what somebody left empty on purpose, is theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub section: Section,
    /// The field or the item it is in.
    pub at: String,
    pub text: String,
}

/// What a part of a card takes up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Weight {
    pub label: String,
    pub section: Section,
    /// The entry it is, where it is one.
    pub entry: Option<u64>,
    pub tokens: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    /// What goes along with every reply.
    pub always: Vec<Weight>,
    pub total: usize,
    pub first_message: usize,
    pub longest_greeting: usize,
    /// The other greetings, by their numbers.
    pub greetings: BTreeMap<u32, usize>,
    /// Each entry that only goes along when it is set off.
    pub lore: Vec<Weight>,
    /// Each long text, by its key.
    pub texts: BTreeMap<&'static str, usize>,
}

impl Cost {
    /// What a section adds up to, the greetings by their first.
    pub fn of(&self, section: Section) -> usize {
        if section == Section::Greetings {
            return self.first_message;
        }
        self.always.iter().filter(|weight| weight.section == section).map(|weight| weight.tokens).sum()
    }
}

/// The macros in a text, and whether a prompt would know each. This asks the very code that fills them
/// in, so the two can't differ. `own` is what stands for something in this one text.
pub fn macros<'t>(text: &'t str, own: &[&str]) -> Vec<(Range<usize>, &'t str, bool)> {
    let extra = own.iter().map(|name| ((*name).to_owned(), Extra::Always(String::new()))).collect();
    let environment =
        Environment { character: "Character".into(), user: "User".into(), extra, ..Environment::default() };
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((before, _, after)) = next_macro(rest) {
        let start = text.len() - rest.len() + before.len();
        let range = start..text.len() - after.len();
        let whole = &text[range.clone()];
        let mut runtime = Runtime::new(Variables::new(), Variables::new(), Moment::default(), Random::seeded(0));
        substitute(whole, &environment, "", &mut runtime, "");
        found.push((range, whole, runtime.warnings.is_empty()));
        rest = after;
    }
    found
}

/// What stands for something in this text of a card alone.
pub fn own_macros(key: &str) -> &'static [&'static str] {
    // What the preset says there, which these two take the place of.
    if matches!(key, "system_prompt" | "post_history_instructions") { &["original"] } else { &[] }
}

/// Each macro nobody knows, once.
pub fn unknown_macros<'t>(text: &'t str, own: &[&str]) -> Vec<&'t str> {
    let mut unknown = Vec::new();
    for (_, whole, known) in macros(text, own) {
        if !known && !unknown.contains(&whole) {
            unknown.push(whole);
        }
    }
    unknown
}

fn is_blank(text: &str) -> bool {
    js::trim(text).is_empty()
}

fn has_keys(entry: &Entry) -> bool {
    entry.texts("key").into_iter().any(|key| !is_blank(key))
}

impl Work {
    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let mut add = |section, at: &str, text: String| problems.push(Problem { section, at: at.to_owned(), text });
        if is_blank(self.name()) {
            add(Section::Identity, "Name", "The card has no name.".into());
        }
        if is_blank(self.text("first_mes")) {
            let text = "The first message is empty, so new chats would open blank.";
            add(Section::Greetings, "First message", text.into());
        }
        let nobody = |whole: &str| format!("Unknown macro {whole}");
        for (key, section, label) in TEXTS {
            for whole in unknown_macros(self.text(key), own_macros(key)) {
                add(section, label, nobody(whole));
            }
        }
        for (index, (_, text)) in self.greetings.iter().enumerate() {
            for whole in unknown_macros(text, &[]) {
                add(Section::Greetings, &format!("Greeting {}", index + 2), nobody(whole));
            }
        }
        for entry in self.book.entries() {
            let label = entry.label();
            if !entry.flag("disable") && !entry.flag("constant") && !has_keys(entry) {
                add(Section::Lorebook, &label, "This entry has no keys, so it can never fire.".into());
            }
            for whole in unknown_macros(entry.text("content"), &[]) {
                add(Section::Lorebook, &label, nobody(whole));
            }
        }
        problems
    }

    /// What it costs, by `count`.
    pub fn cost(&self, count: impl Fn(&str) -> usize) -> Cost {
        let count = |text: &str| if is_blank(text) { 0 } else { count(text) };
        let texts: BTreeMap<_, _> = TEXTS.into_iter().map(|(key, ..)| (key, count(self.text(key)))).collect();
        let weigh = |(key, section, label): (&str, Section, &str)| {
            let label = match key {
                "mes_example" => "Examples",
                "post_history_instructions" => "Post-history",
                _ => label,
            };
            Weight { label: label.into(), section, entry: None, tokens: texts[key] }
        };
        let told = TEXTS.into_iter().filter(|(key, ..)| !matches!(*key, "first_mes" | "creator_notes"));
        let mut always: Vec<Weight> = told.map(weigh).collect();
        let live = || self.book.entries().into_iter().filter(|entry| !entry.flag("disable"));
        let constant = live().filter(|entry| entry.flag("constant")).map(|entry| count(entry.text("content"))).sum();
        let label = "Always-on lore".into();
        always.push(Weight { label, section: Section::Lorebook, entry: None, tokens: constant });
        always.retain(|weight| weight.tokens > 0);

        let greetings: BTreeMap<u32, usize> = self.greetings.iter().map(|(id, text)| (*id, count(text))).collect();
        let first_message = texts["first_mes"];
        let lore = live().filter(|entry| !entry.flag("constant")).map(|entry| Weight {
            label: entry.label(),
            section: Section::Lorebook,
            entry: Some(entry.uid()),
            tokens: count(entry.text("content")),
        });
        Cost {
            total: always.iter().map(|weight| weight.tokens).sum(),
            always,
            first_message,
            longest_greeting: greetings.values().copied().chain([first_message]).max().unwrap_or_default(),
            greetings,
            lore: lore.collect(),
            texts,
        }
    }
}

/// When an entry goes along, for somebody who has no reply to look at. `reach` is how many messages keys
/// are looked for in.
pub fn when(entry: &Entry, reach: f64) -> String {
    if entry.flag("disable") {
        return "Switched off, so it is never sent.".into();
    }
    if entry.flag("constant") {
        return "Always on: sent with every reply.".into();
    }
    let keys: Vec<&str> = entry.texts("key").into_iter().filter(|key| !is_blank(key)).collect();
    if keys.is_empty() {
        return "It has no keys, so it never fires.".into();
    }
    let shown: Vec<String> = keys.iter().take(3).map(|key| format!("‘{key}’")).collect();
    let named = match shown.split_last() {
        _ if keys.len() > 3 => format!("{} or {} more", shown.join(", "), keys.len() - 3),
        Some((last, before)) if !before.is_empty() => format!("{} or {last}", before.join(", ")),
        _ => shown.concat(),
    };
    let reach = entry.get("scanDepth").and_then(serde_json::Value::as_f64).unwrap_or(reach);
    let messages = if reach == 1.0 { "message".into() } else { format!("{} messages", js::number_to_string(reach)) };
    format!("Fires when {named} comes up in the last {messages}.")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::Card;
    use super::*;

    fn card(more: Value) -> Work {
        let mut data = json!({
            "name": "Mika", "description": "A student and influencer.", "first_mes": "Hi {{user}}, I am {{char}}.",
            "alternate_greetings": ["Second.", "Third."], "tags": ["OC"],
        });
        for (key, value) in more.as_object().unwrap() {
            data[key] = value.clone();
        }
        Work::new(Card::read(json!({ "spec": "chara_card_v2", "data": data })).unwrap())
    }

    fn book() -> Value {
        json!({ "entries": [
            { "keys": ["Talia", "Sister"], "content": "Her twin.", "enabled": true, "insertion_order": 1 },
            { "keys": [], "content": "Always here.", "constant": true, "enabled": true, "insertion_order": 2 },
        ]})
    }

    fn words(text: &str) -> usize {
        text.split_whitespace().count()
    }

    #[test]
    fn a_macro_is_known_if_a_prompt_knows_it() {
        let found = |text, own: &[&str]| -> Vec<(usize, String, bool)> {
            let found = macros(text, own).into_iter();
            found.map(|(range, whole, known)| (range.start, whole.to_owned(), known)).collect()
        };
        assert_eq!(
            found("Hi {{user}} and {{chra}}!", &[]),
            [(3, "{{user}}".into(), true), (16, "{{chra}}".into(), false)]
        );
        assert_eq!(unknown_macros("{{setvar::a::b}}{{getvar::c}}{{roll 2d6}}{{// hm }}{{x}}{{x}}{{", &[]), ["{{x}}"]);
        // SillyTavern puts the preset's own words there, and only there.
        let card = card(json!({ "system_prompt": "{{original}} Be kind.", "description": "{{original}}" }));
        let at: Vec<String> = card.problems().into_iter().map(|problem| problem.at).collect();
        assert_eq!(at, ["Description"]);
    }

    #[test]
    fn only_what_breaks_a_card_is_a_problem() {
        assert_eq!(card(json!({ "creator": "", "tags": [], "updates": [{ "text": "{{chra}}" }] })).problems(), []);
        let off = json!({ "entries": [{ "keys": [], "content": "x", "enabled": false }] });
        assert_eq!(card(json!({ "character_book": off })).problems(), []);
        let broken = card(json!({
            "name": " ", "first_mes": "", "alternate_greetings": ["Hello {{chra}}"],
            "character_book": { "entries": [{ "keys": [" "], "content": "x", "enabled": true }] },
        }));
        let at: Vec<_> = broken.problems().into_iter().map(|problem| (problem.section, problem.at)).collect();
        let expected = [
            (Section::Identity, "Name"),
            (Section::Greetings, "First message"),
            (Section::Greetings, "Greeting 2"),
            (Section::Lorebook, "#0"),
        ];
        assert_eq!(at, expected.map(|(section, at)| (section, at.to_owned())));
    }

    #[test]
    fn what_is_always_sent_what_opens_a_chat_and_lore_are_counted_apart() {
        let work = card(json!({ "character_book": book(), "updates": [{ "text": "Rewrote all of it." }] }));
        let cost = work.cost(words);
        let always: Vec<(&str, usize)> = cost.always.iter().map(|weight| (&*weight.label, weight.tokens)).collect();
        assert_eq!((cost.total, always), (6, vec![("Description", 4), ("Always-on lore", 2)]));
        assert_eq!((cost.first_message, cost.longest_greeting), (5, 5));
        assert_eq!(cost.lore.iter().map(|weight| (&*weight.label, weight.tokens)).collect::<Vec<_>>(), [("Talia", 2)]);
        let sections = [Section::Definition, Section::Greetings, Section::Lorebook, Section::Metadata];
        assert_eq!(sections.map(|section| cost.of(section)), [4, 5, 2, 0]);
    }

    #[test]
    fn when_an_entry_goes_along_is_said_in_words() {
        let work = card(json!({ "character_book": book() }));
        let entries = work.book().entries();
        assert_eq!(when(entries[0], 2.0), "Fires when ‘Talia’ or ‘Sister’ comes up in the last 2 messages.");
        assert_eq!(when(entries[1], 2.0), "Always on: sent with every reply.");
        let with = |field: &str, value: Value| {
            let mut entry = Entry::clone(entries[0]);
            entry.set(field, value);
            when(&entry, 1.0)
        };
        assert_eq!(with("key", json!([" "])), "It has no keys, so it never fires.");
        assert_eq!(with("disable", json!(true)), "Switched off, so it is never sent.");
        assert_eq!(
            with("key", json!(["a", "b", "c", "d", "e"])),
            "Fires when ‘a’, ‘b’, ‘c’ or 2 more comes up in the last message."
        );
    }
}
