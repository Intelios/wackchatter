//! Backing up, the bin, and where the library is.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use wackchatter_library::{self as library, Binned, Kept, Spot, Verdict, Whereabouts};
use wackchatter_story::chat::Chat;
use wackchatter_story::js;

use super::{Library, Service, Shared, Step, now};
use crate::memory;
use crate::safe::{Care, Safe};
use crate::stats;

/// The backup that is being made.
pub(super) struct Packing {
    /// Nobody wants it any more.
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// What was found out on another thread.
pub(super) enum Found {
    /// How large a library is, and its bin.
    Size(PathBuf, Option<(u64, usize)>, Vec<Binned>),
    Verdict(String, Verdict),
    /// How many characters and chats are in the library of 3.x.
    Older(PathBuf, (usize, usize)),
    /// A backup is done, or why it isn't.
    BackedUp(library::Result<()>),
    /// Nobody here knows what to do with a link to TokenTrail.
    NoTokenTrail,
}

impl Service {
    pub(super) fn care(&mut self, what: Care) -> library::Result<()> {
        match what {
            Care::Look => self.survey(),
            Care::BackUp { to, keys } => self.back_up(to, keys),
            Care::Restore(id) => self.restore(&id)?,
            Care::Discard(which) => {
                let Some(library) = self.library() else { return Ok(()) };
                let all = match which {
                    Some(id) => vec![id],
                    None => library.bin()?.into_iter().map(|chat| chat.id).collect(),
                };
                let thrown = all.iter().try_for_each(|id| library.throw_out(id));
                self.survey();
                thrown?;
            }
            Care::Consider(typed) => self.consider(typed),
            Care::Settle(root) => self.settle_in(&root)?,
            Care::GoHome => {
                if let Some(place) = self.place.clone() {
                    place.choose(place.usual())?;
                    self.open_library(place.usual().to_owned())?;
                }
            }
            Care::Renew => self.renew()?,
        }
        Ok(())
    }

    fn library(&self) -> Option<library::Library> {
        self.stock.as_ref().map(|stock| stock.shelf.library.clone())
    }

    fn change_safe(&self, change: impl FnOnce(&mut Safe)) {
        self.shared.show(|view| change(Arc::make_mut(&mut view.safe)));
    }

    /// Shows where the library is that has just been opened.
    pub(super) fn show_safe(&self) {
        let Some(library) = self.library() else { return };
        let root = library.root();
        let safe = Safe {
            usual: self.place.as_ref().filter(|place| place.can_move()).map(|place| place.usual().to_owned()),
            warnings: library::warnings(root).into(),
            origin: library.origin(),
            goes_by: library.identity(),
            root: root.to_owned(),
            ..Safe::default()
        };
        self.shared.show(|view| view.safe = Arc::new(safe));
    }

    /// Measures the library and reads the bin, elsewhere: it is a look at every file there is.
    pub(super) fn survey(&self) {
        let (Some(library), steps) = (self.library(), self.steps.clone()) else { return };
        let look = move || {
            // The bin is what somebody waits for.
            let bin = library.bin().unwrap_or_default();
            let size = library.size().ok();
            let _ = steps.send(Step::Found(Found::Size(library.root().to_owned(), size, bin)));
        };
        let _ = std::thread::Builder::new().name("survey".into()).spawn(look);
    }

    /// Asks for TokenTrail elsewhere: it can take a while to start.
    pub(super) fn open_stats(&self) {
        let (Some(stock), steps) = (&self.stock, self.steps.clone()) else { return };
        let character = self.shared.look(|view| view.chat.as_ref().map(|chat| chat.card.to_string()));
        let link = stats::link(&stock.identity, character.as_deref());
        let ask = move || {
            if !stats::open(&link) {
                let _ = steps.send(Step::Found(Found::NoTokenTrail));
            }
        };
        let _ = std::thread::Builder::new().name("stats".into()).spawn(ask);
    }

    /// The bin has something new in it. Whoever has seen it wants to see that.
    pub(super) fn binned(&self) {
        if self.shared.look(|view| view.safe.bin.is_some()) {
            self.survey();
        }
    }

