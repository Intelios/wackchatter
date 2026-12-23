//! Which entries a chat sets off, and where they go.
//!
//! In rounds. The first looks at what was said, and each one after it also at the entries that
//! came in before, which can mention each other. An entry comes in once, so this ends by itself:
//! the number of rounds is only how far somebody wants it to go.
//!
//! Not done, and each of them could only ever leave an entry out: `sticky`, `cooldown`, `delay`,
//! character filters, triggers and group scoring. An entry kept for a vector search is left out,
//! because SillyTavern never looks for its keys.

use std::collections::HashSet;

use serde_json::Value;

use super::keys::{How, Keys, Said};
use super::{Book, Entry, position};
use crate::chat::Message;
use crate::js;
use crate::prompt::{Injection, Role};
use crate::tokens::Counter;

/// Where a book comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    /// The persona's.
    Persona,
    /// Inside the character's card.
    Card,
    /// One the card names.
    Linked,
    /// One that is on in every chat.
    Everywhere,
}

/// A book to look through.
#[derive(Clone, Copy, Debug)]
pub struct Source<'b> {
    pub owner: Owner,
    pub name: &'b str,
    pub book: &'b Book,
}

/// How lore is looked for, in every chat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How many messages back.
    pub reach: f64,
    /// How much of the context it may fill, in hundredths.
    pub share: f64,
    /// The most tokens it may take, whatever its share is. Nought is no such limit.
    pub cap: f64,
    /// Whether an entry can set off another.
    pub chained: bool,
    pub rounds: f64,
    pub case: bool,
    pub words: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self::read(&Value::Null)
    }
}

impl Settings {
    /// Reads the app's settings, with SillyTavern's defaults for what isn't there.
    pub fn read(stored: &Value) -> Self {
        let number = |key, otherwise| stored.get(key).and_then(Value::as_f64).unwrap_or(otherwise);
        let on = |key, otherwise| stored.get(key).and_then(Value::as_bool).unwrap_or(otherwise);
        Self {
            reach: number("depth", 2.0),
            share: number("budget", 25.0),
            cap: number("budgetCap", 0.0),
            chained: on("recursive", true),
            rounds: number("maxRecursionSteps", 3.0),
            case: on("caseSensitive", false),
            words: on("matchWholeWords", true),
        }
    }

    /// The tokens lore may take of a context this large.
    pub fn budget(&self, context: u64) -> usize {
        // `Math.round`, which goes up from the middle.
        let share = (context as f64 * self.share / 100.0 + 0.5).floor().max(0.0);
        if self.cap > 0.0 { share.min(self.cap) as usize } else { share as usize }
    }

    /// The limit somebody set themselves, if they did.
    pub fn own_cap(&self) -> Option<usize> {
        (self.cap > 0.0).then_some(self.cap as usize)
    }
}

/// An entry, as somebody can look it up.
#[derive(Clone, Debug, PartialEq)]
pub struct Which {
    pub owner: Owner,
    pub book: String,
    pub uid: u64,
    pub label: String,
}

/// An entry that came in.
#[derive(Clone, Debug, PartialEq)]
pub struct Fired {
    pub entry: Which,
    pub text: String,
    pub tokens: usize,
    pub weight: f64,
    pub placement: Placement,
    /// Where it asked to go, when that is no place here.
    pub moved_from: Option<&'static str>,
    pub reason: Reason,
    /// 0 for the chat itself, and one more for each entry that led to it.
    pub round: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Before,
    After,
    Depth(i64, Role),
}

/// Why an entry came in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    Always,
    /// The key was said, and the newest message it was in: how far back, whose, and whether that
    /// was you. `None` for a pattern that spans two of them.
    Said {
        key: String,
        by: Option<(usize, String, bool)>,
    },
    /// Another entry has the key in it.
    Entry {
        key: String,
    },
}

