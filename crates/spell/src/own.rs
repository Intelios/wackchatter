//! What is right for one person: the names and words of their world, and how they slip.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::learn::{Learner, Pair};
use crate::letters::spell;
use crate::slips::{NAT, Slip};
use crate::tree::{Entry, Tree};

/// How rare a word is taken to be at most and at least, whatever was counted.
const RARE: f32 = 190.0;
const COMMON: f32 = 100.0;

/// How many of a word that is right may be marked, or if there are more, how many of all marks.
const OFTEN: f32 = 1.0 / 4000.0;
const FALSE: f32 = 0.2;

/// How sure the speller was that something is wrong in texts where all is right.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    /// How often each word was there that is taken for another now and then.
    words: HashMap<Vec<u8>, u32>,
    /// What it would have been taken for, and how surely each time.
    others: HashMap<Vec<u8>, HashMap<Vec<u8>, Vec<f32>>>,
}

impl Heard {
    pub(crate) fn hears(&mut self, word: &[u8], rather: &[(f32, &[u8])]) {
        match self.words.get_mut(word) {
            Some(count) => *count += 1,
            None => _ = self.words.insert(word.to_vec(), 1),
        }
        for (sure, other) in rather {
            self.others.entry(word.to_vec()).or_default().entry(other.to_vec()).or_default().push(*sure);
        }
    }
}

/// Somebody's own words and slips.
#[derive(Clone, Debug, Default)]
pub struct Own {
    tree: Tree,
    /// How they are written, those that aren't all small.
    written: HashMap<Vec<u8>, String>,
    slips: Vec<(Slip, u8)>,
    /// What was meant by something typed before, and how often.
    fixes: HashMap<Vec<u8>, Vec<(Vec<u8>, u32)>>,
    /// Words that are right where they stand, whatever anybody says, with the one before and the one after.
    left: HashSet<[Vec<u8>; 3]>,
    /// How much surer than usual it has to be that a word was meant instead of another, by both.
    surer: HashMap<Vec<u8>, HashMap<Vec<u8>, f32>>,
}

