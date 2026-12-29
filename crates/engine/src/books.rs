//! The lorebooks that somebody reads or works on, and every one a chat draws on.
//!
//! What is changed in one counts at once, in every chat, and is written down a moment later. If
//! something else wrote to the file meanwhile, both are in it then.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use wackchatter_library::{Library, Result};
use wackchatter_story::lore::{Book, Entry, Owner, Settings};

use crate::kept::Stamp;

/// The lorebooks, as far as somebody looks at them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bookcase {
    /// What every book is called, in the order to list them in, and how many entries it has. One that
    /// can't be read has none to count.
    pub books: Arc<[(Arc<str>, Option<usize>)]>,
    pub open: Option<Arc<OpenBook>>,
    /// How lore is looked for, in every chat.
    pub scan: Settings,
    /// Why something isn't on the disk. It is kept until it is.
    pub refused: Option<Arc<str>>,
}

/// A book by where it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tome {
    /// In the card of whoever the chat on screen is with.
    Card,
    /// In the card that somebody works on in the Studio.
    Studio,
    /// In a file of its own, by its name.
    Shelf(Arc<str>),
}

impl Tome {
    /// Whether this is the book an entry came from.
    pub fn holds(&self, owner: Owner, book: &str) -> bool {
        match self {
            Self::Card => owner == Owner::Card,
            Self::Studio => false,
            Self::Shelf(name) => owner != Owner::Card && **name == *book,
        }
    }
}

/// A book somebody reads.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenBook {
    pub tome: Tome,
    pub name: Arc<str>,
    /// In the order they are listed in.
    pub entries: Arc<[Arc<Entry>]>,
    /// The number of the one that is open.
    pub entry: Option<u64>,
    /// How many tokens its text has.
    pub tokens: usize,
}

impl OpenBook {
    pub fn entry(&self, uid: u64) -> Option<&Arc<Entry>> {
        self.entries.iter().find(|entry| entry.uid() == uid)
    }
}

/// A book a chat draws on.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub owner: Owner,
    pub name: Arc<str>,
    pub entries: usize,
}

/// Every book that was read, for as long as its file stays the same.
#[derive(Default)]
pub(crate) struct Books(RefCell<HashMap<String, Volume>>);

struct Volume {
    at: Option<Stamp>,
    /// What its file said when it was last read or written, and the book that is.
    text: String,
    saved: Arc<Book>,
    now: Arc<Book>,
}

impl Volume {
    fn is_saved(&self) -> bool {
        Arc::ptr_eq(&self.saved, &self.now)
    }
}

impl Books {
    /// A book as it stands, whether that is on the disk yet or not.
    pub fn get(&self, library: &Library, id: &str) -> Result<Option<Arc<Book>>> {
        let at = library.lorebook_path(id).and_then(|path| Stamp::of(&path));
        let mut all = self.0.borrow_mut();
        let same = |volume: &&Volume| !volume.is_saved() || at.is_some() && volume.at == at;
        if let Some(volume) = all.get(id).filter(same) {
            return Ok(Some(Arc::clone(&volume.now)));
        }
        all.remove(id);
        let Some((book, text)) = library.lorebook(id)? else { return Ok(None) };
        let book = Arc::new(book);
        all.insert(id.to_owned(), Volume { at, text, saved: Arc::clone(&book), now: Arc::clone(&book) });
        Ok(Some(book))
    }

    /// Changes a book, and says whether it is another one now.
    pub fn change(&self, library: &Library, id: &str, change: impl FnOnce(&mut Book)) -> Result<bool> {
        let Some(book) = self.get(library, id)? else { return Ok(false) };
        let mut new = Book::clone(&book);
        change(&mut new);
        if new == *book {
            return Ok(false);
        }
        if let Some(volume) = self.0.borrow_mut().get_mut(id) {
            volume.now = Arc::new(new);
        }
        Ok(true)
    }

    /// Writes down whatever isn't yet. What can't be written is kept for the next time.
    pub fn save(&self, library: &Library) -> Result<()> {
        let mut all = self.0.borrow_mut();
        let unsaved = all.iter_mut().filter(|(_, volume)| !volume.is_saved());
        // Every one of them, whatever becomes of the others.
        unsaved.map(|(id, volume)| volume.save(library, id)).fold(Ok(()), Result::and)
    }

    /// Reads a book anew the next time, whatever isn't on the disk of it.
    pub fn forget(&self, id: &str) {
        self.0.borrow_mut().remove(id);
    }
}

impl Volume {
    fn save(&mut self, library: &Library, id: &str) -> Result<()> {
        let text = match library.save_lorebook(id, &self.now, &self.text)? {
            Some(text) => text,
            None => {
                // Somebody else wrote to it.
                if let Some((theirs, text)) = library.lorebook(id)? {
                    self.now = Arc::new(self.now.on_top_of(&self.saved, &theirs));
                    (self.saved, self.text) = (Arc::new(theirs), text);
                }
                match library.save_lorebook(id, &self.now, &self.text)? {
                    Some(text) => text,
                    // They are quicker than this. The next save tries again.
                    None => return Ok(()),
                }
            }
        };
        self.at = library.lorebook_path(id).and_then(|path| Stamp::of(&path));
        (self.text, self.saved) = (text, Arc::clone(&self.now));
        Ok(())
    }
}
