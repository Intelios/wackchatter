//! What a model is sent for a summary.
//!
//! Nothing of the chat's preset goes in, and no lore. It gets its own instructions, who the two are,
//! the memory so far, and the new part of the chat written out, so that it reads the chat rather than
//! goes on with it. The scripts that work on a prompt still do: whoever strips a repeated status
//! block from every reply doesn't want it here either.

use crate::chat::Message;
use crate::js;
use crate::prompt::{self, Role};
use crate::regex::{self, At, Macros, On, Patterns, Script, placement};

/// Who a chat is between, for somebody who has never seen it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cast {
    pub character: String,
    pub you: String,
    pub about_character: String,
    pub about_you: String,
}

/// Fills in the two names, which is all a description needs here.
fn named(text: &str, character: &str, you: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("{{") {
        let after = &rest[at..];
        let word = |word: &str| after.get(..word.len()).is_some_and(|there| there.eq_ignore_ascii_case(word));
        let (name, length) = if word("{{char}}") {
            (character, "{{char}}".len())
        } else if word("{{user}}") {
            (you, "{{user}}".len())
        } else {
            ("{", 1)
        };
        out.push_str(&rest[..at]);
        out.push_str(name);
        rest = &after[length..];
    }
    out + rest
}

impl Cast {
    pub fn new(character: &str, description: &str, scenario: &str, you: &str, about_you: &str) -> Self {
        let scenario = if scenario.is_empty() { String::new() } else { format!("Scenario: {scenario}") };
        let about = [description, &scenario].into_iter().filter(|part| !js::trim(part).is_empty());
        let about = about.collect::<Vec<_>>().join("\n\n");
        Self {
            character: character.to_owned(),
            you: you.to_owned(),
            about_character: js::trim(&named(&about, character, you)).to_owned(),
            about_you: js::trim(&named(about_you, character, you)).to_owned(),
        }
    }
}

/// What the model is told to do.
pub fn instructions(prompt: &str, words: u32, cast: &Cast) -> String {
    named(&prompt.replace("{{words}}", &words.to_string()), &cast.character, &cast.you)
}

/// These messages written out, one `Name: text` each, and which of them it is. One that a script
/// empties is left out, as it would be from a prompt.
pub fn lines<'m>(
    messages: impl DoubleEndedIterator<Item = (&'m Message, &'m str)> + ExactSizeIterator + Clone,
    scripts: &[Script],
    macros: &mut dyn Macros,
    patterns: &mut Patterns,
) -> Vec<(usize, String)> {
    let scripts: Vec<Script> =
        scripts.iter().filter(|script| script.prompt_only && !script.disabled).cloned().collect();
    // All of these are in the story, whether they are hidden from the prompt or not.
    let depths = regex::depths(messages.clone().map(|(_, text)| (false, text)), false);
    let mut line = |((n, (message, text)), depth): ((usize, (&Message, &str)), Option<i64>)| {
        let placement = if message.yours { placement::USER } else { placement::CHARACTER };
        let text = regex::apply(text, &scripts, At { on: On::Prompt, placement, depth }, macros, patterns);
        let text = js::trim(&text);
        (!text.is_empty()).then(|| (n, format!("{}: {text}", message.name)))
    };
    messages.enumerate().zip(depths).filter_map(&mut line).collect()
}

/// The whole request: the instructions, and everything there is to read in one message.
pub fn request(instructions: &str, cast: &Cast, memory: &str, lines: &[&str]) -> Vec<prompt::Message> {
    let or_none = |text: &str| if text.is_empty() { "(No description.)".to_owned() } else { text.to_owned() };
    let memory = js::trim(memory);
    let memory = if memory.is_empty() {
        "There is no memory yet. Write the first one from this part of the chat.".to_owned()
    } else {
        format!("<memory_so_far>\n{memory}\n</memory_so_far>")
    };
    let read = format!(
        "<characters>\n## {}\n{}\n\n## {}\n{}\n</characters>\n\n{memory}\n\n<new_chat>\n{}\n</new_chat>\n\nWrite the \
         updated memory now.",
        cast.character,
        or_none(&cast.about_character),
        cast.you,
        or_none(&cast.about_you),
        lines.join("\n\n"),
    );
    let said = |role, text: String| prompt::Message { role, text, name: None, from: Vec::new() };
    vec![said(Role::System, instructions.to_owned()), said(Role::User, read)]
}

/// How many of these lines go into one request of so many tokens. Nought means that not even the
/// first does.
pub fn that_fit(lines: &[&str], room: usize, count: impl Fn(&str) -> usize, whole: impl Fn(&[&str]) -> usize) -> usize {
    let mut left = room as i64 - whole(&[]) as i64;
    let mut fit = 0;
    for line in lines {
        left -= count(line) as i64 + 2;
        if left < 0 {
            break;
        }
        fit += 1;
    }
    // What joins them costs a little as well.
    while fit > 0 && whole(&lines[..fit]) > room {
        fit -= 1;
    }
    fit
}
