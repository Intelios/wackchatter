//! Changing part of a text by quoting it.
//!
//! A model changes a card or a preset by saying which words to put in place of which. It doesn't
//! always quote them to the letter: it straightens curly quotes, writes out an ellipsis, or loses a
//! space at the end of a line. So words that aren't there exactly are looked for again without
//! such differences. When that fails too it is handed the nearest passage, and its next try is right.

use std::collections::HashMap;
use std::ops::Range;

/// Why a change couldn't be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miss {
    /// Nothing was quoted.
    Nothing,
    /// The new words are the old ones.
    Same,
    /// It is there this many times, so nobody knows which is meant.
    Several(usize),
    /// It isn't there. This is the passage most like it, if any is.
    Absent(Option<String>),
}

/// `text` with `new` where it says `old`: in the one place that does, or `everywhere`.
pub fn replace(text: &str, old: &str, new: &str, everywhere: bool) -> Result<String, Miss> {
    if old.trim().is_empty() {
        return Err(Miss::Nothing);
    }
    let mut new = new;
    let (places, exact) = places(text, old, new, everywhere);
    if !exact {
        // Space around the quoted words was left where it is, so it isn't put in again.
        new = if old.starts_with(char::is_whitespace) { new.trim_start() } else { new };
        new = if old.ends_with(char::is_whitespace) { new.trim_end() } else { new };
    }
    match places.len() {
        0 => return Err(Miss::Absent(nearest(text, old))),
        1 => {}
        several if !everywhere => return Err(Miss::Several(several)),
        _ => {}
    }
    let new = if text.contains("\r\n") { new.replace("\r\n", "\n").replace('\n', "\r\n") } else { new.to_owned() };
    let mut changed = String::with_capacity(text.len() + new.len());
    let mut from = 0;
    for place in places {
        changed.push_str(&text[from..place.start]);
        let capital = starts_large(&text[place.start..]) && !starts_large(old);
        changed.push_str(&if capital { large(&new) } else { new.clone() });
        from = place.end;
    }
    changed.push_str(&text[from..]);
    if changed == text { Err(Miss::Same) } else { Ok(changed) }
}

/// Whether `replace` would find anything to change.
pub fn says(text: &str, old: &str, new: &str, everywhere: bool) -> bool {
    !old.trim().is_empty() && !places(text, old, new, everywhere).0.is_empty()
}

/// Where `text` says `old`, and whether it does to the letter.
fn places(text: &str, old: &str, new: &str, everywhere: bool) -> (Vec<Range<usize>>, bool) {
    // Everywhere is also where a sentence begins with the words. "Always" isn't taken out there
    // together with "always": the sentence would be left without its capital.
    let capital = everywhere && !starts_large(old) && new.starts_with(char::is_alphabetic);
    let capital = capital.then(|| large(old)).filter(|large| large != old);
    let both = || std::iter::once(old).chain(capital.as_deref());
    let mut places: Vec<_> = both().flat_map(|old| text.match_indices(old).map(|(at, _)| at..at + old.len())).collect();
    let exact = !places.is_empty();
    if !exact {
        let text = Plain::new(text);
        places = both().flat_map(|old| text.find(&Plain::new(old.trim()).text)).collect();
    }
    if everywhere {
        // Al is not in "also".
        places.retain(|place| !inside_a_word(text, place.start) && !inside_a_word(text, place.end));
    }
    places.sort_by_key(|place| place.start);
    places.dedup_by(|next, last| next.start < last.end);
    (places, exact)
}

fn starts_large(text: &str) -> bool {
    text.starts_with(char::is_uppercase)
}

/// `text` as it is at the start of a sentence.
fn large(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect()
}

fn inside_a_word(text: &str, at: usize) -> bool {
    let joins = |letter: char| letter.is_alphanumeric() && !stands_alone(letter);
    text[..at].ends_with(joins) && text[at..].starts_with(joins)
}

/// Chinese and Japanese put nothing between words, so there each character counts as one.
fn stands_alone(letter: char) -> bool {
    letter >= '\u{2E80}'
}

