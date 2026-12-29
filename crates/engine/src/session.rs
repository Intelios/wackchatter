//! A session with a Co-Creator, as the window draws it.

#[doc(hidden)]
pub mod sample;
pub mod side;
pub mod trials;

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wackchatter_story::draft::{Clash, Draft};
use wackchatter_story::marks::{Bit, marked};
use wackcore::Block;

use crate::cocreator::{Desk, Edit, Entry, Kind, Room, Test};
use crate::service::{Picked, State};
use crate::transcript::{Again, Cached, Speaker};

/// A session in the list of them.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionLine {
    pub id: Arc<str>,
    pub kind: Kind,
    /// Who or what is worked on there.
    pub who: Arc<Speaker>,
    /// Their picture, if they have one.
    pub face: Option<Arc<Face>>,
    pub about: Arc<About>,
    pub state: State,
}

/// A picture somebody has: the file it is in, and when that was changed, in milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub path: PathBuf,
    pub changed: Option<i64>,
}

/// What a session comes to in short. It lies beside its file, so that listing them reads none whole.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct About {
    pub kind: Kind,
    pub title: String,
    /// The card or preset it is about.
    pub file: Option<String>,
    /// The last thing that was said, in one line.
    pub last: String,
    /// How often somebody said something, on both sides.
    pub messages: usize,
    /// How many of a card's nine fields say something.
    pub written: usize,
    /// How many changes aren't in the library.
    pub changes: usize,
    /// When it went into the library last.
    pub saved: Option<Timestamp>,
    pub modified: Timestamp,
    /// How long the session's file was by then. One of another length has gone on since.
    pub length: u64,
}

/// The session on screen.
#[derive(Clone, Debug)]
pub struct Session {
    pub id: Arc<str>,
    pub kind: Kind,
    pub who: Arc<Speaker>,
    pub face: Option<Arc<Face>>,
    /// That picture isn't on the card in the library.
    pub own_face: bool,
    /// The card or preset in the library it is about.
    pub file: Option<Arc<str>>,
    /// That was there once, and is gone.
    pub gone: bool,
    /// The draft as it stands, with whatever is just being written into it.
    pub draft: Arc<Draft>,
    /// As it was when it was last the same as in the library.
    pub base: Arc<Draft>,
    pub talk: Arc<[Talk]>,
    /// What the last reply did.
    pub marks: Arc<[Lit]>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// How many things your library has otherwise, as a person would count them.
    pub changes: usize,
    /// What is sent with every message of a chat, in tokens, and what that was before the last reply.
    pub always: (usize, usize),
    /// How many tokens each of a card's texts comes to, by its place.
    pub weighs: Arc<[(Arc<str>, usize)]>,
    /// What is going on right now.
    pub live: Option<Arc<Drafting>>,
    /// Why the last thing that was asked for didn't work.
    pub trouble: Option<Arc<str>>,
    /// What somebody has to choose between before it can be saved.
    pub clashes: Arc<[Clash]>,
    /// It has just been saved, and nothing was changed since.
    pub saved: bool,
    pub model: Option<Picked>,
    /// What the next request takes of the model's context.
    pub room: Room,
    /// How much of the last requests the provider had in its cache.
    pub cached: Option<Cached>,
    /// There is something a summary could take the place of.
    pub can_fold: bool,
    /// The chats a preset is tried in.
    pub trials: Option<Arc<trials::Trials>>,
    /// The conversation beside it.
    pub side: Arc<side::Beside>,
    /// What there is to learn from.
    pub examples: Arc<crate::workshop::Examples>,
    /// What was set for this session alone.
    pub set: Arc<serde_json::Map<String, Value>>,
}

impl Session {
    /// How many tokens the text at a place comes to, unless it says nothing.
    pub fn weight(&self, place: &str) -> Option<usize> {
        self.weighs.iter().find(|(at, _)| **at == *place).map(|(_, tokens)| *tokens)
    }
}

