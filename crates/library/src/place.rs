//! Where the library is, and moving it somewhere else.
//!
//! It can't say so itself, so a note beside its usual place does. The order of a move is what keeps
//! it from losing anything: the library is whole in its new place first, then the note is written,
//! and only then is anything done to the old one. Until the note is written, everything can go back.

use std::fs;
use std::path::{Component, Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use wackchatter_story::random::Random;

use crate::backup::{carry, day, free, list_files, remove_folder};
use crate::files::{self, is_junk};
use crate::vault::modified;
use crate::{Error, Library, Result};

/// Where to look for the library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Whereabouts {
    usual: PathBuf,
    /// Says where it was moved to. Without it, it can't be moved.
    note: Option<PathBuf>,
}

impl Whereabouts {
    /// `WACKCHATTER_LIBRARY` names it, or it is in its own folder in Application Support unless
    /// somebody moved it.
    pub fn find() -> Option<Self> {
        if let Some(root) = std::env::var_os("WACKCHATTER_LIBRARY").filter(|root| !root.is_empty()) {
            return Some(Self::new(root.into(), None));
        }
        let folder = dirs::data_dir()?.join("WackChatter");
        Some(Self::new(folder.join("Library"), Some(folder.join("library.json"))))
    }

    pub fn new(usual: PathBuf, note: Option<PathBuf>) -> Self {
        Self { usual, note }
    }

    /// Where it is when nobody moved it.
    pub fn usual(&self) -> &Path {
        &self.usual
    }

    /// A file of this name for what belongs to this computer and not to a library. There is none for a library
    /// that somebody only tries something on.
    pub fn beside(&self, name: &str) -> Option<PathBuf> {
        Some(self.note.as_ref()?.with_file_name(name))
    }

    pub fn can_move(&self) -> bool {
        self.note.is_some()
    }

    /// Where it is. A note nobody can read is none.
    pub fn root(&self) -> PathBuf {
        let read = |note: &PathBuf| {
            let note: Value = serde_json::from_str(&fs::read_to_string(note).ok()?).ok()?;
            Some(PathBuf::from(note.get("library")?.as_str()?)).filter(|root| root.is_absolute())
        };
        self.note.as_ref().and_then(read).unwrap_or_else(|| self.usual.clone())
    }

    /// Notes down that it is there from now on.
    pub fn choose(&self, root: &Path) -> Result<()> {
        let Some(note) = &self.note else { return Ok(()) };
        if root != self.usual {
            return files::write(note, format!("{:#}\n", json!({ "version": 1, "library": root })).as_bytes());
        }
        match fs::remove_file(note) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::file(note)(error)),
            _ => Ok(()),
        }
    }
}

/// What would become of a folder somebody picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// The folder, wherever links in it lead.
    pub path: PathBuf,
    pub spot: Spot,
    /// What somebody should know before they do it.
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    /// The library is there already.
    Same,
    /// The library can be moved into it.
    Free { same_disk: bool },
    /// There is one in it that can be used instead.
    Library(Holds),
    /// Why it can't be used.
    No(String),
}

/// What is in a library, as far as can be told from the outside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holds {
    pub characters: usize,
    pub presets: usize,
    pub lorebooks: usize,
    /// When it was last used, in milliseconds since 1970.
    pub used: Option<i64>,
}

/// What became of a move.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    /// Where the old one is, when it had to be copied. Nobody but its owner deletes it.
    pub left: Option<PathBuf>,
    pub warnings: Vec<String>,
}

/// Follows every link in a path as far as it exists, and keeps the rest.
fn real(path: &Path) -> PathBuf {
    for head in path.ancestors() {
        if let (Ok(real), Ok(tail)) = (fs::canonicalize(head), path.strip_prefix(head)) {
            return if tail.as_os_str().is_empty() { real } else { real.join(tail) };
        }
    }
    path.to_owned()
}

/// Whose folder this is in, when it is one that is kept the same on several computers.
pub(crate) fn synced(path: &Path) -> Option<&'static str> {
    const STARTS: [(&str, &str); 13] = [
        ("dropbox", "Dropbox"),
        ("mobile documents", "iCloud Drive"),
        ("icloud drive", "iCloud Drive"),
        ("onedrive", "OneDrive"),
        ("google drive", "Google Drive"),
        ("googledrive", "Google Drive"),
        ("my drive", "Google Drive"),
        ("pcloud", "pCloud"),
        ("nextcloud", "Nextcloud"),
        ("owncloud", "ownCloud"),
        ("megasync", "MEGA"),
        ("syncthing", "Syncthing"),
        ("cloudstorage", "a cloud folder"),
    ];
    const WHOLE: [(&str, &str); 4] = [("box", "Box"), ("box sync", "Box"), ("mega", "MEGA"), ("sync.com", "Sync.com")];
    let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy().to_lowercase()).collect();
    let known = |(name, of): &(&'static str, &'static str), whole: bool| {
        let here = |part: &String| match part.strip_prefix(name) {
            Some(rest) => rest.is_empty() || !whole && rest.starts_with([' ', '-', '(']) || *part == "pclouddrive",
            None => false,
        };
        parts.iter().any(here).then_some(*of)
    };
    STARTS.iter().find_map(|one| known(one, false)).or_else(|| WHOLE.iter().find_map(|one| known(one, true)))
}

