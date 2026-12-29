//! Copying a library.
//!
//! This is how 4.0 gets one from 3.x, so the original matters more than the copy. Its files are read
//! and nothing else, even while 3.x is running on them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{Value, json};
use wackchatter_story::{js, preset::Preset, random::Random};

use crate::vault::modified;
use crate::{Error, Library, Result, SCHEMA, STAMP, chats, is_junk};

mod merge;

/// The preset a new library comes with.
const DEFAULT: &str = "Default";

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
    let parent = vacant(to)?;
    if parent.starts_with(from) || from.starts_with(parent.join(to.file_name().unwrap_or_default())) {
        return Err(Error::Overlapping);
    }
    let copied = assemble(&parent, to, |staging| fill(from, staging, &mut progress))?;
    progress(1.0);
    Ok(copied)
}

/// The folder a new library goes into. `to` itself has to be new or empty.
fn vacant(to: &Path) -> Result<PathBuf> {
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
    fs::canonicalize(parent).map_err(Error::file(parent))
}

/// Puts a library together beside `to`, and gives it its name once it is whole.
fn assemble<T>(parent: &Path, to: &Path, fill: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let staging = parent.join(format!(".{name}.copying"));
    // Left by one that was interrupted. It has never been anybody's library.
    remove_folder(&staging)?;
    fs::create_dir(&staging).map_err(Error::file(&staging))?;
    let whole = fill(&staging).and_then(|whole| {
        if to.exists() {
            remove_folder(to)?;
        }
        fs::rename(&staging, to).map_err(Error::file(to))?;
        Ok(whole)
    });
    if whole.is_err() {
        remove_folder(&staging).ok();
    }
    whole
}

/// Makes a library with nobody in it in `root`, which has to be new or empty.
pub(crate) fn create(root: &Path) -> Result<()> {
    let parent = vacant(root)?;
    assemble(&parent, root, |root| {
        for folder in ["characters", "personas/avatars", "presets", "lorebooks", "backgrounds", "backups"] {
            let folder = root.join(folder);
            fs::create_dir_all(&folder).map_err(Error::file(&folder))?;
        }
        let made = now();
        // What the usage log knows it by.
        let marker = json!({ "app": "wackchatter", "version": 1, "created": js::date(made) });
        let database = Connection::open(root.join("chats.db"))?;
        database.execute_batch(chats::TABLES)?;
        database.close().map_err(|(_, error)| error)?;
        let settings = json!({ "presetId": DEFAULT });
        for (name, text) in [
            (".wackchatter".to_owned(), format!("{marker:#}\n")),
            // Nobody chose it, so it isn't noted as something that was.
            ("settings.json".to_owned(), format!("{settings:#}\n")),
            (format!("presets/{DEFAULT}.json"), Preset::default().to_json()),
        ] {
            crate::files::write(&root.join(name), text.as_bytes())?;
        }
        stamp(root, &Stamp { made, files: Some(dates(root)?), ..Stamp::default() })
    })
}

/// Copies the 3.x library in `from` to `to`, where there may be a library already that nobody has put
/// anybody into. What was done there, such as making a connection, stays.
pub fn begin_with(from: &Path, to: &Path, progress: impl FnMut(f32)) -> Result<Copied> {
    match Library::open(to) {
        Ok(library) if library.is_fresh()? => {
            let (copied, kept) = renew(from, to, progress)?;
            // Everything that was in it is in the new one, and nobody ever used it.
            remove_folder(&kept.before)?;
            Ok(copied)
        }
        _ => copy(from, to, progress),
    }
}

/// How many characters and chats there are in the 3.x library in `from`, which stays as it is.
pub fn count(from: &Path) -> Result<(usize, usize)> {
    let characters = Library { root: from.to_owned() }.character_files()?.len();
    let folder = std::env::temp_dir().join(format!("wackchatter-count-{}-{}", std::process::id(), now()));
    fs::create_dir(&folder).map_err(Error::file(&folder))?;
    let counted = copy_database(&from.join("chats.db"), &folder.join("chats.db"));
    remove_folder(&folder)?;
    Ok((characters, counted?.0))
}