/// A piece of the conversation.
#[derive(Clone, Debug, PartialEq)]
pub enum Talk {
    You {
        /// Which of the things you said it is, counted from 0.
        turn: usize,
        /// A number that stays this one's.
        line: usize,
        text: Arc<str>,
        /// Whose reply from the bench was given along with it.
        given: Option<Arc<str>>,
        at: Timestamp,
    },
    Them(Arc<Said>),
    /// A summary took the place of everything above, as far as the model is concerned.
    Summed {
        line: usize,
        text: Arc<str>,
    },
}

/// All that came of one thing you said.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub turn: usize,
    pub line: usize,
    /// The model that said it, by its id and by its name.
    pub model: (Arc<str>, Arc<str>),
    pub parts: Vec<Part>,
    /// It broke off, and can go on.
    pub cut: bool,
    /// Which take of it this is, counted from 0, and how many there are.
    pub take: (usize, usize),
    /// Everything it did to the draft, oldest first, and how much of that is undone.
    pub edits: Vec<u32>,
    pub undone: usize,
    pub at: Timestamp,
}

impl Said {
    pub fn text(&self) -> String {
        let said = self.parts.iter().filter_map(|part| if let Part::Said(text) = part { Some(&**text) } else { None });
        said.collect::<Vec<_>>().join("\n\n")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Thought(Arc<str>),
    Said(Arc<str>),
    /// What it did in a row, without a word in between.
    Did(Vec<Chip>),
    Test(Arc<Test>),
}

/// One thing it did to the draft.
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub edit: u32,
    pub label: Arc<str>,
    /// The first place it is about.
    pub place: Arc<str>,
    pub undone: bool,
}

/// What the last reply did to one place of the draft.
#[derive(Clone, Debug, PartialEq)]
pub struct Lit {
    pub place: Arc<str>,
    /// What would stand there without it.
    pub before: Value,
    /// Which words of a text are new, and which are gone.
    pub bits: Arc<[(Bit, Range<usize>)]>,
    /// Its edits there that still stand, and those that were undone.
    pub edits: Vec<u32>,
    pub undone: Vec<u32>,
}

impl Lit {
    /// Nothing stood there before.
    pub fn is_new(&self) -> bool {
        match &self.before {
            Value::Null => true,
            Value::String(text) => text.trim().is_empty(),
            _ => false,
        }
    }
}

/// What a model is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct Drafting {
    pub began: Instant,
    /// What it thinks and says in the request that is under way. Everything before is in the
    /// conversation already.
    pub thoughts: Arc<str>,
    pub text: Arc<str>,
    /// It works on something it hasn't shown yet: which thing, once that is known.
    pub writing: Option<Writing>,
    /// What it has written before that in the same reply. Nothing is done before all of a reply is there.
    pub written: Vec<Writing>,
    /// It is asked for again, because the last try came to nothing.
    pub again: Option<Again>,
    /// The older part of the conversation is being summarised.
    pub folding: bool,
}

impl Drafting {
    /// What is written into this place, by a call that isn't run yet.
    pub fn at(&self, place: &str) -> Option<&Writing> {
        self.writing.iter().chain(self.written.iter().rev()).find(|one| one.place.as_deref() == Some(place))
    }
}

/// A place of the draft something is being written into.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Writing {
    pub place: Option<Arc<str>>,
    pub label: Option<Arc<str>>,
    /// What stands there until it is done, when all of it is written anew.
    pub instead_of: Option<Arc<str>>,
    /// The words of it that are new so far, and those that are to go.
    pub bits: Arc<[(Bit, Range<usize>)]>,
    /// All of it is there, and it only waits for the rest of the reply.
    pub is_whole: bool,
}

/// The fields somebody could write a card's text in. Its lorebook isn't one, as few cards have any.
pub const FIELDS: [(&str, &str); 16] = [
    ("name", "Name"),
    ("description", "Description"),
    ("personality", "Personality"),
    ("scenario", "Scenario"),
    ("first_mes", "First message"),
    ("greetings", "Alternate greetings"),
    ("mes_example", "Example dialogue"),
    ("tags", "Tags"),
    ("creator_notes", "Creator’s notes"),
    ("updates", "Updates"),
    ("system_prompt", "System prompt"),
    ("post_history_instructions", "Post-history instructions"),
    ("creator", "Creator"),
    ("character_version", "Version"),
    ("nickname", "Nickname"),
    ("source", "Source"),
];

