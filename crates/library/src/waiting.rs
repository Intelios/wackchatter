//! What somebody did to cards in the Studio and hasn't saved: for each of them a file below `studio`,
//! called after the card's own, and beside it the picture the card gets then.
//!
//! None of it is on the card. It is here so that somebody can go away from it, or quit, and come back.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::{Error, Result, files};

/// The folder it is all in.
pub(crate) struct Waiting(pub PathBuf);

impl Waiting {
    fn text(&self, avatar: &str) -> Option<PathBuf> {
        Some(self.picture(avatar)?.with_file_name(format!("{avatar}.json")))
    }

    /// `None` for what can't be a card's file: a name is never a way out of the folder.
    fn picture(&self, avatar: &str) -> Option<PathBuf> {
        let plain = Path::new(avatar).file_name().is_some_and(|file| file == avatar);
        plain.then(|| self.0.join(avatar))
    }

    /// The cards that have some, and when somebody last did something to each.
    pub fn all(&self) -> Result<Vec<(String, Option<SystemTime>)>> {
        let entries = match fs::read_dir(&self.0) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            other => other.map_err(Error::file(&self.0))?,
        };
        let entries = entries.flatten().filter(|entry| !files::is_junk(&entry.file_name()));
        let card = |entry: &fs::DirEntry| Some(entry.file_name().to_str()?.strip_suffix(".json")?.to_owned());
        let changed = |entry: &fs::DirEntry| entry.metadata().and_then(|about| about.modified()).ok();
        Ok(entries.filter_map(|entry| Some((card(&entry)?, changed(&entry)))).collect())
    }

    /// What waits for this card, as it was handed to [`Self::keep`].
    pub fn read(&self, avatar: &str) -> Result<Option<Value>> {
        let Some(path) = self.text(avatar) else { return Ok(None) };
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map(Some).map_err(|error| Error::damaged(&path, error)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(Error::file(&path)(error)),
        }
    }

    /// Keeps this for the card, or nothing any more. Its picture goes with the last of it.
    pub fn keep(&self, avatar: &str, waits: Option<&Value>) -> Result<()> {
        let Some(path) = self.text(avatar) else { return Ok(()) };
        match waits {
            Some(waits) => files::write(&path, waits.to_string().as_bytes()),
            None => {
                self.set_face(avatar, None)?;
                gone(&path)
            }
        }
    }

    /// The picture the card gets.
    pub fn face(&self, avatar: &str) -> Option<PathBuf> {
        self.picture(avatar).filter(|path| path.is_file())
    }

    pub fn set_face(&self, avatar: &str, picture: Option<&[u8]>) -> Result<()> {
        let Some(path) = self.picture(avatar) else { return Ok(()) };
        match picture {
            Some(picture) => files::write(&path, picture),
            None => gone(&path),
        }
    }

    /// A card's file is called something else now, or is gone.
    pub fn follow(&self, from: &str, to: Option<&str>) -> Result<()> {
        let Some(to) = to else { return self.keep(from, None) };
        for (from, to) in [(self.text(from), self.text(to)), (self.picture(from), self.picture(to))] {
            if let (Some(from), Some(to)) = (from, to)
                && from.is_file()
            {
                fs::rename(&from, &to).map_err(Error::file(&from))?;
            }
        }
        Ok(())
    }
}

fn gone(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(Error::file(path)(error)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_waits_goes_with_its_card() {
        let folder = tempfile::tempdir().unwrap();
        let waiting = Waiting(folder.path().join("studio"));
        assert!(waiting.all().unwrap().is_empty() && waiting.read("Wren.png").unwrap().is_none());
        waiting.keep("Wren.png", None).unwrap();

        waiting.keep("Wren.png", Some(&json!({ "one": 1 }))).unwrap();
        waiting.set_face("Wren.png", Some(b"a picture")).unwrap();
        let cards = |waiting: &Waiting| waiting.all().unwrap().into_iter().map(|(card, _)| card).collect::<Vec<_>>();
        assert_eq!(cards(&waiting), ["Wren.png"], "and its picture is none");

        waiting.follow("Wren.png", Some("Wrenna.png")).unwrap();
        assert_eq!((cards(&waiting), waiting.face("Wren.png")), (vec!["Wrenna.png".to_owned()], None));
        assert_eq!(waiting.read("Wrenna.png").unwrap(), Some(json!({ "one": 1 })));
        assert!(waiting.face("Wrenna.png").is_some());

        waiting.follow("Wrenna.png", None).unwrap();
        assert!(cards(&waiting).is_empty() && waiting.face("Wrenna.png").is_none());
        waiting.keep("../out.png", Some(&json!(1))).unwrap();
        assert!(!folder.path().join("out.png.json").exists());
    }
}