    pub(super) fn found_out(&mut self, found: Found) -> library::Result<()> {
        match found {
            Found::Size(root, size, bin) => self.change_safe(|safe| {
                // Another library may have been opened meanwhile.
                if safe.root == root {
                    (safe.size, safe.bin) = (size, Some(bin.into()));
                }
            }),
            Found::Verdict(typed, verdict) => {
                self.change_safe(|safe| safe.verdict = Some(Arc::new((typed, verdict))));
            }
            Found::Older(root, holds) => self.counted(&root, holds),
            Found::NoTokenTrail => self.refuse(
                "TokenTrail isn’t on this Mac, or is too old to know WackChatter. It is at github.com/Intelios/TokenTrail.",
            ),
            Found::BackedUp(result) => {
                self.packing = None;
                self.change_safe(|safe| safe.backing_up = None);
                match result {
                    Err(library::Error::Stopped) => {}
                    result => {
                        result?;
                        self.set("lastBackupAt", |_| js::date(now()).into());
                    }
                }
            }
        }
        Ok(())
    }

    fn back_up(&mut self, to: PathBuf, keys: bool) {
        // What is being worked on goes in as well.
        self.save();
        let Some(library) = self.library().filter(|_| self.packing.is_none()) else { return };
        self.change_safe(|safe| safe.backing_up = Some(0.0));
        let (shared, steps, stop) = (Arc::clone(&self.shared), self.steps.clone(), Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop);
        let pack = move || {
            let mut shown = 0.0;
            let done = library.back_up(&to, keys, env!("CARGO_PKG_VERSION"), |done| {
                if done - shown >= 0.01 {
                    shown = done;
                    shared.show(|view| Arc::make_mut(&mut view.safe).backing_up = Some(done));
                }
                !stopped.load(Ordering::Relaxed)
            });
            let _ = steps.send(Step::Found(Found::BackedUp(done)));
        };
        match std::thread::Builder::new().name("backup".into()).spawn(pack) {
            Ok(thread) => self.packing = Some(Packing { stop, thread }),
            Err(error) => {
                self.change_safe(|safe| safe.backing_up = None);
                self.refuse(&error.to_string());
            }
        }
    }

    /// Leaves nothing half made behind.
    pub(super) fn stop_packing(&mut self) {
        if let Some(Packing { stop, thread }) = self.packing.take() {
            stop.store(true, Ordering::Relaxed);
            let _ = thread.join();
        }
    }

    fn restore(&mut self, id: &str) -> library::Result<()> {
        let Some(library) = self.library() else { return Ok(()) };
        let Some(chat) = library.binned(id)? else {
            self.survey();
            return Ok(());
        };
        if library.character(&chat.character)?.is_none() {
            self.refuse(&format!(
                "{} isn't in your library any more. Import the character, then restore.",
                chat.character
            ));
            return Ok(());
        }
        self.take_in(chat)?;
        // It is a chat again, so nobody finds it in the bin a second time.
        library.throw_out(id)?;
        self.binned();
        Ok(())
    }

    /// Puts a chat from a file into the library as one of its own, and opens it.
    fn take_in(&mut self, mut chat: Chat) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let settings = &stock.shelf.settings;
        let known = |id: &&str| stock.shelf.personas.iter().any(|persona| persona.id == *id);
        let memory = memory::Kind::starts(settings).word();
        chat.arrive(now(), memory, settings.persona().filter(known));
        self.add(chat)
    }

    /// Reads a chat somebody exported, as one with this character.
    pub(super) fn import_chat(&mut self, card: String, from: &Path) -> library::Result<()> {
        let chat = library::read_chat(from)?;
        self.take_in(Chat { character: card, ..chat })
    }

    pub(super) fn export_chat(&mut self, id: &str, to: &Path) -> library::Result<()> {
        let open = self.open.iter().find(|open| open.chat.id == id).map(|open| open.chat.clone());
        let Some(stock) = &self.stock else { return Ok(()) };
        match open.map_or_else(|| stock.chats.get(id), |chat| Ok(Some(chat)))? {
            Some(chat) => library::write_chat(to, &chat),
            None => Ok(()),
        }
    }

    fn consider(&self, typed: String) {
        if typed.trim().is_empty() {
            self.change_safe(|safe| safe.verdict = None);
            return;
        }
        let (Some(library), steps) = (self.library(), self.steps.clone()) else { return };
        // A folder can be on a disk that takes its time to answer.
        let look = move || {
            let verdict = library::inspect(&typed, library.root());
            let _ = steps.send(Step::Found(Found::Verdict(typed, verdict)));
        };
        let _ = std::thread::Builder::new().name("folder".into()).spawn(look);
    }

    /// Whether the library can be closed without anybody losing something. Says why it can't.
    fn may_close(&self) -> bool {
        let why = if self.packing.is_some() {
            "A backup is being made. Wait for it to finish."
        } else if self.open.iter().any(|open| open.reply.is_some() || open.run.is_some()) || !self.away.is_empty() {
            "Something is still being written. Wait for it, or stop it."
        } else {
            return true;
        };
        self.refuse(why);
        false
    }

