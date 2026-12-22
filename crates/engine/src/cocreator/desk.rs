//! A session with a Co-Creator, and the file it is kept in.
//!
//! Everything that happens is an [`Entry`], and is in the session's file before anything else comes
//! of it. What the desk knows is worked out from its entries alone, in the same way whether one has
//! just happened or is read back. So a session that is opened again goes on exactly where it was,
//! down to the letters a provider has in its cache.

use std::collections::BTreeSet;
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wackchatter_library::Journal;
use wackchatter_story::draft::{Change, Draft};
use wackchatter_story::js;
use wackchatter_story::random::Random;
use wackcore::agent::compaction;
use wackcore::{Block, Message, Role, Usage};

use super::tools::{self, Bench, Done, Reference, Test};
use super::words::{self, Past};
use super::{Kind, Writer};
use crate::model::Outgoing;

/// Errors are sentences for the person at the desk.
pub type Result<T, E = String> = std::result::Result<T, E>;

pub(super) const BUSY: &str = "It is still working on the last thing you said.";

/// Goes up when an older app couldn't read what this one writes.
const VERSION: u32 = 1;

/// Something that happened in a session, as a line of its file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum Entry {
    /// The first line of every session.
    Start { version: u32, id: String, kind: Kind, draft: Draft, at: Timestamp },
    /// What the model is told to be from here on: the person's part of it, and a fingerprint of
    /// the app's own part and the tools, which an update may change.
    Setup { own: String, print: u32 },
    /// The draft in full, which a conversation begins with, and begins again with when a summary
    /// takes the place of all but the last `kept` messages.
    Opening {
        text: String,
        /// What there is to learn from, by name, as the model now knows.
        #[serde(default)]
        references: Vec<String>,
        #[serde(default)]
        kept: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// What writing the summary used.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
    },
    /// What the app told the model that others did to the draft, and to what there is to learn from.
    Note {
        text: String,
        #[serde(default)]
        references: Vec<String>,
    },
    /// What the person said.
    Said { text: String, at: Timestamp },
    /// What the model said, and which tools it called.
    Reply {
        message: Message,
        model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
        /// It was stopped, or broke off.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unfinished: bool,
        at: Timestamp,
    },
    /// What came of a call, with the edit it made. They are one line, so that there is never one
    /// without the other.
    Answer {
        call: String,
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        failed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edit: Option<Edit>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        test: Option<Test>,
    },
    /// An edit by the person.
    Edit(Edit),
}

/// A change to the draft, with all it takes to undo it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    /// Counted from 1. The model is told these, and so can the person be.
    pub id: u32,
    pub by: By,
    /// What was changed, in a few words.
    pub what: String,
    pub changes: Vec<Change>,
    /// The edit this one takes back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoes: Option<u32>,
    pub at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Model,
    Person,
}

/// A session, open to be worked on.
#[derive(Debug)]
pub struct Desk {
    journal: Journal,
    entries: Vec<Entry>,
    references: Vec<Reference>,
    /// The model is at work, and nobody else may speak.
    pub(super) busy: bool,
    pub(super) now: Now,
}

/// What a session has come to: everything that follows from its entries, and nothing else.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Now {
    pub kind: Kind,
    pub id: String,
    pub own: String,
    pub print: u32,
    pub draft: Draft,
    pub edits: Vec<Edit>,
    pub told: Told,
    /// The conversation as it is sent.
    pub messages: Vec<Message>,
    /// Messages before this one were written after something else than now stands before them, and
    /// some models take none of their thoughts back then.
    pub loose: usize,
    /// What the last reply used, and how many messages that covers.
    pub counted: Option<(Usage, usize)>,
    pub summary: Option<String>,
    /// How much of the first message is the app's.
    pub opening: usize,
}

/// What the model has been told, which is what it believes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Told {
    pub draft: Draft,
    /// Those of its edits it knows are undone.
    pub undone: BTreeSet<u32>,
    /// The first edit it can look back on. A summary took the ones before.
    pub since: u32,
    pub references: Vec<String>,
}

