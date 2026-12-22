//! The thread everything is done on, and what it shares with the window.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use wackchatter_library::{self as library, ChatSummary, Chats, Persona, Settings};
use wackchatter_story::regex::{Patterns, Script};

use crate::portrait::Portraits;
use crate::transcript::{Open, Shelf, Transcript};

/// Something the window wants done.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Open the library in this folder, and the chat last used in it.
    OpenLibrary(PathBuf),
    /// Copy a 3.x library, then open the copy.
    CopyLibrary {
        from: PathBuf,
        to: PathBuf,
    },
    OpenChat(String),
    /// Show another of a message's takes.
    Swipe {
        message: Arc<str>,
        to: usize,
    },
}

/// Everything there is to draw. Cheap to clone, and never changed once it is out.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub library: Library,
    /// Every chat, the last one used first.
    pub chats: Arc<[ChatLine]>,
    pub chat: Option<Arc<Transcript>>,
    pub background: Background,
    /// Why the last thing asked for didn't happen, in words for the person who asked.
    pub problem: Option<Arc<str>>,
}

/// Where the library has got to.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Library {
    #[default]
    Opening,
    /// There is none yet. `from_3x` is one that could be copied.
    Missing {
        root: PathBuf,
        from_3x: Option<PathBuf>,
    },
    /// How far a copy is, from 0 to 1.
    Copying(f32),
    Open(PathBuf),
    Failed(Arc<str>),
}

/// A chat in a list.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatLine {
    pub chat: ChatSummary,
    /// The character's name.
    pub name: Arc<str>,
}

/// What is behind everything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Background {
    pub picture: Picture,
    /// In points.
    pub blur: f32,
    /// How dark it is held, 0 to 1.
    pub dim: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Picture {
    #[default]
    None,
    /// One that comes with the app, by its id.
    BuiltIn(Arc<str>),
    File(Arc<std::path::Path>),
}

/// The service. Dropping it finishes what it was doing and stops it.
pub struct Engine {
    commands: Option<Sender<Command>>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

struct Shared {
    /// The newest view and its number.
    view: Mutex<(u64, View)>,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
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
    /// `cache` is a folder for things that can be worked out again.
    pub fn start(cache: Option<PathBuf>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared { view: Mutex::default(), wake: Box::new(wake) });
        let (commands, queue) = channel();
        let service = Service::new(Arc::clone(&shared), cache);
        let thread = std::thread::Builder::new().name("engine".into()).spawn(move || service.run(&queue));
        Self { commands: Some(commands), shared, thread: thread.ok() }
    }

