//! What was sent for a reply, part by part, and what is different from the time before.

use std::collections::HashMap;
use std::sync::Arc;

use wackchatter_story::lore::Lore;
use wackchatter_story::prompt::{HISTORY, Message, Prompt, Role};
use wackchatter_story::tokens::Counter;

use crate::cast::{Names, Ready};

/// A preview has this many letters.
const PREVIEW: usize = 90;

/// Everything that was sent for a reply.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    /// The key of the reply.
    pub of: Arc<str>,
    /// How long it is in all, by our own count.
    pub tokens: usize,
    /// In the order they were sent in.
    pub blocks: Vec<Block>,
    /// How many of the oldest messages were left out.
    pub dropped: usize,
    /// By how many tokens it is longer than its model can read, with no message left to leave out.
    pub over: Option<usize>,
    /// What is different from the one before in the same chat, while that is kept.
    pub changes: Vec<Change>,
    /// What went with the one before, and not with this one.
    pub gone: Vec<Gone>,
    /// The request itself.
    pub raw: Arc<str>,
}

/// One part of a prompt.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub name: String,
    pub source: Source,
    /// `None` when not all of it has the same.
    pub role: Option<Role>,
    /// These are messages of the chat.
    pub history: bool,
    pub lines: Vec<Line>,
    pub tokens: usize,
    pub mark: Option<Mark>,
}

/// One message of a block.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub who: Arc<str>,
    pub role: Role,
    pub text: Arc<str>,
    /// Its beginning, on one line.
    pub preview: Arc<str>,
    pub tokens: usize,
}

/// What a block is about, which gives it its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The preset's own.
    Preset,
    Card,
    You,
    Lore,
    Memory,
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    New,
    Edited,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub sign: Sign,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    Came,
    Went,
    Changed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gone {
    pub name: String,
    pub source: Source,
}

/// A prompt, and what is worth knowing about it.
#[derive(Clone, Copy)]
pub(crate) struct Told<'a> {
    pub prompt: &'a Prompt,
    pub lore: &'a Lore,
    pub names: &'a Names,
}

impl<'a> From<&'a Ready> for Told<'a> {
    fn from(Ready { prompt, lore, names, .. }: &'a Ready) -> Self {
        Self { prompt, lore, names }
    }
}

/// A run of a prompt's messages that were made from the same.
struct Run<'a> {
    from: &'a [String],
    /// Where its messages are in the prompt.
    at: std::ops::Range<usize>,
}

impl Sheet {
    /// Lays out what was sent for the reply with this key. `before` went before it in the same
    /// chat, and the model can read as much as `room`.
    pub(crate) fn new(
        of: Arc<str>,
        now: Told<'_>,
        before: Option<Told<'_>>,
        room: Option<u64>,
        raw: String,
        counter: &Counter,
    ) -> Self {
        let Told { prompt, names, .. } = now;
        let (changes, marks, gone) = before.map(|before| differences(before, now)).unwrap_or_default();
        let speakers: HashMap<Role, Arc<str>> = [
            (Role::System, "system"),
            (Role::User, names.persona.as_deref().unwrap_or("You")),
            (Role::Assistant, &names.character),
        ]
        .map(|(role, name)| (role, name.into()))
        .into();
        let line = |message: &Message| Line {
            who: Arc::clone(&speakers[&message.role]),
            role: message.role,
            text: message.text.as_str().into(),
            preview: preview(&message.text).into(),
            tokens: counter.text(&message.text),
        };
        let blocks = runs(prompt).into_iter().map(|run| {
            let messages = &prompt.messages[run.at];
            let lines: Vec<Line> = messages.iter().map(line).collect();
            let same = lines.iter().all(|line| line.role == lines[0].role);
            Block {
                name: name(run.from, names),
                source: source(run.from),
                role: same.then(|| lines[0].role),
                history: is_history(run.from),
                tokens: lines.iter().map(|line| line.tokens).sum(),
                mark: marks.iter().find(|(from, _)| *from == run.from).map(|(_, mark)| *mark),
                lines,
            }
        });
        let blocks: Vec<Block> = blocks.collect();
        let room = room.map(|room| room as usize);
        Self {
            of,
            tokens: prompt.tokens,
            dropped: prompt.dropped,
            over: room.filter(|room| prompt.tokens > *room).map(|room| prompt.tokens - room),
            blocks,
            changes,
            gone,
            raw: raw.into(),
        }
    }
}

