//! The thread everything is done on, and what it shares with the window.
//!
//! One thing happens at a time here, in the order it was asked for. Only replies are written
//! elsewhere, and what comes of them comes in through the same queue.

mod arena;
mod beginning;
mod books;
mod characters;
mod chats;
mod errands;
mod find;
mod gallery;
mod inspect;
mod memory;
mod models;
mod parcels;
mod people;
mod personas;
mod presets;
mod safe;
mod saving;
mod scripts;
mod sessions;
mod side;
mod spelling;
mod studio;
mod trials;
mod workshop;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::runtime::Runtime;
use wackchatter_library::{self as library, ChatSummary, Job, Pick, Whereabouts};
use wackchatter_story::dice::Formula;
use wackchatter_story::preset::Effort;
use wackchatter_story::prompt::{Guidance, Kind};
use wackchatter_story::regex::Patterns;
use wackchatter_story::snippets::{self, Edit, Of, Snippet};
use wackchatter_story::tokens::{Counter, Encoding};
use wackcore::catalog::Level;

pub use self::arena::Play;
use self::arena::{Floor, Ranges};
use self::books::Lectern;
pub use self::books::{Leaf, Shelve};
pub use self::characters::Arrange;
pub(crate) use self::chats::blocked;
use self::chats::{Kept, Stocked};
pub use self::errands::Sketching;
use self::errands::{Away, Sketched};
use self::inspect::Inspector;
use self::memory::Album;
pub use self::memory::{Remember, Retell};
pub use self::models::{Change, Choose};
use self::models::{Described, NEARBY, Shop};
pub use self::personas::Recast;
use self::presets::Scales;
pub use self::presets::Tune;
use self::safe::{Found, Packing};
pub use self::scripts::{Amend, Rules, Tried};
use self::sessions::Sitting;
pub use self::sessions::{Sit, Work};
use self::spelling::Reader;
pub use self::spelling::Spell;
pub use self::studio::Craft;
use crate::almanac::Almanac;
use crate::arena::Arena;
use crate::background::Background;
use crate::bench::{Bench, Working};
use crate::books::Bookcase;
use crate::cast::Shelf;
use crate::cocreator::Ending;
use crate::find::Finding;
use crate::gallery::{Gallery, Hang};
use crate::inspect::{Inspection, Look};
use crate::ledger::Ledger;
use crate::memory::{Habits, Memory, Recap};
use crate::model::{self, Own};
use crate::models::{Market, Running};
use crate::open::Open;
use crate::parcels::{Arrived, Offer};
use crate::people::{Cabinet, Person, Somebody};
use crate::pictures::Pictures;
use crate::portrait::Portraits;
use crate::reply::End;
use crate::safe::{Care, Safe};
use crate::session::{Session, SessionLine};
use crate::sheet::Sheet;
use crate::studio::Studio;
use crate::transcript::{Speaker, Transcript};
use crate::vocabulary::Vocabulary;
use crate::workshop::Workshop;

/// How long to wait for somebody who is typing before what they typed is written down.
const PAUSE: Duration = Duration::from_millis(400);

