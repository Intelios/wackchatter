//! Teaches the speller how one person misspells, with the help of an AI they trust. That one reads
//! `tools/spelling/BRIEF.md` and does the thinking. This does the rest:
//!
//!     cargo run --release -p wackchatter-engine --example slips -- find
//!     cargo run --release -p wackchatter-engine --example slips -- try
//!     cargo run --release -p wackchatter-engine --example slips -- learn
//!
//! `find` looks for odd words in what they wrote themselves, and writes them down with a few words around each. `try`
//! says what the answers are worth so far. `learn` keeps what is worth it in the `spelling.json` of the library, where
//! the app finds it when it starts.
//!
//! It all goes through `data/my-slips`, which git leaves alone. That is somebody's private writing, so nothing but
//! numbers is printed, and it can be deleted afterwards. The library is the one the app opens, or the one that
//! `WACKCHATTER_LIBRARY` names.
//!
//! What is kept helps this one person. So that everybody gets something from it, `try` and `learn` also list what the
//! speller still gets wrong when it knows nobody. That goes into the lists in `tools/spelling` by hand and from there
//! into the speller itself, or somebody says that it is only theirs, until nothing is left.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::process::Command;
use std::{fs, io};

use serde_json::{Value, json};
use wackchatter_engine::Vocabulary;
use wackchatter_library::{Library, Spelling, Whereabouts};
use wackspell::letters::{self, spell};
use wackspell::split::{What, pieces};
use wackspell::{Kind, Own, Speller, between};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Odd words for the AI, and the newest fifth of them, which is only for the test.
const SUSPECTS: &str = "suspects.jsonl";
const HELD_BACK: &str = "held-back.jsonl";
/// Slips that are known already, and the words they use the most.
const FIXED: &str = "fixed.jsonl";
const OFTEN: &str = "often.txt";
/// Slips that were made up and that the speller didn't know by itself.
const MISSED: &str = "missed.jsonl";
/// Every file with answers begins like this.
const ANSWERS: &str = "answers";
/// What the speller still gets wrong for everybody else, and what somebody decided is only theirs.
const LACKING: &str = "for-everybody.tsv";
const THEIRS: &str = "only-theirs.tsv";

/// How many words are shown on each side of an odd one, how often the same one is asked about, and how many are listed.
const AROUND: usize = 6;
const SAME: usize = 12;
const LISTED: usize = 1500;
/// Fewer misspelled words than this don't say much.
const FEW: usize = 30;

/// A word that looks odd, with what stands around it.
#[derive(Clone, Debug, PartialEq)]
struct Suspect {
    /// Made from all the rest, so that an answer fits however often they are looked for.
    id: String,
    before: String,
    word: String,
    after: String,
    /// Whether it is a word at all, and only looks out of place.
    is_word: bool,
}

impl Suspect {
    fn new([before, word, after]: [String; 3], is_word: bool) -> Self {
        let all = [&*before, &word, &after].join("\n");
        let hash = all
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325_u64, |all, one| (all ^ u64::from(one)).wrapping_mul(0x100_0000_01b3));
        Self { id: format!("{:08x}", hash >> 32), before, word, after, is_word }
    }

    fn line(&self) -> String {
        let doubt = if self.is_word { "wrong word" } else { "no word" };
        let Self { id, before, word, after, .. } = self;
        json!({ "id": id, "before": before, "word": word, "after": after, "doubt": doubt }).to_string()
    }

    fn read(line: &Value) -> Option<Self> {
        let text = |key: &str| line.get(key).and_then(Value::as_str).map(str::to_owned);
        let is_word = text("doubt")? == "wrong word";
        Some(Self { id: text("id")?, before: text("before")?, word: text("word")?, after: text("after")?, is_word })
    }

    fn text(&self) -> String {
        [&*self.before, &self.word, &self.after].concat()
    }

    fn at(&self) -> Range<usize> {
        self.before.len()..self.before.len() + self.word.len()
    }
}

/// A few words before and after this place, on the same line.
fn around(text: &str, at: &Range<usize>) -> [String; 2] {
    let from = text[..at.start].rfind('\n').map_or(0, |n| n + 1);
    let to = text[at.end..].find('\n').map_or(text.len(), |n| at.end + n);
    let words = |part: &str| -> Vec<Range<usize>> {
        pieces(part).into_iter().filter(|piece| piece.what == What::Word).map(|piece| piece.at).collect()
    };
    let (before, after) = (&text[from..at.start], &text[at.end..to]);
    let start = words(before).iter().rev().nth(AROUND - 1).map_or(0, |word| word.start);
    let end = words(after).get(AROUND - 1).map_or(after.len(), |word| word.end);
    [before[start..].to_owned(), after[..end].to_owned()]
}

/// Every odd word of these texts, in order.
fn odd(texts: &[String], own: &Own) -> Vec<Suspect> {
    let mut all = Vec::new();
    for text in texts {
        for mark in Speller::english().check(text, own) {
            let [before, after] = around(text, &mark.at);
            all.push(Suspect::new([before, text[mark.at].to_owned(), after], mark.kind == Kind::WrongWord));
        }
    }
    all
}