/// Those that are only a few words about the card itself.
pub const DETAILS: [&str; 4] = ["creator", "character_version", "nickname", "source"];

/// The nine a card is finished with, as 3.x counts them. The two for prompts are for few.
pub const COUNTED: usize = 9;

/// What a place of a draft is called.
pub fn called(kind: Kind, draft: &Draft, place: &str) -> String {
    let mut parts = place.splitn(3, '/');
    let (list, id) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    match (kind, list) {
        (Kind::Card, "greeting") => {
            let at = draft.list("greetings").iter().position(|other| *other == id);
            // The first message is the first of them to whoever reads them all.
            at.map_or_else(|| "A greeting".into(), |at| format!("Greeting {}", at + 2))
        }
        (Kind::Card, "update") => {
            let label = draft.update(id).label.trim();
            if label.is_empty() { "An update".into() } else { format!("Update {label}") }
        }
        (Kind::Card, "entry") => draft.entry(id).label(),
        (Kind::Card, "entries") => "Lorebook".into(),
        (Kind::Card, _) => FIELDS.iter().find(|(field, _)| *field == list).map_or(list, |(_, name)| name).into(),
        (Kind::Preset, "prompt") => draft.prompt(id).map_or("A block", |block| block.name).into(),
        (Kind::Preset, "prompts") => "Order".into(),
        (Kind::Preset, _) => {
            let words = place.trim_start_matches("openai_").replace('_', " ");
            let mut letters = words.chars();
            letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
        }
    }
}

/// The thing a place is a part of: an entry of the lorebook, a greeting, a block.
fn thing(place: &str) -> &str {
    let end = place.match_indices('/').nth(1).map_or(place.len(), |(at, _)| at);
    &place[..end]
}

/// What an edit did, for whoever reads the conversation.
fn chip(desk: &Desk, edit: &Edit) -> Chip {
    // What it took out has its name in the edit alone.
    let mut then = desk.draft().clone();
    let gone = |draft: &Draft, place: &str| draft.get(place).is_null();
    for change in &edit.changes {
        let part = |name: &str| format!("{}/{name}", thing(&change.place));
        for name in ["name", "label", "keys", "text", "on"].map(part) {
            let was = edit.changes.iter().find(|other| other.place == name);
            if let Some(was) = was.filter(|_| gone(&then, &name)) {
                then.make(&wackchatter_story::draft::Change { after: was.before.clone(), ..was.clone() });
            }
        }
    }
    let mut things: Vec<&str> = Vec::new();
    for change in &edit.changes {
        if !things.contains(&thing(&change.place)) {
            things.push(thing(&change.place));
        }
    }
    // The list is only worth a word when nothing on it is.
    if things.len() > 1 {
        things.retain(|place| !matches!(*place, "greetings" | "entries" | "updates" | "prompts"));
    }
    let label = match &things[..] {
        [] => edit.what.clone(),
        [one] => called(desk.kind(), &then, one),
        [one, rest @ ..] => format!("{} and {} more", called(desk.kind(), &then, one), rest.len()),
    };
    let text = edit.changes.iter().find(|change| {
        change.after.is_string() && !["/name", "/label"].iter().any(|part| change.place.ends_with(part))
    });
    let place = text.or(edit.changes.first()).map_or("", |change| &*change.place);
    Chip { edit: edit.id, label: label.into(), place: place.into(), undone: desk.is_undone(edit.id) }
}