/// Something the window wants done.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Open the library in this folder. Where there is nothing yet, one is made.
    OpenLibrary(PathBuf),
    /// Copy a 3.x library to where ours is, which nobody has put anything into yet, and open the copy.
    CopyLibrary {
        from: PathBuf,
        to: PathBuf,
    },
    /// Take in what SillyTavern has in this folder.
    ComeFromTavern(PathBuf),
    OpenChat(String),
    /// Open the chat last used with a character, by the name of their card's file, or a first one.
    GoTo(String),
    /// Start over with a character.
    NewChat(String),
    DeleteChat(String),
    /// Nobody looks at a chat any more. Whatever is written in it goes on.
    CloseChat,
    /// Be this persona in whatever is started next, or nobody.
    PlayAs(Option<String>),
    /// Something to do with a chat that is open.
    Chat {
        chat: Arc<str>,
        act: Act,
    },
    /// Change the quick commands.
    Commands(Edit),
    /// The same for the quick commands of the Co-Creators.
    CreatorCommands(Edit),
    /// Change how replies are guided.
    Guidance(Guidance),
    /// Pick a model, or see which there are.
    Models(Choose),
    /// Work on the preset, or use another one.
    Preset(Tune),
    /// Read the lorebooks, or work on one.
    Lore(Shelve),
    /// Look at the memory of the chat on screen, or that is enough of it.
    Memory(bool),
    /// Look for these words in the chat on screen, for as long as somebody does.
    Find(Option<Arc<str>>),
    /// "Previously on…".
    Recap(Retell),
    /// Work on the regex scripts.
    Script(Amend),
    /// Have a setting be this. A `/` in its place leads to something inside it.
    Set {
        place: String,
        value: Value,
    },
    /// Change what there is to hang behind everything.
    Gallery(Hang),
    /// Look after the library as a whole.
    Library(Care),
    /// Say what these files are, which somebody holds over the window. `None` when they don't any more.
    Offer(Option<Vec<PathBuf>>),
    /// Take them into the library, each where it belongs.
    TakeIn(Vec<PathBuf>),
    /// Write a chat into a file.
    ExportChat {
        chat: String,
        to: PathBuf,
    },
    /// Read one from a file, as one with this character.
    ImportChat {
        card: String,
        from: PathBuf,
    },
    /// Change something about the characters, or how they are listed.
    Characters(Arrange),
    /// Read this card closely, or close it.
    Study(Option<String>),
    /// Do something with the persona with this id. Whoever makes one makes up its id as well.
    Persona {
        id: String,
        what: Recast,
    },
    /// Have a model make a persona out of the character with this card. `None` is enough of that.
    Sketch(Option<String>),
    /// Count the tokens of a text that isn't written down anywhere.
    Count(String),
    /// Do something to the connection with this id.
    Connection {
        id: String,
        change: Change,
    },
    /// Look back at the replies of the chat on screen, and at one of them closely. `None` is enough
    /// of that.
    Inspect(Option<Look>),
    /// Begin a session with a Co-Creator, open one, or see which there are.
    Sessions(Sit),
    /// Do something in the session with this id, which is open.
    Session {
        id: Arc<str>,
        work: Work,
    },
    /// Work on a card by hand.
    Studio(Craft),
    /// Find out which model writes best.
    Arena(Play),
    /// Tell the speller something.
    Spelling(Spell),
    /// Show in TokenTrail what was spent here, on whoever is on screen if anybody is.
    Stats,
    /// Try again to write down what couldn't be.
    Save,
}

/// What can be done in a chat.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Say this, and get a reply.
    Say(String),
    /// Roll dice where the character can see them.
    Roll(Formula),
    /// Get a reply, or for [`Kind::Impersonate`] your own next message. `steer` is for this one
    /// alone.
    Write {
        kind: Kind,
        steer: String,
    },
    /// Stop writing, and keep what there is.
    Stop,
    /// Show another of a message's takes.
    Take {
        message: Arc<str>,
        to: usize,
    },
    Edit {
        message: Arc<str>,
        text: String,
    },
    /// Write other thoughts over a reply's own.
    Rethink {
        message: Arc<str>,
        text: String,
    },
    Remove(Arc<str>),
    /// Hide messages from the prompt, or show them again, by where they are.
    Hide {
        from: usize,
        to: usize,
        hidden: bool,
    },
    /// Open a chat of its own that ends with this message.
    Branch(Arc<str>),
    Rename(String),
    /// Write as this persona from here on, or as nobody.
    PlayAs(Option<String>),
    /// Change the guides that go with every reply.
    Guides(Edit),
    /// Read it from the disk again.
    Reload,
    /// Do something with what is remembered of it.
    Remember(Remember),
}

