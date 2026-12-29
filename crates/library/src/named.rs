//! Files that go by their own name: presets and lorebooks. What one is called is what its file is
//! called, so renaming it moves the file.

use std::fs;
use std::path::PathBuf;

use wackchatter_story::alphabet::Alphabetical;

use crate::files::{self, file_in};
use crate::{Error, Result, is_junk};

/// A folder of them.
pub(crate) struct Named {
    pub folder: PathBuf,
    /// What one of them is, in a sentence about it.
    pub what: &'static str,
}

impl Named {
    /// What there is, by name.
    pub fn names(&self) -> Result<Vec<String>> {
        let entries = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            other => other.map_err(Error::file(&self.folder))?,
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|entry| !is_junk(&entry.file_name()) && entry.path().is_file())
            .filter_map(|entry| Some(entry.file_name().to_str()?.strip_suffix(".json")?.to_owned()))
            // One that a crash left half written.
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort_by_cached_key(|name| (Alphabetical::of(name), name.clone()));
        Ok(names)
    }

    /// What is in the file with this name. `None` when there is no such file.
    pub fn text(&self, name: &str) -> Result<Option<String>> {
        let Some(path) = file_in(&self.folder, &format!("{name}.json")) else { return Ok(None) };
        fs::read_to_string(&path).map(Some).map_err(Error::file(&path))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.json"))
    }

    /// Writes a file over the one that was read as `was`. Nothing is written, and it says `false`,
    /// when somebody else has written something else there since.
    pub fn save(&self, name: &str, text: &str, was: &str) -> Result<bool> {
        if self.text(name)?.is_some_and(|now| now != was) {
            return Ok(false);
        }
        files::write(&self.path(name), text.as_bytes())?;
        Ok(true)
    }

    /// Writes a new file, under the first free name like the one that is asked for.
    pub fn add(&self, name: &str, otherwise: &str, text: &str) -> Result<String> {
        let wanted = files::name(name).unwrap_or_else(|| otherwise.to_owned());
        let name = self.free(&wanted)?;
        files::write(&self.path(&name), text.as_bytes())?;
        Ok(name)
    }

    /// Gives one another name, and says which it has now.
    pub fn rename(&self, from: &str, to: &str) -> Result<String> {
        let to = to.trim();
        let to = to.strip_suffix(".json").unwrap_or(to);
        let to = files::name(to).ok_or_else(|| Error::NoName(to.to_owned()))?;
        if to == from {
            return Ok(to);
        }
        // A Mac takes two names for one when only the capitals differ, and then it is the same file.
        let same = to.to_lowercase() == from.to_lowercase();
        if !same && self.taken()?.contains(&to.to_lowercase()) {
            return Err(Error::Taken { what: self.what, name: to });
        }
        let (old, new) = (self.path(from), self.path(&to));
        fs::rename(&old, &new).map_err(Error::file(&old))?;
        Ok(to)
    }

    pub fn remove(&self, name: &str) -> Result<()> {
        match file_in(&self.folder, &format!("{name}.json")) {
            Some(path) => fs::remove_file(&path).map_err(Error::file(&path)),
            None => Ok(()),
        }
    }

    /// The names nobody else can have. Capitals make no difference to most disks.
    fn taken(&self) -> Result<Vec<String>> {
        Ok(self.names()?.iter().map(|name| name.to_lowercase()).collect())
    }

    fn free(&self, wanted: &str) -> Result<String> {
        let taken = self.taken()?;
        let is_free = |name: &String| !taken.contains(&name.to_lowercase());
        let more = (2..).map(|n| format!("{wanted} ({n})"));
        Ok(std::iter::once(wanted.to_owned()).chain(more).find(is_free).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, Named) {
        let folder = tempfile::tempdir().unwrap();
        let named = Named { folder: folder.path().join("presets"), what: "preset" };
        (folder, named)
    }

    #[test]
    fn a_file_is_called_what_it_is_called() {
        let (_folder, named) = folder();
        assert_eq!(named.names().unwrap(), Vec::<String>::new(), "a folder nobody has made yet");
        assert_eq!(named.add("Long Evenings", "Preset", "1").unwrap(), "Long Evenings");
        assert_eq!(named.add("long evenings", "Preset", "2").unwrap(), "long evenings (2)");
        assert_eq!(named.add("???", "Preset", "3").unwrap(), "Preset");
        fs::write(named.folder.join(".DS_Store"), "x").unwrap();
        fs::write(named.folder.join("notes.txt"), "x").unwrap();
        fs::write(named.folder.join(".Preset.json.writing"), "x").unwrap();
        assert_eq!(named.names().unwrap(), ["Long Evenings", "long evenings (2)", "Preset"]);

        assert_eq!(named.rename("Long Evenings", " Short: Evenings.json ").unwrap(), "Short Evenings");
        assert_eq!(named.text("Short Evenings").unwrap().as_deref(), Some("1"));
        assert_eq!(named.rename("Preset", "PRESET").unwrap(), "PRESET", "only the capitals");
        let taken = named.rename("PRESET", "short evenings").unwrap_err().to_string();
        assert_eq!(taken, "There is a preset called “short evenings” already.");
        assert_eq!(named.rename("PRESET", "..").unwrap_err().to_string(), "“..” can't be the name of a file.");

        named.remove("PRESET").unwrap();
        named.remove("PRESET").unwrap();
        assert_eq!(named.names().unwrap(), ["long evenings (2)", "Short Evenings"]);
        assert_eq!(named.text("../../etc/passwd").unwrap(), None);
    }

    #[test]
    fn nobody_elses_changes_are_written_over() {
        let (_folder, named) = folder();
        named.add("A", "Preset", "one").unwrap();
        assert!(named.save("A", "two", "one").unwrap());
        assert!(!named.save("A", "three", "one").unwrap());
        assert_eq!(named.text("A").unwrap().as_deref(), Some("two"));
        named.remove("A").unwrap();
        assert!(named.save("A", "three", "one").unwrap(), "what is gone can't be written over");
    }
}
