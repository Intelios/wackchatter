//! The messages of the chat: which of them go in, and as what.
//!
//! All of them, for as long as they fit. After that the oldest make way, but not one at a time. A
//! provider's cache only helps with what is the same from the start, and dropping the one message
//! that no longer fits would move the start on every turn, so that everything after it would be
//! read anew each time. So the start moves in steps, about a tenth of the room apart: it stays
//! where it is for many turns, and costs one full reading when it moves.

use super::build::{Build, blank, message};
use super::{HISTORY, Kind, Message, Role};
use crate::chat;
use crate::macros::substitute_with;
use crate::regex::{self, At, Macros, On, Patterns, Script, placement};

#[derive(Default)]
pub(super) struct History {
    pub messages: Vec<Message>,
    /// How many of the oldest aren't in it.
    pub dropped: usize,
}

impl Build<'_> {
    /// The messages that fit, from the newest back.
    pub(super) fn pack(&mut self, room: Option<usize>, used: usize) -> History {
        let parts = self.parts;
        let visible: Vec<&chat::Message> = parts.messages.iter().filter(|message| !message.hidden).collect();

        // Over all of it, whether it fits or not: a script for the last three messages means those.
        let depths = regex::depths(visible.iter().map(|m| (false, m.text())), parts.kind == Kind::Continue);
        let scripts: Vec<Script> =
            parts.scripts.iter().filter(|script| script.prompt_only && !script.disabled).cloned().collect();
        let mut patterns = Patterns::default();
        let free = room.map(|room| room as i64 - used as i64);
        let mut used = used;
        let mut packed: Vec<(usize, Message)> = Vec::new();
        let mut dropped = 0;
        for (i, said) in visible.iter().enumerate().rev() {
            let mut text = self.fill(said.text(), &format!("message:{}", said.id));
            if !scripts.is_empty() {
                // After the macros, so that a pattern meets what the model will read.
                let placement = if said.yours { placement::USER } else { placement::CHARACTER };
                let at = At { on: On::Prompt, placement, depth: depths[i] };
                text = regex::apply(&text, &scripts, at, &mut InPrompt(self), &mut patterns);
            }
            // Looked at only now: a script can hide a message by leaving nothing of it.
            if blank(&text) {
                continue;
            }
            let mut message = message(if said.yours { Role::User } else { Role::Assistant }, text, HISTORY);
            if parts.preset.names_in_text() {
                message.text = format!("{}: {}", said.name, message.text);
            } else if parts.preset.names_beside() {
                message.name = name_beside(&said.name);
            }
            let cost = self.counter.message(&message);
            if !packed.is_empty() && room.is_some_and(|room| used + cost > room) {
                dropped = i + 1;
                break;
            }
            used += cost;
            packed.push((i, message));
        }
        packed.reverse();

        if dropped > 0
            && let (Some(room), Some(free)) = (room, free)
        {
            // Never past your own last message that fits, or a reply would answer nothing.
            let last = packed.iter().rfind(|(i, _)| visible[*i].yours).or(packed.last()).map_or(0, |(i, _)| *i);
            dropped = start(&visible, dropped, last, room, free);
            packed.retain(|(i, _)| *i >= dropped);
        }
        History { messages: packed.into_iter().map(|(_, message)| message).collect(), dropped }
    }
}

/// A name in the characters the format allows for one, and no more of them.
fn name_beside(name: &str) -> Option<String> {
    let units = name.encode_utf16().map(|unit| match u8::try_from(unit) {
        Ok(byte) if byte.is_ascii_alphanumeric() => char::from(byte),
        _ => '_',
    });
    Some(units.take(64).collect::<String>()).filter(|name| !name.is_empty())
}

/// Macros in a script that runs on the prompt. A `{{setvar}}` in one really sets the variable, as
/// everywhere else in a prompt.
struct InPrompt<'b, 'a>(&'b mut Build<'a>);

impl Macros for InPrompt<'_, '_> {
    fn expand(&mut self, text: &str, source: &str) -> String {
        self.0.fill(text, source)
    }

    fn expand_escaped(&mut self, text: &str, source: &str) -> String {
        let scene = self.0.parts.scene;
        let runtime = &mut self.0.runtime;
        substitute_with(text, &scene.environment, &scene.seed, runtime, source, Some(&regex::escape))
    }
}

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
fn start(messages: &[&chat::Message], first: usize, last: usize, room: usize, free: i64) -> usize {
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