/// Everything there is to draw. Cheap to clone, and never changed once it is out.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub library: Library,
    /// Nobody is in the library. While that is `None` and there is nobody either, they are still being
    /// read.
    pub beginning: Option<Arc<Beginning>>,
    /// Every chat, the last one used first.
    pub chats: Arc<[ChatLine]>,
    /// Every character, by name.
    pub people: Arc<[Arc<Person>]>,
    /// How their list is laid out.
    pub cabinet: Arc<Cabinet>,
    /// The card somebody asked to read.
    pub sheet: Option<Arc<Sheet>>,
    pub chat: Option<Arc<Transcript>>,
    /// The replies of the chat on screen, while somebody inspects them.
    pub inspection: Option<Arc<Inspection>>,
    pub desk: Arc<Desk>,
    /// The preset in use, and what isn't saved of it.
    pub bench: Arc<Bench>,
    /// The lorebooks, while somebody reads them.
    pub books: Arc<Bookcase>,
    /// The memory of the chat on screen, while somebody looks at it.
    pub memory: Option<Arc<Memory>>,
    /// What happened in a chat, once somebody asked.
    pub recap: Option<Arc<Recap>>,
    /// Where the words are that somebody looks for in the chat on screen.
    pub finding: Option<Arc<Finding>>,
    /// Every session with a Co-Creator, the last one used first, while somebody looks.
    pub sessions: Arc<[SessionLine]>,
    /// The one on screen, in place of a chat.
    pub session: Option<Arc<Session>>,
    /// The cards somebody works on by hand, while they do.
    pub studio: Studio,
    /// The Arena, for as long as somebody is there.
    pub arena: Option<Arc<Arena>>,
    /// The regex scripts.
    pub rules: Arc<Rules>,
    /// The connections, and the models on them. Empty until somebody could want to see it.
    pub market: Arc<Market>,
    pub background: Background,
    pub gallery: Arc<Gallery>,
    pub safe: Arc<Safe>,
    /// What somebody holds over the window.
    pub offer: Option<Arc<Offer>>,
    pub arrived: Option<Arc<Arrived>>,
    /// The persona a model is making, or has made.
    pub sketch: Option<Arc<Sketching>>,
    /// How many tokens the last text had that was to be counted.
    pub counted: usize,
    /// What the speller goes by. `None` until it knows all of the library, and while nobody wants words marked.
    pub vocabulary: Option<Arc<Vocabulary>>,
    /// Why the last thing asked for didn't happen, in words for the person who asked.
    pub problem: Option<Arc<str>>,
    /// The number of the last command that was carried out ([`Engine::send`]). What is shown is
    /// what became of it and of all before it.
    pub heard: u64,
}

/// Where the library has got to.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Library {
    #[default]
    Opening,
    /// Somebody moved it into this folder, and it can't be found there now.
    Away(PathBuf),
    /// How far something is that nobody can do anything beside, from 0 to 1.
    Copying(f32),
    Open(PathBuf),
    Failed(Arc<str>),
}

/// A chat in a list.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatLine {
    pub chat: ChatSummary,
    pub character: Arc<Speaker>,
    pub state: State,
    /// The first thing they say in their last reply, or nothing.
    pub said: Arc<str>,
}

/// A library nobody is in yet, and nothing was ever said in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Beginning {
    /// The 3.x library on this Mac, which could come along.
    pub from_3x: Option<Older>,
}

/// A 3.x library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Older {
    pub root: PathBuf,
    /// How many characters and chats are in it, once they have been counted.
    pub holds: Option<(usize, usize)>,
}

/// Whether anything is going on in a chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum State {
    #[default]
    Quiet,
    Writing,
    /// Something came while nobody was looking.
    Unread,
}

/// What somebody writes with, in every chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desk {
    pub commands: Vec<Snippet>,
    pub guidance: Guidance,
    /// Every persona, by name.
    pub personas: Vec<Somebody>,
    /// The ones used last, the last one first. Some may be gone by now.
    pub recent: Vec<String>,
    /// Who you are in whatever is started next. They may be gone too.
    pub persona: Option<Arc<str>>,
    /// Why something about the personas couldn't be written down. It is kept until it can.
    pub refused: Option<Arc<str>>,
    /// What every lorebook is called, in the order to list them in.
    pub books: Arc<[String]>,
    /// Whether speech has a colour of its own.
    pub coloured: bool,
    /// Whether a reply is shown while it is written.
    pub reveals: bool,
    /// How tokens are counted: `auto`, or by one of OpenAI's two lists.
    pub tokenizer: Arc<str>,
    /// How large everything is drawn, where 1 is as it was designed.
    pub zoom: f32,
    /// Whether misspelled words are marked.
    pub spells: bool,
    /// Whether what replies took is written down for TokenTrail.
    pub logs: bool,
    /// When a backup was made last, in milliseconds since 1970.
    pub backed_up: Option<i64>,
    /// The tags of cards nobody wants to see.
    pub hidden_tags: Arc<[String]>,
    /// The model chats are answered by.
    pub model: Option<Picked>,
    /// The one summaries are written by, unless it is the same.
    pub summarizer: Option<Arc<str>>,
    /// The one the Co-Creators work with.
    pub creator: Option<Picked>,
    pub habits: Arc<Habits>,
    /// How the Co-Creators work.
    pub workshop: Arc<Workshop>,
}

