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

const HEAD: &[u8; 8] = b"wackspl1";
/// What it is made of, in this order.
const PARTS: usize = 5;

#[derive(Clone, Debug)]
pub struct Words<'a> {
    pub tree: Tree,
    pub slips: Slips<'a>,
    /// American spellings, each with the British one.
    twins: &'a [u8],
    pub near: &'a [u8],
    pub mixed: &'a [u8],
}

impl<'a> Words<'a> {
    /// Reads what [`Words::pack`] wrote. Anything else is no words at all.
    pub fn read(bytes: &'a [u8]) -> Self {
        let parts = || {
            let mut at = HEAD.len() + 4 * PARTS;
            let head = bytes.strip_prefix(HEAD)?;
            let mut parts = [&bytes[..0]; PARTS];
            for (part, size) in parts.iter_mut().zip(head.as_chunks().0) {
                let end = at + u32::from_le_bytes(*size) as usize;
                *part = bytes.get(at..end)?;
                at = end;
            }
            Some(parts)
        };
        match parts() {
            Some([tree, slips, twins, near, mixed]) => {
                Self { tree: Tree::read(tree), slips: Slips::new(slips), twins, near, mixed }
            }
            None => Self { tree: Tree::default(), slips: Slips::new(&[]), twins: &[], near: &[], mixed: &[] },
        }
    }

    pub fn pack(parts: [&[u8]; PARTS]) -> Vec<u8> {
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

    /// How the British spell what Americans spell like this.
    pub fn british(&self, american: &[u8]) -> Option<&'a [u8]> {
        let mut rest = self.twins;
        let mut next = || {
            let (&size, more) = rest.split_first()?;
            let (word, more) = more.split_at_checked(size.into())?;
            rest = more;
            Some(word)
        };
        while let (Some(one), Some(other)) = (next(), next()) {
            if one == american {
                return Some(other);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::letters::spell;

    #[test]
    fn it_reads_what_it_wrote() {
        let word = |word: &str| spell(word).unwrap();
        let twins = Words::pack_twins(&[(word("color"), word("colour")), (word("gray"), word("grey"))]);
        let bytes = Words::pack([&[], &[], &twins, &[1, 2, 3], &[]]);
        let words = Words::read(&bytes);
        assert_eq!(words.british(&word("gray")), Some(&word("grey")[..]));
        assert_eq!(words.british(&word("grey")), None);
        assert_eq!(words.near, [1, 2, 3]);
    }

    #[test]
    fn anything_else_is_no_words() {
        for bytes in [
            &b""[..],
            b"wackspl1",
            b"wackspl1\xff\xff\xff\xff\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
            b"something else entirely",
        ] {
            assert_eq!(Words::read(bytes).tree.find(&spell("a").unwrap()), None);
        }
    }
}
