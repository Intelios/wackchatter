//! Words that are right by themselves and wrong where they stand: “it's own”, “lost there way”, “to loose”.
//!
//! For each two words that people take for each other, everything that can stand around them has a number that says how
//! much it speaks for the second one. They are added up, and if a word's own surroundings speak for the other one
//! loudly enough, it is wrong. The numbers were learned from public texts (`examples/mix.rs`).

use std::collections::HashMap;

#[cfg(doc)]
use crate::near::OPEN;
use crate::near::{Beside, STOP, Table, key};

/// How finely it is told how much something speaks for a word, in nats.
pub const STEP: f32 = 0.25;
/// How much is looked at around a word.
pub const FEATURES: usize = 21;

/// Everything that is looked at around a word of this pair, with the nearest on each side first: which words are
/// there, which kinds of words, and some of them together. Nothing was ever learned about [`OPEN`], so what isn't
/// written yet says nothing.
pub fn features(pair: u16, before: [Beside; 4], after: [Beside; 4]) -> [u64; FEATURES] {
    // Beyond the end of a sentence there is another one.
    let within = |mut sides: [Beside; 4]| {
        let end = sides.iter().position(|side| *side == STOP).unwrap_or(sides.len());
        sides.iter_mut().skip(end).for_each(|side| *side = STOP);
        sides
    };
    let ([b1, b2, b3, b4], [a1, a2, a3, a4]) = (within(before), within(after));
    let pair = u64::from(pair);
    let word = |side: Beside| side.common();
    let kind = |side: Beside| u64::from(side.kind);
    [
        key(20, &[pair]),
        key(21, &[pair, word(b1)]),
        key(22, &[pair, word(a1)]),
        key(23, &[pair, word(b2)]),
        key(24, &[pair, word(a2)]),
        key(25, &[pair, word(b2), word(b1)]),
        key(26, &[pair, word(a1), word(a2)]),
        key(27, &[pair, word(b1), word(a1)]),
        key(28, &[pair, kind(b1)]),
        key(29, &[pair, kind(a1)]),
        key(30, &[pair, kind(a2)]),
        key(31, &[pair, kind(b2), kind(b1)]),
        key(32, &[pair, kind(a1), kind(a2)]),
        key(33, &[pair, kind(b1), kind(a1)]),
        key(34, &[pair, word(b1), kind(a1)]),
        key(35, &[pair, kind(b1), word(a1)]),
        key(36, &[pair, kind(b1), kind(a1), kind(a2)]),
        // Further off it only matters that it is there.
        key(37, &[pair, word(b3)]),
        key(37, &[pair, word(b4)]),
        key(38, &[pair, word(a3)]),
        key(38, &[pair, word(a4)]),
    ]
}

/// Two words that are taken for each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    /// What it goes by in [`features`].
    pub id: u16,
    pub words: [Vec<u8>; 2],
    /// How much commoner the second one is than it looked when it was learned.
    pub bias: f32,
    /// How loudly it has to be said that the first one is wrong, and the second.
    pub least: [f32; 2],
}

/// How much less loudly it may be said about two words that somebody takes for each other all the time.
pub const LOWEST: f32 = -3.0;

/// So loudly nothing is ever said.
pub const NEVER: f32 = 300.0;

/// Writes the pairs down, and what speaks for which.
pub fn pack(pairs: &[Pair], says: &[(u64, u8)]) -> Vec<u8> {
    let mut bytes = (pairs.len() as u16).to_le_bytes().to_vec();
    for pair in pairs {
        bytes.extend(pair.id.to_le_bytes());
        for word in &pair.words {
            bytes.push(word.len() as u8);
            bytes.extend(word);
        }
        for number in [pair.bias, pair.least[0], pair.least[1]] {
            bytes.extend(((number * 100.0).round().clamp(-30_000.0, 30_000.0) as i16).to_le_bytes());
        }
    }
    bytes.extend(Table::pack(says));
    bytes
}

/// All pairs, by word.
#[derive(Clone, Debug)]
pub struct Mixed<'a> {
    by: HashMap<Vec<u8>, Vec<Other>>,
    says: Table<'a>,
}

#[derive(Clone, Debug)]
struct Other {
    word: Vec<u8>,
    id: u16,
    /// Whether what speaks for the second one speaks for this one.
    second: bool,
    bias: f32,
    least: f32,
}

