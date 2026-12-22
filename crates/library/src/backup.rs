//! Copying a library.
//!
//! This is how 4.0 gets one from 3.x, so the original matters more than the copy. Its files are read
//! and nothing else, even while 3.x is running on them.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::{Error, Result, SCHEMA, STAMP, chats, is_junk};

/// What a copy holds, counted in the copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Copied {
    pub chats: usize,
    pub messages: usize,
    pub characters: usize,
    pub personas: usize,
    /// Files, the database not among them, and their size together with it.
    pub files: usize,
    pub bytes: u64,
}

/// Copies the library in `from` to `to`, which has to be new or empty. `progress` hears how much is
/// done, from 0 to 1.
///
/// The copy is put together next to `to` and only given its name once it is whole and checked, so a
/// copy that failed never looks like a library.
pub fn copy(from: &Path, to: &Path, mut progress: impl FnMut(f32)) -> Result<Copied> {
    let database = from.join("chats.db");
    if !database.is_file() {
        return Err(Error::NoLibrary(from.to_owned()));
    }
    let from = &fs::canonicalize(from).map_err(Error::file(from))?;
    match fs::read_dir(to) {
        Ok(entries) => {
            if entries.flatten().any(|entry| !is_junk(&entry.file_name())) {
                return Err(Error::NotEmpty(to.to_owned()));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(Error::file(to)(error)),
    }
    let parent = to.parent().ok_or(Error::Overlapping)?;
    fs::create_dir_all(parent).map_err(Error::file(parent))?;
    let parent = fs::canonicalize(parent).map_err(Error::file(parent))?;
    if parent.starts_with(from) || from.starts_with(parent.join(to.file_name().unwrap_or_default())) {
        return Err(Error::Overlapping);
    }

    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let staging = parent.join(format!(".{name}.copying"));
    // Left by a copy that was interrupted. It has never been anybody's library.
    remove_folder(&staging)?;
    fs::create_dir(&staging).map_err(Error::file(&staging))?;
    let result = fill(from, &staging, &mut progress);
    let copied = match result {
        Ok(copied) => copied,
        Err(error) => {
            remove_folder(&staging).ok();
            return Err(error);
        }
    };
    if to.exists() {
        remove_folder(to)?;
    }
    fs::rename(&staging, to).map_err(Error::file(to))?;
    progress(1.0);
    Ok(copied)
}

fn remove_folder(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::file(folder)(error)),
        _ => Ok(()),
    }
}

fn fill(from: &Path, to: &Path, progress: &mut impl FnMut(f32)) -> Result<Copied> {
    // Chats first: if they can't be read, nothing else is worth copying.
    let database = to.join("chats.db");
    let (chats, messages) = copy_database(&from.join("chats.db"), &database)?;
    progress(0.3);
    let mut copied = Copied { chats, messages, ..Copied::default() };

    let files = list(from)?;
    for (i, file) in files.iter().enumerate() {
        let (source, target) = (from.join(file), to.join(file));
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder).map_err(Error::file(folder))?;
        }
        // On a Mac this shares the original's space until one of the two changes, and it keeps the
        // permissions, which is what keeps the keys private.
        copied.bytes += fs::copy(&source, &target).map_err(Error::file(&source))?;
        copied.files += 1;
        let ending = |ending: &str| file.extension().is_some_and(|found| found.eq_ignore_ascii_case(ending));
        copied.characters += usize::from(file.starts_with("characters") && ending("png"));
        copied.personas += usize::from(file.parent() == Some(Path::new("personas")) && ending("json"));
        progress(0.3 + 0.7 * (i + 1) as f32 / files.len() as f32);
    }
    copied.bytes += fs::metadata(&database).map_err(Error::file(&database))?.len();
    stamp(to, Some(from))?;
    Ok(copied)
}

/// Marks a library as 4.x's own, noting what it was copied from.
pub(crate) fn stamp(root: &Path, from: Option<&Path>) -> Result<()> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_millis());
    let stamp = serde_json::json!({ "version": 4, "made": u64::try_from(now).unwrap_or(0), "from": from });
    let path = root.join(STAMP);
    fs::write(&path, format!("{stamp:#}\n")).map_err(Error::file(&path))
}

/// Every file below `root` as a path from it, the database's own files left out.
fn list(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![PathBuf::new()];
    let mut visited = HashSet::new();
    while let Some(folder) = folders.pop() {
        let path = root.join(&folder);
        // A link that leads back up would never end.
        if !visited.insert(fs::canonicalize(&path).map_err(Error::file(&path))?) {
            continue;
        }
        for entry in fs::read_dir(&path).map_err(Error::file(&path))? {
            let name = entry.map_err(Error::file(&path))?.file_name();
            let database = folder.as_os_str().is_empty() && name.to_string_lossy().starts_with("chats.db");
            if is_junk(&name) || database {
                continue;
            }
            let file = folder.join(&name);
            // Following links, so that a linked folder arrives as a real one.
            match fs::metadata(root.join(&file)) {
                Ok(data) if data.is_dir() => folders.push(file),
                Ok(_) => files.push(file),
                // A link to something that's gone was no use in the original either.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(Error::file(&root.join(&file))(error)),
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Copies the database without SQLite ever opening the original, which would leave its mark on the
/// files beside it even when only reading. Everything after that happens to the copy.
fn copy_database(from: &Path, to: &Path) -> Result<(usize, usize)> {
    snapshot(from, to)?;
    let copy = Connection::open(to)?;
    match chats::schema(&copy)? {
        Some(version) if version < *SCHEMA.start() => return Err(Error::Older),
        Some(version) if version > *SCHEMA.end() => return Err(Error::Newer),
        Some(_) => {}
        None => return Err(Error::damaged(from, "it has no chats in it")),
    }
    let verdict: String = copy.query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;
    if verdict != "ok" {
        return Err(Error::damaged(from, verdict));
    }
    let count = |query: &str| copy.query_row(query, [], |row| row.get::<_, i64>(0));
    let chats = count("SELECT count(*) FROM chats WHERE kind = 'direct'")?;
    let messages = count("SELECT count(*) FROM messages JOIN chats ON chats.id = chat_id WHERE kind = 'direct'")?;
    // Closing it folds the log into the one file.
    copy.close().map_err(|(_, error)| error)?;
    Ok((usize::try_from(chats).unwrap_or(0), usize::try_from(messages).unwrap_or(0)))
}

/// Copies the database file and its log as they were at one moment.
///
/// New writes only ever go to the end of the log, so a log copied after the database has everything
/// the database lacks. The exception is when the two are being tidied into one just then, and that
/// shows: the database file has changed while it was being copied. Then it is done again.
fn snapshot(from: &Path, to: &Path) -> Result<()> {
    let beside = |path: &Path, ending: &str| PathBuf::from(format!("{}{ending}", path.display()));
    let state = || fs::metadata(from).and_then(|data| Ok((data.modified()?, data.len()))).map_err(Error::file(from));
    for attempt in 0..50 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let before = state()?;
        for ending in ["", "-wal", "-journal"] {
            let (source, target) = (beside(from, ending), beside(to, ending));
            match fs::copy(&source, &target) {
                // On most days there is no log.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && !ending.is_empty() => {
                    fs::remove_file(target).ok();
                }
                other => {
                    other.map_err(Error::file(&source))?;
                }
            }
        }
        if state()? == before {
            return Ok(());
        }
    }
    Err(Error::damaged(from, "another app kept changing it"))
}

#[cfg(test)]
mod tests;
