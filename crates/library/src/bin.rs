//! The bin: a file for every chat that was deleted, until somebody takes it out again or throws it
//! away. 3.x keeps the last hundred. This app keeps them all.

use std::fs;
use std::path::PathBuf;

use serde::Deserialize;
use serde::de::IgnoredAny;
use wackchatter_story::chat::Chat;

use crate::files::{self, file_in};
use crate::{Error, Library, Result};

/// A chat in the bin, as a list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binned {
    /// What its file is called, without the ending.
    pub id: String,
    pub title: String,
    /// The character's file name.
    pub character: String,
    pub messages: usize,
    /// When it was deleted, in milliseconds since 1970.
    pub deleted: i64,
}

/// As much of a chat's file as a list needs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Glance {
    id: String,
    character_id: String,
    title: String,
    messages: Vec<IgnoredAny>,
}

/// What the file of a deleted chat is called. The time comes first, so that a list of them is in
/// order.
pub(crate) fn file_name(chat: &Chat, now: i64) -> String {
    let title = files::name(&chat.title).unwrap_or_else(|| "untitled".into());
    format!("{now}__{title}__{}.json", chat.id)
}

impl Library {
    fn bin_folder(&self) -> PathBuf {
        self.root.join("backups")
    }

    /// Every deleted chat, the last one first. What isn't a chat is left alone and not listed.
    pub fn bin(&self) -> Result<Vec<Binned>> {
        let folder = self.bin_folder();
        let entries = match fs::read_dir(&folder) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries.map_err(Error::file(&folder))?,
        };
        let glance = |entry: fs::DirEntry| {
            let name = entry.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json").filter(|id| !id.starts_with('.'))?;
            let chat: Glance = serde_json::from_slice(&fs::read(entry.path()).ok()?).ok()?;
            if chat.id.is_empty() || chat.character_id.is_empty() {
                return None;
            }
            Some(Binned {
                deleted: id.split("__").next().and_then(|at| at.parse().ok()).unwrap_or(0),
                id: id.to_owned(),
                title: chat.title,
                character: chat.character_id,
                messages: chat.messages.len(),
            })
        };
        let mut all: Vec<_> = entries.flatten().filter_map(glance).collect();
        all.sort_by(|a, b| (b.deleted, &b.id).cmp(&(a.deleted, &a.id)));
        Ok(all)
    }

    /// A deleted chat, whole. `None` when it isn't in the bin any more.
    pub fn binned(&self, id: &str) -> Result<Option<Chat>> {
        let Some(path) = file_in(&self.bin_folder(), &format!("{id}.json")) else { return Ok(None) };
        read_chat(&path).map(Some)
    }

    /// Throws a deleted chat away for good.
    pub fn throw_out(&self, id: &str) -> Result<()> {
        let Some(path) = file_in(&self.bin_folder(), &format!("{id}.json")) else { return Ok(()) };
        fs::remove_file(&path).map_err(Error::file(&path))
    }
}

/// Reads a chat somebody exported, or one from the bin.
pub fn read_chat(path: &std::path::Path) -> Result<Chat> {
    let text = fs::read_to_string(path).map_err(Error::file(path))?;
    Chat::from_json(&text).map_err(Error::NotAChat)
}

/// Writes a chat into a file, for people to read and for [`read_chat`].
pub fn write_chat(path: &std::path::Path, chat: &Chat) -> Result<()> {
    files::write(path, chat.to_json().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    #[test]
    fn a_deleted_chat_can_be_taken_out_again() {
        let folder = tempfile::tempdir().unwrap();
        sample::write(folder.path(), false).unwrap();
        let library = Library::open(folder.path()).unwrap();
        assert_eq!(library.bin().unwrap(), []);
        let mut chats = library.chats().unwrap();
        let ferry = chats.get(sample::FERRY_LOG).unwrap().unwrap();
        chats.delete(sample::FERRY_LOG, 1000).unwrap();
        chats.delete(sample::LAMP_ROOM, 2000).unwrap();
        let nothing = library.bin_folder().join("notes.json");
        fs::write(&nothing, "[]").unwrap();

        let bin = library.bin().unwrap();
        let [lamp, last] = &bin[..] else { panic!("two chats: {bin:?}") };
        assert_eq!((lamp.deleted, last.deleted), (2000, 1000));
        assert_eq!((&last.title, &last.character), (&ferry.title, &ferry.character));
        assert_eq!(last.messages, ferry.messages.len());
        assert_eq!(library.binned(&last.id).unwrap().unwrap(), ferry);
        library.throw_out(&last.id).unwrap();
        library.throw_out("../settings").unwrap();
        assert!(library.binned(&last.id).unwrap().is_none() && library.settings().is_ok());
        assert_eq!(library.bin().unwrap().len(), 1);
        assert!(nothing.exists());
    }
}
