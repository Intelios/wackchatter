//! Learns which of two words belongs somewhere, for words that people take for each other:
//!
//! ```sh
//! cargo run --release -p wackspell --example mix
//! cargo run --release -p wackspell --example pack -- mixed
//! ```
//!
//! For every pair it looks at all places in the dialogues and stories where one of both stands, and learns from what
//! is around it which it is. How sure it has to be before it says that a word is wrong is set on texts that nothing
//! was learned from, so that hardly any word that is right gets marked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use wackspell::letters::spell;
use wackspell::mixed::{NEVER, Pair, STEP, features, pack};
use wackspell::near::{Beside, NUMBER, OTHER, PAUSE, STOP};
use wackspell::tree::Tree;

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/spelling")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(data().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn tokens(name: &str) -> Vec<u16> {
    let bytes = std::fs::read(data().join(name)).unwrap();
    bytes.as_chunks().0.iter().map(|two| u16::from_le_bytes(*two)).collect()
}

/// Everyday talk is one thing, and stories and roleplay another. What is learned has to hold in both.
const KINDS: [&str; 2] = ["talk", "fiction"];
/// How many places of each a word is looked at in, and how often each.
const PLACES: usize = 250_000;
const TIMES: usize = 2;
/// How many different things are kept about a pair, and how much each has to say at least. More about those that are
/// mixed up all the time.
const KEPT: usize = 3_000;
const KEPT_OFTEN: usize = 12_000;
const LEAST: f32 = 0.18;
/// How many missed words one mark on a word that is right is worth, for those that are mixed up all the time and for the
/// others, and how loudly it has to be said at least.
const WORSE: [f64; 2] = [1.0, 2.0];
const LOUD: f32 = 2.5;
/// It has to find so many of them, or nothing is said about that word.
const WORTH: f64 = 0.1;
/// What is mixed up all the time, and what everybody mixes up. About those it may be said so much less loudly than all of
/// this comes to, because the texts it is set on have hardly a slip in them, and somebody in a hurry makes far more.
const OFTEN: f64 = 0.01;
const ALWAYS: f64 = 0.02;
const HURRY: f32 = 1.0;
/// What is said that loudly about a few that are right could be said a bit louder about others that weren't seen. Less
/// care is taken with those that are mixed up all the time.
const BEYOND: f32 = 0.7;
const BEYOND_OFTEN: f32 = 0.35;

/// A word that is known by its number.
struct Known {
    word: String,
    letters: Vec<u8>,
}

/// What came of a pair.
struct Done {
    pair: Pair,
    /// What speaks for which.
    kept: Vec<(u64, u8)>,
    say: String,
    /// How many marks on words that are right there would be in each kind of text, on the first word and on the second.
    false_marks: [[f64; 2]; 2],
}

/// What is learned about a pair: how much everything that can stand around it speaks for the second word.
/// (Follow the regularised leader, by McMahan and others, 2013.)
#[derive(Default)]
struct Learned {
    all: HashMap<u64, [f32; 2]>,
}

const RATE: f32 = 0.12;
const SMOOTH: f32 = 1.0;
const SPARSE: f32 = 3.0;
const SMALL: f32 = 1.5;

fn weight([z, n]: [f32; 2]) -> f32 {
    if z.abs() <= SPARSE { 0.0 } else { (z.signum() * SPARSE - z) / ((SMOOTH + n.sqrt()) / RATE + SMALL) }
}

impl Learned {
    fn says(&self, keys: &[u64]) -> f32 {
        keys.iter().filter_map(|key| self.all.get(key)).map(|one| weight(*one)).sum()
    }

    fn learns(&mut self, keys: &[u64], second: bool) {
        let share = 1.0 / (1.0 + (-self.says(keys)).exp());
        let wrong = share - f32::from(u8::from(second));
        for key in keys {
            let one = self.all.entry(*key).or_default();
            let step = ((one[1] + wrong * wrong).sqrt() - one[1].sqrt()) / RATE;
            *one = [one[0] + wrong - step * weight(*one), one[1] + wrong * wrong];
        }
    }
}