/// One run for each part, except that the chat is split by whatever went in among its messages.
fn runs(prompt: &Prompt) -> Vec<Run<'_>> {
    let mut runs: Vec<Run<'_>> = Vec::new();
    for (n, message) in prompt.messages.iter().enumerate() {
        let from = &message.from[..];
        let joins = is_history(from) || matches!(from, [one] if one == "dialogueExamples");
        match runs.last_mut().filter(|last| joins && last.from == from) {
            Some(last) => last.at.end = n + 1,
            None => runs.push(Run { from, at: n..n + 1 }),
        }
    }
    runs
}

type Marks<'a> = Vec<(&'a [String], Mark)>;

/// Lore that came and went, messages that no longer fit, and every part that is new, gone or
/// edited. The chat itself always moves on, so nothing is said of that. Nor of the text of lore,
/// which the names account for.
fn differences<'a>(before: Told<'a>, now: Told<'a>) -> (Vec<Change>, Marks<'a>, Vec<Gone>) {
    let mut changes = Vec::new();
    let mut note = |sign, text: String| changes.push(Change { sign, text });
    let lore = |told: Told<'a>| {
        let mut labels: Vec<&str> = Vec::new();
        for fired in &told.lore.fired {
            if !labels.contains(&&*fired.entry.label) {
                labels.push(&fired.entry.label);
            }
        }
        labels
    };
    let (was, is) = (lore(before), lore(now));
    is.iter().filter(|name| !was.contains(name)).for_each(|name| note(Sign::Came, format!("lore · {name}")));
    was.iter().filter(|name| !is.contains(name)).for_each(|name| note(Sign::Went, format!("lore · {name}")));
    let dropped = now.prompt.dropped.saturating_sub(before.prompt.dropped);
    if dropped > 0 {
        let messages = if dropped == 1 { "message" } else { "messages" };
        note(Sign::Went, format!("{dropped} old {messages} no longer fit"));
    }

    let (was, is) = (texts(before.prompt), texts(now.prompt));
    let text = |texts: &[(&'a [String], String)], from: &[String]| {
        texts.iter().find(|(other, _)| *other == from).map(|(_, text)| text.clone())
    };
    let mut marks = Vec::new();
    for (from, words) in &is {
        let name = name(from, now.names);
        match text(&was, from) {
            None => {
                marks.push((*from, Mark::New));
                note(Sign::Came, name);
            }
            Some(old) if old != *words => {
                marks.push((*from, Mark::Edited));
                note(Sign::Changed, format!("{name} edited"));
            }
            Some(_) => {}
        }
    }
    let mut gone = Vec::new();
    for (from, _) in was.iter().filter(|(from, _)| text(&is, from).is_none()) {
        let name = name(from, before.names);
        note(Sign::Went, name.clone());
        gone.push(Gone { name, source: source(from) });
    }
    (changes, marks, gone)
}

/// What each part of a prompt says, by what it was made from.
fn texts(prompt: &Prompt) -> Vec<(&[String], String)> {
    let mut texts: Vec<(&[String], String)> = Vec::new();
    for message in &prompt.messages {
        if is_history(&message.from) || source(&message.from) == Source::Lore {
            continue;
        }
        match texts.iter_mut().find(|(from, _)| *from == message.from) {
            Some((_, text)) => {
                text.push('\n');
                text.push_str(&message.text);
            }
            None => texts.push((&message.from, message.text.clone())),
        }
    }
    texts
}

fn is_history(from: &[String]) -> bool {
    matches!(from, [one] if one == HISTORY)
}

