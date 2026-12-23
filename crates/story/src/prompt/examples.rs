//! A card's example messages: how the character talks, shown rather than told.

use std::sync::LazyLock;

use regress::Regex;

use super::build::{Build, message};
use super::{Message, Role};
use crate::js;

const NEW: &str = "[Example Chat]";

impl Build<'_> {
    /// The card's example messages, block by block, each with the preset's line in front.
    pub(super) fn examples(&mut self) -> Vec<Vec<Message>> {
        let raw = self.parts.scene.environment.example_messages.clone();
        let mut blocks: Vec<Vec<Message>> = Vec::new();
        for block in example_blocks(&raw) {
            let mut messages = Vec::new();
            for (yours, text) in block {
                let text = self.fill(text, "dialogueExamples");
                if !text.is_empty() {
                    let name = if yours { "example_user" } else { "example_assistant" };
                    messages.push(Message {
                        name: Some(name.to_owned()),
                        ..message(Role::System, text, "dialogueExamples")
                    });
                }
            }
            if !messages.is_empty() {
                blocks.push(messages);
            }
        }
        if let Some(line) = self.own("new_example_chat_prompt", NEW, "newExampleChatPrompt") {
            let line = Message { from: vec!["dialogueExamples".into()], ..line };
            blocks.iter_mut().for_each(|block| block.insert(0, line.clone()));
        }
        blocks
    }
}

/// Splits a card's example messages at every `<START>`, and each block where a line begins with
/// `{{user}}:` or `{{char}}:`. Lines before the first of those belong to nobody and are left out.
fn example_blocks(raw: &str) -> Vec<Vec<(bool, &str)>> {
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::with_flags("<START>", "i").expect("a pattern of our own"));
    static SPEAKER: LazyLock<Regex> = LazyLock::new(|| {
        let pattern = r"^\s*(?:\{\{(user|char)\}\}|<(user|bot|char)>)\s*:";
        Regex::with_flags(pattern, "im").expect("a pattern of our own")
    });
    let mut out = Vec::new();
    let mut from = 0;
    let ends = START.find_iter(raw).map(|found| found.range()).chain(std::iter::once(raw.len()..raw.len()));
    for end in ends {
        let block = js::trim(&raw[from..end.start]);
        from = end.end;
        let lines: Vec<_> = SPEAKER
            .find_iter(block)
            .map(|found| {
                let who = found.group(1).or_else(|| found.group(2)).map_or("", |who| &block[who]);
                (found.start(), found.end(), who.eq_ignore_ascii_case("user"))
            })
            .collect();
        let ends = lines.iter().skip(1).map(|(start, ..)| *start).chain([block.len()]);
        out.push(lines.iter().zip(ends).map(|((_, from, yours), to)| (*yours, js::trim(&block[*from..to]))).collect());
    }
    out
}