/// A model somebody picked, as they would call it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    pub pick: Pick,
    pub name: Arc<str>,
    /// What its connection is called, unless it was deleted.
    pub connection: Option<String>,
    /// How hard it can be told to think, from the least to the most. Nothing for one that doesn't.
    pub levels: Arc<[Level]>,
    /// How hard it was told to, when that was set for this very model.
    pub own: Option<Own>,
    /// What the preset has for all models, and what that comes to with this one.
    pub preset: (Effort, Own),
    /// It can't call tools, as far as anybody knows.
    pub no_tools: bool,
}

/// The folders beside the library that the engine writes to, and whom it asks without being told
/// where.
#[derive(Clone, Debug, Default)]
pub struct Folders {
    /// For things that can be worked out again.
    pub cache: Option<PathBuf>,
    /// For the usage log.
    pub usage: Option<PathBuf>,
    /// Where to look for the library, for somebody who moves it.
    pub place: Option<Whereabouts>,
    /// The library of 3.x, for somebody who has just begun.
    pub older: Option<PathBuf>,
    pub outside: Outside,
}

/// Whom the engine asks that no connection names. A test puts somebody of its own here.
#[derive(Clone, Debug)]
pub struct Outside {
    /// Where to read what is known about models, when that isn't models.dev.
    pub almanac: Option<String>,
    /// The servers this computer may be running, by name.
    pub nearby: Vec<(String, String)>,
    /// Whether the network is set up at once, or only for the first who needs it. It takes a third
    /// of a second.
    pub early: bool,
}

impl Default for Outside {
    fn default() -> Self {
        let nearby = NEARBY.map(|(name, address)| (name.to_owned(), address.to_owned()));
        Self { almanac: None, nearby: nearby.into(), early: false }
    }
}

/// The service. Dropping it writes everything down and stops it.
pub struct Engine {
    steps: Sender<Step>,
    shared: Arc<Shared>,
    pictures: Arc<Pictures>,
    thread: Option<JoinHandle<()>>,
    /// How many commands it was sent.
    sent: AtomicU64,
}

/// What the queue is made of.
enum Step {
    /// A command, and which one it is.
    Do(u64, Command),
    /// There is more of the reply with this number.
    More(u64),
    Ended(u64, End),
    /// A Co-Creator's model has nothing more to do, or couldn't.
    Rested(u64, Result<Ending, String>),
    /// The same for a side chat, with what came of it.
    Aside(u64, crate::cocreator::side::Said),
    /// More portraits have been read, of people in this library.
    Faces(PathBuf),
    /// What a connection answered to the question with this number.
    Listed {
        connection: String,
        asked: u64,
        took: Duration,
        found: Result<Described, String>,
    },
    /// Lists there already, of connections in this library, with what is known about their models.
    Described(PathBuf, Vec<Described>),
    /// There is a newer list of what is known about models, or there isn't.
    Learned(Result<(), String>),
    /// Whether the server at this place in the list of nearby ones is running.
    Nearby(usize, Running),
    /// Something about the library as a whole.
    Found(Found),
    /// How sure the Arena's ratings are, and which time that was asked.
    Ranged(u64, Ranges),
    /// What the speller knows of this library by now.
    Spelled(PathBuf, Arc<Vocabulary>),
    Quit,
}

