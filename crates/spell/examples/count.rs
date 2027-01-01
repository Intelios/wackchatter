//! Counts the words of the dialogues and stories in `data/spelling/text`, and which stand next to each other:
//!
//! ```sh
//! cargo run --release -p wackspell --example count
//! ```
//!
//! `seen.tsv` has every word with how often it is there, and how often of those it was written with a capital. `pairs.tsv` has two words after each other. A stop is `.`, a pause `,`, a number `0` and anything that
//! isn't English `@`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use wackspell::split::{Piece, What, pieces};

/// How much of a file is read at a time.
const PART: u64 = 8 << 20;
/// How many of the commonest words are counted in pairs, and how often a pair has to be there.
const WORDS: usize = 65_000;
const OFTEN: u32 = 4;

type Seen = HashMap<String, [u32; 2]>;

/// Runs this on every line of the files, many at a time.
fn each_line<T: Default + Send>(files: &[PathBuf], work: impl Fn(&str, &mut T) + Sync, mut done: impl FnMut(T)) {
    let mut parts = Vec::new();
    for file in files {
        let size = std::fs::metadata(file).unwrap().len();
        parts.extend((0..size.div_ceil(PART)).map(|n| (file.as_path(), n * PART, size)));
    }
    let next = AtomicU64::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |all| all.get().saturating_sub(2).max(1));
    let all = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut found = T::default();
                while let Some(&(file, from, size)) = parts.get(next.fetch_add(1, Ordering::Relaxed) as usize) {
                    // One at a time: what somebody left open in one has nothing to do with the next.
                    lines(file, from, size).lines().for_each(|line| work(line, &mut found));
                }
                all.lock().unwrap().push(found);
            });
        }
    });
    all.into_inner().unwrap().into_iter().for_each(&mut done);
}

/// Every line that begins in this part.
fn lines(file: &Path, from: u64, size: u64) -> String {
    let mut open = File::open(file).unwrap();
    let start = from.saturating_sub(1);
    open.seek(SeekFrom::Start(start)).unwrap();
    // The last line goes on into the next part.
    let mut bytes = vec![0; (from + PART + (1 << 16)).min(size) as usize - start as usize];
    open.read_exact(&mut bytes).unwrap();
    let after =
        |at: usize| bytes[at.min(bytes.len())..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |n| at + n + 1);
    let begin = if from == 0 { 0 } else { after(0) };
    let end = after((from + PART - 1 - start) as usize);
    String::from_utf8_lossy(&bytes[begin.min(end)..end]).into_owned()
}

/// A word as it is counted.
fn plain(word: &str) -> String {
    word.to_lowercase().replace('’', "'")
}

fn main() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/spelling");
    // Talk and essays are one thing, stories and roleplay another. All of them count alike.
    let kinds: [(&str, &[&str]); 2] = [("talk", &["talk", "stories"]), ("fiction", &["fiction"])];
    let files_of = |names: &[&str], test: &str| -> Vec<PathBuf> {
        names.iter().map(|name| data.join(format!("text/{name}{test}.txt"))).collect()
    };
    let files: Vec<PathBuf> = kinds.iter().flat_map(|(_, names)| files_of(names, "")).collect();

    let mut seen = Seen::new();
    let count = |text: &str, seen: &mut Seen| {
        let pieces = pieces(text);
        for (n, piece) in pieces.iter().enumerate().filter(|(_, piece)| piece.what == What::Word) {
            let word = &text[piece.at.clone()];
            // Half of W-what is no word.
            let next = pieces.get(n + 1).filter(|next| next.joined).map_or("", |next| &text[next.at.clone()]);
            if piece.cut || next.to_lowercase().starts_with(&word.to_lowercase()) {
                continue;
            }
            let large = u32::from(word.starts_with(char::is_uppercase));
            let word = plain(word);
            match seen.get_mut(&word) {
                Some(count) => *count = [count[0] + 1, count[1] + large],
                None => _ = seen.insert(word, [1, large]),
            }
        }
    };
    each_line(&files, count, |found: Seen| {
        for (word, [all, large]) in found {
            let count = seen.entry(word).or_default();
            *count = [count[0] + all, count[1] + large];
        }
    });
    let mut all: Vec<_> = seen.iter().filter(|(_, count)| count[0] > 1).collect();
    all.sort_by(|a, b| b.1[0].cmp(&a.1[0]).then_with(|| a.0.cmp(b.0)));
    let mut out = BufWriter::new(File::create(data.join("seen.tsv")).unwrap());
    for (word, [all, large]) in &all {
        writeln!(out, "{word}\t{all}\t{large}").unwrap();
    }
    let total: u64 = seen.values().map(|count| u64::from(count[0])).sum();
    println!("{total} words, {} different ones, {} of them more than once", seen.len(), all.len());

    // What isn't a word, a word that is too rare to have a number, and then all others.
    let mut known: Vec<&str> = vec![".", ",", "0", "@", ""];
    known.extend(all.iter().take(WORDS).map(|(word, _)| word.as_str()));
    let ids: HashMap<&str, u16> = known.iter().enumerate().skip(5).map(|(n, word)| (*word, n as u16)).collect();
    let id = |text: &str, piece: &Piece| match piece.what {
        What::Stop => 0,
        What::Pause => 1,
        What::Number => 2,
        What::Other => 3,
        What::Word => ids.get(plain(&text[piece.at.clone()]).as_str()).copied().unwrap_or(4),
    };
    let pair = |text: &str, (pairs, tokens): &mut (HashMap<u64, u32>, Vec<u16>)| {
        let mut before = 0;
        for piece in pieces(text) {
            let id = id(text, &piece);
            if before != 4 && id != 4 {
                *pairs.entry(u64::from(before) << 32 | u64::from(id)).or_default() += 1;
            }
            tokens.push(id);
            before = id;
        }
        // The end of a line is the end of what was said.
        tokens.extend((before != 0).then_some(0));
    };
    let mut pairs: HashMap<u64, u32> = HashMap::new();
    for (kind, names) in kinds {
        for test in ["", "-test"] {
            let mut tokens = BufWriter::new(File::create(data.join(format!("{kind}{test}.bin"))).unwrap());
            let mut count = 0;
            each_line(&files_of(names, test), pair, |(found, some): (HashMap<u64, u32>, Vec<u16>)| {
                if test.is_empty() {
                    found.into_iter().for_each(|(key, times)| *pairs.entry(key).or_default() += times);
                }
                count += some.len();
                some.into_iter().for_each(|one| tokens.write_all(&one.to_le_bytes()).unwrap());
            });
            println!("{count} numbers in {kind}{test}.bin");
        }
    }
    let mut out = BufWriter::new(File::create(data.join("pairs.tsv")).unwrap());
    let mut kept = 0;
    for (key, count) in &pairs {
        if *count >= OFTEN {
            let [a, b] = [(key >> 32) as usize, (key & 0xffff_ffff) as usize].map(|n| known[n]);
            writeln!(out, "{a}\t{b}\t{count}").unwrap();
            kept += 1;
        }
    }
    println!("{} different pairs, {kept} of them {OFTEN} times or more", pairs.len());
}