/// A text without the differences that don't matter, and where each of its letters came from.
struct Plain {
    text: String,
    /// For each byte of `text`, the bytes of the original it stands for.
    from: Vec<Range<usize>>,
}

impl Plain {
    fn new(original: &str) -> Self {
        let mut plain = Self { text: String::with_capacity(original.len()), from: Vec::with_capacity(original.len()) };
        for (at, letter) in original.char_indices() {
            let from = at..at + letter.len_utf8();
            match letter {
                '\u{2018}'..='\u{201B}' | '\u{2032}' => plain.push("'", from),
                '\u{201C}'..='\u{201F}' | '\u{2033}' => plain.push("\"", from),
                '…' => plain.push("...", from),
                // "--" and "—" are the same dash.
                '-' | '\u{2010}'..='\u{2015}' | '\u{2212}' => plain.run('-', from),
                // Space beside a line's end shows nowhere, and nor does how many lines are empty.
                '\n' | '\r' => {
                    while plain.text.ends_with(' ') {
                        plain.text.pop();
                        plain.from.pop();
                    }
                    plain.run('\n', from);
                }
                letter if letter.is_whitespace() => {
                    if !plain.text.ends_with('\n') {
                        plain.run(' ', from);
                    }
                }
                letter => plain.push(letter.encode_utf8(&mut [0; 4]), from),
            }
        }
        plain
    }

    fn push(&mut self, letters: &str, from: Range<usize>) {
        self.text.push_str(letters);
        self.from.extend(std::iter::repeat_n(from, letters.len()));
    }

    /// One `letter` for any number of them in a row.
    fn run(&mut self, letter: char, from: Range<usize>) {
        if self.text.ends_with(letter) {
            if let Some(last) = self.from.last_mut() {
                last.end = from.end;
            }
        } else {
            self.push(letter.encode_utf8(&mut [0; 4]), from);
        }
    }

    fn find(&self, wanted: &str) -> Vec<Range<usize>> {
        if wanted.is_empty() {
            return Vec::new();
        }
        // The dots of an ellipsis can't be taken apart.
        let whole = |at: usize| at == 0 || self.from.get(at) != self.from.get(at - 1);
        let places = self.text.match_indices(wanted).map(|(at, _)| (at, at + wanted.len()));
        let places = places.filter(|(start, end)| whole(*start) && whole(*end));
        places.map(|(start, end)| self.from[start].start..self.from[end - 1].end).collect()
    }
}

/// How much of a passage has to be alike for it to be worth showing.
const ALIKE: f64 = 0.5;

/// The passage of `text` most like `wanted`, in whole sentences. `None` when nothing is much like it.
pub fn nearest(text: &str, wanted: &str) -> Option<String> {
    alike(text, wanted).map(|(_, passage)| passage)
}

