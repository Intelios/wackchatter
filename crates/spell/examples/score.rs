//! The scoreboard: how well the speller does on words people really got wrong, and on texts where nothing is wrong.
//!
//! ```sh
//! cargo run --release -p wackspell --example score            # numbers for every collection
//! cargo run --release -p wackspell --example score -- show    # and what it got wrong
//! cargo run --release -p wackspell --example score -- talk    # one or more of them only
//! cargo run --release -p wackspell --example score -- sets    # writes the same tests down for tools/spelling/mac.js
//! ```
//!
//! None of the words in here were learned from, except where people make the same slip in two collections, and those
//! are left out. What the speller knows by heart doesn't count either: here it has to find everything by itself.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Instant;

use wackspell::split::{What, pieces};
use wackspell::{Kind, Own, Speller};

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/spelling")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(data().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// What was typed, what was meant, and how often that was seen.
type Case = (String, String, u32);

/// Mitton's way to write a collection down.
fn collection(name: &str, keep: impl Fn(&str, &str) -> bool) -> Vec<Case> {
    let mut all = Vec::new();
    let mut meant = String::new();
    for line in read(name).lines() {
        match line.strip_prefix('$') {
            Some(word) => meant = word.replace('_', " "),
            None => {
                let mut parts = line.split_whitespace();
                let typed = parts.next().unwrap_or_default().replace('_', " ");
                let times = parts.next().and_then(|times| times.parse().ok()).unwrap_or(1);
                let fine = |word: &str| word.chars().all(|c| c.is_alphabetic() || c == '\'') && word.len() > 1;
                if fine(&typed) && fine(&meant) && typed.to_lowercase() != meant.to_lowercase() && keep(&typed, &meant)
                {
                    all.push((typed, meant.clone(), times));
                }
            }
        }
    }
    all
}

fn held_back(meant: &str) -> bool {
    meant.bytes().fold(7u32, |all, one| all.wrapping_mul(31).wrapping_add(one.into())) % 5 == 0
}

fn sets() -> Vec<(&'static str, Vec<Case>)> {
    let learned = read("learned.tsv");
    let learned = learned.lines().map(|line| line.split('\t').collect::<Vec<_>>());
    let learned: HashSet<(&str, &str)> = learned.map(|row| (row[0], row[1])).collect();
    let twins = twins();
    let new = |typed: &str, meant: &str| {
        !learned.contains(&(&*typed.to_lowercase(), &*meant.to_lowercase())) && !is_same(&twins, typed, meant)
    };
    let everyday = std::fs::read_to_string(data().join("../../tools/spelling/everyday.tsv")).unwrap();
    let everyday = everyday
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(typed, meant)| (typed.into(), meant.into(), 1))
        .collect();
    // Slips of people in a hurry, each once.
    let github = read("github.tsv");
    let mut seen = HashSet::new();
    let typing = github.lines().filter_map(|line| {
        let mut row = line.split('\t');
        let (typed, meant) = (row.next()?, row.next()?);
        let plain = typed.chars().all(char::is_alphabetic) && typed.len() > 2;
        (plain && held_back(meant) && new(typed, meant) && seen.insert((typed, meant)))
            .then(|| (typed.to_owned(), meant.to_owned(), 1))
    });
    let typing: Vec<Case> = typing.collect();
    let step = typing.len() / 1500 + 1;
    vec![
        ("everyday", everyday),
        ("typing", typing.into_iter().step_by(step).collect()),
        (
            "wikipedia",
            collection("from/wikipedia.dat", |typed, meant| held_back(&meant.to_lowercase()) && new(typed, meant)),
        ),
        ("aspell", collection("from/aspell.dat", new)),
        ("holbrook", collection("from/holbrook.dat", new)),
        // Every sixth of the largest is plenty.
        ("birkbeck", collection("from/birkbeck.dat", new).into_iter().step_by(6).collect()),
    ]
}

/// Some of the texts that nothing was counted in, a few paragraphs from all over each.
fn texts() -> Vec<(&'static str, Vec<String>)> {
    [
        ("talk", "text/talk-test.txt", 700),
        ("stories", "text/stories-test.txt", 60),
        ("fiction", "text/fiction-test.txt", 60),
    ]
    .map(|(name, file, step)| (name, read(file).lines().step_by(step).map(str::to_owned).collect()))
    .into()
}

