//! A card's example dialogue as the conversations it is.

use std::sync::LazyLock;

use regress::Regex;

use crate::js;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// The person's, and not the character's.
    pub yours: bool,
    pub text: String,
}

/// The conversations in it, or `None` where it isn't written as `<START>` and lines of `{{user}}:` and
/// `{{char}}:`. Anything else would lose what no one of them says.
pub fn read(text: &str) -> Option<Vec<Vec<Line>>> {
    static START: LazyLock<Regex> =
        LazyLock::new(|| Regex::with_flags(r"^<START>[ \t]*$", "im").expect("a pattern of our own"));
    static SPEAKER: LazyLock<Regex> =
        LazyLock::new(|| Regex::with_flags(r"^\{\{(user|char)\}\}:[ \t]?(.*)$", "i").expect("a pattern of our own"));
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let body = js::trim(&text);
    if body.is_empty() {
        return Some(Vec::new());
    }
    let starts: Vec<_> = START.find_iter(body).map(|start| start.range()).collect();
    if starts.first().is_none_or(|first| first.start != 0) {
        return None;
    }
    let mut talks = Vec::new();
    for (index, start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).map_or(body.len(), |next| next.start);
        let mut lines: Vec<Line> = Vec::new();
        for said in body[start.end..end].trim_matches('\n').split('\n') {
            if let Some(found) = SPEAKER.find(said) {
                let of = |group: usize| found.group(group).map_or("", |range| &said[range]);
                lines.push(Line { yours: of(1).eq_ignore_ascii_case("user"), text: of(2).to_owned() });
            } else if let Some(last) = lines.last_mut() {
                last.text.push('\n');
                last.text.push_str(said);
            } else if !js::trim(said).is_empty() {
                return None;
            }
        }
        for line in &mut lines {
            line.text.truncate(line.text.trim_end_matches('\n').len());
        }
        talks.push(lines);
    }
    Some(talks)
}

/// The same as SillyTavern reads it.
pub fn write(talks: &[Vec<Line>]) -> String {
    let one = |lines: &Vec<Line>| {
        let said =
            lines.iter().map(|line| format!("\n{{{{{}}}}}: {}", if line.yours { "user" } else { "char" }, line.text));
        format!("<START>{}", said.collect::<String>())
    };
    talks.iter().map(one).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversations_come_back_out_as_they_went_in() {
        let text =
            "<START>\n{{user}}: Hi\n{{char}}: *waves* \"Hello.\"\nStill talking.\n<START>\n{{user}}: Bye\n<START>";
        let talks = read(text).unwrap();
        let said: Vec<Vec<(bool, &str)>> =
            talks.iter().map(|talk| talk.iter().map(|line| (line.yours, &*line.text)).collect()).collect();
        assert_eq!(
            said,
            [vec![(true, "Hi"), (false, "*waves* \"Hello.\"\nStill talking.")], vec![(true, "Bye")], vec![]]
        );
        assert_eq!(write(&talks), text);
        // Somebody who begins a line gets one to write in.
        let empty = vec![vec![Line { yours: true, text: String::new() }]];
        assert_eq!(read(&write(&empty)), Some(empty));
    }

    #[test]
    fn anything_else_stays_as_it_is() {
        assert_eq!(read("Mika: hi"), None);
        assert_eq!(read("<START>\nNarration first\n{{char}}: hi"), None);
        assert_eq!(read("<START> of it all\n{{char}}: hi"), None);
        assert_eq!(read("   "), Some(Vec::new()));
    }
}
