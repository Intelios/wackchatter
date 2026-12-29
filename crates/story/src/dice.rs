//! Dice, in the notation SillyTavern hands to its `droll` library: `NdM`, with `+K` or `-K`.
//!
//! `{{roll}}` wants the total and nothing else, while `/roll` shows its working, so a roll keeps
//! the dice as they fell.

use crate::js;
use crate::random::Random;

/// Limits `droll` doesn't have. SillyTavern checks the shape of a formula and then loops, so a
/// card with `{{roll:99999999d6}}` in it hangs there. Both limits are far above anything a person
/// would write, and past them the formula counts as malformed.
const MAX_DICE: u64 = 1000;
const MAX_SIDES: u64 = 1_000_000;

/// A formula, with what it left out filled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Formula {
    pub count: u64,
    pub sides: u64,
    pub modifier: i64,
}

/// One roll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roll {
    pub formula: Formula,
    /// The dice as they fell, before the modifier.
    pub dice: Vec<u64>,
    pub total: i64,
}

impl Formula {
    /// Reads `3d6+4`, `d20` and a bare `20`, which means one die with that many sides.
    pub fn parse(text: &str) -> Option<Self> {
        let text = js::trim(text);
        let digits = |text: &str| {
            (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse::<u64>().ok()).flatten()
        };

        let formula = if let Some(sides) = digits(text) {
            Self { count: 1, sides, modifier: 0 }
        } else {
            let (count, rest) = text.split_once(['d', 'D'])?;
            let count = if count.is_empty() { 1 } else { digits(count)? };
            let (sides, modifier) = match rest.find(['+', '-']) {
                Some(sign) => {
                    let amount = i64::try_from(digits(&rest[sign + 1..])?).ok()?;
                    (&rest[..sign], if rest[sign..].starts_with('-') { -amount } else { amount })
                }
                None => (rest, 0),
            };
            Self { count, sides: digits(sides)?, modifier }
        };
        let sane = (1..=MAX_DICE).contains(&formula.count) && (1..=MAX_SIDES).contains(&formula.sides);
        sane.then_some(formula)
    }

    pub fn roll(self, random: &mut Random) -> Roll {
        let dice: Vec<u64> = (0..self.count).map(|_| (random.unit() * self.sides as f64) as u64 + 1).collect();
        // At most a thousand dice of a million sides, so this can't overflow until the modifier.
        let total = i64::try_from(dice.iter().sum::<u64>()).unwrap_or(i64::MAX).saturating_add(self.modifier);
        Roll { formula: self, dice, total }
    }
}

impl std::fmt::Display for Formula {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}d{}", self.count, self.sides)?;
        if self.modifier != 0 { write!(f, "{:+}", self.modifier) } else { Ok(()) }
    }
}

impl std::fmt::Display for Roll {
    /// The line `/roll` posts. The model reads it, so the arithmetic is spelled out: a character
    /// can react to a 3 and a 4 in a way it can't react to 7. One plain die needs no working.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "🎲 {}: ", self.formula)?;
        if self.dice.len() == 1 && self.formula.modifier == 0 {
            return write!(f, "{}", self.total);
        }
        for (i, die) in self.dice.iter().enumerate() {
            write!(f, "{}{die}", if i == 0 { "" } else { " + " })?;
        }
        match self.formula.modifier {
            0 => {}
            up if up > 0 => write!(f, " + {up}")?,
            down => write!(f, " - {}", down.unsigned_abs())?,
        }
        write!(f, " = {}", self.total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas() {
        let formula = |count, sides, modifier| Some(Formula { count, sides, modifier });
        assert_eq!(Formula::parse("3d6+4"), formula(3, 6, 4));
        assert_eq!(Formula::parse(" 2D8-1 "), formula(2, 8, -1));
        assert_eq!(Formula::parse("d20"), formula(1, 20, 0));
        assert_eq!(Formula::parse("6"), formula(1, 6, 0));
        for bad in [
            "",
            "d",
            "3d",
            "0d6",
            "3d0",
            "3d6+",
            "3d6 + 4",
            "1001d6",
            "1d1000001",
            "99999999999999999999d6",
            "-1d6",
            "3d6+4+1",
        ] {
            assert_eq!(Formula::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn rolls_stay_on_the_dice() {
        let mut random = Random::seeded(1);
        for _ in 0..500 {
            let roll = Formula::parse("3d6+4").unwrap().roll(&mut random);
            assert_eq!(roll.dice.len(), 3);
            assert!(roll.dice.iter().all(|die| (1..=6).contains(die)));
            assert_eq!(roll.total, roll.dice.iter().sum::<u64>() as i64 + 4);
        }
    }

    #[test]
    fn the_line_shows_its_working() {
        let roll = |formula: &str, dice: &[u64], total| {
            Roll { formula: Formula::parse(formula).unwrap(), dice: dice.to_vec(), total }.to_string()
        };
        assert_eq!(roll("1d20", &[14], 14), "🎲 1d20: 14");
        assert_eq!(roll("2d6", &[3, 4], 7), "🎲 2d6: 3 + 4 = 7");
        assert_eq!(roll("2d6+4", &[3, 4], 11), "🎲 2d6+4: 3 + 4 + 4 = 11");
        assert_eq!(roll("1d20-2", &[14], 12), "🎲 1d20-2: 14 - 2 = 12");
    }
}