/// Two spellings of one word, by country.
fn twins() -> HashMap<String, String> {
    let words = read("words.tsv");
    let twin = |line: &str| {
        line.rsplit_once('\t')
            .filter(|(_, twin)| !twin.is_empty())
            .map(|(rest, twin)| (rest.split('\t').next().unwrap().to_lowercase(), twin.to_lowercase()))
    };
    words.lines().filter_map(twin).collect()
}

fn is_same(twins: &HashMap<String, String>, one: &str, other: &str) -> bool {
    let [one, other] = [one, other].map(str::to_lowercase);
    let plain = |word: &str| {
        twins
            .get(word)
            .cloned()
            .unwrap_or_else(|| word.to_owned())
            .replace("isation", "ization")
            .replace("ise", "ize")
            .replace("ising", "izing")
    };
    one == other || plain(&one) == plain(&other)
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

/// Words people got wrong, each in a sentence that nothing was counted in: the sentence, where it is, what was meant.
fn placed(typing: bool) -> Vec<(String, Range<usize>, String)> {
    let mut typed: HashMap<String, Vec<String>> = HashMap::new();
    for (_, cases) in sets().into_iter().filter(|(name, _)| (*name == "typing") == typing && *name != "everyday") {
        for (wrong, meant, _) in cases.into_iter().filter(|(_, meant, _)| meant.len() > 2 && !meant.contains(' ')) {
            typed.entry(meant.to_lowercase()).or_default().push(wrong.to_lowercase());
        }
    }
    let speller = &Speller::english().clone().by_itself();
    let mut all = Vec::new();
    let mut times: HashMap<String, usize> = HashMap::new();
    for (name, step) in [("text/talk-test.txt", 97), ("text/stories-test.txt", 7)] {
        for line in read(name).lines().step_by(step).filter(|line| line.len() < 600) {
            let words: Vec<_> = pieces(line).into_iter().filter(|piece| piece.what == What::Word).collect();
            // One word in a line, and each no more than three times in all.
            let word = words.iter().skip(line.len() % 5).find_map(|piece| {
                let word = &line[piece.at.clone()];
                let wrong = typed.get(word)?;
                let n = times.entry(word.to_owned()).or_default();
                *n += 1;
                let wrong = wrong.get(*n * 7 % wrong.len()).filter(|_| *n <= 3)?;
                (!speller.check(wrong, &Own::default()).is_empty())
                    .then(|| (piece.at.clone(), wrong.clone(), word.to_owned()))
            });
            if let Some((at, wrong, word)) = word {
                all.push((
                    format!("{}{wrong}{}", &line[..at.start], &line[at.end..]),
                    at.start..at.start + wrong.len(),
                    word,
                ));
            }
        }
    }
    all
}

fn percent(part: u32, all: u32) -> String {
    format!("{:.1}%", 100.0 * f64::from(part) / f64::from(all.max(1)))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let show = args.iter().any(|arg| arg == "show");
    let wants = |name: &str| args.iter().all(|arg| arg == "show") || args.iter().any(|arg| arg == name);
    let speller = &Speller::english().clone().by_itself();
    let own = Own::default();
    if args.iter().any(|arg| arg == "sets") {
        write_sets();
        return;
    }
    println!("{:<10} {:>6} {:>8} {:>8} {:>8} {:>8}   time", "", "words", "marked", "first", "top 3", "any");
    let twins = twins();
    // One after another, as somebody would ask for them.
    let timed = |times: &mut dyn Iterator<Item = f64>| {
        let mut times: Vec<f64> = times.collect();
        times.sort_by(f64::total_cmp);
        let at = |share: f64| times.get(((times.len() as f64 - 1.0) * share) as usize).copied().unwrap_or_default();
        format!("{:.2} ms, 95 of 100 within {:.2}, longest {:.2}", at(0.5), at(0.95), at(1.0))
    };
    let since = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
    for (name, cases) in sets().into_iter().filter(|(name, _)| wants(name)) {
        let tries = spread(&cases, |(typed, meant, count)| {
            let marked = speller.check(typed, &own).iter().any(|mark| mark.kind == Kind::Misspelled);
            let guesses = speller.guess(typed, &own);
            let place = guesses.iter().position(|guess| is_same(&twins, guess, meant));
            (marked, place, *count, guesses)
        });
        let sum = |which: &dyn Fn(bool, usize) -> bool| -> u32 {
            tries.iter().filter(|one| which(one.0, one.1.unwrap_or(99))).map(|one| one.2).sum()
        };
        let all = sum(&|_, _| true);
        let mut times = cases.iter().step_by(cases.len() / 300 + 1).map(|(typed, _, _)| {
            let start = Instant::now();
            drop(speller.guess(typed, &own));
            since(start)
        });
        println!(
            "{name:<10} {all:>6} {:>8} {:>8} {:>8} {:>8}   {}",
            percent(sum(&|marked, _| marked), all),
            percent(sum(&|_, place| place == 0), all),
            percent(sum(&|_, place| place < 3), all),
            percent(sum(&|_, place| place < 99), all),
            timed(&mut times),
        );
        if show {
            let mut wrong = Vec::new();
            for ((typed, meant, _), (marked, place, _, guesses)) in cases.iter().zip(&tries) {
                if !marked {
                    wrong.push(format!("{typed}={meant}"));
                }
                if *place != Some(0) {
                    wrong.push(format!(
                        "{typed}→{meant}: {}",
                        guesses.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
                    ));
                }
            }
            let step = wrong.len() / 70 + 1;
            println!("    {}", wrong.into_iter().step_by(step).collect::<Vec<_>>().join("; "));
        }
    }
    // Slips of people in a hurry, and hard words, both in whole sentences.
    for (name, typing) in [("hurried", true), ("sentences", false)].into_iter().filter(|(name, _)| wants(name)) {
        let placed = placed(typing);
        let tries = spread(&placed, |(line, at, meant)| {
            let guesses = speller.suggest(line, at, &own);
            let marked = speller.check(line, &own).iter().any(|mark| mark.at == *at);
            (marked, guesses.iter().position(|guess| is_same(&twins, guess, meant)).unwrap_or(99), guesses)
        });
        let share = |which: &dyn Fn(bool, usize) -> bool| {
            percent(tries.iter().filter(|one| which(one.0, one.1)).count() as u32, tries.len() as u32)
        };
        let mut times = placed.iter().step_by(placed.len() / 300 + 1).map(|(line, at, _)| {
            let start = Instant::now();
            drop(speller.suggest(line, at, &own));
            since(start)
        });
        println!(
            "{name:<10} {:>6} {:>8} {:>8} {:>8} {:>8}   {}",
            tries.len(),
            share(&|marked, _| marked),
            share(&|_, place| place == 0),
            share(&|_, place| place < 3),
            "",
            timed(&mut times),
        );
        if show {
            let wrong = placed.iter().zip(&tries).filter(|(_, one)| one.1 != 0).map(|((line, at, meant), one)| {
                let from = line[..at.start].char_indices().rev().nth(24).map_or(0, |(n, _)| n);
                let to = line[at.end..].char_indices().nth(24).map_or(line.len(), |(n, _)| at.end + n);
                format!("[{}] {meant}: {}", &line[from..to], one.2.join(", "))
            });
            println!("    {}", wrong.step_by(5).take(40).collect::<Vec<_>>().join("; "));
        }
    }
    if wants("places") {
        let (mut marked, mut first, mut other) = (0, 0, 0);
        let mut wrong = Vec::new();
        let places = std::fs::read_to_string(data().join("../../tools/spelling/places.tsv")).unwrap();
        for row in places.lines().map(|line| line.split('\t').collect::<Vec<_>>()) {
            let (line, typed, meant) = (row[0], row[1], row[2]);
            let marks = speller.check(line, &own);
            let here = marks.iter().find(|mark| &line[mark.at.clone()] == typed);
            let guesses = here.map(|mark| speller.suggest(line, &mark.at, &own)).unwrap_or_default();
            marked += u32::from(here.is_some());
            first += u32::from(guesses.first().is_some_and(|guess| is_same(&twins, guess, meant)));
            let others: Vec<_> =
                marks.iter().filter(|mark| Some(*mark) != here).map(|mark| &line[mark.at.clone()]).collect();
            other += others.len() as u32;
            if here.is_none()
                || !others.is_empty()
                || guesses.first().is_none_or(|guess| !is_same(&twins, guess, meant))
            {
                wrong.push(format!("{line} [{typed}: {}] {}", guesses.join(", "), others.join(", ")));
            }
        }
        let all = places.lines().count() as u32;
        println!(
            "{:<10} {all:>6} {:>8} {:>8}   and {other} other marks",
            "places",
            percent(marked, all),
            percent(first, all)
        );
        let right = std::fs::read_to_string(data().join("../../tools/spelling/right.txt")).unwrap();
        let falsely =
            right.lines().flat_map(|line| speller.check(line, &own).into_iter().map(move |mark| (line, mark)));
        let falsely: Vec<_> = falsely
            .map(|(line, mark)| {
                format!("{line} [{}: {}]", &line[mark.at.clone()], speller.suggest(line, &mark.at, &own).join(", "))
            })
            .collect();
        println!("{:<10} {:>6} words, {} marked", "right", right.split_whitespace().count(), falsely.len());
        if show {
            wrong.iter().chain(&falsely).for_each(|line| println!("    {line}"));
        }
    }
    for (name, lines) in texts().into_iter().filter(|(name, _)| wants(name)) {
        let (mut words, mut kinds) = (0, [0u32; 2]);
        let mut found: BTreeMap<String, u32> = BTreeMap::new();
        let start = Instant::now();
        for line in &lines {
            words += line.split_whitespace().count() as u32;
            for mark in speller.check(line, &own) {
                kinds[usize::from(mark.kind == Kind::WrongWord)] += 1;
                *found.entry(line[mark.at].to_owned()).or_default() += 1;
            }
        }
        let took = start.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{name:<10} {words:>6} words with nothing wrong: {} marked red ({:.2} in 1,000), {} amber ({:.2}), in {took:.0} ms",
            kinds[0],
            1000.0 * f64::from(kinds[0]) / f64::from(words),
            kinds[1],
            1000.0 * f64::from(kinds[1]) / f64::from(words),
        );
        if show {
            let mut found: Vec<_> = found.into_iter().collect();
            found.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            println!(
                "    {}",
                found.iter().take(150).map(|(word, count)| format!("{word} {count}")).collect::<Vec<_>>().join("; ")
            );
        }
    }
}

