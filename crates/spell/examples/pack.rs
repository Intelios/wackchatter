//! Packs everything the speller knows into `words/en.words`, from what `tools/spelling` and the other examples put into
//! `data/spelling` (`bun tools/spelling/run.ts` does all of it in order):
//!
//! ```sh
//! cargo run --release -p wackspell --example pack            # slips, words, and what goes together
//! cargo run --release -p wackspell --example pack -- near    # one of slips, words and near, and the rest as it is
//! ```
//!
//! The first time, nobody can tell yet which of the slips are none, because there are no words. So it takes two.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use wackspell::learn::{Learner, Pair, say};
use wackspell::letters::{spell, write};
use wackspell::near::{Beside, KINDS, NUMBER, Near, OTHER, PAUSE, STOP, key, stored};
use wackspell::slips::{NAT, Slips, meant};
use wackspell::tree::{Entry, Tree};
use wackspell::words::{AMERICAN, BRITISH, CAPITAL, CAPITALS, DOUBTFUL, DOUBTFUL_SMALL, NAME, PARTS, SHY, Words};
use wackspell::{Kind, Own, Speller};

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/spelling")
}

/// Where a part of the whole is kept.
fn part(name: &str) -> PathBuf {
    data().join(format!("{name}.part"))
}

/// What was written down by hand.
fn by_hand(name: &str) -> String {
    std::fs::read_to_string(data().join("../../tools/spelling").join(name))
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn read(name: &str) -> String {
    std::fs::read_to_string(data().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn rows(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines().map(|line| line.trim_start_matches('\u{feff}').split(['\t']).collect())
}

/// A word as somebody wrote it, and what is known of it.
#[derive(Clone, Debug, Default)]
struct Word {
    marks: u8,
    /// How far down the list of common words it is. The word lists don't have those above 90.
    size: u8,
    by_hand: bool,
    /// The lists have it with a capital, too.
    both: bool,
    fiction: f64,
    talk: f64,
    web: f64,
    /// How often of all times it is written small, and what it costs more because of that.
    small: f64,
}

/// Runs this on all of them, on most of the processors.
fn spread<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(4, |all| all.get().saturating_sub(2).max(1));
    let work = &work;
    std::thread::scope(|scope| {
        let part = |some| scope.spawn(move || Vec::from_iter(<[T]>::iter(some).map(work)));
        let parts: Vec<_> = all.chunks(all.len().div_ceil(threads).max(1)).map(part).collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    })
}

/// How rare a word is, in twelfths of a nat.
fn cost(share: f64) -> u8 {
    (-share.ln() * f64::from(NAT)).round().clamp(1.0, 250.0) as u8
}

fn words(slips: &[u8]) -> [Vec<u8>; 2] {
    let mut all: HashMap<Vec<u8>, Word> = HashMap::new();
    let mut twins = Vec::new();
    let text = read("words.tsv");
    for row in rows(&text) {
        let [written, size, _, marks, twin] = row[..] else { continue };
        let Some(letters) = spell(written.trim_end_matches('.')) else { continue };
        if !twin.is_empty() && twin.to_lowercase() == twin {
            twins.extend(spell(twin).map(|twin| (letters.clone(), twin)));
        }
        let mut bits = 0;
        for (mark, bit) in [('a', AMERICAN), ('b', BRITISH), ('!', SHY)] {
            if marks.contains(mark) {
                bits |= bit;
            }
        }
        let large = written.chars().filter(|c| c.is_uppercase()).count();
        if large > 1 && large == written.chars().filter(|c| c.is_alphabetic()).count() {
            bits |= CAPITALS;
        } else if written.starts_with(char::is_uppercase) {
            bits |= CAPITAL;
        }
        let size = size.parse().unwrap_or(99);
        match all.get_mut(&letters) {
            // The same word written small is the one that counts.
            Some(word) => {
                let capitals = CAPITAL | CAPITALS;
                word.both |= (word.marks ^ bits) & capitals != 0;
                let small = (word.marks & bits & capitals)
                    | if word.marks & bits & capitals == 0 { 0 } else { word.marks & capitals };
                word.marks = (word.marks | bits) & !capitals | small;
                word.size = word.size.min(size);
            }
            None => _ = all.insert(letters, Word { marks: bits, size, ..Word::default() }),
        }
    }
    // Words that no list has, chosen by hand.
    let more = by_hand("more.txt");
    for written in more.lines().filter(|line| !line.starts_with('#')).flat_map(str::split_whitespace) {
        let marks = if written.starts_with(char::is_uppercase) { CAPITAL } else { 0 };
        let Some(letters) = spell(written) else { continue };
        let word = all.entry(letters).or_insert(Word { marks, size: 60, ..Word::default() });
        word.size = word.size.min(60);
        word.by_hand = true;
        if marks == 0 {
            word.marks &= !(CAPITAL | CAPITALS);
        }
    }

    // How often each is written.
    let text = read("from/fiction.tsv");
    let mut fiction: HashMap<Vec<u8>, [f64; 2]> = HashMap::new();
    let mut total = [0.0f64; 3];
    for row in rows(&text) {
        let count: f64 = row[1].parse().unwrap_or(0.0);
        total[0] += count;
        if let Some(letters) = spell(row[0]) {
            let seen = fiction.entry(letters).or_default();
            seen[usize::from(row[0].starts_with(char::is_uppercase))] += count;
        }
    }
    let text = read("seen.tsv");
    let mut talk: HashMap<Vec<u8>, [f64; 2]> = HashMap::new();
    for row in rows(&text) {
        let [count, large] = [1, 2].map(|n| row[n].parse::<f64>().unwrap_or(0.0));
        total[1] += count;
        talk.extend(spell(row[0]).map(|letters| (letters, [count, large])));
    }
    let text = read("from/symspell.txt");
    let mut web: HashMap<Vec<u8>, f64> = HashMap::new();
    for line in text.lines() {
        let Some((word, count)) = line.trim_start_matches('\u{feff}').split_once(' ') else { continue };
        let count: f64 = count.parse().unwrap_or(0.0);
        total[2] += count;
        web.extend(spell(word).map(|letters| (letters, count)));
    }
    // Names from books and from the dialogues, where hundreds of people have one that no list has.
    let mut names = 0;
    let mut with_name = |letters: &Vec<u8>| {
        if letters.len() >= 3 && !letters.contains(&wackspell::letters::APOSTROPHE) && !all.contains_key(letters) {
            all.insert(letters.clone(), Word { marks: CAPITAL, size: 90, ..Word::default() });
            names += 1;
        }
    };
    for (letters, [small, large]) in &fiction {
        if *large >= 60_000.0 && *large > 9.0 * small && talk.contains_key(letters) {
            with_name(letters);
        }
    }
    for (letters, [seen, large]) in &talk {
        if *seen >= 3.0 && *large > 0.95 * seen {
            with_name(letters);
        }
    }
    println!("{names} names that no list has");

    let mut list: Vec<(Vec<u8>, Word)> = Vec::new();
    for (letters, mut word) in all {
        let books = fiction.get(&letters).copied().unwrap_or_default();
        let [seen, large] = talk.get(&letters).copied().unwrap_or_default();
        if word.both && large > 0.8 * seen && books[1] > 0.8 * (books[0] + books[1]) {
            word.marks |= NAME;
        }
        // The books are counted with n't as a word of its own.
        let contraction = letters.contains(&wackspell::letters::APOSTROPHE);
        word.fiction = if contraction { seen / total[1] } else { (books[0] + books[1]) / total[0] };
        word.talk = seen / total[1];
        word.web = web.get(&letters).copied().unwrap_or_default() / total[2];
        if contraction {
            word.web = word.talk;
        }
        // Books and dialogues count the same, if there is enough of it in them.
        let part = |small: f64, all: f64, enough: f64| (small + 0.5 * enough) / (all + enough);
        word.small = 0.5 * (part(books[0], books[0] + books[1], 200.0) + part(seen - large, seen, 2.0));
        // The rarest are only there if books really use them, and don't only have people who are called that.
        let named = word.marks & CAPITAL != 0;
        let (in_books, in_talk) = if named { (books[0] + books[1], seen) } else { (books[0], seen - large) };
        if word.size >= 80 && in_books < 3000.0 && in_talk < 20.0 {
            continue;
        }
        list.push((letters, word));
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    let share = |word: &Word| 0.45 * word.fiction + 0.35 * word.talk + 0.2 * word.web;
    let whole: f64 = list.iter().map(|(_, word)| share(word)).sum();
    let kind = kinds();
    let mut entries: Vec<(Vec<u8>, Entry)> = list
        .iter()
        .map(|(letters, word)| {
            (
                letters.clone(),
                Entry { cost: cost(share(word) / whole + 6e-10), marks: word.marks, kind: kind(letters, word.marks) },
            )
        })
        .collect();

    // Which words are more likely another one with a slip in it.
    let tree: Tree = entries.iter().cloned().collect();
    let costs = Slips::new(slips);
    let list: HashMap<&[u8], &Word> = list.iter().map(|(letters, word)| (&letters[..], word)).collect();
    let doubt = by_hand("doubt.txt");
    let doubt: HashSet<Vec<u8>> =
        doubt.lines().filter(|line| !line.starts_with('#')).flat_map(str::split_whitespace).filter_map(spell).collect();
    let doubts = spread(&entries, |(letters, entry)| {
        let word = list[&letters[..]];
        if doubt.contains(letters) {
            return (DOUBTFUL | DOUBTFUL_SMALL, 200, write(letters));
        }
        if entry.cost < 110 || letters.len() < 2 || word.by_hand || entry.marks & BRITISH != 0 {
            return (0, entry.cost, String::new());
        }
        // The books have slips in them, too. What a machine wrote hardly has.
        let clean = cost((word.talk * 4.0 + 2e-9).min(share(word) / whole + 6e-10));
        let own = u32::from(clean);
        let slipped = SLIPPED[usize::from(word.size > USUAL)];
        let small =
            (-word.small.ln() * f64::from(NAT)).max(if entry.marks & CAPITAL != 0 { SMALL } else { 0.0 }) as u32;
        let other =
            meant(&[&tree], costs, letters, (own + small).saturating_sub(slipped + 1)).into_iter().find(|found| {
                found.letters != *letters && found.entry.marks & SHY == 0 && !same_word(&found.letters, letters)
            });
        let Some(other) = other else { return (0, entry.cost, String::new()) };
        let mut marks = 0;
        if own > other.cost + slipped {
            marks |= DOUBTFUL;
        }
        if own + small > other.cost + slipped {
            marks |= DOUBTFUL_SMALL;
        }
        (marks, clean, format!("{}>{} {}", write(letters), write(&other.letters), own - other.cost))
    });
    let mut say: Vec<(u8, &str)> = Vec::new();
    for ((_, entry), (marks, clean, what)) in entries.iter_mut().zip(&doubts) {
        if marks & DOUBTFUL != 0 {
            say.push((entry.cost, what));
        }
        (entry.marks, entry.cost) = (entry.marks | marks, *clean);
    }
    say.sort_unstable();
    println!(
        "{} words that are more likely slips, {} names if they are small",
        say.len(),
        doubts.iter().filter(|one| one.0 & DOUBTFUL_SMALL != 0).count()
    );
    std::fs::write(
        data().join("doubtful.txt"),
        say.iter().map(|(cost, what)| format!("{cost} {what}\n")).collect::<String>(),
    )
    .unwrap();
    println!("{} words", entries.len());
    [Tree::pack(&entries), Words::pack_twins(&twins)]
}

/// How people slip.
fn slips() -> Vec<u8> {
    let mut pairs = pairs();
    let learn = |pairs: &[(Pair, bool)]| {
        let pairs: Vec<Pair> = pairs.iter().map(|one| one.0.clone()).collect();
        Learner { whole: true, ..Learner::default() }.learn(&pairs)
    };
    let mut slips = learn(&pairs);
    if let Ok(tree) = std::fs::read(part("tree")) {
        pairs = without_edits(pairs, &Tree::read(&tree), &Slips::pack(&mut slips));
        slips = learn(&pairs);
    }
    println!("{} slips learned from {} words", slips.len(), pairs.len());
    let mut cheap: Vec<_> = slips.clone();
    cheap.sort_by_key(|(_, cost)| *cost);
    println!(
        "  {}",
        cheap
            .iter()
            .step_by(cheap.len() / 60 + 1)
            .map(|(slip, cost)| format!("{} {cost}", say(slip)))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Slips::pack(&mut slips)
}

/// How much likelier another word is than the one it was changed to, before that was no slip.
const EDITED: u32 = 12;

/// People change words for many reasons, and not only because there was a slip in them. Whoever made “actual” of
/// “actualy” would teach that a y comes out of nowhere. So nothing is learned where another word is both commoner and
/// nearer, nor where the first one was right already. Where the lists only have slips, all of them stay.
fn without_edits(pairs: Vec<(Pair, bool)>, tree: &Tree, slips: &[u8]) -> Vec<(Pair, bool)> {
    let fine = spread(&pairs, |(pair, edited)| {
        if !edited {
            return true;
        }
        if tree.find(&pair.typed).is_some_and(|entry| entry.marks & (DOUBTFUL | DOUBTFUL_SMALL) == 0) {
            return false;
        }
        let found = meant(&[tree], Slips::new(slips), &pair.typed, 260);
        let this = found.iter().find(|one| one.letters == pair.meant);
        let (cost, way) = this.map_or((u32::MAX, u32::MAX), |one| (one.cost, one.slips.into()));
        let nearer = |cost_: u32, way_: u32| cost_ + EDITED < cost && way_ + EDITED / 2 < way;
        !found.iter().any(|one| one.letters != pair.typed && nearer(one.cost, one.slips.into()))
    });
    let all = pairs.len();
    let left: Vec<_> = pairs.into_iter().zip(fine).filter_map(|(pair, fine)| fine.then_some(pair)).collect();
    println!("{} of {all} were no slips", all - left.len());
    left
}

/// What people mean where the letters alone don't tell. Those that the speller would get right by itself are in it, too,
/// because what stands around them could still mislead it.
fn known(speller: &Speller) -> Vec<u8> {
    let nobody = Own::default();
    let lists = [by_hand("known.tsv"), by_hand("everyday.tsv")];
    let mut known: BTreeMap<Vec<Vec<u8>>, Vec<Vec<u8>>> = BTreeMap::new();
    let mut right = 0;
    for (typed, meant) in lists.iter().flat_map(|list| list.lines()).filter_map(|line| line.split_once('\t')) {
        // Two that are never right together are both right by themselves.
        if !typed.contains(' ') && !speller.check(typed, &nobody).iter().any(|mark| mark.kind == Kind::Misspelled) {
            println!("  {typed} is let be");
            continue;
        }
        right += usize::from(speller.guess(typed, &nobody).first().is_some_and(|guess| speller.is_same(guess, meant)));
        let letters = |some: &str| some.split(' ').map(spell).collect::<Option<Vec<_>>>();
        if let (Some(typed), Some(meant)) = (letters(typed), letters(meant)) {
            known.entry(typed).or_insert(meant);
        }
    }
    println!("{} known by heart, {right} of them needlessly", known.len());
    Words::pack_known(&known.into_iter().map(<[_; 2]>::from).collect::<Vec<_>>())
}

/// Forms of one word don't make each other doubtful, and neither do two ways to spell it.
fn same_word(one: &[u8], other: &[u8]) -> bool {
    let [short, long] = if one.len() < other.len() { [one, other] } else { [other, one] };
    let (short, long) = (write(short), write(long));
    long.strip_prefix(&*short)
        .is_some_and(|rest| ["s", "es", "d", "ed", "r", "er", "ly", "'s", "y", "n", "ing"].contains(&rest))
}

/// Which words each behaves like. One that wasn't sorted is taken for one that ends the same way.
fn kinds() -> impl Fn(&[u8], u8) -> u8 {
    let mut known: HashMap<Vec<u8>, u8> = HashMap::new();
    let mut endings: HashMap<Vec<u8>, HashMap<u8, u32>> = HashMap::new();
    for (n, line) in read("kinds.tsv").lines().enumerate() {
        let (word, kind) = line.split_once('\t').unwrap();
        let (Some(letters), Ok(kind)) = (spell(word), kind.parse::<u8>()) else { continue };
        // The commonest ones are like no others.
        for size in (1..=4).filter(|size| n > 1500 && letters.len() > size + 1) {
            *endings.entry(letters[letters.len() - size..].to_vec()).or_default().entry(kind).or_default() += 1;
        }
        known.insert(letters, kind);
    }
    let names = known[&spell("alex").unwrap()];
    let endings: HashMap<Vec<u8>, u8> = endings
        .into_iter()
        .filter(|(_, kinds)| kinds.values().sum::<u32>() >= 4)
        .map(|(ending, kinds)| {
            (
                ending,
                kinds
                    .into_iter()
                    .filter(|(kind, _)| *kind != names)
                    .max_by_key(|(kind, count)| (*count, *kind))
                    .map_or(names, |one| one.0),
            )
        })
        .collect();
    move |letters, marks| {
        let ending =
            || (1..=4.min(letters.len())).rev().find_map(|size| endings.get(&letters[letters.len() - size..]).copied());
        let name = (marks & CAPITAL != 0).then_some(names);
        known.get(letters).copied().or(name).or_else(ending).unwrap_or(names)
    }
}

/// Words people really got wrong, without those that are only tested on, and whether they may have changed them for
/// another reason.
fn pairs() -> Vec<(Pair, bool)> {
    let tested: HashSet<String> =
        by_hand("everyday.tsv").lines().filter_map(|line| Some(line.split_once('\t')?.0.to_owned())).collect();
    let mut all: BTreeMap<(String, String), (f32, bool)> = BTreeMap::new();
    let text = read("github.tsv");
    let mut times: HashMap<(&str, &str), u32> = HashMap::new();
    for row in rows(&text) {
        *times.entry((row[0], row[1])).or_default() += 1;
    }
    for ((typed, meant), times) in times.into_iter().filter(|((_, meant), _)| !held_back(meant)) {
        all.insert((typed.to_owned(), meant.to_owned()), (0.3 * (1.0 + (times as f32).ln()), true));
    }
    let mut meant = String::new();
    for line in read("from/wikipedia.dat").lines() {
        match line.strip_prefix('$') {
            Some(word) => meant = word.to_lowercase(),
            None if !held_back(&meant) => _ = all.insert((line.to_lowercase(), meant.clone()), (2.0, false)),
            None => {}
        }
    }
    for (typed, meant) in by_hand("slips.tsv").lines().filter_map(|line| line.split_once('\t')) {
        let one = all.entry((typed.to_owned(), meant.to_lowercase())).or_default();
        *one = (one.0 + 3.0, false);
    }
    let mut out = String::new();
    let mut pairs = Vec::new();
    for ((typed, meant), (weight, edited)) in all {
        if tested.contains(&typed) || typed == meant {
            continue;
        }
        let (Some(from), Some(to)) = (spell(&typed), spell(&meant)) else { continue };
        out.push_str(&format!("{typed}\t{meant}\t{weight}\n"));
        pairs.push((Pair { typed: from, meant: to, weight }, edited));
    }
    std::fs::write(data().join("learned.tsv"), out).unwrap();
    pairs
}

/// A fifth of the words is only tested on.
fn held_back(meant: &str) -> bool {
    meant.bytes().fold(7u32, |all, one| all.wrapping_mul(31).wrapping_add(one.into())) % 5 == 0
}

fn near(tree: &Tree) -> Vec<u8> {
    let of = |word: &str| -> Option<Beside> {
        match word {
            "." => Some(STOP),
            "," => Some(PAUSE),
            "0" => Some(NUMBER),
            "@" => Some(OTHER),
            _ => {
                let letters = spell(word)?;
                Some(Beside::word(&letters, tree.find(&letters)?))
            }
        }
    };
    let text = read("pairs.tsv");
    let mut left: HashMap<&str, f64> = HashMap::new();
    let mut right: HashMap<&str, f64> = HashMap::new();
    let mut kinds = vec![0.0f64; KINDS * KINDS];
    let mut all = 0.0;
    let rows: Vec<(&str, &str, f64)> = rows(&text).map(|row| (row[0], row[1], row[2].parse().unwrap_or(0.0))).collect();
    for (a, b, count) in &rows {
        *left.entry(a).or_default() += count;
        *right.entry(b).or_default() += count;
        all += count;
        if let (Some(one), Some(next)) = (of(a), of(b)) {
            kinds[usize::from(one.kind) * KINDS + usize::from(next.kind)] += count;
        }
    }
    let first: Vec<f64> = (0..KINDS).map(|k| kinds[k * KINDS..][..KINDS].iter().sum()).collect();
    let second: Vec<f64> = (0..KINDS).map(|k| (0..KINDS).map(|j| kinds[j * KINDS + k]).sum()).collect();
    let whole: f64 = first.iter().sum();
    let together = |count: f64, a: f64, b: f64, all: f64| ((count + 0.5) * all / (a * b + 1.0)).ln() * f64::from(NAT);
    let kinds: Vec<i8> = (0..KINDS * KINDS)
        .map(|n| together(kinds[n], first[n / KINDS], second[n % KINDS], whole).round().clamp(-100.0, 100.0) as i8)
        .collect();
    let bytes = Near::pack(&kinds, &[]);
    let by_kind = Near::read(&bytes);
    let mut kept: Vec<(f64, u64, u8)> = Vec::new();
    for (a, b, count) in &rows {
        let (Some(one), Some(next)) = (of(a), of(b)) else { continue };
        let together = (count * all / (left[a] * right[b])).ln() * f64::from(NAT);
        // What is worth knowing is what their kinds and costs don't tell already.
        let worth = count.ln() * (together - f64::from(by_kind.unseen(one, next))).abs();
        kept.push((worth, key(0, &[one.word, next.word]), stored(together as f32)));
    }
    kept.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("{} pairs of {}", kept.len().min(PAIRS), rows.len());
    kept.truncate(PAIRS);
    Near::pack(&kinds, &kept.into_iter().map(|(_, key, value)| (key, value)).collect::<Vec<_>>())
}

/// How much rarer a word has to be than another with a slip in it, before it is taken for that. Most words are right.
const SLIPPED: [u32; 2] = [84, 56];
/// Up to here a list has what most dictionaries have.
const USUAL: u8 = 60;
/// How much rarer a name is at least when it is written small.
const SMALL: f64 = 60.0;
/// How many pairs there is room for.
const PAIRS: usize = 1_200_000;

fn main() {
    let wants: Vec<String> = std::env::args().skip(1).collect();
    let wants = |part: &str| wants.is_empty() || wants.iter().any(|one| one == part);
    let to = Path::new(env!("CARGO_MANIFEST_DIR")).join("words/en.words");
    if wants("slips") {
        std::fs::write(part("slips"), slips()).unwrap();
    }
    if wants("words") {
        for (name, bytes) in ["tree", "twins"].into_iter().zip(words(&std::fs::read(part("slips")).unwrap())) {
            std::fs::write(part(name), bytes).unwrap();
        }
    }
    if wants("near") {
        let tree = std::fs::read(part("tree")).unwrap();
        std::fs::write(part("near"), near(&Tree::read(&tree))).unwrap();
    }
    let whole = |known: &[u8]| {
        let parts = PARTS.map(|name| std::fs::read(part(name)).unwrap_or_default());
        Words::pack(PARTS.map(|name| {
            if name == "known" { known } else { &parts[PARTS.iter().position(|one| *one == name).unwrap()] }
        }))
    };
    std::fs::write(part("known"), known(&Speller::read(&whole(&[])))).unwrap();
    let parts = PARTS.map(|name| (name, std::fs::read(part(name)).unwrap_or_default()));
    println!(
        "{}",
        parts.iter().map(|(name, bytes)| format!("{name} {} kB", bytes.len() / 1000)).collect::<Vec<_>>().join(", ")
    );
    std::fs::write(&to, whole(&parts[PARTS.len() - 1].1)).unwrap();
    println!("{} kB in all", std::fs::metadata(&to).unwrap().len() / 1000);
}
