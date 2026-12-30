use std::collections::BTreeMap;

use wackchatter_story::arena::Round;
use wackchatter_story::arena::bracket::{Bracket, Match};
use wackchatter_story::chat::{Chat, Sender};

use super::*;
use crate::{Chats, Key, sample};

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

#[test]
fn a_file_keeps_its_date() {
    let folder = tempfile::tempdir().unwrap();
    let from = original(folder.path());
    let then = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    fs::File::open(from.join("settings.json")).unwrap().set_modified(then).unwrap();
    let to = folder.path().join("copy");
    copy(&from, &to, |_| ()).unwrap();
    assert_eq!(fs::metadata(to.join("settings.json")).unwrap().modified().unwrap(), then);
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

/// Both of them at once: 3.x, which goes on with its own library, and this app on its copy.
struct Both {
    folder: tempfile::TempDir,
    from: PathBuf,
    to: PathBuf,
}

impl Both {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (original(folder.path()), folder.path().join("Library"));
        copy(&from, &to, |_| ()).unwrap();
        Self { folder, from, to }
    }

    fn made(&self) -> i64 {
        let stamp = fs::read_to_string(self.to.join(STAMP)).unwrap();
        serde_json::from_str::<Value>(&stamp).unwrap()["made"].as_i64().unwrap()
    }

    /// Goes on with a chat in 3.x.
    fn theirs(&self, id: &str, title: &str) {
        let database = Connection::open(self.from.join("chats.db")).unwrap();
        let now = self.made() + 2;
        database.execute("UPDATE chats SET title = ?, modified = ? WHERE id = ?", (title, now, id)).unwrap();
    }

    fn chats(&self) -> Chats {
        Library::open(&self.to).unwrap().chats().unwrap()
    }

    /// Says something in a chat here.
    fn ours(&self, id: &str, says: &str) -> Chat {
        let (mut chats, now) = (self.chats(), self.made() + 1);
        let mut chat = chats.get(id).unwrap().unwrap();
        let new = chat.say(format!("{id}-{says}"), "Sam", Sender::NoPersona, says, "now");
        chats.save(&mut chat, &HashSet::from([new]), now).unwrap();
        chat
    }

    fn titles(&self) -> Vec<String> {
        let mut titles: Vec<_> = self.chats().list().unwrap().into_iter().map(|chat| chat.title).collect();
        titles.sort();
        titles
    }
}

#[test]
fn a_renewed_copy_keeps_what_was_done_here() {
    let both = Both::new();
    both.theirs(sample::LONG, "Went on there");
    both.ours(sample::LAMP_ROOM, "Went on here");
    both.theirs("the-form", "Went on in both");
    both.ours("the-form", "Went on in both");
    let mut chats = both.chats();
    chats.delete(sample::FERRY_LOG, 5).unwrap();
    let long = chats.get(sample::LONG).unwrap().unwrap();
    let mut new = long.branch(&long.messages[9].id, both.made() + 1).unwrap();
    new.title = "Began here".into();
    chats.create(&new).unwrap();
    drop(chats);
    let here = Library::open(&both.to).unwrap();
    let mut settings = here.settings().unwrap();
    assert!(settings.set("personaId", "wren") && !settings.set("personaId", "wren"));
    let made = crate::Connection { id: "mine".into(), name: "Made here".into(), ..Default::default() };
    settings.put_connection(&made);
    settings.note_key("mine");
    here.set_key("mine", Key::new("sk-made-here").as_ref()).unwrap();
    here.save_settings(&settings).unwrap();
    let mut spelling = here.spelling().unwrap();
    spelling.add("smol");
    spelling.note("teh", "the");
    here.save_spelling(&spelling).unwrap();
    let theirs = both.from.join("settings.json");
    let changed = fs::read_to_string(&theirs).unwrap().replace("\"sam\"", "\"nobody\"").replace("0.55", "0.3");
    fs::write(&theirs, changed).unwrap();

    let before = contents(&both.from);
    // Twice, because what was kept the first time is older than the second copy.
    for round in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let (copied, kept) = renew(&both.from, &both.to, |_| ()).unwrap();
        assert_eq!((copied.chats, kept.chats, kept.twice), (4, 3, 1 - round), "round {round}");
        assert!(Library::open(&kept.before).is_ok(), "the one before is still a library");
        assert_eq!(
            both.titles(),
            ["Began here", "The form (from WackChatter 4)", "The lamp room", "Went on in both", "Went on there"],
            "round {round}"
        );
        let chats = both.chats();
        let last = |id: &str| chats.get(id).unwrap().unwrap().messages.last().unwrap().text().to_owned();
        assert_eq!(last(sample::LAMP_ROOM), "Went on here");
        assert_ne!(last("the-form"), "Went on in both");
        assert!(chats.get(&new.id).unwrap().unwrap() == new);
        let library = Library::open(&both.to).unwrap();
        let settings = library.settings().unwrap();
        assert_eq!((settings.persona(), settings.background_dim()), (Some("wren"), 0.3));
        assert_eq!(settings.connections().last().unwrap().name, "Made here");
        assert_eq!(library.key("mine").unwrap().unwrap().reveal(), "sk-made-here", "round {round}");
        assert_eq!(library.spelling().unwrap(), spelling, "round {round}");
        assert_eq!(fs::read_dir(both.to.join("backups")).unwrap().count(), 1, "the bin came along");
    }
    assert!(before == contents(&both.from), "3.x's own library is as it was");
    assert_eq!(fs::read_dir(both.folder.path()).unwrap().count(), 4, "theirs, ours and the two before it");
}

