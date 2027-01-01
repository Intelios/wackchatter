//! What is a word at all.
//!
//! People write more than English into these fields: macros in curly brackets, commands, links, tags, code, names with
//! capitals in the middle. Whatever nobody would look up in a dictionary isn't a word here. The rest comes out in
//! order, with what stands between, because that says which words belong together.

use std::ops::Range;

use crate::letters::letter;

/// A part of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub at: Range<usize>,
    pub what: What,
    /// It hangs on the word before it by a hyphen.
    pub joined: bool,
    /// Somebody was interrupted in the middle of it, or can't get it out: a hyphen or a dash follows, and then nothing.
    pub cut: bool,
    /// Dots follow, which mostly come after a whole word.
    pub trails: bool,
    /// There is an apostrophe right before it, and right after it.
    pub tick: [bool; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Word,
    /// Figures, also with letters after them.
    Number,
    /// A comma and the like, or a quotation mark.
    Pause,
    /// The end of a sentence or of a line.
    Stop,
    /// Something that isn't English, and isn't meant to be.
    Other,
}

/// Endings by which a name with a dot in it is a file or a place on the internet, and not two sentences without room.
const ENDINGS: [&str; 34] = [
    "com", "org", "net", "io", "dev", "ai", "app", "co", "uk", "de", "eu", "gg", "me", "tv", "png", "jpg", "jpeg",
    "gif", "webp", "svg", "pdf", "txt", "md", "json", "yaml", "toml", "csv", "zip", "db", "exe", "html", "js", "ts",
    "rs",
];

/// Everything in a text, in order.
pub fn pieces(text: &str) -> Vec<Piece> {
    let mut all = Vec::with_capacity(text.len() / 4);
    let mut at = 0;
    let mut begins = true;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        // What is skipped as a whole.
        let skipped = match c {
            '{' if rest.starts_with("{{") => macro_end(rest),
            '<' => tag_end(rest),
            '`' => code_end(rest, begins),
            '/' if begins => command_end(rest),
            _ => None,
        };
        if let Some(end) = skipped {
            push(&mut all, at..at + end, What::Other);
            (at, begins) = (at + end, false);
            continue;
        }
        if c.is_alphanumeric() || c == '@' || c == '#' {
            at += run(text, at, &mut all);
            begins = false;
            continue;
        }
        let what = match c {
            '\n' => Some(What::Stop),
            '.' | '!' | '?' | '…' | '。' | '！' | '？' => Some(What::Stop),
            ',' | ';' | ':' | '"' | '“' | '”' | '„' | '«' | '»' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '—'
            | '–' | '=' | '+' | '/' | '\\' | '`' | '<' | '>' => Some(What::Pause),
            _ => None,
        };
        if let Some(what) = what {
            push(&mut all, at..at + c.len_utf8(), what);
        }
        begins = c == '\n' || begins && c.is_whitespace();
        at += c.len_utf8();
    }
    all
}

/// The lines of a text, each with what ends it. Nothing in one has to do with what is in another, so that they can be
/// read one by one, and what goes on over several of them, like code, is one.
pub fn lines(text: &str) -> Vec<Range<usize>> {
    let mut all = Vec::new();
    // Where the one begins that isn't over yet, and the last of its lines.
    let (mut from, mut line, mut at) = (0, 0, 0);
    while let Some(next) = text[at..].find(['\n', '{', '<', '`']) {
        at += next;
        let rest = &text[at..];
        let skipped = match rest.as_bytes()[0] {
            b'{' if rest.starts_with("{{") => macro_end(rest),
            b'<' => tag_end(rest),
            b'`' => code_end(rest, text[line..at].trim().is_empty()),
            _ => None,
        };
        let ends = rest.starts_with('\n');
        at += skipped.unwrap_or(1);
        if ends {
            all.push(from..at);
            (from, line) = (at, at);
        }
    }
    if from < text.len() {
        all.push(from..text.len());
    }
    all
}

fn push(all: &mut Vec<Piece>, at: Range<usize>, what: What) {
    // One line after another is one stop, and nothing after a stop is a pause.
    let same = matches!(what, What::Stop | What::Pause)
        && all.last().is_some_and(|last| last.what == What::Stop || last.what == what && what == What::Pause);
    if !same {
        all.push(Piece { at, what, joined: false, cut: false, trails: false, tick: [false; 2] });
    }
}