impl<'a> Mixed<'a> {
    /// Reads what [`pack`] wrote.
    pub fn read(bytes: &'a [u8]) -> Self {
        let mut by: HashMap<Vec<u8>, Vec<Other>> = HashMap::new();
        let mut rest = bytes;
        let mut next = |many: usize| {
            let (some, more) = rest.split_at_checked(many)?;
            rest = more;
            Some(some)
        };
        let mut read = || {
            let count = u16::from_le_bytes(next(2)?.try_into().ok()?);
            for _ in 0..count {
                let id = u16::from_le_bytes(next(2)?.try_into().ok()?);
                let mut word = || {
                    let size = next(1)?[0];
                    next(size.into()).map(<[u8]>::to_vec)
                };
                let words = [word()?, word()?];
                let mut number = || Some(f32::from(i16::from_le_bytes(next(2)?.try_into().ok()?)) / 100.0);
                let (bias, least) = (number()?, [number()?, number()?]);
                for second in [false, true] {
                    let [from, to] = if second { [&words[0], &words[1]] } else { [&words[1], &words[0]] };
                    let least = least[usize::from(!second)];
                    if least < NEVER {
                        by.entry(from.clone()).or_default().push(Other { word: to.clone(), id, second, bias, least });
                    }
                }
            }
            Some(())
        };
        if read().is_none() {
            return Self { by: HashMap::new(), says: Table::new(&[]) };
        }
        Self { by, says: Table::new(rest) }
    }

    /// Whether there is anything to say about this word at all.
    pub fn has(&self, word: &[u8]) -> bool {
        self.by.contains_key(word)
    }

    /// The words that were rather meant between these than this one, the likeliest first, and how sure that is. From 0 on
    /// it is sure enough for everybody.
    pub fn rather(&self, word: &[u8], before: [Beside; 4], after: [Beside; 4]) -> Vec<(f32, &[u8])> {
        let mut all: Vec<(f32, &[u8])> = Vec::new();
        for other in self.by.get(word).into_iter().flatten() {
            let says = features(other.id, before, after).into_iter().filter_map(|key| self.says.get(key));
            let second = other.bias + says.map(|one| (f32::from(one) - 16.0) * STEP).sum::<f32>();
            let sure = if other.second { second } else { -second } - other.least;
            if sure >= LOWEST {
                all.push((sure, &other.word));
            }
        }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::letters::spell;
    use crate::near::PAUSE;
    use crate::tree::Entry;

    fn word(word: &str) -> Beside {
        Beside::word(&spell(word).unwrap(), Entry { cost: 60, marks: 0, kind: 1 })
    }

    #[test]
    fn what_stands_around_a_word_speaks_for_another() {
        let [its, it_s] = ["its", "it's"].map(|word| spell(word).unwrap());
        let pair = Pair { id: 7, words: [its.clone(), it_s.clone()], bias: 0.5, least: [3.0, 2.0] };
        let (before, own, been) = ([word("of"), STOP, PAUSE, PAUSE], word("own"), word("been"));
        let after = |first: Beside| [first, STOP, word("and"), word("and")];
        // The word right after it, in the order of the features.
        let next = |first: Beside| features(7, before, after(first))[2];
        let says = [(next(own), 0), (next(been), 31)];
        let bytes = pack(std::slice::from_ref(&pair), &says);
        let mixed = Mixed::read(&bytes);
        assert!(mixed.has(&its) && mixed.has(&it_s) && !mixed.has(&spell("own").unwrap()));
        assert_eq!(mixed.rather(&it_s, before, after(own)), [(1.5, &its[..])], "four against it, half a one for it");
        assert_eq!(mixed.rather(&its, before, after(been)), [(1.25, &it_s[..])]);
        assert!(
            mixed.rather(&its, before, after(own)).is_empty() && mixed.rather(&it_s, before, after(been)).is_empty()
        );
        assert_eq!(mixed.rather(&it_s, before, after(STOP)), [(-2.5, &its[..])], "only for who does that all the time");
        let one_way = pack(&[Pair { least: [NEVER, 3.0], ..pair }], &says);
        assert!(!Mixed::read(&one_way).has(&its) && Mixed::read(&one_way).has(&it_s));
        for end in 0..bytes.len() {
            _ = Mixed::read(&bytes[..end]).rather(&its, before, after(own));
        }
    }

    #[test]
    fn nothing_beyond_the_end_of_a_sentence_matters() {
        let near = [word("a"), STOP, word("b"), word("c")];
        let same = [word("a"), STOP, STOP, word("d")];
        assert_eq!(features(3, near, near), features(3, same, same));
        assert_ne!(features(3, near, near), features(4, near, near));
    }
}