/// What to know about a library in this folder.
pub fn warnings(path: &Path) -> Vec<String> {
    let mut all = Vec::new();
    if let Some(whose) = synced(path) {
        all.push(format!(
            "Inside {whose}. Syncing can copy the chats while they are being written, or let two computers write them \
             at once, and either damages them. Use it on one computer at a time, and let the folder finish syncing \
             before you quit."
        ));
        all.push(
            "Your API keys are in this folder too, so they will be uploaded. They are no longer only on this computer."
                .into(),
        );
    }
    if path.starts_with(real(&std::env::temp_dir())) {
        all.push("Inside the folder for temporary files, which the system empties by itself.".into());
    }
    all
}

/// The disk something is on.
#[cfg(unix)]
fn disk(path: &Path) -> Option<u64> {
    let there = path.ancestors().find_map(|path| fs::metadata(path).ok())?;
    Some(std::os::unix::fs::MetadataExt::dev(&there))
}

#[cfg(not(unix))]
fn disk(path: &Path) -> Option<u64> {
    path.components().next().and_then(|disk| match disk {
        Component::Prefix(disk) => {
            Some(disk.as_os_str().to_string_lossy().bytes().fold(0, |sum, b| sum * 31 + u64::from(b)))
        }
        _ => None,
    })
}

/// What is in a folder, leaving out what Finder and others drop into every one.
fn entries(folder: &Path) -> Vec<String> {
    let names = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.file_name());
    let mut names: Vec<_> = names.filter(|name| !is_junk(name)).map(|name| name.to_string_lossy().into()).collect();
    names.sort();
    names
}

/// Whether a file can be made there. Asking the system about it says yes too often.
fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".{}.writing", Random::new().uuid()));
    let made = fs::write(&probe, "").is_ok();
    let _ = fs::remove_file(probe);
    made
}

/// Looks at a folder somebody typed or picked, and leaves everything in it as it is. The library is
/// in `current`.
pub fn inspect(typed: &str, current: &Path) -> Verdict {
    #[cfg(unix)]
    const SYSTEM: &[&str] = &[
        "/System",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/private/etc",
        "/dev",
        "/Applications",
        "/opt",
        "/Library",
        "/proc",
    ];
    #[cfg(not(unix))]
    const SYSTEM: &[&str] = &["C:\\Windows", "C:\\Program Files", "C:\\Program Files (x86)", "C:\\ProgramData"];

    let typed = typed.trim();
    let no = |path: &Path, why: String| Verdict { path: path.to_owned(), spot: Spot::No(why), warnings: Vec::new() };
    if typed.is_empty() || typed.contains('\0') {
        return no(Path::new(typed), "Enter a folder.".into());
    }
    let home = dirs::home_dir().unwrap_or_default();
    let path = match typed.strip_prefix('~') {
        Some("") => home.clone(),
        Some(rest) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(typed),
    };
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return no(&path, "Use a full path, from the top of the disk.".into());
    }
    let (path, current) = (real(&path), real(current));
    let no = |why: String| no(&path, why);
    let Some(parent) = path.parent() else {
        return no("That is the top of the disk. Pick a folder inside it.".into());
    };
    if let Some(system) = SYSTEM.iter().find(|system| path.starts_with(system)) {
        return no(format!("{system} belongs to the system."));
    }
    if path == real(&home) {
        return no(
            "That is your home folder itself. Pick a folder inside it, so that the library stays together.".into()
        );
    }
    if path == current {
        return Verdict { spot: Spot::Same, warnings: warnings(&path), path };
    }
    if path.starts_with(&current) || current.starts_with(&path) {
        return no(format!("That and your current folder, {}, are inside one another.", current.display()));
    }
    if let Some(around) = parent.ancestors().find(|folder| folder.join("chats.db").exists()) {
        return no(format!("That is inside another library, {}.", around.display()));
    }
    match fs::metadata(parent) {
        Ok(about) if about.is_dir() => {}
        Ok(_) => return no(format!("{} is a file, not a folder.", parent.display())),
        Err(_) => return no(format!("There is no folder {}. Make it first.", parent.display())),
    }
    let exists = path.exists();
    if exists && !path.is_dir() {
        return no("That is a file, not a folder.".into());
    }
    let into = if exists { &path } else { parent };
    if !writable(into) {
        return no(format!("Nothing can be written to {}.", into.display()));
    }
    if path.join("chats.db").exists() {
        // It says itself whether this version can use it.
        return match Library::open(&path) {
            Ok(library) => Verdict { spot: Spot::Library(library.holds()), warnings: warnings(&path), path },
            Err(why) => no(why.to_string()),
        };
    }
    let there = entries(&path);
    if !there.is_empty() {
        let more = if there.len() > 3 { ", …" } else { "" };
        return no(format!(
            "There are other files in that folder ({}{more}). Pick an empty one, or one that holds a WackChatter library.",
            there[..there.len().min(3)].join(", ")
        ));
    }
    let same_disk = disk(&path).is_some_and(|there| Some(there) == disk(&current));
    Verdict { spot: Spot::Free { same_disk }, warnings: warnings(&path), path }
}