    fn settle_in(&mut self, there: &Path) -> library::Result<()> {
        let (Some(library), Some(place)) = (self.library(), self.place.clone()) else { return Ok(()) };
        if !place.can_move() || !self.may_close() {
            return Ok(());
        }
        // It is looked at again: a lot can have happened since somebody last did.
        let verdict = library::inspect(&there.to_string_lossy(), library.root());
        let there = verdict.path;
        match verdict.spot {
            Spot::Same => {}
            Spot::No(why) => self.refuse(&why),
            Spot::Library(_) => {
                place.choose(&there)?;
                self.open_library(there)?;
            }
            Spot::Free { .. } => {
                let (root, chat) = (library.root().to_owned(), self.current.clone());
                self.close();
                let shows = shows(&self.shared);
                let moved = library::relocate(&root, &there, |there| place.choose(there), shows);
                // Wherever it is now.
                self.open_library(if moved.is_ok() { there } else { root })?;
                if let Some(chat) = chat {
                    self.open_chat(&chat)?;
                }
                let moved = moved?;
                let left = moved.left.map(|left| format!("Your old folder is still at {}.", left.display()));
                let told: Vec<_> = ["Moved.".to_owned()].into_iter().chain(left).chain(moved.warnings).collect();
                self.change_safe(|safe| safe.told = Some(told.join(" ").into()));
                self.survey();
            }
        }
        Ok(())
    }

    /// Opens a library, with whatever was written in 3.x since it was copied from there. Nobody has to know
    /// that theirs is a copy, or to ask for the rest of it.
    pub(super) fn begin_on(&mut self, root: PathBuf) -> library::Result<()> {
        // Whoever names one themselves is trying something out, and has it as it is.
        let theirs = self.place.as_ref().is_some_and(Whereabouts::can_move);
        let behind = library::Library::open(&root).ok().filter(|_| theirs).and_then(|library| library.behind());
        let Some(from) = behind else { return self.open_library(root) };
        self.close();
        let renewed = library::renew(&from, &root, shows(&self.shared));
        self.open_library(root)?;
        let (_, kept) = renewed?;
        self.change_safe(|safe| safe.fetched = kept.fetched);
        // Or there would be one more of them after every start.
        if !kept.tidy()? {
            self.change_safe(|safe| safe.told = Some(brought(&kept).into()));
        }
        Ok(())
    }

    fn renew(&mut self) -> library::Result<()> {
        let Some(library) = self.library() else { return Ok(()) };
        let Some((from, _)) = library.origin().filter(|_| self.may_close()) else { return Ok(()) };
        let (root, chat) = (library.root().to_owned(), self.current.clone());
        self.close();
        let renewed = library::renew(&from, &root, shows(&self.shared));
        self.open_library(root)?;
        if let Some(chat) = chat {
            self.open_chat(&chat)?;
        }
        let (_, kept) = renewed?;
        self.change_safe(|safe| safe.told = Some(brought(&kept).into()));
        self.survey();
        Ok(())
    }
}

/// Shows how far something is that nobody can do anything beside.
pub(super) fn shows(shared: &Arc<Shared>) -> impl FnMut(f32) + use<> {
    shared.show(|view| (view.library, view.problem) = (Library::Copying(0.0), None));
    let (shared, mut shown) = (Arc::clone(shared), 0.0);
    move |done| {
        // Often enough to look smooth.
        if done - shown >= 0.01 {
            shown = done;
            shared.show(|view| view.library = Library::Copying(done));
        }
    }
}

/// What was kept when the copy was made again.
fn brought(kept: &Kept) -> String {
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let mut told = "Up to date with WackChatter 3.".to_owned();
    let mine = [(kept.chats, "chat"), (kept.files, "file")];
    let mine: Vec<_> = mine.into_iter().filter(|(n, _)| *n > 0).map(|(n, what)| count(n, what)).collect();
    if !mine.is_empty() {
        told += &format!(" Kept {} you worked on here.", mine.join(" and "));
    }
    let twice = kept.twice + kept.files_twice;
    if twice > 0 {
        let changed = if twice == 1 { "One had changed" } else { &format!("{twice} had changed") };
        told += &format!(" {changed} in both, so both are there: yours say “from WackChatter 4”.");
    }
    told + &format!(" The library from before is at {}.", kept.before.display())
}

/// Where a service looks for its library, for whoever starts one.
pub(super) fn home(place: Option<&Whereabouts>, root: &Path) -> bool {
    place.is_none_or(|place| !place.can_move() || root == place.usual())
}
