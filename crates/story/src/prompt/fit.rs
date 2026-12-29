//! How much of a chat goes in: all of it, for as long as the model can read it.
//!
//! 3.3 went by the number in the preset, and kept lore to a quarter of that even where there was
//! room for all of it. Here nothing is left out that fits, and what fits is the model's to say.

use std::time::{Duration, Instant};

use super::{Parts, Prompt, build};
use crate::lore::{Lore, Search};
use crate::tokens::Counter;

/// What a chat that has outgrown its model leaves free for the reply: a quarter of the window, and
/// never more than this. It isn't sent, so no reply is held to it.
const FREE: u64 = 32_000;
const FREE_SHARE: u64 = 4;

/// How many tokens a prompt may take of a window this large.
pub fn room(window: u64) -> usize {
    (window - FREE.min(window / FREE_SHARE)) as usize
}

/// A prompt, and the lore that went into it.
#[derive(Clone, Debug)]
pub struct Fitted {
    pub prompt: Prompt,
    pub lore: Lore,
    /// How long looking for the lore took.
    pub searched: Duration,
}

/// Puts a chat's next prompt together for a model that can read `window` tokens. Where nobody knows
/// how many, everything goes in.
///
/// What doesn't fit gives way in this order: lore beyond the share of the window the settings give
/// it, then example messages, then the oldest of the chat. A limit on lore that somebody set in
/// tokens always holds.
pub fn fit(parts: &Parts, search: &Search, window: Option<u64>, counter: &Counter) -> Fitted {
    let mut searched = Duration::ZERO;
    let mut look = |room| {
        let start = Instant::now();
        let lore = search.run(room);
        searched += start.elapsed();
        lore
    };
    let mut lore = look(search.settings.own_cap());
    let mut prompt = build(parts, &lore, window.map(room), counter);
    if let Some(share) = window.map(|window| search.settings.budget(window))
        && prompt.short
        && lore.tokens > share
    {
        lore = look(Some(share));
        prompt = build(parts, &lore, window.map(room), counter);
    }
    Fitted { prompt, lore, searched }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_left_some_of_the_window() {
        assert_eq!(room(1_000_000), 968_000);
        assert_eq!(room(200_000), 168_000);
        assert_eq!(room(8_000), 6_000);
        assert_eq!(room(0), 0);
    }
}
