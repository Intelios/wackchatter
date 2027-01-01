//! How people get words wrong, and which words somebody may have meant.
//!
//! A slip is a few letters that somebody typed instead of a few others: `ei` for `ie`, `f` for `ph`, nothing for one of
//! two `s`. Each has a cost, which is how rarely it happens, learned from slips that people really made
//! ([`crate::learn`]). What was meant is the word that is cheapest together with the slips on the way to it: a common
//! word a rare slip away, or a rarer one a common slip away. The search goes down the tree of words letter by letter
//! and leaves out every branch whose cheapest word already costs more than the best it has found.
//!
//! Costs are all in the same unit, twelve to a nat, so that they can be added up.

use crate::letters::{HYPHEN, bare};
use crate::tree::{Entry, Node, Tree};

/// Twelve of these are a nat: something that costs 12 more is e times as rare.
pub const NAT: f32 = 12.0;
/// The longest slip, in letters.
pub const LONGEST: usize = 3;
/// How many bytes one takes.
pub const BYTES: usize = 8;

/// Letters that were typed instead of others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Slip {
    /// What was typed. Letters that aren't there are 0.
    pub typed: [u8; LONGEST],
    pub meant: [u8; LONGEST],
    /// Only at the start of a word, and only at its end.
    pub first: bool,
    pub last: bool,
}

pub fn len(letters: &[u8; LONGEST]) -> usize {
    letters.iter().take_while(|&&letter| letter != 0).count()
}

/// All slips there are costs for, by the first letter that was typed.
#[derive(Clone, Copy, Debug)]
pub struct Slips<'a> {
    /// Where each letter's begin, and then the slips.
    bytes: &'a [u8],
}

const HEAD: usize = 65 * 4;

impl<'a> Slips<'a> {
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    /// Writes them down so that they can be read back.
    pub fn pack(slips: &mut [(Slip, u8)]) -> Vec<u8> {
        slips.sort_unstable();
        let mut bytes = Vec::with_capacity(HEAD + slips.len() * BYTES);
        for letter in 0..65 {
            let before = slips.iter().filter(|(slip, _)| usize::from(slip.typed[0]) < letter).count() as u32;
            bytes.extend(before.to_le_bytes());
        }
        for (slip, cost) in slips {
            bytes.extend(slip.typed);
            bytes.extend(slip.meant);
            bytes.extend([*cost, u8::from(slip.first) | u8::from(slip.last) << 1]);
        }
        bytes
    }

    fn of(self, letter: u8) -> impl Iterator<Item = (Slip, u8)> + 'a {
        let bytes = self.bytes;
        let at = |n: usize| -> usize {
            let place = bytes.get(4 * n..4 * n + 4).and_then(|four| four.try_into().ok());
            HEAD + BYTES * u32::from_le_bytes(place.unwrap_or_default()) as usize
        };
        let (from, to) =
            if bytes.len() < HEAD { (0, 0) } else { (at(usize::from(letter)), at(usize::from(letter) + 1)) };
        bytes.get(from..to).unwrap_or_default().as_chunks::<BYTES>().0.iter().map(|one| {
            let slip = Slip {
                typed: [one[0], one[1], one[2]],
                meant: [one[3], one[4], one[5]],
                first: one[7] & 1 != 0,
                last: one[7] & 2 != 0,
            };
            (slip, one[6])
        })
    }

    pub fn each(self) -> impl Iterator<Item = (Slip, u8)> + 'a {
        (0..64).flat_map(move |letter| self.of(letter))
    }

    /// Those that can have happened at each place of this word, and at its end.
    fn within(self, word: &[u8]) -> Vec<Here> {
        let nothing: Vec<_> = self.of(0).collect();
        (0..=word.len())
            .map(|at| {
                let rest = &word[at..];
                let fits = |slip: &Slip| {
                    let typed = len(&slip.typed);
                    rest.starts_with(&slip.typed[..typed])
                        && (!slip.first || at == 0)
                        && (!slip.last || typed == rest.len())
                };
                let there = rest.first().into_iter().flat_map(|&letter| self.of(letter));
                let mut slips: Vec<One> = there
                    .chain(nothing.iter().copied())
                    .filter(|(slip, _)| fits(slip))
                    .map(|(slip, cost)| One { meant: slip.meant, typed: len(&slip.typed) as u8, cost: cost.into() })
                    .collect();
                slips.sort_unstable_by_key(|one| (one.meant[0], one.cost));
                let mut from = [0; 66];
                for one in &slips {
                    from[usize::from(one.meant[0]) + 1] += 1;
                }
                for n in 1..from.len() {
                    from[n] += from[n - 1];
                }
                Here { slips, from }
            })
            .collect()
    }
}

