//! Sessions with the Co-Creators: a folder each, below `cocreator/sessions`.
//!
//! In it is the session's file, which only ever grows, and the picture somebody gave to the character
//! they work on there.

pub(crate) mod older;

use std::fs;
use std::path::{Path, PathBuf};

use crate::{Error, Result, files, is_junk};

/// Where a session is. Nothing says that it is there yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionFolder {
    pub id: String,
    path: PathBuf,
}

impl SessionFolder {
    /// The conversation, and everything that was done to the draft.
    pub fn journal(&self) -> PathBuf {
        self.path.join("session.jsonl")
    }

    /// The conversation beside it.
    pub fn side(&self) -> PathBuf {
        self.path.join("side.json")
    }

    /// What was tried on the bench.
    pub fn tests(&self) -> PathBuf {
        self.path.join("tests.json")
    }

    /// What the list says of it, to be made again from the session whenever it is out of date.
    pub fn about(&self) -> PathBuf {
        self.path.join("about.json")
    }

    /// The picture it has of its own.
    pub fn face(&self) -> Option<PathBuf> {
        let path = self.path.join("portrait.png");
        path.is_file().then_some(path)
    }

    /// Gives it this picture, which has to be a PNG, or takes away the one it has.
    pub fn set_face(&self, picture: Option<&[u8]>) -> Result<()> {
        let path = self.path.join("portrait.png");
        match picture {
            Some(picture) => files::write(&path, picture),
            None => match fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::file(&path)(error)),
                _ => Ok(()),
            },
        }
    }

    /// Writes a file of it whole.
    pub fn write(&self, path: &Path, text: &str) -> Result<()> {
        files::write(path, text.as_bytes())
    }

    pub fn exists(&self) -> bool {
        self.journal().is_file()
    }

    pub fn remove(&self) -> Result<()> {
        if self.empty() {
            return Ok(());
        }
        match fs::remove_dir_all(&self.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::file(&self.path)(error)),
            _ => Ok(()),
        }
    }
}

/// The folder they are all in.
pub(crate) struct Sessions(pub PathBuf);

impl Sessions {
    /// Where the session with this id is. `None` for what can't be one: ids come out of files.
    pub fn at(&self, id: &str) -> Option<SessionFolder> {
        let plain =
            !id.is_empty() && id.chars().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_'));
        plain.then(|| SessionFolder { id: id.to_owned(), path: self.0.join(id) })
    }

    /// Every session there is, in no order.
    pub fn all(&self) -> Result<Vec<SessionFolder>> {
        let entries = match fs::read_dir(&self.0) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            other => other.map_err(Error::file(&self.0))?,
        };
        let names = entries.flatten().filter(|entry| !is_junk(&entry.file_name()));
        let found = names.filter_map(|entry| self.at(entry.file_name().to_str()?)).filter(SessionFolder::exists);
        Ok(found.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_has_a_folder_of_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let sessions = Sessions(folder.path().join("sessions"));
        assert!(sessions.all().unwrap().is_empty());
        assert!(["", "..", "a/b", ".hidden"].iter().all(|id| sessions.at(id).is_none()));
        let one = sessions.at("2f6c-1").unwrap();
        one.set_face(Some(b"picture")).unwrap();
        assert!(sessions.all().unwrap().is_empty(), "nothing was ever said in it");
        one.write(&one.journal(), "{}\n").unwrap();
        assert_eq!(sessions.all().unwrap(), std::slice::from_ref(&one));
        assert_eq!(fs::read(one.face().unwrap()).unwrap(), b"picture");
        one.set_face(None).unwrap();
        one.set_face(None).unwrap();
        assert_eq!(one.face(), None);
        one.remove().unwrap();
        one.remove().unwrap();
        assert!(sessions.all().unwrap().is_empty());
    }
}
