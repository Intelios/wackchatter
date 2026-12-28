//! What becomes of the sessions with the Co-Creators.
//!
//! A session is worked on here, on the engine's own thread, and only the model's part of it is
//! written elsewhere. It goes on when nobody looks, and several can.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use wackchatter_library::{self as library, Job, Pick, SessionFolder, Thinks};
use wackchatter_story::draft::{Change, Clash, Draft, Side};
use wackchatter_story::js;
use wackchatter_story::random::Random;
use wackchatter_story::tokens::Counter;

use super::side::Side as Beside;
use super::trials::Bench;
use super::{Picked, Service, State, Step, now, saving};
use crate::cocreator::{self, Desk, Ending, Event, Kind, Room, Writer, older};
use crate::ledger::{Used, Whose};
use crate::model::{Model, Outgoing};
use crate::open::character;
use crate::people::Person;
use crate::reply::{Arrived, BEAT, Sent, next};
use crate::session::side::Aside;
use crate::session::trials::Try;
use crate::session::{self, About, Drafting, Face, Lit, Session, SessionLine, Talk, Writing};
use crate::transcript::Again;
use crate::workshop::Examples;

/// How long somebody stops typing before what they typed is one edit, to be undone as one.
const BREATH: Duration = Duration::from_millis(1_500);
/// Where a session remembers which picture the card had when it was given another.
const OVER: &str = "faceOver";
/// What is said to the Co-Creator with a reply when somebody says nothing about it.
const NOTHING_SAID: &str = "Look at this reply from the bench. How did the draft do?";
pub(super) const NAMELESS: &str = "Untitled Character";

/// What can be done with the sessions.
#[derive(Clone, Debug, PartialEq)]
pub enum Sit {
    /// List them, and keep the list as it is from then on.
    Look,
    /// Begin one about a new card, or about the one in this file.
    Card(Option<String>),
    /// Begin one about this preset.
    Preset(String),
    /// Take a file along as a preset that is only there to learn from, or throw such a one away.
    Keep(PathBuf),
    Drop(String),
    /// Have every session about a preset learn from this one of the person's own, or not any more.
    Learn(String, bool),
    Open(String),
    /// Nobody looks at it any more. Whatever is written there goes on.
    Leave,
    Delete(String),
}

/// What can be done in a session.
#[derive(Clone, Debug, PartialEq)]
pub enum Work {
    /// Say this, and have the model answer.
    Say(String),
    /// Go back to before the thing said at this turn, and say something else.
    Reword {
        turn: usize,
        text: String,
    },
    /// Go back to before this turn.
    Back(usize),
    /// Have the last thing answered, when nobody did.
    Answer,
    /// Have another take of the last reply.
    Again,
    /// Show another of its takes.
    Take(usize),
    /// Have it go on with a reply that was cut short.
    GoOn,
    /// Try the preset out.
    Try(Try),
    /// Talk beside it.
    Aside(Aside),
    /// Have a summary take the place of what was said so far.
    SumUp,
    Stop,
    /// Somebody types this into a place of the draft.
    Type {
        place: String,
        value: Value,
    },
    /// Change several places at once, as one edit.
    Change {
        what: String,
        to: Vec<(String, Value)>,
    },
    Undo,
    Redo,
    /// Take back these edits, or bring them back.
    TakeBack(Vec<u32>),
    PutBack(Vec<u32>),
    /// Have the picture in this file, or none of its own.
    Face(Option<PathBuf>),
    /// Put it into the library: over what it came from, or as something new under this name.
    Save {
        choices: HashMap<String, Side>,
        new: Option<String>,
    },
    /// Don't save it after all.
    Hold,
    /// Have this be so in this session alone, or as everywhere with nothing.
    Set {
        what: String,
        to: Value,
    },
}

/// A session that is open here.
pub(super) struct Sitting {
    pub id: String,
    pub folder: SessionFolder,
    desk: Arc<Mutex<Desk>>,
    pub bench: Bench,
    pub side: Beside,
    run: Option<Run>,
    typed: Option<Typed>,
    trouble: Option<Arc<str>>,
    pub clashes: Vec<Clash>,
    /// Something came while nobody was looking.
    unseen: bool,
    /// It was saved, and had this many entries then.
    saved: Option<usize>,
    /// What was drawn of it last, and what that went by.
    drawn: Option<(Marker, Drawn)>,
    /// What there is to learn from, as it was last looked at, and what that went by.
    examples: Option<(Learnt, Arc<Examples>)>,
    /// The list knows of everything in it.
    listed: bool,
}

/// What makes a drawing out of date: how much has happened, whether somebody types, and another model.
type Marker = (usize, Option<(String, Value)>, Option<Pick>);

/// The same for what there is to learn from: what was picked, which parts of it, and by which model's
/// tokens it is counted.
type Learnt = (Option<Value>, Option<Value>, String);

#[derive(Clone)]
struct Drawn {
    draft: Arc<Draft>,
    base: Arc<Draft>,
    talk: Arc<[Talk]>,
    marks: Arc<[Lit]>,
    changes: usize,
    always: (usize, usize),
    weighs: Arc<[(Arc<str>, usize)]>,
    /// How much the model can hold.
    window: Option<u64>,
}

/// What somebody types and hasn't finished.
struct Typed {
    change: Change,
    last: Instant,
}

/// A model at work.
pub(super) struct Run {
    pub number: u64,
    pub began: Instant,
    pub stop: CancellationToken,
    pub now: Arc<Mutex<Now>>,
}