/// A slip as it is looked for in a word.
#[derive(Clone, Copy, Debug)]
struct One {
    meant: [u8; LONGEST],
    typed: u8,
    cost: u16,
}

/// All that can have happened at one place, by the first letter that was meant, and the likeliest of those first.
struct Here {
    slips: Vec<One>,
    from: [u16; 66],
}

impl Here {
    fn of(&self, letter: u8) -> &[One] {
        &self.slips[usize::from(self.from[usize::from(letter)])..usize::from(self.from[usize::from(letter) + 1])]
    }
}

/// What a slip costs that nobody made yet: another letter, one too many, and one that is missing.
pub(crate) const OTHER: u16 = 126;
const MORE: u16 = 122;
pub(crate) const LESS: u16 = 122;
/// Letters that are the same but for an accent, or one of them has a hyphen too many or too few.
const ACCENT: u16 = 30;
/// How many words are found, and how much more than the best the last of them may cost. The words around it have a say
/// in which of them is the one.
pub const FOUND: usize = 40;
const WORSE: u32 = 85;
/// What the slips in a word may cost for each letter of it. All that is more costs half as much again.
const EACH: u16 = 24;
/// What a word and its slips may cost at first, how much more each time nothing was found, and at most.
const AT_FIRST: u32 = 170;
const MORE_EACH: u32 = 40;
/// At most, by how long the word is: whatever is further off is hardly ever what was meant.
pub fn at_most(letters: usize) -> u32 {
    (150 + 25 * letters as u32).min(380)
}

/// A word that may have been meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub letters: Vec<u8>,
    pub entry: Entry,
    /// What the slips cost, and all of it.
    pub slips: u16,
    pub cost: u32,
}

/// Words that may have been meant by this one, the likeliest first, that cost no more than so much.
pub fn meant(trees: &[&Tree], slips: Slips, word: &[u8], most: u32) -> Vec<Found> {
    let here = slips.within(word);
    // What it costs at least to type a letter too many.
    let each = |one: &One| {
        let more = usize::from(one.typed).checked_sub(len(&one.meant)).filter(|more| *more > 0)?;
        Some(u32::from(one.cost) / more as u32)
    };
    let too_many =
        here.iter().flat_map(|here| &here.slips).filter_map(each).min().unwrap_or(u32::MAX).min(ACCENT.into());
    let mut search = Search {
        word,
        here: &here,
        too_many,
        most: 0,
        found: Vec::new(),
        path: Vec::with_capacity(24),
        been: vec![(0, 0); BEEN],
        steps: 0,
    };
    let mut round = 0;
    let mut goes_to = AT_FIRST.min(most);
    loop {
        search.most = goes_to;
        for tree in trees {
            round += 1;
            search.go(tree, 0, tree.root(), 0, round);
        }
        let enough = search.found.first().map_or(most, |best| most.min(best.cost + WORSE));
        if goes_to >= enough {
            return search.found;
        }
        goes_to = if search.found.is_empty() { (goes_to + MORE_EACH).min(most) } else { enough };
    }
}

/// How many steps it goes at most, which take about 15 ms. Whatever is found later is hardly ever what was meant.
const STEPS: u32 = 100_000;
/// How many places are remembered. One that is forgotten is only looked at again.
const BEEN: usize = 1 << 13;

struct Search<'s> {
    word: &'s [u8],
    here: &'s [Here],
    too_many: u32,
    /// The most that a word may cost this time.
    most: u32,
    found: Vec<Found>,
    path: Vec<u8>,
    /// Where the search was before, and what it cost to come there.
    been: Vec<(u64, u16)>,
    steps: u32,
}

