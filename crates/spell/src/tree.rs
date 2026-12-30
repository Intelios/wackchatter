//! Words as a tree, where all that begin alike share their beginning.
//!
//! In a file it is as small as it can be, one node after another: a node is its letter, with two bits that say whether
//! a word ends there and whether any goes on. If one ends there, what is known of it follows. If any go on, how
//! many bytes all of them take follows, and then they do. In memory every node says which letters come after it, so
//! that a step down is one look and not a search. Each also knows the least that any word beyond it costs, and any that
//! goes on for a while, which is what lets a search leave out most of the tree.

/// A word ends here, and others go on from here.
const ENDS: u8 = 0x40;
const GOES_ON: u8 = 0x80;
const LETTER: u8 = 0x3f;

/// What is known of a word besides its letters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// How rare it is: the logarithm of how many words there are to one of it, twelve to a nat. Never 0.
    pub cost: u8,
    pub marks: u8,
    /// Which words it behaves like.
    pub kind: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Node {
    /// A bit for every letter that comes after this one.
    after: u64,
    /// Where those are, one after another.
    first: u32,
    pub letter: u8,
    /// The least that a word costs which ends here or goes on from here.
    pub least: u8,
    /// Nothing ends here if this is 0.
    cost: u8,
    marks: u8,
    kind: u8,
    /// The least that a word costs which goes on for at least 2 more letters, 4, 6, and so on.
    far: [u8; FAR],
}

const FAR: usize = 6;

impl Node {
    const NOTHING: Self =
        Self { after: 0, first: 0, letter: 0, least: u8::MAX, cost: 0, marks: 0, kind: 0, far: [u8::MAX; FAR] };

    /// The least it costs to end somewhere beyond this one with so many typed letters to go, when every letter too many
    /// costs so much.
    #[inline]
    pub fn least_with(&self, letters: usize, too_many: u32) -> u32 {
        let least = |steps: usize| u32::from(if steps == 0 { self.least } else { self.far[steps - 1] });
        let steps = (letters / 2).min(FAR);
        let mut all = least(steps);
        for less in 1..=steps {
            all = all.min(least(steps - less) + (2 * less as u32 - 1) * too_many);
        }
        all
    }

    pub fn entry(&self) -> Option<Entry> {
        (self.cost != 0).then_some(Entry { cost: self.cost, marks: self.marks, kind: self.kind })
    }

    /// A number that no other node of this tree has.
    pub fn place(&self) -> u64 {
        u64::from(self.first) << 8 | u64::from(self.letter)
    }
}

#[derive(Clone, Debug)]
pub struct Tree {
    /// The first is before all letters.
    nodes: Vec<Node>,
}

impl Default for Tree {
    fn default() -> Self {
        Self { nodes: vec![Node::NOTHING] }
    }
}

impl Tree {
    pub fn root(&self) -> Node {
        self.nodes[0]
    }

    /// The nodes after one, by letter.
    pub fn under(&self, node: Node) -> &[Node] {
        &self.nodes[node.first as usize..node.first as usize + node.after.count_ones() as usize]
    }

    #[inline]
    pub fn step(&self, node: Node, letter: u8) -> Option<Node> {
        let bit = 1u64 << letter;
        let before = (node.after & (bit - 1)).count_ones();
        (node.after & bit != 0).then(|| self.nodes[(node.first + before) as usize])
    }

    /// Where these letters lead to, whether a word ends there or not.
    #[inline]
    pub fn walk(&self, node: Node, letters: &[u8]) -> Option<Node> {
        letters.iter().try_fold(node, |node, &letter| self.step(node, letter))
    }

    pub fn find(&self, letters: &[u8]) -> Option<Entry> {
        self.walk(self.root(), letters)?.entry()
    }