impl Now {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            id: String::new(),
            own: String::new(),
            print: 0,
            draft: Draft::default(),
            edits: Vec::new(),
            told: Told::default(),
            messages: Vec::new(),
            loose: 0,
            counted: None,
            summary: None,
            opening: 0,
        }
    }

    fn take(&mut self, entry: &Entry) {
        match entry {
            Entry::Start { id, draft, .. } => (self.id, self.draft) = (id.clone(), draft.clone()),
            Entry::Setup { own, print } => {
                (self.own, self.print) = (own.clone(), *print);
                self.loose = self.messages.len();
            }
            Entry::Opening { text, references, kept, summary, .. } => {
                let kept = self.messages.split_off(self.messages.len().saturating_sub(*kept));
                self.messages = vec![Message::user(text)];
                for message in kept {
                    match &message.content[..] {
                        [Block::Text { text }] if message.role == Role::User => self.hear(text),
                        _ => self.messages.push(message),
                    }
                }
                self.loose = self.messages.len();
                (self.counted, self.summary, self.opening) = (None, summary.clone(), text.len());
                self.told.since = self.next_edit();
                self.know(references);
            }
            Entry::Note { text, references } => {
                self.hear(text);
                self.know(references);
            }
            Entry::Said { text, .. } => self.hear(text),
            Entry::Reply { message, usage, .. } => {
                self.messages.push(message.clone());
                self.counted = usage.map(|usage| (usage, self.messages.len()));
            }
            Entry::Answer { call, text, failed, edit, .. } => {
                if let Some(edit) = edit {
                    self.make(edit);
                    edit.changes.iter().for_each(|change| self.told.draft.follow(change));
                }
                let result = if *failed { Block::error(call, text) } else { Block::result(call, text) };
                match self.messages.last_mut() {
                    Some(last) if last.role == Role::User => last.content.push(result),
                    _ => self.messages.push(Message::tool_results([result])),
                }
            }
            Entry::Edit(edit) => self.make(edit),
        }
    }

    fn make(&mut self, edit: &Edit) {
        edit.changes.iter().for_each(|change| self.draft.make(change));
        self.edits.push(edit.clone());
    }

    /// Adds to what the model hears next. Everything since its last words goes as one message, as
    /// not every provider takes two of the same side in a row.
    fn hear(&mut self, text: &str) {
        match self.messages.last_mut() {
            Some(last) if last.role == Role::User => match last.content.last_mut() {
                Some(Block::Text { text: said }) => {
                    said.push_str("\n\n");
                    said.push_str(text);
                }
                _ => last.content.push(Block::Text { text: text.into() }),
            },
            _ => self.messages.push(Message::user(text)),
        }
    }

    /// The model knows the draft as it is now.
    fn know(&mut self, references: &[String]) {
        self.told.draft = self.draft.clone();
        self.told.undone = self.undone();
        self.told.references = references.to_vec();
    }

    fn next_edit(&self) -> u32 {
        self.edits.last().map_or(0, |edit| edit.id) + 1
    }

    fn is_undone(&self, edit: u32) -> bool {
        self.edits.iter().any(|other| other.undoes == Some(edit) && !self.is_undone(other.id))
    }

    /// Those of the model's edits that are undone.
    fn undone(&self) -> BTreeSet<u32> {
        let theirs = self.edits.iter().filter(|edit| edit.by == By::Model);
        theirs.map(|edit| edit.id).filter(|id| self.is_undone(*id)).collect()
    }

    /// The model's calls that nobody has answered yet.
    fn open_calls(&self) -> Vec<String> {
        let Some(reply) = self.messages.iter().rposition(|message| message.role == Role::Assistant) else {
            return Vec::new();
        };
        let answered = |id: &str| {
            let mut blocks = self.messages[reply + 1..].iter().flat_map(|message| &message.content);
            blocks.any(|block| matches!(block, Block::ToolResult { tool_use_id, .. } if tool_use_id == id))
        };
        let calls = self.messages[reply].tool_uses().map(|(id, ..)| id);
        calls.filter(|id| !answered(id)).map(str::to_owned).collect()
    }
}

/// What can be put into a summary.
pub(super) struct Foldable {
    pub messages: Vec<Message>,
    pub summary: Option<String>,
    /// How many of the latest messages stay as they are.
    pub kept: usize,
}

