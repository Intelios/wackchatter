//! Everything WackChatter keeps on disk.
//!
//! A library is a folder: `chats.db`, a PNG for each character, a JSON file and a face for each
//! persona, presets, backgrounds, `settings.json`, and the keys in `secrets.json`. The layout is
//! 3.x's.
//!
//! [`copy`](fn@copy) is how a 3.x library gets here. It writes only to the copy, and leaves a
//! `wackchatter.json` in it, without which nothing here opens a library: a 3.x one can't be opened
//! by mistake. [`Library::create`] makes one with nobody in it. [`renew`] fetches 3.x's once more and keeps what was written here since. It goes by
//! when things were changed, so whatever writes to a library has to leave a date behind that says so.

mod arena;
mod backgrounds;
mod backup;
mod bin;
mod characters;
mod chats;
mod connections;
mod error;
mod files;
mod journal;
mod named;
mod parcel;
mod personas;
mod place;
pub mod png;
pub mod sample;
mod sessions;
mod settings;
mod spelling;
mod tavern;
mod vault;
mod waiting;
mod zip;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub use arena::Arena;
pub use backgrounds::{BackgroundFile, PICTURES};
pub use backup::{Copied, Kept, begin_with, copy, count, renew};
pub use bin::{Binned, read_chat, write_chat};
use characters::Characters;
pub use characters::{Character, CharacterFile};
pub use chats::{ChatSummary, Chats};
pub use connections::{Connection, Key, Kind, Routing};
pub use error::Error;
use files::{file_in, is_junk};
pub use journal::Journal;
use named::Named;
pub use parcel::Parcel;
pub use personas::Persona;
use personas::Personas;
pub use place::{Holds, Moved, Spot, Verdict, Whereabouts, inspect, relocate, warnings};
pub use sessions::SessionFolder;
use sessions::Sessions;
pub use sessions::older::Older;
pub use settings::{ArenaSettings, Contender, Cue, Job, Pick, Settings, Thinks};
pub use spelling::{Fix, Spelling};
pub use tavern::Tavern;
pub use vault::backup_name;
use wackchatter_story::card::Card;
use wackchatter_story::js;
use wackchatter_story::lore::Book;
use wackchatter_story::preset::Preset;
use waiting::Waiting;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Marks a library as 4.x's own.
const STAMP: &str = "wackchatter.json";