/// The conversation. `name` says what people call a model.
pub(crate) fn talk(desk: &Desk, mut name: impl FnMut(&str) -> Arc<str>) -> Vec<Talk> {
    let mut talk: Vec<Talk> = Vec::new();
    let turns = desk.turns();
    for (line, entry) in desk.thread() {
        let turn = turns.iter().rposition(|turn| turn.said <= line).unwrap_or_default();
        match entry {
            Entry::Said { text, given, at } => {
                let given = given.as_ref().map(|given| given.who.as_str().into());
                talk.push(Talk::You { turn, line, text: text.as_str().into(), given, at: *at });
            }
            Entry::Opening { summary: Some(summary), .. } => {
                talk.push(Talk::Summed { line, text: summary.as_str().into() });
            }
            Entry::Reply { message, model, unfinished, at, .. } => {
                let said = them(&mut talk, turns, (turn, line), *at);
                if *said.model.0 != **model {
                    said.model = (model.as_str().into(), name(model));
                }
                (said.cut, said.at) = (*unfinished, *at);
                for block in &message.content {
                    match block {
                        Block::Thinking { text, .. } if !text.trim().is_empty() => {
                            said.parts.push(Part::Thought(text.trim().into()));
                        }
                        Block::Text { text } if !text.trim().is_empty() => {
                            said.parts.push(Part::Said(text.trim().into()))
                        }
                        _ => {}
                    }
                }
            }
            Entry::Answer { edit, test, .. } => {
                let Some(Talk::Them(said)) = talk.last_mut() else { continue };
                let said = Arc::make_mut(said);
                if let Some(edit) = edit {
                    let chip = chip(desk, edit);
                    said.edits.push(edit.id);
                    said.undone += usize::from(chip.undone);
                    match said.parts.last_mut() {
                        Some(Part::Did(chips)) => match chips.iter_mut().find(|other| other.label == chip.label) {
                            // The same thing, changed twice in a row, is one thing to whoever reads it.
                            Some(other) if other.undone == chip.undone => *other = chip,
                            _ => chips.push(chip),
                        },
                        _ => said.parts.push(Part::Did(vec![chip])),
                    }
                }
                if let Some(test) = test {
                    said.parts.push(Part::Test(Arc::new(test.clone())));
                }
            }
            _ => {}
        }
    }
    talk
}

/// The reply that is going on, or a new one.
fn them<'a>(
    talk: &'a mut Vec<Talk>,
    turns: &[crate::cocreator::Turn],
    (turn, line): (usize, usize),
    at: Timestamp,
) -> &'a mut Said {
    if !matches!(talk.last(), Some(Talk::Them(_))) {
        let take = turns.get(turn).map_or((0, 1), |turn| (turn.shown, turn.takes()));
        let model = (Arc::default(), Arc::default());
        let said = Said { turn, line, model, parts: Vec::new(), cut: false, take, edits: Vec::new(), undone: 0, at };
        talk.push(Talk::Them(Arc::new(said)));
    }
    match talk.last_mut() {
        Some(Talk::Them(said)) => Arc::make_mut(said),
        _ => unreachable!("one was put there"),
    }
}

/// What the last reply changed, set against `draft`, which may be further on by now.
pub(crate) fn marks(desk: &Desk, draft: &Draft) -> Vec<Lit> {
    let marks = desk.marks().into_iter().map(|mark| {
        let bits = match (&mark.before, draft.get(&mark.place)) {
            (Value::Null | Value::String(_), now @ (Value::Null | Value::String(_))) => {
                marked(mark.before.as_str().unwrap_or_default(), now.as_str().unwrap_or_default())
            }
            _ => Vec::new(),
        };
        let edits = mark.edits.into_iter().filter(|edit| !mark.undone.contains(edit)).collect();
        Lit { place: mark.place.into(), before: mark.before, bits: bits.into(), edits, undone: mark.undone }
    });
    marks.collect()
}

/// How many things are different, as a person would count them: an entry of the lorebook is one
/// however much of it was changed, and putting any number of them in another order is another.
pub(crate) fn changes(kind: Kind, base: &Draft, now: &Draft) -> usize {
    if kind == Kind::Preset {
        return now.since(base).count();
    }
    let changes = base.differences(now);
    let mut things: Vec<&str> = changes.iter().map(|change| thing(&change.place)).collect();
    things.sort_unstable();
    things.dedup();
    for (list, kind) in [("greetings", "greeting/"), ("entries", "entry/"), ("updates", "update/")] {
        // One that came or went has changed the list with it.
        if things.iter().any(|thing| thing.starts_with(kind)) {
            things.retain(|thing| *thing != list);
        }
    }
    things.len()
}