/// An entry that didn't come in.
#[derive(Clone, Debug, PartialEq)]
pub struct Skipped {
    pub entry: Which,
    pub why: Why,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Off,
    Empty,
    /// Only ever found by a vector search, which there is none of.
    Vectorized,
    /// It takes this many tokens, and there was no room left.
    NoRoom(usize),
    Chance,
    /// Another from its group came in.
    Group,
    /// It waits for a later round.
    Waiting,
}

/// What the books had to say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lore {
    pub before: String,
    pub after: String,
    pub depths: Vec<Injection>,
    /// The heaviest first.
    pub fired: Vec<Fired>,
    pub skipped: Vec<Skipped>,
    /// What counts towards the budget: an entry can say it doesn't.
    pub tokens: usize,
    /// Something was left out for want of room.
    pub full: bool,
}

/// What to look for, and in what.
#[derive(Clone, Debug)]
pub struct Search<'a> {
    /// Of two entries that weigh the same, the one from the earlier book goes nearer the chat.
    pub sources: &'a [Source<'a>],
    /// Oldest first.
    pub messages: &'a [Message],
    pub settings: Settings,
    /// Whether the prompt will say who said what.
    pub names: bool,
    /// Keeps chance on one answer: the same reply asked for again has the same lore.
    pub seed: String,
    pub counter: &'a Counter,
}

/// An entry that may still come in.
struct Candidate<'a> {
    entry: &'a Entry,
    source: &'a Source<'a>,
    how: How,
    reach: f64,
    /// The first round it can come in.
    from: f64,
    done: bool,
}

impl Candidate<'_> {
    fn which(&self) -> Which {
        Which {
            owner: self.source.owner,
            book: self.source.name.to_owned(),
            uid: self.entry.uid(),
            label: self.entry.label(),
        }
    }

    fn weight(&self) -> f64 {
        self.entry.number("order")
    }

    fn groups(&self) -> impl Iterator<Item = &str> {
        self.entry.text("group").split(',').map(js::trim).filter(|group| !group.is_empty())
    }
}

