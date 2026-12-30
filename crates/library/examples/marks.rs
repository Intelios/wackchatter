//! Counts how often the speller marks something in the chats of a library. It prints numbers and never a word of them.
use rusqlite::{Connection, OpenFlags};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use wackspell::split::{What, pieces};
use wackspell::{Heard, Kind, Own, Speller};

fn main() {
    let library = std::env::args().nth(1).expect("which library");
    let chats = Connection::open_with_flags(format!("{library}/chats.db"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut all = chats.prepare("SELECT m.is_user, m.is_system, m.swipe_id, m.swipes FROM messages m JOIN chats c ON c.id = m.chat_id WHERE c.kind = 'direct'").unwrap();
    let rows = all
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?, row.get::<_, String>(3)?))
        })
        .unwrap();
    let (mut mine, mut theirs) = (Vec::new(), Vec::new());
    for row in rows {
        let (user, system, swipe, swipes) = row.unwrap();
        let swipes: Vec<serde_json::Value> = serde_json::from_str(&swipes).unwrap_or_default();
        let text = swipes.get(swipe as usize).and_then(|text| text.as_str()).unwrap_or_default().to_owned();
        if user != 0 {
            mine.push(text)
        } else if system == 0 {
            theirs.push(text)
        }
    }
    let speller = Speller::english();
    // Pairs as numbers in my own list, both ways.
    let list = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/spelling/mixed.txt"))
        .unwrap_or_default();
    let mut number: HashMap<(String, String), i32> = HashMap::new();
    for (n, line) in list.lines().enumerate() {
        let (a, b) = line.split(' ').next().unwrap().split_once('→').unwrap();
        number.insert((a.into(), b.into()), n as i32 + 1);
        number.insert((b.into(), a.into()), -(n as i32) - 1);
    }
    let plain = |word: &str| word.to_lowercase().replace('’', "'");
    // What models wrote twice is taken to be right.
    let mut count: HashMap<String, (u32, HashMap<String, u32>)> = HashMap::new();
    let mut words = 0;
    for text in &theirs {
        let mut here = HashSet::new();
        for piece in pieces(text).into_iter().filter(|piece| piece.what == What::Word) {
            words += 1;
            let word = &text[piece.at];
            let one = count.entry(plain(word)).or_default();
            if here.insert(plain(word)) {
                one.0 += 1;
            }
            *one.1.entry(word.to_owned()).or_default() += 1;
        }
    }
    let known: Vec<(String, u32)> = count
        .iter()
        .filter(|(_, one)| one.0 >= 2)
        .map(|(_, one)| (one.1.iter().max_by_key(|(_, n)| **n).unwrap().0.clone(), one.1.values().sum()))
        .collect();
    println!(
        "{} messages by models with {words} words, {} by me; {} words that models used in two messages or more",
        theirs.len(),
        mine.len(),
        known.len()
    );
    let new = known.iter().filter(|(word, _)| !speller.check(word, &Own::default()).is_empty()).count();
    println!("{new} of those the speller doesn't know by itself");
    let owned = Own::default().words(known.iter().map(|(word, n)| (word.as_str(), *n)), words);
    // Listening to one half, and trying it on the other.
    let (mut heard, mut hers) = (Heard::default(), Heard::default());
    mine.iter().for_each(|text| speller.hear(text, &mut hers));
    let start = Instant::now();
    theirs.iter().step_by(2).for_each(|text| speller.hear(text, &mut heard));
    println!("listened to half of them in {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    let listened = owned.clone().heard(&heard, &hers);
    theirs.iter().skip(1).step_by(2).for_each(|text| speller.hear(text, &mut heard));
    let all = owned.clone().heard(&heard, &hers);
    let other: Vec<String> = theirs.iter().skip(1).step_by(2).cloned().collect();
    for (whose, texts) in [("models", &theirs), ("the other half", &other), ("me", &mine)] {
        for (with, own) in [
            ("by itself", &Own::default()),
            ("with their words", &owned),
            ("having heard half", &listened),
            ("having heard all", &all),
        ] {
            let start = Instant::now();
            let (mut words, mut red, mut amber, mut found) = (0u32, 0u32, 0u32, HashSet::new());
            let mut pairs: HashMap<(String, String), u32> = HashMap::new();
            let mut guessed = 0;
            for text in texts {
                words += pieces(text).iter().filter(|piece| piece.what == What::Word).count() as u32;
                for mark in speller.check(text, own) {
                    let word = plain(&text[mark.at.clone()]);
                    if mark.kind == Kind::Misspelled {
                        red += 1;
                        found.insert(word);
                    } else {
                        amber += 1;
                        let to = speller.suggest(text, &mark.at, own).into_iter().next().unwrap_or_default();
                        *pairs.entry((word, plain(&to))).or_default() += 1;
                    }
                    guessed += 1;
                }
            }
            let mut often: Vec<(u32, i32)> =
                pairs.iter().map(|(pair, n)| (*n, number.get(pair).copied().unwrap_or(0))).collect();
            often.sort_by_key(|n| std::cmp::Reverse(*n));
            println!(
                "{whose}, {with}: {words} words, {red} red ({:.2} in 1,000, {} different), {amber} amber ({:.2} in 1,000, {} kinds, the most common {:?}), {guessed} marks in {:.0} ms",
                1000.0 * f64::from(red) / f64::from(words),
                found.len(),
                1000.0 * f64::from(amber) / f64::from(words),
                pairs.len(),
                &often[..often.len().min(14)],
                start.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}
