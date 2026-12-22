//! Characters: a PNG each, anywhere below `characters/`.
//!
//! The file's name is who a character is. Chats, colours and backups all key on it, so folders are
//! only for people, and moving a card into one changes nothing else.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use wackchatter_story::card::Card;

use crate::{Error, Result, is_junk, png};

/// A character's file, unopened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterFile {
    /// The file's name with its ending, such as `Mira.png`.
    pub avatar: String,
    /// The folder it is in, `/` between its parts and empty at the top.
    pub folder: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub file: CharacterFile,
    pub card: Card,
    pub modified: Option<SystemTime>,
}

impl CharacterFile {
    pub fn read(self) -> Result<Character> {
        let file = fs::File::open(&self.path).map_err(Error::file(&self.path))?;
        let modified = file.metadata().and_then(|data| data.modified()).ok();
        let text = png::read_card(&mut std::io::BufReader::new(file))
            .map_err(Error::file(&self.path))?
            .ok_or_else(|| Error::damaged(&self.path, "there is no character in this picture"))?;
        let json = wackchatter_story::js::parse(&text).map_err(|error| Error::damaged(&self.path, error))?;
        let card = Card::read(json).map_err(|why| Error::damaged(&self.path, why))?;
        Ok(Character { file: self, card, modified })
    }
}

impl Character {
    /// Its name, or its file's when the card has none.
    pub fn name(&self) -> &str {
        match self.card.name() {
            "" => self.file.avatar.rsplit_once('.').map_or(&self.file.avatar, |(stem, _)| stem),
            name => name,
        }
    }
}

/// Every PNG, the shallowest first. When two share a name, the first is the one everything uses.
pub(crate) fn files(root: &Path) -> Result<Vec<CharacterFile>> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut folders = std::collections::VecDeque::from([(root.to_owned(), String::new())]);
    while let Some((path, folder)) = folders.pop_front() {
        let entries = match fs::read_dir(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            other => other.map_err(Error::file(&path))?,
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let (name, path) = (entry.file_name(), entry.path());
            // A name that isn't text can't be in a chat, so nothing can refer to it.
            let Some(name) = name.to_str().filter(|_| !is_junk(&name)) else { continue };
            if path.is_dir() {
                let inside = if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") };
                folders.push_back((path, inside));
            } else if Path::new(name).extension().is_some_and(|end| end.eq_ignore_ascii_case("png"))
                && seen.insert(name.to_owned())
            {
                found.push(CharacterFile { avatar: name.to_owned(), folder: folder.clone(), path });
            }
        }
    }
    Ok(found)
}
