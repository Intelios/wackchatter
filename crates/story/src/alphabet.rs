//! The order of names in a list: a browser's (`localeCompare`), which goes by Unicode's own rules.
//!
//! Letters count first. Their accents only decide between names that have the same letters, and
//! capitals between names that have the same accents as well.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Where a name stands among others.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Alphabetical {
    letters: Vec<(Kind, u32)>,
    /// One for every letter, with what is on or in it behind that.
    accents: Vec<u32>,
    capitals: Vec<bool>,
}

/// What comes before what.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Space,
    Sign,
    Money,
    Digit,
    Letter,
}

/// The signs somebody could put into a name, in their order.
const SIGNS: &str = "_-–—,;:!¡?¿.…·'\"«»()[]{}§¶@*/\\&#%†•`^°©®→+<=>|~★☆♥✿";
const MONEY: &str = "$£¥€";
/// The accents, in theirs. The last ones before the cedilla go through a letter.
const ACCENTS: &str =
    "\u{301}\u{300}\u{306}\u{302}\u{30c}\u{30a}\u{308}\u{30b}\u{303}\u{307}\u{338}\u{335}\u{327}\u{328}\u{304}";
/// Letters that stand between two others. There is room for them there.
const APART: u32 = 4;

impl Alphabetical {
    pub fn of(name: &str) -> Self {
        let mut place = Self::default();
        for letter in name.nfkd() {
            let small = letter.to_lowercase().next().unwrap_or(letter);
            let capital = small != letter;
            match small {
                'æ' => place.push("ae", capital),
                'œ' => place.push("oe", capital),
                'ß' => place.push("ss", capital),
                'ø' => place.push("o\u{338}", capital),
                'đ' | 'ð' => place.push("d\u{335}", capital),
                'ł' => place.push("l\u{335}", capital),
                '‘' | '’' => place.push("'\u{335}", capital),
                '“' | '”' | '„' => place.push("\"\u{335}", capital),
                _ => place.add(small, capital),
            }
        }
        place
    }

    /// Several letters that are written as one, or one and what is through it.
    fn push(&mut self, letters: &str, capital: bool) {
        for (n, letter) in letters.chars().enumerate() {
            if n == 1 && !is_combining_mark(letter) {
                // They come after the same letters on their own.
                self.accents.push(u32::MAX);
            }
            self.add(letter, capital);
        }
    }

    fn add(&mut self, letter: char, capital: bool) {
        let code = u32::from(letter) * APART;
        let among = |all: &str| all.chars().position(|one| one == letter).map(|at| at as u32);
        if is_combining_mark(letter) {
            self.accents.push(among(ACCENTS).map_or(code, |at| at + 2));
            return;
        }
        let letters = if let Some(digit) = letter.to_digit(10) {
            (Kind::Digit, digit)
        } else if letter.is_alphanumeric() {
            match letter {
                'ı' => (Kind::Letter, u32::from('i') * APART + 1),
                'þ' => (Kind::Letter, u32::from('z') * APART + 1),
                _ => (Kind::Letter, code),
            }
        } else if letter.is_whitespace() {
            (Kind::Space, code)
        } else if let Some(at) = among(MONEY) {
            (Kind::Money, at)
        } else if let Some(at) = among(SIGNS) {
            (Kind::Sign, at)
        } else if is_unseen(letter) {
            return;
        } else {
            (Kind::Sign, code)
        };
        self.letters.push(letters);
        self.accents.push(1);
        self.capitals.push(capital);
    }
}

/// What only says how the letters around it are drawn.
fn is_unseen(letter: char) -> bool {
    letter.is_control()
        || matches!(letter, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_reads_as_a_browser_puts_it() {
        let mut names = [
            "Zoe",
            "ångström",
            "Élan",
            "elan",
            "Elan",
            "The 9",
            "The 10",
            "(Archive)",
            "O'Neil",
            "Oneil",
            "Ælfric",
            "Aeon",
            "Afra",
            "漢",
            "Яна",
            "Øst",
            "Ost",
            "Osten",
            " blank",
            "a b",
            "ab",
            "🐉 Dragon",
        ];
        names.sort_by_cached_key(|name| Alphabetical::of(name));
        let all = [
            " blank",
            "(Archive)",
            "🐉 Dragon",
            "a b",
            "ab",
            "Ælfric",
            "Aeon",
            "Afra",
            "ångström",
            "elan",
            "Elan",
            "Élan",
            "O'Neil",
            "Oneil",
            "Ost",
            "Øst",
            "Osten",
            "The 10",
            "The 9",
            "Zoe",
            "Яна",
            "漢",
        ];
        assert_eq!(names, all);
        assert_eq!(Alphabetical::of("a\u{301}"), Alphabetical::of("á"));
        assert!(Alphabetical::of("æ") > Alphabetical::of("ae") && Alphabetical::of("æ") < Alphabetical::of("af"));
    }
}
