//! Which words of a text are wrong, and what they were meant to be.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use crate::letters::{APOSTROPHE, spell, write};
use crate::mixed::Mixed;
use crate::near::{Beside, NUMBER, Near, OPEN, OTHER, PAUSE, STOP};
use crate::own::{Heard, Own};
use crate::slips::{self, Found, NAT, at_most, meant};
use crate::split::{Piece, What, pieces};
use crate::talk;
use crate::tree::{Entry, Tree};
use crate::words::{self, AMERICAN, CAPITAL, CAPITALS, DOUBTFUL, DOUBTFUL_SMALL, SHY, Words};

#[cfg(test)]
mod tests;

static ENGLISH: &[u8] = include_bytes!("../words/en.words");

/// How many guesses somebody gets.
const GUESSES: usize = 3;
/// What it costs to leave out the room between two words.
const JOINED: i32 = 34;
/// What it costs to leave out the apostrophe in whose it is, of somebody with a name and of anything else.
const WHOSE: [i32; 2] = [30, 64];
/// How often what is known by heart counts as having been meant before, which is for sure.
const BY_HEART: f32 = 1.0;
/// A word with a capital that nobody knows is a name, unless what was meant costs no more than this, and so much more
/// for each letter, because long names are less often like another word.
const NAME: u32 = 48;
const NAME_LETTER: u32 = 17;
/// At the start of a sentence every word has a capital, so that says less.
const FIRST: u32 = 20;
/// What the word costs at most that somebody was going to say before a hyphen, and before dots, which mostly come after
/// a whole one.
const BROKEN_OFF: u8 = 160;
const TRAILS_OFF: u8 = 120;
/// What a name costs when it was written small, and another word that has a capital in the middle of a sentence.
const UNLIKE: i32 = 24;
/// What the way from one word to another may cost at most to be a slip, and so much more for each letter.
const SLIP: u32 = 45;
const SLIP_LETTER: u32 = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// No word at all.
    Misspelled,
    /// A word, and the wrong one here.
    WrongWord,
}

/// Something in a text that is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub at: Range<usize>,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub struct Speller<'a> {
    pub words: Words<'a>,
    near: Near<'a>,
    mixed: Mixed<'a>,
    /// Two words that are never right together, by the second.
    never: HashMap<Vec<u8>, Vec<Never>>,
    /// A name nobody knows, which behaves like any other.
    name: Beside,
}

/// The first of two words that are never right together, and the two that are meant.
#[derive(Clone, Debug)]
struct Never {
    first: Vec<u8>,
    meant: [Vec<u8>; 2],
}

/// How a word was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Small,
    Capital,
    Capitals,
}

fn case(word: &str) -> Case {
    let mut letters = word.chars().filter(|c| c.is_alphabetic());
    match (letters.next().is_some_and(char::is_uppercase), letters.next()) {
        (false, _) => Case::Small,
        (true, Some(_)) if !word.contains(char::is_lowercase) => Case::Capitals,
        _ => Case::Capital,
    }
}

impl Speller<'static> {
    /// The one for English. It takes a few milliseconds the first time, so ask for it where nobody is waiting.
    pub fn english() -> &'static Self {
        static SPELLER: OnceLock<Speller> = OnceLock::new();
        SPELLER.get_or_init(|| Self::read(ENGLISH))
    }
}

impl<'a> Speller<'a> {
    /// One for what [`Words::pack`] wrote.
    pub fn read(bytes: &'a [u8]) -> Self {
        let words = Words::read(bytes);
        let name = spell("alex").and_then(|letters| words.tree.find(&letters));
        let name = name.map_or(OTHER, |entry| Beside { kind: entry.kind, ..OTHER });
        let mut never: HashMap<Vec<u8>, Vec<Never>> = HashMap::new();
        for [[first, second], meant] in words.never() {
            never.entry(second).or_default().push(Never { first, meant });
        }
        Self { near: Near::read(words.near), mixed: Mixed::read(words.mixed), never, words, name }
    }
}