impl Search<'_> {
    /// What a word may cost to be among the best.
    fn bound(&self) -> u32 {
        let last = if self.found.len() < FOUND {
            self.most
        } else {
            self.most.min(self.found[FOUND - 1].cost.saturating_sub(1))
        };
        self.found.first().map_or(last, |best| last.min(best.cost + WORSE))
    }

    fn go(&mut self, tree: &Tree, at: usize, node: Node, cost: u16, round: u64) {
        self.steps += 1;
        if self.steps > STEPS {
            return;
        }
        let place = round << 48 | node.place() << 8 | at as u64;
        let slot = (place.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 51) as usize;
        if self.been[slot].0 == place && self.been[slot].1 <= cost {
            return;
        }
        self.been[slot] = (place, cost);
        if at == self.word.len()
            && let Some(entry) = node.entry()
        {
            self.finds(entry, cost);
        }
        let mut bound = self.bound();
        let next = self.word.get(at).copied();
        let to_go = self.word.len() - at;
        let too_many = self.too_many;
        // What it costs at least to end beyond a node with so many typed letters to go.
        let least = |node: &Node, to_go: usize| u32::from(cost) + node.least_with(to_go, too_many);
        // As it was typed comes first: the sooner a good one is found, the less there is to look at.
        if let Some(letter) = next
            && let Some(under) = tree.step(node, letter)
            && least(&under, to_go - 1) <= bound
        {
            self.path.push(letter);
            self.go(tree, at + 1, under, cost, round);
            self.path.pop();
            bound = self.bound();
        }
        let here = &self.here[at];
        for under in tree.under(node) {
            if u32::from(cost) + u32::from(under.least) >= bound {
                continue;
            }
            let under = *under;
            let so_far = least(&under, to_go.saturating_sub(LONGEST));
            if so_far >= bound {
                continue;
            }
            self.path.push(under.letter);
            for slip in here.of(under.letter) {
                if so_far + u32::from(slip.cost) > bound {
                    break;
                }
                let more = &slip.meant[1..len(&slip.meant)];
                if let Some(end) = tree.walk(under, more)
                    && least(&end, to_go - usize::from(slip.typed)) + u32::from(slip.cost) <= bound
                {
                    self.path.extend(more);
                    self.go(tree, at + usize::from(slip.typed), end, cost + slip.cost, round);
                    self.path.truncate(self.path.len() - more.len());
                    bound = self.bound();
                }
            }
            // Slips nobody made yet.
            let (mut other, mut less) = (OTHER, LESS);
            if next.is_some_and(|next| bare(next) == bare(under.letter)) {
                other = ACCENT;
            }
            if under.letter == HYPHEN {
                less = ACCENT;
            }
            if next.is_some_and(|next| next != under.letter) && least(&under, to_go - 1) + u32::from(other) <= bound {
                self.go(tree, at + 1, under, cost + other, round);
                bound = self.bound();
            }
            if least(&under, to_go) + u32::from(less) <= bound {
                self.go(tree, at, under, cost + less, round);
                bound = self.bound();
            }
            self.path.pop();
        }
        for slip in here.of(0) {
            let to_go = to_go - usize::from(slip.typed);
            if least(&node, to_go) + u32::from(slip.cost) <= bound {
                self.go(tree, at + usize::from(slip.typed), node, cost + slip.cost, round);
                bound = self.bound();
            }
        }
        if let Some(next) = next {
            let more = if next == HYPHEN { ACCENT } else { MORE };
            if least(&node, to_go - 1) + u32::from(more) <= bound {
                self.go(tree, at + 1, node, cost + more, round);
            }
        }
    }

    fn finds(&mut self, entry: Entry, slips: u16) {
        // Hardly anybody gets a short word all wrong.
        let slips = slips + slips.saturating_sub(EACH * self.word.len() as u16) / 2;
        let cost = u32::from(slips) + u32::from(entry.cost);
        if cost > self.bound() {
            return;
        }
        if let Some(at) = self.found.iter().position(|one| one.letters == self.path) {
            if self.found[at].cost <= cost {
                return;
            }
            self.found.remove(at);
        }
        let at = self.found.partition_point(|one| one.cost <= cost);
        self.found.insert(at, Found { letters: self.path.clone(), entry, slips, cost });
        self.found.truncate(FOUND);
    }
}
