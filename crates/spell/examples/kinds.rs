//! Sorts words into kinds by what stands before and after them, so that `wings`, `coats` and `eyes` are one kind and
//! `folds` and `takes` another:
//!
//! ```sh
//! cargo run --release -p wackspell --example kinds
//! ```
//!
//! Every word moves to the kind where the kinds say the most about which one comes next, over and over, until hardly
//! any does. (Kneser and Ney, “Improved clustering techniques for class-based statistical language modelling”, 1993.)

use std::collections::HashMap;
use std::path::Path;

/// How many kinds there are, and how many words are sorted.
const KINDS: usize = 128;
const WORDS: usize = 40_000;
const ROUNDS: usize = 14;
/// How many of the commonest are moved one by one. When many move at once, they all run to the same place.
const ALONE: usize = 1_000;
const BATCH: usize = 48;

fn main() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/spelling");
    let read = |name: &str| std::fs::read_to_string(data.join(name)).unwrap();
    let seen = read("seen.tsv");
    // What isn't a word is a kind of its own.
    let mut words: Vec<&str> = vec![".", ",", "0", "@"];
    words.extend(seen.lines().take(WORDS).map(|line| line.split('\t').next().unwrap()));
    let ids: HashMap<&str, usize> = words.iter().enumerate().map(|(n, word)| (*word, n)).collect();
    let mut before: Vec<Vec<(u32, f64)>> = vec![Vec::new(); words.len()];
    let mut after = before.clone();
    for line in read("pairs.tsv").lines() {
        let mut row = line.split('\t');
        let (Some(a), Some(b)) = (ids.get(row.next().unwrap()), ids.get(row.next().unwrap())) else { continue };
        let count: f64 = row.next().unwrap().parse().unwrap();
        after[*a].push((*b as u32, count));
        before[*b].push((*a as u32, count));
    }
    let mut kind: Vec<usize> = (0..words.len()).map(|n| if n < 4 { n } else { 4 + n % (KINDS - 4) }).collect();
    let mut table = vec![0.0f64; KINDS * KINDS];
    let (mut left, mut right) = (vec![0.0f64; KINDS], vec![0.0f64; KINDS]);
    for (a, all) in after.iter().enumerate() {
        for (b, count) in all {
            table[kind[a] * KINDS + kind[*b as usize]] += count;
            left[kind[a]] += count;
            right[kind[*b as usize]] += count;
        }
    }
    let f = |x: f64| if x > 0.5 { x * x.ln() } else { 0.0 };
    let threads = std::thread::available_parallelism().map_or(4, |all| all.get().saturating_sub(2).max(1));
    for round in 0..ROUNDS {
        let mut moved = 0;
        let mut from = 4;
        while from < words.len() {
            let some: Vec<usize> = (from..(from + if from < ALONE { 1 } else { BATCH }).min(words.len())).collect();
            from += some.len();
            let look = |word: usize| -> (usize, [Vec<f64>; 2], f64) {
                let mut sides = [vec![0.0; KINDS], vec![0.0; KINDS]];
                let mut own = 0.0;
                for (side, all) in sides.iter_mut().zip([&before[word], &after[word]]) {
                    for (other, count) in all {
                        if *other as usize == word {
                            own = *count;
                        } else {
                            side[kind[*other as usize]] += count;
                        }
                    }
                }
                let totals = [0, 1].map(|n| sides[n].iter().sum::<f64>() + own);
                let near: [Vec<usize>; 2] = [0, 1].map(|n| (0..KINDS).filter(|k| sides[n][*k] > 0.0).collect());
                let now = kind[word];
                // How much it is worth to have it in this one, as if it was in none.
                let worth = |k: usize| {
                    let cell = |a: usize, b: usize| {
                        let mut there = table[a * KINDS + b];
                        if b == now {
                            there -= sides[0][a];
                        }
                        if a == now {
                            there -= sides[1][b];
                        }
                        if a == now && b == now {
                            there -= own;
                        }
                        there
                    };
                    let mut all = 0.0;
                    for &c in near[0].iter().filter(|c| **c != k) {
                        let there = cell(c, k);
                        all += f(there + sides[0][c]) - f(there);
                    }
                    for &c in near[1].iter().filter(|c| **c != k) {
                        let there = cell(k, c);
                        all += f(there + sides[1][c]) - f(there);
                    }
                    let there = cell(k, k);
                    all += f(there + sides[0][k] + sides[1][k] + own) - f(there);
                    let (l, r) =
                        if k == now { (left[k] - totals[1], right[k] - totals[0]) } else { (left[k], right[k]) };
                    all - (f(l + totals[1]) - f(l)) - (f(r + totals[0]) - f(r))
                };
                let best = (4..KINDS).map(|k| (worth(k), k)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
                (best, sides, own)
            };
            let look = &look;
            let found: Vec<(usize, usize)> = if some.len() == 1 {
                vec![(some[0], look(some[0]).0)]
            } else {
                std::thread::scope(|scope| {
                    let part = |words: &[usize]| {
                        let words = words.to_vec();
                        scope.spawn(move || words.into_iter().map(|word| (word, look(word).0)).collect::<Vec<_>>())
                    };
                    let parts: Vec<_> = some.chunks(some.len().div_ceil(threads)).map(part).collect();
                    parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
                })
            };
            for (word, to) in found {
                let now = kind[word];
                if now == to {
                    continue;
                }
                moved += 1;
                kind[word] = to;
                for (other, count) in &after[word] {
                    let other = *other as usize;
                    let was = if other == word { now } else { kind[other] };
                    table[now * KINDS + was] -= count;
                    table[to * KINDS + kind[other]] += count;
                    (left[now], left[to]) = (left[now] - count, left[to] + count);
                    right[was] -= count;
                    right[kind[other]] += count;
                }
                for (other, count) in before[word].iter().filter(|(other, _)| *other as usize != word) {
                    let other = kind[*other as usize];
                    table[other * KINDS + now] -= count;
                    table[other * KINDS + to] += count;
                    (right[now], right[to]) = (right[now] - count, right[to] + count);
                }
            }
        }
        let worth: f64 =
            table.iter().map(|x| f(*x)).sum::<f64>() - left.iter().chain(&right).map(|x| f(*x)).sum::<f64>();
        println!("round {}: {moved} words moved, {worth:.0}", round + 1);
        if moved < words.len() / 200 {
            break;
        }
    }
    let mut out = String::new();
    for (word, kind) in words.iter().zip(&kind).skip(4) {
        out += &format!("{word}\t{kind}\n");
    }
    std::fs::write(data.join("kinds.tsv"), out).unwrap();
    for k in 4..KINDS {
        let some: Vec<&str> = words.iter().zip(&kind).filter(|(_, one)| **one == k).map(|(word, _)| *word).collect();
        println!("{k} ({}): {}", some.len(), some.iter().take(14).copied().collect::<Vec<_>>().join(" "));
    }
}
