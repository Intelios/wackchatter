//! What a character's own page shows of their card, and how its texts read outside of a chat.

use std::sync::LazyLock;

use regress::Regex;
use serde_json::Value;

use super::{Card, named};
use crate::js;

/// A part of the card, folded until somebody wants to read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    pub label: String,
    /// More than one only for greetings, each to be read on its own.
    pub texts: Vec<String>,
}

/// An entry of the card's changelog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    /// Which version it is, or nothing.
    pub label: String,
    pub text: String,
}

/// Everything that is written on a card, in the order cards are written in.
pub fn folds(card: &Card) -> Vec<Fold> {
    let others: Vec<String> = card.texts("alternate_greetings").map(str::to_owned).collect();
    let others: Vec<String> = others.into_iter().filter(|text| !js::trim(text).is_empty()).collect();
    let one = |label: &str, field: &str| Fold { label: label.to_owned(), texts: vec![card.text(field).to_owned()] };
    let label = match others.len() {
        1 => "Alternate greeting".to_owned(),
        count => format!("Alternate greetings · {count}"),
    };
    let folds = [
        one("Description", "description"),
        one("Personality", "personality"),
        one("Scenario", "scenario"),
        one("First message", "first_mes"),
        Fold { label, texts: others },
        one("Example dialogue", "mes_example"),
        one("System prompt", "system_prompt"),
        one("Post-history instructions", "post_history_instructions"),
    ];
    folds.into_iter().filter(|fold| fold.texts.iter().any(|text| !js::trim(text).is_empty())).collect()
}

/// The changelog as it is stored, the newest first.
pub fn updates(card: &Card, character: &str, you: &str) -> Vec<Update> {
    let updates = card.data().get("updates").and_then(Value::as_array).into_iter().flatten();
    let read = updates.map(|update| {
        let text = |key: &str| update.get(key).and_then(Value::as_str).unwrap_or_default();
        Update { label: js::trim(text("label")).to_owned(), text: words(&readable(text("text"), character, you)) }
    });
    read.collect()
}

/// Card text with the names in it. Every other macro stays as it was written: this is for checking a
/// card, and one that vanished would hide what the card says.
pub fn readable(text: &str, character: &str, you: &str) -> String {
    static WHO: LazyLock<Regex> = LazyLock::new(|| pattern("<(char|user)>"));
    let text = named(text, character, you);
    let is_you = |who: &str| who.eq_ignore_ascii_case("<user>");
    WHO.replace_all_with(&text, |who| if is_you(&text[who.range()]) { you } else { character }.to_owned())
}

/// What the creator wrote about the card, or nothing.
pub fn notes(card: &Card, character: &str, you: &str) -> String {
    let notes = card.text("creator_notes");
    if js::trim(notes).is_empty() { String::new() } else { words(&readable(notes, character, you)) }
}

/// The first two paragraphs of a greeting, each on a line of its own, to tell it from the others by.
pub fn glimpse(greeting: &str) -> [String; 2] {
    let mut paragraphs = [String::new(), String::new()];
    let mut at = 0;
    for line in greeting.split('\n') {
        let words = line.split(js::is_space).filter(|word| !word.is_empty());
        let mut words = words.peekable();
        if words.peek().is_none() {
            at += usize::from(paragraphs.get(at).is_some_and(|paragraph| !paragraph.is_empty()));
            continue;
        }
        let Some(paragraph) = paragraphs.get_mut(at) else { break };
        for word in words {
            if !paragraph.is_empty() {
                paragraph.push(' ');
            }
            paragraph.push_str(word);
        }
    }
    paragraphs
}

/// Notes that somebody made a web page of, as the words on it. Pages aren't drawn here, so all the
/// rest would only be in the way. Notes that aren't one stay as they are.
pub fn words(text: &str) -> String {
    static PAGE: LazyLock<Regex> = LazyLock::new(|| pattern("</?[a-z!][^>]*>"));
    /// What goes, and what is left of it.
    static TAGS: LazyLock<[(Regex, &str); 6]> = LazyLock::new(|| {
        [
            (r"<!--[\s\S]*?-->", ""),
            (r"<(style|script)\b[\s\S]*?</\1\s*>", ""),
            (r"<br\s*/?>", "\n"),
            (r"<li\b[^>]*>", "\n- "),
            (r"</(p|div|h[1-6]|li|ul|ol|tr|table|section|article|header|footer|blockquote)\s*>", "\n"),
            (r"<[^>]+>", ""),
        ]
        .map(|(tag, left)| (pattern(tag), left))
    });
    static LETTER: LazyLock<Regex> = LazyLock::new(|| pattern(r"&(#x[0-9a-f]+|#\d+|[a-z]+);"));
    static GAP: LazyLock<Regex> = LazyLock::new(|| pattern(r"\n{3,}"));
    if PAGE.find(text).is_none() {
        return text.to_owned();
    }
    let text = TAGS.iter().fold(text.to_owned(), |text, (tag, left)| tag.replace_all(&text, left));
    let text = LETTER.replace_all_with(&text, |code| {
        let code = &text[code.range()];
        letter(code).unwrap_or_else(|| code.to_owned())
    });
    let lines: Vec<&str> = text.split('\n').map(js::trim).collect();
    js::trim(&GAP.replace_all(&lines.join("\n"), "\n\n")).to_owned()
}