#[test]
fn a_bin_somebody_emptied_stays_empty() {
    let folder = tempfile::tempdir().unwrap();
    let (from, to) = (original(folder.path()), folder.path().join("Library"));
    fs::create_dir_all(from.join("backups")).unwrap();
    for name in ["thrown out.json", "still there.json"] {
        fs::write(from.join("backups").join(name), "{}").unwrap();
    }
    copy(&from, &to, |_| ()).unwrap();
    fs::remove_file(to.join("backups/thrown out.json")).unwrap();
    for round in 0..2 {
        fs::write(from.join(format!("backups/new in {round}.json")), "{}").unwrap();
        renew(&from, &to, |_| ()).unwrap();
        let has = |name: &str| to.join("backups").join(name).exists();
        assert!(!has("thrown out.json"), "round {round}");
        assert!(has("still there.json") && has(&format!("new in {round}.json")), "round {round}");
    }
    assert!(from.join("backups/thrown out.json").exists(), "3.x keeps its own");
}

#[test]
fn a_copy_knows_when_3_x_went_on() {
    let both = Both::new();
    let behind = || Library::open(&both.to).unwrap().behind();
    let date = |file: &str, after: u64| {
        let made = std::time::UNIX_EPOCH + std::time::Duration::from_millis(both.made() as u64 + after);
        fs::File::options().write(true).open(both.from.join(file)).unwrap().set_modified(made).unwrap();
    };
    assert_eq!(behind(), None);
    both.ours("lamp-room", "Only here");
    assert_eq!(behind(), None, "what is done here is no news from there");
    both.theirs("lamp-room", "Went on");
    date("chats.db", 5);
    let from = fs::canonicalize(&both.from).unwrap();
    assert_eq!(behind(), Some(from.clone()));

    // Once it is fetched there is nothing to fetch until somebody writes there again.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let (_, kept) = renew(&both.from, &both.to, |_| ()).unwrap();
    assert_eq!((kept.fetched, kept.chats, behind()), (1, 1, None));
    assert!(!kept.tidy().unwrap() && kept.before.exists(), "somebody wrote in that one");
    date("settings.json", 5);
    assert_eq!(behind(), Some(from));
    std::thread::sleep(std::time::Duration::from_millis(20));
    let (_, kept) = renew(&both.from, &both.to, |_| ()).unwrap();
    assert_eq!(kept.fetched, 0);
    fs::rename(&both.from, both.folder.path().join("gone")).unwrap();
    assert_eq!(behind(), None, "a drive that isn't there is no news");
}

#[test]
fn a_renewal_that_fails_changes_nothing() {
    let both = Both::new();
    both.ours(sample::LAMP_ROOM, "Went on here");
    fs::write(both.from.join("chats.db"), "nonsense").unwrap();
    let before = both.titles();
    assert!(renew(&both.from, &both.to, |_| ()).is_err());
    assert_eq!((both.titles(), fs::read_dir(both.folder.path()).unwrap().count()), (before, 2));
}