/// How many tokens each text of a card or a preset comes to.
pub(crate) fn weighs(kind: Kind, draft: &Draft, count: impl Fn(&str) -> usize) -> Vec<(Arc<str>, usize)> {
    let greetings = draft.list("greetings").into_iter().map(|id| format!("greeting/{id}"));
    let entries = draft.list("entries").into_iter().map(|id| format!("entry/{id}/text"));
    let fields = FIELDS.iter().filter(|(field, _)| !DETAILS.contains(field)).map(|(field, _)| (*field).to_owned());
    let places: Vec<String> = match kind {
        Kind::Card => fields.chain(greetings).chain(entries).collect(),
        Kind::Preset => draft.list("prompts").into_iter().map(|id| format!("prompt/{id}/content")).collect(),
    };
    let texts = places.into_iter().filter(|place| !draft.text(place).is_empty());
    texts.map(|place| (place.as_str().into(), count(draft.text(&place)))).collect()
}

/// The text of a card that goes with every message of a chat.
pub(crate) fn always(draft: &Draft) -> String {
    const FIELDS: [&str; 6] =
        ["description", "personality", "scenario", "mes_example", "system_prompt", "post_history_instructions"];
    let entries = draft.entries().filter(|entry| entry.always && !entry.off).map(|entry| entry.text);
    FIELDS
        .iter()
        .map(|field| draft.text(field))
        .chain(entries)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

impl About {
    pub(crate) fn of(desk: &Desk, length: u64) -> Self {
        let draft = desk.draft();
        let mut about = Self {
            kind: desk.kind(),
            title: match desk.kind() {
                Kind::Card => draft.text("name").trim().to_owned(),
                Kind::Preset => desk.file().unwrap_or_default().to_owned(),
            },
            file: desk.file().map(str::to_owned),
            written: FIELDS[..COUNTED].iter().filter(|(field, _)| !draft.get(field).is_null()).count(),
            changes: changes(desk.kind(), desk.base(), draft),
            length,
            ..Self::default()
        };
        for entry in desk.entries() {
            match entry {
                Entry::Start { at, .. } | Entry::Said { at, .. } | Entry::Reply { at, .. } => about.modified = *at,
                Entry::Edit(edit) | Entry::Answer { edit: Some(edit), .. } => about.modified = edit.at,
                Entry::Saved { at, .. } => (about.modified, about.saved) = (*at, Some(*at)),
                _ => {}
            }
        }
        let mut last = String::new();
        let mut replied = false;
        for (_, entry) in desk.thread() {
            match entry {
                Entry::Said { text, .. } => {
                    (last, replied) = (text.clone(), false);
                    about.messages += 1;
                }
                Entry::Reply { message, .. } => {
                    about.messages += usize::from(!std::mem::replace(&mut replied, true));
                    let text = message.text();
                    if !text.trim().is_empty() {
                        last = text;
                    }
                }
                _ => {}
            }
        }
        about.last = in_one_line(&last, 60);
        about
    }
}

/// The first so many words of what somebody said, without what markdown puts around them.
fn in_one_line(text: &str, most: usize) -> String {
    let lines = text.lines().map(|line| line.trim_start_matches(['#', '>', '-', '+', ' ', '\t']));
    let words = lines.flat_map(str::split_whitespace).map(|word| word.replace(['*', '`'], ""));
    let mut words = words.filter(|word| !word.is_empty());
    let line = words.by_ref().take(most).collect::<Vec<_>>().join(" ");
    if words.next().is_none() {
        return line;
    }
    format!("{}…", line.trim_end_matches([',', ';', ':', '.']))
}

#[cfg(test)]
mod tests {
    use super::in_one_line;

    #[test]
    fn the_last_words_are_said_in_one_line() {
        let said = "Done. Two choices:\n\n- **Varga** is the one who\u{2019}s dirty,\n- `{{user}}` isn\u{2019}t.\n\n# So\n> Fine?";
        let whole = "Done. Two choices: Varga is the one who\u{2019}s dirty, {{user}} isn\u{2019}t. So Fine?";
        assert_eq!(in_one_line(said, 60), whole);
        assert_eq!(in_one_line(said, 9), "Done. Two choices: Varga is the one who\u{2019}s dirty…");
        assert_eq!(in_one_line("One, two", 2), "One, two");
    }
}
