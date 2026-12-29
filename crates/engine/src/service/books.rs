//! What becomes of the lorebooks: making them, working on their entries, and who asks for which.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value, json};
use wackchatter_library::{self as library, Error, Job};
use wackchatter_story::js;
use wackchatter_story::lore::{Book, Entry};

use super::presets::stem;
use super::{Library, Service};
use crate::books::{Bookcase, OpenBook, Tome};

/// What can be done with the lorebooks. Each goes by its name, and an entry by its number.
#[derive(Clone, Debug, PartialEq)]
pub enum Shelve {
    /// Read them here. `None` is enough of that.
    Look(Option<Leaf>),
    /// Make an empty one, and open it. So do the next two.
    New,
    Import(PathBuf),
    /// Give one another name. Whoever asks for it asks for it by that one from then on.
    Rename {
        book: Arc<str>,
        to: String,
    },
    /// Write it to a file, as SillyTavern would.
    Export {
        book: Arc<str>,
        to: PathBuf,
    },
    /// Delete it. Nobody asks for it any more.
    Remove(Arc<str>),
    /// Put a new entry at the end of a book, and open that.
    Add(Tome),
    /// Have this in one of the fields of an entry, by the names a book's file has for them.
    Put {
        book: Tome,
        entry: u64,
        field: &'static str,
        value: Value,
    },
    Drop {
        book: Tome,
        entry: u64,
    },
    /// List a book's entries in this order.
    Arrange {
        book: Tome,
        entries: Vec<u64>,
    },
    /// Change how lore is looked for in every chat, by what the settings call it.
    Scan {
        what: &'static str,
        value: Value,
    },
}

/// Where somebody has the books open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leaf {
    /// `None` for all of them, side by side.
    pub book: Option<Tome>,
    pub entry: Option<u64>,
}

/// The lorebook in a file and what it is called, if there is one in it.
pub(super) fn read_book(path: &Path) -> library::Result<Option<(String, Book)>> {
    let text = std::fs::read_to_string(path).map_err(|error| Error::File { path: path.to_owned(), error })?;
    let holds = |json: &Value| json.get("entries").is_some_and(|all| all.is_object() || all.is_array());
    let name = stem(path);
    Ok(js::parse(&text).ok().filter(holds).map(|json| (name.clone(), Book::read(&json, &name))))
}

/// What this thread knows of whoever reads them.
#[derive(Default)]
pub(super) struct Lectern {
    leaf: Option<Leaf>,
    refused: Option<Arc<str>>,
    /// Something is another than what is shown.
    pub stale: bool,
    /// The card's own book, as it is shown.
    own: Option<Arc<Book>>,
}