/// What was done here and in 3.x to files, and what becomes of it. Every round is a new copy, and
/// nothing may come or go only because of that.
#[test]
fn a_renewed_copy_keeps_the_files_that_changed_here() {
    let both = Both::new();
    let write = |root: &Path, file: &str, says: &str| {
        // Later than the copy, however quick this is.
        std::thread::sleep(std::time::Duration::from_millis(3));
        crate::files::write(&root.join(file), says.as_bytes()).unwrap();
    };
    let (there, here) = (&both.from, &both.to);
    let preset = "presets/Long Evenings.json";
    let kept = || {
        let mut all = list_files(here).unwrap();
        all.retain(|file| !file.starts_with("backups"));
        all.into_iter().map(|file| file.to_string_lossy().into_owned()).collect::<Vec<_>>()
    };
    let before = kept();
    let has = |file: &str| kept().iter().any(|one| one == file);
    let says = |file: &str| fs::read_to_string(here.join(file)).unwrap();
    assert!(has(preset) && has("characters/Mira Vale.png") && has("personas/avatars/sam.png"), "{before:?}");

    write(here, "presets/Made here.json", "{}");
    write(there, "presets/Made there.json", "{}");
    write(there, preset, "there");
    write(here, preset, "here");
    write(here, "lorebooks/Ours.json", "{}");
    write(here, "cocreator/sessions/2f6c-1/session.jsonl", "{}");
    write(here, "studio/Mira Vale.png.json", "{}");
    write(there, "personas/wren.json", r#"{"name":"Wren there","avatar":"wren.png"}"#);
    write(here, "personas/wren.json", r#"{"name":"Wren here","avatar":"wren.png"}"#);
    write(here, "personas/sam.json", r#"{"name":"Sam here","avatar":"sam.png"}"#);
    fs::remove_file(here.join("personas/nobody.json")).unwrap();
    // A card that was moved here and changed in 3.x, one that was moved, and one deleted here.
    let library = Library::open(here).unwrap();
    library.add_character_folder("Empty shelf").unwrap();
    library.place_character("Mira Vale.png", "Harbour").unwrap();
    write(there, "characters/Mira Vale.png", "there");
    library.place_character("The Archivist.png", "").unwrap();
    fs::remove_file(here.join("characters/Orsolya Reed.png")).unwrap();

    for round in 0..3 {
        let (_, brought) = renew(there, here, |_| ()).unwrap();
        assert_eq!((brought.files, brought.files_twice), (9, 2 * usize::from(round == 0)), "round {round}");
        let names = kept();
        assert!(has("presets/Made here.json") && has("presets/Made there.json") && has("lorebooks/Ours.json"));
        assert_eq!((&*says(preset), &*says("presets/Long Evenings (from WackChatter 4).json")), ("there", "here"));
        assert!(says("personas/wren.json").contains("Wren there"));
        let wren = says("personas/wren-4.json");
        assert!(wren.contains("Wren here (from WackChatter 4)") && wren.contains("wren-4.png"), "{wren}");
        assert!(has("personas/avatars/wren-4.png") && says("personas/sam.json").contains("Sam here"));
        assert!(!has("personas/nobody.json") && !has("characters/Orsolya Reed.png"), "round {round}");
        assert_eq!(says("characters/Harbour/Mira Vale.png"), "there");
        assert!(!has("characters/Mira Vale.png") && has("characters/The Archivist.png"));
        assert!(!has("characters/Small hours/The Archivist.png") && here.join("characters/Empty shelf").is_dir());
        assert!(has("cocreator/sessions/2f6c-1/session.jsonl"), "round {round}");
        assert!(has("studio/Mira Vale.png.json"), "round {round}: nobody has saved it yet");
        // Five are new, two are there twice, one of those with its face, and two are gone.
        assert_eq!(names.len(), before.len() + 5 + 3 - 2, "round {round}: {names:?}");
    }
}

/// A character who is called something else here, and is still talked to in 3.x under the old name.
#[test]
fn a_renamed_character_keeps_their_chats_when_the_copy_is_renewed() {
    let both = Both::new();
    let mira = "Mira Vale.png";
    let library = Library::open(&both.to).unwrap();
    let theirs = |root: &Path, card: &str| Library::open(root).unwrap().chats().unwrap().with(card).unwrap().len();
    let count = theirs(&both.to, mira);
    assert!(count > 0);
    std::thread::sleep(std::time::Duration::from_millis(3));
    let rename = |from: &str, to: &str| {
        let character = library.character(from).unwrap().unwrap();
        let name = serde_json::Map::from_iter([("name".to_owned(), json!(to))]);
        let renamed = library.rename_character(&character, &character.card.with(name)).unwrap().file.avatar;
        library.chats().unwrap().follow(from, &renamed).unwrap();
        let mut settings = library.settings().unwrap();
        settings.follow_character(from, Some(&renamed));
        library.save_settings(&settings).unwrap();
        renamed
    };
    let mut settings = library.settings().unwrap();
    settings.set_rating(mira, Some(4));
    library.save_settings(&settings).unwrap();
    assert_eq!(rename(mira, "Mira of the Light"), "Mira of the Light.png");
    let now = rename("Mira of the Light.png", "Mirabel");

    for round in 0..3 {
        // They were talked to there, too.
        both.theirs(sample::LAMP_ROOM, &format!("Went on there {round}"));
        renew(&both.from, &both.to, |_| ()).unwrap();
        let library = Library::open(&both.to).unwrap();
        assert_eq!((theirs(&both.to, &now), theirs(&both.to, mira)), (count, 0), "round {round}");
        assert!(both.titles().contains(&format!("Went on there {round}")));
        let files: Vec<String> = library.character_files().unwrap().into_iter().map(|file| file.avatar).collect();
        assert!(files.contains(&now) && !files.contains(&mira.to_owned()), "round {round}: {files:?}");
        assert_eq!(library.character(&now).unwrap().unwrap().name(), "Mirabel");
        assert_eq!((library.settings().unwrap().rating(&now), files.len()), (Some(4), 3));
    }
    library.remove_character(&now).unwrap();
    renew(&both.from, &both.to, |_| ()).unwrap();
    renew(&both.from, &both.to, |_| ()).unwrap();
    assert_eq!(Library::open(&both.to).unwrap().character_files().unwrap().len(), 2, "and stay gone");
}

#[test]
fn a_copy_from_before_files_were_noted_is_renewed_as_well() {
    let both = Both::new();
    let stamp = both.to.join(STAMP);
    let mut json: Value = serde_json::from_str(&fs::read_to_string(&stamp).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("files");
    fs::write(&stamp, json.to_string()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    let library = Library::open(&both.to).unwrap();
    assert!(fs::read_to_string(&stamp).unwrap().contains("Mira Vale.png"), "they are noted when it is opened");
    library.remove_preset("Long Evenings").unwrap();
    crate::files::write(&both.to.join("presets/New.json"), b"{}").unwrap();
    renew(&both.from, &both.to, |_| ()).unwrap();
    assert_eq!(library.presets().unwrap(), ["New"]);
}

#[test]
fn a_new_library_has_nobody_in_it() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("deep/Library");
    let library = Library::create(&root).unwrap();
    assert!(library.is_fresh().unwrap() && library.origin().is_none());
    assert_eq!(
        (library.presets().unwrap(), library.settings().unwrap().preset()),
        (vec![DEFAULT.into()], Some(DEFAULT))
    );
    assert!(library.preset(DEFAULT).unwrap().is_some());
    assert!(library.identity().starts_with("20"), "it goes by when it was made");
    assert_eq!(fs::read_dir(root.parent().unwrap()).unwrap().count(), 1);
    assert!(matches!(Library::create(&root), Err(Error::NotEmpty(_))));

    // It works as any other does.
    let mut chats = library.chats().unwrap();
    let chat = sample::write(&folder.path().join("sample"), false).unwrap().chats().unwrap();
    let chat = chat.get(sample::LAMP_ROOM).unwrap().unwrap();
    chats.create(&chat).unwrap();
    assert_eq!(chats.get(&chat.id).unwrap().unwrap(), chat);
    assert!(!library.is_fresh().unwrap());
}

#[test]
fn an_old_library_can_come_into_a_new_one() {
    let folder = tempfile::tempdir().unwrap();
    let from = original(folder.path());
    let before = contents(&from);
    fs::write(from.join("presets/Default.json"), Preset::default().to_json() + " ").unwrap();
    assert_eq!(count(&from).unwrap(), (3, 4));
    fs::remove_file(from.join("presets/Default.json")).unwrap();
    assert!(before == contents(&from), "counting changes nothing");

    // Somebody has made a connection already, and picked a model on it.
    let to = folder.path().join("Library");
    let library = Library::create(&to).unwrap();
    let mut settings = library.settings().unwrap();
    settings.set("zoom", 1.2);
    settings.note_key("mine");
    library.save_settings(&settings).unwrap();
    library.set_key("mine", Key::new("sk-1").as_ref()).unwrap();
    fs::remove_file(to.join("presets/Default.json")).unwrap();

    let copied = begin_with(&from, &to, |_| ()).unwrap();
    assert_eq!((copied.chats, copied.characters), (4, 3));
    let library = Library::open(&to).unwrap();
    assert_eq!(library.chats().unwrap().list().unwrap().len(), 4, "none of them was deleted here");
    let settings = library.settings().unwrap();
    assert_eq!((settings.preset(), settings.zoom()), (Some(sample::LONG_EVENINGS), 1.2));
    assert_eq!(library.key("mine").unwrap().unwrap().reveal(), "sk-1");
    assert_eq!(library.origin().unwrap().0, fs::canonicalize(&from).unwrap());
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2, "and nothing is left of the new one");

    // Once somebody is in it, nothing goes over it.
    assert!(matches!(begin_with(&from, &to, |_| ()), Err(Error::NotEmpty(_))));
}

#[test]
fn a_renewed_copy_keeps_the_rounds_and_tournaments_of_both() {
    let folder = tempfile::tempdir().unwrap();
    let (from, to) = (folder.path().join("theirs"), folder.path().join("ours"));
    let there = sample::write(&from, false).unwrap();
    sample::arena(&there, now() - 1000).unwrap();
    copy(&from, &to, |_| ()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));

    let at = |root: &Path| Library::open(root).unwrap().chats().unwrap();
    let (rounds, cups) = {
        let mut chats = at(&to);
        let arena = chats.arena().unwrap();
        (arena.rounds().unwrap(), arena.tournaments().unwrap())
    };
    // One more match in the one that isn't over, in the place that is next.
    let play = |root: &Path, id: &str, left_won: bool| {
        let mut chats = at(root);
        let mut arena = chats.arena().unwrap();
        let cup = arena.tournaments().unwrap().into_iter().find(|cup| cup.id == cups[1].id).unwrap();
        let next = Bracket::of(&cup).next().map(|slot| (slot.stage, slot.place)).unwrap();
        let one =
            Match { id: id.into(), created: now(), stage: next.0, place: next.1, left_won, ..cup.matches[0].clone() };
        arena.add_match(&cup.id, &one).unwrap();
    };
    let round = |root: &Path, id: &str| {
        let round = Round { id: id.into(), created: now(), ..Round::clone(&rounds[0]) };
        at(root).arena().unwrap().add_round(&round).unwrap();
    };
    round(&to, "here");
    round(&from, "there");
    at(&to).arena().unwrap().remove_contender("tune").unwrap();
    at(&to).arena().unwrap().remove_tournament(&cups[0].id).unwrap();
    play(&to, "ours", true);

    let left = rounds.iter().filter(|round| round.mark("tune").is_none()).count();
    let state = || {
        let mut chats = at(&to);
        let arena = chats.arena().unwrap();
        let rounds = arena.rounds().unwrap();
        let new: Vec<_> = rounds.iter().map(|round| &*round.id).filter(|id| ["here", "there"].contains(id)).collect();
        assert_eq!(new, ["here", "there"]);
        let cups = arena.tournaments().unwrap().into_iter().map(|cup| (cup.name, cup.matches.len()));
        (rounds.len(), cups.collect::<Vec<_>>())
    };
    for time in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        renew(&from, &to, |_| ()).unwrap();
        assert_eq!(state(), (left + 2, vec![("After the storm".into(), 2)]), "time {time}");
    }
    // Now 3.x goes on with the same tournament.
    play(&from, "theirs", false);
    renew(&from, &to, |_| ()).unwrap();
    let twice = vec![("After the storm".into(), 2), ("After the storm (from WackChatter 4)".into(), 2)];
    assert_eq!(state(), (left + 2, twice));
}