impl Desk {
    /// Starts a session, in a file that isn't there yet.
    pub fn create(path: &Path, kind: Kind, draft: Draft, own: &str, references: Vec<Reference>) -> Result<Self> {
        let journal = Journal::create(path).map_err(|error| error.to_string())?;
        let mut desk = Self { journal, entries: Vec::new(), references, busy: false, now: Now::new(kind) };
        desk.record(Entry::Start { version: VERSION, id: Random::new().uuid(), kind, draft, at: Timestamp::now() })?;
        desk.record(Entry::Setup { own: own.into(), print: print(kind) })?;
        Ok(desk)
    }

    /// Goes on with one.
    pub fn open(path: &Path, references: Vec<Reference>) -> Result<Self> {
        let (journal, lines) = Journal::open::<Value>(path).map_err(|error| error.to_string())?;
        let damaged = |why: &str| format!("This session can't be opened: {why}.");
        let version = lines.first().and_then(|start| start.get("version")).and_then(Value::as_u64);
        if version.is_some_and(|version| version > u64::from(VERSION)) {
            return Err(damaged("a newer WackChatter wrote it"));
        }
        let entries = lines.into_iter().map(serde_json::from_value).collect::<Result<Vec<Entry>, _>>();
        let entries = entries.map_err(|error| damaged(&error.to_string()))?;
        let Some(Entry::Start { kind, .. }) = entries.first() else { return Err(damaged("its beginning is missing")) };
        let mut now = Now::new(*kind);
        entries.iter().for_each(|entry| now.take(entry));
        let mut desk = Self { journal, entries, references, busy: false, now };
        let print = print(desk.now.kind);
        if desk.now.print != print {
            desk.record(Entry::Setup { own: desk.now.own.clone(), print })?;
        }
        Ok(desk)
    }

    pub fn kind(&self) -> Kind {
        self.now.kind
    }

    pub fn draft(&self) -> &Draft {
        &self.now.draft
    }

