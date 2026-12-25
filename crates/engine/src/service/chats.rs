//! What becomes of the chats: opening them, changing them, and having replies written in them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{Map, Value};
use wackchatter_library::{self as library, Chats, Connection, Job, Key, Persona, Pick, Thinks};
use wackchatter_story::card::named;
use wackchatter_story::chat::{Chat, Place, Sender};
use wackchatter_story::js;
use wackchatter_story::macros::{Variables, write_variables};
use wackchatter_story::prompt::Kind;
use wackchatter_story::quote::quote;
use wackchatter_story::random::Random;
use wackchatter_story::scene::SOMEBODY;
use wackchatter_story::snippets::{self, Of};
use wackchatter_story::tokens::{Counter, Encoding};
use wackcore::catalog::Listing;

use super::{Act, ChatLine, Service, State, Step, now};
use crate::cast::{Cast, Shelf, Wanted};
use crate::ledger::Whose;
use crate::model::{Model, Own};
use crate::open::{Open, character};
use crate::people::{Person, QUOTE, you};
use crate::reply::{Asked, End, Writing, listen};
use crate::transcript::{Drafted, Transcript, unique};

/// An open library, and the chats in it.
pub(super) struct Stocked {
    pub chats: Chats,
    pub shelf: Shelf,
    /// What the usage log calls it.
    pub identity: String,
    /// Everybody there is a card of, by name.
    pub people: Arc<[Arc<Person>]>,
    /// The folders they are in.
    pub folders: Arc<[String]>,
    /// What couldn't be done about them the last time.
    pub trouble: Option<Arc<str>>,
    pub named: Vec<Named>,
    /// The settings on the disk are the ones here.
    pub settled: bool,
    /// What isn't saved of the preset isn't on the disk either.
    pub unsaved: bool,
    /// What was changed about personas and isn't on the disk, by their ids.
    pub altered: HashMap<String, Map<String, Value>>,
    /// Why it couldn't be put there.
    pub refused: Option<Arc<str>>,
    /// The ids of all lorebooks.
    pub books: Arc<[String]>,
}

/// A model somebody picked, as it was last looked up.
pub(super) struct Named {
    pub pick: Pick,
    pub connection: Option<Connection>,
    pub name: Arc<str>,
    pub model: Option<Model>,
}

/// A model, and what it was made with.
pub(super) struct Kept {
    key: Option<Key>,
    effort: Option<Own>,
    listing: Option<Listing>,
    model: Arc<Model>,
}

impl Stocked {
    pub fn new(root: PathBuf) -> library::Result<Self> {
        let library = library::Library::open(root)?;
        Ok(Self {
            chats: library.chats()?,
            books: library.lorebooks()?.into(),
            identity: library.identity(),
            shelf: Shelf::new(library)?,
            people: Arc::default(),
            folders: Arc::default(),
            trouble: None,
            named: Vec::new(),
            settled: true,
            unsaved: false,
            altered: HashMap::new(),
            refused: None,
        })
    }

    /// Whether requests go into the usage log.
    pub fn logs(&self) -> bool {
        self.shelf.settings.get("usageLog") != Some(&false.into())
    }

    pub fn reveals(&self) -> bool {
        self.shelf.settings.get("revealReplies").and_then(Value::as_str) != Some("finished")
    }

    fn persona(&self, id: &str) -> Option<&Persona> {
        self.shelf.personas.iter().find(|persona| persona.id == id)
    }
}

/// The chat list, and which chat is on screen.
impl Service {
    pub(super) fn position(&self, chat: &str) -> Option<usize> {
        self.open.iter().position(|open| open.chat.id == chat)
    }

    /// Whether anybody is looking at the chat at this place.
    fn is_current(&self, at: usize) -> bool {
        self.current.as_ref() == Some(&self.open[at].chat.id)
    }

    /// Shows the chat on screen as it is now.
    pub(super) fn show(&mut self) {
        let current = self.current.as_ref().and_then(|id| self.open.iter().find(|open| open.chat.id == *id));
        let transcript = current.map(|open| {
            let lore = self.inspector.lore(&open.chat.id);
            Arc::new(Transcript { lore, ..open.transcript() })
        });
        let inspection = current.and_then(|open| self.inspector.view(open));
        self.shared.show(|view| (view.chat, view.inspection) = (transcript, inspection));
    }

