//! All that is known of a language, as one string of bytes. Most of it is read where it lies.

use crate::slips::Slips;
use crate::tree::Tree;

/// Only Americans spell it this way, or only the British do.
pub const AMERICAN: u8 = 1;
pub const BRITISH: u8 = 2;
/// Written with a capital, or all in capitals.
pub const CAPITAL: u8 = 4;
pub const CAPITALS: u8 = 8;
/// Right, but nobody wants to be offered it.
pub const SHY: u8 = 16;
/// It is a word, and yet whoever typed it more likely meant another.
pub const DOUBTFUL: u8 = 32;
/// The same if it is written small, because it is a name, or hardly ever anything else.
pub const DOUBTFUL_SMALL: u8 = 64;
/// A word, but nearly always a name: “Mike” and “mike”.
pub const NAME: u8 = 128;

const HEAD: &[u8; 8] = b"wackspl2";
/// What it is made of, in this order.
pub const PARTS: [&str; 6] = ["tree", "slips", "twins", "near", "mixed", "known"];
/// What stands between two words in [`Words::known`], where no letter is a nought.
const ROOM: u8 = 0;

#[derive(Clone, Debug)]
pub struct Words<'a> {
    pub tree: Tree,
    pub slips: Slips<'a>,
    /// American spellings, each with the British one.
    twins: &'a [u8],
    pub near: &'a [u8],
    pub mixed: &'a [u8],
    /// What people type, each with what they mean, where the letters alone don't tell.
    known: &'a [u8],
}

impl<'a> Words<'a> {
    /// Reads what [`Words::pack`] wrote. Anything else is no words at all.
    pub fn read(bytes: &'a [u8]) -> Self {
        let parts = || {
            let mut at = HEAD.len() + 4 * PARTS.len();
            let head = bytes.strip_prefix(HEAD)?;
            let mut parts = [&bytes[..0]; PARTS.len()];
            for (part, size) in parts.iter_mut().zip(head.as_chunks().0) {
                let end = at + u32::from_le_bytes(*size) as usize;
                *part = bytes.get(at..end)?;
                at = end;
            }
            Some(parts)
        };
        match parts() {
            Some([tree, slips, twins, near, mixed, known]) => {
                Self { tree: Tree::read(tree), slips: Slips::new(slips), twins, near, mixed, known }
            }
            None => {
                Self { tree: Tree::default(), slips: Slips::new(&[]), twins: &[], near: &[], mixed: &[], known: &[] }
            }
        }
    }

    pub fn pack(parts: [&[u8]; PARTS.len()]) -> Vec<u8> {
        let mut bytes = HEAD.to_vec();
        parts.iter().for_each(|part| bytes.extend((part.len() as u32).to_le_bytes()));
        parts.iter().for_each(|part| bytes.extend(*part));
        bytes
    }

    /// Writes down which spellings belong together, both in letters.
    pub fn pack_twins(twins: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (american, british) in twins {
            bytes.push(american.len() as u8);
            bytes.extend(american);
            bytes.push(british.len() as u8);
            bytes.extend(british);
        }
        bytes
    }

    /// Writes down what is meant by what, both of which may be several words.
    pub fn pack_known(known: &[[Vec<Vec<u8>>; 2]]) -> Vec<u8> {
        let known: Vec<_> = known.iter().map(|[typed, meant]| (typed.join(&ROOM), meant.join(&ROOM))).collect();
        Self::pack_twins(&known)
    }

    /// How the British spell what Americans spell like this.
    pub fn british(&self, american: &[u8]) -> Option<&'a [u8]> {
        beside(self.twins).find(|(one, _)| *one == american).map(|(_, british)| british)
    }

    /// The words that people mean who type this, if the letters alone don't tell.
    pub fn known(&self, typed: &[u8]) -> Option<Vec<Vec<u8>>> {
        beside(self.known).find(|(one, _)| *one == typed).map(|(_, meant)| words(meant))
    }

    /// Two words that are never right together, with the two that are meant.
    pub fn never(&self) -> impl Iterator<Item = [[Vec<u8>; 2]; 2]> {
        let both = beside(self.known).map(|(typed, meant)| [typed, meant].map(|one| words(one).try_into().ok()));
        both.filter_map(|[typed, meant]| Some([typed?, meant?]))
    }

    /// The same without what is known by heart.
    pub fn unknown(self) -> Self {
        Self { known: &[], ..self }
    }
}

/// What was written down beside each other.
fn beside(mut rest: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut next = move || {
        let (&size, more) = rest.split_first()?;
        let (word, more) = more.split_at_checked(size.into())?;
        rest = more;
        Some(word)
    };
    std::iter::from_fn(move || Some((next()?, next()?)))
}

fn words(several: &[u8]) -> Vec<Vec<u8>> {
    several.split(|one| *one == ROOM).map(<[u8]>::to_vec).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::letters::spell;

    #[test]
    fn it_reads_what_it_wrote() {
        let word = |word: &str| spell(word).unwrap();
        let twins = Words::pack_twins(&[(word("color"), word("colour")), (word("gray"), word("grey"))]);
        let several = |some: &str| some.split(' ').map(word).collect::<Vec<_>>();
        let known = [("shaked", "shook"), ("abit", "a bit"), ("per say", "per se"), ("in tact", "intact")];
        let known = Words::pack_known(&known.map(|(typed, meant)| [several(typed), several(meant)]));
        let bytes = Words::pack([&[], &[], &twins, &[1, 2, 3], &[], &known]);
        let words = Words::read(&bytes);
        assert_eq!(words.known(&word("abit")), Some(several("a bit")));
        let never = words.never().map(|pair| pair.map(|two| two.map(|one| crate::letters::write(&one)).join(" ")));
        assert_eq!(never.collect::<Vec<_>>(), [["per say", "per se"]]);
        assert_eq!((words.known(&word("shook")), words.clone().unknown().known(&word("shaked"))), (None, None));
        assert_eq!(words.british(&word("gray")), Some(&word("grey")[..]));
        assert_eq!(words.british(&word("grey")), None);
        assert_eq!(words.near, [1, 2, 3]);
    }

    #[test]
    fn anything_else_is_no_words() {
        for bytes in [
            &b""[..],
            b"wackspl2",
            b"wackspl2\xff\xff\xff\xff\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
            b"something else entirely",
        ] {
            assert_eq!(Words::read(bytes).tree.find(&spell("a").unwrap()), None);
        }
    }
}