/// One that is there all the time is only asked about now and then.
fn some_of_each(all: &[Suspect]) -> Vec<Suspect> {
    let mut times: HashMap<String, usize> = HashMap::new();
    all.iter().for_each(|one| *times.entry(one.word.to_lowercase()).or_default() += 1);
    let (mut seen, mut ids) = (HashMap::<String, usize>::new(), HashSet::new());
    let some = all.iter().filter(|one| {
        let word = one.word.to_lowercase();
        let every = times[&word].div_ceil(SAME);
        let n = seen.entry(word).or_default();
        *n += 1;
        (*n - 1).is_multiple_of(every) && ids.insert(one.id.clone())
    });
    some.cloned().collect()
}

/// The words somebody uses the most, but for the short ones.
fn often(texts: &[String], own: &Own) -> Vec<String> {
    let mut times: HashMap<String, u32> = HashMap::new();
    for text in texts {
        for piece in pieces(text).into_iter().filter(|piece| piece.what == What::Word) {
            let word = text[piece.at].replace('’', "'");
            if word.chars().count() > 3 && Speller::english().check(&word, own).is_empty() {
                let small = if Speller::english().is_word(&word) { word.to_lowercase() } else { word };
                *times.entry(small).or_default() += 1;
            }
        }
    }
    let mut all: Vec<(String, u32)> = times.into_iter().filter(|(_, times)| *times > 1).collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all.into_iter().take(LISTED).map(|(word, _)| word).collect()
}

fn write(folder: &Path, name: &str, lines: impl IntoIterator<Item = String>) -> io::Result<()> {
    let mut text = String::new();
    for line in lines {
        text.push_str(&line);
        text.push('\n');
    }
    fs::write(folder.join(name), text)
}

fn find(library: &Library, folder: &Path) -> Result<()> {
    let spelling = library.spelling()?;
    let own = Vocabulary::new(Vocabulary::read(library), &spelling).own;
    let chats = library.chats()?;
    let mut list = chats.list()?;
    list.sort_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)));
    let mut texts = Vec::new();
    for chat in &list {
        texts.extend(chats.said(&chat.id)?.into_iter().filter(|(yours, _)| *yours).map(|(_, text)| text));
    }

    let all = odd(&texts, &own);
    let (older, newest) = all.split_at(all.len() - all.len() / 5);
    let [suspects, held_back] = [older, newest].map(some_of_each);
    fs::create_dir_all(folder)?;
    write(folder, SUSPECTS, suspects.iter().map(Suspect::line))?;
    write(folder, HELD_BACK, held_back.iter().map(Suspect::line))?;
    let fixes = spelling.fixes();
    write(folder, FIXED, fixes.map(|fix| json!({ "typed": fix.typed, "meant": fix.meant }).to_string()))?;
    let words = often(&texts, &own);
    write(folder, OFTEN, words.iter().cloned())?;

    println!("{} messages were read, and {} words in them look odd.", texts.len(), all.len());
    println!("{SUSPECTS}: {}, none of them more than {SAME} times", suspects.len());
    println!("{HELD_BACK}: {}, the newest ones, for the test", held_back.len());
    println!("{FIXED}: {} slips that are known already", spelling.fixes().count());
    println!("{OFTEN}: {} words that are used the most", words.len());
    println!("Now it is the AI's turn: give it tools/spelling/BRIEF.md.");
    Ok(())
}

fn read(folder: &Path, name: &str) -> Result<Vec<Suspect>> {
    let text =
        fs::read_to_string(folder.join(name)).map_err(|_| format!("There is no {name} yet. Start with `find`."))?;
    let lines = text.lines().map(|line| serde_json::from_str(line).ok().as_ref().and_then(Suspect::read));
    lines.collect::<Option<_>>().ok_or_else(|| format!("{name} was changed. Start again with `find`.").into())
}

/// All that the AI said.
#[derive(Debug, Default)]
struct Answers {
    /// What each odd word was meant to be, by its id.
    meant: HashMap<String, String>,
    /// What was typed and what was meant, made up, and where that is.
    made_up: Vec<([String; 2], String)>,
    /// What can't be used, and why.
    useless: BTreeMap<&'static str, Vec<String>>,
}

/// One line of an answer.
enum Answer {
    Meant { id: String, meant: String },
    MadeUp([String; 2]),
}

/// One or two words with nothing else around them.
fn words(text: &str) -> Option<String> {
    let text = text.trim().replace('’', "'");
    let is_word = |word: &str| {
        let found = pieces(word);
        found.len() == 1 && found[0].what == What::Word && found[0].at == (0..word.len())
    };
    let all: Vec<&str> = text.split_whitespace().collect();
    ((1..=2).contains(&all.len()) && all.iter().all(|word| is_word(word))).then(|| all.join(" "))
}

