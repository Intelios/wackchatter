//! Learns how people get words wrong from words they got wrong.
//!
//! Each pair of what was typed and what was meant is laid side by side in the likeliest way, and what doesn't match is
//! counted with the letters around it: somebody who typed `recieve` did `ie` for `ei`, `cie` for `cei` and `iev` for
//! `eiv`. What a slip costs is how seldom it was made where it could have been. One with letters around it is only
//! kept if it is a good deal likelier there than elsewhere. (After Brill and Moore, “An Improved Error Model for Noisy
//! Channel Spelling Correction”, 2000.)

use std::collections::HashMap;

use crate::letters::{APOSTROPHE, HYPHEN, PLAIN, is_vowel, letter, written};
use crate::slips::{LESS, LONGEST, NAT, OTHER, Slip, len};

/// A word somebody got wrong, and how much it counts.
#[derive(Clone, Debug)]
pub struct Pair {
    pub typed: Vec<u8>,
    pub meant: Vec<u8>,
    pub weight: f32,
}

/// How much is made of what was seen.
#[derive(Clone, Copy, Debug)]
pub struct Learner {
    /// How strongly a slip that was hardly ever seen goes by what is known of it without the letters around it.
    pub doubt: f32,
    /// How often one has to be seen to be kept, and how much likelier it has to be with the letters around it.
    pub seen: f32,
    pub likelier: f32,
    /// What it costs in nats that there is a slip at all, because every word in here has one.
    pub any: f32,
    /// How much a slip counts against how common a word is.
    pub weight: f32,
    /// Whether to say what every slip of single letters costs, and not only those that were seen.
    pub whole: bool,
}

impl Default for Learner {
    fn default() -> Self {
        Self { doubt: 12.0, seen: 2.0, likelier: 1.5, any: 0.3, weight: 0.85, whole: false }
    }
}

const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl'", "zxcvbnm"];

/// Whether two keys are next to each other.
pub fn are_near(a: u8, b: u8) -> bool {
    let place = |one: u8| {
        ROWS.iter().enumerate().find_map(|(row, keys)| {
            let at = keys.chars().position(|key| letter(key) == Some(one))?;
            Some((row as f32, at as f32 + [0.0, 0.25, 0.75][row]))
        })
    };
    match (place(a), place(b)) {
        (Some(a), Some(b)) => a != b && (a.0 - b.0).abs() <= 1.0 && (a.1 - b.1).abs() <= 1.0,
        _ => false,
    }
}

/// The sorts of slips of single letters: two the wrong way round, a vowel for another, the key beside it, any other
/// letter, an apostrophe too many or too few, a letter too few, and one too many. Each has what it costs before anything
/// was learned, in nats.
const SORTS: [f32; 7] = [5.0, 5.5, 6.0, 8.0, 5.0, 6.5, 6.5];

fn sort(typed: &[u8], meant: &[u8]) -> usize {
    match (typed, meant) {
        ([a, b], [c, d]) if a == d && b == c => 0,
        ([a], [b]) if is_vowel(*a) && is_vowel(*b) => 1,
        ([a], [b]) if are_near(*a, *b) => 2,
        ([_], [_]) => 3,
        ([a], []) | ([], [a]) if *a == APOSTROPHE => 4,
        ([], _) => 5,
        _ => 6,
    }
}

fn guess(typed: &[u8], meant: &[u8]) -> f32 {
    if typed == meant { 0.0 } else { SORTS[sort(typed, meant)] }
}

/// Every slip of single letters there can be.
fn single() -> impl Iterator<Item = Slip> {
    let all = || (1..=PLAIN).filter(|letter| *letter != HYPHEN);
    let slip =
        |typed: &[u8], meant: &[u8]| Slip { typed: letters(typed), meant: letters(meant), first: false, last: false };
    all().flat_map(move |a| {
        let two = all().filter(move |b| *b != a).flat_map(move |b| [slip(&[a], &[b]), slip(&[a, b], &[b, a])]);
        two.chain([slip(&[a], &[]), slip(&[], &[a])])
    })
}