/// Several parts that were joined go by the first of them.
pub(crate) fn source(from: &[String]) -> Source {
    match from.first().map_or("", String::as_str) {
        HISTORY | "newChatPrompt" | "sendIfEmpty" => Source::History,
        "worldInfoBefore" | "worldInfoAfter" | "worldInfoDepth" => Source::Lore,
        "charDescription" | "charPersonality" | "scenario" | "dialogueExamples" => Source::Card,
        "personaDescription" => Source::You,
        "memories" | "summary" => Source::Memory,
        _ => Source::Preset,
    }
}

pub(crate) fn name(from: &[String], names: &Names) -> String {
    let each = from.iter().map(|one| {
        let known = match one.as_str() {
            "main" => "Main prompt",
            "jailbreak" => "Post-history instructions",
            "nsfw" => "Auxiliary prompt",
            "enhanceDefinitions" => "Enhance definitions",
            "charDescription" => return format!("{} · description", names.character),
            "charPersonality" => return format!("{} · personality", names.character),
            "scenario" => "Scenario",
            "personaDescription" => {
                return names.persona.as_ref().map_or("Your persona".into(), |name| format!("Your persona · {name}"));
            }
            "dialogueExamples" => "Example dialogue",
            "worldInfoBefore" => "Lore, before the card",
            "worldInfoAfter" => "Lore, after the card",
            "worldInfoDepth" => "Lore, in the chat",
            "authorNote" => "Author’s note",
            "memories" => "Story memory",
            "summary" => "Summary",
            "guides" => "Guides",
            "guidance" => "Guidance",
            "impersonate" => "Impersonation prompt",
            "newChatPrompt" => "New chat marker",
            "continueNudge" => "Continue nudge",
            "sendIfEmpty" => "Empty message filler",
            HISTORY => "Chat history",
            // The preset's own have the name they were given in it.
            other => names.prompts.get(other).map_or(other, String::as_str),
        };
        known.to_owned()
    });
    each.collect::<Vec<_>>().join(" + ")
}

fn preview(text: &str) -> String {
    let mut words = text.split_whitespace();
    let mut line = words.next().unwrap_or_default().to_owned();
    let mut letters = line.chars().count();
    for word in words {
        if letters > PREVIEW {
            break;
        }
        line.push(' ');
        line.push_str(word);
        letters += 1 + word.chars().count();
    }
    if let Some((end, _)) = line.char_indices().nth(PREVIEW) {
        line.truncate(end);
        line.push('…');
    }
    line
}

#[cfg(test)]
mod tests {
    use wackchatter_story::lore::{Fired, Owner, Placement, Reason, Which};
    use wackchatter_story::tokens::Encoding;

    use super::*;

    struct Sent {
        prompt: Prompt,
        lore: Lore,
        names: Names,
    }

    fn put_together(lore: &[&str], messages: &[(Role, &str, &[&str])], dropped: usize) -> Sent {
        let fired = |label: &&str| Fired {
            entry: Which { owner: Owner::Card, book: "Book".into(), uid: 1, label: (*label).into() },
            text: "fog".into(),
            tokens: 1,
            weight: 100.0,
            placement: Placement::Before,
            moved_from: None,
            reason: Reason::Always,
            round: 0,
        };
        let messages = messages.iter().map(|(role, text, from)| Message {
            role: *role,
            text: (*text).into(),
            name: None,
            from: from.iter().map(|one| (*one).into()).collect(),
        });
        Sent {
            prompt: Prompt { messages: messages.collect(), tokens: 40, dropped, ..Prompt::default() },
            lore: Lore { fired: lore.iter().map(fired).collect(), ..Lore::default() },
            names: Names {
                character: "Mika".into(),
                persona: Some("Wren".into()),
                prompts: [("custom1".to_owned(), "Tone".to_owned())].into(),
            },
        }
    }

