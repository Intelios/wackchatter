//! Everything WackChatter keeps on disk.
//!
//! A library is a folder: `chats.db`, a PNG for each character, a JSON file and a face for each
//! persona, presets, backgrounds, `settings.json`, and the keys in `secrets.json`. The layout is
//! 3.x's.
//!
//! For now a library is only ever read, but for a Co-Creator session's own [`Journal`].
//! [`copy`](fn@copy) is how a 3.x library gets here. It writes only to the copy, and leaves a
//! `wackchatter.json` in it, without which nothing here opens a library: a 3.x one can't be opened
//! by mistake.

mod backup;
mod characters;
mod chats;
mod connections;
mod error;
mod journal;
mod personas;
pub mod png;
pub mod sample;
mod settings;

use std::path::{Path, PathBuf};

pub use backup::{Copied, copy};
pub use characters::{Character, CharacterFile};
pub use chats::{ChatSummary, Chats};
pub use connections::{Connection, Key, Routing};
pub use error::Error;
pub use journal::Journal;
pub use personas::Persona;
pub use settings::{Pick, Settings};
use wackchatter_story::lore::Book;
use wackchatter_story::preset::Preset;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Marks a library as 4.x's own.
const STAMP: &str = "wackchatter.json";

/// The oldest and the newest database this build reads. 3.0 to 3.3 bring an older one up to date
/// by opening it.
const SCHEMA: std::ops::RangeInclusive<i64> = 18..=18;

/// A library folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    root: PathBuf,
}

impl Library {
    /// Opens the library in `root`, checking that there is one this build can read.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let library = Self { root: root.into() };
        if !library.root.join("chats.db").is_file() {
            return Err(Error::NoLibrary(library.root));
        }
        if !library.root.join(STAMP).is_file() {
            return Err(Error::NotACopy(library.root));
        }
        library.chats()?;
        Ok(library)
    }

    /// Where 4.0 keeps its library: `WACKCHATTER_LIBRARY`, or its own folder in Application
    /// Support.
    pub fn default_root() -> Option<PathBuf> {
        if let Some(root) = std::env::var_os("WACKCHATTER_LIBRARY").filter(|root| !root.is_empty()) {
            return Some(root.into());
        }
        Some(dirs::data_dir()?.join("WackChatter").join("Library"))
    }

    /// For things that can be worked out again.
    pub fn cache_root() -> Option<PathBuf> {
        Some(dirs::cache_dir()?.join("WackChatter"))
    }

    /// Where 3.x says its library is, when it has ever run here.
    pub fn from_3x() -> Option<PathBuf> {
        let pointer = std::fs::read_to_string(dirs::home_dir()?.join(".wackchatter").join("library.json")).ok()?;
        let pointer: serde_json::Value = serde_json::from_str(&pointer).ok()?;
        let root = PathBuf::from(pointer.get("dataDir")?.as_str()?);
        root.join("chats.db").is_file().then_some(root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn chats(&self) -> Result<Chats> {
        Chats::open(&self.root.join("chats.db"))
    }

    pub fn settings(&self) -> Result<Settings> {
        Settings::read(&self.root.join("settings.json"))
    }

    /// The key for the connection with this id. Read when it is needed, and not kept.
    pub fn key(&self, connection: &str) -> Result<Option<Key>> {
        connections::key(&self.root.join("secrets.json"), connection)
    }

    pub fn personas(&self) -> Result<Vec<Persona>> {
        personas::list(&self.root.join("personas"))
    }

    /// A preset by its id, which is its file's name without the ending.
    pub fn preset(&self, id: &str) -> Result<Option<Preset>> {
        let Some((path, preset)) = self.json("presets", id)? else { return Ok(None) };
        Preset::read(preset).map(Some).ok_or_else(|| Error::damaged(&path, "it doesn't hold a preset"))
    }

    /// A lorebook by its id. That is its name too, by which a card can ask for it.
    pub fn lorebook(&self, id: &str) -> Result<Option<Book>> {
        Ok(self.json("lorebooks", id)?.map(|(_, book)| Book::read(&book, id)))
    }

    fn json(&self, folder: &str, id: &str) -> Result<Option<(PathBuf, serde_json::Value)>> {
        let Some(path) = file_in(&self.root.join(folder), &format!("{id}.json")) else { return Ok(None) };
        let text = std::fs::read_to_string(&path).map_err(Error::file(&path))?;
        let json = wackchatter_story::js::parse(&text).map_err(|error| Error::damaged(&path, error))?;
        Ok(Some((path, json)))
    }

    /// A background of the user's own, by the name in the settings.
    pub fn background(&self, name: &str) -> Option<PathBuf> {
        file_in(&self.root.join("backgrounds"), name)
    }

    /// Every character's file, without opening any of them.
    pub fn character_files(&self) -> Result<Vec<CharacterFile>> {
        characters::files(&self.root.join("characters"))
    }

    /// One character, wherever in the folders its file is.
    pub fn character(&self, avatar: &str) -> Result<Option<Character>> {
        let files = self.character_files()?;
        files.into_iter().find(|file| file.avatar == avatar).map(CharacterFile::read).transpose()
    }
}

/// `name` inside `folder`, when it is a plain file name and the file is there. Names come out of
/// settings and cards, which other people write.
fn file_in(folder: &Path, name: &str) -> Option<PathBuf> {
    let plain = Path::new(name).file_name().is_some_and(|file| file == name);
    let path = folder.join(name);
    (plain && path.is_file()).then_some(path)
}

/// Droppings from Finder and sync clients, which nobody means to be part of a library.
fn is_junk(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    matches!(&*name, ".DS_Store" | "Thumbs.db" | "desktop.ini" | ".localized") || name.starts_with("._")
}