/// What a model does right now, as far as it isn't in the session yet.
#[derive(Default)]
pub(super) struct Now {
    asked: Option<(Arc<Outgoing>, Instant)>,
    /// How many entries there were when it was asked.
    from: usize,
    pub arrived: Arrived,
    calls: Vec<(String, String, String)>,
    folding: bool,
    /// What its requests used, for whoever writes that down.
    pub used: Vec<Used>,
}

pub(super) fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Now {
    pub fn hear(&mut self, event: Event, entries: usize, (model, feature, counter): (&Model, &'static str, &Counter)) {
        match event {
            Event::Asked(outgoing) => {
                (self.arrived.text, self.arrived.thoughts) = Default::default();
                (self.arrived.thinking, self.arrived.writing) = (None, None);
                self.calls.clear();
                (self.asked, self.from) = (Some((outgoing, Instant::now())), entries);
            }
            Event::Said(text) => {
                self.arrived.writing.get_or_insert_with(Instant::now);
                self.arrived.text.push_str(&text);
            }
            Event::Thought(text) => {
                if self.arrived.writing.is_none() {
                    self.arrived.thinking.get_or_insert_with(Instant::now);
                }
                self.arrived.thoughts.push_str(&text);
            }
            Event::Calling { call, tool } => {
                self.arrived.writing.get_or_insert_with(Instant::now);
                self.calls.push((call, tool, String::new()));
            }
            Event::Writing { call, json } => {
                if let Some(it) = self.calls.iter_mut().rfind(|(id, ..)| *id == call) {
                    it.2.push_str(&json);
                }
            }
            Event::Again { attempt, wait, why } => {
                (self.arrived.text, self.arrived.thoughts) = Default::default();
                self.calls.clear();
                let of = wackcore::providers::MAX_ATTEMPTS;
                self.arrived.again = Some(Again { attempt, of, at: Instant::now() + wait, why: why.into() });
            }
            Event::Folding => self.folding = true,
            Event::Folded(_) => self.folding = false,
            Event::Came { details, outcome } => {
                // A summary is asked for elsewhere, and nobody has seen that request.
                let Some((outgoing, at)) = &self.asked else { return };
                let mut arrived = self.arrived.clone();
                arrived.again = None;
                for (_, tool, json) in &self.calls {
                    arrived.text.push_str(tool);
                    arrived.text.push_str(json);
                }
                let id = Random::new().uuid();
                let sent = Sent { id: &id, feature, model, outgoing, at: *at };
                self.used.extend(sent.tally(&arrived, outcome, &details, now(), counter));
                self.arrived.again = None;
            }
            Event::Ran { .. } => {}
        }
    }
}

impl Sitting {
    pub fn desk(&self) -> MutexGuard<'_, Desk> {
        lock(&self.desk)
    }

    /// The draft with whatever is just being typed.
    pub fn draft(&self, desk: &Desk) -> Draft {
        let mut draft = desk.draft().clone();
        if let Some(typed) = &self.typed {
            draft.insist(&typed.change);
        }
        draft
    }

    /// Makes an edit of what was typed. Nothing else happens before that is done.
    fn settle(&mut self) -> Result<(), String> {
        let Some(Typed { change, .. }) = self.typed.take() else { return Ok(()) };
        let mut desk = lock(&self.desk);
        let mut then = desk.draft().clone();
        // The model may have written there meanwhile.
        then.insist(&change);
        let changes = desk.draft().differences(&then);
        let what = session::called(desk.kind(), &then, &change.place);
        desk.change(&what, changes).map(|_| ())
    }

    fn state(&self) -> State {
        match (&self.run, self.unseen) {
            (Some(_), _) => State::Writing,
            (None, true) => State::Unread,
            (None, false) => State::Quiet,
        }
    }

    /// Whether anything happened here since there were this many entries.
    pub fn went_on(&self, from: usize) -> bool {
        self.typed.is_some() || lock(&self.desk).entries().len() > from
    }

    /// Has what there is to learn from read again.
    pub fn forget_examples(&mut self) {
        self.examples = None;
    }

    /// Takes a preset out of those that only this session learnt from.
    pub fn put_away(&mut self, name: &str) {
        let mut desk = lock(&self.desk);
        let Some(mut examples) = desk.setting("examples").cloned() else { return };
        let Some(names) = examples.get_mut("presets").and_then(Value::as_array_mut) else { return };
        if names.iter().any(|one| one == name) {
            names.retain(|one| one != name);
            desk.set("examples", examples).ok();
        }
    }

    /// Says something is to be told about it to whoever lists them.
    pub fn touch(&mut self) {
        self.listed = false;
    }
}

/// What going into the library needs of it.
impl Sitting {
    pub fn kind(&self) -> Kind {
        self.desk().kind()
    }

    pub fn face(&self) -> Option<PathBuf> {
        self.folder.face()
    }

    /// The card it is about.
    pub fn card_file(&self) -> Option<String> {
        self.desk().file().map(str::to_owned)
    }

    /// The draft, what it was, the names of its entries in the file, the file, and which picture that
    /// had when the draft got its own.
    pub fn to_save(&self) -> (Draft, Draft, BTreeMap<String, String>, Option<String>, Option<u32>) {
        let desk = self.desk();
        let over = saving::over(desk.setting(OVER));
        (desk.draft().clone(), desk.base().clone(), desk.names().clone(), desk.file().map(str::to_owned), over)
    }

    pub fn lose_file(&self) {
        self.desk().moved(None).ok();
    }

    /// Notes that the draft is in the library, and takes in what was there already.
    pub fn note_saved(&mut self, file: &str, draft: Draft, names: BTreeMap<String, String>) -> Result<(), String> {
        let mut desk = lock(&self.desk);
        let taken = desk.draft().differences(&draft);
        desk.change("What your library had meanwhile", taken)?;
        desk.saved(file, draft, names)?;
        self.saved = Some(desk.entries().len());
        drop(desk);
        self.touch();
        Ok(())
    }

