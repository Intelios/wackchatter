use super::*;
use crate::{Key, sample};

fn library(root: &Path) -> Library {
    fs::create_dir_all(root).unwrap();
    sample::write(root, false).unwrap();
    let library = Library::open(root).unwrap();
    library.set_key("mine", Key::new("sk-secret").as_ref()).unwrap();
    library
}

/// Every file, with what is in it. The database reads differently once it was opened.
fn contents(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let read = |file: PathBuf| (file.clone(), fs::read(root.join(&file)).unwrap());
    list_files(root).unwrap().into_iter().map(read).collect()
}

#[test]
fn a_library_moves_and_is_found_again() {
    let folder = tempfile::tempdir().unwrap();
    let place = Whereabouts::new(folder.path().join("Library"), Some(folder.path().join("library.json")));
    assert_eq!(place.root(), place.usual());
    library(&place.root());
    let before = contents(&place.root());

    let to = folder.path().join("Elsewhere/My stories");
    fs::create_dir_all(&to).unwrap();
    fs::write(to.join(".DS_Store"), "x").unwrap();
    let verdict = inspect(to.to_str().unwrap(), &place.root());
    assert_eq!(verdict.spot, Spot::Free { same_disk: true });
    let moved = relocate(&place.root(), &verdict.path, |to| place.choose(to), |_| ()).unwrap();
    assert_eq!((moved, place.root()), (Moved::default(), verdict.path.clone()));
    assert!(!place.usual().exists() && contents(&place.root()) == before);

    // And back, from a disk of its own, where it has to be copied.
    let home = place.usual().to_owned();
    let mut heard = 0.0;
    let moved = copy_over(&place.root(), &home, |to| place.choose(to), &mut |done| heard = done).unwrap();
    let left = moved.left.unwrap();
    assert!(left.file_name().unwrap().to_string_lossy().starts_with("My stories moved 2"));
    assert_eq!((place.root(), heard), (home, 1.0));
    assert!(contents(&place.root()) == before && contents(&left) == before);
    assert!(!folder.path().join("library.json").exists(), "the usual place needs no note");
    assert_eq!(Library::open(place.root()).unwrap().chats().unwrap().list().unwrap().len(), 4);
}

#[test]
fn a_move_that_fails_leaves_everything_where_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let from = folder.path().join("Library");
    let open = library(&from).chats().unwrap();
    let before = contents(&from);
    let to = folder.path().join("New");
    let fails = |_: &Path| Err(Error::Overlapping);
    assert!(matches!(relocate(&from, &to, fails, |_| ()), Err(Error::InUse)), "somebody has it open");
    drop(open);
    assert!(matches!(relocate(&from, &to, fails, |_| ()), Err(Error::Overlapping)));
    assert!(matches!(copy_over(&from, &to, fails, &mut |_| ()), Err(Error::Overlapping)));
    fs::create_dir(&to).unwrap();
    fs::write(to.join("diary.txt"), "x").unwrap();
    assert!(matches!(relocate(&from, &to, |_| Ok(()), |_| ()), Err(Error::NotEmpty(_))));
    assert!(contents(&from) == before);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
}

#[test]
fn what_is_said_of_a_folder() {
    let folder = tempfile::tempdir().unwrap();
    let folder = fs::canonicalize(folder.path()).unwrap();
    let here = folder.join("Library");
    library(&here);
    let says = |typed: &str| match inspect(typed, &here).spot {
        Spot::No(why) => why,
        spot => format!("{spot:?}"),
    };
    let at = |name: &str| folder.join(name).to_str().unwrap().to_owned();
    assert_eq!(says("  "), "Enter a folder.");
    assert_eq!(says("stories"), "Use a full path, from the top of the disk.");
    assert_eq!(says("/"), "That is the top of the disk. Pick a folder inside it.");
    assert_eq!(says("/usr/share/stories"), "/usr belongs to the system.");
    assert!(says("~").starts_with("That is your home folder itself."));
    assert_eq!(says(&at("Library")), "Same");
    assert!(says(&at("Library/deeper")).ends_with("are inside one another."));
    assert!(says(folder.to_str().unwrap()).ends_with("are inside one another."));
    assert!(says(&at("not/there")).starts_with("There is no folder"));
    assert_eq!(says(&at("new")), "Free { same_disk: true }");
    fs::write(folder.join("file"), "x").unwrap();
    assert_eq!(says(&at("file")), "That is a file, not a folder.");
    fs::create_dir(folder.join("Letters")).unwrap();
    for n in 1..=4 {
        fs::write(folder.join(format!("Letters/{n}.txt")), "x").unwrap();
    }
    assert!(says(&at("Letters")).starts_with("There are other files in that folder (1.txt, 2.txt, 3.txt, …)."));

    let other = folder.join("Other");
    library(&other);
    let Spot::Library(holds) = inspect(&at("Other"), &here).spot else { panic!("a library") };
    assert_eq!((holds.characters, holds.presets, holds.lorebooks), (3, 1, 1));
    assert!(holds.used.is_some());
    assert!(says(&at("Other/characters/Mine")).starts_with("That is inside another library"));
    // One of 3.x is only ever copied.
    fs::remove_file(other.join(crate::STAMP)).unwrap();
    assert!(says(&at("Other")).contains("belongs to WackChatter 3"));
}

#[test]
fn a_folder_that_is_synced_is_warned_about() {
    let whose = |path: &str| synced(Path::new(path));
    assert_eq!(whose("/Users/a/Dropbox (Work)/Chats"), Some("Dropbox"));
    assert_eq!(whose("/Users/a/Library/Mobile Documents/com~apple~CloudDocs/Chats"), Some("iCloud Drive"));
    assert_eq!(whose("/Users/a/Library/CloudStorage/GoogleDrive-a@b.c/My Drive/Chats"), Some("Google Drive"));
    assert_eq!(whose("/Users/a/Library/CloudStorage/Something/Chats"), Some("a cloud folder"));
    assert_eq!(whose("/Users/a/Box/Chats"), Some("Box"));
    for plain in ["/Users/a/Boxes/Chats", "/Users/a/Megaphone", "/Users/a/Dropboxes", "/Users/a/Documents/WackChatter"]
    {
        assert_eq!(whose(plain), None, "{plain}");
    }
}