impl Library {
    fn holds(&self) -> Holds {
        let changed = |name: &str| fs::metadata(self.root.join(name)).ok().map(|about| modified(&about));
        Holds {
            characters: self.character_files().map_or(0, |all| all.len()),
            presets: self.presets().map_or(0, |all| all.len()),
            lorebooks: self.lorebooks().map_or(0, |all| all.len()),
            used: ["chats.db", "settings.json"].into_iter().filter_map(changed).max(),
        }
    }

    /// How much room it takes: its bytes and how many files they are in.
    pub fn size(&self) -> Result<(u64, usize)> {
        let files = list_files(&self.root)?;
        let long = |file: &Path| fs::metadata(self.root.join(file)).map_or(0, |about| about.len());
        let chats = ["chats.db", "chats.db-wal"].into_iter().map(|file| long(Path::new(file))).sum::<u64>();
        Ok((chats + files.iter().map(|file| long(file)).sum::<u64>(), files.len() + 1))
    }
}

/// Moves the library in `from`, which nobody may have open, to `to`. `settle` is asked to write down
/// where it is, and if that fails, it goes back. `progress` hears how much is done, from 0 to 1.
pub fn relocate(
    from: &Path,
    to: &Path,
    settle: impl FnOnce(&Path) -> Result<()>,
    mut progress: impl FnMut(f32),
) -> Result<Moved> {
    // The library itself, and not a link to it.
    let from = &real(from);
    // What SQLite keeps beside an open database is gone once the last one closed it.
    if from.join("chats.db-wal").exists() {
        return Err(Error::InUse);
    }
    if !entries(to).is_empty() {
        return Err(Error::NotEmpty(to.to_owned()));
    }
    // It has nothing in it that anybody made, and nothing can take its name while it is there.
    let was_there = to.exists();
    if was_there {
        remove_folder(to)?;
    }
    let go_back = |error| {
        if was_there {
            let _ = fs::create_dir(to);
        }
        error
    };
    match fs::rename(from, to) {
        Ok(()) => {
            if let Err(error) = settle(to) {
                fs::rename(to, from).map_err(Error::file(from))?;
                return Err(go_back(error));
            }
            progress(1.0);
            Ok(Moved { left: None, warnings: private(to) })
        }
        // Another disk.
        Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
            copy_over(from, to, settle, &mut progress).map_err(go_back)
        }
        Err(error) => Err(go_back(Error::file(to)(error))),
    }
}

/// The same when it can't simply be given another name.
fn copy_over(
    from: &Path,
    to: &Path,
    settle: impl FnOnce(&Path) -> Result<()>,
    progress: &mut impl FnMut(f32),
) -> Result<Moved> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let staging = to.with_file_name(format!(".{name}.moving"));
    // Left by a move that was interrupted. It has never been anybody's library.
    remove_folder(&staging)?;
    let filled = (|| {
        let mut files = list_files(from)?;
        files.push("chats.db".into());
        for (n, file) in files.iter().enumerate() {
            let (there, here) = (staging.join(file), from.join(file));
            carry(&here, &there)?;
            let long = |path: &Path| fs::metadata(path).map(|about| about.len()).map_err(Error::file(path));
            if long(&there)? != long(&here)? {
                return Err(Error::damaged(&there, "it wasn't copied whole"));
            }
            progress((n + 1) as f32 / files.len() as f32);
        }
        let database = Connection::open_with_flags(staging.join("chats.db"), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let verdict: String = database.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        if verdict != "ok" {
            return Err(Error::damaged(&staging.join("chats.db"), verdict));
        }
        drop(database);
        fs::rename(&staging, to).map_err(Error::file(to))
    })();
    if let Err(error) = filled {
        let _ = remove_folder(&staging);
        return Err(error);
    }
    if let Err(error) = settle(to) {
        remove_folder(to)?;
        return Err(error);
    }
    // It stays, under a name that says what it is.
    let left = free(from, &format!("moved {}", day()));
    fs::rename(from, &left).map_err(Error::file(from))?;
    Ok(Moved { left: Some(left), warnings: private(to) })
}

/// Keeps the keys from everybody else on this computer, and says so when the disk can't. Most
/// sticks and many external disks can't.
fn private(root: &Path) -> Vec<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let keys = root.join("secrets.json");
        if keys.exists() {
            let _ = fs::set_permissions(&keys, fs::Permissions::from_mode(0o600));
            if !fs::metadata(&keys).is_ok_and(|about| about.permissions().mode() & 0o077 == 0) {
                return vec![
                    "This disk can't keep files private, so other people on this computer can read your API \
                             keys."
                        .into(),
                ];
            }
        }
    }
    let _ = root;
    Vec::new()
}

#[cfg(test)]
mod tests;