    /// Shows the list of chats as it is now.
    pub(super) fn list(&mut self) {
        match self.lines() {
            Ok(lines) => {
                self.shared.show(|view| view.chats = lines);
                self.see_who_is_here();
            }
            Err(error) => self.refuse(&error.to_string()),
        }
    }

    /// Every chat, with who it is with and what goes on in it.
    pub(super) fn lines(&self) -> library::Result<Arc<[ChatLine]>> {
        let Some(stock) = &self.stock else { return Ok(Arc::default()) };
        let (settings, people) = (&stock.shelf.settings, &stock.people);
        let you = you(&stock.shelf.personas, settings);
        let people: HashMap<&str, &Arc<Person>> = people.iter().map(|person| (&*person.card, person)).collect();
        let line = |mut chat: library::ChatSummary| {
            let state = self.open.iter().find(|open| open.chat.id == chat.id).map_or(State::Quiet, Open::state);
            let character = people.get(&*chat.character).map(|person| Arc::clone(&person.who)).unwrap_or_else(|| {
                // One whose card is gone is known by the file's name.
                let name = chat.character.rsplit_once('.').map_or(&*chat.character, |(stem, _)| stem);
                character(&chat.character, name, None, settings)
            });
            chat.last = named(&chat.last, &character.name, &you);
            let said = quote(&std::mem::take(&mut chat.reply), &character.name, &you, QUOTE).into();
            ChatLine { character, state, said, chat }
        };
        Ok(stock.chats.list()?.into_iter().map(line).collect())
    }

    pub(super) fn open_chat(&mut self, id: &str) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let at = match self.position(id) {
            Some(at) => at,
            None => {
                let Some(chat) = stock.chats.get(id)? else {
                    self.refuse("This chat isn't in your library any more.");
                    self.list();
                    return Ok(());
                };
                self.open.push(Open::new(chat, &stock.shelf, &self.portraits, &mut self.patterns));
                self.open.len() - 1
            }
        };
        self.look_at(at);
        Ok(())
    }

    /// Puts an open chat on screen.
    fn look_at(&mut self, at: usize) {
        if let Err(error) = self.leave() {
            self.refuse(&error.to_string());
        }
        let open = &mut self.open[at];
        self.current = Some(open.chat.id.clone());
        let seen = std::mem::take(&mut open.unseen);
        open.hear();
        // Who you are now goes by the chat: it is a story in which you were somebody. One that says
        // nothing about it, from an old export, changes nothing.
        let you = match open.chat.persona() {
            Sender::NotRecorded => None,
            Sender::NoPersona => Some(None),
            Sender::Persona(id) => {
                let known = self.stock.as_ref().is_some_and(|stock| stock.persona(&id).is_some());
                Some(known.then_some(id))
            }
        };
        if let Some(you) = you {
            self.become_somebody(you, false);
        }
        let current = self.current.clone();
        // Whatever nothing more will come of can be read again.
        self.open.retain(|open| Some(&open.chat.id) == current.as_ref() || !open.is_done());
        self.show();
        self.warn();
        if seen {
            self.list();
        }
    }

    /// Says what couldn't be read for the chat on screen, now that it is there. Whatever went wrong
    /// before it is over.
    fn warn(&self) {
        let open = self.open.iter().find(|open| Some(&open.chat.id) == self.current.as_ref());
        let problem = open.and_then(|open| open.problem.clone());
        self.shared.show(|view| view.problem = problem);
    }

    /// Puts a chat into the library that isn't in it yet, and opens it.
    pub(super) fn add(&mut self, chat: Chat) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        stock.chats.create(&chat)?;
        self.open.push(Open::new(chat, &stock.shelf, &self.portraits, &mut self.patterns));
        self.look_at(self.open.len() - 1);
        self.list();
        Ok(())
    }

    /// Opens the chat last used with a character. The first time there is none, and one is started.
    pub(super) fn go_to(&mut self, card: &str) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let last = stock.chats.list()?.into_iter().find(|chat| chat.character == card);
        match last {
            Some(last) => self.open_chat(&last.id),
            None => self.new_chat(card),
        }
    }

    /// Takes the chat off the screen.
    pub(super) fn look_away(&mut self) {
        self.current = None;
        self.open.retain(|open| !open.is_done());
        self.show();
        self.warn();
    }

    pub(super) fn new_chat(&mut self, card: &str) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let Some(character) = stock.shelf.library.character(card)? else {
            self.refuse("This character's card isn't in your library any more.");
            return Ok(());
        };
        let settings = &stock.shelf.settings;
        let persona = settings.persona().filter(|id| stock.persona(id).is_some());
        let memory = settings.get("memoryMode").and_then(Value::as_str).unwrap_or("classic");
        let now = now();
        self.add(Chat::start(card, &character.card, persona, memory, (now, &js::date(now))))
    }

    pub(super) fn delete_chat(&mut self, id: &str) -> library::Result<()> {
        // What is in the bin is the chat as it was last seen.
        if let Some(at) = self.position(id) {
            self.settle(at, End::Stopped);
            self.stop_memory(at);
            self.save();
        }
        let Some(stock) = &mut self.stock else { return Ok(()) };
        stock.chats.delete(id, now())?;
        self.open.retain(|open| open.chat.id != id);
        self.inspector.forget(Some(id));
        self.list();
        self.binned();
        if self.current.as_deref() == Some(id) {
            self.current = None;
            self.show();
        }
        Ok(())
    }
}

