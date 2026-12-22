use std::collections::BTreeMap;

use super::*;
use crate::{Library, sample};

/// A library as 3.x would leave it: no stamp.
fn original(folder: &Path) -> PathBuf {
    let root = folder.join("old library #1 — ü");
    sample::write(&root, false).unwrap();
    fs::remove_file(root.join(STAMP)).unwrap();
    fs::write(root.join("secrets.json"), "{}").unwrap();
    fs::write(root.join(".DS_Store"), "x").unwrap();
    root
}

/// Every file with its bytes and permissions.
fn contents(root: &Path) -> BTreeMap<PathBuf, (Vec<u8>, bool)> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let readonly = fs::metadata(&path).unwrap().permissions().readonly();
                found.insert(path.strip_prefix(root).unwrap().to_owned(), (fs::read(&path).unwrap(), readonly));
            }
        }
    }
    found
}

#[test]
fn a_copy_is_complete_and_leaves_the_original_alone() {
    let folder = tempfile::tempdir().unwrap();
    let from = original(folder.path());
    let before = contents(&from);
    let to = folder.path().join("new/library");

    let mut heard = Vec::new();
    let copied = copy(&from, &to, |done| heard.push(done)).unwrap();
    assert_eq!((copied.chats, copied.characters, copied.personas), (4, 3, 3));
    assert_eq!(copied.messages, 1 + 600 + 17 + 6);
    assert!(heard.is_sorted() && heard.last() == Some(&1.0));
    assert!(before == contents(&from), "nothing in or beside the original changed");

    let library = Library::open(&to).unwrap();
    let list = library.chats().unwrap().list().unwrap();
    assert_eq!(list.iter().map(|chat| chat.messages).sum::<usize>(), copied.messages);
    assert!(to.join("secrets.json").is_file() && !to.join(".DS_Store").exists());
    assert_eq!(fs::read_dir(to.parent().unwrap()).unwrap().count(), 1, "no scaffolding left behind");
}

#[cfg(unix)]
#[test]
fn the_keys_stay_private() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let from = original(folder.path());
    fs::set_permissions(from.join("secrets.json"), fs::Permissions::from_mode(0o600)).unwrap();
    let to = folder.path().join("copy");
    copy(&from, &to, |_| ()).unwrap();
    assert_eq!(fs::metadata(to.join("secrets.json")).unwrap().permissions().mode() & 0o777, 0o600);
}

fn rename_chat(database: &Connection, title: &str) {
    database.execute("UPDATE chats SET title = ? WHERE id = ?", [title, sample::LAMP_ROOM]).unwrap();
}

fn title(root: &Path) -> String {
    Library::open(root).unwrap().chats().unwrap().get(sample::LAMP_ROOM).unwrap().unwrap().title
}

#[test]
fn what_3x_has_only_just_written_is_in_the_copy() {
    let folder = tempfile::tempdir().unwrap();
    let from = original(folder.path());
    let running = Connection::open(from.join("chats.db")).unwrap();
    running.pragma_update(None, "journal_mode", "wal").unwrap();
    rename_chat(&running, "Renamed a moment ago");
    assert!(fs::metadata(from.join("chats.db-wal")).unwrap().len() > 0);

    let to = folder.path().join("while it runs");
    let before = contents(&from);
    copy(&from, &to, |_| ()).unwrap();
    assert!(before == contents(&from), "not even the files SQLite keeps beside it");
    assert_eq!(title(&to), "Renamed a moment ago");
    rename_chat(&running, "And 3.x can carry on");

    // Now as a crash would leave it: the log is there, and nobody has the database open.
    let crashed = folder.path().join("crashed");
    fs::create_dir(&crashed).unwrap();
    for file in ["chats.db", "chats.db-wal"] {
        fs::copy(from.join(file), crashed.join(file)).unwrap();
    }
    let before = contents(&crashed);
    let to = folder.path().join("after a crash");
    copy(&crashed, &to, |_| ()).unwrap();
    assert!(before == contents(&crashed));
    assert!(!to.join("chats.db-wal").exists(), "everything is in the one file");
    assert_eq!(title(&to), "And 3.x can carry on");
}

#[test]
fn what_it_refuses() {
    let folder = tempfile::tempdir().unwrap();
    let from = original(folder.path());
    let full = folder.path().join("full");
    fs::create_dir(&full).unwrap();
    fs::write(full.join("mine.txt"), "mine").unwrap();

    let refused = |from: &Path, to: &Path| copy(from, to, |_| ()).unwrap_err();
    assert!(matches!(refused(&from, &full), Error::NotEmpty(_)));
    assert_eq!(fs::read_to_string(full.join("mine.txt")).unwrap(), "mine");
    assert!(matches!(refused(&full, &folder.path().join("x")), Error::NoLibrary(_)));
    assert!(matches!(refused(&from, &from.join("inside")), Error::Overlapping));
    assert!(matches!(Library::open(&from).unwrap_err(), Error::NotACopy(_)));

    let set = |version: &str| {
        let database = Connection::open(from.join("chats.db")).unwrap();
        database.execute("UPDATE meta SET value = ?", [version]).unwrap();
    };
    let to = folder.path().join("never");
    set("14");
    assert!(matches!(refused(&from, &to), Error::Older));
    set("19");
    assert!(matches!(refused(&from, &to), Error::Newer));
    assert!(!to.exists() && !folder.path().join(".never.copying").exists());
}