    pub fn put_face(&mut self, picture: &[u8], over: Option<u32>) -> library::Result<()> {
        self.folder.set_face(Some(picture))?;
        self.desk().set(OVER, over.map_or(Value::Null, Value::from)).ok();
        self.saved = None;
        Ok(())
    }

    pub fn forget_face(&mut self) -> library::Result<()> {
        if self.folder.face().is_some() {
            self.folder.set_face(None)?;
            let was_saved = self.saved.take().is_some();
            self.desk().set(OVER, Value::Null).ok();
            self.saved = was_saved.then(|| self.desk().entries().len());
        }
        Ok(())
    }
}

impl Service {
    pub(super) fn sitting(&self, id: &str) -> Option<usize> {
        self.sittings.iter().position(|sitting| sitting.id == id)
    }

    pub(super) fn at_sitting(&self, at: usize) -> bool {
        self.seated.as_ref() == Some(&self.sittings[at].id)
    }

    pub(super) fn sit(&mut self, what: Sit) -> library::Result<()> {
        match what {
            Sit::Look => {
                self.listing = true;
                self.list_sessions()?;
            }
            Sit::Card(card) => {
                let Some(stock) = &self.stock else { return Ok(()) };
                let draft = match &card {
                    None => Draft::default(),
                    Some(card) => match stock.shelf.library.character(card)? {
                        Some(character) => Draft::of_card(&character.card),
                        None => {
                            self.refuse("This character's card isn't in your library any more.");
                            return Ok(());
                        }
                    },
                };
                self.begin(Kind::Card, card.as_deref(), draft)?;
            }
            Sit::Preset(id) => {
                let Some(stock) = &self.stock else { return Ok(()) };
                let Some(preset) = stock.shelf.library.preset(&id)? else {
                    self.refuse("This preset isn't in your library any more.");
                    return Ok(());
                };
                self.begin(Kind::Preset, Some(&id), Draft::of_preset(&preset))?;
            }
            Sit::Open(id) => {
                if self.sitting(&id).is_none() {
                    let Some(stock) = &self.stock else { return Ok(()) };
                    let folder = stock.shelf.library.session(&id).filter(SessionFolder::exists);
                    let Some(folder) = folder else {
                        self.refuse("This session isn't in your library any more.");
                        return self.list_sessions();
                    };
                    match Desk::open(&folder.journal(), Vec::new()) {
                        Ok(desk) => self.seat(folder, desk),
                        Err(why) => {
                            self.refuse(&why);
                            return Ok(());
                        }
                    }
                }
                self.sit_down(&id)?;
            }
            Sit::Keep(file) => self.keep_reference(&file)?,
            Sit::Drop(name) => self.drop_reference(&name)?,
            Sit::Learn(name, on) => self.learn_from(&name, on),
            Sit::Leave => self.leave()?,
            Sit::Delete(id) => {
                if let Some(at) = self.sitting(&id) {
                    self.stop_trials(at);
                    self.stop_side(at);
                    self.stop_run(at);
                    self.sittings.remove(at);
                }
                if self.seated.as_ref() == Some(&id) {
                    self.seated = None;
                    self.show_session();
                }
                let Some(stock) = &self.stock else { return Ok(()) };
                if let Some(folder) = stock.shelf.library.session(&id) {
                    folder.remove()?;
                }
                self.list_sessions()?;
            }
        }
        Ok(())
    }

