//! A session with a Co-Creator, and the file it is kept in.
//!
//! Everything that happens is an [`Entry`], and is in the session's file before anything else comes
//! of it. What the desk knows is worked out from its entries alone, in the same way whether one has
//! just happened or is read back. So a session that is opened again goes on exactly where it was,
//! down to the letters a provider has in its cache.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use jiff::{Timestamp, Zoned};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use wackchatter_library::Journal;
use wackchatter_story::draft::{Change, Draft};
use wackchatter_story::random::Random;
use wackchatter_story::{js, passage};
use wackcore::agent::compaction;
use wackcore::{Block, Message, Role, Usage};

use super::thread::{Thread, Turn};
use super::tools::{self, Bench, Done, Reference, Test};
use super::words::{self, Past};
use super::{Kind, Writer};
use crate::model::Outgoing;
use crate::session::called;
use crate::transcript::{Cached, Prompt};

/// Errors are sentences for the person at the desk.
pub type Result<T, E = String> = std::result::Result<T, E>;

pub(super) const BUSY: &str = "It is still working on the last thing you said.";
const IN_THE_WAY: &str = "Something newer changed the same words. Undo that first.";

/// How long what somebody types may take to get here. Nobody sees what a model wrote and answers it that fast.
const ON_ITS_WAY: Duration = Duration::from_millis(500);

/// Goes up when an older app couldn't read what this one writes. Drafts of cards from before the second have
/// no [`Entry::Grown`] parts.
pub(super) const VERSION: u32 = 2;

/// Something a person gives a model to look at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    /// Whose reply it is, for whoever reads the conversation.
    pub who: String,
    /// All of it, as the model gets it.
    pub text: String,
}

/// Something that happened in a session, as a line of its file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum Entry {
    /// The first line of every session. `file` is the card or the preset it is about, unless that is
    /// a new one.
    Start {
        version: u32,
        id: String,
        kind: Kind,
        draft: Draft,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
        at: Timestamp,
    },
    /// What the model is told to be from here on: the person's part of it, and a fingerprint of
    /// the app's own part and the tools, which an update may change.
    Setup { own: String, print: u32 },
    /// The draft in full, which a conversation begins with, and begins again with when a summary
    /// takes the place of all but the last `kept` messages.
    Opening {
        text: String,
        /// What there is to learn from, by name, as the model now knows.
        #[serde(default)]
        references: Vec<Known>,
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
        references: Vec<Known>,
    },
    /// What the person said.
    Said {
        text: String,
        /// Something they gave along with it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        given: Option<Given>,
        at: Timestamp,
    },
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
    /// This turn of the conversation and all after it no longer count.
    Back { turn: usize },
    /// Nor does what came of the last thing the person said. Another take of that follows.
    Again,
    /// The take with this number, counted from 0, counts again in place of the one that did.
    Take { number: usize },
    /// Something about the session that isn't in its draft, such as which model it is held with.
    Set { what: String, to: Value },
    /// The draft went into the library, into this file.
    Saved {
        file: String,
        /// The draft as it is there.
        draft: Draft,
        /// What the file calls the entries that have another name here.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        names: BTreeMap<String, String>,
        at: Timestamp,
    },
    /// The file it is about is called this now, or is gone.
    Moved { file: Option<String> },
    /// The parts of the card that a draft had no place for when the session began.
    Grown { draft: Draft },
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
    /// That was because the take it belongs to was put aside. It comes back with that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aside: bool,
    pub at: Timestamp,
}

/// What a model's last reply did to one place of the draft.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub place: String,
    /// What would stand there without it.
    pub before: Value,
    /// Its edits to that place, oldest first.
    pub edits: Vec<u32>,
    /// Those of them that were undone.
    pub undone: Vec<u32>,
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
    typing: Option<Typing>,
    /// What somebody had typed when a call changed the same text, as far as they may not have seen that yet:
    /// where, what, and when the last of it was.
    held: Option<(String, Value, Instant)>,
    pub(super) now: Now,
}