    fn sent(lore: &[&str], main: &str, tone: bool, dropped: usize) -> Sent {
        let mut messages: Vec<(Role, &str, &[&str])> = vec![
            (Role::System, main, &["main"]),
            (Role::System, "Mika runs\n  the bookshop.", &["charDescription"]),
            (Role::System, "Dry.", &["custom1"]),
            (Role::User, "hi", &[HISTORY]),
            (Role::Assistant, "hello", &[HISTORY]),
            (Role::System, "fog", &["worldInfoDepth", "authorNote"]),
            (Role::User, "tavern?", &[HISTORY]),
        ];
        if !tone {
            messages.remove(2);
        }
        put_together(lore, &messages, dropped)
    }

    fn laid_out(now: &Sent, before: Option<&Sent>, room: Option<u64>) -> Sheet {
        fn told(Sent { prompt, lore, names }: &Sent) -> Told<'_> {
            Told { prompt, lore, names }
        }
        Sheet::new("a".into(), told(now), before.map(told), room, "{}".into(), &Counter::new(Encoding::Cl100k))
    }

    #[test]
    fn blocks_go_in_the_order_they_were_sent_and_the_chat_is_split_by_what_went_in_among_it() {
        let sheet = laid_out(&sent(&[], "Write.", true, 0), None, None);
        let brief: Vec<_> = sheet.blocks.iter().map(|one| (&*one.name, one.source, one.lines.len())).collect();
        assert_eq!(
            brief,
            [
                ("Main prompt", Source::Preset, 1),
                ("Mika · description", Source::Card, 1),
                ("Tone", Source::Preset, 1),
                ("Chat history", Source::History, 2),
                ("Lore, in the chat + Author’s note", Source::Lore, 1),
                ("Chat history", Source::History, 1),
            ]
        );
        assert_eq!((sheet.blocks[0].role, sheet.blocks[3].role), (Some(Role::System), None));
        assert_eq!(&*sheet.blocks[1].lines[0].preview, "Mika runs the bookshop.");
        assert_eq!(sheet.blocks[3].lines.iter().map(|line| &*line.who).collect::<Vec<_>>(), ["Wren", "Mika"]);
        assert!(sheet.blocks.iter().all(|one| one.tokens > 0 && one.mark.is_none()) && sheet.changes.is_empty());
    }

    #[test]
    fn what_is_different_from_the_one_before() {
        let before = sent(&["Harbor rules", "Weather"], "Write.", true, 0);
        let now = sent(&["Weather", "The Gilded Rose"], "Write well.", false, 2);
        let sheet = laid_out(&now, Some(&before), None);
        let changes: Vec<_> = sheet.changes.iter().map(|change| (change.sign, &*change.text)).collect();
        assert_eq!(
            changes,
            [
                (Sign::Came, "lore · The Gilded Rose"),
                (Sign::Went, "lore · Harbor rules"),
                (Sign::Went, "2 old messages no longer fit"),
                (Sign::Changed, "Main prompt edited"),
                (Sign::Went, "Tone"),
            ]
        );
        let marks: Vec<_> = sheet.blocks.iter().filter_map(|one| Some((&*one.name, one.mark?))).collect();
        assert_eq!(marks, [("Main prompt", Mark::Edited)]);
        assert_eq!(sheet.gone, [Gone { name: "Tone".into(), source: Source::Preset }]);
    }

    #[test]
    fn a_prompt_too_long_for_its_model_says_by_how_much() {
        let now = sent(&[], "Write.", true, 0);
        assert_eq!([Some(30), Some(40), None].map(|room| laid_out(&now, None, room).over), [Some(10), None, None]);
    }

    #[test]
    fn a_preview_is_the_beginning_on_one_line() {
        assert_eq!(preview("  One\n\n two\tthree "), "One two three");
        assert_eq!(preview(&"a".repeat(90)), "a".repeat(90));
        assert_eq!(preview(&"a".repeat(91)), format!("{}…", "a".repeat(90)));
        assert_eq!(preview(&"ab ".repeat(400)).chars().count(), 91);
        assert_eq!(preview(""), "");
    }
}