fn answer(line: &str) -> std::result::Result<Answer, &'static str> {
    let line: Value = serde_json::from_str(line).map_err(|_| "it is no JSON")?;
    let text = |key: &str| line.get(key).and_then(Value::as_str);
    let meant = text("meant").ok_or("it says nothing under “meant”")?;
    if let Some(id) = text("id") {
        // What is right as it is may have something odd in it, so that is looked at beside its word.
        return Ok(Answer::Meant { id: id.to_owned(), meant: meant.trim().replace('’', "'") });
    }
    let typed = text("typed").ok_or("it has neither “id” nor “typed”")?;
    let one = words(typed).filter(|typed| !typed.contains(' ')).ok_or("what was typed isn't one word")?;
    Ok(Answer::MadeUp([one, words(meant).ok_or("what was meant isn't one word or two")?]))
}

fn answers(folder: &Path) -> Result<Answers> {
    let mut all = Answers::default();
    let mut files: Vec<String> = fs::read_dir(folder)?
        .filter_map(|file| file.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with(ANSWERS) && name.ends_with(".jsonl"))
        .collect();
    files.sort();
    let mut seen = HashSet::new();
    for name in files {
        let text = fs::read_to_string(folder.join(&name))?;
        for (n, line) in text.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
            let place = format!("{name}:{}", n + 1);
            match answer(line) {
                Ok(Answer::Meant { id, meant }) => _ = all.meant.insert(id, meant),
                Ok(Answer::MadeUp(pair)) => {
                    if seen.insert(pair.clone().map(|word| word.to_lowercase())) {
                        all.made_up.push((pair, place));
                    }
                }
                Err(why) => all.useless.entry(why).or_default().push(place),
            }
        }
    }
    Ok(all)
}

/// What came of it when somebody looked at an odd word.
#[derive(Clone, Debug, PartialEq)]
enum Verdict {
    /// It is right, and written like this.
    Right(String),
    Meant(String),
}

impl Answers {
    /// What was said about these.
    fn verdicts<'s>(&mut self, suspects: &'s [Suspect], own: &Own) -> Vec<(&'s Suspect, Verdict)> {
        let is_right = |one: &Suspect, meant: &str| one.word.replace('’', "'").to_lowercase() == meant.to_lowercase();
        let said: Vec<(&Suspect, String)> =
            suspects.iter().filter_map(|one| Some((one, self.meant.get(&one.id)?.clone()))).collect();
        let right = said.iter().filter(|(one, meant)| is_right(one, meant)).map(|(_, meant)| (&**meant, 1));
        let known = own.clone().words(right, 1000);
        let mut all = Vec::new();
        for (one, meant) in said {
            // However far off it is, whoever read what stands around it knows better.
            let verdict = if is_right(one, &meant) {
                Ok(Verdict::Right(meant))
            } else {
                match words(&meant) {
                    Some(meant) if is_misspelled(&meant, &known) => Err("what was meant is no word either"),
                    Some(meant) => Ok(Verdict::Meant(meant)),
                    None => Err("what was meant isn't one word or two"),
                }
            };
            match verdict {
                Ok(verdict) => all.push((one, verdict)),
                Err(why) => self.useless.entry(why).or_default().push(one.id.clone()),
            }
        }
        all
    }

    /// Slips that were made up and that are worth something: somebody may make them, and the speller doesn't know yet
    /// what is meant. Says as well how many it did know.
    fn worth(&mut self, own: &Own) -> (Vec<[String; 2]>, usize) {
        let speller = Speller::english();
        let (mut missed, mut knew) = (Vec::new(), 0);
        for (pair, place) in std::mem::take(&mut self.made_up) {
            let [typed, meant] = &pair;
            let together = meant.replace(' ', "");
            let why = if is_misspelled(meant, own) {
                "it was made up, and what was meant is no word either"
            } else if !is_misspelled(typed, own) {
                "it was made up, and what was typed is a word of its own"
            } else if !typed.eq_ignore_ascii_case(&together) && !speller.is_slip(typed, &together) {
                "it was made up, and nobody slips from the one to the other"
            } else {
                match speller.suggest(typed, &(0..typed.len()), own).first() {
                    Some(guess) if speller.is_same(guess, meant) => knew += 1,
                    _ => missed.push(pair),
                }
                continue;
            };
            self.useless.entry(why).or_default().push(place);
        }
        (missed, knew)
    }
}

fn is_misspelled(text: &str, own: &Own) -> bool {
    Speller::english().check(text, own).iter().any(|mark| mark.kind == Kind::Misspelled)
}

/// Something that can be learned.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Words,
    Slips,
    MadeUp,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::Words => "their words",
            Self::Slips => "their slips",
            Self::MadeUp => "made-up slips",
        }
    }
}

/// What odd words teach.
#[derive(Clone, Debug, Default)]
struct Lesson {
    /// Words that are right after all, by what they are when they are small, and places where one is.
    words: BTreeMap<String, String>,
    left: Vec<[String; 3]>,
    /// What was typed and what was meant, and how often.
    slips: BTreeMap<[String; 2], u32>,
    made_up: Vec<[String; 2]>,
}