/// The same, with how many of the wanted words it has.
pub fn alike(text: &str, wanted: &str) -> Option<(usize, String)> {
    let wanted: Vec<String> = words(wanted).into_iter().map(|(_, word)| word).collect();
    let said = words(text);
    if wanted.is_empty() || said.is_empty() {
        return None;
    }
    // How many of the wanted words are in each stretch as long as they are, counted as it slides. In
    // a list of like lines several have the most, so the first of those is kept and the last.
    let length = wanted.len().min(said.len());
    let mut missing: HashMap<&str, isize> = HashMap::new();
    wanted.iter().for_each(|word| *missing.entry(word).or_default() += 1);
    let (mut shared, mut most, mut best) = (0_usize, 0_usize, (0_usize, 0_usize));
    for (at, (_, word)) in said.iter().enumerate() {
        if let Some(left) = missing.get_mut(word.as_str()) {
            shared += usize::from(*left > 0);
            *left -= 1;
        }
        if at >= length
            && let Some(left) = missing.get_mut(said[at - length].1.as_str())
        {
            *left += 1;
            shared -= usize::from(*left > 0);
        }
        let start = (at + 1).saturating_sub(length);
        if shared > most {
            (most, best) = (shared, (start, start));
        } else if shared == most {
            best.1 = start;
        }
    }
    if (most as f64) < ALIKE * wanted.len() as f64 {
        return None;
    }
    // It may have begun or ended in the sentences around: with words nobody wanted, or one too many.
    let trimmed = |start: usize| {
        let mut inside = &said[start..(start + length).min(said.len())];
        let spare = |inside: &[(Range<usize>, String)], word: &String| {
            let wanted = wanted.iter().filter(|other| *other == word).count();
            inside.iter().filter(|(_, other)| other == word).count() > wanted
        };
        while let [(_, first), rest @ ..] = inside
            && spare(inside, first)
        {
            inside = rest;
        }
        while let [rest @ .., (_, last)] = inside
            && spare(inside, last)
        {
            inside = rest;
        }
        inside
    };
    let (first, last) = (trimmed(best.0), trimmed(best.1));
    let inside = if last.len() < first.len() { last } else { first };
    let (start, end) = (inside.first()?.0.start, inside.last()?.0.end);
    let pieces = pieces(text);
    let first = pieces.iter().rfind(|piece| piece.start <= start)?.start;
    let last = pieces.iter().find(|piece| piece.end >= end).map_or(text.len(), |piece| piece.end);
    Some((most, text[first..last].trim().to_owned()))
}

/// Each word and where it is, in small letters.
fn words(text: &str) -> Vec<(Range<usize>, String)> {
    let mut words: Vec<(Range<usize>, String)> = Vec::new();
    let mut open = false;
    for (at, letter) in text.char_indices() {
        if !letter.is_alphanumeric() {
            // An apostrophe holds a word together.
            open &= matches!(letter, '\'' | '’');
            continue;
        }
        let alone = stands_alone(letter);
        if !open || alone {
            words.push((at..at, String::new()));
        }
        if let Some((place, word)) = words.last_mut() {
            place.end = at + letter.len_utf8();
            word.extend(letter.to_lowercase());
        }
        open = !alone;
    }
    words
}

/// What can stand between the end of a sentence and the space after it.
const CLOSING: &str = "\"”’'*)]";

/// A text in sentences and lines, which together are all of it.
fn pieces(text: &str) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut letters = text.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        let mut end = at + letter.len_utf8();
        if letter != '\n' {
            let after = letters.peek().is_none_or(|(_, next)| next.is_whitespace() || CLOSING.contains(*next));
            if !(matches!(letter, '。' | '！' | '？') || after && matches!(letter, '.' | '!' | '?' | '…')) {
                continue;
            }
            for with in [CLOSING, " "] {
                while let Some((next, letter)) = letters.next_if(|(_, next)| with.contains(*next)) {
                    end = next + letter.len_utf8();
                }
            }
        }
        pieces.push(start..end);
        start = end;
    }
    if start < text.len() {
        pieces.push(start..text.len());
    }
    pieces
}

/// What was done to `before` to make it `after`, done to `now` instead: `now` may have been changed
/// somewhere else since. `None` when that place isn't there any more, or isn't the only one.
pub fn carry(now: &str, before: &str, after: &str) -> Option<String> {
    if now == before {
        return Some(after.to_owned());
    }
    let (was, is) = middle(before, after);
    // What stands around it says where it is. The more of that is still there, the surer, and one side
    // of it may have been changed.
    [(60, 60), (25, 25), (10, 10), (25, 0), (0, 25), (10, 0), (0, 10), (0, 0)].into_iter().find_map(|(left, right)| {
        let (start, end) = (back(before, was.start, left), forward(before, was.end, right));
        let quoted = &before[start..end];
        let unique = |text: &str| !quoted.is_empty() && text.matches(quoted).count() == 1;
        (unique(before) && unique(now)).then(|| {
            let new = format!("{}{}{}", &before[start..was.start], &after[is.clone()], &before[was.end..end]);
            now.replacen(quoted, &new, 1)
        })
    })
}

/// How much of two texts isn't the same, from the first letter that is different to the last.
pub fn apart(one: &str, other: &str) -> usize {
    let (one, other) = middle(one, other);
    one.len() + other.len()
}