/// Reads everything up to the next space that begins like a word, and says how long it is.
fn run(text: &str, from: usize, all: &mut Vec<Piece>) -> usize {
    let rest = &text[from..];
    let end = rest.find(|c: char| c.is_whitespace() || "{}<>\"“”*|`".contains(c)).unwrap_or(rest.len());
    let whole = rest[..end].trim_end_matches(|c: char| ".,;:!?…)]'’—–-~_".contains(c));
    if is_address(whole) {
        push(all, from..from + whole.len(), What::Other);
        return whole.len();
    }
    let word = |c: char| c.is_alphanumeric() || c == '_' || ('\u{300}'..='\u{36f}').contains(&c);
    let mut at = 0;
    let mut joined = false;
    loop {
        let here = &rest[at..end];
        let mut long = here.find(|c| !word(c)).unwrap_or(here.len());
        // An apostrophe belongs to a word that goes on after it.
        while let Some(mark) = here[long..].chars().next().filter(|c| matches!(c, '\'' | '’')) {
            let after = &here[long + mark.len_utf8()..];
            if !after.starts_with(char::is_alphabetic) {
                break;
            }
            long += mark.len_utf8() + after.find(|c| !word(c)).unwrap_or(after.len());
        }
        if long == 0 {
            // It began with a sign that isn't a letter.
            let sign = here.chars().next().map_or(1, char::len_utf8);
            return at + sign.max(1);
        }
        // Emphasis, and not a part of the name.
        let found = here[..long].trim_end_matches('_');
        let inside = found.trim_start_matches('_');
        let start = from + at + (found.len() - inside.len());
        let here_is = start..start + inside.len();
        let before = text[..start].chars().next_back();
        let what = kind(inside);
        let next = here[long..].chars().next();
        let after = next.map_or("", |next| &here[long + next.len_utf8()..]);
        let hyphen = matches!(next, Some('-' | '\u{2010}' | '\u{2011}'));
        let goes_on = hyphen && after.starts_with(word);
        let cut = !goes_on && (hyphen || matches!(next, Some('—' | '–')) && !after.starts_with(word));
        let trails = next == Some('…') || here[long..].starts_with("..");
        if !inside.is_empty() {
            let tick = [before, next].map(|c| matches!(c, Some('\'' | '’')));
            all.push(Piece { at: here_is, what, joined, cut, trails, tick });
        }
        at += long;
        if !goes_on {
            return at;
        }
        joined = true;
        at += next.map_or(0, char::len_utf8);
    }
}

fn kind(word: &str) -> What {
    let first = word.chars().next().unwrap_or(' ');
    if first.is_numeric() {
        // The 1990s, the 3rd, 5ft.
        let after = word.trim_start_matches(|c: char| c.is_numeric());
        return if after.chars().count() <= 2 { What::Number } else { What::Other };
    }
    let foreign = |c: char| letter(c).is_none();
    if word.chars().any(foreign) {
        return What::Other;
    }
    // WackChatter, or eBay. McCoy and O'Brien are names like any other.
    let mut before = 'A';
    for (n, c) in word.chars().enumerate() {
        let name = n >= 2 && (word.starts_with("Mc") || word.starts_with("Mac") || matches!(before, '\'' | '’'));
        if c.is_uppercase() && before.is_lowercase() && !name {
            return What::Other;
        }
        before = c;
    }
    What::Word
}

/// A link, an address, or a file.
fn is_address(run: &str) -> bool {
    if run.starts_with(['@', '#']) || run.contains("://") || run.starts_with("www.") {
        return true;
    }
    if run.split_once('@').is_some_and(|(who, place)| !who.is_empty() && place.contains('.')) {
        return true;
    }
    let mut parts = run.split(['/', '?', '#', ':']).next().unwrap_or(run).split('.').rev();
    let last = parts.next().unwrap_or_default();
    let more = parts.clone().next().is_some_and(|before| !before.is_empty());
    // e.g., a.m., the U.S.
    let letters = run.contains('.') && run.split('.').all(|part| part.chars().count() <= 1);
    more && (letters
        || ENDINGS.contains(&last)
        || parts.all(|part| part.chars().count() == 1) && last.chars().count() == 1)
}

