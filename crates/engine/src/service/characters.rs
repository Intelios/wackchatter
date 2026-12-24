//! The characters: the folders they are kept in, new ones, and what somebody thinks of each.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use wackchatter_library::{self as library, Error, Job};
use wackchatter_story::palette::Choice;

use super::Service;
use crate::people::{Cabinet, you};
use crate::sheet::Sheet;

/// What can be done with the characters. Each goes by the name of their card's file.
#[derive(Clone, Debug, PartialEq)]
pub enum Arrange {
    /// Give somebody one star to five, or none.
    Rate {
        card: Arc<str>,
        stars: Option<u8>,
    },
    /// Cut the strip behind them this far down their portrait, or where everybody's is.
    Crop {
        card: Arc<str>,
        at: Option<f64>,
    },
    Color {
        card: Arc<str>,
        choice: Choice,
    },
    /// Put somebody into this folder, or at the top.
    Place {
        card: Arc<str>,
        folder: String,
    },
    /// Take in the cards in these files.
    Import(Vec<PathBuf>),
    AddFolder(String),
    /// Give a folder another path.
    RenameFolder {
        from: String,
        to: String,
    },
    /// Take a folder away. Whoever was in it is at the top then.
    RemoveFolder(String),
    /// Have these folders folded, and no others.
    Fold(Vec<String>),
    /// List the best first, or go by name.
    ByRating(bool),
}

impl Service {
    pub(super) fn arrange(&mut self, what: Arrange) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        // Whatever went wrong before is over.
        stock.trouble = None;
        let settings = &mut stock.shelf.settings;
        // What is only noted about them, and what changes files.
        let noted = match what {
            Arrange::Rate { card, stars } => Ok(settings.set_rating(&card, stars)),
            Arrange::Crop { card, at } => Ok(settings.set_crop(&card, at)),
            Arrange::Fold(folders) => Ok(settings.set_folded_folders(folders)),
            Arrange::ByRating(on) => Ok(settings.set_by_rating(on)),
            Arrange::Color { card, choice } => {
                let changed = settings.set_character_color(&card, &choice);
                // They are seen in every list, and in their chats.
                (self.recast, self.renamed) = (self.recast | changed, self.renamed | changed);
                Ok(changed)
            }
            files => Err(files),
        };
        match noted {
            Ok(changed) => {
                stock.settled &= !changed;
                stock.look_again(&self.portraits);
                if changed {
                    self.later();
                }
                self.show_cabinet();
            }
            Err(files) => {
                let imports = matches!(files, Arrange::Import(_));
                let failed = self.file(files);
                let Some(stock) = &mut self.stock else { return Ok(()) };
                stock.trouble = (!failed.is_empty()).then(|| failed.join("\n").into());
                stock.meet_everybody(&self.portraits)?;
                if imports {
                    self.fetch_faces();
                }
                // Whoever is being talked to can be somewhere else now, or be back.
                for at in 0..self.open.len() {
                    if self.open[at].has_lost_card() {
                        self.read_again(at);
                        self.open[at].hear();
                    }
                }
                self.show_people();
                self.show();
            }
        }
        Ok(())
    }

    /// Changes something about the files, and says what couldn't be done.
    fn file(&mut self, what: Arrange) -> Vec<String> {
        let Some(stock) = &mut self.stock else { return Vec::new() };
        let library = &stock.shelf.library;
        // Which folder each folded one is now.
        let mut refold: Option<(String, Option<String>)> = None;
        let done = match what {
            Arrange::Import(files) => {
                // One that can't be read doesn't keep the others out.
                let import = |file: &PathBuf| match library.import_character(file, "").err()? {
                    Error::Damaged { why, .. } => Some(format!("{}: {why}", called(file))),
                    why => Some(format!("{}: {why}", called(file))),
                };
                return files.iter().filter_map(import).collect();
            }
            Arrange::Place { card, folder } => library.place_character(&card, &folder),
            Arrange::AddFolder(folder) => library.add_character_folder(&folder),
            Arrange::RenameFolder { from, to } => {
                library.rename_character_folder(&from, &to).map(|to| refold = Some((from, Some(to))))
            }
            Arrange::RemoveFolder(folder) => match library.remove_character_folder(&folder) {
                Ok(true) => {
                    refold = Some((folder, None));
                    Ok(())
                }
                Ok(false) => {
                    return vec![format!("“{folder}” has more in it than cards, so the folder is still there.")];
                }
                Err(error) => Err(error),
            },
            _ => Ok(()),
        };
        if let Some((from, to)) = refold {
            let folded = stock.shelf.settings.folded_folders().into_iter().filter_map(|folder| {
                let below = |folder: &str| folder.strip_prefix(&*from).map(str::to_owned);
                match below(&folder).filter(|rest| rest.is_empty() || rest.starts_with('/')) {
                    Some(rest) => to.as_ref().map(|to| format!("{to}{rest}")),
                    None => Some(folder),
                }
            });
            let folded = folded.collect();
            if stock.shelf.settings.set_folded_folders(folded) {
                stock.settled = false;
                self.later();
            }
        }
        done.err().map(|error| error.to_string()).into_iter().collect()
    }

    /// Shows everybody as they are listed now. Nothing about the chats is any other for it.
    fn show_cabinet(&mut self) {
        let Some(stock) = &self.stock else { return };
        let (people, cabinet) = (Arc::clone(&stock.people), Arc::new(stock.cabinet()));
        self.shared.show(|view| (view.people, view.cabinet) = (people, cabinet));
    }

    /// Reads a card closely, or closes it.
    pub(super) fn study(&mut self, card: Option<String>) {
        self.studied = card;
        self.show_sheet();
    }

    /// Shows the card somebody reads as it is now.
    pub(super) fn show_sheet(&mut self) {
        let sheet = self.studied.as_ref().zip(self.stock.as_ref()).map(|(card, stock)| {
            let settings = &stock.shelf.settings;
            let you = you(&stock.shelf.personas, settings);
            let model = settings.pick(Job::Chat);
            let counter = self.counter(model.as_ref().map_or("", |pick| &pick.model));
            let read = stock.shelf.library.character(card)?;
            Ok::<_, Error>(read.map(|character| Sheet::of(&character, &you, &counter)))
        });
        let sheet = match sheet.transpose() {
            Ok(sheet) => sheet.flatten(),
            Err(error) => {
                self.refuse(&error.to_string());
                None
            }
        };
        if self.shared.look(|view| view.sheet.as_deref() == sheet.as_ref()) {
            return;
        }
        self.shared.show(|view| view.sheet = sheet.map(Arc::new));
    }
}

pub(super) fn called(file: &Path) -> String {
    file.file_name().unwrap_or(file.as_os_str()).to_string_lossy().into_owned()
}

impl super::chats::Stocked {
    pub(super) fn cabinet(&self) -> Cabinet {
        let settings = &self.shelf.settings;
        Cabinet {
            folders: Arc::clone(&self.folders),
            folded: settings.folded_folders().into(),
            by_rating: settings.by_rating(),
            trouble: self.trouble.clone(),
        }
    }
}