/// The parts of two texts between what they begin with and what they end with alike.
fn middle(before: &str, after: &str) -> (Range<usize>, Range<usize>) {
    let same = |pair: &(char, char)| pair.0 == pair.1;
    let start: usize = before.chars().zip(after.chars()).take_while(same).map(|(letter, _)| letter.len_utf8()).sum();
    let ends = before[start..].chars().rev().zip(after[start..].chars().rev());
    let end: usize = ends.take_while(same).map(|(letter, _)| letter.len_utf8()).sum();
    (start..before.len() - end, start..after.len() - end)
}

fn back(text: &str, from: usize, letters: usize) -> usize {
    text[..from].char_indices().rev().take(letters).last().map_or(from, |(at, _)| at)
}

fn forward(text: &str, from: usize, letters: usize) -> usize {
    text[from..].char_indices().nth(letters).map_or(text.len(), |(at, _)| from + at)
}

/// The sentences that changed between two texts, as they were and as they are. New ones come with
/// the sentence beside them, which says where they are. Nothing is said of the space between them.
pub fn changes(before: &str, after: &str) -> Vec<(String, String)> {
    let (was, is) = (sentences(before), sentences(after));
    let mut changed = differing(&was, &is);
    let blank = |pieces: &[String]| pieces.iter().all(|piece| piece.trim().is_empty());
    changed.retain(|(old, new)| !(blank(&was[old.clone()]) && blank(&is[new.clone()])));
    let told = changed.into_iter().map(|(mut old, mut new)| {
        if blank(&was[old.clone()]) {
            // What is on the same side of both is the same.
            let says = |piece: &String| !piece.trim().is_empty();
            if let (Some(a), Some(b)) =
                (was[..old.start].iter().rposition(says), is[..new.start].iter().rposition(says))
            {
                (old.start, new.start) = (a, b);
            } else if let (Some(a), Some(b)) =
                (was[old.end..].iter().position(says), is[new.end..].iter().position(says))
            {
                (old.end, new.end) = (old.end + a + 1, new.end + b + 1);
            }
        }
        (was[old].concat(), is[new].concat())
    });
    told.collect()
}

pub(crate) fn sentences(text: &str) -> Vec<String> {
    pieces(text).into_iter().map(|piece| text[piece].to_owned()).collect()
}

/// The stretches that aren't the same in two texts, as where each begins and ends in the one and in
/// the other. The space around a sentence doesn't count.
pub(crate) fn differing(was: &[String], is: &[String]) -> Vec<(Range<usize>, Range<usize>)> {
    let same = |(a, b): &(&String, &String)| a.trim() == b.trim();
    let start = was.iter().zip(is).take_while(same).count();
    let end = was[start..].iter().rev().zip(is[start..].iter().rev()).take_while(same).count();
    let (old, new) = (&was[start..was.len() - end], &is[start..is.len() - end]);
    // Past this many it is another text, and a table of every pair would take a while.
    const MOST: usize = 1_500;
    if old.len() > MOST || new.len() > MOST {
        return vec![(start..was.len() - end, start..is.len() - end)];
    }
    // The longest run of sentences both have, in order: how long one is from each pair on.
    let mut common = vec![vec![0_u16; new.len() + 1]; old.len() + 1];
    for a in (0..old.len()).rev() {
        for b in (0..new.len()).rev() {
            common[a][b] = if same(&(&old[a], &new[b])) {
                common[a + 1][b + 1] + 1
            } else {
                common[a + 1][b].max(common[a][b + 1])
            };
        }
    }
    let mut changed = Vec::new();
    let (mut a, mut b) = (0, 0);
    while a < old.len() || b < new.len() {
        if a < old.len() && b < new.len() && same(&(&old[a], &new[b])) {
            (a, b) = (a + 1, b + 1);
            continue;
        }
        let from = (a, b);
        while (a < old.len() || b < new.len()) && !(a < old.len() && b < new.len() && same(&(&old[a], &new[b]))) {
            if b == new.len() || a < old.len() && common[a + 1][b] >= common[a][b + 1] {
                a += 1;
            } else {
                b += 1;
            }
        }
        changed.push((start + from.0..start + a, start + from.1..start + b));
    }
    changed
}