impl Speller<'_> {
    /// The same without what it knows by heart, to see how well it does with what nobody told it.
    #[must_use]
    pub fn by_itself(self) -> Self {
        Self { words: self.words.unknown(), never: HashMap::new(), ..self }
    }

    /// Everything that is wrong in a text, in order.
    pub fn check(&self, text: &str, own: &Own) -> Vec<Mark> {
        let pieces = pieces(text);
        let mut names = HashMap::new();
        let words = pieces.iter().enumerate().filter(|(_, piece)| piece.what == What::Word);
        let (right, wrong): (Vec<_>, Vec<_>) =
            words.map(|(n, _)| n).partition(|n| self.is_right(text, &pieces, *n, own, &mut names));
        let mark = |n: usize, kind: Kind| Mark { at: pieces[n].at.clone(), kind };
        let mut marks: Vec<Mark> = wrong.into_iter().map(|n| mark(n, Kind::Misspelled)).collect();
        marks.extend(self.misplaced(text, &pieces, &right, own).into_keys().map(|n| mark(n, Kind::WrongWord)));
        marks.sort_by_key(|mark| mark.at.start);
        marks
    }

    /// Words that are right by themselves and wrong where they stand, with what belongs there instead.
    fn misplaced(&self, text: &str, pieces: &[Piece], right: &[usize], own: &Own) -> HashMap<usize, Vec<Vec<u8>>> {
        let mut found = HashMap::new();
        let letters = |n: usize| spell(&text[pieces[n].at.clone()]).unwrap_or_default();
        let asked: Vec<(usize, Vec<u8>)> = right.iter().map(|n| (*n, letters(*n))).collect();
        for two in asked.windows(2).filter(|two| two[0].0 + 1 == two[1].0) {
            let never = self.never.get(&two[1].1).into_iter().flatten().find(|never| never.first == two[0].1);
            let wrong = never.and_then(|never| two.iter().zip(&never.meant).find(|((_, word), meant)| word != *meant));
            if let Some(((n, _), meant)) = wrong.filter(|((n, _), _)| !own.is_left(three(text, pieces, *n))) {
                found.insert(*n, vec![meant.clone()]);
            }
        }
        let asked = asked.into_iter().filter(|(n, _)| !found.contains_key(n));
        // “Wed” and “May” with a capital in the middle of a sentence are no slips. Only “Ill” and “Id” have one anyway.
        let named = |n: usize, word: &[u8]| {
            case(&text[pieces[n].at.clone()]) == Case::Capital && !is_first(pieces, n) && write(&word[..1]) != "i"
        };
        let asked = asked.filter(|(n, word)| self.mixed.has(word) && !is_short(&pieces[*n], word) && !named(*n, word));
        let asked: Vec<(usize, Vec<u8>)> = asked.collect();
        if asked.is_empty() {
            return found;
        }
        let mut sides = self.sides(text, pieces, own);
        let rather = |sides: &[Option<Beside>], (n, word): &(usize, Vec<u8>)| -> Vec<(f32, Vec<u8>)> {
            let (before, after) = around(sides, *n);
            let all = self.mixed.rather(word, before, after).into_iter();
            let mut all: Vec<_> = all
                .map(|(sure, other)| (sure - own.surer(word, other), other.to_vec()))
                .filter(|one| one.0 >= 0.0)
                .collect();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            all
        };
        let mut open: Vec<_> = asked.iter().map(|one| rather(&sides, one)).collect();
        // The surest first. What is next to it is then judged as if it was right already.
        while let Some(best) =
            (0..open.len()).filter(|at| !open[*at].is_empty()).max_by(|a, b| open[*a][0].0.total_cmp(&open[*b][0].0))
        {
            let n = asked[best].0;
            let others: Vec<Vec<u8>> = std::mem::take(&mut open[best]).into_iter().map(|one| one.1).collect();
            if own.is_left(three(text, pieces, n)) {
                continue;
            }
            if let Some(entry) = self.words.tree.find(&others[0]) {
                sides[n] = Some(Beside::word(&others[0], entry));
            }
            found.insert(n, others);
            for (at, one) in asked.iter().enumerate() {
                if one.0.abs_diff(n) <= 4 && !found.contains_key(&one.0) && !open[at].is_empty() {
                    open[at] = rather(&sides, one);
                }
            }
        }
        found
    }

    /// Listens to a text where every word is right, to be less sure of itself where it would have marked one.
    pub fn hear(&self, text: &str, heard: &mut Heard) {
        let pieces = pieces(text);
        let sides = self.sides(text, &pieces, &Own::default());
        for (n, piece) in pieces.iter().enumerate().filter(|(_, piece)| piece.what == What::Word) {
            if let Some(word) = spell(&text[piece.at.clone()]).filter(|word| self.mixed.has(word)) {
                let (before, after) = around(&sides, n);
                heard.hears(&word, &self.mixed.rather(&word, before, after));
            }
        }
    }

    /// Whether this is a word everybody knows, however it is written, and not only a name.
    pub fn is_word(&self, word: &str) -> bool {
        spell(word).is_some_and(|letters| self.is_known(&letters))
    }

    fn is_known(&self, letters: &[u8]) -> bool {
        let no = CAPITAL | CAPITALS | words::NAME | DOUBTFUL | DOUBTFUL_SMALL;
        self.words.tree.find(letters).is_some_and(|entry| entry.marks & no == 0)
    }

    /// Whether only its apostrophe keeps this from being a word that everybody knows, as in “dont” and “im”.
    pub fn lacks_apostrophe(&self, word: &str) -> bool {
        let letters = spell(word).unwrap_or_default();
        (1..letters.len()).any(|at| {
            let whole = [&letters[..at], &[APOSTROPHE], &letters[at..]].concat();
            // Everything with an “I” of its own has a capital.
            self.is_known(&whole) || at == 1 && write(&letters[..1]) == "i" && self.words.tree.find(&whole).is_some()
        })
    }

    /// Whether both are one word, or the British and the American way to spell it.
    pub fn is_same(&self, one: &str, other: &str) -> bool {
        let british = |word: &str| {
            let letters = spell(word).unwrap_or_default();
            let word = write(self.words.british(&letters).unwrap_or(&letters));
            // The British write these both ways.
            word.replace("isation", "ization").replace("ise", "ize").replace("ising", "izing")
        };
        one.split(' ').map(british).eq(other.split(' ').map(british))
    }

    /// How somebody writes a word of theirs that isn't all small. There is a “the” in many a name, and it stays one.
    fn theirs<'o>(&self, letters: &[u8], own: &'o Own) -> Option<&'o str> {
        own.written(letters).filter(|_| !self.is_known(letters))
    }

    /// Whether somebody who typed this may have meant that, going by the letters alone.
    pub fn is_slip(&self, typed: &str, meant: &str) -> bool {
        let (Some(typed), Some(meant)) = (spell(typed), spell(meant)) else { return false };
        let only = Tree::from_iter([(meant.clone(), Entry { cost: 1, marks: 0, kind: 0 })]);
        let most = SLIP + SLIP_LETTER * typed.len() as u32;
        typed != meant && !slips::meant(&[&only], self.words.slips, &typed, most).is_empty()
    }

    /// Every piece as something that stands beside a word, but nothing for what isn't said yet.
    fn sides(&self, text: &str, pieces: &[Piece], own: &Own) -> Vec<Option<Beside>> {
        let side = |n: usize| match n {
            _ if is_stammered(text, pieces, n) => None,
            _ if trails_off(text, pieces, n) => Some(OPEN),
            _ => Some(self.beside(text, &pieces[n], own).unwrap_or(OTHER)),
        };
        (0..pieces.len()).map(side).collect()
    }

    fn is_right(&self, text: &str, pieces: &[Piece], n: usize, own: &Own, names: &mut HashMap<Vec<u8>, bool>) -> bool {
        let piece = &pieces[n];
        let word = &text[piece.at.clone()];
        let Some(letters) = spell(word) else { return true };
        let case = case(word);
        let first = is_first(pieces, n);
        if letters.len() == 1 || own.knows(&letters) {
            return true;
        }
        if let Some(entry) = self.words.tree.find(&letters) {
            let doubt = if case == Case::Small { DOUBTFUL | DOUBTFUL_SMALL } else { DOUBTFUL };
            // A “th” that is doubtful all by itself is right in “th-that”.
            let is_right = entry.marks & doubt == 0 || case == Case::Capital && !first;
            return is_right || self.breaks_off(text, pieces, n, &letters);
        }
        if self.is_talk(text, pieces, n, &letters, own) {
            return true;
        }
        match case {
            Case::Small => false,
            Case::Capitals => letters.len() <= 5 && !self.is_loud(text, pieces, n),
            // Nobody knows all names, so it is one unless it is like a word that is far more common.
            Case::Capital => {
                let most = NAME + NAME_LETTER * letters.len() as u32 + if first { FIRST } else { 0 };
                *names.entry(letters.clone()).or_insert_with(|| {
                    meant(&[own.tree(), &self.words.tree], self.words.slips, &letters, most).is_empty()
                })
            }
        }
    }

    /// Whether somebody shouts here. Otherwise a few large letters stand for something longer.
    fn is_loud(&self, text: &str, pieces: &[Piece], n: usize) -> bool {
        let sides = [n.checked_sub(1), Some(n + 1)].into_iter().flatten().filter_map(|n| pieces.get(n));
        sides.filter(|piece| piece.what == What::Word).any(|piece| {
            let word = &text[piece.at.clone()];
            let known = || spell(word).and_then(|letters| self.words.tree.find(&letters));
            case(word) == Case::Capitals && known().is_some_and(|entry| entry.marks & CAPITALS == 0)
        })
    }

    fn knows(&self, letters: &[u8], own: &Own) -> bool {
        letters.len() == 1
            || own.knows(letters)
            || self.words.tree.find(letters).is_some_and(|entry| entry.marks & DOUBTFUL == 0)
    }

    /// Whether this is right though it is in no dictionary.
    fn is_talk(&self, text: &str, pieces: &[Piece], n: usize, letters: &[u8], own: &Own) -> bool {
        let piece = &pieces[n];
        talk::before_ending(letters).is_some_and(|(before, _)| self.knows(before, own))
            || talk::is_noise(letters)
            || talk::undrawn(letters).iter().any(|word| self.knows(word, own))
            || piece.tick[1] && talk::undropped(letters).is_some_and(|word| self.knows(&word, own))
            || is_short(piece, letters)
            || self.breaks_off(text, pieces, n, letters)
    }

    /// Whether somebody stops in the middle of a word here, or can't get it out: “W-what”, “I th... that”, “wa—”.
    fn breaks_off(&self, text: &str, pieces: &[Piece], n: usize, letters: &[u8]) -> bool {
        let piece = &pieces[n];
        // Whether a word begins like this that is as common as that.
        let begins =
            |least: u8| self.words.tree.walk(self.words.tree.root(), letters).is_some_and(|node| node.least <= least);
        piece.cut && letters.len() <= 6 && begins(BROKEN_OFF)
            || piece.trails && letters.len() <= 5 && begins(TRAILS_OFF)
            || is_stammered(text, pieces, n)
    }

    /// What this may have been meant to be, the likeliest first.
    pub fn suggest(&self, text: &str, at: &Range<usize>, own: &Own) -> Vec<String> {
        // What is on other lines has nothing to do with it.
        let from = text[..at.start].rfind('\n').map_or(0, |n| n + 1);
        let line = &text[from..];
        let line = &line[..line.find('\n').map_or(line.len(), |n| n + 1)];
        let pieces = pieces(line);
        let Some(n) = pieces.iter().position(|piece| piece.at.start + from == at.start) else { return Vec::new() };
        let word = &line[pieces[n].at.clone()];
        let Some(letters) = spell(word) else { return Vec::new() };
        let said = |n: &usize| !is_stammered(line, &pieces, *n);
        let before = (0..n).rev().find(said).map_or(Some(STOP), |n| self.beside(line, &pieces[n], own));
        let after = (n + 1..pieces.len()).find(said).map_or(Some(OPEN), |n| self.beside(line, &pieces[n], own));
        let sides = [before, after];
        let mut names = HashMap::new();
        let mut guesses = if self.is_right(line, &pieces, n, own, &mut names) {
            let words = (0..pieces.len()).filter(|n| pieces[*n].what == What::Word);
            let right: Vec<usize> = words.filter(|n| self.is_right(line, &pieces, *n, own, &mut names)).collect();
            let entry = |word: &[u8]| self.words.tree.find(word).unwrap_or(Entry { cost: 0, marks: 0, kind: 0 });
            let rather = self.misplaced(line, &pieces, &right, own).remove(&n).unwrap_or_default().into_iter();
            rather.map(|word| Guess { cost: 0, words: vec![(word.clone(), entry(&word))] }).collect()
        } else {
            let named = match case(word) {
                Case::Small => Some(false),
                Case::Capital if !is_first(&pieces, n) => Some(true),
                _ => None,
            };
            self.guesses(&letters, sides, named, own)
        };
        guesses.truncate(GUESSES);
        guesses.into_iter().map(|guess| self.write(&guess, word, own)).collect()
    }

    /// What a word may have been meant to be that stands all by itself, as many as there are.
    pub fn guess(&self, word: &str, own: &Own) -> Vec<String> {
        let named = (case(word) == Case::Small).then_some(false);
        let guesses = spell(word).map(|letters| self.guesses(&letters, [None; 2], named, own)).unwrap_or_default();
        guesses.into_iter().map(|guess| self.write(&guess, word, own)).collect()
    }

    /// A piece as something that stands beside a word, if it is known at all.
    fn beside(&self, text: &str, piece: &Piece, own: &Own) -> Option<Beside> {
        match piece.what {
            What::Stop => Some(STOP),
            What::Pause => Some(PAUSE),
            What::Number => Some(NUMBER),
            What::Other => Some(OTHER),
            What::Word => {
                let word = &text[piece.at.clone()];
                let letters = spell(word)?;
                match self.words.tree.find(&letters) {
                    Some(entry) => Some(Beside::word(&letters, entry)),
                    None => (case(word) == Case::Capital || own.written(&letters).is_some()).then_some(self.name),
                }
            }
        }
    }

    /// Words that may have been meant by these letters between two others, the likeliest first. They may have been
    /// written like a name, or not like one.
    fn guesses(&self, letters: &[u8], sides: [Option<Beside>; 2], named: Option<bool>, own: &Own) -> Vec<Guess> {
        let trees = [own.tree(), &self.words.tree];
        let mut all: Vec<Guess> = Vec::new();
        for Found { letters, entry, cost, .. } in meant(&trees, self.words.slips, letters, at_most(letters.len())) {
            all.push(Guess { words: vec![(letters, entry)], cost: cost as i32 });
        }
        // Whose it is comes off, and on again.
        if let Some((before, ending)) = talk::before_ending(letters) {
            for Found { letters, entry, cost, .. } in meant(&trees, self.words.slips, before, at_most(before.len())) {
                let whole =
                    [&letters[..], &spell("'").unwrap_or_default(), &spell(ending).unwrap_or_default()].concat();
                all.push(Guess { words: vec![(whole, entry)], cost: cost as i32 + 60 });
            }
        }
        // And if there was none, it may be missing: “everybody elses”.
        if let Some(before) = letters.strip_suffix(&spell("s").unwrap_or_default()[..]).filter(|word| word.len() > 2)
            && let Some(entry) = own.tree().find(before).or(self.words.tree.find(before))
            && entry.marks & (SHY | DOUBTFUL) == 0
        {
            let named = entry.marks & CAPITAL != 0 || self.theirs(before, own).is_some();
            let whole = [before, &spell("'s").unwrap_or_default()].concat();
            all.push(Guess { words: vec![(whole, entry)], cost: i32::from(entry.cost) + WHOSE[usize::from(!named)] });
        }
        // Two words without room between them.
        for at in 1..letters.len() {
            let halves = [&letters[..at], &letters[at..]].map(|half| {
                let entry = self.words.tree.find(half).filter(|entry| entry.marks & (CAPITALS | CAPITAL | SHY) == 0)?;
                (half.len() > 1 || write(half) == "a").then(|| (half.to_vec(), entry))
            });
            if let [Some(one), Some(two)] = halves {
                let both = i32::from(one.1.cost) + i32::from(two.1.cost);
                let cost = JOINED + both - self.near.together(Beside::word(&one.0, one.1), Beside::word(&two.0, two.1));
                all.push(Guess { words: vec![one, two], cost });
            }
        }
        // What stands before “else's” goes by “else”, if that was never seen with an ending.
        let bare = |letters: &[u8]| match talk::before_ending(letters) {
            Some((before, _)) if self.words.tree.find(letters).is_none() => before.len(),
            _ => letters.len(),
        };
        for guess in &mut all {
            let first = guess.words.first().map(|(letters, entry)| Beside::word(&letters[..bare(letters)], *entry));
            let ends = [first, guess.words.last().map(|(letters, entry)| Beside::word(letters, *entry))];
            if let (Some(before), Some(word)) = (sides[0], ends[0]) {
                guess.cost -= self.near.together(before, word);
            }
            if let (Some(word), Some(after)) = (ends[1], sides[1]) {
                guess.cost -= self.near.together(word, after);
            }
            let name = |(word, entry): &(Vec<u8>, Entry)| {
                entry.marks & (CAPITAL | CAPITALS | words::NAME) != 0 || self.theirs(word, own).is_some()
            };
            if named.is_some_and(|named| guess.words.first().is_some_and(|word| name(word) != named)) {
                guess.cost += UNLIKE;
            }
        }
        // What was meant by it before is as likely as everything else together, once for each time.
        let likely = |cost: i32| (-f64::from(cost) / f64::from(NAT)).exp();
        let whole = if all.is_empty() { 1.0 } else { all.iter().map(|guess| likely(guess.cost)).sum::<f64>() };
        // Whoever fixed it before knows better than any list.
        let is_theirs = own.fixed(letters).iter().any(|(_, times)| *times >= 1.0);
        let by_heart = self.words.known(letters).filter(|_| !is_theirs).map(|meant| (meant, BY_HEART));
        for (meant, times) in own.fixed(letters).iter().chain(&by_heart) {
            let known = all.iter().position(|guess| guess.words.iter().map(|word| &word.0).eq(meant));
            let share = known.map_or(0.0, |n| likely(all[n].cost)) + f64::from(*times) * whole;
            let cost = (-share.ln() * f64::from(NAT)).floor() as i32 - 1;
            let entry = |word: &Vec<u8>| {
                let entry = own.tree().find(word).or(self.words.tree.find(word));
                (word.clone(), entry.unwrap_or(Entry { cost: 0, marks: 0, kind: 0 }))
            };
            match known {
                Some(n) => all[n].cost = cost,
                None => all.push(Guess { words: meant.iter().map(entry).collect(), cost }),
            }
        }
        // Nobody is told what they typed themselves.
        all.retain(|guess| guess.words.iter().all(|(word, entry)| entry.marks & SHY == 0 && word != letters));
        all.sort_by_key(|guess| guess.cost);
        // The British way comes before the American one.
        let mut ordered: Vec<Guess> = Vec::new();
        for guess in all {
            if let [(letters, entry)] = &guess.words[..]
                && entry.marks & AMERICAN != 0
                && let Some(british) = self.words.british(letters)
            {
                let entry = self.words.tree.find(british).unwrap_or(*entry);
                ordered.push(Guess { words: vec![(british.to_vec(), entry)], cost: guess.cost });
            }
            ordered.push(guess);
        }
        let mut seen: Vec<Guess> = Vec::new();
        for guess in ordered {
            let same =
                |other: &Guess| other.words.iter().map(|word| &word.0).eq(guess.words.iter().map(|word| &word.0));
            if !seen.iter().any(same) {
                seen.push(guess);
            }
        }
        seen
    }

    /// A guess the way the word was written that it stands for.
    fn write(&self, guess: &Guess, instead_of: &str, own: &Own) -> String {
        let mut whole = String::new();
        for (letters, entry) in &guess.words {
            if !whole.is_empty() {
                whole.push(' ');
            }
            // Whose it is has nothing to do with how it is written.
            let (word, ending) = match talk::before_ending(letters) {
                Some((word, ending)) if self.words.tree.find(letters).is_none() => (word, format!("'{ending}")),
                _ => (&letters[..], String::new()),
            };
            match self.theirs(word, own) {
                Some(word) => whole.push_str(word),
                None if entry.marks & CAPITALS != 0 => whole.push_str(&write(word).to_uppercase()),
                None if entry.marks & CAPITAL != 0 => whole.push_str(&capital(&write(word))),
                None => whole.push_str(&write(word)),
            }
            whole.push_str(&ending);
        }
        match case(instead_of) {
            Case::Small => whole,
            Case::Capital if whole.starts_with(char::is_uppercase) => whole,
            Case::Capital => capital(&whole),
            Case::Capitals => whole.to_uppercase(),
        }
    }
}