struct Shared {
    /// The newest view and its number.
    view: Mutex<(u64, View)>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Shared {
    /// Looks at what is shown.
    fn look<T>(&self, at: impl FnOnce(&View) -> T) -> T {
        at(&self.view.lock().unwrap_or_else(PoisonError::into_inner).1)
    }

    fn show(&self, change: impl FnOnce(&mut View)) {
        {
            let mut view = self.view.lock().unwrap_or_else(PoisonError::into_inner);
            change(&mut view.1);
            view.0 += 1;
        }
        (self.wake)();
    }
}

impl Engine {
    /// Starts the service. It calls `wake`, on a thread of its own, whenever there is a new view.
    pub fn start(folders: Folders, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let strips = folders.cache.as_ref().map(|cache| cache.join("strips"));
        let pictures = Arc::new(Pictures::new(strips, Arc::clone(&wake)));
        let shared = Arc::new(Shared { view: Mutex::default(), wake });
        let (steps, queue) = channel();
        let service = Service::new(Arc::clone(&shared), Arc::clone(&pictures), steps.clone(), folders);
        let thread = std::thread::Builder::new().name("engine".into()).spawn(move || service.run(&queue));
        Self { steps, shared, pictures, thread: thread.ok(), sent: AtomicU64::new(0) }
    }

    /// Has something done, and says which command it is. Once [`View::heard`] has come to that,
    /// everything asked for so far has been done.
    pub fn send(&self, command: Command) -> u64 {
        let number = self.sent.fetch_add(1, Ordering::Relaxed) + 1;
        // It only fails once the thread is gone, and then there is nobody left to tell.
        let _ = self.steps.send(Step::Do(number, command));
        number
    }

    /// The number of the last command it was sent.
    pub fn asked(&self) -> u64 {
        self.sent.load(Ordering::Relaxed)
    }

    /// The pictures on cards, which whoever draws one asks for.
    pub fn pictures(&self) -> &Arc<Pictures> {
        &self.pictures
    }

    /// The newest view, unless it is the one numbered `seen`.
    pub fn newer(&self, seen: u64) -> Option<(u64, View)> {
        let view = self.shared.view.lock().unwrap_or_else(PoisonError::into_inner);
        (view.0 != seen).then(|| view.clone())
    }