/// Past the brackets that close this macro. There may be others inside of it.
fn macro_end(rest: &str) -> Option<usize> {
    let mut depth = 0;
    let mut at = 0;
    while at < rest.len() {
        if rest[at..].starts_with("{{") {
            (depth, at) = (depth + 1, at + 2);
        } else if rest[at..].starts_with("}}") {
            (depth, at) = (depth - 1, at + 2);
            if depth == 0 {
                return Some(at);
            }
        } else {
            at += rest[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    None
}

fn tag_end(rest: &str) -> Option<usize> {
    let after = rest[1..].chars().next()?;
    if !after.is_alphabetic() && !matches!(after, '/' | '!' | '|' | '%') {
        return None;
    }
    let line = rest.split('\n').next()?;
    line.char_indices().take(400).find(|(_, c)| *c == '>').map(|(at, _)| at + 1)
}

/// Past code. Cards put speech in backticks as often as code, and that is English.
fn code_end(rest: &str, begins: bool) -> Option<usize> {
    if rest.starts_with("```") {
        return begins.then(|| rest[3..].find("```").map_or(rest.len(), |at| at + 6));
    }
    let line = rest[1..].split('\n').next()?;
    let inside = &line[..line.find('`')?];
    let code = inside.contains(|c: char| "=(){}[]<>;/\\_$#|&%^".contains(c))
        || inside.starts_with(['.', '-'])
        || inside.contains(" -");
    let name = !inside.contains(' ') && inside.contains(['.', ':', '-']);
    (code || name).then_some(inside.len() + 2)
}

/// Past the name of a command at the start of a line.
fn command_end(rest: &str) -> Option<usize> {
    let name = rest[1..].split(|c: char| c.is_whitespace()).next()?;
    let is_one =
        name.starts_with(char::is_alphabetic) && name.chars().all(|c| c.is_alphanumeric() || "-_?".contains(c));
    is_one.then_some(name.len() + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<&str> {
        pieces(text).into_iter().filter(|piece| piece.what == What::Word).map(|piece| &text[piece.at]).collect()
    }

    #[test]
    fn words_are_what_is_written_in_letters() {
        assert_eq!(words("It's *really* late, isn’t it?"), ["It's", "really", "late", "isn’t", "it"]);
        assert_eq!(words("a _quiet_ well-known café"), ["a", "quiet", "well", "known", "café"]);
        assert_eq!(words("rock'n'roll o'clock 'tis 'quoted'"), ["rock'n'roll", "o'clock", "tis", "quoted"]);
        assert_eq!(words("Room 101, the 1990s, 3rd floor, 5ft"), ["Room", "the", "floor"]);
        assert_eq!(words("灯台守は静かに笑った「Да」 and then"), ["and", "then"]);
        assert_eq!(words("Hello.How are you"), ["Hello", "How", "are", "you"]);
    }

    #[test]
    fn what_isnt_english_is_left_alone() {
        assert_eq!(words("{{user}} looks at {{random::{{char}}::sombody}} twice"), ["looks", "at", "twice"]);
        assert_eq!(words("/sendas name\nthen"), ["name", "then"]);
        assert_eq!(
            words("see https://exmple.com/a_b?c=dd, or www.foo.bar or mail bob@exmple.org"),
            ["see", "or", "or", "mail"]
        );
        assert_eq!(words("<START> hi <font color=red>there</font> 3 < 4"), ["hi", "there"]);
        assert_eq!(
            words("open chats.db and notes.txt, e.g. at 5 p.m. in the U.S."),
            ["open", "and", "at", "in", "the"]
        );
        assert_eq!(words("WackChatter has some_name and x2 but McCoy"), ["has", "and", "but", "McCoy"]);
        assert_eq!(words("```\nlet foo = 1;\n```\ndone"), ["done"]);
        assert_eq!(words("run `cargo --fix` and `four: thank you`"), ["run", "and", "four", "thank", "you"]);
        assert_eq!(words("@somebody #taag either"), ["either"]);
    }

    #[test]
    fn a_word_knows_what_it_hangs_on() {
        let all: Vec<_> =
            pieces("W-what do you wa- goin' 'em I me—").into_iter().filter(|one| one.what == What::Word).collect();
        assert_eq!(
            all.iter().map(|one| one.joined).collect::<Vec<_>>(),
            [false, true, false, false, false, false, false, false, false]
        );
        assert_eq!(
            all.iter().map(|one| one.cut).collect::<Vec<_>>(),
            [false, false, false, false, true, false, false, false, true]
        );
        assert_eq!((all[5].tick, all[6].tick), ([false, true], [true, false]));
        let text = "I th... that. Go… Wh..what? A.b, end.";
        let trails: Vec<_> = pieces(text).into_iter().filter(|one| one.trails).map(|one| &text[one.at]).collect();
        assert_eq!(trails, ["th", "Go", "Wh"]);
    }

    #[test]
    fn nothing_written_anywhere_breaks_it() {
        for text in [
            "",
            "'",
            "{{",
            "}}",
            "<",
            "`",
            "```",
            "/",
            "-",
            "a-",
            "-a",
            "_",
            "__a__",
            "é\u{301}x",
            "👩‍👩‍👧 hi",
            "a\u{0}b",
            "''a''",
            "…",
            "@",
            "#",
        ] {
            for piece in pieces(text) {
                assert!(text.get(piece.at.clone()).is_some(), "{text:?} {piece:?}");
            }
        }
    }
}