/// What people do in a chat.
impl Service {
    pub(super) fn act(&mut self, chat: &str, act: Act) -> library::Result<()> {
        let Some(at) = self.position(chat) else { return Ok(()) };
        match act {
            Act::Say(text) => self.say(at, &text),
            Act::Write { kind, steer } => self.write(at, kind, &steer),
            Act::Stop => {
                self.settle(at, End::Stopped);
                self.remember_by_itself(at);
            }
            Act::Remember(what) => self.remember(at, what),
            Act::Roll(formula) => {
                let line = formula.roll(&mut Random::new()).to_string();
                self.speak(at, &line);
            }
            Act::Take { message, to } => self.change(at, &message, |chat| chat.select(&message, to)),
            Act::Edit { message, text } => self.change(at, &message, |chat| chat.edit(&message, &text)),
            Act::Rethink { message, text } => self.change(at, &message, |chat| chat.rethink(&message, &text)),
            Act::Remove(message) => self.change(at, &message, |chat| chat.remove(&message)),
            Act::Hide { from, to, hidden } => {
                let ids = self.open[at].chat.hide(from..=to, hidden);
                self.changed(at, ids);
            }
            Act::Branch(message) => {
                if let Some(branch) = self.open[at].chat.branch(&message, now()) {
                    self.add(branch)?;
                }
            }
            Act::Rename(title) => {
                self.open[at].chat.title = title;
                self.touched(at);
            }
            Act::PlayAs(persona) => self.play_as(at, persona),
            Act::Guides(edit) => {
                let details = &mut self.open[at].chat.metadata;
                let guides = snippets::edit(details.get("guides"), Of::Guides, edit);
                details.insert("guides".into(), guides);
                self.open[at].touch();
                self.later();
                self.show();
            }
            Act::Reload => self.reload(at)?,
        }
        Ok(())
    }

    /// Does something to one message, unless a reply is being written into it.
    fn change(&mut self, at: usize, message: &str, change: impl FnOnce(&mut Chat) -> Option<String>) {
        if self.open[at].is_being_written(message) {
            return;
        }
        let ids = change(&mut self.open[at].chat);
        self.changed(at, ids);
    }

    /// Shows what became of some messages, and has it written down.
    pub(super) fn changed(&mut self, at: usize, messages: impl IntoIterator<Item = String>) {
        self.open[at].changed(messages);
        if self.open[at].is_saved() {
            return;
        }
        if let Some(stock) = &self.stock {
            self.open[at].draw(&stock.shelf.scripts, &mut self.patterns);
        }
        self.soon();
        self.show();
    }

    /// The same for something that isn't a message.
    pub(super) fn touched(&mut self, at: usize) {
        self.open[at].touch();
        self.soon();
        self.show();
    }

    /// Adds a message of yours, as it stands.
    fn speak(&mut self, at: usize, text: &str) {
        let Some(stock) = &self.stock else { return };
        let open = &mut self.open[at];
        let sender = match open.chat.persona() {
            Sender::Persona(id) if stock.persona(&id).is_some() => Sender::Persona(id),
            _ => Sender::NoPersona,
        };
        let name = match &sender {
            Sender::Persona(id) => stock.persona(id).map_or(SOMEBODY, |persona| &persona.name),
            _ => SOMEBODY,
        };
        let id = open.chat.say(Random::new().uuid(), name, sender, text, &js::date(now()));
        open.trouble = None;
        self.changed(at, [id]);
    }

