//! What was changed in a text, word by word, for somebody who reads it.
//!
//! The fewest differences aren't the easiest to read: two sentences share an "and" and a comma that
//! have nothing to do with each other. So a word or two that stayed the same between two changes is
//! part of them, and a text of which little is left is a new one.

use std::ops::Range;

use crate::passage::{differing, sentences};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bit {
    /// It is in both.
    Same,
    New,
    /// It is only in what there was before.
    Gone,
}

/// The stretches of a text and where each is: in the text as it was for one that is gone, in the text
/// as it is now for the others. In the order to read them in, a stretch that is gone in front of what
/// came in its place.
pub fn marked(before: &str, now: &str) -> Vec<(Bit, Range<usize>)> {
    let mut marks = Marks::default();
    if before.trim().is_empty() {
        marks.add(Bit::New, 0..now.len());
        return marks.tidy(before, now);
    }
    let (was, is) = (sentences(before), sentences(now));
    let ends = |sentences: &[String]| {
        let ends = sentences.iter().scan(0, |at, sentence| {
            *at += sentence.len();
            Some(*at)
        });
        std::iter::once(0).chain(ends).collect::<Vec<_>>()
    };
    let (was_at, is_at) = (ends(&was), ends(&is));
    let mut at = 0;
    for (old, new) in differing(&was, &is) {
        marks.add(Bit::Same, at..is_at[new.start]);
        let (old, new) = (was_at[old.start]..was_at[old.end], is_at[new.start]..is_at[new.end]);
        at = new.end;
        marks.words(before, old, now, new);
    }
    marks.add(Bit::Same, at..now.len());
    marks.tidy(before, now)
}

#[derive(Default)]
struct Marks(Vec<(Bit, Range<usize>)>);

impl Marks {
    fn add(&mut self, bit: Bit, at: Range<usize>) {
        match self.0.last_mut() {
            _ if at.is_empty() => {}
            Some((last, range)) if *last == bit && range.end == at.start => range.end = at.end,
            _ => self.0.push((bit, at)),
        }
    }

    /// The words of a stretch that isn't the same.
    fn words(&mut self, before: &str, old: Range<usize>, now: &str, new: Range<usize>) {
        let (was, is) = (words(&before[old.clone()]), words(&now[new.clone()]));
        let same = |a: usize, b: usize| before[old.clone()][was[a].clone()] == now[new.clone()][is[b].clone()];
        // Past this many pairs it is another text, and nobody compares it word by word.
        const MOST: usize = 4_000_000;
        let mut kept = if was.len() * is.len() > MOST { Vec::new() } else { common(was.len(), is.len(), same) };
        drop_strays(&mut kept, |a| letters(&before[old.clone()][was[a].clone()]), (was.len(), is.len()));
        let counted = kept.iter().filter(|(a, _)| letters(&before[old.clone()][was[*a].clone()])).count();
        let all = is.iter().filter(|word| letters(&now[new.clone()][(*word).clone()])).count();
        if counted * 3 < all {
            kept.clear();
        } else {
            // The full stop behind a change is the one that was there, however much went before it.
            let mark = |a: usize| !letters(&before[old.clone()][was[a].clone()]);
            let (mut a, mut b) = kept.last().map_or((0, 0), |last| (last.0 + 1, last.1 + 1));
            (a, b) = (a.max(was.len().saturating_sub(is.len() - b)), b.max(is.len().saturating_sub(was.len() - a)));
            let tail = (a..was.len()).zip(b..is.len()).rev().take_while(|&(a, b)| mark(a) && same(a, b));
            let tail: Vec<_> = tail.collect();
            kept.extend(tail.into_iter().rev());
        }
        let (mut a, mut b) = (0, 0);
        for (to_a, to_b) in kept.into_iter().chain([(was.len(), is.len())]) {
            let begins = |words: &[Range<usize>], at: usize, end: usize| words.get(at).map_or(end, |word| word.start);
            let gone = begins(&was, a, old.len())..begins(&was, to_a, old.len());
            let came = begins(&is, b, new.len())..begins(&is, to_b, new.len());
            self.add(Bit::Gone, old.start + gone.start..old.start + gone.end);
            self.add(Bit::New, new.start + came.start..new.start + came.end);
            if let Some(word) = is.get(to_b) {
                self.add(Bit::Same, new.start + word.start..new.start + word.end);
            }
            (a, b) = (to_a + 1, to_b + 1);
        }
    }

    /// Leaves the space around a change out of it.
    fn tidy(self, before: &str, now: &str) -> Vec<(Bit, Range<usize>)> {
        let mut tidy = Self::default();
        for (bit, at) in self.0 {
            let text = if bit == Bit::Gone { before } else { now };
            let said = text[at.clone()].trim();
            if bit == Bit::Same {
                tidy.add(bit, at);
                continue;
            }
            let from = at.start + (text[at.clone()].len() - text[at.clone()].trim_start().len());
            if bit == Bit::Gone {
                tidy.add(bit, from..from + said.len());
            } else {
                tidy.add(Bit::Same, at.start..from);
                tidy.add(bit, from..from + said.len());
                tidy.add(Bit::Same, from + said.len()..at.end);
            }
        }
        tidy.0
    }
}