/// The four before a word and the four after it, the nearest first. A text begins with a sentence, but whether its last
/// one is over only a stop can say.
fn around(sides: &[Option<Beside>], n: usize) -> ([Beside; 4], [Beside; 4]) {
    let mut before = sides[..n].iter().rev().flatten().copied();
    let mut after = sides[n + 1..].iter().flatten().copied();
    // Nobody knows either what is beyond something that nobody knows.
    let four = |sides: &mut dyn Iterator<Item = Beside>, end: Beside| {
        let mut open = false;
        [(); 4].map(|()| {
            let side = if open { OPEN } else { sides.next().unwrap_or(end) };
            open |= side == OPEN;
            side
        })
    };
    (four(&mut before, STOP), four(&mut after, OPEN))
}

/// Whether this is only the beginning of the next one, which somebody can't get out: “W-what”.
fn is_stammered(text: &str, pieces: &[Piece], n: usize) -> bool {
    let word = |piece: &Piece| spell(&text[piece.at.clone()]).filter(|_| piece.what == What::Word);
    let next = pieces.get(n + 1).filter(|next| next.joined).and_then(word);
    next.is_some_and(|next| word(&pieces[n]).is_some_and(|this| next.starts_with(&this)))
}

/// Whether a sentence begins with this one, or something that somebody says.
fn is_first(pieces: &[Piece], n: usize) -> bool {
    n.checked_sub(1).is_none_or(|n| matches!(pieces[n].what, What::Stop | What::Pause))
}