    /// Begins a session and shows it.
    fn begin(&mut self, kind: Kind, file: Option<&str>, draft: Draft) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let id = Random::new().uuid();
        let Some(folder) = stock.shelf.library.session(&id) else { return Ok(()) };
        match Desk::create(&folder.journal(), kind, file, draft, &stock.told(kind), Vec::new()) {
            Ok(desk) => self.seat(folder, desk),
            Err(why) => {
                self.refuse(&why);
                return Ok(());
            }
        }
        self.sit_down(&id)
    }

    fn seat(&mut self, folder: SessionFolder, desk: Desk) {
        let bench = if desk.kind() == Kind::Preset { self.set_up_bench(&folder) } else { Bench::default() };
        self.sittings.push(Sitting {
            id: folder.id.clone(),
            bench,
            side: Beside::of(&folder),
            folder,
            desk: Arc::new(Mutex::new(desk)),
            run: None,
            typed: None,
            trouble: None,
            clashes: Vec::new(),
            unseen: false,
            saved: None,
            drawn: None,
            examples: None,
            listed: false,
        });
    }

    /// Puts an open session on screen, in the place of a chat or of another one.
    fn sit_down(&mut self, id: &str) -> library::Result<()> {
        if self.current.is_some() {
            self.look_away();
        }
        if self.seated.as_deref() != Some(id) {
            self.leave_for(Some(id))?;
        }
        self.seated = Some(id.to_owned());
        if let Some(at) = self.sitting(id) {
            self.sittings[at].unseen = false;
            self.see_whether_it_is_there(at);
            self.make_whole(at)?;
        }
        self.shared.show(|view| view.problem = None);
        self.show_session();
        self.list_sessions()
    }

    /// Takes the session off the screen, and forgets the ones nothing more will come of.
    pub(super) fn leave(&mut self) -> library::Result<()> {
        self.leave_for(None)
    }

    fn leave_for(&mut self, next: Option<&str>) -> library::Result<()> {
        if self.seated.take().is_none() {
            return Ok(());
        }
        self.settle_typed(true);
        self.note_sessions();
        let goes_on = |sitting: &Sitting| sitting.run.is_some() || sitting.bench.is_busy() || sitting.side.is_busy();
        self.sittings.retain(|sitting| goes_on(sitting) || sitting.unseen || Some(&*sitting.id) == next);
        self.show_session();
        self.list_sessions()
    }

    /// A card or a preset can be renamed or deleted while a session about it is closed.
    fn see_whether_it_is_there(&mut self, at: usize) {
        let Some(stock) = &self.stock else { return };
        let mut desk = lock(&self.sittings[at].desk);
        let Some(file) = desk.file().map(str::to_owned) else { return };
        let there = match desk.kind() {
            Kind::Card => stock.people.iter().any(|person| *person.card == *file),
            Kind::Preset => stock.shelf.library.presets().is_ok_and(|names| names.contains(&file)),
        };
        if !there {
            desk.moved(None).ok();
        }
    }

    /// A session from before drafts had every part of a card gets the others from the card as it is now.
    fn make_whole(&mut self, at: usize) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let mut desk = lock(&self.sittings[at].desk);
        if desk.is_whole() || self.sittings[at].run.is_some() {
            return Ok(());
        }
        let card = desk.file().map(|file| stock.shelf.library.character(file)).transpose()?.flatten();
        let there = card.map_or_else(Draft::default, |character| Draft::of_card(&character.card));
        if let Err(why) = desk.grow(&there) {
            drop(desk);
            self.refuse(&why);
        }
        Ok(())
    }

    pub(super) fn work(&mut self, id: &str, work: Work) -> library::Result<()> {
        let Some(at) = self.sitting(id) else { return Ok(()) };
        if let Work::Type { place, value } = work {
            self.type_into(at, &place, value);
            return Ok(());
        }
        if !matches!(work, Work::Stop) {
            // What was typed came first, and the model has to know of it.
            if let Err(why) = self.sittings[at].settle() {
                self.sittings[at].trouble = Some(why.into());
            }
        }
        let work = match work {
            Work::Aside(what) => {
                self.aside(at, what);
                self.show_session();
                return Ok(());
            }
            Work::Try(what @ Try::Give { .. }) => Work::Try(what),
            Work::Try(what) => {
                if let Err(why) = self.try_out(at, what) {
                    self.sittings[at].trouble = Some(why.into());
                }
                self.show_session();
                return Ok(());
            }
            work => work,
        };
        let sitting = &mut self.sittings[at];
        sitting.trouble = None;
        if !matches!(work, Work::Save { .. } | Work::Set { .. }) {
            sitting.clashes.clear();
        }
        let left = |left: usize| {
            let told = match left {
                0 => return None,
                1 => "One of its changes stayed, because you changed the same words since.".to_owned(),
                several => format!("{several} of its changes stayed, because you changed the same words since."),
            };
            Some(told.into())
        };
        let (mut goes_on, mut sums_up) = (false, false);
        let done: Result<Option<Arc<str>>, String> = match work {
            Work::Say(text) => {
                goes_on = !js::trim(&text).is_empty() && sitting.run.is_none();
                if goes_on { sitting.desk().say(js::trim(&text)).map(|()| None) } else { Ok(None) }
            }
            Work::Reword { turn, text } => {
                goes_on = true;
                let mut desk = lock(&sitting.desk);
                let given = desk.given(turn);
                desk.back(turn).and_then(|stayed| desk.give(js::trim(&text), given).map(|()| left(stayed)))
            }
            Work::Try(Try::Give { note, with }) if sitting.run.is_none() => match self.hand_over(at, with) {
                Some(given) => {
                    goes_on = true;
                    let note = if js::trim(&note).is_empty() { NOTHING_SAID } else { js::trim(&note) };
                    self.sittings[at].desk().give(note, Some(given)).map(|()| None)
                }
                None => Ok(None),
            },
            Work::Try(_) | Work::Aside(_) => Ok(None),
            Work::Back(turn) => sitting.desk().back(turn).map(left),
            Work::Answer => {
                goes_on = true;
                Ok(None)
            }
            Work::Again => {
                goes_on = true;
                sitting.desk().again().map(left)
            }
            Work::Take(number) => sitting.desk().show_take(number).map(left),
            Work::GoOn => {
                goes_on = true;
                sitting.desk().go_on().map(|()| None)
            }
            Work::SumUp => {
                (goes_on, sums_up) = (true, true);
                Ok(None)
            }
            Work::Stop => {
                if let Some(run) = &sitting.run {
                    run.stop.cancel();
                }
                Ok(None)
            }
            Work::Type { .. } => Ok(None),
            Work::Change { what, to } => {
                let mut desk = lock(&sitting.desk);
                let changes = to.into_iter().filter_map(|(place, value)| desk.draft().changing(place, value));
                let changes: Vec<Change> = changes.collect();
                desk.change(&what, changes).map(|_| None)
            }
            Work::Undo => {
                let mut desk = lock(&sitting.desk);
                desk.undoable().map_or(Ok(None), |edit| desk.undo(edit).map(|_| None))
            }
            Work::Redo => {
                let mut desk = lock(&sitting.desk);
                desk.redoable().map_or(Ok(None), |edit| desk.undo(edit).map(|_| None))
            }
            Work::TakeBack(edits) => sitting.desk().undo_all(&edits).map(|()| None),
            Work::PutBack(edits) => sitting.desk().redo_all(&edits).map(|()| None),
            Work::Set { what, to } => {
                let set = sitting.desk().set(&what, to).map(|()| None);
                if what == "instructions" {
                    self.instruct(at);
                }
                set
            }
            Work::Face(picture) => self.set_face(at, picture.as_deref()).map(|()| None),
            Work::Hold => Ok(None),
            Work::Save { choices, new } => {
                let saved = self.put_away(at, &choices, new.as_deref())?;
                self.show_session();
                self.list_sessions()?;
                return match saved {
                    Ok(()) => Ok(()),
                    Err(why) => {
                        self.sittings[at].trouble = Some(why.into());
                        self.show_session();
                        Ok(())
                    }
                };
            }
        };
        self.sittings[at].touch();
        match done {
            Ok(told) => self.sittings[at].trouble = told,
            Err(why) => (self.sittings[at].trouble, goes_on) = (Some(why.into()), false),
        }
        if goes_on && let Err(why) = self.run_model(at, sums_up) {
            self.sittings[at].trouble = Some(why.into());
        }
        self.show_session();
        self.list_sessions()
    }

    /// Takes in what somebody types. It counts from the first letter, and is an edit once they stop.
    fn type_into(&mut self, at: usize, place: &str, value: Value) {
        let sitting = &mut self.sittings[at];
        if sitting.typed.as_ref().is_some_and(|typed| typed.change.place != place)
            && let Err(why) = sitting.settle()
        {
            sitting.trouble = Some(why.into());
        }
        let before = match &sitting.typed {
            Some(typed) => typed.change.before.clone(),
            None => sitting.desk().draft().get(place).clone(),
        };
        let change = Change { place: place.to_owned(), before, after: value };
        sitting.typed = (change.before != change.after).then(|| Typed { change, last: Instant::now() });
        sitting.saved = None;
        self.later();
        self.show_session();
    }

    /// Makes edits of what was typed, wherever somebody has stopped, or everywhere.
    pub(super) fn settle_typed(&mut self, all: bool) {
        let mut wait: Option<Instant> = None;
        let mut settled = false;
        for sitting in &mut self.sittings {
            let Some(typed) = &sitting.typed else { continue };
            let due = typed.last + BREATH;
            if !all && due > Instant::now() {
                wait = Some(wait.map_or(due, |wait| wait.min(due)));
                continue;
            }
            settled = true;
            sitting.touch();
            if let Err(why) = sitting.settle() {
                sitting.trouble = Some(why.into());
            }
        }
        if let Some(wait) = wait {
            self.due = Some(self.due.map_or(wait, |due| due.min(wait)));
        }
        if settled {
            self.show_session();
        }
    }
}