impl Search<'_> {
    /// Finds what the chat sets off, in no more than `room` tokens. Without one, everything.
    pub fn run(&self, room: Option<usize>) -> Lore {
        let mut lore = Lore::default();
        let mut candidates = self.candidates(&mut lore.skipped);
        let mut said = Said::new(self.messages, self.names);
        let mut keys = Keys::default();
        let mut dice = Dice::new(&self.seed);
        // Groups that have had their one entry.
        let mut settled = HashSet::<String>::new();
        let mut waited = HashSet::<usize>::new();
        let mut fired: Vec<(usize, Fired)> = Vec::new();
        let rounds = if self.settings.chained { self.settings.rounds.max(1.0) } else { 1.0 };

        for round in (0..).take_while(|round| f64::from(*round) < rounds) {
            let mut hits: Vec<(usize, Reason)> = Vec::new();
            for (at, candidate) in candidates.iter().enumerate() {
                let entry = candidate.entry;
                // Once there is no room, only those that don't count can come in.
                if candidate.done || (lore.full && !entry.flag("ignoreBudget")) {
                    continue;
                }
                if round > 0 && entry.flag("excludeRecursion") {
                    continue;
                }
                if candidate.from > f64::from(round) {
                    if waited.insert(at) {
                        lore.skipped.push(Skipped { entry: candidate.which(), why: Why::Waiting });
                    }
                    continue;
                }
                if entry.flag("constant") {
                    if round == 0 {
                        hits.push((at, Reason::Always));
                    }
                    continue;
                }
                let Some(text) = said.within(candidate.reach) else { continue };
                let Some(key) = keys.first(&text, &entry.texts("key"), candidate.how) else { continue };
                if entry.flag("selective") && !keys.second(&text, entry, candidate.how) {
                    continue;
                }
                let key = key.to_owned();
                hits.push((at, if round == 0 { Reason::Said { key, by: None } } else { Reason::Entry { key } }));
            }
            if hits.is_empty() {
                break;
            }

            let losers = one_of_each_group(&hits, &candidates, &settled, &mut dice);
            for &at in &losers {
                lore.skipped.push(Skipped { entry: candidates[at].which(), why: Why::Group });
            }
            let mut mentions = Vec::new();
            for (at, reason) in hits.into_iter().filter(|(at, _)| !losers.contains(at)) {
                let candidate = &mut candidates[at];
                let entry = candidate.entry;
                // Whatever happens next: one that lost its throw doesn't get another every round.
                candidate.done = true;
                if !dice.allows(entry) {
                    lore.skipped.push(Skipped { entry: candidate.which(), why: Why::Chance });
                    continue;
                }
                let text = entry.text("content");
                let tokens = self.counter.text(text);
                if !entry.flag("ignoreBudget") {
                    if lore.full || room.is_some_and(|room| lore.tokens + tokens > room) {
                        lore.full = true;
                        lore.skipped.push(Skipped { entry: candidate.which(), why: Why::NoRoom(tokens) });
                        continue;
                    }
                    lore.tokens += tokens;
                }
                let reason = match reason {
                    Reason::Said { key, .. } => {
                        let by = said.find(candidate.reach, &mut keys, &key, candidate.how);
                        Reason::Said { key, by: by.map(|(back, by)| (back, by.name.clone(), by.yours)) }
                    }
                    other => other,
                };
                let (placement, moved_from) = placement(entry);
                settled.extend(candidate.groups().map(str::to_owned));
                if !entry.flag("preventRecursion") {
                    mentions.push(text);
                }
                let entry = candidate.which();
                let (text, weight) = (text.to_owned(), candidate.weight());
                fired.push((at, Fired { entry, text, tokens, weight, placement, moved_from, reason, round }));
            }
            if mentions.is_empty() {
                break;
            }
            for text in mentions {
                said.add(text);
            }
        }

        // The candidates are in order of weight, whichever round they came in.
        fired.sort_by_key(|(at, _)| *at);
        lore.fired = fired.into_iter().map(|(_, fired)| fired).collect();
        let joined = |wanted| {
            // The heaviest goes last, closest to the chat.
            let texts = lore.fired.iter().rev().filter(|fired| fired.placement == wanted).map(|fired| &*fired.text);
            texts.collect::<Vec<_>>().join("\n")
        };
        lore.before = joined(Placement::Before);
        lore.after = joined(Placement::After);
        let injected = lore.fired.iter().filter_map(|fired| match fired.placement {
            Placement::Depth(depth, role) => {
                Some(Injection { depth, order: fired.weight, role, text: fired.text.clone() })
            }
            _ => None,
        });
        lore.depths = injected.collect();
        lore
    }

    /// Every entry there is, the heaviest first.
    fn candidates(&self, skipped: &mut Vec<Skipped>) -> Vec<Candidate<'_>> {
        let own = |entry: &Entry, field, otherwise| entry.get(field).and_then(Value::as_bool).unwrap_or(otherwise);
        let entries =
            self.sources.iter().flat_map(|source| source.book.entries.values().map(move |entry| (source, entry)));
        let mut candidates: Vec<Candidate> = entries
            .map(|(source, entry)| Candidate {
                entry,
                source,
                how: How {
                    case: own(entry, "caseSensitive", self.settings.case),
                    words: own(entry, "matchWholeWords", self.settings.words),
                },
                reach: entry.get("scanDepth").and_then(Value::as_f64).unwrap_or(self.settings.reach),
                from: match entry.get("delayUntilRecursion") {
                    Some(Value::Bool(true)) => 1.0,
                    Some(Value::Number(round)) => round.as_f64().unwrap_or_default().floor(),
                    _ => 0.0,
                },
                done: false,
            })
            .collect();
        // A stable sort: from the same book they stay in the order of their numbers.
        candidates.sort_by(|a, b| b.weight().total_cmp(&a.weight()));
        candidates.retain(|candidate| {
            let why = if candidate.entry.flag("disable") {
                Why::Off
            } else if candidate.entry.flag("vectorized") {
                Why::Vectorized
            } else if js::trim(candidate.entry.text("content")).is_empty() {
                Why::Empty
            } else {
                return true;
            };
            skipped.push(Skipped { entry: candidate.which(), why });
            false
        });
        candidates
    }
}