/// Whether an apostrophe stands for the rest of this word.
fn is_short(piece: &Piece, letters: &[u8]) -> bool {
    piece.tick[0] && talk::is_clipped(letters) || piece.tick[1] && talk::is_dropped(letters)
}

/// The word at this place with the one before and the one after it, which is how [`Own::left`] knows it.
pub fn between<'t>(text: &'t str, at: &Range<usize>) -> [&'t str; 3] {
    let pieces = pieces(text);
    pieces.iter().position(|piece| piece.at.start == at.start).map_or([""; 3], |n| three(text, &pieces, n))
}

/// A word with the one before and the one after it, or nothing where there is none.
fn three<'t>(text: &'t str, pieces: &[Piece], n: usize) -> [&'t str; 3] {
    let word = |n: Option<usize>| {
        n.and_then(|n| pieces.get(n))
            .filter(|piece| piece.what == What::Word)
            .map_or("", |piece| &text[piece.at.clone()])
    };
    [word(n.checked_sub(1)), word(Some(n)), word(Some(n + 1))]
}

/// Whether these are dots that somebody goes on after, maybe in the same sentence and maybe in another. A line that ends
/// with some is over.
fn trails_off(text: &str, pieces: &[Piece], n: usize) -> bool {
    let at = pieces[n].at.start;
    let end = pieces.get(n + 1).map_or(text.len(), |next| next.at.start);
    let after_word = n.checked_sub(1).is_some_and(|before| pieces[before].what == What::Word);
    after_word && ["..", "…"].iter().any(|dots| text[at..].starts_with(dots)) && !text[at..end].contains('\n')
}

/// One or two words that may have been meant.
#[derive(Clone, Debug)]
struct Guess {
    words: Vec<(Vec<u8>, Entry)>,
    cost: i32,
}

/// With a large first letter, and in names like McCoy and O'Brien with the next one, too.
fn capital(word: &str) -> String {
    let mut large = true;
    let mut whole = String::with_capacity(word.len());
    for (n, c) in word.chars().enumerate() {
        if large {
            whole.extend(c.to_uppercase());
        } else {
            whole.push(c);
        }
        large = n == 1 && whole == "O'" || n == 1 && whole == "Mc" && word.len() > 4;
    }
    whole
}
