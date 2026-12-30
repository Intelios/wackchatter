//! What the speller has to know of a library, which is worked out on a thread of its own ([`crate::vocabulary`]), and
//! what somebody tells it themselves.

use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use wackchatter_library::{self as library, Library, Spelling};

use super::{Service, Step};
use crate::vocabulary::{Read, Vocabulary};

/// What somebody tells the speller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spell {
    /// This is a word.
    Add(String),
    /// It isn't one of theirs after all.
    Remove(String),
    /// The word in the middle is right between these two. Either may be nothing.
    Leave([String; 3]),
    /// They typed this and meant that.
    Meant { typed: String, meant: String },
    /// Forget everything but the words that were added.
    Forget,
}

/// Something new for the thread that reads.
enum News {
    Told(Spelling),
    Said { text: String, yours: bool },
    Names(Vec<String>),
}

/// So many replies may go by before the speller hears what it could have marked wrongly in them.
const PATIENCE: u32 = 20;

/// The thread that reads. Dropping it stops it, and then it has none of the library's files open any more: a library
/// that is in use can't go anywhere.
pub(super) struct Reader {
    news: Sender<News>,
    stop: Arc<AtomicBool>,
    /// Whoever has this may have files open.
    files: Arc<Mutex<()>>,
    /// Everybody it was told of.
    names: Vec<String>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        drop(self.files.lock());
    }
}

impl Reader {
    fn new(library: Library, spelling: Spelling, steps: Sender<Step>) -> Self {
        let (news, queue) = channel();
        let (stop, files) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(())));
        let (stops, open) = (Arc::clone(&stop), Arc::clone(&files));
        let read = move || {
            let mut read = Read::default();
            {
                let _open = open.lock();
                read.library(&library, &stops);
            }
            listen(read, spelling, &queue, |vocabulary| {
                if !stops.load(Ordering::SeqCst) {
                    let _ = steps.send(Step::Spelled(library.root().to_owned(), Arc::new(vocabulary)));
                }
            });
        };
        let _ = std::thread::Builder::new().name("spelling".into()).spawn(read);
        Self { news, stop, files, names: Vec::new() }
    }

    fn hears(&self, news: News) {
        // Without a thread nobody hears it, and then nothing is marked either.
        let _ = self.news.send(news);
    }
}

/// Goes on from what was read with whatever is new, until there is nobody left to tell it.
fn listen(mut read: Read, mut spelling: Spelling, queue: &Receiver<News>, tell: impl Fn(Vocabulary)) {
    let mut own = read.own();
    tell(Vocabulary::new(own.clone(), &spelling));
    let mut unheard = 0;
    while let Ok(first) = queue.recv() {
        let (mut told, mut new) = (false, false);
        for news in std::iter::once(first).chain(queue.try_iter()) {
            match news {
                News::Told(what) => (spelling, told) = (what, true),
                News::Names(names) => new |= read.names(names.iter().map(String::as_str)),
                News::Said { text, yours } => {
                    new |= read.said(&text, yours);
                    unheard += 1;
                }
            }
        }
        new |= unheard >= PATIENCE;
        if new {
            (own, unheard) = (read.own(), 0);
        }
        if new || told {
            tell(Vocabulary::new(own.clone(), &spelling));
        }
    }
}

impl Service {
    /// Has everything read that the speller goes by, if anybody wants to know what is misspelled.
    pub(super) fn begin_spelling(&mut self) {
        self.reader = None;
        let Some(stock) = &self.stock else { return };
        if !stock.shelf.settings.spells() {
            return;
        }
        // Without what somebody told it, it still knows everything else.
        let spelling = stock.shelf.library.spelling().unwrap_or_default();
        self.reader = Some(Reader::new(stock.shelf.library.clone(), spelling, self.steps.clone()));
        self.name_everybody();
    }

    /// Whether words are to be marked was changed.
    pub(super) fn change_spelling(&mut self) {
        let wanted = self.stock.as_ref().is_some_and(|stock| stock.shelf.settings.spells());
        if wanted != self.reader.is_some() {
            self.begin_spelling();
            self.shared.show(|view| view.vocabulary = None);
        }
    }

    pub(super) fn spelled(&self, root: &Path, vocabulary: Arc<Vocabulary>) {
        // Another library may have been opened meanwhile, or nobody wants to know any more.
        let wanted =
            self.reader.is_some() && self.stock.as_ref().is_some_and(|stock| stock.shelf.library.root() == root);
        if wanted {
            self.shared.show(|view| view.vocabulary = Some(vocabulary));
        }
    }

    /// Something was said in a chat.
    pub(super) fn overhear(&self, text: &str, yours: bool) {
        if let Some(reader) = self.reader.as_ref().filter(|_| !text.is_empty()) {
            reader.hears(News::Said { text: text.to_owned(), yours });
        }
    }

    /// Tells the speller what everybody is called, whenever that isn't what it was.
    pub(super) fn name_everybody(&mut self) {
        let (Some(reader), Some(stock)) = (&mut self.reader, &self.stock) else { return };
        let people = stock.people.iter().map(|person| person.who.name.clone());
        let names: Vec<String> =
            people.chain(stock.shelf.personas.iter().map(|persona| persona.name.clone())).collect();
        if names != reader.names {
            reader.names.clone_from(&names);
            reader.hears(News::Names(names));
        }
    }

    pub(super) fn spell(&mut self, what: Spell) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let library = &stock.shelf.library;
        // It is read again each time: hardly anybody does this twice in a minute. A damaged one isn't written over.
        let mut spelling = library.spelling()?;
        let changed = match &what {
            Spell::Add(word) => spelling.add(word),
            Spell::Remove(word) => spelling.remove(word),
            Spell::Leave([before, word, after]) => spelling.leave([before, word, after]),
            Spell::Meant { typed, meant } => {
                spelling.note(typed, meant);
                true
            }
            Spell::Forget => spelling.forget(),
        };
        if changed {
            library.save_spelling(&spelling)?;
            if let Some(reader) = &self.reader {
                reader.hears(News::Told(spelling));
            }
        }
        Ok(())
    }
}