    /// Everything that happened, oldest first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn edits(&self) -> &[Edit] {
        &self.now.edits
    }

    /// Whether an edit has been taken back, and that hasn't been in turn.
    pub fn is_undone(&self, edit: u32) -> bool {
        self.now.is_undone(edit)
    }

    /// The person says something. The model answers when it is next run.
    pub fn say(&mut self, words: &str) -> Result<()> {
        if self.busy {
            return Err(BUSY.into());
        }
        self.settle()?;
        if self.now.messages.is_empty() {
            self.show(None, 0, None)?
        } else {
            self.brief()?
        }
        self.record(Entry::Said { text: words.trim().into(), at: Timestamp::now() })
    }

    /// The person changes the draft by hand. The edit's number, if that changed anything.
    pub fn change(&mut self, what: &str, changes: Vec<Change>) -> Result<Option<u32>> {
        if changes.is_empty() {
            return Ok(None);
        }
        self.by_hand(what, changes, None).map(Some)
    }

    /// Takes an edit back, or an undo.
    pub fn undo(&mut self, edit: u32) -> Result<u32> {
        let Some(undone) = self.now.edits.iter().find(|other| other.id == edit) else {
            return Err("There is no such edit.".into());
        };
        if self.is_undone(edit) {
            return Err("This edit is undone already.".into());
        }
        let changes = self.now.draft.undoing(&undone.changes);
        let changes = changes.map_err(|_| "Something newer changed the same words. Undo that first.")?;
        let what = undone.what.clone();
        self.by_hand(&what, changes, Some(edit))
    }

    fn by_hand(&mut self, what: &str, changes: Vec<Change>, undoes: Option<u32>) -> Result<u32> {
        let edit =
            Edit { id: self.now.next_edit(), by: By::Person, what: what.into(), changes, undoes, at: Timestamp::now() };
        let id = edit.id;
        self.record(Entry::Edit(edit))?;
        Ok(id)
    }

    /// Changes which cards or presets there are to learn from.
    pub fn refer(&mut self, references: Vec<Reference>) {
        self.references = references;
    }

    /// Changes the person's part of the instructions. The provider reads the whole conversation
    /// again after that, so it isn't something to do every minute.
    pub fn instruct(&mut self, own: &str) -> Result<()> {
        if own == self.now.own { Ok(()) } else { self.record(Entry::Setup { own: own.into(), print: self.now.print }) }
    }

    fn record(&mut self, entry: Entry) -> Result<()> {
        self.journal.add(&entry).map_err(|error| error.to_string())?;
        self.now.take(&entry);
        self.entries.push(entry);
        Ok(())
    }

    /// Shows the model the draft, and what there is to learn from.
    fn show(&mut self, past: Option<&Past<'_>>, kept: usize, usage: Option<Usage>) -> Result<()> {
        let references: Vec<&Reference> = self.references.iter().collect();
        let text = words::opening(self.now.kind, &self.now.draft, &references, past);
        let names = references.iter().map(|reference| reference.name.clone()).collect();
        let summary = past.map(|past| past.summary.to_owned());
        self.record(Entry::Opening { text, references: names, kept, summary, usage })
    }

    /// Tells the model everything others did to the draft since it last heard of it. To be done
    /// before every request.
    pub(super) fn brief(&mut self) -> Result<()> {
        let mut news = Vec::new();
        // Its own edits it can look back on, so it is only told which are gone, the latest first.
        let mut believed = self.now.told.draft.clone();
        let undone = self.now.undone();
        for edit in self.now.edits.iter().filter(|edit| edit.id >= self.now.told.since).rev() {
            if undone.contains(&edit.id) && !self.now.told.undone.contains(&edit.id) {
                believed.undoing(&edit.changes).unwrap_or_default().iter().for_each(|change| believed.make(change));
                news.push(format!("The user undid your edit {} ({}).", edit.id, edit.what));
            }
        }
        for edit in self.now.edits.iter().filter(|edit| edit.id >= self.now.told.since) {
            if self.now.told.undone.contains(&edit.id) && !undone.contains(&edit.id) {
                edit.changes.iter().for_each(|change| believed.follow(change));
                news.push(format!("The user brought your edit {} back ({}).", edit.id, edit.what));
            }
        }
        news.extend(self.now.kind.news(&believed, &self.now.draft));
        let known = &self.now.told.references;
        let names: Vec<String> = self.references.iter().map(|reference| reference.name.clone()).collect();
        let new: Vec<&Reference> = self.references.iter().filter(|each| !known.contains(&each.name)).collect();
        news.extend(words::picked(self.now.kind, &new));
        for gone in known.iter().filter(|name| !names.contains(name)) {
            news.push(format!("The user put “{gone}” away, so don't learn from it any more."));
        }
        if news.is_empty() {
            return Ok(());
        }
        self.record(Entry::Note { text: words::note(&news.join("\n")), references: names })
    }

    /// A provider takes no conversation in which a call was never answered. One that has none was
    /// cut short by the app closing.
    pub(super) fn settle(&mut self) -> Result<()> {
        self.refuse("The app was closed before this ran, so nothing was done.")
    }

    /// Answers every open call with why it wasn't run.
    pub(super) fn refuse(&mut self, why: &str) -> Result<()> {
        for call in self.now.open_calls() {
            self.record(Entry::Answer { call, text: why.into(), failed: true, edit: None, test: None })?;
        }
        Ok(())
    }

    pub(super) fn reply(
        &mut self,
        message: Message,
        model: &str,
        usage: Option<Usage>,
        unfinished: bool,
    ) -> Result<()> {
        self.record(Entry::Reply { message, model: model.into(), usage, unfinished, at: Timestamp::now() })
    }

    /// Runs one of the model's calls: the number of the edit it made, and whether it failed.
    pub(super) fn run(&mut self, call: &str, tool: &str, input: &Value) -> Result<(Option<u32>, bool)> {
        let id = self.now.next_edit();
        let (draft, seen) = (&self.now.draft, &self.now.told.draft);
        let bench = Bench { draft, seen, references: &self.references, edit: id };
        let (mut failed, mut edit, mut test) = (false, None, None);
        let text = match tools::run(self.now.kind, tool, input, &bench) {
            Ok(Done::Told(told)) => told,
            Ok(Done::Edit { what, changes, told }) => {
                edit = Some(Edit { id, by: By::Model, what, changes, undoes: None, at: Timestamp::now() });
                format!("Edit {id}: {told}")
            }
            Ok(Done::Test(proposed)) => {
                test = Some(proposed);
                "It is in the test panel. The user decides whether to run it, so finish your turn.".into()
            }
            Err(why) => {
                failed = true;
                why
            }
        };
        let made = edit.is_some().then_some(id);
        self.record(Entry::Answer { call: call.into(), text, failed, edit, test })?;
        Ok((made, failed))
    }

    /// The next request. It is the last one with something added to its end, until a summary
    /// takes the place of its beginning.
    pub(super) fn asking(&self, writer: &Writer<'_>) -> Outgoing {
        let mut outgoing = writer.model.converse(writer.effort, writer.sampling, &self.now.id);
        outgoing.request = outgoing.request.system(words::instructions(self.now.kind, &self.now.own));
        outgoing.request.tools = self.now.kind.tools();
        let loose = if writer.model.takes().bound_reasoning { self.now.loose } else { 0 };
        outgoing.request.messages = self.now.messages.clone();
        for message in &mut outgoing.request.messages[..loose] {
            message.content.retain(|block| !matches!(block, Block::Thinking { .. } | Block::Opaque { .. }));
        }
        outgoing
    }

    /// Whether the next thing to happen is the model's.
    pub(super) fn waits_for_model(&self) -> bool {
        self.now.messages.last().is_some_and(|last| last.role == Role::User)
    }

    /// How much of a model's context the next request takes, in tokens.
    pub fn context(&self) -> u64 {
        let messages = compaction::context_tokens(self.now.counted, &self.now.messages);
        // The provider counts everything it was sent, and an estimate only the messages.
        if self.now.counted.is_some() { messages } else { messages + self.around() }
    }

    /// How much of that was there before anything was said, about: a summary makes none of it shorter.
    pub(super) fn beginning(&self) -> u64 {
        self.around() + self.now.opening as u64 / 4
    }

    /// The instructions and the tools, which stand around every conversation.
    fn around(&self) -> u64 {
        let tools = self.now.kind.tools();
        let tools: usize = tools.iter().map(|tool| tool.description.len() + tool.input_schema.to_string().len()).sum();
        ((words::instructions(self.now.kind, &self.now.own).len() + tools) / 4) as u64
    }

    /// Everything but the last step: what the model said last and what came of it, or what the
    /// person did. `None` when there is nothing before that.
    pub(super) fn foldable(&self) -> Option<Foldable> {
        let last = self.now.messages.len().checked_sub(1)?;
        let answers = self.now.messages[last].content.iter().any(|block| matches!(block, Block::ToolResult { .. }));
        let from = if answers { last - 1 } else { last };
        let mut messages = self.now.messages[..from].to_vec();
        // The draft it began with is shown again as it is now, so it isn't part of what happened.
        if let Some(Block::Text { text }) = messages.first_mut()?.content.first_mut() {
            *text = text[self.now.opening..].trim_start().into();
        }
        let nothing = matches!(&messages[..], [only] if only.text().is_empty());
        (!nothing).then(|| Foldable {
            messages,
            summary: self.now.summary.clone(),
            kept: self.now.messages.len() - from,
        })
    }

    /// Puts a summary in the place of all but the last `kept` messages, behind the draft as it is.
    pub(super) fn fold(&mut self, summary: String, kept: usize, usage: Option<Usage>) -> Result<()> {
        // What was said since the last reply is still there, so it isn't quoted too.
        let replied = self.entries.iter().rposition(|entry| matches!(entry, Entry::Reply { .. })).unwrap_or(0);
        let said = self.entries[..replied].iter().filter_map(|entry| match entry {
            Entry::Said { text, .. } => Some(text.clone()),
            _ => None,
        });
        let said: Vec<String> = said.collect();
        let past = Past { summary: &summary, said: said.iter().map(String::as_str).collect() };
        self.show(Some(&past), kept, usage)
    }
}

/// What the app tells a model and lets it do, as a number that changes when they do.
fn print(kind: Kind) -> u32 {
    let tools = kind.tools();
    let tools = tools.iter().map(|tool| format!("{}{}{}", tool.name, tool.description, tool.input_schema));
    js::hash(&(words::instructions(kind, "") + &tools.collect::<String>()))
}