/// What somebody types and hasn't finished. It isn't an edit yet, but it counts.
#[derive(Debug)]
struct Typing {
    change: Change,
    last: Instant,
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
    /// The card or preset it is about, and the draft as that last was here and there.
    pub file: Option<String>,
    pub base: Draft,
    pub names: BTreeMap<String, String>,
    pub set: Map<String, Value>,
    pub thread: Thread,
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
    /// Whether the draft has a place for every part of a card, and what the model has yet to hear about that.
    pub whole: bool,
    pub grown: Option<Draft>,
}

/// Something to learn from that the model knows of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    name: String,
    /// What the card it was shown reads. Somebody can show it more of that card, or change it.
    #[serde(default)]
    print: u32,
}

impl Known {
    fn of(kind: Kind, reference: &Reference) -> Self {
        let print = match kind {
            Kind::Card => js::hash(&super::example(reference)),
            // A preset is read when the model wants to, as it is by then.
            Kind::Preset => 0,
        };
        Self { name: reference.name.clone(), print }
    }
}

/// What the model has been told, which is what it believes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Told {
    pub draft: Draft,
    /// The edits of its own it can look back on. A summary takes the ones before it.
    pub edits: BTreeSet<u32>,
    /// Those of them it knows are undone.
    pub undone: BTreeSet<u32>,
    pub references: Vec<Known>,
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
            file: None,
            base: Draft::default(),
            names: BTreeMap::new(),
            set: Map::new(),
            thread: Thread::default(),
            told: Told::default(),
            messages: Vec::new(),
            loose: 0,
            counted: None,
            summary: None,
            opening: 0,
            whole: false,
            grown: None,
        }
    }

    /// What all of these come to. The first is a [`Entry::Start`].
    fn of(entries: &[Entry]) -> Self {
        let kind = match entries.first() {
            Some(Entry::Start { kind, .. }) => *kind,
            _ => Kind::Card,
        };
        let mut now = Self::new(kind);
        let thread = Thread::of(entries);
        for (line, entry) in entries.iter().enumerate() {
            now.take(entry, thread.counts(line));
        }
        Self { thread, ..now }
    }

    /// Takes in what happened next. What no longer `counts` changed the draft all the same: it was
    /// undone by an edit of its own.
    fn take(&mut self, entry: &Entry, counts: bool) {
        match entry {
            Entry::Answer { edit, .. } if !counts => edit.iter().for_each(|edit| self.make(edit)),
            Entry::Opening { .. } | Entry::Note { .. } | Entry::Said { .. } | Entry::Reply { .. } if !counts => {}
            Entry::Start { version, id, draft, file, .. } => {
                (self.id, self.file) = (id.clone(), file.clone());
                self.whole = *version > 1 || self.kind == Kind::Preset;
                (self.draft, self.base) = (draft.clone(), draft.clone());
            }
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
                self.told.edits.clear();
                self.know(references);
            }
            Entry::Note { text, references } => {
                self.hear(text);
                self.know(references);
            }
            Entry::Said { text, given: None, .. } => self.hear(text),
            Entry::Said { text, given: Some(given), .. } => self.hear(&format!("{text}\n\n{}", given.text)),
            Entry::Reply { message, usage, .. } => {
                self.messages.push(message.clone());
                self.counted = usage.map(|usage| (usage, self.messages.len()));
            }
            Entry::Answer { call, text, failed, edit, .. } => {
                if let Some(edit) = edit {
                    self.make(edit);
                    self.told.edits.insert(edit.id);
                    edit.changes.iter().for_each(|change| self.told.draft.follow(change));
                }
                let result = if *failed { Block::error(call, text) } else { Block::result(call, text) };
                match self.messages.last_mut() {
                    Some(last) if last.role == Role::User => last.content.push(result),
                    _ => self.messages.push(Message::tool_results([result])),
                }
            }
            Entry::Edit(edit) => self.make(edit),
            Entry::Set { what, to } if to.is_null() => _ = self.set.shift_remove(what),
            Entry::Set { what, to } => _ = self.set.insert(what.clone(), to.clone()),
            Entry::Saved { file, draft, names, .. } => {
                (self.file, self.base, self.names) = (Some(file.clone()), draft.clone(), names.clone());
            }
            Entry::Moved { file } => self.file.clone_from(file),
            Entry::Grown { draft } => {
                self.draft.fill_in(draft);
                self.base.fill_in(draft);
                self.told.draft.fill_in(draft);
                self.whole = true;
                // Whoever hasn't heard of the card yet is shown all of it.
                self.grown = (!self.messages.is_empty()).then(|| draft.clone());
            }
            Entry::Back { .. } | Entry::Again | Entry::Take { .. } => {}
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
    fn know(&mut self, references: &[Known]) {
        self.told.draft = self.draft.clone();
        self.told.undone = self.undone();
        self.told.references = references.to_vec();
        self.grown = None;
    }

    pub(super) fn next_edit(&self) -> u32 {
        self.edits.last().map_or(0, |edit| edit.id) + 1
    }

    fn is_undone(&self, edit: u32) -> bool {
        self.undone_by(edit).is_some()
    }

    /// The edit that took this one back, unless it was taken back itself.
    fn undone_by(&self, edit: u32) -> Option<u32> {
        let undoer = self.edits.iter().rev().find(|other| other.undoes == Some(edit) && !self.is_undone(other.id));
        undoer.map(|other| other.id)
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
    fn of(journal: Journal, entries: Vec<Entry>, references: Vec<Reference>, now: Now) -> Self {
        Self { journal, entries, references, busy: false, typing: None, held: None, now }
    }

    /// Starts a session, in a file that isn't there yet.
    pub fn create(
        path: &Path,
        kind: Kind,
        file: Option<&str>,
        draft: Draft,
        own: &str,
        references: Vec<Reference>,
    ) -> Result<Self> {
        let journal = Journal::create(path).map_err(|error| error.to_string())?;
        let mut desk = Self::of(journal, Vec::new(), references, Now::new(kind));
        let (id, file) = (Random::new().uuid(), file.map(str::to_owned));
        desk.record(Entry::Start { version: VERSION, id, kind, draft, file, at: Timestamp::now() })?;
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
        if !matches!(entries.first(), Some(Entry::Start { .. })) {
            return Err(damaged("its beginning is missing"));
        }
        let now = Now::of(&entries);
        let mut desk = Self::of(journal, entries, references, now);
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

    /// What there is of the conversation, line by line, with where each stands among the entries.
    pub fn thread(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.now.thread.from(0).map(|line| (line, &self.entries[line]))
    }

    /// What somebody gave along with what they said at this turn.
    pub fn given(&self, turn: usize) -> Option<Given> {
        match self.entries.get(self.turns().get(turn)?.said)? {
            Entry::Said { given, .. } => given.clone(),
            _ => None,
        }
    }

    /// Everything the person said that still counts, oldest first.
    pub fn turns(&self) -> &[Turn] {
        &self.now.thread.turns
    }

    pub fn edits(&self) -> &[Edit] {
        &self.now.edits
    }

    /// The card or preset in the library it is about, by its file.
    pub fn file(&self) -> Option<&str> {
        self.now.file.as_deref()
    }

    /// Whether it ever was about one in the library.
    pub fn had_file(&self) -> bool {
        let named = |entry: &Entry| matches!(entry, Entry::Start { file: Some(_), .. } | Entry::Saved { .. });
        self.entries.iter().any(named)
    }

    /// Everything that was set for this session alone.
    pub fn settings(&self) -> &Map<String, Value> {
        &self.now.set
    }

    /// The draft as it was when it came from the library, or last went there.
    pub fn base(&self) -> &Draft {
        &self.now.base
    }

    /// What the file calls the entries that have another name here.
    pub fn names(&self) -> &BTreeMap<String, String> {
        &self.now.names
    }

    /// The person's part of the instructions.
    pub fn own(&self) -> &str {
        &self.now.own
    }

    /// Whether its draft has a place for every part of a card. One from before that is given them with
    /// [`Self::grow`].
    pub fn is_whole(&self) -> bool {
        self.now.whole
    }

    /// Gives the draft what `there` has in the parts it had no place for.
    pub fn grow(&mut self, there: &Draft) -> Result<()> {
        let new = |place: &str| {
            let first = place.split('/').next().unwrap_or_default();
            ["creator", "character_version", "nickname", "source", "updates", "update"].contains(&first)
        };
        self.record(Entry::Grown { draft: there.part(new) })
    }

    /// Something that was set for this session alone.
    pub fn setting(&self, what: &str) -> Option<&Value> {
        self.now.set.get(what)
    }

    /// Sets it, or has it be as it is everywhere with nothing.
    pub fn set(&mut self, what: &str, to: Value) -> Result<()> {
        if self.now.set.get(what).unwrap_or(&Value::Null) == &to {
            return Ok(());
        }
        self.record(Entry::Set { what: what.into(), to })
    }

    /// Notes that the draft is in the library as `draft`.
    pub fn saved(&mut self, file: &str, draft: Draft, names: BTreeMap<String, String>) -> Result<()> {
        self.record(Entry::Saved { file: file.into(), draft, names, at: Timestamp::now() })
    }

    /// Notes that the file has another name, or is gone.
    pub fn moved(&mut self, file: Option<&str>) -> Result<()> {
        if self.file() == file { Ok(()) } else { self.record(Entry::Moved { file: file.map(str::to_owned) }) }
    }

    /// Whether an edit has been taken back, and that hasn't been in turn.
    pub fn is_undone(&self, edit: u32) -> bool {
        self.now.is_undone(edit)
    }

    /// The person says something. The model answers when it is next run.
    pub fn say(&mut self, words: &str) -> Result<()> {
        self.give(words, None)
    }

    /// The same, with something for the model to look at.
    pub fn give(&mut self, words: &str, given: Option<Given>) -> Result<()> {
        self.free()?;
        if self.now.messages.is_empty() {
            self.show(None, 0, None)?
        } else {
            self.brief()?
        }
        self.record(Entry::Said { text: words.trim().into(), given, at: Timestamp::now() })
    }

    /// The person changes the draft by hand. The edit's number, if that changed anything.
    pub fn change(&mut self, what: &str, changes: Vec<Change>) -> Result<Option<u32>> {
        if changes.is_empty() {
            return Ok(None);
        }
        self.by_hand(what, changes, None).map(Some)
    }

    /// Takes in what somebody types into a place: all of it, every time there is more. It is an edit once
    /// they stop, and nothing else happens before that is made.
    pub fn type_into(&mut self, place: &str, value: Value) -> Result<()> {
        if self.typing.as_ref().is_some_and(|typing| typing.change.place != place) {
            self.settle_typing()?;
        }
        let after = self.caught_up(place, value);
        let change = Change { place: place.to_owned(), before: self.now.draft.get(place).clone(), after };
        self.typing = (change.before != change.after).then(|| Typing { change, last: Instant::now() });
        Ok(())
    }

    /// What somebody typed, with what a call wrote there. A letter can be on its way while that happens, and
    /// whoever typed it means nothing against it.
    fn caught_up(&mut self, place: &str, value: Value) -> Value {
        let Some((held_in, held, last)) = self.held.take() else { return value };
        let mut then = self.typed_draft();
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let apart = |from: &Value| passage::apart(&text(from), &text(&value));
        if held_in != place || last.elapsed() > ON_ITS_WAY || apart(&held) >= apart(then.get(place)) {
            return value;
        }
        then.insist(&Change { place: place.into(), before: held, after: value.clone() });
        self.held = Some((held_in, value, Instant::now()));
        then.get(place).clone()
    }

    /// What is being typed, and when the last of it was.
    pub fn typing(&self) -> Option<(&Change, Instant)> {
        self.typing.as_ref().map(|typing| (&typing.change, typing.last))
    }

    /// The draft with what is being typed.
    pub fn typed_draft(&self) -> Draft {
        let mut draft = self.now.draft.clone();
        if let Some(typing) = &self.typing {
            draft.make(&typing.change);
        }
        draft
    }

    /// Makes an edit of what was typed.
    pub fn settle_typing(&mut self) -> Result<()> {
        let then = self.typed_draft();
        let Some(Typing { change, .. }) = self.typing.take() else { return Ok(()) };
        let changes = self.now.draft.differences(&then);
        self.change(&called(self.now.kind, &then, &change.place), changes).map(|_| ())
    }

    /// Takes an edit back, or an undo.
    pub fn undo(&mut self, edit: u32) -> Result<u32> {
        self.take_back(edit, false)
    }

    /// Takes several back, the newest first: all of them, or none if something is in the way of one.
    pub fn undo_all(&mut self, edits: &[u32]) -> Result<()> {
        let mut edits: Vec<u32> = edits.iter().copied().filter(|edit| !self.is_undone(*edit)).collect();
        edits.sort_unstable_by(|a, b| b.cmp(a));
        let mut then = self.now.draft.clone();
        for edit in &edits {
            let changes = then.undoing(&self.edit(*edit)?.changes).map_err(|_| IN_THE_WAY)?;
            changes.iter().for_each(|change| then.make(change));
        }
        edits.into_iter().try_for_each(|edit| self.undo(edit).map(|_| ()))
    }

    /// Brings back every one of these that was undone, the oldest first.
    pub fn redo_all(&mut self, edits: &[u32]) -> Result<()> {
        let mut edits = edits.to_vec();
        edits.sort_unstable();
        let undoers: Vec<u32> = edits.into_iter().filter_map(|edit| self.now.undone_by(edit)).collect();
        undoers.into_iter().try_for_each(|undoer| self.undo(undoer).map(|_| ()))
    }

    /// The edit an undo takes back: the last that still stands, whoever made it.
    pub fn undoable(&self) -> Option<u32> {
        let real = self.now.edits.iter().rev().filter(|edit| edit.undoes.is_none());
        real.map(|edit| edit.id).find(|edit| !self.is_undone(*edit))
    }

    /// The undo that can be taken back: the last, unless something was changed since.
    pub fn redoable(&self) -> Option<u32> {
        let since = self.now.edits.iter().rev().take_while(|edit| edit.undoes.is_some());
        let mut undos =
            since.filter(|edit| edit.undoes.is_some_and(|of| self.edit(of).is_ok_and(|of| of.undoes.is_none())));
        undos.find(|edit| !edit.aside && !self.is_undone(edit.id)).map(|edit| edit.id)
    }

    fn edit(&self, id: u32) -> Result<&Edit> {
        self.now.edits.iter().find(|edit| edit.id == id).ok_or_else(|| "There is no such edit.".into())
    }

    fn take_back(&mut self, edit: u32, aside: bool) -> Result<u32> {
        let undone = self.edit(edit)?;
        if self.is_undone(edit) {
            return Err("This edit is undone already.".into());
        }
        let changes = self.now.draft.undoing(&undone.changes).map_err(|_| IN_THE_WAY)?;
        let what = undone.what.clone();
        let edit = Edit { aside, ..self.new_edit(&what, changes, Some(edit)) };
        let id = edit.id;
        self.record(Entry::Edit(edit))?;
        Ok(id)
    }

    fn by_hand(&mut self, what: &str, changes: Vec<Change>, undoes: Option<u32>) -> Result<u32> {
        let edit = self.new_edit(what, changes, undoes);
        let id = edit.id;
        self.record(Entry::Edit(edit))?;
        Ok(id)
    }

    fn new_edit(&self, what: &str, changes: Vec<Change>, undoes: Option<u32>) -> Edit {
        let id = self.now.next_edit();
        Edit { id, by: By::Person, what: what.into(), changes, undoes, aside: false, at: Timestamp::now() }
    }

    /// The model's edits in the conversation from this line on, oldest first.
    pub fn edits_from(&self, line: usize) -> Vec<&Edit> {
        let answers = self.now.thread.from(line).filter_map(|line| match &self.entries[line] {
            Entry::Answer { edit, .. } => edit.as_ref(),
            _ => None,
        });
        answers.collect()
    }

    /// What the last reply did to the draft, place by place.
    pub fn marks(&self) -> Vec<Mark> {
        let Some(last) = self.turns().last() else { return Vec::new() };
        let edits = self.edits_from(last.said);
        let mut before = self.now.draft.clone();
        for edit in edits.iter().rev().filter(|edit| !self.is_undone(edit.id)) {
            // What somebody changed since stays as it is.
            before.undoing(&edit.changes).unwrap_or_default().iter().for_each(|change| before.make(change));
        }
        let mut marks: Vec<Mark> = Vec::new();
        for edit in edits {
            for change in &edit.changes {
                let at = marks.iter().position(|mark| mark.place == change.place).unwrap_or_else(|| {
                    let (place, before) = (change.place.clone(), before.get(&change.place).clone());
                    marks.push(Mark { place, before, edits: Vec::new(), undone: Vec::new() });
                    marks.len() - 1
                });
                let mark = &mut marks[at];
                mark.edits.push(edit.id);
                if self.is_undone(edit.id) {
                    mark.undone.push(edit.id);
                }
            }
        }
        marks
    }

    /// Goes back to before this turn. The model's edits since then are undone, and those by hand stay.
    /// Says how many couldn't be, because somebody has changed the same words since.
    pub fn back(&mut self, turn: usize) -> Result<usize> {
        self.free()?;
        let Some(said) = self.turns().get(turn).map(|turn| turn.said) else { return Ok(0) };
        let left = self.put_aside(said)?;
        self.record(Entry::Back { turn })?;
        Ok(left)
    }

    /// Makes room for another take of the last reply. Says how many edits of this one stay.
    pub fn again(&mut self) -> Result<usize> {
        self.free()?;
        let Some(said) = self.turns().last().map(|turn| turn.said) else { return Ok(0) };
        let left = self.put_aside(said)?;
        self.record(Entry::Again)?;
        Ok(left)
    }

    /// Goes on from another take of the last reply. Says how many edits of this one stay.
    pub fn show_take(&mut self, number: usize) -> Result<usize> {
        self.free()?;
        let Some(turn) = self.turns().last().filter(|turn| turn.shown != number && number < turn.takes()) else {
            return Ok(0);
        };
        let said = turn.said;
        let left = self.put_aside(said)?;
        self.record(Entry::Take { number })?;
        for edit in self.edits_from(said).iter().map(|edit| edit.id).collect::<Vec<_>>() {
            // One that somebody undid themselves stays undone.
            let undoer = self.now.undone_by(edit).filter(|undoer| self.edit(*undoer).is_ok_and(|edit| edit.aside));
            if let Some(undoer) = undoer {
                // It may not fit any more, and is told as undone then.
                self.undo(undoer).ok();
            }
        }
        Ok(left)
    }

    /// Asks the model to go on with a reply that was cut short.
    pub fn go_on(&mut self) -> Result<()> {
        self.free()?;
        self.brief()?;
        let text = words::note("Your last reply was cut short. Go on from exactly where it broke off.");
        self.record(Entry::Note { text, references: self.now.told.references.clone() })
    }

    /// Undoes the model's edits from this line on. Says how many there was something newer in the way of.
    fn put_aside(&mut self, from: usize) -> Result<usize> {
        let edits: Vec<u32> = self.edits_from(from).iter().rev().map(|edit| edit.id).collect();
        let mut left = 0;
        for edit in edits.into_iter().filter(|edit| !self.is_undone(*edit)).collect::<Vec<_>>() {
            if self.now.draft.undoing(&self.edit(edit)?.changes).is_err() {
                left += 1;
                continue;
            }
            self.take_back(edit, true)?;
        }
        Ok(left)
    }

    /// Nothing is said while the model speaks, and no call is left without its answer.
    fn free(&mut self) -> Result<()> {
        if self.busy {
            return Err(BUSY.into());
        }
        self.settle()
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
        self.entries.push(entry);
        let entry = &self.entries[self.entries.len() - 1];
        if self.now.thread.add(entry) {
            self.now = Now::of(&self.entries);
        } else {
            self.now.take(entry, true);
        }
        Ok(())
    }

    /// Shows the model the draft, and what there is to learn from.
    fn show(&mut self, past: Option<&Past<'_>>, kept: usize, usage: Option<Usage>) -> Result<()> {
        let references: Vec<&Reference> = self.references.iter().collect();
        let text = words::opening(self.now.kind, &self.now.draft, &references, past);
        let names = references.iter().map(|reference| Known::of(self.now.kind, reference)).collect();
        let summary = past.map(|past| past.summary.to_owned());
        self.record(Entry::Opening { text, references: names, kept, summary, usage })
    }

    /// Tells the model everything others did to the draft since it last heard of it. To be done
    /// before every request.
    pub(crate) fn brief(&mut self) -> Result<()> {
        let mut news: Vec<String> = self.now.grown.iter().map(words::grown).collect();
        // Its own edits it can look back on, so it is only told which are gone, the latest first.
        let mut believed = self.now.told.draft.clone();
        let undone = self.now.undone();
        let own = |edit: &&Edit| self.now.told.edits.contains(&edit.id);
        for edit in self.now.edits.iter().filter(own).rev() {
            if undone.contains(&edit.id) && !self.now.told.undone.contains(&edit.id) {
                believed.undoing(&edit.changes).unwrap_or_default().iter().for_each(|change| believed.make(change));
                news.push(format!("The user undid your edit {} ({}).", edit.id, edit.what));
            }
        }
        for edit in self.now.edits.iter().filter(own) {
            if self.now.told.undone.contains(&edit.id) && !undone.contains(&edit.id) {
                edit.changes.iter().for_each(|change| believed.follow(change));
                news.push(format!("The user brought your edit {} back ({}).", edit.id, edit.what));
            }
        }
        news.extend(self.now.kind.news(&believed, &self.now.draft));
        let known = &self.now.told.references;
        let names: Vec<Known> = self.references.iter().map(|each| Known::of(self.now.kind, each)).collect();
        let new = self.references.iter().zip(&names).filter(|(_, name)| !known.contains(name));
        let new: Vec<&Reference> = new.map(|(each, _)| each).collect();
        news.extend(words::picked(self.now.kind, &new));
        for gone in known.iter().filter(|one| !names.iter().any(|other| other.name == one.name)) {
            news.push(format!("The user put “{}” away, so don't learn from it any more.", gone.name));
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

    pub(crate) fn reply(
        &mut self,
        message: Message,
        model: &str,
        usage: Option<Usage>,
        unfinished: bool,
    ) -> Result<()> {
        self.record(Entry::Reply { message, model: model.into(), usage, unfinished, at: Timestamp::now() })
    }

    /// What a tool has to work with.
    pub(super) fn bench(&self) -> Bench<'_> {
        Bench {
            draft: &self.now.draft,
            seen: &self.now.told.draft,
            references: &self.references,
            edit: self.now.next_edit(),
            today: Zoned::now().date(),
            half: false,
        }
    }

    /// Runs one of the model's calls: the number of the edit it made, and whether it failed. What somebody
    /// has typed by then came first, and they may be going on with it.
    pub(crate) fn run(&mut self, call: &str, tool: &str, input: &Value) -> Result<(Option<u32>, bool)> {
        if let Some(Typing { change, .. }) = &self.typing {
            self.held = Some((change.place.clone(), change.after.clone(), Instant::now()));
            self.settle_typing()?;
        }
        let id = self.now.next_edit();
        let bench = self.bench();
        let (mut failed, mut edit, mut test) = (false, None, None);
        let text = match tools::run(self.now.kind, tool, input, &bench) {
            Ok(Done::Told(told)) => told,
            Ok(Done::Edit { what, changes, told }) => {
                edit = Some(Edit { by: By::Model, ..self.new_edit(&what, changes, None) });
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

    /// What the next request is made of.
    pub fn room(&self) -> Room {
        let summary = self.now.summary.as_ref().map_or(0, |summary| summary.len() as u64 / 4);
        let used = self.context();
        let fixed = self.beginning().saturating_sub(summary).min(used);
        Room { used, fixed, summary: summary.min(used - fixed), holds: None }
    }

    /// The provider's counts for the last replies that say how much came from its cache.
    pub fn cached(&self) -> Option<Cached> {
        let mut said = false;
        let prompts = self.entries.iter().rev().filter_map(|entry| match entry {
            Entry::Reply { usage: Some(usage), .. } => Some(usage),
            _ => None,
        });
        let prompts = prompts.take(Cached::LATELY).inspect(|usage| said |= usage.cache_read + usage.cache_write > 0);
        let prompts = prompts.map(|usage| Prompt { prompt: usage.context_tokens(), cached: usage.cache_read });
        let cached = Cached::over(prompts);
        // Where none was ever read or written, the provider most likely says nothing about it.
        cached.filter(|_| said)
    }

    /// Whether the conversation is summed up by itself once the model is nearly full.
    pub(super) fn sums_up(&self) -> bool {
        self.setting("sumsUp").and_then(Value::as_bool).unwrap_or(true)
    }

    /// The instructions and the tools, which stand around every conversation.
    fn around(&self) -> u64 {
        let tools = self.now.kind.tools();
        let tools: usize = tools.iter().map(|tool| tool.description.len() + tool.input_schema.to_string().len()).sum();
        ((words::instructions(self.now.kind, &self.now.own).len() + tools) / 4) as u64
    }

    /// Whether there is anything a summary could take the place of.
    pub fn can_fold(&self) -> bool {
        self.foldable().is_some()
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
        let is_reply = |line: &usize| matches!(self.entries[*line], Entry::Reply { .. });
        let replied = self.now.thread.from(0).rfind(is_reply).unwrap_or(0);
        let said = self.now.thread.from(0).take_while(|line| *line < replied);
        let said = said.filter_map(|line| match &self.entries[line] {
            Entry::Said { text, .. } => Some(text.clone()),
            _ => None,
        });
        let said: Vec<String> = said.collect();
        let past = Past { summary: &summary, said: said.iter().map(String::as_str).collect() };
        self.show(Some(&past), kept, usage)
    }
}

/// How much of a model's context the next request takes, in tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub used: u64,
    /// The instructions, the tools, the draft and what there is to learn from.
    pub fixed: u64,
    /// What a summary says of the conversation before.
    pub summary: u64,
    /// How much the model can hold, where anybody knows.
    pub holds: Option<u64>,
}

impl Room {
    /// The conversation itself.
    pub fn talk(self) -> u64 {
        self.used - self.fixed - self.summary
    }

    /// How full the model is, in whole percent.
    pub fn percent(self) -> Option<u64> {
        self.holds.filter(|holds| *holds > 0).map(|holds| (self.used * 100).div_ceil(holds))
    }
}

/// What the app tells a model and lets it do, as a number that changes when they do.
pub(super) fn print(kind: Kind) -> u32 {
    let tools = kind.tools();
    let tools = tools.iter().map(|tool| format!("{}{}{}", tool.name, tool.description, tool.input_schema));
    js::hash(&(words::instructions(kind, "") + &tools.collect::<String>()))
}