impl Lesson {
    fn learn(&mut self, verdicts: &[(&Suspect, Verdict)]) {
        for (one, verdict) in verdicts {
            match verdict {
                Verdict::Right(_) if one.is_word => self.left.push(between(&one.text(), &one.at()).map(str::to_owned)),
                Verdict::Right(word) => {
                    // One that was ever small only had a capital because a sentence began with it.
                    let written = self.words.entry(word.to_lowercase()).or_insert_with(|| word.clone());
                    if !word.contains(char::is_uppercase) {
                        written.clone_from(word);
                    }
                }
                Verdict::Meant(meant) => *self.slips.entry([one.word.clone(), meant.clone()]).or_default() += 1,
            }
        }
    }

    /// Tells the speller this part of it.
    fn tell(&self, part: Part, spelling: &mut Spelling) {
        match part {
            Part::Words => {
                self.words.values().for_each(|word| _ = spelling.add(word));
                self.left.iter().for_each(|three| _ = spelling.leave(three.each_ref().map(String::as_str)));
            }
            Part::Slips => {
                self.slips.iter().for_each(|([typed, meant], times)| spelling.note_times(typed, meant, *times));
            }
            Part::MadeUp => spelling.make_up(self.made_up.iter().map(|slip| slip.each_ref().map(String::as_str))),
        }
    }
}

/// How the speller does on odd words that somebody looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Score {
    /// Misspelled words: how many there are, for how many the right one comes first, and for how many it is offered.
    misspelled: usize,
    first: usize,
    offered: usize,
    /// Words in the wrong place, and how many of them are found.
    misplaced: usize,
    found: usize,
    /// Words that are right, and how many are marked all the same.
    right: usize,
    marked: usize,
}

impl Score {
    fn of(verdicts: &[(&Suspect, Verdict)], own: &Own) -> Self {
        let speller = Speller::english();
        let mut all = Self::default();
        for (one, verdict) in verdicts {
            let (text, at) = (one.text(), one.at());
            let is_marked = speller.check(&text, own).iter().any(|mark| mark.at == at);
            match verdict {
                Verdict::Right(_) => (all.right, all.marked) = (all.right + 1, all.marked + usize::from(is_marked)),
                Verdict::Meant(_) if one.is_word => {
                    (all.misplaced, all.found) = (all.misplaced + 1, all.found + usize::from(is_marked));
                }
                Verdict::Meant(meant) => {
                    let guesses = if is_marked { speller.suggest(&text, &at, own) } else { Vec::new() };
                    let place = guesses.iter().position(|guess| speller.is_same(guess, meant));
                    all.misspelled += 1;
                    all.first += usize::from(place == Some(0));
                    all.offered += usize::from(place.is_some());
                }
            }
        }
        all
    }

    /// Whether this is no worse in anything that matters.
    fn holds(&self, before: &Self) -> bool {
        self.first >= before.first && self.offered >= before.offered && self.found >= before.found
    }
}

/// What was learned, and how that went.
struct Outcome<'s> {
    lesson: Lesson,
    /// How it does by itself, and with one part after the other. Those that make it worse are left out.
    before: Score,
    scores: Vec<(Part, Score, bool)>,
    /// What was said about all of them, the older ones first.
    said: Vec<(&'s Suspect, Verdict)>,
    /// How many slips that were made up it knew by itself.
    knew: usize,
}

/// Learns from the older ones, and tries that on the newest.
fn study<'s>(
    read: &Own,
    spelling: &Spelling,
    suspects: &'s [Suspect],
    test: &'s [Suspect],
    answers: &mut Answers,
) -> Outcome<'s> {
    let own = |spelling: &Spelling| Vocabulary::new(read.clone(), spelling).own;
    let known = own(spelling);
    let (older, newest) = (answers.verdicts(suspects, &known), answers.verdicts(test, &known));
    // One that was made is worth more than one that was made up.
    let made: HashSet<String> = older.iter().map(|(one, _)| one.word.to_lowercase()).collect();
    answers.made_up.retain(|([typed, _], _)| !made.contains(&typed.to_lowercase()));
    let mut lesson = Lesson::default();
    lesson.learn(&older);
    // Whatever it was told before may come from the test, so it begins with nothing.
    let mut told = Spelling::default();
    [Part::Words, Part::Slips].iter().for_each(|part| lesson.tell(*part, &mut told));
    let knew;
    (lesson.made_up, knew) = answers.worth(&own(&told));

    let mut told = Spelling::default();
    let before = Score::of(&newest, &own(&told));
    let (mut best, mut scores) = (before, Vec::new());
    for part in [Part::Words, Part::Slips, Part::MadeUp] {
        let mut more = told.clone();
        lesson.tell(part, &mut more);
        let score = Score::of(&newest, &own(&more));
        let holds = score.holds(&best);
        scores.push((part, score, holds));
        if holds {
            (told, best) = (more, score);
        }
    }
    // After the test it learns from that as well.
    lesson.learn(&newest);
    Outcome { lesson, before, scores, said: [older, newest].concat(), knew }
}

