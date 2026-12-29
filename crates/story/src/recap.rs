//! "Previously on…": what happened in a chat, told by a model that read all of it.
//!
//! No preset, card, persona, lore, memory or macro goes in. Somebody asked for the story, and nothing
//! a preset says should weigh in on it.

use crate::chat::Message;
use crate::js;
use crate::prompt::{self, Role};

/// What the model is told to do. It is the same whatever preset is in use.
pub const PROMPT: &str = "You are writing a \"Previously on…\" recap of a chat between a user and a character, in the tone of a television recap that opens the next episode. Read the transcript below and retell only what happened in it. Cover the through-line and where the story now stands — the situation, the relationships, the open questions — in a few short paragraphs. Address the user directly, in the past tense, and go straight into it: the words \"Previously on\" are already on screen above your reply, so do not open with them. Do not describe anyone’s character sheet, personality or appearance, do not continue the scene, and do not speak in any character’s voice. Do not invent anything the transcript does not say.";

/// Has the model know that it reads the end of a longer story.
const LEFT_OUT: &str = "— earlier messages omitted —";

/// A request for a recap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recap {
    pub messages: Vec<prompt::Message>,
    /// How many messages of the story there are.
    pub told: usize,
    /// How many of the oldest are left out, because there is no room for them.
    pub dropped: usize,
}

/// Asks for a recap in so many tokens, or in as many as it takes. The oldest messages give way: a
/// recap without its ending has nothing to say. `None` when not even the question fits.
pub fn ask(messages: &[Message], room: Option<usize>, count: impl Fn(&[prompt::Message]) -> usize) -> Option<Recap> {
    let lines: Vec<String> = messages
        .iter()
        .filter(|message| !message.hidden && !js::trim(message.text()).is_empty())
        .map(|message| {
            let name = match js::trim(&message.name) {
                "" if message.yours => "User",
                "" => "Assistant",
                name => name,
            };
            format!("{name}: {}", js::trim(message.text()))
        })
        .collect();
    let said = |role, text: String| prompt::Message { role, text, name: None, from: Vec::new() };
    let keep = |keep: usize| {
        let told = lines[lines.len() - keep..].join("\n");
        let told = if keep < lines.len() { format!("{LEFT_OUT}\n{told}") } else { told };
        vec![said(Role::System, PROMPT.to_owned()), said(Role::User, told)]
    };
    let fits = |messages: &[prompt::Message]| room.is_none_or(|room| count(messages) <= room);
    let (mut least, mut most) = (0, lines.len());
    while least < most {
        let middle = (least + most).div_ceil(2);
        if fits(&keep(middle)) { least = middle } else { most = middle - 1 }
    }
    let messages = keep(least);
    fits(&messages).then(|| Recap { messages, told: lines.len(), dropped: lines.len() - least })
}
