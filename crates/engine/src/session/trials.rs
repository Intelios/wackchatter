//! The bench beside a preset: chats it is tried in, with what was changed and without.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use wackchatter_story::chat::{Chat, Message, Swipe};
use wackchatter_story::draft::{Draft, Side};
use wackchatter_story::js;
use wackchatter_story::prompt::{HISTORY, Role};
use wackchatter_story::scene::SOMEBODY;

use super::Face;
use crate::cast::{NO_CARD, Ready};
use crate::cocreator::{Given, Test};
use crate::service::Picked;
use crate::transcript::{Speaker, Transcript};

/// Who a preset is tried with. It stays the same for as long as the chat goes on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    /// The card's file. With none, only the preset says anything.
    pub card: Option<String>,
    pub persona: Option<String>,
    /// Which of the character's greetings it begins with, counted from 0.
    pub greeting: usize,
    /// The lorebooks that are on, besides the card's own and the persona's.
    pub books: Vec<String>,
    /// Whether the regex scripts run.
    pub scripts: bool,
}

/// What somebody does on the bench.
#[derive(Clone, Debug, PartialEq)]
pub enum Try {
    /// Begin a chat with these people.
    Begin(Setup),
    /// Look at another of them.
    Show(usize),
    /// Begin the one on screen again, as another one.
    Over,
    Remove(usize),
    /// Say this in it, and have it answered with the draft as it is.
    Say(String),
    /// Have the last thing answered once more: with what was changed, or as it was before.
    Run(Side),
    /// Look at another take of the last reply.
    Take(usize),
    Stop,
    /// Do what the model asked for at this line, or turn it down.
    Asked {
        line: usize,
        run: bool,
    },
    /// Show the last reply to the Co-Creator, with a few words about it.
    Give {
        note: String,
        with: With,
    },
}

/// What goes to the Co-Creator beside a reply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct With {
    /// What everything took.
    pub numbers: bool,
    /// All that was said before it.
    pub chat: bool,
    /// Everything that was sent for it.
    pub prompt: bool,
}

/// The bench, as the window draws it.
#[derive(Clone, Debug)]
pub struct Trials {
    pub list: Arc<[Line]>,
    /// The one on screen.
    pub at: usize,
    pub setup: Option<Arc<Setup>>,
    pub chat: Option<Arc<Transcript>>,
    /// Which preset each take of the last reply was written with, while the last thing is a reply.
    pub ran: Arc<[Ran]>,
    pub showing: usize,
    /// The side the reply that is being written is on.
    pub running: Option<Side>,
    /// Something is changed, so that there are two sides.
    pub changed: bool,
    /// What was sent for the last reply is still there to be shown.
    pub kept: bool,
    /// The last reply has been given to the Co-Creator.
    pub given: bool,
    pub asked: Option<Asked>,
    /// Whoever somebody would most likely try it with.
    pub usual: Arc<Setup>,
    pub model: Option<Picked>,
    /// Why nothing can be tried.
    pub blocked: Option<Arc<str>>,
}

/// One of the chats.
#[derive(Clone, Debug)]
pub struct Line {
    pub id: Arc<str>,
    pub who: Arc<Speaker>,
    pub face: Option<Arc<Face>>,
    pub writing: bool,
    /// Its last reply was written before something was changed.
    pub behind: bool,
}

/// What a take was written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ran {
    /// The draft, or what it was before.
    pub side: Side,
    /// It is the same now.
    pub current: bool,
}

/// A test the model would like to see run.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub line: usize,
    pub test: Arc<Test>,
    /// How many others it asked for that nobody has dealt with.
    pub more: usize,
}

/// A number for all that a preset says, the same for the same preset.
pub(crate) fn version(draft: &Draft) -> u32 {
    // The order in which its places were written says nothing about it.
    let places = draft.under("").into_iter();
    places.map(|place| js::hash(&format!("{place}\u{0}{}", draft.get(place)))).fold(0, |all, one| all ^ one)
}

/// Where a take notes which preset it was written with.
pub(crate) const RAN: &str = "ran";
/// Where it notes that the Co-Creator has seen it.
pub(crate) const GIVEN: &str = "given";

