//! A backup: the whole library in one zip.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::json;
use wackchatter_story::js;
use wackchatter_story::random::Random;

use crate::backup::{list_files, now};
use crate::zip::Zip;
use crate::{Error, Library, Result};

/// What a backup made now is called, without its ending. The folder inside it goes by the same.
pub fn backup_name() -> String {
    let at = Timestamp::now().to_zoned(TimeZone::system());
    format!("wackchatter-library-{}", at.strftime("%Y-%m-%d-%H%M"))
}

/// A file that is gone again once this is.
struct Passing(PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Library {
    /// Puts everything into a zip at `to`, which is only there once it is whole. Unpacked, it is a
    /// library again. The keys go in when `keys` says so: anybody who has the file can read them.
    /// `goes_on` hears how much is done, from 0 to 1, and says whether to go on.
    pub fn back_up(&self, to: &Path, keys: bool, version: &str, mut goes_on: impl FnMut(f32) -> bool) -> Result<()> {
        let root = fs::canonicalize(&self.root).map_err(Error::file(&self.root))?;
        let folder = to.parent().unwrap_or(Path::new("/"));
        if fs::canonicalize(folder).map_err(Error::file(folder))?.starts_with(&root) {
            return Err(Error::Overlapping);
        }
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        let stem = to.file_stem().unwrap_or_default().to_string_lossy();

        // SQLite copies what is in the database at one moment, whoever writes to it meanwhile.
        let chats = Passing(std::env::temp_dir().join(format!("wackchatter-{}.db", Random::new().uuid())));
        self.chats()?.copy_to(&chats.0)?;

        let staging = Passing(to.with_file_name(format!(".{name}.writing")));
        let file = fs::File::create(&staging.0).map_err(Error::file(to))?;
        let mut zip = Zip::new(BufWriter::with_capacity(1 << 20, file));
        let put = |error| Error::file(to)(error);
        let files = list_files(&self.root)?;
        let files = files.iter().filter(|file| wanted(file, keys));
        let mut all = vec![(PathBuf::from("chats.db"), chats.0.clone())];
        all.extend(files.map(|file| (file.clone(), self.root.join(file))));
        let sizes = all.iter().map(|(_, path)| fs::metadata(path).map_or(0, |about| about.len()));
        let (whole, mut done) = (sizes.sum::<u64>().max(1), 0);

        let about = json!({
            "app": "wackchatter",
            "kind": "library-backup",
            "version": 1,
            "created": js::date(now()),
            "appVersion": version,
            "schemaVersion": crate::SCHEMA.end(),
            "source": self.root,
            "includesSecrets": keys,
            "files": all.len() + 1,
        });
        let about = format!("{about:#}\n");
        zip.file(format!("{stem}/backup.json"), about.as_bytes(), about.len() as u64, now(), 0o100_644).map_err(put)?;
        for (name, path) in all {
            let file = match fs::File::open(&path) {
                // Somebody deleted it a moment ago.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                file => file.map_err(Error::file(&path))?,
            };
            let about = file.metadata().map_err(Error::file(&path))?;
            // A zip has these between folders, on every system.
            let inside: Vec<_> = name.iter().map(|part| part.to_string_lossy()).collect();
            let name = format!("{stem}/{}", inside.join("/"));
            zip.file(name, file, about.len(), modified(&about), mode(&about)).map_err(put)?;
            done += about.len();
            if !goes_on(done as f32 / whole as f32) {
                return Err(Error::Stopped);
            }
        }
        let file = zip.finish().map_err(put)?.into_inner().map_err(|error| put(error.into_error()))?;
        file.sync_all().map_err(put)?;
        fs::rename(&staging.0, to).map_err(put)
    }
}

/// Whether a file belongs in a backup.
fn wanted(file: &Path, keys: bool) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    match file.to_str() {
        Some("secrets.json") => keys,
        // The one of the backup this library came out of.
        Some("backup.json") => false,
        // Half a file, which a crash or another thread left there.
        _ => !(name.starts_with('.') && name.ends_with(".writing")),
    }
}

pub(crate) fn modified(about: &fs::Metadata) -> i64 {
    let since = about.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    since.and_then(|since| i64::try_from(since.as_millis()).ok()).unwrap_or(0)
}

#[cfg(unix)]
fn mode(about: &fs::Metadata) -> u32 {
    std::os::unix::fs::MetadataExt::mode(about)
}

#[cfg(not(unix))]
fn mode(_: &fs::Metadata) -> u32 {
    0o100_644
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::{Key, sample};

    #[test]
    fn a_backup_unpacks_into_a_library() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("Library");
        fs::create_dir(&root).unwrap();
        sample::write(&root, false).unwrap();
        let library = Library::open(&root).unwrap();
        library.set_key("mine", Key::new("sk-secret").as_ref()).unwrap();
        let mut open = library.chats().unwrap();
        let mut chat = open.get(sample::LAMP_ROOM).unwrap().unwrap();
        chat.title = "Only just renamed".into();
        open.save(&mut chat, &std::collections::HashSet::new(), 5).unwrap();

        for keys in [false, true] {
            let to = folder.path().join(format!("Backup {keys}.zip"));
            let mut heard = 0.0;
            library
                .back_up(&to, keys, "4.0.0", |done| {
                    heard = done;
                    true
                })
                .unwrap();
            assert!((heard - 1.0_f32).abs() < 1e-3);
            let into = folder.path().join("out");
            let unzip = Command::new("unzip").arg("-q").arg(&to).arg("-d").arg(&into).status().unwrap();
            assert!(unzip.success());
            let back = Library::open(into.join(format!("Backup {keys}"))).unwrap();
            assert_eq!(back.chats().unwrap().get(sample::LAMP_ROOM).unwrap().unwrap(), chat);
            assert_eq!(back.key("mine").unwrap().map(|key| key.reveal().to_owned()), keys.then(|| "sk-secret".into()));
            let names = |library: &Library| {
                let mut all = list_files(library.root()).unwrap();
                all.retain(|file| !matches!(file.to_str(), Some("backup.json" | "secrets.json")));
                all
            };
            assert_eq!(names(&back), names(&library));
        }
        let left = fs::read_dir(folder.path()).unwrap().count();
        assert_eq!(left, 4, "the library, two backups and what came out of them");
        assert!(matches!(library.back_up(&root.join("inside.zip"), false, "", |_| true), Err(Error::Overlapping)));
        assert!(matches!(library.back_up(&folder.path().join("no.zip"), false, "", |_| false), Err(Error::Stopped)));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), left, "nothing of it stays");
    }
}