/// What a library taught the speller and what that still gets wrong when it knows nobody, the most common slips first.
/// A line says what was typed, what is right and what the speller makes of it, and what stands around a word that is
/// only marked for its place. Those in [`THEIRS`] are left out, whatever the speller makes of them by now.
fn lacking(folder: &Path, taught: &Spelling) -> Vec<String> {
    let (speller, nobody) = (Speller::english(), Own::default());
    let words = taught.words().map(|word| (word, word));
    let mut slips: Vec<_> = taught.fixes().chain(taught.made_up()).collect();
    slips.sort_by_key(|slip| std::cmp::Reverse(slip.times));
    let slips = slips.into_iter().map(|slip| (slip.typed, slip.meant));
    let unknown = words.chain(slips).filter(|(typed, _)| is_misspelled(typed, &nobody)).filter_map(|(typed, right)| {
        // Names are nobody else's business.
        let is_name = right.contains(char::is_uppercase) && is_misspelled(right, &nobody);
        let says = speller.guess(typed, &nobody).into_iter().next().unwrap_or_default();
        (!is_name && !speller.is_same(&says, right)).then(|| [typed, right, &says].join("\t"))
    });
    let marked = taught.left().filter_map(|[before, word, after]| {
        let text = [before, word, after].join(" ");
        let at = before.len() + 1..before.len() + 1 + word.len();
        let is_marked = speller.check(&text, &nobody).iter().any(|mark| mark.at == at);
        is_marked.then(|| [word, word, "marked", text.trim()].join("\t"))
    });
    let place = |line: &str| {
        let row: Vec<&str> = line.split('\t').enumerate().filter(|(n, _)| *n != 2).map(|(_, text)| text).collect();
        row.join("\t").to_lowercase()
    };
    let mut seen: HashSet<String> =
        fs::read_to_string(folder.join(THEIRS)).unwrap_or_default().lines().map(place).collect();
    unknown.chain(marked).filter(|line| seen.insert(place(line))).collect()
}

fn table(outcome: &Outcome) -> String {
    let all = outcome.before;
    let rows = [
        format!("{} misspelled words: the right one comes first", all.misspelled),
        "the right one is offered".into(),
        format!("{} words in the wrong place: still found", all.misplaced),
        format!("{} words that are right: marked all the same", all.right),
    ];
    let counts = |score: &Score| [score.first, score.offered, score.found, score.marked];
    let mut text = format!("{:>52}{:>17}", "", "by itself");
    outcome.scores.iter().for_each(|(part, _, _)| text += &format!("{:>17}", format!("+ {}", part.name())));
    for (n, name) in rows.iter().enumerate() {
        text += &format!("\n{name:>52}{:>17}", counts(&all)[n]);
        outcome.scores.iter().for_each(|(_, score, _)| text += &format!("{:>17}", counts(score)[n]));
    }
    for (part, _, _) in outcome.scores.iter().filter(|(_, _, holds)| !holds) {
        text += &format!("\nWith {} it is worse, so that is left out.", part.name());
    }
    if all.misspelled < FEW {
        text += "\nThat isn't many misspelled words, so one more or less may be luck.";
    }
    text
}

/// What the Mac's own checker makes of the misspelled ones, if there is one to ask.
fn mac(folder: &Path, verdicts: &[(&Suspect, Verdict)]) -> Option<String> {
    let speller = Speller::english();
    let wide = |text: &str| text.encode_utf16().count();
    let (mut cases, mut twins) = (Vec::new(), serde_json::Map::new());
    for (one, verdict) in verdicts.iter().filter(|(one, _)| !one.is_word) {
        let Verdict::Meant(meant) = verdict else { continue };
        cases.push(json!([one.text(), wide(&one.before), wide(&one.word), meant, 1]));
        if let Some(british) = spell(meant).and_then(|letters| speller.words.british(&letters)) {
            twins.insert(meant.to_lowercase(), letters::write(british).into());
        }
    }
    let file = folder.join("for-the-mac.json");
    fs::write(&file, json!({ "sentences": cases, "twins": twins }).to_string()).ok()?;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/spelling/mac.js");
    let ran = Command::new("osascript").args(["-l", "JavaScript"]).arg(script).arg(&file).arg("sentences").output();
    let _ = fs::remove_file(file);
    ran.ok().filter(|ran| ran.status.success()).and_then(|ran| String::from_utf8(ran.stdout).ok())
}