    fn play_as(&mut self, at: usize, persona: Option<String>) {
        self.open[at].chat.play_as(&persona.clone().map_or(Sender::NoPersona, Sender::Persona));
        self.become_somebody(persona, true);
        self.read_again(at);
        self.touched(at);
        self.warn();
    }

    /// Reads everybody in a chat from their files, and draws it with them.
    pub(super) fn read_again(&mut self, at: usize) {
        let Some(stock) = &self.stock else { return };
        self.open[at].read_again(&stock.shelf, &self.portraits, &mut self.patterns);
    }

    /// Has a chat as it is on the disk, with everything it is played with.
    fn reload(&mut self, at: usize) -> library::Result<()> {
        if self.open[at].reply.is_some() || self.open[at].run.is_some() {
            self.refuse("Wait for the current reply to finish before reloading.");
            return Ok(());
        }
        self.save();
        let id = self.open[at].chat.id.clone();
        let Some(stock) = &mut self.stock else { return Ok(()) };
        let chat = stock.chats.get(&id)?;
        let (working, books) = (stock.shelf.working.take(), std::mem::take(&mut stock.shelf.books));
        stock.shelf = Shelf::new(stock.shelf.library.clone())?;
        stock.shelf.books = books;
        // Whatever isn't saved is nowhere but here.
        let preset = stock.shelf.settings.preset();
        if let Some(working) = working.filter(|working| !working.is_saved() && preset == Some(&*working.id)) {
            stock.shelf.working = Some(working);
        }
        stock.remember_personas();
        self.open.remove(at);
        if chat.is_some() {
            self.open_chat(&id)?;
        } else {
            self.current = None;
            self.show();
        }
        if let Some(stock) = &mut self.stock {
            stock.meet_everybody(&self.portraits)?;
        }
        self.fetch_faces();
        self.show_people();
        self.show_bench();
        Ok(())
    }
}

/// Replies.
impl Service {
    /// Says something and gets a reply. Its macros are filled in now, once: a dice roll is then a
    /// fact, and not another number in every take.
    fn say(&mut self, at: usize, text: &str) {
        if js::trim(text).is_empty() {
            return;
        }
        if self.open[at].reply.is_some() || self.open[at].run.is_some() {
            // It was sent before the window knew of what is written. The field is empty by now.
            self.open[at].drafted = Some(Drafted { number: unique(), text: text.into() });
            return self.show();
        }
        let said = self.fill_in(at, text);
        // It may only have been there to set a variable.
        if !js::trim(&said).is_empty() {
            self.speak(at, js::trim(&said));
            self.write(at, Kind::Send, "");
        }
    }

    /// Fills in what somebody typed, and keeps what it did to the variables.
    fn fill_in(&mut self, at: usize, text: &str) -> String {
        let Some(stock) = &self.stock else { return String::new() };
        let cast = Cast::read(&self.open[at].chat, &stock.shelf);
        if cast.character.is_none() || cast.preset.is_none() {
            // Nobody knows yet who {{char}} is.
            return text.to_owned();
        }
        let sent = cast.scene(&self.open[at].chat, &stock.shelf.settings).send(text);
        self.keep(at, sent.local.as_ref(), sent.global.as_ref());
        sent.text
    }

    /// Keeps the variables that something left behind.
    fn keep(&mut self, at: usize, local: Option<&Variables>, global: Option<&Variables>) {
        if let Some(local) = local {
            self.open[at].chat.set_variables(local);
            self.open[at].scene.local.clone_from(local);
            self.open[at].touch();
            self.soon();
        }
        if let Some(global) = global {
            self.set("variables", |_| write_variables(global));
            for open in &mut self.open {
                open.scene.global.clone_from(global);
            }
            self.soon();
        }
    }

