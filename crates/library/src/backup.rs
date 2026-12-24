//! Copying a library.
//!
//! This is how 4.0 gets one from 3.x, so the original matters more than the copy. Its files are read
//! and nothing else, even while 3.x is running on them.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{Value, json};
use wackchatter_story::{js, random::Random};

use crate::{Error, Library, Result, SCHEMA, STAMP, chats, is_junk};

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
    // Taken before anything is read: whatever 3.x writes from now on is newer than this copy,
    // whether it is just in time to be in it or not.
    let made = now();
    // Chats first: if they can't be read, nothing else is worth copying.
    let database = to.join("chats.db");
    let (chats, messages) = copy_database(&from.join("chats.db"), &database)?;
    progress(0.3);
    let mut copied = Copied { chats, messages, ..Copied::default() };

    let files = list_files(from)?;
    for (i, file) in files.iter().enumerate() {
        let (source, target) = (from.join(file), to.join(file));
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder).map_err(Error::file(folder))?;
        }
        // On a Mac this shares the original's space until one of the two changes, and it keeps the
        // permissions, which is what keeps the keys private.
        copied.bytes += fs::copy(&source, &target).map_err(Error::file(&source))?;
        // When it was changed stays what it was. That is how a change made here is told apart.
        let date = fs::metadata(&source).and_then(|data| data.modified()).map_err(Error::file(&source))?;
        fs::File::open(&target).and_then(|file| file.set_modified(date)).map_err(Error::file(&target))?;
        copied.files += 1;
        let ending = |ending: &str| file.extension().is_some_and(|found| found.eq_ignore_ascii_case(ending));
        copied.characters += usize::from(file.starts_with("characters") && ending("png"));
        copied.personas += usize::from(file.parent() == Some(Path::new("personas")) && ending("json"));
        progress(0.3 + 0.7 * (i + 1) as f32 / files.len() as f32);
    }
    copied.bytes += fs::metadata(&database).map_err(Error::file(&database))?.len();
    stamp(to, Some(from), made, &[])?;
    Ok(copied)
}

/// Milliseconds since 1970.
pub(crate) fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

/// Marks a library as 4.x's own, noting what it was copied from and when, and which of its chats
/// were kept from the copy before.
pub(crate) fn stamp(root: &Path, from: Option<&Path>, made: i64, ours: &[String]) -> Result<()> {
    let stamp = json!({ "version": 4, "made": made, "from": from, "ours": ours });
    let path = root.join(STAMP);
    fs::write(&path, format!("{stamp:#}\n")).map_err(Error::file(&path))
}

/// What a renewed copy kept of what was done here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub chats: usize,
    /// How many of them had gone on in 3.x as well. Each is there twice now.
    pub twice: usize,
    /// Where the copy is that was here before.
    pub before: PathBuf,
}

/// Copies the library in `from` once more, over the copy of it in `to`, and keeps what was done here
/// since. Nobody may have either open here. The copy that was there stays beside the new one.
///
/// Whatever is newer than the copy was changed after it was made: in `to` by this app, and in `from`
/// by 3.x. A chat that went on in only one of the two is taken from there. One that went on in both
/// is kept twice, because no one but its writer can say which is the right one. A chat that is gone
/// from `to` was deleted here, and stays gone unless 3.x went on with it.
pub fn renew(from: &Path, to: &Path, progress: impl FnMut(f32)) -> Result<(Copied, Kept)> {
    let here = Library::open(to)?;
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let fresh = to.with_file_name(format!(".{name}.renewed"));
    remove_folder(&fresh)?;
    let copied = copy(from, &fresh, progress)?;
    let kept = keep(&here, &Library::open(&fresh)?).and_then(|kept| {
        let day = &js::date(now())[..10];
        let names =
            (1..).map(|n| if n == 1 { format!("{name} until {day}") } else { format!("{name} until {day} ({n})") });
        let mut free = names.map(|name| to.with_file_name(name)).filter(|path| !path.exists());
        let before = free.next().unwrap_or_default();
        fs::rename(to, &before).map_err(Error::file(to))?;
        fs::rename(&fresh, to).map_err(Error::file(to))?;
        Ok(Kept { before, ..kept })
    });
    if kept.is_err() {
        remove_folder(&fresh).ok();
    }
    Ok((copied, kept?))
}

/// Brings what was done in `here` over into `fresh`, a newer copy of the same library.
fn keep(here: &Library, fresh: &Library) -> Result<Kept> {
    let read = |root: &Path| -> Result<Value> {
        let path = root.join(STAMP);
        let text = fs::read_to_string(&path).map_err(Error::file(&path))?;
        serde_json::from_str(&text).map_err(|error| Error::damaged(&path, error))
    };
    let (old, new) = (read(here.root())?, read(fresh.root())?);
    let made = |stamp: &Value| stamp.get("made").and_then(Value::as_i64).unwrap_or(i64::MAX);
    let since = made(&old);
    let ours = old.get("ours").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    let ours: HashSet<&str> = ours.collect();

    let (mine, mut theirs) = (here.chats()?, fresh.chats()?);
    let list = mine.list()?;
    let there: HashMap<String, i64> = theirs.list()?.into_iter().map(|chat| (chat.id, chat.modified)).collect();
    let (mut kept, mut ids) = (Kept::default(), Vec::new());
    for chat in list.iter().filter(|chat| chat.modified > since || ours.contains(&*chat.id)) {
        let Some(mut chat) = mine.get(&chat.id)? else { continue };
        match there.get(&chat.id) {
            Some(modified) if *modified <= since => {
                chat.revision = theirs.get(&chat.id)?.map_or(0, |chat| chat.revision);
                let (all, modified) = (chat.messages.iter().map(|one| one.id.clone()).collect(), chat.modified);
                theirs.save(&mut chat, &all, modified)?;
            }
            went_on => {
                if went_on.is_some() {
                    chat.id = Random::new().uuid();
                    chat.title.push_str(" (from WackChatter 4)");
                    kept.twice += 1;
                }
                theirs.create(&chat)?;
            }
        }
        kept.chats += 1;
        ids.push(chat.id);
    }
    let still: HashSet<&str> = list.iter().map(|chat| &*chat.id).collect();
    for (id, _) in there.iter().filter(|(id, modified)| **modified <= since && !still.contains(&***id)) {
        theirs.remove(id)?;
    }

    let mut settings = fresh.settings()?;
    settings.keep(&here.settings()?);
    fresh.save_settings(&settings)?;
    for connection in settings.keys_changed() {
        fresh.set_key(connection, here.key(connection)?.as_ref())?;
    }

    fresh.keep_unsaved(&here.unsaved()?)?;

    let bin = here.root().join("backups");
    for file in if bin.is_dir() { list_files(&bin)? } else { Vec::new() } {
        let (from, to) = (bin.join(&file), fresh.root().join("backups").join(&file));
        if !to.exists() {
            crate::files::write(&to, &fs::read(&from).map_err(Error::file(&from))?)?;
        }
    }
    let from = new.get("from").and_then(Value::as_str).map(Path::new);
    stamp(fresh.root(), from, made(&new), &ids)?;
    Ok(kept)
}

/// Every file below `root` as a path from it, the database's own files left out.
fn list_files(root: &Path) -> Result<Vec<PathBuf>> {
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