/// What a page means by `&amp;` or `&#8220;`.
fn letter(code: &str) -> Option<String> {
    let code = code.strip_prefix('&')?.strip_suffix(';')?.to_ascii_lowercase();
    let named = match &*code {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        _ => {
            let number = code.strip_prefix('#')?;
            let number = match number.strip_prefix('x') {
                Some(digits) => u32::from_str_radix(digits, 16),
                None => number.parse(),
            };
            return number.ok().filter(|number| *number > 0).and_then(char::from_u32).map(String::from);
        }
    };
    Some(named.to_owned())
}

/// A pattern of our own, for which capitals make no difference.
fn pattern(source: &str) -> Regex {
    Regex::with_flags(source, "i").expect("a pattern of our own")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn card(data: Value) -> Card {
        Card::read(json!({ "spec": "chara_card_v2", "data": data })).unwrap()
    }

    #[test]
    fn a_card_folds_up_in_its_own_order() {
        let labels = |data: Value| {
            let folds = folds(&card(data)).into_iter();
            folds.map(|fold| (fold.label, fold.texts.len())).collect::<Vec<_>>()
        };
        let all = labels(json!({
            "scenario": "s", "description": "d", "mes_example": "  ", "alternate_greetings": ["One.", " ", "Two."],
            "first_mes": "f", "post_history_instructions": "p"
        }));
        let named = |label: &str| (label.to_owned(), 1);
        assert_eq!(
            all,
            [
                named("Description"),
                named("Scenario"),
                named("First message"),
                ("Alternate greetings · 2".into(), 2),
                named("Post-history instructions")
            ]
        );
        assert_eq!(labels(json!({ "alternate_greetings": ["Hi!", "\n"] })), [named("Alternate greeting")]);
        assert_eq!(labels(json!({ "alternate_greetings": [" "] })), []);
    }

    #[test]
    fn a_text_has_names_in_it_and_every_other_macro() {
        let text = "{{char}} waves at {{User}}. <USER> waves back at <char>. {{random:a,b}}";
        assert_eq!(readable(text, "Mira", "Sam"), "Mira waves at Sam. Sam waves back at Mira. {{random:a,b}}");
    }

    #[test]
    fn a_web_page_is_read_as_its_words() {
        let page = "<div style=\"color: red\">\n  <!-- a header -->\n  <style>.x { color: red; }</style>\n  <h1>Mira</h1>\n  \
                    <div>Keeper &amp; heiress<br>Rated &#8220;slow&#x201D; &nope;</div>\n  <ul><li>One</li><li>Two</li></ul>\n</div>";
        assert_eq!(words(page), "Mira\n\nKeeper & heiress\nRated “slow” &nope;\n\n- One\n\n- Two");
        let plain = "  Written for slow evenings.\n\n    Set in on purpose. 1 < 2";
        assert_eq!(words(plain), plain);
    }

    #[test]
    fn updates_are_listed_as_they_are_stored() {
        let card = card(json!({ "updates": [
            { "label": " 1.2 ", "text": "{{user}} has a <b>chair</b>." }, { "label": "1.1", "text": " " }, { "text": "The first." }
        ] }));
        let update = |label: &str, text: &str| Update { label: label.into(), text: text.into() };
        assert_eq!(updates(&card, "Mira", "Sam"), [update("1.2", "Sam has a chair."), update("", "The first.")]);
    }

    #[test]
    fn a_glimpse_is_two_paragraphs() {
        assert_eq!(
            glimpse("  First line.\nStill the first.\n\nSecond   paragraph.\r\n \r\nThird."),
            ["First line. Still the first.", "Second paragraph."]
        );
        assert_eq!(glimpse("\n\n Only this."), ["Only this.", ""]);
        assert_eq!(glimpse("\r\n  \r\n"), ["", ""]);
    }
}
