//! Chance, kept in one place so a test can decide how the dice fall.

use std::hash::{BuildHasher, Hasher};

use crate::js;

/// A stream of random numbers (SplitMix64).
#[derive(Clone, Debug)]
pub struct Random(u64);

impl Random {
    /// Different every time.
    pub fn new() -> Self {
        // The standard library seeds its hash maps from the system's randomness.
        Self(std::hash::RandomState::new().build_hasher().finish())
    }

    /// The same numbers for the same seed.
    pub fn seeded(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// The next number, from 0 up to but not including 1, like JavaScript's `Math.random()`.
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A name nobody else comes up with, in the form 3.x gives them (a version 4 UUID).
    pub fn uuid(&mut self) -> String {
        let (a, b) = (self.next(), self.next());
        let (a, b) = (a & !0xf000 | 0x4000, b & !(0xc << 60) | (0x8 << 60));
        format!(
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            a >> 32,
            a >> 16 & 0xffff,
            a & 0xffff,
            b >> 48,
            b & 0xffff_ffff_ffff
        )
    }

    /// One of `count` things, by index. `None` when there is nothing to choose from.
    pub fn index(&mut self, count: usize) -> Option<usize> {
        (count > 0).then(|| ((self.unit() * count as f64) as usize).min(count - 1))
    }
}

impl Default for Random {
    fn default() -> Self {
        Self::new()
    }
}

/// The numbers 3.3 draws from a word (mulberry32), so a chat keeps the lore it had there, and a
/// history the same margins of error.
#[derive(Clone, Debug)]
pub struct Dice(u32);

impl Dice {
    pub fn new(seed: &str) -> Self {
        Self(js::hash(seed).max(1))
    }

    /// The next one, from 0 up to but not including 1.
    pub fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = (self.0 ^ self.0 >> 15).wrapping_mul(1 | self.0);
        t = t.wrapping_add((t ^ t >> 7).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ t >> 14) / 4_294_967_296.0
    }

    /// One of `count` things, by index. `count` is more than none.
    pub fn index(&mut self, count: usize) -> usize {
        ((self.roll() * count as f64) as usize).min(count.saturating_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_stay_below_one_and_repeat_for_a_seed() {
        let mut a = Random::seeded(7);
        let mut b = Random::seeded(7);
        for _ in 0..1000 {
            let next = a.unit();
            assert!((0.0..1.0).contains(&next));
            assert_eq!(next, b.unit());
        }
        let ids = [a.uuid(), a.uuid()];
        assert!(ids[0] != ids[1] && ids.iter().all(|id| id.len() == 36 && &id[14..15] == "4"), "{ids:?}");
        assert_eq!(a.index(0), None);
        assert!((0..100).all(|_| a.index(3).is_some_and(|i| i < 3)));
    }
}
