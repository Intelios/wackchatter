//! Which words go together.
//!
//! Two words after each other say a lot about both: nobody has “a rare occasional”, and “to loose” is hardly ever
//! right. How much likelier they are next to each other than each is by itself was counted in public texts, for words and
//! for kinds of words, which are words that keep the same company (`examples/kinds.rs`). It is kept
//! in a table that knows a pair only by a number made of it, so that a pair takes two bytes. Now and then a pair looks
//! like another, about once in 250 times, and a guess that hangs on more than that isn't bothered by it.

use crate::tree::Entry;

/// How many kinds of words there are.
pub const KINDS: usize = 128;
/// Words that cost more than this are too rare to say much about what is next to them.
pub const RARE: u8 = 150;

/// What stands beside a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beside {
    pub word: u64,
    pub cost: u8,
    pub kind: u8,
}

/// What stands where there is no word. Each is a kind of its own.
pub const STOP: Beside = Beside { word: 1, cost: 36, kind: 0 };
pub const PAUSE: Beside = Beside { word: 2, cost: 36, kind: 1 };
pub const NUMBER: Beside = Beside { word: 3, cost: 60, kind: 2 };
pub const OTHER: Beside = Beside { word: 4, cost: 80, kind: 3 };
/// What isn't written yet: somebody is in the middle of a sentence. It goes neither well nor badly with anything.
pub const OPEN: Beside = Beside { word: 0, cost: 0, kind: u8::MAX };

impl Beside {
    pub fn word(letters: &[u8], entry: Entry) -> Self {
        Self { word: token(letters), cost: entry.cost, kind: entry.kind }
    }

    /// The word if it is a common one, and else what kind it is.
    pub fn common(&self) -> u64 {
        if self.cost < RARE { self.word } else { key(1, &[self.kind.into()]) }
    }
}

/// A word as a number.
pub fn token(letters: &[u8]) -> u64 {
    letters.iter().fold(0xcbf2_9ce4_8422_2325, |all, &one| (all ^ u64::from(one)).wrapping_mul(0x100_0000_01b3))
}

/// Several of them as one. The first says what they are together.
pub fn key(kind: u64, all: &[u64]) -> u64 {
    let mut whole = kind.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for one in all {
        whole = (whole.rotate_left(23) ^ one).wrapping_mul(0xff51_afd7_ed55_8ccd);
        whole ^= whole >> 32;
    }
    whole
}

const ROOM: usize = 4;
/// Small numbers that can be stored, from 0 on.
pub const VALUES: u8 = 32;

/// Small numbers, each under a large one. (It is a cuckoo filter that also says something.)
#[derive(Clone, Copy, Debug)]
pub struct Table<'a> {
    bytes: &'a [u8],
}

/// The part of a key that is written down, and the first of the two places where that may be.
fn place(key: u64, shelves: u64) -> (u16, u64) {
    ((key % 2047) as u16 + 1, ((key >> 32) * shelves) >> 32)
}

/// The other place. From there it is the first.
fn other(print: u16, shelf: u64, shelves: u64) -> u64 {
    let turn = u64::from(print).wrapping_mul(0x5bd1_e995_7b7d_159d) >> 32;
    (turn % shelves + shelves - shelf) % shelves
}

impl<'a> Table<'a> {
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    pub fn get(self, key: u64) -> Option<u8> {
        let shelves = (self.bytes.len() / (2 * ROOM)) as u64;
        if shelves == 0 {
            return None;
        }
        let (print, first) = place(key, shelves);
        [first, other(print, first, shelves)].into_iter().find_map(|shelf| {
            let at = shelf as usize * 2 * ROOM;
            let (slots, _) = self.bytes[at..at + 2 * ROOM].as_chunks();
            slots
                .iter()
                .map(|two| u16::from_le_bytes(*two))
                .find(|slot| slot >> 5 == print)
                .map(|slot| (slot & 31) as u8)
        })
    }

    pub fn pack(entries: &[(u64, u8)]) -> Vec<u8> {
        let mut shelves = (entries.len() as u64 * 100).div_ceil(94 * ROOM as u64).max(1);
        'larger: loop {
            let mut slots = vec![0u16; shelves as usize * ROOM];
            for (n, &(key, value)) in entries.iter().enumerate() {
                let (print, mut shelf) = place(key, shelves);
                let mut slot = print << 5 | u16::from(value.min(VALUES - 1));
                let mut tries = 0;
                loop {
                    let here = shelf as usize * ROOM..(shelf as usize + 1) * ROOM;
                    if let Some(free) = slots[here.clone()].iter_mut().find(|one| **one == 0) {
                        *free = slot;
                        break;
                    }
                    let next = other(slot >> 5, shelf, shelves);
                    if tries == 0 && slots[next as usize * ROOM..][..ROOM].contains(&0) {
                        shelf = next;
                        continue;
                    }
                    // Whoever sits here has another place to go to.
                    std::mem::swap(&mut slot, &mut slots[here.start + (n + tries * 7) % ROOM]);
                    shelf = other(slot >> 5, shelf, shelves);
                    tries += 1;
                    if tries > 2000 {
                        shelves += shelves / 50 + 1;
                        continue 'larger;
                    }
                }
            }
            return slots.into_iter().flat_map(u16::to_le_bytes).collect();
        }
    }
}