    /// Every word there is, in order.
    pub fn each(&self, mut with: impl FnMut(&[u8], Entry)) {
        fn from(tree: &Tree, node: Node, word: &mut Vec<u8>, with: &mut impl FnMut(&[u8], Entry)) {
            for under in tree.under(node) {
                word.push(under.letter);
                if let Some(entry) = under.entry() {
                    with(word, entry);
                }
                from(tree, *under, word, with);
                word.pop();
            }
        }
        from(self, self.root(), &mut Vec::new(), &mut with);
    }

    /// Reads what [`Tree::pack`] wrote. What makes no sense is left out.
    pub fn read(bytes: &[u8]) -> Self {
        let mut tree = Self::default();
        tree.read_under(0, bytes);
        tree
    }

    /// Reads the nodes after this one, and says the least that a word costs which goes on for so many more letters.
    fn read_under(&mut self, node: usize, mut bytes: &[u8]) -> [u8; 2 * FAR + 1] {
        let first = self.nodes.len();
        let mut after = 0u64;
        // One after another in the file, but here all of them come before what is beyond the first.
        let mut beyond = [&bytes[..0]; 64];
        while let Some((&head, rest)) = bytes.split_first() {
            let mut one = Node { letter: head & LETTER, ..Node::NOTHING };
            bytes = rest;
            if head & ENDS != 0 {
                let Some((&[cost, marks, kind], rest)) = bytes.split_first_chunk() else { break };
                (one.cost, one.marks, one.kind, one.least) = (cost.max(1), marks, kind, cost.max(1));
                bytes = rest;
            }
            let (mut size, mut shift) = (0, 0);
            while head & GOES_ON != 0
                && let Some((&byte, rest)) = bytes.split_first()
            {
                size |= usize::from(byte & 0x7f) << shift;
                shift += 7;
                bytes = rest;
                if byte & 0x80 == 0 || shift > 28 {
                    break;
                }
            }
            let (inside, rest) = bytes.split_at(size.min(bytes.len()));
            bytes = rest;
            // They are in order, and each there once.
            if after >> one.letter == 0 {
                beyond[after.count_ones() as usize] = inside;
                after |= 1 << one.letter;
                self.nodes.push(one);
            }
        }
        (self.nodes[node].first, self.nodes[node].after) = (first as u32, after);
        let mut least = [u8::MAX; 2 * FAR + 1];
        for (n, inside) in (first..).zip(beyond).take(after.count_ones() as usize) {
            let mut under = [u8::MAX; 2 * FAR + 1];
            if !inside.is_empty() {
                under = self.read_under(n, inside);
            }
            under[0] = self.nodes[n].least;
            for (at, under) in under.iter().take(2 * FAR).enumerate() {
                least[at + 1] = least[at + 1].min(*under);
            }
        }
        let here = &mut self.nodes[node];
        here.least = here.least.min(least[1]);
        here.far = std::array::from_fn(|at| least[2 * at + 2]);
        least
    }

    /// Writes these words down, which are in order, and each there once.
    pub fn pack(words: &[(Vec<u8>, Entry)]) -> Vec<u8> {
        fn branch(mut words: &[(Vec<u8>, Entry)], depth: usize, out: &mut Vec<u8>) {
            while let Some((first, _)) = words.first() {
                let letter = first[depth];
                let many = words.iter().take_while(|(word, _)| word[depth] == letter).count();
                let (these, others) = words.split_at(many);
                let ends = (these[0].0.len() == depth + 1).then_some(these[0].1);
                let longer = &these[usize::from(ends.is_some())..];
                let ends_here = if ends.is_some() { ENDS } else { 0 };
                let goes_on = if longer.is_empty() { 0 } else { GOES_ON };
                out.push(letter | ends_here | goes_on);
                out.extend(ends.iter().flat_map(|entry| [entry.cost.max(1), entry.marks, entry.kind]));
                if !longer.is_empty() {
                    let mut inside = Vec::new();
                    branch(longer, depth + 1, &mut inside);
                    let mut size = inside.len();
                    while size >= 0x80 {
                        out.push(size as u8 & 0x7f | 0x80);
                        size >>= 7;
                    }
                    out.push(size as u8);
                    out.append(&mut inside);
                }
                words = others;
            }
        }
        let mut bytes = Vec::new();
        branch(words, 0, &mut bytes);
        bytes
    }
}

