//! A file that is only ever added to: a line of JSON for each thing that happened.
//!
//! A line is written whole, so the worst a crash can leave is one cut short at the very end.
//! Opening the file drops that one. Anything else that can't be read is damage, and is told
//! rather than skipped: later lines rest on it.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{Error, Result};

#[derive(Debug)]
pub struct Journal {
    path: PathBuf,
    file: File,
}

impl Journal {
    /// Starts one. There must not be a file there yet.
    pub fn create(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(Error::file(folder))?;
        }
        let file = OpenOptions::new().append(true).create_new(true).open(path).map_err(Error::file(path))?;
        Ok(Self { path: path.to_owned(), file })
    }

    /// Opens one to go on with, and reads what is in it.
    pub fn open<Line: DeserializeOwned>(path: &Path) -> Result<(Self, Vec<Line>)> {
        let bytes = std::fs::read(path).map_err(Error::file(path))?;
        let whole = bytes.iter().rposition(|byte| *byte == b'\n').map_or(0, |last| last + 1);
        let file = OpenOptions::new().append(true).open(path).map_err(Error::file(path))?;
        if whole < bytes.len() {
            file.set_len(whole as u64).map_err(Error::file(path))?;
        }
        let lines = bytes[..whole].split_inclusive(|byte| *byte == b'\n').enumerate().map(|(at, line)| {
            serde_json::from_slice(line).map_err(|error| Error::damaged(path, format!("line {}: {error}", at + 1)))
        });
        let lines = lines.collect::<Result<_>>()?;
        Ok((Self { path: path.to_owned(), file }, lines))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Adds a line. Once this returns, it is in the file.
    pub fn add(&mut self, line: &impl Serialize) -> Result<()> {
        let mut bytes = serde_json::to_vec(line).map_err(|error| Error::damaged(&self.path, error))?;
        bytes.push(b'\n');
        // One write, so that it lands whole or not at all.
        self.file.write_all(&bytes).and_then(|()| self.file.flush()).map_err(Error::file(&self.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_cut_short_is_dropped_and_writing_goes_on() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sessions/one.jsonl");
        let mut journal = Journal::create(&path).unwrap();
        journal.add(&"first").unwrap();
        journal.add(&"two\nlines").unwrap();
        assert!(Journal::create(&path).is_err(), "one that is there is never written over");
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"\"cut sho").unwrap();

        let (mut journal, lines) = Journal::open::<String>(&path).unwrap();
        assert_eq!(lines, ["first", "two\nlines"]);
        journal.add(&"third").unwrap();
        assert_eq!(Journal::open::<String>(&path).unwrap().1, ["first", "two\nlines", "third"]);
    }

    #[test]
    fn damage_is_told() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("one.jsonl");
        std::fs::write(&path, "\"a\"\nnonsense\n\"b\"\n").unwrap();
        let error = Journal::open::<String>(&path).unwrap_err().to_string();
        assert!(error.contains("line 2"), "{error}");
        std::fs::write(&path, "").unwrap();
        assert!(Journal::open::<String>(&path).unwrap().1.is_empty());
    }
}