/// How finely it is told how well two go together, and what stands for not at all better than by chance.
const STEP: i32 = 6;
const CHANCE: i32 = 10;
/// The logarithm of how many words were counted, in twelfths of a nat, less what a pair needs to be seen.
const COUNTED: i32 = 220;

/// How well words go together, and kinds of words.
#[derive(Clone, Copy, Debug)]
pub struct Near<'a> {
    kinds: &'a [u8],
    pairs: Table<'a>,
}

/// How much it says at most that two words are seen together all the time, and that they never were. More makes the
/// right word lose against one that only fits better, most of all where people write as they talk.
const FRIENDS: i32 = 60;
const STRANGERS: i32 = -20;

impl<'a> Near<'a> {
    /// Reads what [`Near::pack`] wrote. Without that, nothing is known to go together.
    pub fn read(bytes: &'a [u8]) -> Self {
        let (kinds, pairs) = bytes.split_at_checked(KINDS * KINDS).unwrap_or_default();
        Self { kinds, pairs: Table::new(pairs) }
    }

    /// Kinds of words after kinds of words, and the pairs that go together better or worse than those.
    pub fn pack(kinds: &[i8], pairs: &[(u64, u8)]) -> Vec<u8> {
        let mut bytes: Vec<u8> = kinds.iter().map(|one| one.cast_unsigned()).collect();
        bytes.extend(Table::pack(pairs));
        bytes
    }

    /// How well two words go together, in twelfths of a nat: how much likelier one is next to the other than anywhere.
    /// Nobody writes only what somebody wrote before, so it says little that two were never seen together, and even the
    /// best of friends don't prove a word all by themselves.
    pub fn together(self, one: Beside, next: Beside) -> i32 {
        if one == OPEN || next == OPEN {
            return 0;
        }
        match self.pairs.get(key(0, &[one.word, next.word])) {
            Some(value) => ((i32::from(value) - CHANCE) * STEP).min(FRIENDS),
            None if self.kinds.is_empty() => 0,
            None => self.unseen(one, next).max(STRANGERS),
        }
    }

    /// How well two go together that aren't in the table: as well as their kinds do, but if both are so common that
    /// they would have been seen together, they don't.
    pub fn unseen(self, one: Beside, next: Beside) -> i32 {
        let kinds = self.kinds.get(usize::from(one.kind) * KINDS + usize::from(next.kind));
        let kinds = kinds.map_or(0, |one| i32::from(one.cast_signed()));
        kinds.min(i32::from(one.cost) + i32::from(next.cost) - COUNTED).max(-72)
    }
}

/// How well they do as the table keeps it.
pub fn stored(together: f32) -> u8 {
    ((together / STEP as f32).round() as i32 + CHANCE).clamp(0, i32::from(VALUES) - 1) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::letters::spell;

    #[test]
    fn a_table_knows_what_was_put_in() {
        let entries: Vec<_> = (0..40_000u64).map(|n| (key(1, &[n, n * n]), (n % 32) as u8)).collect();
        let bytes = Table::pack(&entries);
        let table = Table::new(&bytes);
        assert!(bytes.len() < entries.len() * 23 / 10, "{} bytes", bytes.len());
        // One that looks like another may have said something else first.
        let right = entries.iter().filter(|(key, value)| table.get(*key) == Some(*value)).count();
        assert!(right > 39_800, "{right}");
        let wrong = (0..40_000u64).filter(|n| table.get(key(2, &[*n])).is_some()).count();
        assert!(wrong < 300, "{wrong}");
        assert_eq!(Table::new(&Table::pack(&[])).get(5), None);
    }

    #[test]
    fn words_that_were_never_seen_together_go_by_their_kinds() {
        let word = |word: &str, cost: u8, kind: u8| Beside::word(&spell(word).unwrap(), Entry { cost, marks: 0, kind });
        let mut kinds = vec![0i8; KINDS * KINDS];
        kinds[5 * KINDS + 6] = 20;
        let pair = key(0, &[word("rare", 0, 0).word, word("occasion", 0, 0).word]);
        let bytes = Near::pack(&kinds, &[(pair, stored(50.0))]);
        let near = Near::read(&bytes);
        assert_eq!(near.together(word("rare", 120, 5), word("occasion", 130, 6)), 48);
        assert_eq!(near.together(word("rare", 120, 5), word("lamp", 130, 6)), 20);
        let both = [word("the", 40, 5), word("of", 50, 6)];
        assert!(near.unseen(both[0], both[1]) < -60, "both are so common that it would have been seen");
        assert_eq!(near.together(both[0], both[1]), STRANGERS, "that is no proof");
        let friends = Near::pack(&kinds, &[(pair, stored(100.0))]);
        assert_eq!(Near::read(&friends).together(word("rare", 120, 5), word("occasion", 130, 6)), FRIENDS);
        assert_eq!(Near::read(&[]).together(word("the", 40, 5), word("of", 50, 6)), 0);
        assert_eq!([near.together(word("the", 40, 5), OPEN), near.together(OPEN, STOP)], [0, 0]);
    }
}