    pub fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            // It only fails once the thread is gone, and then there is nobody left to tell.
            let _ = commands.send(command);
        }
    }

    /// The newest view, unless it is the one numbered `seen`.
    pub fn newer(&self, seen: u64) -> Option<(u64, View)> {
        let view = self.shared.view.lock().unwrap_or_else(PoisonError::into_inner);
        (view.0 != seen).then(|| view.clone())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.commands = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Service {
    shared: Arc<Shared>,
    portraits: Portraits,
    patterns: Patterns,
    shelf: Option<Stocked>,
    chat: Option<Open>,
}

/// An open library, with the parts every chat needs read once.
struct Stocked {
    library: library::Library,
    chats: Chats,
    settings: Settings,
    personas: Vec<Persona>,
    scripts: Vec<Script>,
}

impl Stocked {
    fn new(root: PathBuf) -> library::Result<Self> {
        let library = library::Library::open(root)?;
        let settings = library.settings()?;
        Ok(Self {
            chats: library.chats()?,
            personas: library.personas()?,
            scripts: settings.regex_scripts(),
            settings,
            library,
        })
    }

    fn shelf(&self) -> Shelf<'_> {
        Shelf { library: &self.library, settings: &self.settings, personas: &self.personas, scripts: &self.scripts }
    }

    fn background(&self) -> Background {
        let picture = match self.settings.background().and_then(|value| value.split_once(':')) {
            Some(("builtin", id)) => Picture::BuiltIn(id.into()),
            Some(("user", name)) => {
                self.library.background(name).map_or(Picture::None, |path| Picture::File(path.into()))
            }
            _ => Picture::None,
        };
        Background { picture, blur: self.settings.background_blur() as f32, dim: self.settings.background_dim() as f32 }
    }

    /// The chat list, with everybody's name off their card.
    fn lines(&self) -> library::Result<Arc<[ChatLine]>> {
        let mut names = std::collections::HashMap::new();
        let files = self.library.character_files()?;
        let workers = std::thread::available_parallelism().map_or(4, usize::from);
        std::thread::scope(|threads| {
            let reading: Vec<_> = files
                .chunks(files.len().div_ceil(workers).max(1))
                .map(|files| {
                    threads.spawn(|| {
                        let read = files.iter().filter_map(|file| file.clone().read().ok());
                        read.map(|character| (character.file.avatar.clone(), Arc::from(character.name())))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for thread in reading {
                names.extend(thread.join().unwrap_or_default());
            }
        });
        let line = |chat: ChatSummary| {
            let file = chat.character.rsplit_once('.').map_or(chat.character.as_str(), |(stem, _)| stem);
            ChatLine { name: names.get(&chat.character).cloned().unwrap_or_else(|| file.into()), chat }
        };
        Ok(self.chats.list()?.into_iter().map(line).collect())
    }
}

impl Service {
    fn new(shared: Arc<Shared>, cache: Option<PathBuf>) -> Self {
        Self {
            shared,
            portraits: Portraits::new(cache.map(|cache| cache.join("portraits"))),
            patterns: Patterns::default(),
            shelf: None,
            chat: None,
        }
    }

    fn run(mut self, queue: &Receiver<Command>) {
        while let Ok(first) = queue.recv() {
            let mut waiting: Vec<Command> = std::iter::once(first).chain(queue.try_iter()).collect();
            // Clicking down a list of chats opens the one it stops at, not every one on the way.
            let last = waiting.iter().rposition(|command| matches!(command, Command::OpenChat(_)));
            let mut at = 0;
            waiting.retain(|command| {
                at += 1;
                !matches!(command, Command::OpenChat(_)) || Some(at - 1) == last
            });
            for command in waiting {
                if let Err(error) = self.carry_out(command) {
                    self.shared.show(|view| view.problem = Some(error.to_string().into()));
                }
            }
        }
    }

    fn carry_out(&mut self, command: Command) -> library::Result<()> {
        match command {
            Command::OpenLibrary(root) => self.open(root),
            Command::CopyLibrary { from, to } => {
                self.shared.show(|view| (view.library, view.problem) = (Library::Copying(0.0), None));
                let shared = Arc::clone(&self.shared);
                let mut shown = 0.0;
                let copied = library::copy(&from, &to, |done| {
                    // Often enough to look smooth.
                    if done - shown >= 0.01 {
                        shown = done;
                        shared.show(|view| view.library = Library::Copying(done));
                    }
                });
                match copied {
                    Ok(_) => self.open(to),
                    Err(error) => {
                        self.shared.show(|view| view.library = Library::Missing { root: to, from_3x: Some(from) });
                        Err(error)
                    }
                }
            }
            Command::OpenChat(id) => self.open_chat(&id),
            Command::Swipe { message, to } => {
                if let (Some(shelf), Some(chat)) = (&self.shelf, &mut self.chat) {
                    chat.swipe(&message, to, &shelf.scripts, &mut self.patterns);
                    let transcript = Arc::new(chat.transcript());
                    self.shared.show(|view| view.chat = Some(transcript));
                }
                Ok(())
            }
        }
    }

    fn open(&mut self, root: PathBuf) -> library::Result<()> {
        let shelf = match Stocked::new(root.clone()) {
            Ok(shelf) => shelf,
            Err(library::Error::NoLibrary(_)) => {
                let from_3x = library::Library::from_3x();
                self.shared.show(|view| view.library = Library::Missing { root, from_3x });
                return Ok(());
            }
            Err(error) => {
                self.shared.show(|view| view.library = Library::Failed(error.to_string().into()));
                return Ok(());
            }
        };
        let background = shelf.background();
        self.shelf = Some(shelf);
        self.chat = None;
        self.shared.show(|view| {
            *view = View { library: Library::Open(root), background, ..View::default() };
        });
        let Some(shelf) = &self.shelf else { return Ok(()) };
        // The chat first: its words are what everybody is waiting for, and the list can follow.
        if let Some(last) = shelf.chats.list()?.first().map(|chat| chat.id.clone()) {
            self.open_chat(&last)?;
        }
        if let Some(shelf) = &self.shelf {
            let chats = shelf.lines()?;
            self.shared.show(|view| view.chats = chats);
        }
        Ok(())
    }

    fn open_chat(&mut self, id: &str) -> library::Result<()> {
        let Some(shelf) = &self.shelf else { return Ok(()) };
        let Some(chat) = shelf.chats.get(id)? else { return Ok(()) };
        let open = Open::new(chat, &shelf.shelf(), &mut self.portraits, &mut self.patterns);
        let transcript = Arc::new(open.transcript());
        self.chat = Some(open);
        self.shared.show(|view| (view.chat, view.problem) = (Some(transcript), None));
        Ok(())
    }
}