fn main() {
    let tree = std::fs::read(data().join("tree.part")).unwrap();
    let tree = Tree::read(&tree);
    let seen = read("seen.tsv");
    let mut known: Vec<Known> = (0..5).map(|_| Known { word: String::new(), letters: Vec::new() }).collect();
    known.extend(seen.lines().take(65_000).map(|line| {
        let word = line.split('\t').next().unwrap().to_owned();
        Known { letters: spell(&word).unwrap_or_default(), word }
    }));
    let numbers: HashMap<&[u8], u16> =
        known.iter().enumerate().skip(5).map(|(n, one)| (&one.letters[..], n as u16)).collect();
    let sides: Vec<Beside> = known
        .iter()
        .enumerate()
        .map(|(n, one)| match n {
            0 => STOP,
            1 => PAUSE,
            2 => NUMBER,
            _ => tree.find(&one.letters).map_or(OTHER, |entry| Beside::word(&one.letters, entry)),
        })
        .collect();

    // How often the first is written instead of the second, and the other way round.
    let mut pairs: Vec<([u16; 2], [f64; 2])> = Vec::new();
    let mut there: HashMap<[u16; 2], usize> = HashMap::new();
    let mut add = |from: u16, to: u16, often: f64| {
        let both = [from.min(to), from.max(to)];
        let at = *there.entry(both).or_insert_with(|| {
            pairs.push((both, [0.0; 2]));
            pairs.len() - 1
        });
        let rate = &mut pairs[at].1[usize::from(from > to)];
        *rate = rate.max(often);
    };
    let by_hand = std::fs::read_to_string(data().join("../../tools/spelling/mixed.txt")).unwrap();
    let mut often = 0.0;
    for line in by_hand.lines().filter(|line| !line.starts_with('#')) {
        if let Some((number, _)) = line.split_once(" #") {
            often = number.parse::<f64>().unwrap() / 1000.0;
            continue;
        }
        let words = line.split_whitespace().filter(|word| *word != ">");
        let words: Vec<u16> = words.filter_map(|word| numbers.get(&spell(word)?[..]).copied()).collect();
        for (n, one) in words.iter().enumerate() {
            for other in words[n + 1..].iter().filter(|other| *other != one) {
                add(*one, *other, often);
                if !line.contains('>') {
                    add(*other, *one, often);
                }
            }
        }
    }
    // Where they all are.
    let mut wanted = vec![false; 1 << 16];
    pairs.iter().flat_map(|pair| pair.0).for_each(|one| wanted[usize::from(one)] = true);
    let places = |tokens: &[u16]| -> HashMap<u16, Vec<u32>> {
        let mut all: HashMap<u16, Vec<u32>> = HashMap::new();
        for (at, one) in tokens.iter().enumerate().filter(|(_, one)| wanted[usize::from(**one)]) {
            all.entry(*one).or_default().push(at as u32);
        }
        all
    };
    let learn = KINDS.map(|kind| tokens(&format!("{kind}.bin")));
    let test = KINDS.map(|kind| tokens(&format!("{kind}-test.bin")));
    let (learn_at, test_at) = (learn.each_ref().map(|one| places(one)), test.each_ref().map(|one| places(one)));
    println!(
        "{:?} words to learn from and {:?} to test on",
        learn.each_ref().map(Vec::len),
        test.each_ref().map(Vec::len)
    );

    let around = |tokens: &[u16], at: u32, id: u16| {
        let at = at as usize;
        let side = |n: Option<usize>| n.and_then(|n| tokens.get(n)).map_or(sides[0], |one| sides[usize::from(*one)]);
        let before = [1, 2, 3, 4].map(|n| side(at.checked_sub(n)));
        let after = [1, 2, 3, 4].map(|n| side(Some(at + n)));
        features(id, before, after)
    };
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |all| all.get().saturating_sub(2).max(1));
    let none = Vec::new();
    let mut done: Vec<Done> = std::thread::scope(|scope| {
        let work = || {
            let mut done = Vec::new();
            loop {
                let id = next.fetch_add(1, Ordering::Relaxed);
                let Some(&([a, b], often)) = pairs.get(id) else { return done };
                // As many of each as there are, spread over all of the texts.
                let mut mixed: Vec<(u8, u32, bool)> = Vec::new();
                let mut taken = [[0.0f32; 2]; 2];
                for (kind, places) in learn_at.iter().enumerate() {
                    for (n, one) in [a, b].into_iter().enumerate() {
                        let at = places.get(&one).unwrap_or(&none);
                        let some = at.iter().step_by(at.len() / PLACES + 1).map(|at| (kind as u8, *at, n == 1));
                        taken[n] = [taken[n][0] + at.len() as f32, taken[n][1] + some.len() as f32];
                        mixed.extend(some);
                    }
                }
                mixed.sort_unstable_by_key(|(kind, at, _)| (at ^ u32::from(*kind) << 30).wrapping_mul(0x9e37_79b1));
                let mut learned = Learned::default();
                for _ in 0..TIMES {
                    for (kind, at, second) in &mixed {
                        learned.learns(&around(&learn[usize::from(*kind)], *at, id as u16), *second);
                    }
                }
                // Taking only some of the commoner one made it look rarer than it is.
                let [first, second] = taken.map(|[all, some]| (all / some.max(1.0)).max(1.0).ln());
                let rarer = second - first;
                let mut kept: Vec<(u64, f32, f32)> = learned
                    .all
                    .iter()
                    .map(|(key, one)| (*key, weight(*one), one[1]))
                    .filter(|(_, weight, _)| weight.abs() >= LEAST)
                    .collect();
                kept.sort_by(|a, b| (b.1.abs() * b.2.sqrt()).total_cmp(&(a.1.abs() * a.2.sqrt())).then(a.0.cmp(&b.0)));
                kept.truncate(if often[0].max(often[1]) >= 0.02 { KEPT_OFTEN } else { KEPT });
                let kept: Vec<(u64, u8)> = kept
                    .into_iter()
                    .map(|(key, weight, _)| (key, ((weight / STEP).round() + 16.0).clamp(0.0, 31.0) as u8))
                    .collect();
                let small: HashMap<u64, u8> = kept.iter().copied().collect();
                let says = |tokens: &[u16], at: u32| -> f32 {
                    let keys = around(tokens, at, id as u16);
                    rarer
                        + keys
                            .iter()
                            .filter_map(|key| small.get(key))
                            .map(|one| (f32::from(*one) - 16.0) * STEP)
                            .sum::<f32>()
                };
                // How sure it has to be in the kind of text where it has to be the surest.
                let mut least = [LOUD; 2];
                let mut tested = Vec::new();
                for kind in 0..KINDS.len() {
                    let said: [Vec<f32>; 2] = [a, b].map(|one| {
                        let at = test_at[kind].get(&one).unwrap_or(&none);
                        at.iter().step_by(at.len() / 60_000 + 1).map(|at| says(&test[kind], *at)).collect()
                    });
                    let count = [a, b].map(|one| test_at[kind].get(&one).map_or(0, Vec::len) as f64);
                    for from in 0..2 {
                        let sign = if from == 0 { 1.0 } else { -1.0 };
                        let mut right: Vec<f32> = said[from].iter().map(|one| one * sign).collect();
                        right.sort_by(|a, b| b.total_cmp(a));
                        let wrong = &said[1 - from];
                        // The best place to stop: one more false mark isn't worth the few that are found for it.
                        let each = count[from] / right.len().max(1) as f64;
                        let often = often[from];
                        let beyond = if often >= ALWAYS { BEYOND_OFTEN } else { BEYOND };
                        let worse = WORSE[usize::from(often < OFTEN)];
                        let worth = |loud: f32| {
                            let missed = wrong.iter().filter(|one| **one * sign < loud).count() as f64
                                / wrong.len().max(1) as f64;
                            let falsely: f64 = right
                                .iter()
                                .take(3000)
                                .map(|one| f64::from(((one - loud) / beyond).exp().min(1.0)))
                                .sum();
                            missed * count[1 - from].max(20.0) * often + worse * falsely * each
                        };
                        let steps = (0..60).map(|n| LOUD + n as f32 * 0.25);
                        let best = steps.map(|loud| (loud, worth(loud))).min_by(|a, b| a.1.total_cmp(&b.1));
                        least[from] = least[from].max(best.map_or(LOUD, |best| best.0));
                    }
                    tested.push((said, count));
                }
                // What finds hardly any of them had better say nothing at all.
                for from in 0..2 {
                    least[from] -= if often[from] >= ALWAYS { HURRY } else { 0.0 };
                    let sign = if from == 0 { 1.0 } else { -1.0 };
                    let wrong = || tested.iter().flat_map(|(said, _)| &said[1 - from]);
                    let found = wrong().filter(|one| **one * sign >= least[from]).count() as f64;
                    if often[from] == 0.0 || found < WORTH * wrong().count() as f64 {
                        least[from] = NEVER;
                    }
                }
                if least == [NEVER; 2] {
                    continue;
                }
                let mut found = [0.0; 2];
                let mut false_marks = [[0.0; 2]; 2];
                for (kind, (said, count)) in tested.iter().enumerate() {
                    for from in 0..2 {
                        let sign = if from == 0 { 1.0 } else { -1.0 };
                        let share = |all: &[f32]| {
                            all.iter().filter(|one| **one * sign >= least[from]).count() as f64
                                / all.len().max(1) as f64
                        };
                        false_marks[kind][from] = share(&said[from]) * count[from];
                        found[from] += share(&said[1 - from]) * count[1 - from]
                            / (tested[0].1[1 - from] + tested[1].1[1 - from]).max(1.0);
                    }
                }
                let count = [0, 1].map(|n| tested[0].1[n] + tested[1].1[n]);
                let [one, other] = [a, b].map(|one| &known[usize::from(one)]);
                let say = format!(
                    "{}→{} finds {:.0}% ({:.0} false of {}), {}→{} finds {:.0}% ({:.0} false of {}), {} kept",
                    one.word,
                    other.word,
                    100.0 * found[0],
                    false_marks[0][0] + false_marks[1][0],
                    count[0],
                    other.word,
                    one.word,
                    100.0 * found[1],
                    false_marks[0][1] + false_marks[1][1],
                    count[1],
                    kept.len(),
                );
                let pair =
                    Pair { id: id as u16, words: [one.letters.clone(), other.letters.clone()], bias: rarer, least };
                done.push(Done { pair, kept, say, false_marks });
            }
        };
        let all: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        all.into_iter().flat_map(|one| one.join().unwrap()).collect()
    });
    done.sort_by_key(|one| one.pair.id);
    for kind in 0..KINDS.len() {
        let falsely: f64 = done.iter().flat_map(|one| one.false_marks[kind]).sum();
        println!("{}: {falsely:.0} false marks, 1 in {:.0}", KINDS[kind], test[kind].len() as f64 / falsely);
    }
    std::fs::write(data().join("mixed.txt"), done.iter().map(|one| format!("{}\n", one.say)).collect::<String>())
        .unwrap();
    let says: Vec<_> = done.iter().flat_map(|one| one.kept.iter().copied()).collect();
    let bytes = pack(&done.iter().map(|one| one.pair.clone()).collect::<Vec<_>>(), &says);
    println!("{} pairs, {} kB", done.len(), bytes.len() / 1000);
    std::fs::write(data().join("mixed.part"), bytes).unwrap();
}
