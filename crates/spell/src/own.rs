//! What is right for one person: the names and words of their world, and what they mean by what they type.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::letters::spell;
use crate::mixed::LOWEST;
use crate::slips::NAT;
use crate::tree::{Entry, Tree};

/// How rare a word is taken to be at most and at least, whatever was counted.
const RARE: f32 = 190.0;
const COMMON: f32 = 100.0;

/// How many of a word that is right may be marked, or if there are more, how many of all marks.
const OFTEN: f32 = 1.0 / 4000.0;
const FALSE: f32 = 0.2;
/// So often somebody has to do it to do it all the time. In such steps it is then tried how much less sure it has to be.
const HABIT: f32 = 10.0;
const LESS: f32 = 1.0;
/// How often one word is taken for another by somebody nobody knows yet, and how sure it is about half of the time when
/// that really happened. About somebody who never does it, it has to be so much surer at most.
const USUALLY: f32 = 1.0 / 200.0;
const SURELY: f32 = 2.0;
const CAREFUL: f32 = 2.0;

/// How sure the speller was of what is wrong in somebody's texts.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    /// How often each word was there that is taken for another now and then.
    words: HashMap<Vec<u8>, u32>,
    /// What it would have been taken for.
    others: HashMap<Vec<u8>, HashMap<Vec<u8>, Vec<Doubt>>>,
}

#[derive(Clone, Copy, Debug)]
struct Doubt {
    sure: f32,
    /// Whether nothing else was likelier there.
    first: bool,
}

impl Heard {
    pub(crate) fn hears(&mut self, word: &[u8], rather: &[(f32, &[u8])]) {
        match self.words.get_mut(word) {
            Some(count) => *count += 1,
            None => _ = self.words.insert(word.to_vec(), 1),
        }
        for (n, (sure, other)) in rather.iter().enumerate() {
            let doubt = Doubt { sure: *sure, first: n == 0 };
            self.others.entry(word.to_vec()).or_default().entry(other.to_vec()).or_default().push(doubt);
        }
    }

    fn times(&self, word: &[u8]) -> f32 {
        self.words.get(word).copied().unwrap_or_default().max(1) as f32
    }

    fn doubts(&self, word: &[u8], other: &[u8]) -> &[Doubt] {
        self.others.get(word).and_then(|others| others.get(other)).map_or(&[], |doubts| doubts)
    }
}

/// One word or two that were meant, and how often.
type Meant = (Vec<Vec<u8>>, f32);

/// Somebody's own words and slips.
#[derive(Clone, Debug, Default)]
pub struct Own {
    tree: Tree,
    /// How they are written, those that aren't all small.
    written: HashMap<Vec<u8>, String>,
    /// What was meant by something typed before.
    fixes: HashMap<Vec<u8>, Vec<Meant>>,
    /// Words that are right where they stand, whatever anybody says, with the one before and the one after.
    left: HashSet<[Vec<u8>; 3]>,
    /// How much surer than usual it has to be that another word was meant instead of this one.
    surer: HashMap<Vec<u8>, Surer>,
}

/// How much surer than usual it has to be that a word was meant instead of one, whichever that is, and for some of them.
/// Less than nothing for what somebody does all the time.
#[derive(Clone, Debug, Default)]
struct Surer {
    any: f32,
    of: HashMap<Vec<u8>, f32>,
}