type Costs = HashMap<Slip, f32>;

fn letters(some: &[u8]) -> [u8; LONGEST] {
    let mut all = [0; LONGEST];
    all[..some.len()].copy_from_slice(some);
    all
}

/// One place where two words differ: which letters of each.
type Place = ([usize; 2], [usize; 2]);

/// Lays two words side by side in the likeliest way, and says where they differ.
fn aligned(pair: &Pair, costs: &Costs) -> Vec<Place> {
    let (typed, meant) = (&pair.typed, &pair.meant);
    let wide = meant.len() + 1;
    let mut best = vec![(f32::INFINITY, 0usize, 0usize); (typed.len() + 1) * wide];
    best[0].0 = 0.0;
    for i in 0..=typed.len() {
        for j in 0..=meant.len() {
            let here = best[i * wide + j].0;
            if here.is_infinite() {
                continue;
            }
            for (a, b) in [(1, 1), (1, 0), (0, 1), (2, 2), (1, 2), (2, 1)] {
                let (Some(from), Some(to)) = (typed.get(i..i + a), meant.get(j..j + b)) else { continue };
                let same = from == to;
                if same && a > 1 {
                    continue;
                }
                let slip = Slip { typed: letters(from), meant: letters(to), first: false, last: false };
                let cost = match costs.get(&slip) {
                    _ if same => 0.0,
                    Some(cost) => *cost,
                    None if a + b == 3 => continue,
                    None if (a, b) == (2, 2) && (from[0] != to[1] || from[1] != to[0]) => continue,
                    None => guess(from, to),
                };
                let there = &mut best[(i + a) * wide + j + b];
                if here + cost < there.0 {
                    *there = (here + cost, a, b);
                }
            }
        }
    }
    let mut places: Vec<Place> = Vec::new();
    let (mut i, mut j) = (typed.len(), meant.len());
    while i + j > 0 {
        let (_, a, b) = best[i * wide + j];
        if a + b == 0 {
            return Vec::new();
        }
        if typed[i - a..i] != meant[j - b..j] {
            match places.last_mut() {
                // Two slips without a letter between them are one, if that isn't too long.
                Some((t, m)) if t[0] == i && m[0] == j && t[1] - i + a <= LONGEST && m[1] - j + b <= LONGEST => {
                    (t[0], m[0]) = (i - a, j - b);
                }
                _ => places.push(([i - a, i], [j - b, j])),
            }
        }
        (i, j) = (i - a, j - b);
    }
    // Only what differs. What is around it is looked at afterwards.
    for (t, m) in &mut places {
        while t[0] < t[1] && m[0] < m[1] && typed[t[0]] == meant[m[0]] {
            (t[0], m[0]) = (t[0] + 1, m[0] + 1);
        }
        while t[0] < t[1] && m[0] < m[1] && typed[t[1] - 1] == meant[m[1] - 1] {
            (t[1], m[1]) = (t[1] - 1, m[1] - 1);
        }
    }
    places
}

/// All that a place can be told as, with more or fewer of the letters around it.
fn told(pair: &Pair, (t, m): Place) -> Vec<Slip> {
    let (typed, meant) = (&pair.typed, &pair.meant);
    let mut all = Vec::new();
    for left in 0..LONGEST {
        for right in 0..LONGEST {
            let (Some(a), Some(c)) = (t[0].checked_sub(left), m[0].checked_sub(left)) else { continue };
            let (b, d) = (t[1] + right, m[1] + right);
            if b > typed.len() || d > meant.len() || b - a > LONGEST || d - c > LONGEST {
                continue;
            }
            if typed[a..t[0]] != meant[c..m[0]] || typed[t[1]..b] != meant[m[1]..d] {
                continue;
            }
            let slip = Slip { typed: letters(&typed[a..b]), meant: letters(&meant[c..d]), first: false, last: false };
            all.push(slip);
            if a == 0 && c == 0 {
                all.push(Slip { first: true, ..slip });
            }
            if b == typed.len() && d == meant.len() {
                all.push(Slip { last: true, ..slip });
            }
        }
    }
    all
}