/// The same tests as something a script can read. Places in a text are counted as JavaScript does.
fn write_sets() {
    let quote =
        |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace(['\t', '\r'], " "));
    let list = |all: Vec<String>| format!("[{}]", all.join(","));
    let named = |all: Vec<(String, String)>| {
        let all: Vec<_> = all.into_iter().map(|(name, value)| format!("{}:{value}", quote(&name))).collect();
        format!("{{{}}}", all.join(","))
    };
    let units = |text: &str| text.encode_utf16().count();
    let place = |line: &str, at: &Range<usize>, meant: &str| {
        list(vec![
            quote(line),
            units(&line[..at.start]).to_string(),
            units(&line[at.clone()]).to_string(),
            quote(meant),
            "1".into(),
        ])
    };
    let own = |name: &str| std::fs::read_to_string(data().join("../../tools/spelling").join(name)).unwrap();
    let sets = sets().into_iter().map(|(name, cases)| {
        let cases = cases.iter().map(|(typed, meant, count)| list(vec![quote(typed), quote(meant), count.to_string()]));
        (name.to_owned(), list(cases.collect()))
    });
    // It is slow, so it gets every fourth.
    let sentences = |typing: bool, step: usize| {
        list(placed(typing).into_iter().step_by(step).map(|(line, at, meant)| place(&line, &at, &meant)).collect())
    };
    let places = own("places.tsv");
    let places = places.lines().map(|line| line.split('\t').collect::<Vec<_>>()).map(|row| {
        let at = pieces(row[0]).into_iter().find(|piece| &row[0][piece.at.clone()] == row[1]).unwrap().at;
        place(row[0], &at, row[2])
    });
    let all = named(vec![
        ("sets".into(), named(sets.collect())),
        ("hurried".into(), sentences(true, 2)),
        ("sentences".into(), sentences(false, 4)),
        ("places".into(), list(places.collect())),
        ("right".into(), list(own("right.txt").lines().map(quote).collect())),
        (
            "texts".into(),
            named(
                texts()
                    .into_iter()
                    .map(|(name, lines)| (name.to_owned(), list(lines.iter().map(|line| quote(line)).collect())))
                    .collect(),
            ),
        ),
        ("twins".into(), named(twins().into_iter().map(|(american, british)| (american, quote(&british))).collect())),
    ]);
    std::fs::write(data().join("sets.json"), all).unwrap();
}