/// Every word, every space and every mark by itself.
fn words(text: &str) -> Vec<Range<usize>> {
    let kind = |letter: char| match letter {
        letter if letter.is_alphanumeric() || matches!(letter, '\'' | '’' | '_') => 0,
        letter if letter.is_whitespace() => 1,
        _ => 2,
    };
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut last = 2;
    for (at, letter) in text.char_indices() {
        let kind = kind(letter);
        match words.last_mut() {
            Some(word) if kind == last && kind < 2 => word.end = at + letter.len_utf8(),
            _ => words.push(at..at + letter.len_utf8()),
        }
        last = kind;
    }
    words
}

fn letters(word: &str) -> bool {
    word.starts_with(|letter: char| letter.is_alphanumeric())
}

/// The longest run of pairs that are the same in both, in order.
fn common(old: usize, new: usize, same: impl Fn(usize, usize) -> bool) -> Vec<(usize, usize)> {
    let width = new + 1;
    let mut longest = vec![0_u16; (old + 1) * width];
    for a in (0..old).rev() {
        for b in (0..new).rev() {
            longest[a * width + b] = if same(a, b) {
                longest[(a + 1) * width + b + 1] + 1
            } else {
                longest[(a + 1) * width + b].max(longest[a * width + b + 1])
            };
        }
    }
    let (mut a, mut b, mut pairs) = (0, 0, Vec::new());
    while a < old && b < new {
        if same(a, b) {
            pairs.push((a, b));
            (a, b) = (a + 1, b + 1);
        } else if longest[(a + 1) * width + b] >= longest[a * width + b + 1] {
            a += 1;
        } else {
            b += 1;
        }
    }
    pairs
}

/// Forgets what stayed the same between two changes when it is less than three words.
fn drop_strays(pairs: &mut Vec<(usize, usize)>, letters: impl Fn(usize) -> bool, (old, new): (usize, usize)) {
    let mut runs: Vec<Vec<(usize, usize)>> = Vec::new();
    for pair in pairs.drain(..) {
        match runs.last_mut() {
            Some(run) if run.last().is_some_and(|last| (last.0 + 1, last.1 + 1) == pair) => run.push(pair),
            _ => runs.push(vec![pair]),
        }
    }
    let keeps = |run: &Vec<(usize, usize)>| {
        // At either end there is a change on one side only.
        let at_an_end =
            run.first() == Some(&(0, 0)) || run.last().map(|last| (last.0 + 1, last.1 + 1)) == Some((old, new));
        at_an_end || run.iter().filter(|pair| letters(pair.0)).count() > 2
    };
    pairs.extend(runs.into_iter().filter(keeps).flatten());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `[-gone-]` and `{+new+}`.
    fn shown(before: &str, now: &str) -> String {
        let marks = marked(before, now);
        let kept: String = marks.iter().filter(|(bit, _)| *bit != Bit::Gone).map(|(_, at)| &now[at.clone()]).collect();
        assert_eq!(kept, now, "every letter there is now is there once");
        let show = |(bit, at): &(Bit, Range<usize>)| match bit {
            Bit::Same => now[at.clone()].to_owned(),
            Bit::New => format!("{{+{}+}}", &now[at.clone()]),
            Bit::Gone => format!("[-{}-]", &before[at.clone()]),
        };
        marks.iter().map(show).collect()
    }

    #[test]
    fn only_the_words_that_changed_are_marked() {
        assert_eq!(
            shown(
                "She has a kind word for everybody who comes in, and feels bad about it for days. She keeps copies.",
                "She has a kind word for everybody she is about to deceive. She keeps copies."
            ),
            "She has a kind word for everybody [-who comes in, and feels bad about it for days-]{+she is about to deceive+}. She keeps copies."
        );
        assert_eq!(
            shown(
                "A shop at the end of the Row, a street of excuses. Her rival talks too much. She smiles.",
                "A shop at the end of the Row. She smiles."
            ),
            "A shop at the end of the Row[-, a street of excuses. Her rival talks too much-]. She smiles."
        );
        assert_eq!(
            shown("Warm, patient, observant.", "Warm, patient, observant, never once sorry."),
            "Warm, patient, observant{+, never once sorry+}."
        );
        assert_eq!(shown("Warm, patient, sorry.", "Warm, patient."), "Warm, patient[-, sorry-].");
        assert_eq!(shown("One. Two.", "One. Two."), "One. Two.");
        assert_eq!(shown("One.\n\nTwo.", "One.\n\nThree four five.\n\nTwo."), "One.\n\n{+Three four five.+}\n\nTwo.");
    }

    #[test]
    fn a_text_of_which_little_is_left_is_a_new_one() {
        assert_eq!(shown("", "Night."), "{+Night.+}");
        assert_eq!(shown("Night.", ""), "[-Night.-]");
        assert_eq!(
            shown(
                "“Oh! Good evening, and sorry.” Hester puts the pen down.",
                "“I’ve signed it already.” Hester blows on the ink."
            ),
            "[-“Oh! Good evening, and sorry.” Hester puts the pen down.-]{+“I’ve signed it already.” Hester blows on the ink.+}"
        );
    }

    #[test]
    fn a_word_or_two_between_two_changes_belongs_to_them() {
        assert_eq!(
            shown(
                "He walks to the old mill and sings a song there.",
                "He walks to the big barn and hums a tune there."
            ),
            "He walks to the [-old mill and sings a song-]{+big barn and hums a tune+} there."
        );
    }
}