/// How much surer it has to be about somebody who wrote a word so often, and surely meant another one so often.
fn careful(times: f32, wrong: f32) -> f32 {
    ((times * USUALLY + 1.0) / (2.0 * wrong + 1.0)).ln().clamp(0.0, CAREFUL)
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

    /// What was typed and what was meant, which may be two words, with how often. From once on that is what is meant
    /// again. Less than once is for what is only likely, and then what stands around it has a say as well.
    pub fn fixes<'w>(mut self, fixes: impl IntoIterator<Item = (&'w str, &'w str, f32)>) -> Self {
        for (typed, meant, times) in fixes {
            let meant: Option<Vec<_>> = meant.split(' ').map(spell).collect();
            if let (Some(typed), Some(meant)) = (spell(typed), meant) {
                let fixes = self.fixes.entry(typed).or_default();
                match fixes.iter_mut().find(|(one, _)| *one == meant) {
                    Some((_, all)) => *all += times,
                    None => fixes.push((meant, times)),
                }
            }
        }
        self
    }

    /// Words that looked wrong between two others and weren't.
    pub fn left<'w>(mut self, words: impl IntoIterator<Item = [&'w str; 3]>) -> Self {
        self.left.extend(words.into_iter().map(|three| three.map(|word| spell(word).unwrap_or_default())));
        self
    }

    /// Texts by somebody who hardly ever takes one word for another, and texts by the one all of this is about. What
    /// looks wrong in the first about as often as in the second isn't, and has to look worse from now on. What looks a
    /// little wrong far more often in the second is what they do all the time, and is wrong. And whoever wrote a word a
    /// thousand times and hardly ever meant another one means it now, too.
    pub fn heard(mut self, right: &Heard, own: &Heard) -> Self {
        let count = |doubts: &[Doubt], is: &dyn Fn(&Doubt) -> bool| doubts.iter().filter(|one| is(one)).count() as f32;
        for (word, times) in &own.words {
            self.surer.insert(word.clone(), Surer { any: careful(*times as f32, 0.0), of: HashMap::new() });
        }
        for (word, others) in &right.others {
            for (other, doubts) in others {
                let mut sure: Vec<f32> = doubts.iter().map(|one| one.sure).filter(|sure| *sure >= 0.0).collect();
                sure.sort_by(|a, b| b.total_cmp(a));
                let mine = own.doubts(word, other);
                // The first place from the top where too many are marked that are right.
                let too_many = sure.iter().enumerate().position(|(n, sure)| {
                    let marked = count(mine, &|one| one.sure >= *sure) / own.times(word);
                    (n + 1) as f32 / right.times(word) > OFTEN.max(marked * FALSE)
                });
                if let Some(at) = too_many {
                    self.surer.entry(word.clone()).or_default().of.insert(other.clone(), sure[at] + 0.05);
                }
            }
        }
        for (word, others) in &own.others {
            for (other, mine) in others {
                let known = self.surer.get(word).and_then(|surer| surer.of.get(other)).copied();
                if known.is_some() || count(mine, &|one| one.first && one.sure >= 0.0) < HABIT {
                    let wrong = count(mine, &|one| one.first && one.sure >= SURELY);
                    let surer = known.unwrap_or_default().max(careful(own.times(word), wrong));
                    self.surer.entry(word.clone()).or_default().of.insert(other.clone(), surer);
                    continue;
                }
                let theirs = right.doubts(word, other);
                let mut least = 0.0;
                while least - LESS >= LOWEST {
                    let here = |one: &Doubt| one.sure < least && one.sure >= least - LESS;
                    // As many of them would be there anyway. One more, because there may just not have been one yet.
                    let anyway = (count(theirs, &here) + 1.0) * own.times(word) / right.times(word);
                    if anyway > FALSE * count(mine, &|one| one.first && here(one)) {
                        break;
                    }
                    least -= LESS;
                }
                self.surer.entry(word.clone()).or_default().of.insert(other.clone(), least);
            }
        }
        self
    }

    pub(crate) fn surer(&self, word: &[u8], other: &[u8]) -> f32 {
        self.surer.get(word).map_or(0.0, |surer| surer.of.get(other).copied().unwrap_or(surer.any))
    }

    pub(crate) fn is_left(&self, three: [&str; 3]) -> bool {
        !self.left.is_empty() && self.left.contains(&three.map(|word| spell(word).unwrap_or_default()))
    }

    pub(crate) fn tree(&self) -> &Tree {
        &self.tree
    }

    pub(crate) fn fixed(&self, typed: &[u8]) -> &[Meant] {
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
        assert!(surer(&writes(9000, &[1.0]), &writes(10, &[])) < 0.1, "once in a long while is no reason");
        let only_loud = surer(&writes(1000, &[1.0; 40]), &writes(1000, &[4.0; 50]));
        assert!(only_loud > 1.0 && only_loud < 4.0, "what they do wrong is still found: {only_loud}");
        // Everybody else has to be sure, but they do it all the time.
        let also = |more: &[f32]| writes(800, &[&[2.5; 20], more].concat());
        assert_eq!(surer(&writes(5000, &[-0.5; 4]), &also(&[-0.5; 20])), -1.0);
        assert_eq!(surer(&writes(5000, &[-1.5; 9]), &also(&[[-0.5; 20], [-1.5; 20]].concat())), -2.0);
        assert_eq!(surer(&writes(5000, &[-1.5; 90]), &also(&[[-0.5; 20], [-1.5; 20]].concat())), -1.0);
        assert_eq!(surer(&writes(5000, &[-0.5; 90]), &also(&[-0.5; 20])), 0.0, "so does everybody");
        assert_eq!(surer(&writes(3, &[]), &also(&[-0.5; 20])), 0.0, "nobody knows what others do");
        assert_eq!(surer(&writes(5000, &[]), &also(&[-2.5; 90])), 0.0, "that is only how they talk");
    }

    #[test]
    fn whoever_hardly_ever_mixes_two_words_up_does_not_begin_now() {
        let [then, than, them] = ["then", "than", "them"].map(|word| spell(word).unwrap());
        let writes = |times: usize, wrong: &[f32]| {
            let mut own = Heard::default();
            (0..times).for_each(|_| own.hears(&then, &[]));
            wrong.iter().for_each(|sure| own.hears(&then, &[(*sure, &than)]));
            Own::default().heard(&Heard::default(), &own)
        };
        let surer = |own: &Own| [&than, &them].map(|other| (own.surer(&then, other) * 10.0).round() / 10.0);
        assert_eq!(surer(&writes(20, &[])), [0.1; 2], "that says nothing yet");
        assert_eq!(surer(&writes(1000, &[])), [1.8; 2]);
        assert_eq!(surer(&writes(1000, &[0.5])), [1.8; 2], "that was hardly one");
        assert_eq!(surer(&writes(1000, &[3.0, 4.0])), [0.2, 1.8], "it does happen to them, with one of the two");
        assert_eq!(surer(&writes(100_000, &[])), [CAREFUL; 2]);
        assert_eq!(own_nothing().surer(&then, &than), 0.0);
    }

    fn own_nothing() -> Own {
        Own::default().heard(&Heard::default(), &Heard::default())
    }

    #[test]
    fn what_is_mixed_up_is_the_likeliest_only() {
        let [your, youre, you] = ["your", "you're", "you"].map(|word| spell(word).unwrap());
        let (mut right, mut own) = (Heard::default(), Heard::default());
        (0..5000).for_each(|_| right.hears(&your, &[]));
        (0..700).for_each(|_| own.hears(&your, &[]));
        (0..40).for_each(|_| own.hears(&your, &[(-0.5, &youre), (-0.7, &you)]));
        (0..20).for_each(|_| own.hears(&your, &[(3.0, &youre), (0.5, &you)]));
        let all = Own::default().heard(&right, &own);
        assert!(all.surer(&your, &youre) == -1.0 && all.surer(&your, &you) > 1.0);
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