    /// Has a reply written.
    fn write(&mut self, at: usize, kind: Kind, steer: &str) {
        if self.open[at].reply.is_some() || self.open[at].run.is_some() {
            return;
        }
        let steer = if js::trim(steer).is_empty() { String::new() } else { self.fill_in(at, steer) };
        let open = &self.open[at];
        // Another take of what isn't there is a new reply.
        let Some((asked, _)) = kind.basis(&open.chat.messages) else { return };
        let last = open.chat.messages.last();
        let id = || Random::new().uuid();
        let place = match (asked, last) {
            (Kind::Impersonate, _) => None,
            (Kind::Swipe, Some(last)) => Some(Place::Take { message: last.id.clone() }),
            (Kind::Regenerate, Some(last)) => Some(Place::Instead { message: last.id.clone(), id: id() }),
            (Kind::Continue, Some(last)) => Some(Place::Further { message: last.id.clone() }),
            _ => Some(Place::New { id: id(), name: open.scene.environment.character.clone() }),
        };
        let before = match (asked, last) {
            (Kind::Continue, Some(last)) => last.text().to_owned(),
            _ => String::new(),
        };
        let open = &mut self.open[at];
        open.trouble = None;
        open.reply = Some(Writing::new(asked, place, before, now()));
        open.arrange();
        open.hear();
        self.show();
        self.list();
        if let Err(why) = self.ask(at, kind, steer) {
            self.settle(at, End::Failed(why));
        }
    }

    /// Whether what a model writes is shown while it comes in.
    pub(super) fn reveals(&self) -> bool {
        self.stock.as_ref().is_none_or(Stocked::reveals)
    }

    /// Puts the request together and sends it off.
    fn ask(&mut self, at: usize, kind: Kind, steer: String) -> Result<(), String> {
        // A file that can't be read any more doesn't matter to somebody who is still at work on what
        // was in it. They hear of it when they save.
        let _ = self.catch_up();
        let model = self.model_for(Job::Chat)?;
        let counter = self.counter(model.id());
        let Some(stock) = &self.stock else { return Err("There is no library open.".into()) };
        let chat = &self.open[at].chat;
        let cast = Cast::read(chat, &stock.shelf);
        let wanted = Wanted { kind, steer, recalled: String::new() };
        let Some(ready) = cast.ask(chat, &wanted, &stock.shelf, &model, &counter) else {
            return Err(blocked(cast.lacks, &stock.shelf).unwrap_or_else(|| "There is nothing to reply to.".into()));
        };
        let ready = Arc::new(ready);
        let (streams, join) = cast.preset.as_ref().map_or((true, " "), |preset| (preset.streams(), preset.join()));
        let (join, preset) = (join.to_owned(), stock.shelf.settings.preset().map(str::to_owned));

        let shown = self.reveals();
        // What the prompt did to the variables is so from here on, whatever becomes of the reply.
        self.keep(at, ready.prompt.local.as_ref(), ready.prompt.global.as_ref());
        self.save();
        let runtime = self.runtime.as_ref().map_err(ToString::to_string)?;
        let open = &mut self.open[at];
        let Some(writing) = &mut open.reply else { return Ok(()) };
        writing.join = join;
        writing.whole = !(shown && streams);
        let asked = Asked { model: Arc::clone(&model), preset, ready: Arc::clone(&ready), sent: Instant::now() };
        self.inspector.begin(&open.chat.id, writing, &asked, &counter);
        writing.asked = Some(asked);
        let (number, arriving, stop, steps) =
            (writing.number, Arc::clone(&writing.arriving), writing.stop.clone(), self.steps.clone());
        runtime.spawn(async move {
            // The queue is only gone when the app is.
            let tell = || _ = steps.send(Step::More(number));
            let end = listen(&model, &ready.outgoing, &arriving, &stop, tell).await;
            let _ = steps.send(Step::Ended(number, end));
        });
        // The lore that went in can be shown now.
        self.open[at].hear();
        self.show();
        Ok(())
    }

    /// The model this is done by, or why there is none. The one used last is used again, because its
    /// connection is still open.
    pub(super) fn model_for(&mut self, job: Job) -> Result<Arc<Model>, String> {
        // What is set beside the composer is for replies.
        self.model_at(job, None, (job == Job::Chat).then_some(Thinks::Chat))
    }

