//! Where the messages start once a chat has outgrown its model.
//!
//! A provider's cache only helps with what is the same from the start. Dropping the one oldest
//! message that no longer fits would move the start on every turn, and everything after it would
//! be read anew each time. So the start moves in steps, about a tenth of the room apart: it stays
//! where it is for many turns, and costs one full reading when it moves.

use crate::chat::Message;

/// How far apart the places are where the messages may start, for a `room` in tokens of which
/// `free` is for them.
///
/// A tenth of the room, halved until it is about a tenth of what is free. When the card and lore
/// take up most of it, a tenth of the whole would be most of the chat. What is free changes a
/// little every turn, and halving is what keeps the places where they are when it does.
fn step(room: f64, free: f64) -> f64 {
    let step = room * 0.1;
    if free <= 0.0 || step <= 1.0 {
        return 1.0;
    }
    // `Math.round`, which goes up from the middle.
    let halvings = ((room / free).log2() + 0.5).floor().max(0.0);
    (step / halvings.exp2()).max(1.0)
}

/// About how many tokens a text is, from its letters alone. It has to give the same answer
/// for ever, which a count by a model's own rules needn't.
fn size(text: &str) -> f64 {
    text.chars()
        .map(|c| match u32::from(c) {
            0..0x80 => 0.25,
            0x80..0x3000 => 0.4,
            _ => 1.0,
        })
        .sum()
}

/// The message to start at: the first place at or after `first`, the oldest one that fits, and not
/// after `last`, the one being answered. The places are counted from the start of the chat, so a
/// new message never moves them.
pub(super) fn start(messages: &[&Message], first: usize, last: usize, room: usize, free: i64) -> usize {
    let step = step(room as f64, free as f64);
    let (mut before, mut passed, mut given_up) = (0.0, -1.0, 0.0);
    for (i, message) in messages.iter().enumerate().take(last + 1) {
        let place = f64::floor(before / step);
        if place > passed && i >= first {
            // Not when it would give up more than two steps of the chat.
            return if given_up > 2.0 * step { first } else { i };
        }
        passed = place;
        let size = size(message.text());
        before += size;
        if i >= first {
            given_up += size;
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_what_is_free_by_halves() {
        assert_eq!(step(100_000.0, 100_000.0), 10_000.0);
        assert_eq!(step(100_000.0, 72_000.0), 10_000.0);
        assert_eq!(step(100_000.0, 70_000.0), 5_000.0);
        assert_eq!(step(100_000.0, 10_000.0), 1_250.0);
        assert_eq!((step(100_000.0, 0.0), step(5.0, 5.0)), (1.0, 1.0));
    }
}
