//! What hangs behind everything.

use std::sync::Arc;

use wackchatter_library as library;

use super::{Service, Shelf};
use crate::background::{self, Background};
use crate::gallery::{Gallery, Hang, pair};
use crate::portrait::size;

impl Service {
    pub(super) fn hang(&mut self, what: Hang) -> library::Result<()> {
        let Some(shelf) = self.stock.as_ref().map(|stock| &stock.shelf) else { return Ok(()) };
        let (library, chosen) = (shelf.library.clone(), shelf.settings.background().map(str::to_owned));
        let mut told = None;
        match what {
            Hang::Add(pictures) => {
                let mut last = None;
                let mut refused = Vec::new();
                for picture in pictures {
                    let name = picture.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let shows = std::fs::read(&picture).is_ok_and(|bytes| size(&bytes).is_ok());
                    match library.add_background(&picture) {
                        Ok(name) if shows => last = Some(name),
                        // Nobody could see it, so it isn't kept.
                        Ok(name) => {
                            library.remove_background(&name)?;
                            refused.push(library::Error::NotAPicture(picture).to_string());
                        }
                        Err(library::Error::NotAPicture(_)) => {
                            refused.push(format!("{name} isn't a PNG, JPEG, WebP or GIF picture."));
                        }
                        Err(error) => refused.push(error.to_string()),
                    }
                }
                if let Some(name) = last {
                    self.set("background", |_| format!("user:{name}").into());
                }
                if !refused.is_empty() {
                    self.refuse(&refused.join(" "));
                }
            }
            Hang::Remove(name) => {
                library.remove_background(&name)?;
                if chosen.is_some_and(|chosen| chosen.strip_prefix("user:") == Some(&name)) {
                    self.set("background", |_| serde_json::Value::Null);
                }
            }
            Hang::Import(folder) => {
                let (added, here) = library.import_backgrounds(&folder)?;
                told = Some(match (added.len(), here) {
                    (0, 0) => format!("There are no backgrounds in {}.", folder.display()),
                    (0, here) => format!("Nothing new to import: all {here} are here already."),
                    (added, 0) => format!("Imported {added}."),
                    (added, here) => format!("Imported {added}, skipped {here} that were here already."),
                });
            }
            Hang::Pair(effect) => {
                if let Some(chosen) = chosen {
                    self.set("backgroundEffects", |old| pair(old, &chosen, effect));
                }
            }
        }
        self.show_gallery(told.map(Into::into));
        Ok(())
    }

    /// Shows what there is to hang, and hangs what somebody picked.
    pub(super) fn show_gallery(&mut self, told: Option<Arc<str>>) {
        let Some(Shelf { library, settings, .. }) = self.stock.as_ref().map(|stock| &stock.shelf) else { return };
        let new = Background::new(settings);
        let gallery = Arc::new(Gallery::new(library, settings, told));
        let fetches = self.shared.look(|view| view.background.name != new.name);
        self.shared.show(|view| {
            view.gallery = gallery;
            // Until another picture was read, the one that hangs there stays.
            let picture = view.background.picture.take().filter(|_| new.name.is_some());
            let comes = new.comes && (fetches || view.background.comes);
            view.background = Background { picture, comes, ..new };
        });
        if fetches {
            self.fetch_background();
        }
    }

    /// Reads the picture behind everything, on a thread of its own so that nobody waits for it.
    pub(super) fn fetch_background(&self) {
        let Some(Shelf { library, settings, .. }) = self.stock.as_ref().map(|stock| &stock.shelf) else { return };
        if settings.background().is_none() {
            return;
        }
        let (shared, library, settings) = (Arc::clone(&self.shared), library.clone(), settings.clone());
        let fetch = move || {
            let picture = background::picture(&library, &settings);
            let open = super::Library::Open(library.root().to_owned());
            // Somebody may have picked another one meanwhile, or opened another library.
            shared.show(|view| {
                if view.library == open && view.background.name.as_deref() == settings.background() {
                    (view.background.picture, view.background.comes) = (picture, false);
                }
            });
        };
        // Without a thread there is no picture, and everything else still works.
        let _ = std::thread::Builder::new().name("background".into()).spawn(fetch);
    }
}