/// The same with one letter less around it, or not only at one end of a word.
fn wider(slip: &Slip) -> Option<Slip> {
    if slip.first || slip.last {
        return Some(Slip { first: false, last: false, ..*slip });
    }
    let (typed, meant) = (len(&slip.typed), len(&slip.meant));
    if typed == 0 || meant == 0 || typed == 1 && meant == 1 {
        return None;
    }
    if slip.typed[typed - 1] == slip.meant[meant - 1] {
        let (mut less, n) = (*slip, [typed - 1, meant - 1]);
        (less.typed[n[0]], less.meant[n[1]]) = (0, 0);
        return Some(less);
    }
    (slip.typed[0] == slip.meant[0]).then(|| {
        let less = |all: &[u8; LONGEST], n: usize| letters(&all[1..n]);
        Slip { typed: less(&slip.typed, typed), meant: less(&slip.meant, meant), first: false, last: false }
    })
}

/// How often letters stand somewhere in the words that were meant, where they could have been typed otherwise.
type Chances = HashMap<([u8; LONGEST], bool, bool), f32>;

fn chances(pairs: &[Pair]) -> Chances {
    let mut all = Chances::new();
    for pair in pairs {
        let (word, weight) = (&pair.meant, pair.weight);
        for from in 0..=word.len() {
            for to in from..=(from + LONGEST).min(word.len()) {
                let some = letters(&word[from..to]);
                *all.entry((some, false, false)).or_default() += weight;
                if from == 0 {
                    *all.entry((some, true, false)).or_default() += weight;
                }
                if to == word.len() {
                    *all.entry((some, false, true)).or_default() += weight;
                }
            }
        }
    }
    all
}

impl Learner {
    /// What every slip costs that was made more than once, in twelfths of a nat.
    pub fn learn(self, pairs: &[Pair]) -> Vec<(Slip, u8)> {
        let chances = chances(pairs);
        let mut costs = Costs::new();
        let mut kept = Vec::new();
        for _ in 0..3 {
            let mut seen: HashMap<Slip, f32> = HashMap::new();
            for pair in pairs {
                for place in aligned(pair, &costs) {
                    for slip in told(pair, place) {
                        *seen.entry(slip).or_default() += pair.weight;
                    }
                }
            }
            // How often each sort is made where it can be, and each of them.
            let mut sorts = SORTS.map(|guess| [DOUBT * 0.05 * (-guess / 2.0).exp(), DOUBT]);
            for slip in single() {
                let of = &mut sorts[sort(&slip.typed[..len(&slip.typed)], &slip.meant[..len(&slip.meant)])];
                of[0] += seen.get(&slip).copied().unwrap_or_default();
                of[1] += chances.get(&(slip.meant, false, false)).copied().unwrap_or_default();
            }
            let sorts = sorts.map(|[times, chance]| times / chance);
            let mut shares = Shares { doubt: self.doubt, sorts, seen: &seen, chances: &chances, known: HashMap::new() };
            kept.clear();
            costs.clear();
            for (slip, times) in &seen {
                let own = shares.of(slip);
                let less = wider(slip).map(|less| shares.of(&less));
                if *times < self.seen || less.is_some_and(|less| own < self.likelier * less) {
                    continue;
                }
                let cost = -own.ln();
                costs.insert(*slip, cost);
                kept.push((*slip, self.cost(own)));
            }
            if self.whole {
                let others = single().filter(|slip| !costs.contains_key(slip));
                kept.extend(
                    others
                        .map(|slip| (slip, self.cost(shares.of(&slip))))
                        .filter(|(_, cost)| u16::from(*cost) < OTHER.min(LESS)),
                );
            }
        }
        kept.sort_unstable();
        kept
    }

    /// What it costs that is made this often, in twelfths of a nat.
    fn cost(self, share: f32) -> u8 {
        ((self.any - share.ln()) * self.weight * NAT).round().clamp(1.0, 255.0) as u8
    }
}