/// The model's part.
impl Service {
    /// Which model a session is held with, unless somebody picked one for it alone.
    fn model_of(&mut self, at: usize) -> Result<Arc<Model>, String> {
        let (kind, own) = {
            let desk = self.sittings[at].desk();
            (desk.kind(), desk.setting("model").and_then(Pick::read))
        };
        let thinks = if kind == Kind::Card { Thinks::Card } else { Thinks::Preset };
        self.model_at(Job::Cocreator, own, Some(thinks))
    }

    /// The same, as people would call it.
    fn session_model(&mut self, at: usize) -> Option<Picked> {
        let (kind, own) = {
            let desk = self.sittings[at].desk();
            (desk.kind(), desk.setting("model").and_then(Pick::read))
        };
        let stock = self.stock.as_mut()?;
        let settings = &stock.shelf.settings;
        let pick = own.or_else(|| settings.pick(Job::Cocreator)).or_else(|| settings.pick(Job::Chat))?;
        let thinks = if kind == Kind::Card { Thinks::Card } else { Thinks::Preset };
        Some(stock.picked(pick, thinks, &self.almanac))
    }

    /// A preset is called something else now, in every session about it.
    pub(super) fn preset_moved(&mut self, from: &str, to: &str) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        for folder in stock.shelf.library.sessions()? {
            let is_it = |about: &About| about.kind == Kind::Preset && about.file.as_deref() == Some(from);
            if self.sittings.iter().any(|sitting| sitting.id == folder.id)
                || !about(&folder).as_ref().is_some_and(is_it)
            {
                continue;
            }
            if let Ok(mut desk) = Desk::open(&folder.journal(), Vec::new()) {
                desk.moved(Some(to)).ok();
                note(&folder, &desk);
            }
        }
        for sitting in &mut self.sittings {
            let mut desk = lock(&sitting.desk);
            if desk.kind() == Kind::Preset && desk.file() == Some(from) {
                desk.moved(Some(to)).ok();
                sitting.listed = false;
            }
        }
        self.show_session();
        self.list_sessions()
    }

    /// Gives the model the instructions it is to have from here on.
    fn instruct(&mut self, at: usize) {
        let Some(stock) = &self.stock else { return };
        let mut desk = lock(&self.sittings[at].desk);
        let words = match desk.setting("instructions").and_then(Value::as_str) {
            Some(own) => own.to_owned(),
            None => stock.told(desk.kind()).to_string(),
        };
        desk.instruct(&words).ok();
    }

    /// Has the model answer, however many steps that takes, or only sum up what was said.
    fn run_model(&mut self, at: usize, sums_up: bool) -> Result<(), String> {
        if self.sittings[at].run.is_some() {
            return Ok(());
        }
        let model = self.model_of(at)?;
        let counter = self.counter(model.id());
        self.instruct(at);
        let (sampling, feature) = {
            let sitting = &self.sittings[at];
            let mut desk = sitting.desk();
            let stock = self.stock.as_ref();
            let references = stock.map(|stock| stock.references(&desk)).unwrap_or_default();
            desk.refer(references);
            let feature = if desk.kind() == Kind::Card { "cocreator" } else { "presetCocreator" };
            (stock.and_then(|stock| stock.samplers(&desk)), feature)
        };
        let runtime = self.runtime.as_ref().map_err(ToString::to_string)?;
        let sitting = &mut self.sittings[at];
        let (number, stop, doing) = (next(), CancellationToken::new(), Arc::new(Mutex::new(Now::default())));
        let (desk, steps) = (Arc::clone(&sitting.desk), self.steps.clone());
        sitting.run = Some(Run { number, began: Instant::now(), stop: stop.clone(), now: Arc::clone(&doing) });
        runtime.spawn(async move {
            let news = Notify::new();
            let tell = |event: Event| {
                let entries = lock(&desk).entries().len();
                lock(&doing).hear(event, entries, (&model, feature, &counter));
                news.notify_one();
            };
            let effort = sampling.as_ref().map_or_else(Default::default, |preset| preset.effort());
            let writer = Writer { model: &model, provider: model.provider(), effort, sampling: sampling.as_deref() };
            let beat = async {
                loop {
                    news.notified().await;
                    // The queue is only gone when the app is.
                    let _ = steps.send(Step::More(number));
                    tokio::time::sleep(BEAT).await;
                }
            };
            let work = async {
                if sums_up {
                    cocreator::sum_up(&desk, &writer, &stop, &tell).await
                } else {
                    cocreator::run(&desk, &writer, &stop, &tell).await
                }
            };
            let end = tokio::select! {
                biased;
                end = work => end,
                never = beat => never,
            };
            let _ = steps.send(Step::Rested(number, end));
        });
        Ok(())
    }

    fn running(&self, number: u64) -> Option<usize> {
        self.sittings.iter().position(|sitting| sitting.run.as_ref().is_some_and(|run| run.number == number))
    }

    /// Shows what more there is of what a model does. `false` when it isn't one of a session's.
    pub(super) fn more_of_a_session(&mut self, number: u64) -> bool {
        let Some(at) = self.running(number) else { return false };
        self.count_up(at);
        if self.at_sitting(at) {
            self.show_session();
        }
        true
    }

    /// The model has nothing more to do, or can't.
    pub(super) fn rested(&mut self, number: u64, end: Result<Ending, String>) -> library::Result<()> {
        let Some(at) = self.running(number) else { return Ok(()) };
        self.count_up(at);
        let seen = self.at_sitting(at);
        let sitting = &mut self.sittings[at];
        sitting.run = None;
        sitting.unseen = !seen;
        sitting.touch();
        sitting.trouble = match end {
            Ok(Ending::Done | Ending::Stopped | Ending::CutOff) => None,
            Ok(Ending::Refused) => Some("The model, or a filter in front of it, declined to answer this.".into()),
            Err(why) => Some(why.into()),
        };
        self.show_session();
        self.list_sessions()
    }

    /// Writes down what a session's requests used.
    fn count_up(&self, at: usize) {
        let sitting = &self.sittings[at];
        let Some(run) = &sitting.run else { return };
        let used = std::mem::take(&mut lock(&run.now).used);
        self.write_down(at, &used);
    }

    pub(super) fn write_down(&self, at: usize, used: &[Used]) {
        let sitting = &self.sittings[at];
        let Some(stock) = self.stock.as_ref().filter(|stock| stock.logs() && !used.is_empty()) else { return };
        let desk = sitting.desk();
        let character = desk.file().filter(|_| desk.kind() == Kind::Card).unwrap_or_default();
        let whose = Whose { library_id: &stock.identity, session_id: &sitting.id, character };
        used.iter().for_each(|used| self.ledger.add(whose, used));
    }

    /// Stops a session's model at once, without waiting for its last word.
    fn stop_run(&mut self, at: usize) {
        if let Some(run) = &self.sittings[at].run {
            run.stop.cancel();
        }
        self.count_up(at);
        self.sittings[at].run = None;
    }

    /// Leaves nothing unwritten of any session.
    pub(super) fn close_sessions(&mut self) {
        self.settle_typed(true);
        for at in 0..self.sittings.len() {
            self.stop_trials(at);
            self.stop_side(at);
            self.stop_run(at);
            // A call that nobody answered is answered when the session is opened again.
        }
        self.note_sessions();
        self.sittings.clear();
        (self.seated, self.listing) = (None, false);
    }
}