/// Two versions of a text in one, when each changed other sentences of it. `None` when both changed
/// the same one, or put something in at the same place.
pub fn both(before: &str, here: &str, there: &str) -> Option<String> {
    let [was, mut ours, theirs] = [before, here, there].map(sentences);
    let (mine, new) = (differing(&was, &ours), differing(&was, &theirs));
    // Where a sentence neither of them touched is in one of the two.
    let place = |changed: &[(Range<usize>, Range<usize>)], at: usize| {
        let before = changed.iter().rfind(|(old, _)| old.start <= at);
        before.map_or(Some(at), |(old, is)| (old.end <= at).then(|| is.end + (at - old.end)))
    };
    for (at, piece) in was.iter().enumerate() {
        // The space behind it may still be another.
        if let (Some(own), Some(new)) = (place(&mine, at), place(&new, at))
            && ours[own] == *piece
        {
            ours[own].clone_from(&theirs[new]);
        }
    }
    let mut merged = String::with_capacity(here.len() + there.len());
    // How far of ours is in it.
    let mut at = 0;
    for (old, is) in new {
        let apart = |changed: &Range<usize>| {
            let touches = changed.start <= old.end && old.start <= changed.end;
            let beside = changed.start == old.end || old.start == changed.end;
            !touches || beside && !changed.is_empty() && !old.is_empty()
        };
        if let Some((_, own)) = mine.iter().find(|(changed, _)| !apart(changed)) {
            if ours[own.clone()] == theirs[is] {
                continue;
            }
            return None;
        }
        // Where that is in ours, going by what came before it.
        let before = mine.iter().rfind(|(changed, _)| changed.end <= old.start);
        let from = before.map_or(old.start, |(changed, own)| own.end + (old.start - changed.end));
        merged.extend(ours[at..from].iter().map(String::as_str));
        merged.extend(theirs[is].iter().map(String::as_str));
        at = from + old.len();
    }
    merged.extend(ours[at..].iter().map(String::as_str));
    Some(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_versions_go_together_when_they_changed_other_sentences() {
        let was = "One. Two. Three. Four.";
        let both = |here, there| both(was, here, there);
        assert_eq!(
            both("One. Second. Three. Four.", "One. Two. Three. Fourth.").unwrap(),
            "One. Second. Three. Fourth."
        );
        assert_eq!(both("Two. Three. Four.", "One. Two. Three. Four. Five.").unwrap(), "Two. Three. Four. Five.");
        assert_eq!(both("One. Second. Three. Four.", "One. Two. Third. Four.").unwrap(), "One. Second. Third. Four.");
        assert_eq!(
            both("One. Half. Two. Three. Four.", "One. Two. Three. More. Four.").unwrap(),
            "One. Half. Two. Three. More. Four."
        );
        assert_eq!(both("One. Second. Three. Four.", "One. Second. Three.").unwrap(), "One. Second. Three.");
        assert_eq!(both("One. Second. Three. Four.", "One. Zwei. Three. Four."), None);
        assert_eq!(both("One. Half. Two. Three. Four.", "One. Quarter. Two. Three. Four."), None);
        assert_eq!(super::both("Old.", "New.", "Older."), None);
        assert_eq!(super::both("Tall.", "Tall.", "Short.").unwrap(), "Short.");
    }

    const LAMP: &str = "Wren keeps the lamp at Farrow Point. She’s thirty-four, and tired.\n\n“You’re late,” she says… She never asks why.  \r\nThe stairs—all ninety—creak.";

    #[test]
    fn the_quoted_words_make_way_for_the_new_ones() {
        let done = replace(LAMP, "tired", "wide awake", false).unwrap();
        assert!(done.contains("She’s thirty-four, and wide awake.\n\n“You’re"));
        assert_eq!(replace(LAMP, "She", "He", false), Err(Miss::Several(2)));
        assert_eq!(replace(LAMP, "  ", "x", false), Err(Miss::Nothing));
        assert_eq!(replace(LAMP, "tired", "tired", false), Err(Miss::Same));
    }

    #[test]
    fn a_name_is_changed_everywhere_and_in_no_other_word() {
        assert_eq!(replace("Al is late. Al's also “Al”.", "Al", "Bo", true).unwrap(), "Bo is late. Bo's also “Bo”.");
        assert_eq!(replace("灯台の灯", "灯", "火", true).unwrap(), "火台の火");
        assert_eq!(replace("Also.", "Al", "Bo", true), Err(Miss::Absent(None)));
        assert!(says("Al’s late.", "Al's", "x", true) && says("Also.", "Al", "x", false));
        assert!(!says("Also.", "Al", "x", true) && !says("Also.", " ", "x", true));
    }

    #[test]
    fn everywhere_is_also_where_a_sentence_begins() {
        let told = "The narrator waits. Then “the narrator” leaves, the narrators say.";
        assert_eq!(
            replace(told, "the narrator", "the storyteller", true).unwrap(),
            "The storyteller waits. Then “the storyteller” leaves, the narrators say."
        );
        assert_eq!(replace("The narrator’s late.", "the narrator's", "her", true).unwrap(), "Her late.");
        assert!(matches!(replace(told, "The narrator", "Nobody", true), Ok(done) if done.contains("“the narrator”")));
        assert_eq!(replace("Always be kind, always.", ", always", "", true).unwrap(), "Always be kind.");
        assert_eq!(replace("Always be kind.", "always ", "", true), Err(Miss::Absent(Some("Always be kind.".into()))));
        assert!(matches!(replace(told, "then", "now", false), Err(Miss::Absent(_))), "only when it is everywhere");
        assert_eq!(replace("“So,” he said. “So.”", "\"So", "\"No", true).unwrap(), "\"No,” he said. \"No.”");
    }

    #[test]
    fn differences_that_dont_matter_are_looked_past() {
        let straight = "\"You're late,\" she says... She never asks why.\nThe stairs - all ninety - creak.";
        assert!(
            matches!(replace(LAMP, straight, "x", false), Err(Miss::Absent(Some(_)))),
            "a dash with spaces is another"
        );
        let straight = "\"You're late,\" she says... She never asks why.\nThe stairs--all ninety--creak.";
        assert_eq!(
            replace(LAMP, straight, "\"Good.\"\nShe goes.", false).unwrap(),
            "Wren keeps the lamp at Farrow Point. She’s thirty-four, and tired.\n\n\"Good.\"\r\nShe goes."
        );
        assert_eq!(replace("a  b", "a b", "c", false).unwrap(), "c");
        assert_eq!(replace("one\n\n\ntwo three", "one\ntwo", "1", false).unwrap(), "1 three");
        // Looking past differences may find more than one.
        assert_eq!(replace("It's “so”. It’s \"so\".", "It's \"so\"", "x", false), Err(Miss::Several(2)));
        assert_eq!(replace("So… she left.", ". she left", "x", false), Err(Miss::Absent(Some("she left.".into()))));
        assert_eq!(
            replace("She left.  \nIt rained.", "\nIt rained. ", "\nIt snowed. ", false).unwrap(),
            "She left.  \nIt snowed."
        );
        // Text around the words stays as it was, to the letter.
        assert_eq!(replace("“A” — “B”…", "\"B\"", "“C”", false).unwrap(), "“A” — “C”…");
    }

    #[test]
    fn a_wrong_quote_gets_the_passage_it_meant() {
        let near = |wanted: &str| nearest(LAMP, wanted);
        assert_eq!(near("Wren tends the lamp at Farrow Point").unwrap(), "Wren keeps the lamp at Farrow Point.");
        assert_eq!(near("thirty-four and very tired").unwrap(), "She’s thirty-four, and tired.");
        assert_eq!(nearest("灯台は暗い。海は静かだ。", "海はとても静か").as_deref(), Some("海は静かだ。"));
        assert_eq!(near("A dragon sleeps beneath the harbour wall"), None);
        assert_eq!(near("…"), None);
        assert_eq!(nearest("", "lamp"), None);
        // In a list of like lines, the ones that were meant and none before them.
        let line = |what: &str, rather: &str| format!("- Never {what}. Rather {rather}.\n");
        let jaws = line("a jaw that tightens", "a cup") + &line("a jaw that tightens", "the light somebody left on");
        let list = line("knuckles that whiten", "a cup") + &line("knuckles that whiten", "the light somebody left on");
        assert_eq!(nearest(&(list + &jaws), &format!("{jaws}- Never a heart")).as_deref(), Some(jaws.trim()));
        let Err(Miss::Absent(Some(near))) = replace(LAMP, "The stairs, all ninety of them, creak.", "x", false) else {
            panic!("it should have been told")
        };
        assert_eq!(near, "The stairs—all ninety—creak.");
    }

    #[test]
    fn a_change_is_carried_over_to_a_text_that_moved_on() {
        let before = "The lamp room is cold. She keeps a kettle there. The stairs creak at night.";
        let after = "The lamp room is cold. She keeps a spare coat there. The stairs creak at night.";
        assert_eq!(carry(before, before, after).as_deref(), Some(after));
        // Undoing it in a text whose beginning was changed since.
        let now = after.replace("The lamp room is cold.", "The lamp room is warm, for once.");
        let undone = carry(&now, after, before).unwrap();
        assert_eq!(undone, "The lamp room is warm, for once. She keeps a kettle there. The stairs creak at night.");
        // The words themselves were changed again, so there is nothing to take back.
        assert_eq!(carry(&after.replace("spare coat", "red coat"), after, before), None);
        assert_eq!(carry("", before, after), None);
        // Only one side of the place is as it was.
        assert_eq!(carry("Two. Four.", "One. Four.", "One. Three. Four.").as_deref(), Some("Two. Three. Four."));
        // Words put in and taken out, at either end.
        assert_eq!(
            carry("One. Two. Three!", "One. Two.", "One. Two. Four.").as_deref(),
            Some("One. Two. Four. Three!")
        );
        assert_eq!(
            carry("灯台守は、寒い。x", "灯台守は、寒い。", "灯台守は寒い。").as_deref(),
            Some("灯台守は寒い。x")
        );
    }

    #[test]
    fn what_changed_is_told_in_sentences() {
        let before = "The lamp room is cold. She keeps a kettle there.\nThe stairs creak. Nobody comes.";
        let after = "The lamp room is warm. She keeps a kettle there.\nThe stairs creak at night. Nobody comes. Yet.";
        let told = changes(before, after);
        let told: Vec<_> = told.iter().map(|(was, is)| (was.trim(), is.trim())).collect();
        assert_eq!(
            told,
            [
                ("The lamp room is cold.", "The lamp room is warm."),
                ("The stairs creak.", "The stairs creak at night."),
                ("Nobody comes.", "Nobody comes. Yet.")
            ]
        );
        let first = [("Two.".to_owned(), "One. Two.".to_owned())];
        assert_eq!(changes("Two.", "One. Two."), first, "nothing stands before it");
        assert_eq!(changes("One.\n\nTwo.", "One. Two."), []);
        assert_eq!(changes("Same.", "Same."), []);
        assert_eq!(changes("", "New."), [(String::new(), "New.".into())]);
    }

    #[test]
    fn pieces_are_the_whole_text() {
        for text in [LAMP, "", "no end", "a.b. c?! \"d.\" (e.)\n\n…", "3.5 lamps. *Two.* Done"] {
            let joined: String = pieces(text).into_iter().map(|piece| &text[piece]).collect();
            assert_eq!(joined, text);
        }
        let said = "He left. \"Go,\" she said.\nIt was 3.5 miles.";
        let split: Vec<&str> = pieces(said).into_iter().map(|piece| &said[piece]).collect();
        assert_eq!(split, ["He left. ", "\"Go,\" she said.", "\n", "It was 3.5 miles."]);
    }
}
