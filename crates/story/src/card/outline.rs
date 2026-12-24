//! Finding the sections somebody wrote into one of a card's texts.
//!
//! Cards are written by hand, in no agreed form. Some have markdown headings, some a bare
//! `Appearance:` on a line of its own, some the dialects in brackets, and many are one long paragraph.
//! This is the part that guesses, and finding nothing costs nobody anything: the text then stays in
//! one piece.
//!
//! Two rules keep it honest. It takes two of the same kind to make sections, because one is an
//! accident. And the parts are the whole text, cut up: a wrong guess puts a cut in an odd place, and
//! never loses a sentence.

use std::ops::Range;
use std::sync::LazyLock;

use regress::Regex;

use crate::js;

/// A part of a text, and what its author called it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Part {
    pub label: String,
    pub range: Range<usize>,
}

/// Long enough for "Likes & Secret Interests", and too short for a sentence.
const LONGEST_LABEL: usize = 60;
/// Somebody who writes every sentence in brackets offers no sections.
const MOST_GROUPS: usize = 30;

/// Cuts a text into the sections it has, if it has any. What comes before the first is called
/// `otherwise`.
///
/// Headings are tried first: a text with both is far more likely to be prose under headings that
/// mentions a list in brackets than the other way round.
pub(super) fn split(text: &str, otherwise: &str) -> Option<Vec<Part>> {
    if js::trim(text).is_empty() {
        return None;
    }
    let lines = lines(text);
    // From the surest to the riskiest. `## Appearance` can't be anything but a heading, and a line
    // that ends in a colon is only one by habit.
    for find in [markdown, xml, bracket, colon] {
        let found = find(&lines);
        if found.len() >= 2 {
            return Some(under_headings(text, &lines, &found, otherwise));
        }
    }
    for find in [plist, wpp] {
        let run = longest_run(&lines, find(&lines));
        if (2..=MOST_GROUPS).contains(&run.len()) {
            return Some(groups(text, &lines, &run, otherwise));
        }
    }
    None
}

struct Line<'t> {
    text: &'t str,
    start: usize,
}

impl Line<'_> {
    fn is_blank(&self) -> bool {
        js::trim(self.text).is_empty()
    }
}

/// Where a section begins, and what it is called there.
#[derive(Clone, Debug)]
struct Mark {
    label: String,
    line: usize,
}

fn lines(text: &str) -> Vec<Line<'_>> {
    let mut start = 0;
    text.split('\n')
        .map(|line| {
            let at = start;
            start += line.len() + 1;
            Line { text: line.strip_suffix('\r').unwrap_or(line), start: at }
        })
        .collect()
}