pub(crate) fn remove_folder(folder: &Path) -> Result<()> {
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
        copied.bytes += carry(&from.join(file), &to.join(file))?;
        copied.files += 1;
        let ending = |ending: &str| file.extension().is_some_and(|found| found.eq_ignore_ascii_case(ending));
        copied.characters += usize::from(file.starts_with("characters") && ending("png"));
        copied.personas += usize::from(file.parent() == Some(Path::new("personas")) && ending("json"));
        progress(0.3 + 0.7 * (i + 1) as f32 / files.len() as f32);
    }
    copied.bytes += fs::metadata(&database).map_err(Error::file(&database))?.len();
    stamp(to, &Stamp { from: Some(from.to_owned()), made, files: Some(dates(to)?), ..Stamp::default() })?;
    Ok(copied)
}

/// Copies a file. When it was changed stays what it was: that is how a change made to the copy is
/// told apart. On a Mac the two share their space until one of them changes. The permissions come
/// along, which is what keeps the keys private.
pub(crate) fn carry(from: &Path, to: &Path) -> Result<u64> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(Error::file(folder))?;
    }
    let bytes = fs::copy(from, to).map_err(Error::file(from))?;
    let date = fs::metadata(from).and_then(|data| data.modified()).map_err(Error::file(from))?;
    fs::File::open(to).and_then(|file| file.set_modified(date)).map_err(Error::file(to))?;
    Ok(bytes)
}

/// The day it is, for the name of something.
pub(crate) fn day() -> String {
    js::date(now())[..10].to_owned()
}

/// A name for a library that is set aside, which nothing has yet.
pub(crate) fn free(root: &Path, why: &str) -> PathBuf {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let names = (1..).map(|n| if n == 1 { format!("{name} {why}") } else { format!("{name} {why} ({n})") });
    names.map(|name| root.with_file_name(name)).find(|path| !path.exists()).unwrap_or_default()
}

/// Milliseconds since 1970.
pub(crate) fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

/// When each file was changed, by its path in the library, in milliseconds since 1970.
pub(crate) type Dates = BTreeMap<PathBuf, i64>;

fn dates(root: &Path) -> Result<Dates> {
    let date = |file: PathBuf| {
        let date = fs::metadata(root.join(&file)).as_ref().map(modified).map_err(|_| ());
        date.ok().map(|date| (file, date))
    };
    Ok(list_files(root)?.into_iter().filter_map(date).collect())
}

/// What marks a library as 4.x's own.
#[derive(Clone, Debug, Default)]
pub(crate) struct Stamp {
    /// The library it was copied from.
    pub from: Option<PathBuf>,
    /// And when.
    pub made: i64,
    /// The files as they were in that one. Whatever is different here was done here.
    pub files: Option<Dates>,
    /// The chats, rounds and tournaments that were kept from the copy before this one.
    pub ours: Vec<String>,
    /// The files of characters who were given another name here: what each was called there, and is here.
    pub names: BTreeMap<String, String>,
}

impl Stamp {
    fn read(root: &Path) -> Result<Self> {
        let path = root.join(STAMP);
        let text = fs::read_to_string(&path).map_err(Error::file(&path))?;
        let json: Value = serde_json::from_str(&text).map_err(|error| Error::damaged(&path, error))?;
        let files = json.get("files").and_then(Value::as_object);
        let ours = json.get("ours").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        let names = json.get("names").and_then(Value::as_object).into_iter().flatten();
        Ok(Self {
            names: names.filter_map(|(there, here)| Some((there.clone(), here.as_str()?.to_owned()))).collect(),
            from: json.get("from").and_then(Value::as_str).map(PathBuf::from),
            made: json.get("made").and_then(Value::as_i64).unwrap_or(i64::MAX),
            files: files.map(|all| all.iter().filter_map(|(file, at)| Some((file.into(), at.as_i64()?))).collect()),
            ours: ours.map(str::to_owned).collect(),
        })
    }
}