/// Where an entry goes, and where it wanted to when that is no place here. Lore in slightly the
/// wrong place is better than lore that is missing.
fn placement(entry: &Entry) -> (Placement, Option<&'static str>) {
    match entry.number("position") as u8 {
        position::AFTER => (Placement::After, None),
        position::AT_DEPTH => {
            let role = match entry.number("role") as u8 {
                1 => Role::User,
                2 => Role::Assistant,
                _ => Role::System,
            };
            (Placement::Depth(entry.number("depth").ceil() as i64, role), None)
        }
        position::NOTE_TOP => (Placement::Before, Some("Author's Note top")),
        position::NOTE_BOTTOM => (Placement::After, Some("Author's Note bottom")),
        position::EXAMPLES_TOP => (Placement::Before, Some("Example messages top")),
        position::EXAMPLES_BOTTOM => (Placement::After, Some("Example messages bottom")),
        position::OUTLET => (Placement::Before, Some("Outlet")),
        _ => (Placement::Before, None),
    }
}

/// Which of the entries that were found lose to another from their group, in the order they do.
///
/// An entry can be in several groups, and losing in one takes it out of all of them. So it
/// matters which is settled first: the one whose first entry was found first.
fn one_of_each_group(
    hits: &[(usize, Reason)],
    candidates: &[Candidate],
    settled: &HashSet<String>,
    dice: &mut Dice,
) -> Vec<usize> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for &(at, _) in hits {
        for group in candidates[at].groups() {
            match groups.iter_mut().find(|(name, _)| *name == group) {
                Some((_, members)) => members.push(at),
                None => groups.push((group, vec![at])),
            }
        }
    }
    let mut losers: Vec<usize> = Vec::new();
    let lose = |losers: &mut Vec<usize>, at| {
        if !losers.contains(&at) {
            losers.push(at);
        }
    };
    for (name, mut members) in groups {
        members.retain(|at| !losers.contains(at));
        if settled.contains(name) {
            members.into_iter().for_each(|at| lose(&mut losers, at));
            continue;
        }
        if members.len() < 2 {
            continue;
        }
        let first = members.iter().copied().find(|&at| candidates[at].entry.flag("groupOverride"));
        let winner = first.unwrap_or_else(|| dice.pick(&members, |at| candidates[at].entry.number("groupWeight")));
        members.into_iter().filter(|&at| at != winner).for_each(|at| lose(&mut losers, at));
    }
    losers
}

/// The numbers 3.3 rolls lore with (mulberry32), so a chat keeps what it had there.
///
/// Every number taken moves on the ones after it. So none is taken where the answer is known, or
/// an entry that always comes in would change what another book picks.
struct Dice(u32);

impl Dice {
    fn new(seed: &str) -> Self {
        Self(js::hash(seed).max(1))
    }

    /// The next one, from 0 up to but not including 1.
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = (self.0 ^ self.0 >> 15).wrapping_mul(1 | self.0);
        t = t.wrapping_add((t ^ t >> 7).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ t >> 14) / 4_294_967_296.0
    }

    /// Whether an entry that comes in only some of the time does now.
    fn allows(&mut self, entry: &Entry) -> bool {
        let chance = entry.number("probability");
        if !entry.flag("useProbability") || chance >= 100.0 {
            return true;
        }
        chance > 0.0 && self.roll() * 100.0 <= chance
    }

    /// One of several by weight, or any of them when none has one.
    fn pick(&mut self, of: &[usize], weight: impl Fn(usize) -> f64) -> usize {
        let weights: Vec<f64> = of.iter().map(|&at| weight(at).max(0.0)).collect();
        let total: f64 = weights.iter().sum();
        if total <= 0.0 {
            return of[((self.roll() * of.len() as f64) as usize).min(of.len() - 1)];
        }
        let roll = self.roll() * total;
        let mut running = 0.0;
        for (&at, weight) in of.iter().zip(weights) {
            running += weight;
            if roll < running {
                return at;
            }
        }
        of[of.len() - 1]
    }
}