/// What the window sees.
impl Service {
    /// Lists every session, once somebody has asked for them.
    pub(super) fn list_sessions(&mut self) -> library::Result<()> {
        if !self.listing {
            return Ok(());
        }
        self.note_sessions();
        self.bring_sessions()?;
        let Some(stock) = &self.stock else { return Ok(()) };
        let mut lines = Vec::new();
        let all = stock.shelf.library.sessions()?.into_iter();
        let all: Vec<_> = all.filter_map(|folder| about(&folder).map(|about| (folder, about))).collect();
        // One after the other, a list of many would take a while to come.
        self.portraits.get(&all.iter().filter_map(|(folder, _)| folder.face()).collect::<Vec<_>>());
        for (folder, about) in all {
            let state = self.sitting(&folder.id).map_or(State::Quiet, |at| self.sittings[at].state());
            let (who, face) = self.who(&folder, about.kind, about.file.as_deref(), &about.title);
            lines.push(SessionLine {
                id: folder.id.into(),
                kind: about.kind,
                who,
                face,
                about: Arc::new(about),
                state,
            });
        }
        lines.sort_by_key(|line| std::cmp::Reverse(line.about.modified));
        let lines: Arc<[SessionLine]> = lines.into();
        self.shared.show(|view| view.sessions = lines);
        Ok(())
    }