fn judge(library: &Library, folder: &Path, keep: bool) -> Result<()> {
    let (suspects, test) = (read(folder, SUSPECTS)?, read(folder, HELD_BACK)?);
    let mut answers = answers(folder)?;
    let answered = |all: &[Suspect]| all.iter().filter(|one| answers.meant.contains_key(&one.id)).count();
    let (said, tested) = (answered(&suspects), answered(&test));
    println!("Answered: {said} of {} odd words, and {tested} of {} for the test.", suspects.len(), test.len());
    if keep && tested * 2 < test.len() {
        return Err(
            format!("Nothing was kept: {HELD_BACK} has to be answered first, or nobody knows if it helps.").into()
        );
    }

    let mut spelling = library.spelling()?;
    let read = Vocabulary::read(library);
    let outcome = study(&read, &spelling, &suspects, &test, &mut answers);
    let lesson = &outcome.lesson;
    let missed = lesson.made_up.len();
    if missed + outcome.knew > 0 {
        let line = |[typed, meant]: &[String; 2]| json!({ "typed": typed, "meant": meant }).to_string();
        write(folder, MISSED, lesson.made_up.iter().map(line))?;
        println!("Made up: {} slips. The speller knew {} by itself.", missed + outcome.knew, outcome.knew);
        println!("The other {missed} are in {MISSED}.");
    }
    for (why, places) in &answers.useless {
        let some = places.iter().take(5).map(String::as_str).collect::<Vec<_>>().join(", ");
        println!("Not used: {}, because {why} ({some}{})", places.len(), if places.len() > 5 { ", …" } else { "" });
    }
    if tested > 0 {
        println!("\nThe newest ones, which nothing here was learned from:\n{}", table(&outcome));
    }
    // By itself it has learned from none of them, so for that they all count.
    let own = Vocabulary::new(read, &Spelling::default()).own;
    let all = Score::of(&outcome.said, &own);
    if all.misspelled > 0 {
        println!(
            "\nAll {} misspelled words, by itself: the right one first for {}, and offered for {}.",
            all.misspelled, all.first, all.offered
        );
        if let Some(mac) = mac(folder, &outcome.said) {
            println!("The Mac's own checker on the same ones:\n{}", mac.trim_end());
        }
    }
    if keep {
        let mut kept = Vec::new();
        for (part, _, _) in outcome.scores.iter().filter(|(_, _, holds)| *holds) {
            lesson.tell(*part, &mut spelling);
            kept.push(match part {
                Part::Words => format!("{} words", lesson.words.len()),
                Part::Slips => format!("{} slips", lesson.slips.len()),
                Part::MadeUp => format!("{missed} made-up slips"),
            });
        }
        library.save_spelling(&spelling)?;
        println!("\nKept in spelling.json: {}.", if kept.is_empty() { "nothing".into() } else { kept.join(", ") });
        println!("WackChatter knows it once it is started again.");
    }

    // All that it was ever taught here counts, and not only what is new.
    [Part::Words, Part::Slips, Part::MadeUp].iter().for_each(|part| lesson.tell(*part, &mut spelling));
    let lacking = lacking(folder, &spelling);
    write(folder, LACKING, lacking.iter().cloned())?;
    match lacking.len() {
        0 => println!("\nThe speller itself has all of this as well, but for what is only theirs."),
        n => {
            println!("\nNOT DONE YET: the speller itself still gets {n} of these wrong for everybody else.");
            println!("They are in {LACKING}. The end of tools/spelling/BRIEF.md says how they get into it.");
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    // Another folder can be named after it, to try this out.
    let folder = std::env::args()
        .nth(2)
        .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/my-slips"), std::path::PathBuf::from);
    let library = || -> Result<Library> {
        let place = Whereabouts::find().ok_or("There is no library. Say which one in WACKCHATTER_LIBRARY.")?;
        Ok(Library::open(place.root())?)
    };
    let done = match std::env::args().nth(1).as_deref() {
        Some("find") => library().and_then(|library| find(&library, &folder)),
        Some("try") => library().and_then(|library| judge(&library, &folder, false)),
        Some("learn") => library().and_then(|library| judge(&library, &folder, true)),
        _ => Err("Say what to do: find, try or learn.".into()),
    };
    if let Err(error) = done {
        eprintln!("{error}");
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use wackchatter_library::sample;
    use wackchatter_story::chat::{Chat, Message, Swipe};

    use super::*;

    /// A made-up library where somebody says all this, one after the other, and whatever else goes with it.
    fn said(texts: &[&str]) -> (tempfile::TempDir, Library) {
        let folder = tempfile::tempdir().unwrap();
        sample::write(&folder.path().join("library"), false).unwrap();
        let library = Library::open(folder.path().join("library")).unwrap();
        let mut chats = library.chats().unwrap();
        let of = chats.get(sample::LAMP_ROOM).unwrap().unwrap();
        let message = |(n, text): (usize, &&str)| Message::new(format!("n{n}"), "Sam", true, Swipe::new(*text, "now"));
        let messages = texts.iter().enumerate().map(message).collect();
        // The newest there is.
        chats.create(&Chat { id: "new".into(), created: i64::MAX / 2, messages, ..of }).unwrap();
        (folder, library)
    }

    fn lines(folder: &Path, name: &str) -> Vec<Value> {
        let text = fs::read_to_string(folder.join(name)).unwrap();
        text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    fn put(folder: &Path, name: &str, lines: &[Value]) {
        write(folder, name, lines.iter().map(Value::to_string)).unwrap();
    }

    /// What they say in eight messages, with what they meant by each odd word.
    const SAID: [&str; 8] = [
        "The gremlock definately waits on the stairs, and I raise the lamp.",
        "On ocasion the bannister creaks.\nThe gremlock is old, and Mira knows it.",
        "They lost there way in the fog. We should help.",
        "I definately heard it. Orsolya writes that down.",
        "Is it alot of water? The stairs are wet.",
        "Your the one who knows the lamp, Mira.",
        "The gremlock is definately awake now.",
        "I beleive the stair is counting us.",
    ];
    const MEANT: [(&str, &str); 7] = [
        ("definately", "definitely"),
        ("ocasion", "occasion"),
        ("there", "their"),
        ("alot", "a lot"),
        ("Your", "You're"),
        ("beleive", "believe"),
        ("gremlock", "gremlock"),
    ];

    #[test]
    fn odd_words_come_with_a_few_around_them() {
        let text = "One.\nTwo three, four five six seven eight ocasion nine ten.\nEleven.";
        let at = text.find("ocasion").unwrap();
        let [before, after] = around(text, &(at..at + 7));
        assert_eq!([&*before, &*after], ["three, four five six seven eight ", " nine ten."]);
        let one = Suspect::new([before, "ocasion".into(), after], false);
        assert_eq!(&one.text()[one.at()], "ocasion");
        assert_eq!(Suspect::read(&serde_json::from_str(&one.line()).unwrap()), Some(one));
    }

    #[test]
    fn a_word_that_is_odd_all_the_time_is_asked_about_now_and_then() {
        let texts: Vec<String> = (0..100).map(|n| format!("The gremlock is here, {n}. Teh end.")).collect();
        let all = some_of_each(&odd(&texts[..60], &Own::default()));
        let count = |word: &str| all.iter().filter(|one| one.word == word).count();
        assert_eq!((count("gremlock"), count("Teh")), (SAME, SAME));
        assert_eq!(some_of_each(&odd(&vec![texts[0].clone(); 9], &Own::default())).len(), 2, "each is there once");
    }

    #[test]
    fn answers_are_words_or_they_are_useless() {
        for (line, why) in [
            ("{", "it is no JSON"),
            ("{}", "it says nothing under “meant”"),
            (r#"{ "meant": "the" }"#, "it has neither “id” nor “typed”"),
            (r#"{ "typed": "teh dog", "meant": "the dog" }"#, "what was typed isn't one word"),
            (r#"{ "typed": "teh", "meant": "the dog barks" }"#, "what was meant isn't one word or two"),
            (r#"{ "typed": "teh", "meant": "the!" }"#, "what was meant isn't one word or two"),
        ] {
            assert_eq!(answer(line).err(), Some(why), "{line}");
        }
        assert!(
            matches!(answer(r#"{ "typed": "dont", "meant": "don’t" }"#), Ok(Answer::MadeUp([_, two])) if two == "don't")
        );
        assert_eq!(words(" a  lot ").as_deref(), Some("a lot"));
    }

    #[test]
    fn the_brief_asks_for_what_is_read_here() {
        let brief = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/spelling/BRIEF.md")).unwrap();
        let blocks: Vec<Vec<&str>> =
            brief.split("```json\n").skip(1).map(|rest| rest.split("```").next().unwrap().lines().collect()).collect();
        let [suspects, answers, made_up] = &blocks[..] else { panic!("{blocks:?}") };
        for (suspect, said) in suspects.iter().zip(answers) {
            let suspect = Suspect::read(&serde_json::from_str(suspect).unwrap()).unwrap();
            assert!(matches!(answer(said), Ok(Answer::Meant { id, .. }) if id == suspect.id), "{said}");
            let marks = Speller::english().check(&suspect.text(), &Own::default());
            assert!(marks.iter().any(|mark| mark.at == suspect.at()), "{suspect:?} looks odd");
        }
        assert!(made_up.iter().all(|line| matches!(answer(line), Ok(Answer::MadeUp(_)))));
        for file in [SUSPECTS, HELD_BACK, FIXED, OFTEN, MISSED, LACKING, THEIRS] {
            assert!(brief.contains(&format!("`{file}`")), "{file}");
        }
    }

    #[test]
    fn it_learns_what_somebody_means() {
        let (folder, library) = said(&SAID);
        let slips = folder.path().join("slips");
        assert!(judge(&library, &slips, false).is_err(), "nothing was looked for yet");
        find(&library, &slips).unwrap();
        let (suspects, test) = (lines(&slips, SUSPECTS), lines(&slips, HELD_BACK));
        let odd: Vec<&str> = suspects.iter().chain(&test).map(|line| line["word"].as_str().unwrap()).collect();
        for (word, _) in MEANT {
            assert!(odd.contains(&word), "{word} looks odd: {odd:?}");
        }
        assert!(!test.is_empty() && !odd.contains(&"Orsolya"));
        assert!(fs::read_to_string(slips.join(OFTEN)).unwrap().lines().any(|word| word == "stairs"));

        let answer = |line: &Value| {
            let meant = MEANT.iter().find(|(word, _)| line["word"] == *word).map_or(&line["word"], |_| &Value::Null);
            let known = MEANT.iter().find(|(word, _)| line["word"] == *word).map(|(_, meant)| json!(meant));
            json!({ "id": line["id"], "meant": known.unwrap_or_else(|| meant.clone()) })
        };
        put(&slips, "answers-1.jsonl", &suspects.iter().map(answer).collect::<Vec<_>>());
        let made_up = [
            json!({ "typed": "occaison", "meant": "occasion" }),
            json!({ "typed": "stiars", "meant": "stirs" }),
            json!({ "typed": "stiars", "meant": "stirs" }),
            json!({ "typed": "from", "meant": "form" }),
            json!({ "typed": "xylophone", "meant": "stairs" }),
            json!({ "typed": "stiarz", "meant": "stiars" }),
        ];
        put(&slips, "answers-2.jsonl", &made_up);

        judge(&library, &slips, false).unwrap();
        assert_eq!(lines(&slips, MISSED), [json!({ "typed": "stiars", "meant": "stirs" })], "the other is known");
        let lacking = || fs::read_to_string(slips.join(LACKING)).unwrap();
        assert!(
            lacking().contains("gremlock\tgremlock\t") && lacking().contains("stiars\tstirs\tstairs"),
            "{}",
            lacking()
        );
        assert!(!lacking().contains("definately"), "everybody has that");
        assert!(judge(&library, &slips, true).is_err(), "the test comes first");
        assert_eq!(library.spelling().unwrap(), Spelling::default(), "nothing is kept without it");

        put(&slips, "answers-3.jsonl", &test.iter().map(answer).collect::<Vec<_>>());
        judge(&library, &slips, true).unwrap();
        let spelling = library.spelling().unwrap();
        assert_eq!(spelling.words().collect::<Vec<_>>(), ["gremlock"]);
        let fixes: HashMap<&str, (&str, u32)> =
            spelling.fixes().map(|fix| (fix.typed, (fix.meant, fix.times))).collect();
        assert_eq!((fixes["definately"], fixes["alot"]), (("definitely", 3), ("a lot", 1)));
        assert_eq!((fixes["there"], fixes["beleive"]), (("their", 1), ("believe", 1)), "from the test as well");
        assert_eq!(spelling.made_up().map(|fix| fix.typed).collect::<Vec<_>>(), ["stiars"]);
        fs::copy(slips.join(LACKING), slips.join(THEIRS)).unwrap();
        judge(&library, &slips, true).unwrap();
        assert_eq!(library.spelling().unwrap(), spelling, "once more makes no difference");
        assert_eq!(lacking(), "", "somebody looked at all of it");
    }

    #[test]
    fn what_only_one_library_knows_is_listed_for_everybody() {
        let folder = tempfile::tempdir().unwrap();
        let mut taught = Spelling::default();
        ["gremlock", "Vaelith", "occasion"].iter().for_each(|word| _ = taught.add(word));
        taught.note("stiars", "stirs");
        // The right one comes first anyway, a name is their business, and a word says nothing without its place.
        for [typed, meant] in [["definately", "definitely"], ["Valeith", "Vaelith"], ["there", "their"]] {
            taught.note(typed, meant);
        }
        taught.note_times("wrods", "woods", 7);
        taught.make_up([["Stiars", "stirs"], ["hosue", "hose"]]);
        taught.leave(["lost", "there", "way"]);
        taught.leave(["over", "there", "now"]);
        let listed = || lacking(folder.path(), &taught);
        let typed =
            |all: &[String]| all.iter().map(|line| line.split('\t').next().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(typed(&listed()), ["gremlock", "wrods", "stiars", "hosue", "there"], "{:?}", listed());
        assert_eq!(listed()[1], "wrods\twoods\twords");
        assert_eq!(listed()[4], "there\tthere\tmarked\tlost there way");

        // Whatever the speller says to it by then, somebody has decided about it.
        let theirs = "gremlock\tgremlock\tsomething else\nthere\tthere\tmarked\tlost there way\nwrods\tworlds\twords\n";
        fs::write(folder.path().join(THEIRS), theirs).unwrap();
        assert_eq!(typed(&listed()), ["wrods", "stiars", "hosue"], "that was about another word");
    }

    #[test]
    fn what_makes_it_worse_is_left_out() {
        let (folder, library) = said(&SAID);
        let slips = folder.path().join("slips");
        find(&library, &slips).unwrap();
        let read = Vocabulary::read(&library);
        let (suspects, test) = (super::read(&slips, SUSPECTS).unwrap(), super::read(&slips, HELD_BACK).unwrap());
        let meant = |one: &Suspect| {
            MEANT
                .iter()
                .find(|(word, _)| *word == one.word)
                .map_or_else(|| one.word.clone(), |(_, meant)| (*meant).into())
        };
        // Whoever said all this takes a slip for a word of theirs, and the test has the same one.
        let mut answers = Answers::default();
        for one in suspects.iter().chain(&test) {
            answers.meant.insert(one.id.clone(), meant(one));
        }
        for one in suspects.iter().filter(|one| one.word == "definately") {
            answers.meant.insert(one.id.clone(), one.word.clone());
        }
        let newest: Vec<Suspect> = suspects.iter().filter(|one| one.word == "definately").take(1).cloned().collect();
        let newest = [Suspect { id: "newest".into(), ..newest[0].clone() }];
        answers.meant.insert("newest".into(), "definitely".into());
        let outcome = study(&read, &Spelling::default(), &suspects, &newest, &mut answers);
        assert_eq!(outcome.scores.iter().map(|(_, _, holds)| *holds).collect::<Vec<_>>(), [false, true, true]);
        assert!(table(&outcome).contains("With their words it is worse"));
        assert_eq!(outcome.before, Score { misspelled: 1, first: 1, offered: 1, ..Score::default() });
    }
}