impl FromIterator<(Vec<u8>, Entry)> for Tree {
    /// A tree of these words. If one is there twice, the cheaper one counts.
    fn from_iter<I: IntoIterator<Item = (Vec<u8>, Entry)>>(words: I) -> Self {
        let mut words: Vec<_> = words.into_iter().filter(|(word, _)| !word.is_empty()).collect();
        words.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cost.cmp(&b.1.cost)));
        words.dedup_by(|a, b| a.0 == b.0);
        Self::read(&Self::pack(&words))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::letters::{spell, write};

    fn made(words: &[(&str, u8)]) -> Tree {
        words
            .iter()
            .map(|(word, cost)| (spell(word).unwrap(), Entry { cost: *cost, marks: *cost / 2, kind: 7 }))
            .collect()
    }

    #[test]
    fn every_word_is_found_again_and_nothing_else() {
        let words = [("a", 10), ("lamp", 90), ("lamplight", 140), ("lamb", 80), ("it's", 30), ("naïve", 120)];
        let tree = made(&words);
        for (word, cost) in words {
            assert_eq!(tree.find(&spell(word).unwrap()), Some(Entry { cost, marks: cost / 2, kind: 7 }), "{word}");
        }
        for no in ["", "l", "lam", "lamps", "lampl", "b", "it"] {
            assert_eq!(tree.find(&spell(no).unwrap()), None, "{no}");
        }
        let mut all = Vec::new();
        tree.each(|word, entry| all.push((write(word), entry.cost)));
        let sorted = [("a", 10), ("it's", 30), ("lamb", 80), ("lamp", 90), ("lamplight", 140), ("naïve", 120)];
        assert_eq!(all, sorted.map(|(word, cost)| (word.to_owned(), cost)));
    }

    #[test]
    fn a_node_knows_the_cheapest_word_beyond_it() {
        let tree = made(&[("lamp", 90), ("lamplight", 140), ("lamb", 80), ("lost", 60)]);
        let least = |start: &str| tree.walk(tree.root(), &spell(start).unwrap()).map(|node| node.least);
        assert_eq!(
            ["", "l", "la", "lamp", "lampl", "lo", "x"].map(least),
            [Some(60), Some(60), Some(80), Some(90), Some(140), Some(60), None]
        );
    }

    #[test]
    fn a_node_knows_how_far_it_is_to_the_end() {
        let tree = made(&[("the", 40), ("theatre", 140), ("then", 60), ("thermometer", 200)]);
        let node = tree.walk(tree.root(), &spell("th").unwrap()).unwrap();
        // With one letter to go it can be “the”, with five of them it is rather “theatre” than “the” and four too many.
        assert_eq!([0, 1, 5, 9].map(|letters| node.least_with(letters, 100)), [40, 40, 140, 200]);
        assert_eq!(node.least_with(5, 10), 40 + 30, "at least three too many");
    }

    #[test]
    fn a_tree_of_nothing_is_empty() {
        assert_eq!(made(&[]).find(&spell("a").unwrap()), None);
        assert_eq!(Tree::default().find(&spell("a").unwrap()), None);
    }

    #[test]
    fn what_makes_no_sense_breaks_nothing() {
        let bytes = Tree::pack(&[
            (spell("lamp").unwrap(), Entry { cost: 9, marks: 1, kind: 2 }),
            (spell("lost").unwrap(), Entry { cost: 9, marks: 1, kind: 2 }),
        ]);
        for n in 0..bytes.len() {
            Tree::read(&bytes[..n]).each(|_, _| {});
            let mut other = bytes.clone();
            other[n] ^= 0xff;
            Tree::read(&other).each(|_, _| {});
        }
    }
}
