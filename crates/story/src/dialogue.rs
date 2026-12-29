//! Finding speech in a piece of text, so that it can be coloured.

use std::ops::Range;

/// Everything between a pair of double quotes, straight or curly, the quotes included: colouring
/// only the words would leave the marks looking like they belong to somebody else.
///
/// Speech never runs over a line break, nor over anything in `gaps`, which is where a paragraph's
/// inline code sits. A quote that is never closed isn't speech.
pub fn speech(text: &str, gaps: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find(['"', '“']).map(|at| from + at) {
        let straight = text[start..].starts_with('"');
        let (inside, close) = if straight { (start + 1, '"') } else { (start + '“'.len_utf8(), '”') };
        from = inside;
        if gaps.iter().any(|gap| gap.contains(&start)) {
            continue;
        }
        let limit = gaps.iter().map(|gap| gap.start).filter(|gap| *gap >= inside).min().unwrap_or(text.len());
        let rest = &text[inside..limit];
        if let Some(at) = rest.find(['\n', '\r', close]).filter(|at| rest[*at..].starts_with(close)) {
            from = inside + at + close.len_utf8();
            found.push(start..from);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'t>(text: &'t str, gaps: &[Range<usize>]) -> Vec<&'t str> {
        speech(text, gaps).into_iter().map(|range| &text[range]).collect()
    }

    #[test]
    fn pairs_of_quotes() {
        assert_eq!(found("She said \"hello\", then “goodbye”.", &[]), ["\"hello\"", "“goodbye”"]);
        assert_eq!(found("\"one\" and 'two' and \"three\" then \"unfinished", &[]), ["\"one\"", "\"three\""]);
        assert_eq!(found("\"\" \"a\"\"b\"", &[]), ["\"\"", "\"a\"", "\"b\""]);
        assert!(found("”backwards“ no words", &[]).is_empty());
    }

    #[test]
    fn one_kind_inside_the_other() {
        assert_eq!(found("\"“Trust me,” she said\"", &[]), ["\"“Trust me,” she said\""]);
        assert_eq!(found("“he said \"no\" twice”", &[]), ["“he said \"no\" twice”"]);
        // Nothing closes the curly one, so the straight pair after it still counts.
        assert_eq!(found("“never closed \"but this is\"", &[]), ["\"but this is\""]);
    }

    #[test]
    fn a_line_break_ends_it() {
        assert!(found("\"first\nsecond\"", &[]).is_empty());
        assert_eq!(found("\"first\n\"second\"", &[]), ["\"second\""]);
    }

    #[test]
    fn code_ends_it_too() {
        // Its second quote is inside the code, so the pair that counts is the one after it.
        let code = |text: &str| {
            let start = text.find('`').unwrap();
            let end = text.rfind('`').unwrap() + 1;
            start..end
        };
        for (text, speech) in [
            ("\"press `x` now\" \"then\"", vec!["\" \""]),
            ("`\"x\"` \"y\"", vec!["\"y\""]),
            ("\"y\" `\"x\"`", vec!["\"y\""]),
            ("\"a\"`x`\"b\"", vec!["\"a\"", "\"b\""]),
        ] {
            assert_eq!(found(text, &[code(text), 0..0]), speech, "{text}");
        }
    }
}
