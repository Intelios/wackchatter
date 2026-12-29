//! Takes in whatever somebody lets go over the window: each file goes where its kind belongs.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use wackchatter_library::{self as library, Parcel};
use wackchatter_story::chat::Chat;

use super::characters::called;
use super::{Amend, Arrange, Service, Shelve, Tune};
use crate::gallery::Hang;
use crate::parcels::{Arrived, Offer};

impl Service {
    /// Looks at what is held over the window. `None` once it isn't any more.
    pub(super) fn offer(&self, files: Option<Vec<PathBuf>>) {
        let offer = files.map(|files| {
            let parcels = files.iter().map(|file| Parcel::of(file)).collect();
            Arc::new(Offer { files, parcels })
        });
        self.shared.show(|view| view.offer = offer);
    }

    pub(super) fn take_in_files(&mut self, files: Vec<PathBuf>) {
        let (mut arrived, mut refused) = (Vec::new(), Vec::new());
        let (mut cards, mut pictures, mut others) = (Vec::new(), Vec::new(), Vec::new());
        for file in files {
            let parcel = Parcel::of(&file);
            let pile = match parcel.0 {
                Parcel::Character => &mut cards,
                Parcel::Picture => &mut pictures,
                _ => &mut others,
            };
            pile.push((parcel, file));
        }
        // Everybody at once: there may be a hundred, and after each lot the whole list is read again.
        if !cards.is_empty() {
            let files = cards.iter().map(|(_, file)| file.clone()).collect();
            match self.attempt(|service| service.arrange(Arrange::Import(files))) {
                Ok(()) => {
                    let trouble = self.stock.as_mut().and_then(|stock| stock.trouble.take()).unwrap_or_default();
                    let failed =
                        |file: &Path| trouble.lines().any(|why| why.starts_with(&format!("{}:", called(file))));
                    arrived.extend(cards.into_iter().filter(|(_, file)| !failed(file)).map(|(parcel, _)| parcel));
                    refused.extend(trouble.lines().map(str::to_owned));
                }
                Err(why) => refused.push(why),
            }
        }
        for (parcel, file) in others {
            match self.take_in_file(parcel.0, &file) {
                Ok(()) => arrived.push(parcel),
                Err(why) => refused.push(why),
            }
        }
        // The last of them hangs there afterwards.
        if !pictures.is_empty() {
            let (parcels, files): (Vec<_>, Vec<_>) = pictures.into_iter().unzip();
            match self.attempt(|service| service.hang(Hang::Add(files))) {
                Ok(()) => arrived.extend(parcels),
                Err(why) => refused.push(why),
            }
        }
        self.arrive(arrived, (!refused.is_empty()).then(|| refused.join(" ")));
        self.offer(None);
    }

    /// Tells what came into the library, and what didn't. Both at once, or one would be told over the other.
    pub(super) fn arrive(&mut self, parcels: Vec<(Parcel, String)>, refused: Option<String>) {
        let arrived = (!parcels.is_empty()).then(|| {
            self.arrivals += 1;
            Arc::new(Arrived { number: self.arrivals, parcels: parcels.into() })
        });
        if arrived.is_none() && refused.is_none() {
            return;
        }
        self.shared.show(|view| {
            view.arrived = arrived.or_else(|| view.arrived.take());
            view.problem = refused.map(Into::into).or_else(|| view.problem.take());
        });
    }

    fn take_in_file(&mut self, kind: Parcel, file: &Path) -> Result<(), String> {
        let path = file.to_owned();
        match kind {
            Parcel::Preset => self.attempt(|service| service.tune(Tune::Import(path))),
            Parcel::Lorebook => self.attempt(|service| service.shelve(Shelve::Import(path))),
            Parcel::Scripts => self.attempt(|service| service.amend(Amend::Import(path))),
            Parcel::Chat => {
                let card =
                    self.card_for(file).ok_or("Open a chat with whoever this one is with, and drop it again.")?;
                self.attempt(|service| service.import_chat(card, &path))
            }
            Parcel::Character | Parcel::Picture | Parcel::Unknown => {
                Err(format!("{} is nothing WackChatter can read.", called(file)))
            }
        }
    }

    /// Whom a chat in a file is with: whoever it says, or else whoever is on screen.
    fn card_for(&self, file: &Path) -> Option<String> {
        let said = std::fs::read_to_string(file).ok().and_then(|text| Chat::from_json(&text).ok())?.character;
        let here = self.current.as_ref().and_then(|id| self.open.iter().find(|open| open.chat.id == *id));
        let known = self.stock.as_ref()?.people.iter().any(|person| *person.card == *said);
        if known { Some(said) } else { here.map(|open| open.chat.character.clone()) }
    }

    /// Does something, and says why if it didn't happen.
    fn attempt(&mut self, does: impl FnOnce(&mut Self) -> library::Result<()>) -> Result<(), String> {
        let before = self.shared.look(|view| view.problem.clone());
        self.shared.show(|view| view.problem = None);
        let done = does(self).map_err(|error| error.to_string());
        let refused = self.shared.look(|view| view.problem.clone());
        self.shared.show(|view| view.problem = before);
        done.and_then(|()| refused.map_or(Ok(()), |why| Err(why.to_string())))
    }
}
