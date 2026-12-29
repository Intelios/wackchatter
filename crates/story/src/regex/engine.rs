//! Running one script.

use std::collections::HashMap;
use std::sync::Arc;

use regress::{Flags, Match, Regex};

use super::{Macros, Script, Substitute};

/// A pattern ready to use, with the one flag that belongs to replacing rather than to matching.
#[derive(Debug)]
pub struct Compiled {
    regex: Regex,
    /// Every match, not just the first.
    global: bool,
}

/// Patterns already compiled, so a script is read once for a whole transcript.
#[derive(Default)]
pub struct Patterns(HashMap<String, Option<Arc<Compiled>>>);

impl Patterns {
    pub fn get(&mut self, find: &str) -> Option<Arc<Compiled>> {
        if let Some(known) = self.0.get(find) {
            return known.clone();
        }
        let compiled = Compiled::new(find).map(Arc::new);
        self.0.insert(find.to_owned(), compiled.clone());
        compiled
    }
}

impl Compiled {
    /// Reads a find pattern, or `None` when it can't be one. A pattern that doesn't work does
    /// nothing, which is what lets someone type one.
    pub fn new(find: &str) -> Option<Self> {
        if find.is_empty() {
            return None;
        }
        // The last slash ends the pattern, and the letters after it are flags. Whatever follows
        // those is dropped, as SillyTavern does with the `1` in `/foo/g1`.
        let slashed = find.strip_prefix('/').and_then(|rest| {
            let end = rest.rfind('/').filter(|end| *end > 0)?;
            let after = &rest[end + 1..];
            let letters = after.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(after.len());
            Some((&rest[..end], &after[..letters]))
        });
        let (pattern, flags) = match slashed {
            Some((pattern, flags)) if flags.is_empty() || known_flags(flags) => (pattern, flags),
            // Not an error: the text, slashes and all, becomes the pattern.
            _ => (find, ""),
        };
        // SillyTavern lets these through to the browser, which then refuses them.
        if flags.contains(['x', 'X', 'U', 'A', 'J']) {
            return None;
        }
        let flag = |letter| flags.contains(letter);
        let options = Flags {
            icase: flag('i'),
            multiline: flag('m'),
            dot_all: flag('s'),
            unicode: flag('u'),
            ..Flags::default()
        };
        Some(Self { regex: Regex::with_flags(pattern, options).ok()?, global: flag('g') })
    }

    /// Every match a browser would replace, in order.
    fn matches<'c>(&'c self, text: &'c str) -> impl Iterator<Item = Match> + 'c {
        let mut from = Some(0);
        std::iter::from_fn(move || {
            let start = from?;
            let found = self.regex.find_from(text, start).next();
            from = found.as_ref().filter(|_| self.global).and_then(|m| {
                // A match of nothing would be found again for ever, so the search steps over a
                // character, and is over at the end of the text.
                if m.range().is_empty() {
                    text[m.end()..].chars().next().map(|c| m.end() + c.len_utf8())
                } else {
                    Some(m.end())
                }
            });
            found
        })
    }
}

/// SillyTavern's own list, none of them twice.
fn known_flags(flags: &str) -> bool {
    flags.chars().enumerate().all(|(i, flag)| "gmixXsuUAJ".contains(flag) && !flags[..i].contains(flag))
}

/// Runs one script whatever its switches say, or returns `None` when it changes nothing. The
/// editor's tester shows what a script does even while it is off.
pub fn run(script: &Script, text: &str, macros: &mut dyn Macros, patterns: &mut Patterns) -> Option<String> {
    if script.find_regex.is_empty() || text.is_empty() {
        return None;
    }
    let find = find_pattern(script, macros);
    let compiled = patterns.get(&find)?;

    let source = format!("regex:{}", script.id);
    // `{{match}}` is another way to write `$0`.
    let template = template(&script.replace_string);
    let trims: Vec<String> = if template.iter().any(|part| !matches!(part, Part::Text(_))) {
        script
            .trim_strings
            .iter()
            .map(|trim| macros.expand(trim, "regex:trim"))
            .filter(|trim| !trim.is_empty())
            .collect()
    } else {
        Vec::new()
    };

    let mut out: Option<String> = None;
    let mut kept = 0;
    for found in compiled.matches(text) {
        let mut filled = String::new();
        for part in &template {
            let range = match part {
                Part::Text(text) => {
                    filled.push_str(text);
                    continue;
                }
                Part::Group(number) => found.group(*number),
                Part::Named(name) => found.named_group(name),
            };
            let mut value = range.map_or("", |range| &text[range]).to_owned();
            for trim in &trims {
                value = value.replace(trim.as_str(), "");
            }
            filled.push_str(&value);
        }
        let out = out.get_or_insert_with(|| String::with_capacity(text.len()));
        out.push_str(&text[kept..found.start()]);
        // Macros go in last, over the whole replacement, so one that arrived in a capture is
        // filled in too.
        out.push_str(&macros.expand(&filled, &source));
        kept = found.end();
    }
    let mut out = out?;
    out.push_str(&text[kept..]);
    Some(out)
}

/// The pattern with its macros filled in the way the script asks.
pub fn find_pattern(script: &Script, macros: &mut dyn Macros) -> String {
    let source = format!("regex:find:{}", script.id);
    match script.substitute_regex {
        Substitute::None => script.find_regex.clone(),
        Substitute::Raw => macros.expand(&script.find_regex, &source),
        Substitute::Escaped => macros.expand_escaped(&script.find_regex, &source),
    }
}

enum Part {
    Text(String),
    Group(usize),
    Named(String),
}

/// A replacement cut into plain text and captures.
fn template(replace: &str) -> Vec<Part> {
    const MATCH: &str = "{{match}}";
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut rest = replace;
    while let Some(c) = rest.chars().next() {
        let capture = if rest.get(..MATCH.len()).is_some_and(|word| word.eq_ignore_ascii_case(MATCH)) {
            // SillyTavern swaps `{{match}}` for `$0` before it looks for captures, so digits after
            // it join the number: `{{match}}1` is `$01`, which is the first capture.
            let digits = rest[MATCH.len()..].bytes().take_while(u8::is_ascii_digit).count();
            let number = &rest[MATCH.len()..MATCH.len() + digits];
            Some((Part::Group(number.parse().unwrap_or(0)), MATCH.len() + digits))
        } else if let Some(after) = rest.strip_prefix('$') {
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0 {
                // A number too long to read is a group nobody has.
                Some((Part::Group(after[..digits].parse().unwrap_or(usize::MAX)), 1 + digits))
            } else {
                after.strip_prefix('<').and_then(|name| {
                    name.find('>').filter(|end| *end > 0).map(|end| (Part::Named(name[..end].to_owned()), end + 3))
                })
            }
        } else {
            None
        };
        match capture {
            Some((part, length)) => {
                if !text.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                }
                parts.push(part);
                rest = &rest[length..];
            }
            None => {
                text.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    parts
}

/// Escapes a name for a pattern, SillyTavern's set exactly. It takes the slash, which would end
/// the pattern, and forgets `-` and `!`, which can still mean something between square brackets.
pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0b}' => out.push_str("\\v"),
            '\u{0c}' => out.push_str("\\f"),
            '\0' => out.push_str("\\0"),
            '.' | '^' | '$' | '*' | '+' | '?' | '{' | '}' | '[' | ']' | '\\' | '/' | '|' | '(' | ')' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}