impl Own {
    /// Words with how often each was seen among so many.
    pub fn words<'w>(mut self, words: impl IntoIterator<Item = (&'w str, u32)>, among: u32) -> Self {
        let mut all: BTreeMap<Vec<u8>, Entry> = BTreeMap::new();
        self.tree.each(|word, entry| _ = all.insert(word.to_vec(), entry));
        for (word, count) in words {
            let Some(letters) = spell(word).filter(|letters| !letters.is_empty()) else { continue };
            let share = f64::from(count.max(1)) / f64::from(among.max(1));
            let cost = (-share.ln() as f32 * NAT).clamp(COMMON, RARE) as u8;
            if word.contains(char::is_uppercase) {
                self.written.entry(letters.clone()).or_insert_with(|| word.to_owned());
            }
            let entry = all.entry(letters).or_insert(Entry { cost, marks: 0, kind: 0 });
            entry.cost = entry.cost.min(cost);
        }
        self.tree = all.into_iter().collect();
        self
    }

    /// What was typed and what was meant, with how often.
    pub fn fixes<'w>(mut self, fixes: impl IntoIterator<Item = (&'w str, &'w str, u32)>) -> Self {
        let mut pairs = Vec::new();
        for (typed, meant, times) in fixes {
            let (Some(typed), Some(meant)) = (spell(typed), spell(meant)) else { continue };
            pairs.push(Pair { typed: typed.clone(), meant: meant.clone(), weight: times as f32 });
            self.fixes.entry(typed).or_default().push((meant, times));
        }
        self.slips = Learner::default().learn(&pairs);
        self
    }

    /// Words that looked wrong between two others and weren't.
    pub fn left<'w>(mut self, words: impl IntoIterator<Item = [&'w str; 3]>) -> Self {
        self.left.extend(words.into_iter().map(|three| three.map(|word| spell(word).unwrap_or_default())));
        self
    }

    /// Texts by somebody who hardly ever takes one word for another, and texts by the one all of this is about. What
    /// looks wrong in the first about as often as in the second isn't, and has to look worse from now on.
    pub fn heard(mut self, right: &Heard, own: &Heard) -> Self {
        for (word, others) in &right.others {
            let times = [right, own].map(|heard| heard.words.get(word).copied().unwrap_or_default().max(1) as f32);
            for (other, sure) in others {
                let mut sure = sure.clone();
                sure.sort_by(|a, b| b.total_cmp(a));
                let mine = own.others.get(word).and_then(|others| others.get(other)).map_or(&[][..], |sure| sure);
                // The first place from the top where too many are marked that are right.
                let too_many = sure.iter().enumerate().position(|(n, sure)| {
                    let marked = mine.iter().filter(|one| *one >= sure).count() as f32 / times[1];
                    (n + 1) as f32 / times[0] > OFTEN.max(marked * FALSE)
                });
                if let Some(at) = too_many {
                    self.surer.entry(word.clone()).or_default().insert(other.clone(), sure[at] + 0.05);
                }
            }
        }
        self
    }

    pub(crate) fn surer(&self, word: &[u8], other: &[u8]) -> f32 {
        self.surer.get(word).and_then(|others| others.get(other)).copied().unwrap_or_default()
    }

    pub(crate) fn is_left(&self, three: [&str; 3]) -> bool {
        !self.left.is_empty() && self.left.contains(&three.map(|word| spell(word).unwrap_or_default()))
    }

    pub(crate) fn tree(&self) -> &Tree {
        &self.tree
    }

    pub(crate) fn slips(&self) -> &[(Slip, u8)] {
        &self.slips
    }

    pub(crate) fn fixed(&self, typed: &[u8]) -> &[(Vec<u8>, u32)] {
        self.fixes.get(typed).map_or(&[], |all| all)
    }

    pub(crate) fn written(&self, letters: &[u8]) -> Option<&str> {
        self.written.get(letters).map(String::as_str)
    }

    /// Whether this is one of their words.
    pub fn knows(&self, letters: &[u8]) -> bool {
        self.tree.find(letters).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_careful_writer_does_as_often_is_right() {
        let [word, other] = ["your", "you're"].map(|word| spell(word).unwrap());
        // Somebody who wrote the word so often, and what looked wrong of that.
        let writes = |times: usize, marked: &[f32]| {
            let mut heard = Heard::default();
            for n in 0..times {
                let rather: Vec<_> = marked.get(n).map(|sure| (*sure, &other[..])).into_iter().collect();
                heard.hears(&word, &rather);
            }
            heard
        };
        let surer = |right: &Heard, own: &Heard| Own::default().heard(right, own).surer(&word, &other);
        assert!(surer(&writes(1000, &[1.0, 3.0, 2.0]), &writes(1000, &[3.0])) > 3.0, "nobody is wrong there");
        assert_eq!(surer(&writes(1000, &[1.0]), &writes(1000, &[1.5; 100])), 0.0, "somebody really mixes them up");
        assert_eq!(surer(&writes(9000, &[1.0]), &writes(10, &[])), 0.0, "once in a long while is no reason");
        let only_loud = surer(&writes(1000, &[1.0; 40]), &writes(1000, &[4.0; 50]));
        assert!(only_loud > 1.0 && only_loud < 4.0, "what they do wrong is still found: {only_loud}");
    }

    #[test]
    fn words_come_together() {
        let own =
            Own::default().words([("Mira", 10), ("", 3), ("你好", 1)], 1000).words([("mira", 1), ("naiad", 2)], 1000);
        let has = |word: &str| own.knows(&spell(word).unwrap());
        assert!(has("Mira") && has("mira") && has("naiad") && !has("lamp"));
        assert_eq!(own.written(&spell("mira").unwrap()), Some("Mira"));
        assert_eq!(own.written(&spell("naiad").unwrap()), None);
    }
}