fn ran(take: &Swipe) -> Option<u32> {
    take.extra(RAN).and_then(Value::as_u64).and_then(|ran| u32::try_from(ran).ok())
}

/// The last reply in a chat, unless nobody has replied to anything yet.
pub(crate) fn last_reply(chat: &Chat) -> Option<&Message> {
    chat.messages.last().filter(|last| !last.yours && last.swipes().iter().any(|take| ran(take).is_some()))
}

/// What each of its takes was written with, where the draft is `now` and was `before`.
pub(crate) fn runs(reply: &Message, now: u32, before: u32) -> Vec<Ran> {
    let takes = reply.swipes().iter().map(|take| {
        let version = ran(take);
        // Without a change the two are one, and everything was written with the draft.
        let side = if now != before && version == Some(before) { Side::There } else { Side::Here };
        Ran { side, current: side == Side::There || version == Some(now) }
    });
    takes.collect()
}

/// What the last reply in a chat comes to for the Co-Creator.
pub(crate) fn report(
    chat: &Chat,
    (persona, runs): (Option<&str>, &[Ran]),
    with: With,
    ready: Option<&Ready>,
) -> Option<Given> {
    let reply = last_reply(chat)?;
    let take = reply.current();
    let who = &reply.name;
    let part = |name: &str, text: &str| format!("<{name}>\n{}\n</{name}>", text.trim());
    let side = |ran: Option<&Ran>| match ran {
        Some(Ran { side: Side::There, .. }) => "the preset as it was before the changes",
        Some(Ran { current: true, .. }) => "the draft as it is now",
        _ => "an earlier state of the draft",
    };
    let card = if chat.character == NO_CARD { "no card".to_owned() } else { format!("the card of {who}") };
    let mut parts = vec![format!(
        "Played with {card}, by {}. Written by {} with {}.",
        persona.unwrap_or("nobody in particular"),
        take.model().unwrap_or("the model"),
        side(runs.get(reply.selected())),
    )];
    let before = &chat.messages[..chat.messages.len() - 1];
    if with.chat {
        let said = before.iter().map(|message| format!("{}: {}", message.name, message.text().trim()));
        parts.push(part("conversation", &said.collect::<Vec<_>>().join("\n\n")));
    } else if let Some(said) = before.last().filter(|last| last.yours) {
        parts.push(part("message", said.text()));
    }
    parts.push(part("reply", take.text.as_str()));
    // The same thing answered with the other preset says more than either alone.
    let other = runs.get(reply.selected()).and_then(|shown| {
        let at = runs.iter().rposition(|ran| ran.side != shown.side)?;
        Some((at, &reply.swipes()[at]))
    });
    if let Some((at, other)) = other {
        parts.push(format!("The same message, answered with {}:", side(runs.get(at))));
        parts.push(part("other-reply", &other.text));
    }
    if with.numbers {
        parts.push(part("numbers", &numbers(take, ready)));
    }
    if let Some(ready) = ready.filter(|_| with.prompt) {
        let names = &ready.names.prompts;
        let messages = ready.prompt.messages.iter().map(|message| {
            let role = match message.role {
                Role::System => "system",
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            let named = |id: &String| match &**id {
                HISTORY => "the chat".to_owned(),
                id => names.get(id).map_or(id, String::as_str).to_owned(),
            };
            let from = message.from.iter().map(named).collect::<Vec<_>>().join(", ");
            format!("[{role}, from {from}]\n{}", message.text.trim())
        });
        parts.push(part("sent", &messages.collect::<Vec<_>>().join("\n\n")));
    }
    let text = parts.join("\n\n");
    Some(Given { who: who.clone(), text: format!("<test-report>\n{text}\n</test-report>") })
}

/// What a take took, in words.
fn numbers(take: &Swipe, ready: Option<&Ready>) -> String {
    let count = |key: &str| take.extra(key).and_then(Value::as_u64);
    let mut lines = Vec::new();
    if let Some(tokens) = count("prompt_tokens").or_else(|| ready.map(|ready| ready.prompt.tokens as u64)) {
        let cached = count("cached_tokens").filter(|cached| *cached > 0);
        let cached = cached.map(|cached| format!(", {cached} of them read from the cache")).unwrap_or_default();
        lines.push(format!("Sent: {tokens} tokens{cached}."));
    }
    if let Some(tokens) = count("token_count") {
        lines.push(format!("Reply: {tokens} tokens."));
    }
    let trace = |key: &str| take.extra("trace").and_then(|trace| trace.get(key)).and_then(Value::as_u64);
    if let Some(tokens) = trace("thinkingTokens") {
        lines.push(format!("Thinking: {tokens} tokens."));
    }
    if let Some(end) = trace("end") {
        lines.push(format!("Time: {:.1} seconds.", end as f64 / 1000.0));
    }
    if take.cut_short() {
        lines.push("The reply was cut short.".into());
    }
    if let Some(ready) = ready {
        let fired: Vec<&str> = ready.lore.fired.iter().map(|fired| &*fired.entry.label).collect();
        if !fired.is_empty() {
            lines.push(format!("Lore that went in: {}.", fired.join(", ")));
        }
        if ready.prompt.dropped > 0 {
            lines.push(format!("Left out for room: the {} oldest messages.", ready.prompt.dropped));
        }
        for warning in &ready.prompt.warnings {
            let from = ready.names.prompts.get(&warning.source).map_or("", String::as_str);
            let from = if from.is_empty() { String::new() } else { format!(" in {from}") };
            lines.push(format!("Not filled in{from}: {}.", warning.text));
        }
    }
    lines.join("\n")
}

/// What somebody is called who has no persona.
pub(crate) fn called(persona: Option<&str>) -> &str {
    persona.unwrap_or(SOMEBODY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn chat(ran: &[u32], shown: usize) -> Chat {
        let takes = ran.iter().enumerate().map(|(n, ran)| {
            let mut take = Swipe::new(format!("Take {n}."), "");
            take.set_extra(RAN, *ran);
            take.set_extra("token_count", 12);
            take
        });
        let mut takes = takes.collect::<Vec<_>>().into_iter();
        let mut reply = Message::new("b", "Mira", false, takes.next().unwrap());
        reply.push_behind(takes);
        reply.select(shown);
        let hello = Message::new("a", "Tom", true, Swipe::new("Hello?", ""));
        Chat { character: "Mira.png".into(), messages: vec![hello, reply], ..Chat::default() }
    }

    #[test]
    fn a_version_is_what_a_preset_says_and_not_how_it_came_to() {
        let mut one = Draft::default();
        let mut other = Draft::default();
        let change = |place: &str, value: Value| wackchatter_story::draft::Change {
            place: place.into(),
            before: Value::Null,
            after: value,
        };
        let (a, b) = (change("temperature", json!(1)), change("prompt/main/content", json!("Hi.")));
        one.make(&a);
        one.make(&b);
        other.make(&b);
        assert_ne!(version(&one), version(&other));
        other.make(&a);
        assert_eq!(version(&one), version(&other));
    }

    #[test]
    fn takes_are_on_the_side_of_the_preset_they_were_written_with() {
        let chat = chat(&[1, 2, 3], 2);
        let reply = last_reply(&chat).unwrap();
        let here = |current| Ran { side: Side::Here, current };
        let there = Ran { side: Side::There, current: true };
        assert_eq!(runs(reply, 3, 1), [there, here(false), here(true)]);
        // Nothing is changed, or all of it was put back: there is only one side.
        assert_eq!(runs(reply, 1, 1), [here(true), here(false), here(false)]);
    }

    #[test]
    fn a_report_says_both_answers_and_what_they_were_written_with() {
        let chat = chat(&[1, 3], 1);
        let runs = runs(last_reply(&chat).unwrap(), 3, 1);
        let with = With { numbers: true, ..With::default() };
        let given = report(&chat, (Some("Tom"), &runs), with, None).unwrap();
        assert_eq!(given.who, "Mira");
        assert_eq!(
            given.text,
            "<test-report>\nPlayed with the card of Mira, by Tom. Written by the model with the draft as it is \
             now.\n\n<message>\nHello?\n</message>\n\n<reply>\nTake 1.\n</reply>\n\nThe same message, answered with \
             the preset as it was before the changes:\n\n<other-reply>\nTake 0.\n</other-reply>\n\n<numbers>\nReply: \
             12 tokens.\n</numbers>\n</test-report>"
        );
    }
}
