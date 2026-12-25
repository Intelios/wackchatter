//! The side chat: a conversation of its own beside a session's, without tools. It sees what was there
//! when it began and nothing after that, so all of it stays in the provider's cache.

use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use wackcore::{Message, StopReason};

use super::words::picked;
use super::{Desk, Entry, Kind, Reference, Tell, Writer, ask};
use crate::model::Outgoing;

/// Everything there is to know at the moment: what is being worked on, what there is to learn from,
/// and what was said.
pub fn background(desk: &Desk, references: &[Reference]) -> String {
    let kind = desk.kind();
    let mut parts = vec![format!("The {} as it is now:\n\n{}", kind.thing(), kind.show(desk.draft()))];
    parts.extend(match kind {
        Kind::Card => picked(kind, &references.iter().collect::<Vec<_>>()),
        // It has no tool to read them with.
        Kind::Preset => None,
    });
    let mut said: Vec<String> = Vec::new();
    for (_, entry) in desk.thread() {
        match entry {
            Entry::Said { text, given, .. } => {
                let given = given.as_ref().map(|given| format!("\n\n{}", given.text)).unwrap_or_default();
                said.push(format!("<user>\n{}{given}\n</user>", text.trim()));
            }
            Entry::Reply { message, .. } if !message.text().trim().is_empty() => {
                said.push(format!("<co-creator>\n{}\n</co-creator>", message.text().trim()));
            }
            Entry::Answer { edit: Some(edit), .. } => said.push(format!("(The Co-Creator changed: {}.)", edit.what)),
            _ => {}
        }
    }
    if said.is_empty() {
        parts.push("Nothing was said in the main conversation yet.".into());
    } else {
        let said = said.join("\n\n");
        parts.push(format!("The main conversation up to here:\n\n<conversation>\n{said}\n</conversation>"));
    }
    format!("<background>\n{}\n</background>", parts.join("\n\n"))
}

/// A request for the next reply in a side chat. `said` is what was said there, the user's words first.
pub fn asking(writer: &Writer<'_>, session: &str, kind: Kind, background: &str, said: &[(bool, &str)]) -> Outgoing {
    let mut outgoing = writer.model.converse(writer.effort, writer.sampling, &format!("{session}-side"));
    let about = include_str!("side.md").trim().replace("{thing}", kind.thing());
    outgoing.request = outgoing.request.system(about);
    let messages = said.iter().enumerate().map(|(n, (yours, text))| match (n, yours) {
        (0, _) => Message::user(format!("{background}\n\n{text}")),
        (_, true) => Message::user(*text),
        (_, false) => Message::assistant(*text),
    });
    outgoing.request.messages = messages.collect();
    outgoing
}

/// What came of asking once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    /// It was stopped, or broke off.
    pub cut: bool,
    pub why: Option<String>,
}

pub async fn answer(outgoing: Arc<Outgoing>, writer: &Writer<'_>, stop: &CancellationToken, tell: Tell<'_>) -> Said {
    match ask(writer, &outgoing, stop, tell).await {
        Ok(answer) => {
            let (text, end) = (answer.response.message.text(), answer.response.stop);
            let why = match end {
                StopReason::Refusal => Some("The model, or a filter in front of it, declined to answer this.".into()),
                _ if text.trim().is_empty() => Some("The model sent an empty reply.".to_owned()),
                _ => None,
            };
            Said { text, cut: end == StopReason::MaxTokens, why }
        }
        Err(broken) => Said { text: broken.said, cut: true, why: broken.error.map(|error| error.message) },
    }
}