pub(crate) fn stamp(root: &Path, stamp: &Stamp) -> Result<()> {
    let Stamp { from, made, files, ours, names } = stamp;
    let mut json = json!({ "version": 4, "made": made, "from": from, "ours": ours });
    if !names.is_empty() {
        json["names"] = json!(names);
    }
    if let Some(files) = files {
        let files = files.iter().filter_map(|(file, at)| Some((file.to_str()?.to_owned(), (*at).into())));
        json["files"] = Value::Object(files.collect());
    }
    crate::files::write(&root.join(STAMP), format!("{json:#}\n").as_bytes())
}

/// Notes that a character's file is called something else here than in 3.x, which goes on calling it what
/// it did. Without this, whatever is said to them there would come to nobody here.
pub(crate) fn note_name(root: &Path, from: &str, to: &str) -> Result<()> {
    let mut old = Stamp::read(root)?;
    if old.from.is_none() {
        return Ok(());
    }
    let there = old.names.iter().find(|(_, here)| *here == from).map(|(there, _)| there.clone());
    let there = there.unwrap_or_else(|| from.to_owned());
    // Somebody who was made here has no name there.
    let known = |file: &PathBuf| file.starts_with("characters") && file.file_name().is_some_and(|name| *name == *there);
    if !old.files.iter().flatten().any(|(file, _)| known(file)) {
        return Ok(());
    }
    if there == to {
        old.names.remove(&there);
    } else {
        old.names.insert(there, to.to_owned());
    }
    stamp(root, &old)
}

/// Which library this one was copied from, and when.
pub(crate) fn origin(root: &Path) -> Option<(PathBuf, i64)> {
    let stamp = Stamp::read(root).ok()?;
    Some((stamp.from?, stamp.made))
}

/// The 3.x library that `root` was copied from, if anything was written there since.
pub(crate) fn behind(root: &Path) -> Option<PathBuf> {
    let (from, made) = origin(root)?;
    let database = from.join("chats.db");
    let newer = |path: &Path| fs::metadata(path).is_ok_and(|data| modified(&data) > made);
    // Whatever was said last is still in the log.
    let went_on = [&database, &from.join("chats.db-wal")].into_iter().any(|path| newer(path))
        || list_files(&from).ok()?.iter().any(|file| newer(&from.join(file)));
    (went_on && database.is_file()).then_some(from)
}

/// Notes down which files a copy came with, for one that was made before that was done at once. What
/// was changed after it was made was changed here.
pub(crate) fn note_files(root: &Path) -> Result<()> {
    let old = Stamp::read(root)?;
    if old.from.is_none() || old.files.is_some() {
        return Ok(());
    }
    let mut files = dates(root)?;
    files.retain(|_, date| *date <= old.made);
    stamp(root, &Stamp { files: Some(files), ..old })
}

/// What a renewed copy kept of what was done here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// How many chats are new from 3.x, or went on there.
    pub fetched: usize,
    /// How many from here were kept.
    pub chats: usize,
    /// How many of them had gone on in 3.x as well. Each is there twice now.
    pub twice: usize,
    /// The cards, presets and other files that were made, changed or moved here.
    pub files: usize,
    /// How many of those had changed in 3.x as well, and are there twice now.
    pub files_twice: usize,
    /// Where the copy is that was here before.
    pub before: PathBuf,
}

impl Kept {
    /// Throws away the copy from before if no chat and no file was changed in it. All the rest that was done
    /// there is in the new one.
    pub fn tidy(&self) -> Result<bool> {
        let spare = self.chats == 0 && self.files == 0;
        if spare {
            remove_folder(&self.before)?;
        }
        Ok(spare)
    }
}

/// Copies the library in `from` once more, over the copy of it in `to`, and keeps what was done here
/// since. Nobody may have either open here. The copy that was there stays beside the new one.
///
/// Whatever is newer than the copy was changed after it was made: in `to` by this app, and in `from`
/// by 3.x. A chat that went on in only one of the two is taken from there. One that went on in both
/// is kept twice, because no one but its writer can say which is the right one. A chat that is gone
/// from `to` was deleted here, and stays gone unless 3.x went on with it. The files go the same way.
pub fn renew(from: &Path, to: &Path, progress: impl FnMut(f32)) -> Result<(Copied, Kept)> {
    let here = Library::open(to)?;
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let fresh = to.with_file_name(format!(".{name}.renewed"));
    remove_folder(&fresh)?;
    let copied = copy(from, &fresh, progress)?;
    let kept = keep(&here, &Library::open(&fresh)?).and_then(|kept| {
        let before = free(to, &format!("until {}", day()));
        fs::rename(to, &before).map_err(Error::file(to))?;
        fs::rename(&fresh, to).map_err(Error::file(to))?;
        Ok(Kept { before, ..kept })
    });
    if kept.is_err() {
        remove_folder(&fresh).ok();
    }
    Ok((copied, kept?))
}