    /// Stops every reply, writes everything down, and waits until that is done.
    pub fn stop(&mut self) {
        let _ = self.steps.send(Step::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.pictures.stop();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Service {
    shared: Arc<Shared>,
    /// For what this thread sends off to be done elsewhere.
    steps: Sender<Step>,
    portraits: Arc<Portraits>,
    /// The ones on cards as the window draws them.
    pictures: Arc<Pictures>,
    patterns: Patterns,
    ledger: Ledger,
    /// What replies are written on.
    runtime: std::io::Result<Runtime>,
    counters: [Arc<Counter>; 2],
    almanac: Arc<Almanac>,
    cache: Option<PathBuf>,
    /// The servers this computer may be running.
    nearby: Vec<(String, String)>,
    shop: Shop,
    scales: Scales,
    lectern: Lectern,
    crafting: studio::Crafting,
    floor: Floor,
    album: Album,
    seeker: find::Seeker,
    /// How often something was let go over the window.
    arrivals: u64,
    /// The script that is tried out, and on what.
    trial: Option<(String, String)>,
    /// Where to look for the library.
    place: Option<Whereabouts>,
    /// The library of 3.x, if there is one.
    older: Option<PathBuf>,
    packing: Option<Packing>,
    /// The models last asked, with their connections still open.
    models: Vec<Kept>,
    stock: Option<Stocked>,
    /// The chat on screen, and each one that something is still to come of.
    open: Vec<Open>,
    /// The id of the one on screen.
    current: Option<String>,
    /// The session on screen, and each one that something is still to come of.
    sittings: Vec<Sitting>,
    /// The id of the one on screen.
    seated: Option<String>,
    /// Somebody looks at the list of them.
    listing: bool,
    inspector: Inspector,
    /// Whoever reads the library for the speller.
    reader: Option<Reader>,
    /// What models were asked for beside replies.
    away: Vec<Away>,
    sketched: Option<Sketched>,
    /// The card somebody reads.
    studied: Option<String>,
    /// Something about a persona changed, which not everything that shows one knows of.
    recast: bool,
    /// You are called something else now.
    renamed: bool,
    /// Something isn't on the disk yet, and has to be by then.
    due: Option<Instant>,
}

impl Service {
    fn new(shared: Arc<Shared>, pictures: Arc<Pictures>, steps: Sender<Step>, folders: Folders) -> Self {
        let counters = [Encoding::Cl100k, Encoding::O200k].map(|encoding| Arc::new(Counter::new(encoding)));
        // Reading a word list or what is known about models takes longer than a prompt does, so it is
        // done before anybody asks.
        let almanac = Arc::new(Almanac::new(folders.cache.as_deref(), folders.outside.almanac));
        let warm = (Arc::clone(&almanac), Arc::clone(&counters[0]));
        let _ = std::thread::Builder::new().name("words".into()).spawn(move || {
            warm.0.get();
            warm.1.text("a");
        });
        let runtime =
            tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("replies").enable_all().build();
        if let Some(runtime) = runtime.as_ref().ok().filter(|_| folders.outside.early) {
            runtime.spawn_blocking(model::prepare);
        }
        Self {
            shared,
            steps,
            pictures,
            portraits: Arc::new(Portraits::new(folders.cache.as_ref().map(|cache| cache.join("portraits")))),
            patterns: Patterns::default(),
            ledger: Ledger::new(folders.usage),
            runtime,
            counters,
            almanac,
            cache: folders.cache,
            nearby: folders.outside.nearby,
            shop: Shop::default(),
            scales: Scales::default(),
            lectern: Lectern::default(),
            crafting: studio::Crafting::default(),
            floor: Floor::default(),
            album: Album::default(),
            seeker: find::Seeker::default(),
            arrivals: 0,
            trial: None,
            place: folders.place,
            older: folders.older,
            packing: None,
            models: Vec::new(),
            stock: None,
            open: Vec::new(),
            current: None,
            sittings: Vec::new(),
            seated: None,
            listing: false,
            inspector: Inspector::default(),
            reader: None,
            away: Vec::new(),
            sketched: None,
            studied: None,
            recast: false,
            renamed: false,
            due: None,
        }
    }

    fn run(mut self, queue: &Receiver<Step>) {
        'open: loop {
            let first = match self.due {
                Some(due) => queue.recv_timeout(due.saturating_duration_since(Instant::now())),
                None => queue.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let first = match first {
                Ok(first) => first,
                Err(RecvTimeoutError::Timeout) => {
                    self.save();
                    self.show_books();
                    self.show_studio();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let mut heard = None;
            for step in worth_doing(std::iter::once(first).chain(queue.try_iter()).collect()) {
                let new = !matches!(step, Step::More(_) | Step::Faces(_) | Step::Spelled(..));
                self.scales.stale |= new;
                self.floor.stale |= new;
                let done = match step {
                    Step::Do(number, command) => {
                        heard = Some(number);
                        self.carry_out(command)
                    }
                    Step::More(number) => {
                        self.more(number);
                        Ok(())
                    }
                    Step::Ended(number, end) => {
                        self.ended(number, end);
                        Ok(())
                    }
                    Step::Rested(number, end) => self.rested(number, end),
                    Step::Aside(number, said) => {
                        self.aside_ended(number, said);
                        Ok(())
                    }
                    Step::Faces(root) => {
                        self.meet(&root);
                        Ok(())
                    }
                    Step::Listed { connection, asked, took, found } => {
                        self.listed(&connection, asked, took, found);
                        Ok(())
                    }
                    Step::Described(root, described) => {
                        self.described(&root, described);
                        Ok(())
                    }
                    Step::Learned(result) => {
                        self.learned(result);
                        Ok(())
                    }
                    Step::Nearby(at, running) => {
                        self.found(at, running);
                        Ok(())
                    }
                    Step::Found(found) => self.found_out(found),
                    Step::Ranged(turn, ranges) => {
                        self.ranged(turn, ranges);
                        Ok(())
                    }
                    Step::Spelled(root, vocabulary) => {
                        self.spelled(&root, vocabulary);
                        Ok(())
                    }
                    Step::Quit => break 'open,
                };
                if let Err(error) = done {
                    self.refuse(&error.to_string());
                }
            }
            self.follow();
            self.weigh();
            self.show_books();
            self.show_studio();
            self.show_arena();
            self.show_memory();
            self.show_finding();
            if let Some(heard) = heard {
                self.shared.show(|view| view.heard = heard);
            }
            if self.due.is_some_and(|due| due <= Instant::now()) {
                self.save();
                self.show_books();
                self.show_studio();
            }
        }
        self.stop_packing();
        self.close();
        if let Ok(runtime) = self.runtime {
            // Nothing is being written any more, so there is nothing to wait for.
            runtime.shutdown_background();
        }
    }

    /// Says why something didn't happen.
    fn refuse(&self, why: &str) {
        self.shared.show(|view| view.problem = Some(why.into()));
    }

    fn carry_out(&mut self, command: Command) -> library::Result<()> {
        match command {
            Command::OpenLibrary(root) => self.begin_on(root)?,
            Command::CopyLibrary { from, to } => self.copy_library(&from, to)?,
            Command::ComeFromTavern(folder) => self.come_from_tavern(&folder)?,
            Command::OpenChat(id) => self.open_chat(&id)?,
            Command::GoTo(card) => self.go_to(&card)?,
            Command::NewChat(card) => self.new_chat(&card)?,
            Command::DeleteChat(id) => self.delete_chat(&id)?,
            Command::Sessions(what) => self.sit(what)?,
            Command::Session { id, work } => self.work(&id, work)?,
            Command::Studio(what) => self.craft(what)?,
            Command::Arena(what) => self.play(what)?,
            Command::Spelling(what) => self.spell(what)?,
            Command::Stats => self.open_stats(),
            Command::CloseChat => self.look_away(),
            Command::PlayAs(persona) => self.become_somebody(persona, true),
            Command::Chat { chat, act } => self.act(&chat, act)?,
            Command::Commands(edit) => {
                self.set("quickCommands", |commands| snippets::edit(commands, Of::Commands, edit));
            }
            Command::CreatorCommands(edit) => self.change_creator_commands(edit),
            Command::Guidance(new) => self.set("guidance", |guidance| new.write(guidance)),
            Command::Models(choose) => self.choose(choose),
            Command::Preset(tune) => {
                let done = self.tune(tune);
                self.show_bench();
                done?;
            }
            Command::Lore(what) => self.shelve(what)?,
            Command::Memory(open) => self.look_at_memory(open),
            Command::Find(words) => self.seeker.words = words.filter(|words| !words.is_empty()),
            Command::Recap(what) => self.retell(what),
            Command::Script(what) => self.amend(what)?,
            Command::Set { place, value } => self.put(&place, value),
            Command::Library(what) => self.care(what)?,
            Command::Offer(files) => self.offer(files),
            Command::TakeIn(files) => self.take_in_files(files),
            Command::ExportChat { chat, to } => self.export_chat(&chat, &to)?,
            Command::ImportChat { card, from } => self.import_chat(card, &from)?,
            Command::Gallery(what) => self.hang(what)?,
            Command::Characters(what) => self.arrange(what)?,
            Command::Study(card) => self.study(card),
            Command::Persona { id, what } => self.recast(&id, what)?,
            Command::Sketch(card) => self.sketch(card.as_deref())?,
            Command::Count(text) => {
                let model = self.stock.as_ref().and_then(|stock| stock.shelf.settings.pick(Job::Chat));
                let tokens = self.counter(model.as_ref().map_or("", |pick| &pick.model)).text(&text);
                self.shared.show(|view| view.counted = tokens);
            }
            Command::Connection { id, change } => self.change_connection(&id, change)?,
            Command::Inspect(look) => {
                self.inspector.look(look);
                self.show();
            }
            Command::Save => self.save(),
        }
        Ok(())
    }

    fn open_library(&mut self, root: PathBuf) -> library::Result<()> {
        self.close();
        let stock = match Stocked::new(root.clone()) {
            Err(library::Error::NoLibrary(_)) if safe::home(self.place.as_ref(), &root) => {
                library::Library::create(&root).and_then(|_| Stocked::new(root.clone()))
            }
            other => other,
        };
        let stock = match stock {
            Ok(stock) => stock,
            // It was moved there, so that is no reason to begin with another one.
            Err(library::Error::NoLibrary(_)) if !safe::home(self.place.as_ref(), &root) => {
                self.shared.show(|view| view.library = Library::Away(root));
                return Ok(());
            }
            Err(error) => {
                self.shared.show(|view| view.library = Library::Failed(error.to_string().into()));
                return Ok(());
            }
        };
        let background = Background::new(&stock.shelf.settings);
        self.stock = Some(stock);
        let desk = self.desk();
        self.shared.show(|view| {
            *view = View { library: Library::Open(root), background, desk, heard: view.heard, ..View::default() };
        });
        self.show_rules();
        self.show_safe();
        self.show_gallery(None);
        self.fetch_background();
        self.unpack_presets()?;
        if let Some(stock) = &mut self.stock {
            stock.meet_everybody(&self.portraits)?;
            self.fetch_faces();
        }
        self.show_people();
        self.recall();
        self.show_market();
        self.begin_spelling();
        Ok(())
    }

    /// Changes a setting.
    fn set(&mut self, key: &str, change: impl FnOnce(Option<&Value>) -> Value) {
        let Some(stock) = &mut self.stock else { return };
        let settings = &mut stock.shelf.settings;
        let value = change(settings.get(key));
        if settings.set(key, value) {
            stock.settled = false;
            self.later();
            self.show_desk();
        }
    }

    /// Something has changed that isn't on the disk yet.
    fn soon(&mut self) {
        self.due = Some(Instant::now());
    }

    /// The same, when whoever changed it is still typing.
    fn later(&mut self) {
        self.due.get_or_insert_with(|| Instant::now() + PAUSE);
    }

    /// Writes down whatever isn't yet.
    fn save(&mut self) {
        self.due = None;
        self.settle_typed(false);
        let Some(stock) = &mut self.stock else { return };
        if !stock.settled {
            match stock.shelf.library.save_settings(&stock.shelf.settings) {
                Ok(()) => stock.settled = true,
                Err(error) => self.shared.show(|view| view.problem = Some(error.to_string().into())),
            }
        }
        if stock.unsaved {
            let unsaved = stock.shelf.working.as_ref().map(Working::unsaved).unwrap_or_default();
            match stock.shelf.library.keep_unsaved(&unsaved) {
                Ok(()) => stock.unsaved = false,
                Err(error) => self.shared.show(|view| view.problem = Some(error.to_string().into())),
            }
        }
        if !stock.altered.is_empty() || stock.refused.is_some() {
            stock.save_personas();
            self.show_desk();
        }
        self.save_books();
        self.keep_craft();
        let Some(stock) = &mut self.stock else { return };
        let now = now();
        let tried = self.open.iter_mut().filter(|open| !open.is_saved());
        // Every one of them, whatever becomes of the others.
        if tried.map(|open| open.save(&mut stock.chats, now)).count() > 0 {
            self.show();
            self.list();
        }
    }

    /// Ends whatever is going on, and leaves nothing unwritten.
    fn close(&mut self) {
        for at in 0..self.open.len() {
            self.settle(at, End::Stopped);
            self.stop_memory(at);
        }
        self.call_everybody_off();
        self.stop_bouts(|_| true);
        self.close_sessions();
        (self.sketched, self.studied) = (None, None);
        self.save();
        self.crafting.put_away();
        self.floor.put_away();
        self.open.clear();
        self.current = None;
        self.inspector.forget(None);
        self.reader = None;
        self.close_books();
        self.stock = None;
    }
}

/// Leaves out what a later step makes pointless. Clicking down a list of chats opens the one it
/// stops at and not every one on the way, and a reply is drawn as it is now.
fn worth_doing(steps: Vec<Step>) -> Vec<Step> {
    let mut later = HashSet::new();
    let mut steps: Vec<Step> = steps
        .into_iter()
        .rev()
        .filter(|step| match step {
            Step::Do(_, Command::OpenChat(_) | Command::GoTo(_)) => later.insert(None),
            Step::More(number) => later.insert(Some(*number)),
            _ => true,
        })
        .collect();
    steps.reverse();
    steps
}

/// Milliseconds since 1970.
fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