/// How strongly a sort of slip goes by what it was taken to cost at first.
const DOUBT: f32 = 400.0;

/// How often each slip is made where it can be.
struct Shares<'s> {
    doubt: f32,
    sorts: [f32; SORTS.len()],
    seen: &'s HashMap<Slip, f32>,
    chances: &'s Chances,
    known: HashMap<Slip, f32>,
}

impl Shares<'_> {
    fn of(&mut self, slip: &Slip) -> f32 {
        if let Some(share) = self.known.get(slip) {
            return *share;
        }
        let without = match wider(slip) {
            Some(less) => self.of(&less),
            None => self.sorts[sort(&slip.typed[..len(&slip.typed)], &slip.meant[..len(&slip.meant)])],
        };
        let times = self.seen.get(slip).copied().unwrap_or_default();
        let chance = self.chances.get(&(slip.meant, slip.first, slip.last)).copied().unwrap_or_default();
        let share = (times + self.doubt * without) / (chance.max(times) + self.doubt);
        self.known.insert(*slip, share);
        share
    }
}

/// One as somebody would write it down.
pub fn say(slip: &Slip) -> String {
    let some =
        |all: &[u8; LONGEST]| all.iter().take_while(|&&one| one != 0).map(|&one| written(one)).collect::<String>();
    let (start, end) = (if slip.first { "^" } else { "" }, if slip.last { "$" } else { "" });
    format!("{start}{}{end}→{start}{}{end}", some(&slip.meant), some(&slip.typed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::letters::spell;

    fn pair(typed: &str, meant: &str) -> Pair {
        Pair { typed: spell(typed).unwrap(), meant: spell(meant).unwrap(), weight: 1.0 }
    }

    fn differ(typed: &str, meant: &str) -> Vec<(String, String)> {
        let pair = pair(typed, meant);
        let mut all: Vec<_> = aligned(&pair, &Costs::new())
            .into_iter()
            .map(|(t, m)| {
                (crate::letters::write(&pair.typed[t[0]..t[1]]), crate::letters::write(&pair.meant[m[0]..m[1]]))
            })
            .collect();
        all.reverse();
        all
    }

    #[test]
    fn two_words_differ_where_somebody_slipped() {
        let all =
            |some: &[(&str, &str)]| some.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect::<Vec<_>>();
        assert_eq!(differ("recieve", "receive"), all(&[("ie", "ei")]));
        assert_eq!(differ("occured", "occurred"), all(&[("", "r")]));
        assert_eq!(differ("definately", "definitely"), all(&[("a", "i")]));
        assert_eq!(differ("dont", "don't"), all(&[("", "'")]));
        assert_eq!(differ("lamp", "lamp"), all(&[]));
    }

    #[test]
    fn a_slip_that_is_made_often_costs_less() {
        let mut pairs = Vec::new();
        for (typed, meant) in [
            ("recieve", "receive"),
            ("decieve", "deceive"),
            ("beleive", "believe"),
            ("freind", "friend"),
            ("lsmp", "lamp"),
            ("lampe", "lamp"),
        ] {
            pairs.extend(std::iter::repeat_n(pair(typed, meant), if meant == "lamp" { 2 } else { 40 }));
        }
        let slips = Learner::default().learn(&pairs);
        let cost = |said: &str| slips.iter().find(|(slip, _)| say(slip) == said).map(|(_, cost)| *cost);
        assert!(cost("ei→ie").unwrap() + 12 < cost("a→s").unwrap());
        assert_eq!(cost("cei→cie"), None, "it is no likelier after a c, so nothing is kept about that");
    }

    #[test]
    fn keys_beside_each_other_are_near() {
        let near = |a: char, b: char| are_near(letter(a).unwrap(), letter(b).unwrap());
        assert!(near('a', 's') && near('g', 't') && near('n', 'h') && near('e', 'r'));
        assert!(!near('a', 'l') && !near('q', 'z') && !near('a', 'a'));
    }
}