/// What somebody is working on, until they save it.
const UNSAVED: &str = "unsaved.json";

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
        backup::note_files(&library.root)?;
        Ok(library)
    }

    /// Makes one with nobody in it in `root`, which has to be new or empty.
    pub fn create(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        backup::create(&root)?;
        Self::open(root)
    }

    /// Whether nobody has been put into it yet, and nothing was ever said.
    pub fn is_fresh(&self) -> Result<bool> {
        let nobody = self.character_files()?.is_empty() && self.personas()?.is_empty();
        Ok(nobody && self.chats()?.list()?.is_empty())
    }

    /// The 3.x library this one was copied from, and when that was in milliseconds since 1970.
    pub fn origin(&self) -> Option<(PathBuf, i64)> {
        backup::origin(&self.root)
    }

    /// The same, if anything was written there since.
    pub fn behind(&self) -> Option<PathBuf> {
        backup::behind(&self.root)
    }

    /// For things that can be worked out again.
    pub fn cache_root() -> Option<PathBuf> {
        Some(dirs::cache_dir()?.join("WackChatter"))
    }

    /// Where TokenTrail looks for what was used, which 3.x writes to as well. Nowhere when
    /// `WACKCHATTER_LIBRARY` names the library: that is somebody trying something out on a copy.
    pub fn usage_root() -> Option<PathBuf> {
        if std::env::var_os("WACKCHATTER_LIBRARY").is_some_and(|root| !root.is_empty()) {
            return None;
        }
        Some(dirs::home_dir()?.join(".wackchatter"))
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

    /// What this library goes by in the usage log. A copy goes by the same name: it holds the same
    /// chats.
    pub fn identity(&self) -> String {
        let marker = std::fs::read_to_string(self.root.join(".wackchatter")).unwrap_or_default();
        let marker = serde_json::from_str::<serde_json::Value>(&marker).unwrap_or_default();
        marker.get("created").and_then(|created| created.as_str()).map_or_else(
            // One from before they had names.
            || self.root.to_string_lossy().into_owned(),
            str::to_owned,
        )
    }

    pub fn chats(&self) -> Result<Chats> {
        Chats::open(&self.root)
    }

    pub fn settings(&self) -> Result<Settings> {
        Settings::read(&self.root.join("settings.json"))
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        settings.write(&self.root.join("settings.json"))
    }

    /// Somebody's own words, and how they slip.
    pub fn spelling(&self) -> Result<Spelling> {
        Spelling::read(&self.root.join("spelling.json"))
    }

    pub fn save_spelling(&self, spelling: &Spelling) -> Result<()> {
        spelling.write(&self.root.join("spelling.json"))
    }

    /// The key for the connection with this id. Read when it is needed, and not kept.
    pub fn key(&self, connection: &str) -> Result<Option<Key>> {
        connections::key(&self.root.join("secrets.json"), connection)
    }

    /// Keeps a key for a connection, or forgets it. Whoever does this notes it in the settings too
    /// ([`Settings::note_key`]).
    pub fn set_key(&self, connection: &str, key: Option<&Key>) -> Result<()> {
        connections::set_key(&self.root.join("secrets.json"), connection, key)
    }

    pub fn personas(&self) -> Result<Vec<Persona>> {
        personas::list(&self.root.join("personas"))
    }

    fn all_personas(&self) -> Personas {
        Personas(self.root.join("personas"))
    }

    /// Writes down what changed about a persona, by what its file calls each thing. Nothing else in
    /// the file is touched.
    pub fn change_persona(
        &self,
        persona: &Persona,
        changes: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<Persona> {
        self.all_personas().change(persona, changes)
    }

    /// Makes a persona. The id is made up by whoever asks, and has nothing to do with the name.
    pub fn add_persona(&self, id: &str, name: &str) -> Result<Persona> {
        self.all_personas().add(id, name)
    }

    /// Makes another version of somebody.
    pub fn vary_persona(&self, id: &str, of: &Persona) -> Result<Persona> {
        self.all_personas().vary(id, of)
    }

    pub fn set_face(&self, persona: &Persona, picture: &Path) -> Result<Persona> {
        self.all_personas().set_face(persona, picture)
    }

    pub fn remove_persona(&self, persona: &Persona) -> Result<()> {
        self.all_personas().remove(persona)
    }

    /// A preset by its id, which is its file's name without the ending.
    pub fn preset(&self, id: &str) -> Result<Option<Preset>> {
        Ok(self.preset_file(id)?.map(|(preset, _)| preset))
    }

    /// A preset together with what its file says, by which [`Self::save_preset`] can tell whether it
    /// is still the same file.
    pub fn preset_file(&self, id: &str) -> Result<Option<(Preset, String)>> {
        let presets = self.named_presets();
        let Some(text) = presets.text(id)? else { return Ok(None) };
        let damaged = |why: String| Error::damaged(&presets.folder.join(format!("{id}.json")), why);
        let json = js::parse(&text).map_err(|error| damaged(error.to_string()))?;
        let preset = Preset::read(json).ok_or_else(|| damaged("it doesn't hold a preset".into()))?;
        Ok(Some((preset, text)))
    }

    fn named_presets(&self) -> Named {
        Named { folder: self.root.join("presets"), what: "preset" }
    }

    /// The ids of all presets, in the order people look for them.
    pub fn presets(&self) -> Result<Vec<String>> {
        self.named_presets().names()
    }

    /// Writes a preset over its file, which read `was`, and says what the file reads now. `None` when
    /// somebody else has changed it since, and then nothing is written.
    pub fn save_preset(&self, id: &str, preset: &Preset, was: &str) -> Result<Option<String>> {
        let text = preset.to_json();
        Ok(self.named_presets().save(id, &text, was)?.then_some(text))
    }

    /// Puts another preset into the library, under this name or one like it that is free.
    pub fn add_preset(&self, name: &str, preset: &Preset) -> Result<String> {
        self.named_presets().add(name, "Imported preset", &preset.to_json())
    }

    pub fn rename_preset(&self, id: &str, name: &str) -> Result<String> {
        self.named_presets().rename(id, name)
    }

    pub fn remove_preset(&self, id: &str) -> Result<()> {
        self.named_presets().remove(id)
    }

    fn named_references(&self) -> Named {
        Named { folder: self.root.join("reference-presets"), what: "preset" }
    }

    /// Presets a Co-Creator can learn from, and nobody writes with. They are as their files came.
    pub fn reference_presets(&self) -> Result<Vec<String>> {
        self.named_references().names()
    }

    pub fn reference_preset(&self, name: &str) -> Result<Option<Preset>> {
        let Some(text) = self.named_references().text(name)? else { return Ok(None) };
        Ok(js::parse(&text).ok().and_then(Preset::read))
    }

    /// Adds one as it is, and says what it is called here. `None` when it holds no preset.
    pub fn add_reference_preset(&self, name: &str, text: &str) -> Result<Option<String>> {
        if js::parse(text).ok().and_then(Preset::read).is_none() {
            return Ok(None);
        }
        self.named_references().add(name, "Reference preset", text).map(Some)
    }

    pub fn remove_reference_preset(&self, name: &str) -> Result<()> {
        self.named_references().remove(name)
    }

    /// What somebody was working on and hadn't saved, as it was handed to [`Self::keep_unsaved`].
    /// `null` when that was nothing. It is worked out from there, so one that is torn is nothing too.
    pub fn unsaved(&self) -> Result<serde_json::Value> {
        let path = self.root.join(UNSAVED);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(serde_json::from_str(&text).unwrap_or_default()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::Value::Null),
            Err(error) => Err(Error::file(&path)(error)),
        }
    }

    /// Keeps something somebody hasn't saved, for when the app is quit before they do.
    pub fn keep_unsaved(&self, unsaved: &serde_json::Value) -> Result<()> {
        let path = self.root.join(UNSAVED);
        if !unsaved.is_null() {
            return files::write(&path, format!("{unsaved:#}\n").as_bytes());
        }
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::file(&path)(error)),
            _ => Ok(()),
        }
    }

    fn named_lorebooks(&self) -> Named {
        Named { folder: self.root.join("lorebooks"), what: "lorebook" }
    }

    /// The ids of all lorebooks, in the order people look for them.
    pub fn lorebooks(&self) -> Result<Vec<String>> {
        self.named_lorebooks().names()
    }

    /// The file of a lorebook, if there is one with this id.
    pub fn lorebook_path(&self, id: &str) -> Option<PathBuf> {
        file_in(&self.named_lorebooks().folder, &format!("{id}.json"))
    }

    /// A lorebook by its id, together with what its file says, by which [`Self::save_lorebook`] can tell
    /// whether it is still the same file. The id is its name too, by which a card can ask for it.
    pub fn lorebook(&self, id: &str) -> Result<Option<(Book, String)>> {
        let books = self.named_lorebooks();
        let Some(text) = books.text(id)? else { return Ok(None) };
        let json = js::parse(&text);
        let json = json.map_err(|error| Error::damaged(&books.folder.join(format!("{id}.json")), error))?;
        Ok(Some((Book::read(&json, id), text)))
    }

    /// Writes a lorebook over its file, which read `was`, and says what the file reads now. `None` when
    /// somebody else has changed it since, and then nothing is written.
    pub fn save_lorebook(&self, id: &str, book: &Book, was: &str) -> Result<Option<String>> {
        let text = book.to_json(id);
        Ok(self.named_lorebooks().save(id, &text, was)?.then_some(text))
    }

    /// Puts another lorebook into the library, under this name or one like it that is free.
    pub fn add_lorebook(&self, name: &str, book: &Book) -> Result<String> {
        let books = self.named_lorebooks();
        let id = books.add(name, "New Lorebook", &book.to_json(name))?;
        if id != name {
            // The name in the file is its file's.
            files::write(&books.folder.join(format!("{id}.json")), book.to_json(&id).as_bytes())?;
        }
        Ok(id)
    }

    /// Gives a lorebook another name, in its file as well. Whoever asks for it by the old one asks for
    /// nothing from then on.
    pub fn rename_lorebook(&self, id: &str, name: &str) -> Result<String> {
        let books = self.named_lorebooks();
        let book = self.lorebook(id)?;
        let name = books.rename(id, name)?;
        if let Some((book, _)) = book {
            files::write(&books.folder.join(format!("{name}.json")), book.to_json(&name).as_bytes())?;
        }
        Ok(name)
    }

    pub fn remove_lorebook(&self, id: &str) -> Result<()> {
        self.named_lorebooks().remove(id)
    }

    /// Has a character ask for this lorebook, or for none.
    pub fn link_character(&self, avatar: &str, book: Option<&str>) -> Result<()> {
        let Some(character) = self.character(avatar)? else { return Ok(()) };
        self.characters().write(&character, &character.card.linked_to(book))
    }

    fn characters(&self) -> Characters {
        Characters(self.root.join("characters"))
    }

    /// Every character's file, without opening any of them.
    pub fn character_files(&self) -> Result<Vec<CharacterFile>> {
        self.characters().files()
    }

    /// The folders they are in, and the empty ones.
    pub fn character_folders(&self) -> Result<Vec<String>> {
        self.characters().folders()
    }

    /// Puts the card in this file into the library, into a folder or at the top.
    pub fn import_character(&self, from: &Path, folder: &str) -> Result<Character> {
        self.characters().import(from, folder)
    }

    /// Puts a card into the library that was never in a file, with this PNG for its picture or none.
    pub fn add_character(&self, card: &Card, picture: Option<&[u8]>, folder: &str) -> Result<Character> {
        self.characters().add(card, picture, folder)
    }

    /// Writes a character's card over what their file says, and this PNG over their picture if there is
    /// one.
    pub fn save_character(&self, character: &Character, card: &Card, picture: Option<&[u8]>) -> Result<Character> {
        self.characters().save(character, card, picture)
    }

    /// Writes a character's card under the name that is on it now, and has their file called after it. What
    /// knew them by the old one is told by [`Chats::follow`] and [`Settings::follow_character`].
    pub fn rename_character(&self, character: &Character, card: &Card) -> Result<Character> {
        let renamed = self.characters().rename(character, card)?;
        if renamed.file.avatar != character.file.avatar {
            backup::note_name(&self.root, &character.file.avatar, &renamed.file.avatar)?;
        }
        Ok(renamed)
    }

    /// Deletes a card for good, and nothing else.
    pub fn remove_character(&self, avatar: &str) -> Result<()> {
        self.characters().remove(avatar)
    }

    /// The cards somebody did something to in the Studio that isn't saved, and when.
    pub fn waiting_cards(&self) -> Result<Vec<(String, Option<SystemTime>)>> {
        self.all_waiting().all()
    }

    /// What isn't saved of this card, as it was handed to [`Self::keep_waiting`].
    pub fn waiting(&self, avatar: &str) -> Result<Option<serde_json::Value>> {
        self.all_waiting().read(avatar)
    }

    /// Keeps something for this card until it is saved, or nothing any more, and no picture either.
    pub fn keep_waiting(&self, avatar: &str, waits: Option<&serde_json::Value>) -> Result<()> {
        self.all_waiting().keep(avatar, waits)
    }

    /// The picture this card gets when it is saved.
    pub fn waiting_face(&self, avatar: &str) -> Option<PathBuf> {
        self.all_waiting().face(avatar)
    }

    /// Keeps a PNG for that, or takes it away.
    pub fn set_waiting_face(&self, avatar: &str, picture: Option<&[u8]>) -> Result<()> {
        self.all_waiting().set_face(avatar, picture)
    }

    /// Has what waits go with a card whose file is called something else now, or with one that is gone.
    pub fn follow_waiting(&self, from: &str, to: Option<&str>) -> Result<()> {
        self.all_waiting().follow(from, to)
    }

    fn all_waiting(&self) -> Waiting {
        Waiting(self.root.join("studio"))
    }

    /// Writes a card to a file for somebody else: as JSON, or on the picture at this path.
    pub fn export_card(&self, card: &Card, path: &Path, to: &Path) -> Result<()> {
        let card = card.for_others();
        if to.extension().is_some_and(|end| end.eq_ignore_ascii_case("json")) {
            return files::write(to, card.to_file().as_bytes());
        }
        let picture = std::fs::read(path).map_err(Error::file(path))?;
        let written = png::write_card(&picture, &card.to_json(false), &card.to_json(true));
        files::write(to, &written.map_err(|error| Error::damaged(path, error))?)
    }

    fn all_sessions(&self) -> Sessions {
        Sessions(self.root.join("cocreator/sessions"))
    }

    /// Every session with a Co-Creator, in no order.
    pub fn sessions(&self) -> Result<Vec<SessionFolder>> {
        self.all_sessions().all()
    }

    /// The sessions of 3.x that came along with the library and aren't among these yet.
    pub fn older_sessions(&self, chats: &Chats) -> Result<Vec<Older>> {
        sessions::older::read(chats.database(), &self.root, &self.all_sessions())
    }

    /// Where the session with this id is, or would be.
    pub fn session(&self, id: &str) -> Option<SessionFolder> {
        self.all_sessions().at(id)
    }

    /// Moves a card into a folder, or to the top for an empty one. Nothing else changes: a character is
    /// known by the name of their file.
    pub fn place_character(&self, avatar: &str, folder: &str) -> Result<()> {
        self.characters().place(avatar, folder)
    }

    pub fn add_character_folder(&self, folder: &str) -> Result<()> {
        self.characters().add_folder(folder)
    }

    /// Gives a folder another path, and says which it has now.
    pub fn rename_character_folder(&self, from: &str, to: &str) -> Result<String> {
        self.characters().rename_folder(from, to)
    }

    /// Takes a folder away and moves its cards to the top. `false` when it stays, because there is more
    /// in it than cards.
    pub fn remove_character_folder(&self, folder: &str) -> Result<bool> {
        self.characters().remove_folder(folder)
    }

    /// One character, wherever in the folders its file is.
    pub fn character(&self, avatar: &str) -> Result<Option<Character>> {
        let files = self.character_files()?;
        files.into_iter().find(|file| file.avatar == avatar).map(CharacterFile::read).transpose()
    }
}
