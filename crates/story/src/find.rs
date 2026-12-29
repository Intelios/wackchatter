//! Finding words in a text, whatever their capitals, and however its quotes are written.

use std::ops::Range;

/// Nobody who looks for something knows which quotes a model wrote.
fn plain(letter: char) -> char {
    match letter {
        '‘' | '’' => '\'',
        '“' | '”' | '„' => '"',
        letter => letter,
    }
}

/// A text to look for words in.
pub struct Haystack {
    /// The text in small letters.
    small: String,
    /// Where in the text each byte of that comes from, when that isn't where it is: some letters are
    /// longer in another size.
    from: Option<Vec<usize>>,
}

impl Haystack {
    pub fn new(text: &str) -> Self {
        if text.is_ascii() {
            return Self { small: text.to_ascii_lowercase(), from: None };
        }
        let mut small = String::with_capacity(text.len());
        let mut from = Vec::with_capacity(text.len() + 1);
        for (at, letter) in text.char_indices() {
            small.extend(plain(letter).to_lowercase());
            from.resize(small.len(), at);
        }
        from.push(text.len());
        Self { small, from: Some(from) }
    }

    /// Everywhere these words are, from the start on. No two places overlap.
    pub fn find(&self, words: &str) -> Vec<Range<usize>> {
        let words: String = words.chars().map(plain).flat_map(char::to_lowercase).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let found = self.small.match_indices(&words).map(|(at, found)| at..at + found.len());
        let Some(from) = &self.from else { return found.collect() };
        // A letter is found whole or not at all.
        let place = |found: Range<usize>| {
            let last = from[found.end - 1];
            let end = from[found.end..].iter().find(|next| **next > last).copied().unwrap_or(last);
            from[found.start]..end
        };
        found.map(place).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'t>(text: &'t str, words: &str) -> Vec<&'t str> {
        Haystack::new(text).find(words).into_iter().map(|range| &text[range]).collect()
    }

    #[test]
    fn capitals_make_no_difference() {
        assert_eq!(find("Raven hair. RAVEN, raven!", "rAven"), ["Raven", "RAVEN", "raven"]);
        assert_eq!(find("aaaa", "aa"), ["aa", "aa"], "none of them overlap");
        assert_eq!(find("(quiet) — .* isn't a pattern", ".*"), [".*"]);
        assert!(find("anything", "").is_empty() && find("", "a").is_empty());
    }

    #[test]
    fn quotes_are_alike() {
        assert_eq!(find("It’s “fine”, she said.", "it's \"fine\""), ["It’s “fine”"]);
        assert_eq!(find("It's \"fine\".", "it’s “"), ["It's \""]);
    }

    #[test]
    fn a_letter_that_grows_leaves_the_rest_in_place() {
        // This one is three bytes in small letters, and two in capitals.
        let text = "İİ Äpfel und ÄPFEL im İnn";
        assert_eq!(find(text, "äpfel"), ["Äpfel", "ÄPFEL"]);
        assert_eq!(find(text, "nn"), ["nn"]);
        assert_eq!(find(text, "i"), ["İ", "İ", "i", "İ"]);
    }
}