/// Has the characters who were given another name here be called that in `fresh` as well, before anything
/// is compared.
fn rename(fresh: &Library, old: &mut Stamp, new: &mut Stamp) -> Result<()> {
    if old.names.is_empty() {
        return Ok(());
    }
    let (mut chats, mut settings) = (fresh.chats()?, fresh.settings()?);
    let names = std::mem::take(&mut old.names);
    for (there, now) in names {
        let files = fresh.character_files()?;
        let taken = files.iter().any(|file| file.avatar.to_lowercase() == now.to_lowercase());
        let same = there.to_lowercase() == now.to_lowercase();
        // 3.x has somebody else by that name now. Whoever this was is kept beside them, as any file is.
        if taken && !same {
            continue;
        }
        if let Some(file) = files.iter().find(|file| file.avatar == there) {
            fs::rename(&file.path, file.path.with_file_name(&now)).map_err(Error::file(&file.path))?;
        }
        chats.follow(&there, &now)?;
        settings.follow_character(&there, Some(&now));
        for dates in [&mut old.files, &mut new.files].into_iter().flatten() {
            let of = |file: &&PathBuf| file.starts_with("characters") && file.file_name() == Some(there.as_ref());
            if let Some(file) = dates.keys().find(of).cloned() {
                let date = dates.remove(&file).unwrap_or_default();
                dates.insert(file.with_file_name(&now), date);
            }
        }
        // The next copy comes with the old name again, whether they are still here or not.
        new.names.insert(there, now);
    }
    fresh.save_settings(&settings)
}

/// For a stamp that says nothing about files.
static NONE: Dates = Dates::new();

/// Brings what was done in `here` over into `fresh`, a newer copy of the same library.
fn keep(here: &Library, fresh: &Library) -> Result<Kept> {
    let (mut old, mut new) = (Stamp::read(here.root())?, Stamp::read(fresh.root())?);
    rename(fresh, &mut old, &mut new)?;
    let since = old.made;
    let ours: HashSet<&str> = old.ours.iter().map(String::as_str).collect();

    let (mut mine, mut theirs) = (here.chats()?, fresh.chats()?);
    let list = mine.list()?;
    let there: HashMap<String, i64> = theirs.list()?.into_iter().map(|chat| (chat.id, chat.modified)).collect();
    let fetched = there.values().filter(|modified| **modified > since).count();
    let (mut kept, mut ids) = (Kept { fetched, ..Kept::default() }, Vec::new());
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
    // Nothing of theirs was ever in a library that isn't a copy, so nobody took it out.
    let gone = there.iter().filter(|(id, modified)| **modified <= since && !still.contains(&***id));
    for (id, _) in gone.filter(|_| old.from.is_some()) {
        theirs.remove(id)?;
    }

    ids.extend(mine.arena()?.bring(&mut theirs.arena()?, old.from.is_some().then_some(since), &ours)?);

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
    let mut base = old.files.clone().unwrap_or_default();
    base.retain(|file, _| old.from.is_some() || here.root().join(file).exists());
    // What somebody threw out here stays out, though 3.x still has it.
    for file in base.keys().filter(|file| file.starts_with("backups") && !here.root().join(file).exists()) {
        let path = fresh.root().join(file);
        if path.exists() {
            fs::remove_file(&path).map_err(Error::file(&path))?;
        }
    }
    merge::bring(here.root(), fresh.root(), &base, new.files.as_ref().unwrap_or(&NONE), &mut kept)?;
    stamp(fresh.root(), &Stamp { ours: ids, ..new })?;
    Ok(kept)
}

/// Every file below `root` as a path from it, the database's own files left out.
pub(crate) fn list_files(root: &Path) -> Result<Vec<PathBuf>> {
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