    /// Makes sessions of ours from those of 3.x that aren't here yet.
    fn bring_sessions(&mut self) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let library = &stock.shelf.library;
        for older in library.older_sessions(&stock.chats)? {
            let Some(folder) = library.session(&older.id) else { continue };
            // One that is open is being worked on here, whatever became of it there.
            if self.sittings.iter().any(|sitting| sitting.id == older.id) {
                continue;
            }
            let there = older::file(&older).and_then(|file| match older.preset {
                true => library.preset(file).ok()?.map(|preset| Draft::of_preset(&preset)),
                false => library.character(file).ok()?.map(|character| Draft::of_card(&character.card)),
            });
            let entries = older::entries(&older, there.as_ref());
            let side = older::side(&older, entries.len()).and_then(|side| serde_json::to_string(&side).ok());
            let lines = entries.iter().filter_map(|entry| Some(serde_json::to_string(entry).ok()? + "\n"));
            let journal: String = lines.collect();
            let own_face =
                older.row.get("portrait_changed").and_then(Value::as_f64).is_some_and(|changed| changed != 0.0);
            let face = older.face.as_ref().filter(|_| own_face || there.is_none());
            folder.set_face(face.and_then(|face| std::fs::read(face).ok()).as_deref())?;
            if let Some(side) = side {
                folder.write(&folder.side(), &side)?;
            }
            folder.bring(&older, &journal)?;
        }
        Ok(())
    }

    /// Notes beside each open session what the list shows of it.
    fn note_sessions(&mut self) {
        for sitting in self.sittings.iter_mut().filter(|sitting| !sitting.listed) {
            let desk = lock(&sitting.desk);
            note(&sitting.folder, &desk);
            drop(desk);
            sitting.listed = true;
        }
    }

    /// Who a session is about, and where their picture is.
    fn who(
        &self,
        folder: &SessionFolder,
        kind: Kind,
        file: Option<&str>,
        title: &str,
    ) -> (Arc<crate::transcript::Speaker>, Option<Arc<Face>>) {
        let title = match (js::trim(title), kind) {
            ("", Kind::Card) => "New character",
            ("", Kind::Preset) => "Preset",
            (title, _) => title,
        };
        let Some(stock) = self.stock.as_ref().filter(|_| kind == Kind::Card) else {
            return (Arc::new(crate::transcript::Speaker { name: title.to_owned(), ..Default::default() }), None);
        };
        let person = file.and_then(|file| stock.people.iter().find(|person| *person.card == *file));
        let own = folder.face().map(|path| Face { changed: changed(&path), path });
        let face = own.or_else(|| person.map(|person| face_of(person)));
        let portrait = face.as_ref().and_then(|face| self.portraits.get(std::slice::from_ref(&face.path)).pop()?);
        let face = face.filter(|_| portrait.is_some()).map(Arc::new);
        (character(file.unwrap_or_default(), title, portrait, &stock.shelf.settings), face)
    }

    /// Shows the session on screen as it is now.
    pub(super) fn show_session(&mut self) {
        let at = self.seated.as_ref().and_then(|id| self.sitting(id));
        let session = at.and_then(|at| self.session(at)).map(Arc::new);
        self.shared.show(|view| view.session = session);
    }

    fn session(&mut self, at: usize) -> Option<Session> {
        let picked = self.session_model(at);
        let trials = self.show_bench_of(at);
        let side = self.show_side(at);
        let examples = self.show_examples(at, picked.as_ref());
        let shown = self.stock.as_ref().is_none_or(|stock| stock.shows_creating());
        let drawn = self.draw_session(at, picked.as_ref());
        let sitting = &self.sittings[at];
        let desk = sitting.desk();
        let live = sitting.run.as_ref().map(|run| drafting(run, &desk));
        let mut draft = drawn.draft;
        let live = live.map(|(mut live, changes)| {
            if !shown {
                (live.thoughts, live.text, live.writing) = ("".into(), "".into(), None);
            } else if !changes.is_empty() {
                let draft = Arc::make_mut(&mut draft);
                changes.iter().for_each(|change| draft.make(change));
            }
            Arc::new(live)
        });
        let title = if desk.kind() == Kind::Card { draft.text("name") } else { desk.file().unwrap_or_default() };
        let (who, face) = self.who(&sitting.folder, desk.kind(), desk.file(), title);
        let entries = desk.entries().len();
        Some(Session {
            id: sitting.id.as_str().into(),
            kind: desk.kind(),
            who,
            face,
            own_face: sitting.folder.face().is_some(),
            file: desk.file().map(Into::into),
            gone: desk.file().is_none() && desk.had_file(),
            base: drawn.base,
            talk: drawn.talk,
            marks: drawn.marks,
            can_undo: desk.undoable().is_some() || sitting.typed.is_some(),
            can_redo: desk.redoable().is_some() && sitting.typed.is_none(),
            changes: drawn.changes + usize::from(sitting.folder.face().is_some()),
            always: drawn.always,
            weighs: drawn.weighs,
            live,
            trouble: sitting.trouble.clone(),
            clashes: sitting.clashes.clone().into(),
            saved: sitting.saved == Some(entries),
            model: picked,
            room: Room { holds: drawn.window, ..desk.room() },
            cached: desk.cached(),
            can_fold: desk.can_fold(),
            trials,
            side,
            examples,
            set: Arc::new(desk.settings().clone()),
            draft,
        })
    }

    /// What there is to learn from. The files are only read again when something else was picked.
    fn show_examples(&mut self, at: usize, model: Option<&Picked>) -> Arc<Examples> {
        let model = model.map_or("", |model| &*model.pick.model).to_owned();
        let counter = self.counter(&model);
        let Some(stock) = &self.stock else { return Arc::default() };
        let usual = stock.shelf.settings.get("coCreator").and_then(|all| all.get("exampleFields")).cloned();
        let sitting = &mut self.sittings[at];
        let desk = lock(&sitting.desk);
        let learnt = (desk.setting("examples").cloned(), usual, model);
        if let Some((from, examples)) = &sitting.examples
            && *from == learnt
        {
            return Arc::clone(examples);
        }
        let examples = Arc::new(stock.examples(&desk, |text| counter.text(text)));
        drop(desk);
        sitting.examples = Some((learnt, Arc::clone(&examples)));
        examples
    }

    /// Everything that only changes when something happened in the session.
    fn draw_session(&mut self, at: usize, model: Option<&Picked>) -> Drawn {
        let sitting = &self.sittings[at];
        let typed = sitting.typed.as_ref().map(|typed| (typed.change.place.clone(), typed.change.after.clone()));
        let marker = (sitting.desk().entries().len(), typed, model.map(|model| model.pick.clone()));
        if let Some((drawn, what)) = &sitting.drawn
            && *drawn == marker
        {
            return what.clone();
        }
        let window = self.model_of(at).ok().and_then(|model| model.context());
        let counter = self.counter(model.map_or("", |model| &model.pick.model));
        let catalog = self.almanac.get();
        let sitting = &mut self.sittings[at];
        let desk = lock(&sitting.desk);
        let draft = sitting.draft(&desk);
        let marks = session::marks(&desk, &draft);
        let mut before = draft.clone();
        for lit in &marks {
            before.make(&Change { place: lit.place.to_string(), before: Value::Null, after: lit.before.clone() });
        }
        let name = |id: &str| match &model {
            Some(picked) if picked.pick.model == id => Arc::clone(&picked.name),
            _ => crate::models::known_as(&catalog, id),
        };
        let drawn = Drawn {
            talk: session::talk(&desk, name).into(),
            changes: session::changes(desk.kind(), desk.base(), &draft),
            always: (counter.text(&session::always(&draft)), counter.text(&session::always(&before))),
            weighs: session::weighs(desk.kind(), &draft, |text| counter.text(text)).into(),
            marks: marks.into(),
            base: Arc::new(desk.base().clone()),
            window,
            draft: Arc::new(draft),
        };
        drop(desk);
        sitting.drawn = Some((marker, drawn.clone()));
        drawn
    }
}

