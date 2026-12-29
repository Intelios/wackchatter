//! Files: which ones belong to a library, and writing one so that a crash can't tear it.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::{Error, Result};

/// `name` inside `folder`, when it is a plain file name and the file is there. Names come out of
/// settings and cards, which other people write.
pub(crate) fn file_in(folder: &Path, name: &str) -> Option<PathBuf> {
    let plain = Path::new(name).file_name().is_some_and(|file| file == name);
    let path = folder.join(name);
    (plain && path.is_file()).then_some(path)
}

/// Droppings from Finder and sync clients, which nobody means to be part of a library.
pub(crate) fn is_junk(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    matches!(&*name, ".DS_Store" | "Thumbs.db" | "desktop.ini" | ".localized") || name.starts_with("._")
}

/// Writes a file whole or not at all: a crash leaves the old one or the new one. A file that is
/// there already keeps its permissions.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    put(path, bytes, false)
}

/// The same for a file that nobody else on this computer may read, not even while it is written.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    put(path, bytes, true)
}

fn put(path: &Path, bytes: &[u8], private: bool) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(Error::file(folder))?;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let beside = path.with_file_name(format!(".{name}.writing"));
    let done = (|| {
        // One a crash left behind would keep the permissions it has.
        fs::remove_file(&beside).ok();
        let mut options = fs::File::options();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if private {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        let mut file = options.open(&beside)?;
        if let Ok(old) = fs::metadata(path)
            && !private
        {
            file.set_permissions(old.permissions())?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&beside, path)
    })();
    done.map_err(|error| {
        fs::remove_file(&beside).ok();
        Error::file(path)(error)
    })
}

/// The most bytes of a name that are used. A file's name can have 255 in all.
const NAME: usize = 180;

/// A file name made of what somebody called something, good on a Mac and on Windows. `None` when
/// nothing of it can be used.
pub(crate) fn name(from: &str) -> Option<String> {
    let kept =
        |c: &char| !c.is_ascii_control() && !matches!(c, '/' | '\\' | '?' | '%' | '*' | ':' | '|' | '"' | '<' | '>');
    let name: String = from.chars().filter(kept).collect();
    // Windows drops dots and spaces at the end by itself, and one in front hides a file on a Mac.
    let name = name.trim_end_matches(['.', ' ']).trim_start_matches('.').trim();
    let device = || {
        let name = name.to_ascii_lowercase();
        let numbered = |start: &str| matches!(name.strip_prefix(start).map(str::as_bytes), Some([b'1'..=b'9']));
        matches!(&*name, "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt")
    };
    (!name.is_empty() && !device()).then(|| name[..name.floor_char_boundary(NAME)].trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_a_file_can_have() {
        let named = |from: &str| name(from);
        assert_eq!(named("The lamp room").as_deref(), Some("The lamp room"));
        assert_eq!(named("../../etc/passwd").as_deref(), Some("etcpasswd"));
        assert_eq!(named("a:b\"c\"?\n").as_deref(), Some("abc"));
        assert_eq!(named("ends. . ").as_deref(), Some("ends"));
        assert_eq!(named("灯台 — ü").as_deref(), Some("灯台 — ü"));
        for nothing in ["", " ", "...", "???", "NUL", "com3", "lpt9"] {
            assert_eq!(named(nothing), None, "{nothing:?}");
        }
        assert_eq!(named("com10").as_deref(), Some("com10"));
        assert_eq!(named(&"灯".repeat(300)).unwrap().len(), 180);
    }

    #[cfg(unix)]
    #[test]
    fn writing_over_a_file_keeps_it_private() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("deep/secrets.json");
        write(&path, b"one").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        write(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "nothing is left beside it");
        let nowhere = path.join("a file is no folder");
        assert!(write(&nowhere, b"x").is_err());
    }
}