    /// The same with `own` in place of the one that was picked for it, and thinking as hard as was
    /// set for it there.
    pub(super) fn model_at(
        &mut self,
        job: Job,
        own: Option<Pick>,
        thinks: Option<Thinks>,
    ) -> Result<Arc<Model>, String> {
        let Some(stock) = &self.stock else { return Err("There is no library open.".into()) };
        let (pick, connection) = picked(&stock.shelf, job, own)?;
        let key = stock.shelf.library.key(&connection.id).map_err(|error| error.to_string())?;
        let effort = thinks.and_then(|thinks| stock.shelf.settings.effort(thinks, &pick)).and_then(Own::read);
        let listing = self.shop.correct(self.almanac.lookup(&pick.model, &connection.address), &pick);
        let same = |kept: &&Kept| {
            (kept.model.connection(), &*pick.model) == (&connection, kept.model.id())
                && (&kept.key, kept.effort, &kept.listing) == (&key, effort, &listing)
        };
        if let Some(kept) = self.models.iter().find(same) {
            return Ok(Arc::clone(&kept.model));
        }
        let model = Model::known(&connection, key.as_ref(), &pick.model, listing.clone())?;
        let model = Arc::new(model.with_effort(effort));
        // One for chats and one or two for a Co-Creator are in use at the same time.
        self.models.truncate(3);
        self.models.insert(0, Kept { key, effort, listing, model: Arc::clone(&model) });
        Ok(model)
    }

    /// What counts tokens for this model.
    pub(super) fn counter(&self, model: &str) -> Arc<Counter> {
        let chosen = self.stock.as_ref().map_or("auto", |stock| stock.shelf.settings.tokenizer());
        Arc::clone(&self.counters[usize::from(Encoding::of(model, chosen) == Encoding::O200k)])
    }

    /// Shows what more there is of a reply.
    pub(super) fn more(&mut self, number: u64) {
        let Some(at) = self.writing(number) else {
            if !self.more_of_a_session(number) {
                self.tell_more(number);
            }
            return;
        };
        // Nobody sees the others, and they catch up when somebody looks.
        if self.is_current(at) {
            self.open[at].hear();
            self.show();
        }
    }

    pub(super) fn ended(&mut self, number: u64, end: End) {
        // It may have been stopped, and dealt with, before its last word got here.
        match self.writing(number) {
            Some(at) => {
                self.settle(at, end);
                self.remember_by_itself(at);
            }
            None => self.came_back(number, end),
        }
    }

    fn writing(&self, number: u64) -> Option<usize> {
        self.open.iter().position(|open| open.reply.as_ref().is_some_and(|reply| reply.number == number))
    }

    /// Puts what came of a reply where it belongs, and has it written down.
    pub(super) fn settle(&mut self, at: usize, end: End) {
        let Some(writing) = self.open[at].reply.take() else { return };
        writing.stop.cancel();
        let counter = self.counter(writing.asked.as_ref().map_or("", |asked| asked.model.id()));
        let settled = writing.settle(end, now(), &counter);
        let open = &mut self.open[at];
        if let (Some(used), Some(stock)) = (&settled.used, &self.stock)
            && stock.logs()
        {
            let whose =
                Whose { library_id: &stock.identity, session_id: &open.chat.id, character: &open.chat.character };
            self.ledger.add(whose, used);
        }
        open.trouble = settled.trouble.map(Into::into);
        self.inspector.end(&writing.id, settled.reply.extra.get("trace"), open.trouble.as_ref());
        let changed = match &writing.place {
            Some(place) => open.chat.put(place, settled.reply),
            None => {
                let text = js::trim(&settled.reply.text);
                if !text.is_empty() {
                    open.drafted = Some(Drafted { number: unique(), text: text.into() });
                }
                None
            }
        };
        open.hear();
        open.arrange();
        self.changed(at, changed);
        self.open[at].unseen = !self.is_current(at);
        self.show();
        self.list();
    }
}

/// The model picked for this, unless it is to be `own`, and its connection.
pub(super) fn picked(shelf: &Shelf, job: Job, own: Option<Pick>) -> Result<(Pick, Connection), String> {
    let none = || match job {
        Job::Chat => "Choose a chat model to start writing.".to_owned(),
        _ => format!("Choose a {} model.", job.noun()),
    };
    let own = own.or_else(|| shelf.settings.pick(job));
    let of = if own.is_none() && job.follows_chat() { Job::Chat } else { job };
    let pick = own.or_else(|| shelf.settings.pick(of)).ok_or_else(none)?;
    let connection = shelf.settings.connections().into_iter().find(|connection| connection.id == pick.connection);
    let gone = || format!("The connection for the {} model was deleted. Choose another model.", of.noun());
    Ok((pick, connection.ok_or_else(gone)?))
}

/// Why there can be no reply in a chat, in words for whoever would like one. `lacks` is what it has
/// to do without itself.
pub(crate) fn blocked(lacks: Option<&'static str>, shelf: &Shelf) -> Option<String> {
    lacks.map(Into::into).or_else(|| picked(shelf, Job::Chat, None).err())
}