/// Every line that `label` has a name for.
fn marks(lines: &[Line<'_>], label: impl Fn(&str) -> Option<String>) -> Vec<Mark> {
    let named = |(line, one): (usize, &Line<'_>)| Some(Mark { label: label(js::trim(one.text))?, line });
    lines.iter().enumerate().filter_map(named).collect()
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a pattern of our own")
}

/// `## Appearance`. The space is what tells it from `#slice-of-life`, and tags are far more common in
/// cards than headings.
fn markdown(lines: &[Line<'_>]) -> Vec<Mark> {
    static HEADING: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(#{1,6})[ \t]+(\S.*)$"));
    let mut found = Vec::new();
    for (line, one) in lines.iter().enumerate() {
        let text = js::trim(one.text);
        let Some(heading) = HEADING.find(text) else { continue };
        let [level, words] = [1, 2].map(|n| heading.group(n).unwrap_or_default());
        // Some close a heading the way they opened it.
        let label = tidy(text[words].trim_end_matches('#'));
        if usable(&label) {
            found.push((level.len(), Mark { label, line }));
        }
    }
    // `# Mira` above `## Appearance` and `## Backstory` is a title and two headings, so only the
    // outermost level there is more than one of counts.
    let repeated = |level: &usize| found.iter().filter(|(other, _)| other == level).count() >= 2;
    let level = (1..=6).find(repeated);
    found.into_iter().filter(|(one, _)| Some(*one) == level).map(|(_, mark)| mark).collect()
}

/// `<appearance>`, when something closes it: `<START>` is in every second card, and nothing does. One
/// inside another isn't a section of its own.
fn xml(lines: &[Line<'_>]) -> Vec<Mark> {
    let name = |text: &str, from: &str| -> Option<String> {
        let inside = text.strip_prefix(from)?.split_once('>')?.0;
        let letters = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        (inside.starts_with(|c: char| c.is_ascii_alphabetic()) && inside.chars().all(letters)).then(|| inside.into())
    };
    let mut found: Vec<(Mark, bool)> = Vec::new();
    let mut open: Vec<String> = Vec::new();
    for (line, one) in lines.iter().enumerate() {
        let text = js::trim(one.text);
        if let Some(tag) = name(text, "<") {
            let mark = Mark { label: spelled_out(&tag), line };
            let rest = &text[tag.len() + 2..];
            if rest.is_empty() {
                if open.is_empty() {
                    found.push((mark, false));
                }
                open.push(tag);
            } else if rest
                .strip_suffix('>')
                .and_then(|rest| rest.strip_suffix(&*tag))
                .is_some_and(|r| r.ends_with("</"))
                && open.is_empty()
            {
                found.push((mark, true));
            }
        } else if let Some(tag) = name(text, "</")
            && text.len() == tag.len() + 3
            && open.last() == Some(&tag)
        {
            open.pop();
            if let Some((_, closed)) = found.last_mut().filter(|_| open.is_empty()) {
                *closed = true;
            }
        }
    }
    found.into_iter().filter(|(mark, closed)| *closed && usable(&mark.label)).map(|(mark, _)| mark).collect()
}

/// `[Appearance]`. A line of a PList or of W++ is in brackets as well, and is something else.
fn bracket(lines: &[Line<'_>]) -> Vec<Mark> {
    marks(lines, |text| {
        let inside = text.strip_prefix('[')?.strip_suffix(']')?;
        if inside.contains(['[', ']', '"', '=', '(', ')', '{', '}', ':']) {
            return None;
        }
        Some(tidy(inside)).filter(|label| usable(label) && words(label) <= 6)
    })
}

/// Words that begin a sentence. "She had one rule:" is one that ends in a colon, and a heading begins
/// with what it is about.
const OPENERS: &[&str] = &[
    "a", "all", "an", "and", "as", "at", "but", "for", "he", "her", "here", "his", "i", "if", "in", "it", "its", "my",
    "of", "on", "one", "our", "she", "so", "that", "the", "their", "them", "then", "there", "these", "they", "this",
    "those", "to", "we", "what", "when", "with", "you", "your",
];

/// `Appearance:`, with nothing after it. That leaves out the `Name: Mira` cards begin with and the
/// `{{user}}: Hello` of a dialogue.
fn colon(lines: &[Line<'_>]) -> Vec<Mark> {
    let found = marks(lines, |text| {
        let text = js::trim(text.trim_matches('*'));
        let label = tidy(js::trim_end(text.strip_suffix([':', '：'])?));
        let sentence = || label.contains(['.', ',', ';', '!', '?', '"', '(', ')']);
        let first = label.split(js::is_space).next().unwrap_or_default().to_lowercase();
        let heading = usable(&label)
            && words(&label) <= 5
            && !sentence()
            && !label.starts_with(char::is_lowercase)
            && !OPENERS.contains(&&*first);
        heading.then_some(label)
    });
    // A label with nothing under it is a sentence that ended oddly.
    let filled: Vec<Mark> = found
        .iter()
        .enumerate()
        .filter(|(n, mark)| {
            let end = found.get(n + 1).map_or(lines.len(), |next| next.line);
            lines[mark.line + 1..end].iter().any(|line| !line.is_blank())
        })
        .map(|(_, mark)| mark.clone())
        .collect();
    // Whoever puts an empty line before each heading does it before all of them, and nothing tells a
    // heading from a colon inside a paragraph better.
    let spaced = |mark: &&Mark| mark.line.checked_sub(1).is_none_or(|before| lines[before].is_blank());
    let spaced: Vec<Mark> = filled.iter().filter(spaced).cloned().collect();
    if spaced.len() >= 2 { spaced } else { filled }
}

/// `[Mira's body= "grey eyes", "long coat"]`. Whose body it is goes without saying.
fn plist(lines: &[Line<'_>]) -> Vec<Mark> {
    marks(lines, |text| {
        let inside = text.strip_prefix('[')?.strip_suffix(']')?;
        let (label, value) = inside.split_once(['=', ':'])?;
        if label.contains(['[', ']']) || js::trim(value).is_empty() {
            return None;
        }
        let label = js::trim(label);
        let owned = label.match_indices(['\'', '’']).find_map(|(at, mark)| {
            let what = label[at + mark.len()..].strip_prefix('s')?;
            let bare = js::trim_start(what);
            (bare.len() < what.len() && !bare.is_empty()).then_some(bare)
        });
        Some(spelled_out(&tidy(owned.unwrap_or(label)))).filter(|label| usable(label) && words(label) <= 5)
    })
}

/// `Body("grey eyes" + "long coat")`. The name is one word: `She smiled ("softly")` is prose.
fn wpp(lines: &[Line<'_>]) -> Vec<Mark> {
    static GROUP: LazyLock<Regex> =
        LazyLock::new(|| pattern(r#"^([A-Za-z][A-Za-z0-9_-]*)\(\s*["'][\s\S]*["']\s*\)[,;]?$"#));
    marks(lines, |text| {
        let group = GROUP.find(text)?;
        Some(spelled_out(&tidy(&text[group.group(1)?]))).filter(|label| usable(label))
    })
}

/// The longest stretch of groups with nothing but empty lines between them. They come in a block, and
/// one further down would give the last of them every word in between.
fn longest_run(lines: &[Line<'_>], groups: Vec<Mark>) -> Vec<Mark> {
    let (mut best, mut run): (Vec<Mark>, Vec<Mark>) = Default::default();
    for group in groups {
        let apart = |before: &Mark| lines[before.line + 1..group.line].iter().any(|line| !line.is_blank());
        if run.last().is_some_and(apart) {
            run.clear();
        }
        run.push(group);
        if run.len() > best.len() {
            best.clone_from(&run);
        }
    }
    best
}

/// A heading has its own line and everything under it, up to the next one.
fn under_headings(text: &str, lines: &[Line<'_>], marks: &[Mark], otherwise: &str) -> Vec<Part> {
    parts(text, lines, marks, otherwise, text.len())
}

/// A group is its own line and no more. Whatever comes after them all goes by the name of the field.
fn groups(text: &str, lines: &[Line<'_>], marks: &[Mark], otherwise: &str) -> Vec<Part> {
    let end = marks.last().and_then(|last| lines.get(last.line + 1)).map_or(text.len(), |line| line.start);
    let mut parts = parts(text, lines, marks, otherwise, end);
    if js::trim(&text[end..]).is_empty() {
        if let Some(last) = parts.last_mut() {
            last.range.end = text.len();
        }
    } else {
        parts.push(Part { label: otherwise.to_owned(), range: end..text.len() });
    }
    parts
}

fn parts(text: &str, lines: &[Line<'_>], marks: &[Mark], otherwise: &str, end: usize) -> Vec<Part> {
    let starts: Vec<usize> = marks.iter().map(|mark| lines[mark.line].start).collect();
    let first = starts.first().copied().unwrap_or(end);
    // Empty lines above the first are part of it.
    let above = !js::trim(&text[..first]).is_empty();
    let above = above.then(|| Part { label: otherwise.to_owned(), range: 0..first });
    let begins = if above.is_some() { first } else { 0 };
    let own = marks.iter().enumerate().map(|(n, mark)| {
        let start = if n == 0 { begins } else { starts[n] };
        Part { label: mark.label.clone(), range: start..starts.get(n + 1).copied().unwrap_or(end) }
    });
    above.into_iter().chain(own).collect()
}

/// A label without the stars and spaces around it.
fn tidy(raw: &str) -> String {
    let around = |c: char| js::is_space(c) || matches!(c, '*' | '_');
    let words = raw.trim_matches(around).split(js::is_space).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// `physical_appearance` as somebody would write it.
fn spelled_out(name: &str) -> String {
    let words = name.split(['_', '-']).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    let mut letters = js::trim(&words).chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn usable(label: &str) -> bool {
    label.encode_utf16().count() <= LONGEST_LABEL && label.chars().any(char::is_alphabetic)
}

fn words(label: &str) -> usize {
    label.split(js::is_space).filter(|word| !word.is_empty()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the sections of a text are called. The parts are always the whole text, cut up.
    fn labels(text: &str) -> Vec<String> {
        let parts = split(text, "Description").unwrap_or_default();
        if !parts.is_empty() {
            assert_eq!(parts.iter().map(|part| &text[part.range.clone()]).collect::<String>(), text);
            assert!(parts.iter().all(|part| !part.range.is_empty()), "{parts:?}");
        }
        parts.into_iter().map(|part| part.label).collect()
    }

    const NOTHING: [&str; 0] = [];

    #[test]
    fn it_takes_two_of_a_kind() {
        assert_eq!(labels("## Looks\nDark hair.\n\n## Past\nThe coast."), ["Looks", "Past"]);
        assert_eq!(labels("## Looks\nDark hair, and a lot of it."), NOTHING);
        assert_eq!(labels("## Looks\nDark hair.\n\nPast:\nThe coast."), NOTHING, "two accidents");
        assert_eq!(labels("One long paragraph, as in most cards."), NOTHING);
        assert_eq!(labels("  \n \n"), NOTHING);
    }

    #[test]
    fn the_surest_kind_wins() {
        let text = "## Looks\nDark.\n\n## Past\nThe coast.\n\nNotes:\nNone.\n\nHabits:\nNever sleeps.";
        assert_eq!(labels(text), ["Looks", "Past"]);
        assert_eq!(labels("[Looks]\nDark.\n\n[Past]\nThe coast.\n\nNotes:\nNone.\n\nMore:\nNone."), ["Looks", "Past"]);
        assert_eq!(labels("## Looks\n[Her body= \"grey\"]\n\n## Past\n[Her past= \"sea\"]"), ["Looks", "Past"]);
    }

    #[test]
    fn markdown_has_one_level_of_headings() {
        assert_eq!(labels("#slice-of-life\n#keeper\nShe is tired of it."), NOTHING);
        let text = "# Mira\nKeeps the light.\n\n## **Looks** ##\nDark.\n\n## Past\nThe coast.";
        assert_eq!(labels(text), ["Description", "Looks", "Past"], "a title and two headings");
        assert_eq!(
            labels("# Looks\nTall.\n\n## Hair\nDark.\n\n# Past\nThe coast.\n\n## School\nCold."),
            ["Looks", "Past"]
        );
        assert_eq!(labels("\n\n \n## Looks\r\nDark.\r\n\r\n## Past\r\nThe coast."), ["Looks", "Past"]);
    }

    #[test]
    fn a_tag_has_to_be_closed() {
        assert_eq!(labels("<looks>Dark.</looks>\n<past>The coast.</past>"), ["Looks", "Past"]);
        let text =
            "<physical_looks>\nDark.\n<hair>Long.</hair>\n</physical_looks>\n<back-story>\nThe coast.\n</back-story>";
        assert_eq!(labels(text), ["Physical looks", "Back story"]);
        assert_eq!(labels("<START>\n{{user}}: Hello\n<START>\n{{user}}: Hello"), NOTHING);
        assert_eq!(labels("<looks>\nDark.\n</looks>\n<past>\nThe coast, and no way back."), NOTHING);
    }

    #[test]
    fn a_colon_is_a_heading_when_everything_about_it_is() {
        assert_eq!(
            labels("Name: Mira\nAge: 34\n\nLooks:\nDark.\n\n**Past:**\nThe coast."),
            ["Description", "Looks", "Past"]
        );
        assert_eq!(
            labels("Likes & Secret Interests:\nSea glass.\n\nWays to speak：\nClipped."),
            ["Likes & Secret Interests", "Ways to speak"]
        );
        assert_eq!(labels("{{user}}: Hello\n{{char}}: Mm.\n{{user}}: Well?"), NOTHING);
        assert_eq!(labels("She had one rule:\nNever after dark.\n\nand then she said:\nnothing."), NOTHING);
        assert_eq!(labels("Looks:\nDark.\n\nPast:\nThe coast.\n\nNotes:"), ["Looks", "Past"], "nothing is under it");
        let text = "Looks:\n\nDark.\nMira made one promise:\nNever to leave.\n\nPast:\n\nThe coast.";
        assert_eq!(labels(text), ["Looks", "Past"], "the others have an empty line before them");
        assert_eq!(labels("Looks:\nDark.\nPast:\nThe coast.\nSkills:\nSails."), ["Looks", "Past", "Skills"]);
    }

    #[test]
    fn lists_in_brackets_are_one_section_a_line() {
        let text = "[Mira's temper= \"slow\", \"dry\"]\n[Mira’s body= \"grey eyes\"]\n<START>\n{{user}}: Hm?\n[Genre: sea; Tags: slow]";
        assert_eq!(labels(text), ["Temper", "Body", "Description"], "one further down isn't of them");
        assert_eq!(
            labels("Keeps the light.\n\n[Temper: \"slow\"]\n[Body: \"grey\"]\n"),
            ["Description", "Temper", "Body"]
        );
        assert_eq!(labels("[Mira's body= \"grey eyes\"]"), NOTHING);
        assert_eq!(labels("[the wiki](https://example.com)\n[the map](https://example.com/map)"), NOTHING);
        let many = |count: usize| (0..count).map(|n| format!("[Trait{n}: \"x\"]")).collect::<Vec<_>>().join("\n");
        assert_eq!((labels(&many(MOST_GROUPS)).len(), labels(&many(MOST_GROUPS + 1)).len()), (MOST_GROUPS, 0));

        let text = "[character(\"Mira\")\n{\nSpecies(\"Human\")\nMind(\"Dry\" + \"Slow\")\n}]";
        assert_eq!(labels(text), ["Description", "Species", "Mind", "Description"]);
        assert_eq!(labels("She smiled (\"softly\")\nHe answered (\"not at all\")"), NOTHING);
    }
}