impl Service {
    pub(super) fn shelve(&mut self, what: Shelve) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        self.lectern.stale = true;
        match what {
            Shelve::Look(leaf) => {
                // Something may have been put there meanwhile.
                if leaf.is_some() && self.lectern.leaf.is_none() {
                    self.count_books()?;
                }
                if leaf.is_none() {
                    self.shared.show(|view| view.books = Arc::default());
                }
                self.lectern.leaf = leaf;
            }
            Shelve::New => {
                let name = stock.shelf.library.add_lorebook("New Lorebook", &Book::new("New Lorebook"))?;
                self.take_in_book(&name)?;
            }
            Shelve::Import(path) => {
                let Some((name, book)) = read_book(&path)? else {
                    self.refuse(&format!("There is no lorebook in {}.", stem(&path)));
                    return Ok(());
                };
                let name = stock.shelf.library.add_lorebook(&name, &book)?;
                self.take_in_book(&name)?;
            }
            Shelve::Export { book, to } => {
                let Some(found) = stock.shelf.books.get(&stock.shelf.library, &book)? else { return Ok(()) };
                std::fs::write(&to, found.to_json(&book)).map_err(|error| Error::File { path: to, error })?;
            }
            Shelve::Rename { book, to } => {
                // What isn't on the disk yet goes under the old name.
                stock.shelf.books.save(&stock.shelf.library)?;
                let name = stock.shelf.library.rename_lorebook(&book, &to)?;
                if *name != *book {
                    stock.shelf.books.forget(&book);
                    self.relink(&book, Some(&name))?;
                    self.take_in_book(&name)?;
                }
            }
            Shelve::Remove(book) => {
                stock.shelf.library.remove_lorebook(&book)?;
                stock.shelf.books.forget(&book);
                self.relink(&book, None)?;
                self.lectern.leaf = self.lectern.leaf.as_ref().map(|_| Leaf::default());
                self.count_books()?;
            }
            Shelve::Add(book) => {
                let mut added = None;
                self.revise(&book, |book| {
                    let uid = book.add();
                    if let Some(entry) = book.entry_mut(uid) {
                        entry.set("content", json!("New entry."));
                    }
                    added = Some(uid);
                })?;
                if let Some(leaf) = &mut self.lectern.leaf {
                    leaf.entry = added;
                }
                self.restock();
            }
            Shelve::Put { book, entry, field, value } => self.revise(&book, |book| {
                if book.entry(entry).is_some_and(|entry| entry.get(field) != Some(&value))
                    && let Some(entry) = book.entry_mut(entry)
                {
                    entry.set(field, value);
                }
            })?,
            Shelve::Drop { book, entry } => {
                self.revise(&book, |book| _ = book.remove(entry))?;
                if let Some(leaf) = &mut self.lectern.leaf {
                    leaf.entry = leaf.entry.filter(|open| *open != entry);
                }
                self.restock();
            }
            Shelve::Arrange { book, entries } => self.revise(&book, |book| book.arrange(&entries))?,
            Shelve::Scan { what, value } => self.set("worldInfo", |settings| {
                let mut settings = settings.and_then(Value::as_object).cloned().unwrap_or_default();
                settings.insert(what.to_owned(), value);
                settings.into()
            }),
        }
        Ok(())
    }

    fn revise(&mut self, book: &Tome, change: impl FnOnce(&mut Book)) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let changed = match book {
            Tome::Shelf(book) => stock.shelf.books.change(&stock.shelf.library, book, change)?,
            Tome::Studio => self.crafting.revise(change),
            // Whoever is talked to is read there, and not worked on.
            Tome::Card => false,
        };
        if changed {
            self.later();
        }
        Ok(())
    }

    /// Looks which books there are.
    pub(super) fn count_books(&mut self) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        let names = stock.shelf.library.lorebooks()?;
        if *stock.books != *names {
            stock.books = names.into();
            self.show_desk();
        }
        Ok(())
    }

    /// Opens a book that has just come into the library, or has another name now.
    fn take_in_book(&mut self, name: &str) -> library::Result<()> {
        if let Some(leaf) = &mut self.lectern.leaf {
            *leaf = Leaf { book: Some(Tome::Shelf(name.into())), entry: None };
        }
        self.count_books()
    }

    /// Has the open chats draw on their books as they are now.
    fn restock(&mut self) {
        let Some(stock) = &self.stock else { return };
        self.open.iter_mut().for_each(|open| open.restock(&stock.shelf));
        self.show();
    }

    /// Has everybody who asked for a book ask for it by this name, or for none.
    fn relink(&mut self, from: &str, to: Option<&str>) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        let mut troubles = Vec::new();
        let linked = stock.people.iter().filter(|person| person.facts.linked.as_deref() == Some(from));
        let mut cards = false;
        for person in linked {
            cards = true;
            if let Err(error) = stock.shelf.library.link_character(&person.card, to) {
                troubles.push(format!("{} still asks for “{from}”: {error}", person.who.name));
            }
        }
        if cards {
            stock.meet_everybody(&self.portraits)?;
        }
        let personas = stock.shelf.personas.iter().filter(|persona| persona.lorebook() == Some(from));
        let personas: Vec<String> = personas.map(|persona| persona.id.clone()).collect();
        for persona in personas {
            self.rewrite(&persona, Map::from_iter([("lorebookId".to_owned(), to.into())]));
        }
        let Some(stock) = &self.stock else { return Ok(()) };
        if stock.shelf.settings.lorebooks().any(|book| book == from) {
            let mut books: Vec<&str> = Vec::new();
            for book in stock.shelf.settings.lorebooks() {
                let book = if book == from { to } else { Some(book) };
                books.extend(book.filter(|book| !books.contains(book)));
            }
            let books = json!(books);
            self.set("globalLorebooks", |_| books);
        }
        for at in 0..self.open.len() {
            self.read_again(at);
        }
        if cards {
            self.fetch_faces();
            self.show_people();
        }
        self.show();
        if !troubles.is_empty() {
            self.refuse(&troubles.join("\n"));
        }
        Ok(())
    }

    /// Writes down what was changed in the books.
    pub(super) fn save_books(&mut self) {
        let Some(stock) = &self.stock else { return };
        let refused = stock.shelf.books.save(&stock.shelf.library).err().map(|error| error.to_string().into());
        self.lectern.refused = refused;
        // What somebody else wrote to a file may be in it now.
        self.lectern.stale = true;
        self.show_books();
    }

    /// Nobody reads any more, in a library that is closed.
    pub(super) fn close_books(&mut self) {
        self.lectern = Lectern { leaf: self.lectern.leaf.take().map(|_| Leaf::default()), ..Lectern::default() };
    }

    /// Shows the books as they are now, if somebody reads them and anything is another.
    pub(super) fn show_books(&mut self) {
        let model = self.stock.as_ref().and_then(|stock| stock.shelf.settings.pick(Job::Chat));
        let counter = self.counter(model.as_ref().map_or("", |pick| &pick.model));
        let (Some(stock), Some(leaf)) = (&self.stock, &mut self.lectern.leaf) else { return };
        let current = self.current.as_ref().and_then(|id| self.open.iter().find(|open| open.chat.id == *id));
        let own = current.and_then(|open| open.own_book());
        let same = match (&own, &self.lectern.own) {
            (Some((_, new)), Some(old)) => Arc::ptr_eq(new, old),
            (None, None) => true,
            _ => false,
        };
        if same && !std::mem::take(&mut self.lectern.stale) {
            return;
        }
        self.lectern.own = own.as_ref().map(|(_, book)| Arc::clone(book));

        let (books, library) = (&stock.shelf.books, &stock.shelf.library);
        // One that can't be read says so when it is opened.
        let count = |name: &String| books.get(library, name).ok().flatten().map(|book| book.len());
        let all = stock.books.iter().map(|name| (name.as_str().into(), count(name))).collect();
        let mut trouble = None;
        let read = leaf.book.as_ref().and_then(|tome| match tome {
            Tome::Card => own,
            Tome::Studio => self.crafting.book(),
            Tome::Shelf(name) => match books.get(library, name) {
                Ok(book) => Some((Arc::clone(name), book?)),
                Err(error) => {
                    trouble = Some(error.to_string());
                    None
                }
            },
        });
        let open = read.zip(leaf.book.clone()).map(|((name, book), tome)| {
            leaf.entry = leaf.entry.filter(|uid| book.entry(*uid).is_some());
            let entries: Arc<[Arc<Entry>]> = book.entries().into_iter().cloned().collect();
            let text = leaf.entry.and_then(|uid| book.entry(uid)).map_or("", |entry| entry.text("content"));
            Arc::new(OpenBook { tome, name, entries, entry: leaf.entry, tokens: counter.text(text) })
        });
        if open.is_none() {
            // Whoever the chat is with now has none, or it was deleted.
            *leaf = Leaf::default();
        }
        let case =
            Bookcase { books: all, open, scan: stock.shelf.settings.lore(), refused: self.lectern.refused.clone() };
        self.shared.show(|view| {
            if matches!(view.library, Library::Open(_)) {
                view.books = Arc::new(case);
            }
        });
        if let Some(trouble) = trouble {
            self.refuse(&trouble);
        }
    }
}