/// Where somebody's picture is.
pub(super) fn face_of(person: &Person) -> Face {
    Face { path: person.facts.path.clone(), changed: person.facts.modified }
}

/// What a model is at, and what that does to the draft so far.
fn drafting(run: &Run, desk: &Desk) -> (Drafting, Vec<Change>) {
    let now = lock(&run.now);
    // Once the reply is in the session it is drawn from there, and so is every call that was run.
    let kept = desk.entries().get(now.from..).unwrap_or_default();
    let replied = kept.iter().any(|entry| matches!(entry, cocreator::Entry::Reply { .. }));
    let ran = kept.iter().filter(|entry| matches!(entry, cocreator::Entry::Answer { .. })).count();
    let call = now.calls.get(if replied { ran } else { now.calls.len().saturating_sub(1) });
    let pen = call.map(|(_, tool, json)| desk.writing(tool, json));
    let mut changes = Vec::new();
    let writing = pen.map(|pen| {
        let mut then = desk.draft().clone();
        pen.changes.iter().for_each(|change| then.make(change));
        let place = pen.place.as_deref();
        let was = place.map(|place| desk.draft().text(place)).unwrap_or_default();
        let is = place.filter(|_| !pen.changes.is_empty()).map(|place| then.text(place));
        let bits = match is {
            Some(is) if pen.afresh => vec![(wackchatter_story::marks::Bit::New, 0..is.len())],
            Some(is) => wackchatter_story::marks::marked(was, is),
            None => Vec::new(),
        };
        let writing = Writing {
            label: place.map(|place| session::called(desk.kind(), &then, place).into()),
            instead_of: (pen.afresh && is.is_some() && !was.is_empty()).then(|| was.into()),
            bits: bits.into(),
            place: pen.place.as_deref().map(Into::into),
        };
        changes = pen.changes;
        writing
    });
    let text = |text: &str| if replied { "" } else { text }.into();
    let live = Drafting {
        began: run.began,
        thoughts: text(js::trim(&now.arrived.thoughts)),
        text: text(js::trim(&now.arrived.text)),
        writing,
        again: now.arrived.again.clone(),
        folding: now.folding,
    };
    (live, changes)
}

fn note(folder: &SessionFolder, desk: &Desk) -> About {
    let about = About::of(desk, length(folder));
    // It is only there to be quick, and made again when it is missing.
    let text = serde_json::to_string(&about).unwrap_or_default();
    folder.write(&folder.about(), &text).ok();
    about
}

/// When a file was changed, in milliseconds since 1970.
pub(super) fn changed(path: &std::path::Path) -> Option<i64> {
    let since = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

fn length(folder: &SessionFolder) -> u64 {
    std::fs::metadata(folder.journal()).map_or(0, |file| file.len())
}

/// What there is to say of a session, from the note beside it or else from all of it.
fn about(folder: &SessionFolder) -> Option<About> {
    let kept = std::fs::read(folder.about()).ok().and_then(|text| serde_json::from_slice::<About>(&text).ok());
    if let Some(about) = kept.filter(|about| about.length == length(folder)) {
        return Some(about);
    }
    let desk = Desk::open(&folder.journal(), Vec::new()).ok()?;
    Some(note(folder, &desk))
}
