//! A library nobody is in yet, and everything that can come along into it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use wackchatter_library::{self as library, Parcel, Tavern};

use super::books::read_book;
use super::characters::called;
use super::presets::read_preset;
use super::safe::{Found, shows};
use super::{Beginning, Library, Older, Service, Step};

impl Service {
    /// Sees whether anybody is in the library by now. While nobody is, somebody has just begun, and
    /// wants to know what could come along.
    pub(super) fn see_who_is_here(&self) {
        let (nobody, known) =
            self.shared.look(|view| (view.people.is_empty() && view.chats.is_empty(), view.beginning.is_some()));
        if nobody == known {
            return;
        }
        // Over a library somebody has used, nothing is ever copied.
        let fresh = || self.stock.as_ref().is_some_and(|stock| stock.shelf.library.is_fresh().unwrap_or_default());
        let older = self.older.clone().filter(|_| nobody && fresh());
        if let Some(root) = older.clone() {
            // Its chats are read from a copy of their file, and that can be a large one.
            let steps = self.steps.clone();
            let count = move || {
                if let Ok(holds) = library::count(&root) {
                    let _ = steps.send(Step::Found(Found::Older(root, holds)));
                }
            };
            let _ = std::thread::Builder::new().name("older".into()).spawn(count);
        }
        let from_3x = older.map(|root| Older { root, holds: None });
        self.shared.show(|view| view.beginning = nobody.then(|| Arc::new(Beginning { from_3x })));
    }

    pub(super) fn counted(&self, root: &Path, holds: (usize, usize)) {
        self.shared.show(|view| {
            let older = view.beginning.as_mut().and_then(|beginning| Arc::make_mut(beginning).from_3x.as_mut());
            if let Some(older) = older.filter(|older| older.root == root) {
                older.holds = Some(holds);
            }
        });
    }

    pub(super) fn copy_library(&mut self, from: &Path, to: PathBuf) -> library::Result<()> {
        // It is the one that is open, as a rule: there is always one.
        self.close();
        let copied = library::begin_with(from, &to, shows(&self.shared));
        self.open_library(to)?;
        copied.map(|_| ())
    }

    pub(super) fn come_from_tavern(&mut self, folder: &Path) -> library::Result<()> {
        let Some(found) = Tavern::find(folder) else {
            let name = called(folder);
            self.refuse(&format!("There are no SillyTavern cards in {name}. Pick the folder SillyTavern is in."));
            return Ok(());
        };
        let Some(library) = self.stock.as_ref().map(|stock| stock.shelf.library.clone()) else { return Ok(()) };
        let (mut arrived, mut refused) = (Vec::new(), Vec::new());
        let mut shows = shows(&self.shared);
        let all = found.count() as f32;
        let kinds =
            [(Parcel::Character, found.cards), (Parcel::Preset, found.presets), (Parcel::Lorebook, found.books)];
        let files = kinds.into_iter().flat_map(|(kind, files)| files.into_iter().map(move |file| (kind, file)));
        for (n, (kind, file)) in files.enumerate() {
            let taken = match kind {
                Parcel::Character => library.import_character(&file, "").map(|card| Some(card.name().to_owned())),
                Parcel::Preset => read_preset(&file)
                    .and_then(|preset| preset.map(|(name, preset)| library.add_preset(&name, &preset)).transpose()),
                _ => read_book(&file)
                    .and_then(|book| book.map(|(name, book)| library.add_lorebook(&name, &book)).transpose()),
            };
            // One that can't be read doesn't keep the others out.
            match taken {
                Ok(Some(name)) => arrived.push((kind, name)),
                Ok(None) => refused.push(called(&file)),
                Err(library::Error::Damaged { .. }) => refused.push(called(&file)),
                Err(why) => refused.push(format!("{} ({why})", called(&file))),
            }
            shows((n + 1) as f32 / all);
        }
        self.shared.show(|view| view.library = Library::Open(library.root().to_owned()));
        if let Some(stock) = &mut self.stock {
            stock.meet_everybody(&self.portraits)?;
        }
        self.unpack_presets()?;
        self.count_books()?;
        self.fetch_faces();
        self.show_people();
        self.arrive(arrived);
        if !refused.is_empty() {
            self.refuse(&format!("Not everything could be read: {}.", refused.join(", ")));
        }
        Ok(())
    }
}
