//! Characters: a PNG each, anywhere below `characters/`.
//!
//! The file's name is who a character is. Chats, colours and backups all key on it, so folders are
//! only for people, and moving a card into one changes nothing else.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use wackchatter_story::card::Card;
use wackchatter_story::js;

use crate::{Error, Result, files, is_junk, png};

/// A character's file, unopened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterFile {
    /// The file's name with its ending, such as `Mira.png`.
    pub avatar: String,
    /// The folder it is in, `/` between its parts and empty at the top.
    pub folder: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub file: CharacterFile,
    pub card: Card,
    pub modified: Option<SystemTime>,
}

impl CharacterFile {
    pub fn read(self) -> Result<Character> {
        let file = fs::File::open(&self.path).map_err(Error::file(&self.path))?;
        let modified = file.metadata().and_then(|data| data.modified()).ok();
        let text = png::read_card(&mut std::io::BufReader::new(file))
            .map_err(Error::file(&self.path))?
            .ok_or_else(|| Error::damaged(&self.path, "there is no character in this picture"))?;
        let json = wackchatter_story::js::parse(&text).map_err(|error| Error::damaged(&self.path, error))?;
        let card = Card::read(json).map_err(|why| Error::damaged(&self.path, why))?;
        Ok(Character { file: self, card, modified })
    }
}

impl Character {
    /// Its name, or its file's when the card has none.
    pub fn name(&self) -> &str {
        match self.card.name() {
            "" => self.file.avatar.rsplit_once('.').map_or(&self.file.avatar, |(stem, _)| stem),
            name => name,
        }
    }
}

/// The folder they are all below.
pub(crate) struct Characters(pub PathBuf);

/// The name of a card that says nothing a file could be called.
const NAMELESS: &str = "Character";

impl Characters {
    /// Every PNG, the shallowest first, and every folder. When two cards share a name, the first is the
    /// one everything uses.
    fn walk(&self) -> Result<(Vec<CharacterFile>, Vec<String>)> {
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        let mut seen = HashSet::new();
        let mut next = VecDeque::from([(self.0.clone(), String::new())]);
        while let Some((path, folder)) = next.pop_front() {
            let entries = match fs::read_dir(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                other => other.map_err(Error::file(&path))?,
            };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(fs::DirEntry::file_name);
            for entry in entries {
                let (name, path) = (entry.file_name(), entry.path());
                // A name that isn't text can't be in a chat, so nothing can refer to it. What is hidden
                // is hidden from people, too.
                let Some(name) = name.to_str().filter(|_| !is_junk(&name)) else { continue };
                if name.starts_with('.') {
                    continue;
                }
                // A link to a folder is left alone: one that leads back up would never end.
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    let inside = inside(&folder, name);
                    folders.push(inside.clone());
                    next.push_back((path, inside));
                } else if Path::new(name).extension().is_some_and(|end| end.eq_ignore_ascii_case("png"))
                    && path.is_file()
                    && seen.insert(name.to_owned())
                {
                    files.push(CharacterFile { avatar: name.to_owned(), folder: folder.clone(), path });
                }
            }
        }
        Ok((files, folders))
    }

    pub fn files(&self) -> Result<Vec<CharacterFile>> {
        Ok(self.walk()?.0)
    }

    /// Every folder, `/` between its parts. An empty one is there as well: it is there as soon as
    /// somebody makes it.
    pub fn folders(&self) -> Result<Vec<String>> {
        Ok(self.walk()?.1)
    }

    /// Puts the card in a file into a folder of the library, as a PNG or as JSON.
    pub fn import(&self, from: &Path, folder: &str) -> Result<Character> {
        let bytes = fs::read(from).map_err(Error::file(from))?;
        let is_picture = png::is_png(&bytes);
        let text = if is_picture {
            png::read_card(&mut std::io::Cursor::new(&bytes))
                .map_err(|error| Error::damaged(from, error))?
                .ok_or_else(|| Error::damaged(from, "there is no character in this picture"))?
        } else {
            String::from_utf8(bytes.clone()).unwrap_or_default()
        };
        let json = js::parse(js::trim(&text));
        let json = json.map_err(|_| Error::damaged(from, "it is neither a PNG with a card in it nor JSON"))?;
        let card = Card::read(json).map_err(|why| Error::damaged(from, why))?;

        self.add(&card, is_picture.then_some(&*bytes), folder).map_err(|error| match error {
            // It is the file somebody picked that is no good, not the one it was to become.
            Error::Damaged { why, .. } => Error::damaged(from, why),
            other => other,
        })
    }

    /// Puts a card into a folder of the library, with this PNG for its picture. It gets a name of its own,
    /// whichever folder the others are in, because the name is who it is.
    pub fn add(&self, card: &Card, picture: Option<&[u8]>, folder: &str) -> Result<Character> {
        let name = files::name(card.name()).unwrap_or_else(|| NAMELESS.to_owned());
        let avatar = free(&name, self.files()?);

        // A card without a picture still is one.
        let picture = picture.map_or_else(|| png::dot().into(), std::borrow::Cow::Borrowed);
        let path = self.path(folder)?.join(&avatar);
        let written = png::write_card(&picture, &card.to_json(false), &card.to_json(true));
        files::write(&path, &written.map_err(|error| Error::damaged(&path, error))?)?;
        CharacterFile { avatar, folder: tidy(folder)?, path }.read()
    }

    /// Writes a character's card into their picture, over the one that is there.
    pub fn write(&self, character: &Character, card: &Card) -> Result<()> {
        let path = &character.file.path;
        let picture = fs::read(path).map_err(Error::file(path))?;
        let written = png::write_card(&picture, &card.to_json(false), &card.to_json(true));
        files::write(path, &written.map_err(|error| Error::damaged(path, error))?)
    }

    /// The same with another picture, if there is one. Says who that is now.
    pub fn save(&self, character: &Character, card: &Card, picture: Option<&[u8]>) -> Result<Character> {
        match picture {
            None => self.write(character, card)?,
            Some(picture) => {
                let path = &character.file.path;
                let written = png::write_card(picture, &card.to_json(false), &card.to_json(true));
                files::write(path, &written.map_err(|error| Error::damaged(path, error))?)?;
            }
        }
        character.file.clone().read()
    }

    /// Writes a character's card under the name that is on it now, which their file gets as well. It stays
    /// in its folder. Whoever knows them by the old file has to be told.
    pub fn rename(&self, character: &Character, card: &Card) -> Result<Character> {
        let old = &character.file;
        let name = files::name(card.name()).unwrap_or_else(|| NAMELESS.to_owned());
        let others = self.files()?.into_iter().filter(|file| file.avatar != old.avatar);
        let avatar = free(&name, others);
        if avatar == old.avatar {
            return self.save(character, card, None);
        }
        let path = old.path.with_file_name(&avatar);
        // A Mac takes the two for one when only the capitals differ, and then the old one is this one.
        let one = avatar.to_lowercase() == old.avatar.to_lowercase();
        if !one && path.exists() {
            return Err(Error::Taken { what: "file", name: avatar });
        }
        let picture = fs::read(&old.path).map_err(Error::file(&old.path))?;
        let written = png::write_card(&picture, &card.to_json(false), &card.to_json(true));
        let written = written.map_err(|error| Error::damaged(&path, error))?;
        if one {
            fs::rename(&old.path, &path).map_err(Error::file(&old.path))?;
            files::write(&path, &written)?;
        } else {
            files::write(&path, &written)?;
            fs::remove_file(&old.path).map_err(Error::file(&old.path))?;
        }
        CharacterFile { avatar, folder: old.folder.clone(), path }.read()
    }

    /// Deletes a card for good.
    pub fn remove(&self, avatar: &str) -> Result<()> {
        let Some(file) = self.files()?.into_iter().find(|file| file.avatar == avatar) else { return Ok(()) };
        fs::remove_file(&file.path).map_err(Error::file(&file.path))
    }

    /// Moves a card into a folder, or to the top for an empty one.
    pub fn place(&self, avatar: &str, folder: &str) -> Result<()> {
        let Some(file) = self.files()?.into_iter().find(|file| file.avatar == avatar) else { return Ok(()) };
        let into = self.path(folder)?;
        let to = into.join(avatar);
        if to == file.path {
            return Ok(());
        }
        if to.exists() {
            return Err(Error::Taken { what: "card", name: avatar.to_owned() });
        }
        fs::create_dir_all(&into).map_err(Error::file(&into))?;
        fs::rename(&file.path, &to).map_err(Error::file(&file.path))
    }

    pub fn add_folder(&self, folder: &str) -> Result<()> {
        let path = self.path(folder)?;
        fs::create_dir_all(&path).map_err(Error::file(&path))
    }

    /// Gives a folder another path, and says which: that is another name, another place, or both.
    pub fn rename_folder(&self, from: &str, to: &str) -> Result<String> {
        let (from, to) = (tidy(from)?, tidy(to)?);
        if from.is_empty() || to.is_empty() {
            return Err(Error::NoName(to));
        }
        if from == to {
            return Ok(to);
        }
        if to.starts_with(&format!("{from}/")) {
            return Err(Error::IntoItself(from));
        }
        let (old, new) = (self.path(&from)?, self.path(&to)?);
        // A Mac takes two names for one when only the capitals differ, and then it is the same folder.
        if to.to_lowercase() != from.to_lowercase() && new.exists() {
            return Err(Error::Taken { what: "folder", name: to });
        }
        if let Some(parent) = new.parent() {
            fs::create_dir_all(parent).map_err(Error::file(parent))?;
        }
        fs::rename(&old, &new).map_err(Error::file(&old))?;
        Ok(to)
    }

    /// Takes a folder away, and moves every card in it to the top. Only what is empty then goes: says
    /// whether that was all of it.
    pub fn remove_folder(&self, folder: &str) -> Result<bool> {
        let folder = tidy(folder)?;
        if folder.is_empty() {
            return Ok(true);
        }
        let below = format!("{folder}/");
        for file in self.files()?.into_iter().filter(|file| file.folder == folder || file.folder.starts_with(&below)) {
            let to = self.0.join(&file.avatar);
            // Two cards of one name can only have been made outside of the app, and neither is to go.
            if !to.exists() {
                fs::rename(&file.path, &to).map_err(Error::file(&file.path))?;
            }
        }
        Ok(remove_if_empty(&self.path(&folder)?))
    }

    fn path(&self, folder: &str) -> Result<PathBuf> {
        let folder = tidy(folder)?;
        Ok(if folder.is_empty() { self.0.clone() } else { self.0.join(folder) })
    }
}

/// What a card of this name is called when none of these has its name, the way SillyTavern does it.
fn free(name: &str, taken: impl IntoIterator<Item = CharacterFile>) -> String {
    let taken: HashSet<String> = taken.into_iter().map(|file| file.avatar.to_lowercase()).collect();
    let more = (1..).map(|n| format!("{name}{n}.png"));
    let mut names = std::iter::once(format!("{name}.png")).chain(more);
    names.find(|name| !taken.contains(&name.to_lowercase())).unwrap_or_default()
}

fn inside(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

/// A folder's path as a disk can have it, with nothing in it that leads out of the library.
fn tidy(folder: &str) -> Result<String> {
    let parts: Vec<String> = folder.split(['/', '\\']).filter_map(files::name).collect();
    if parts.is_empty() && !js::trim(folder).is_empty() {
        return Err(Error::NoName(folder.to_owned()));
    }
    Ok(parts.join("/"))
}

/// Removes a folder and those in it, from the innermost out, as long as there is nothing else in them:
/// somebody may keep notes or pictures beside their cards.
fn remove_if_empty(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else { return !folder.exists() };
    let mut empty = true;
    for entry in entries.flatten() {
        let path = entry.path();
        // Finder leaves one of these in every folder it has ever shown.
        empty &= if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_if_empty(&path)
        } else {
            is_junk(&entry.file_name()) && fs::remove_file(&path).is_ok()
        };
    }
    empty && fs::remove_dir(folder).is_ok()
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};

    use super::*;

    fn folder() -> (tempfile::TempDir, Characters) {
        let folder = tempfile::tempdir().unwrap();
        let characters = Characters(folder.path().join("characters"));
        (folder, characters)
    }

    /// A card in a file outside of the library.
    fn card(folder: &tempfile::TempDir, file: &str, name: &str) -> PathBuf {
        let path = folder.path().join(file);
        let card = Card::read(json!({ "spec": "chara_card_v2", "data": { "name": name, "odd": 1 } })).unwrap();
        let bytes = if file.ends_with(".json") {
            card.to_json(false).into_bytes()
        } else {
            let picture = png::picture(4, 6, |x, y| [x as u8, y as u8, 0]);
            png::write_card(&picture, &card.to_json(false), &card.to_json(true)).unwrap()
        };
        fs::write(&path, bytes).unwrap();
        path
    }

    fn places(characters: &Characters) -> Vec<String> {
        let mut places: Vec<String> =
            characters.files().unwrap().into_iter().map(|file| inside(&file.folder, &file.avatar)).collect();
        places.sort();
        places
    }

    #[test]
    fn a_card_gets_a_name_nobody_has() {
        let (folder, characters) = folder();
        let mira = card(&folder, "one.png", "Mira: Vale");
        assert_eq!(characters.import(&mira, "").unwrap().file.avatar, "Mira Vale.png");
        assert_eq!(characters.import(&mira, "Harbour/Night").unwrap().file.avatar, "Mira Vale1.png");
        let small = characters.import(&card(&folder, "two.json", "mira vale"), "").unwrap();
        assert_eq!((&*small.file.avatar, small.name()), ("mira vale2.png", "mira vale"));
        assert_eq!(small.card.data()["odd"], json!(1));
        assert_eq!(characters.import(&card(&folder, "three.json", "???"), "").unwrap().file.avatar, "Character.png");
        assert_eq!(
            places(&characters),
            ["Character.png", "Harbour/Night/Mira Vale1.png", "Mira Vale.png", "mira vale2.png"]
        );
        assert_eq!(characters.folders().unwrap(), ["Harbour", "Harbour/Night"]);

        let picture = folder.path().join("picture.png");
        fs::write(&picture, png::dot()).unwrap();
        let why = characters.import(&picture, "").unwrap_err().to_string();
        assert!(why.ends_with("there is no character in this picture"), "{why}");
        fs::write(&picture, "neither").unwrap();
        assert!(characters.import(&picture, "").is_err());
        assert_eq!(places(&characters).len(), 4);
    }

    #[test]
    fn a_character_can_be_saved_with_another_picture() {
        let (_folder, characters) = folder();
        let says = |field: &str, text: &str| Map::from_iter([(field.to_owned(), json!(text))]);
        let mut card = Card::blank().with(says("name", "Hester"));
        let one = characters.add(&card, None, "Drafts").unwrap();
        assert_eq!((&*one.file.folder, &*one.file.avatar), ("Drafts", "Hester.png"));
        assert_eq!(characters.add(&card, None, "").unwrap().file.avatar, "Hester1.png");
        let picture = png::picture(4, 6, |x, y| [x as u8, y as u8, 0]);
        card = card.with(says("scenario", "Night."));
        let drawn = characters.save(&one, &card, Some(&picture)).unwrap();
        let size = |path: &Path| fs::read(path).unwrap()[16..24].to_vec();
        assert_eq!(size(&drawn.file.path), [0, 0, 0, 4, 0, 0, 0, 6]);
        assert_eq!(drawn.card.data()["scenario"], json!("Night."));
        card = card.with(says("scenario", "Noon."));
        let kept = characters.save(&drawn, &card, None).unwrap();
        assert_eq!((size(&kept.file.path), &kept.card.data()["scenario"]), (size(&drawn.file.path), &json!("Noon.")));
        assert!(characters.save(&kept, &card, Some(b"no picture")).is_err());
        assert!(kept.file.clone().read().is_ok(), "it is as it was");
    }

    #[test]
    fn a_renamed_card_takes_its_file_along() {
        let (_folder, characters) = folder();
        let named = |name: &str| Card::blank().with(Map::from_iter([("name".to_owned(), json!(name))]));
        let picture = png::picture(4, 6, |x, y| [x as u8, y as u8, 0]);
        characters.add(&named("Wren"), None, "").unwrap();
        let hester = characters.add(&named("Hester"), Some(&picture), "Harbour").unwrap();
        let same = |one: &Character| fs::read(&one.file.path).unwrap()[16..24] == [0, 0, 0, 4, 0, 0, 0, 6];

        let vane = characters.rename(&hester, &named("Hester: Vane")).unwrap();
        assert_eq!((&*vane.file.avatar, vane.name(), same(&vane)), ("Hester Vane.png", "Hester: Vane", true));
        assert_eq!(places(&characters), ["Harbour/Hester Vane.png", "Wren.png"]);
        // The same file does for both names.
        assert_eq!(characters.rename(&vane, &named("Hester Vane")).unwrap().file.avatar, "Hester Vane.png");
        let wren = characters.rename(&vane, &named("Wren")).unwrap();
        assert_eq!((&*wren.file.avatar, &*wren.file.folder, same(&wren)), ("Wren1.png", "Harbour", true));
        let loud = characters.rename(&wren, &named("WREN1")).unwrap();
        assert_eq!((loud.file.avatar.as_str(), places(&characters).len()), ("WREN1.png", 2));
        assert_eq!(characters.rename(&loud, &named("??")).unwrap().file.avatar, "Character.png");

        characters.remove("Character.png").unwrap();
        characters.remove("nobody.png").unwrap();
        assert_eq!(places(&characters), ["Wren.png"]);
    }

    #[test]
    fn a_folder_can_be_made_renamed_and_taken_away() {
        let (folder, characters) = folder();
        let mira = card(&folder, "one.png", "Mira");
        characters.import(&mira, "").unwrap();
        characters.import(&mira, "").unwrap();
        characters.add_folder("Harbour/ Night: shift ").unwrap();
        assert_eq!(characters.folders().unwrap(), ["Harbour", "Harbour/Night shift"]);
        characters.place("Mira.png", "Harbour/Night shift").unwrap();
        characters.place("Mira1.png", "New").unwrap();
        assert_eq!(places(&characters), ["Harbour/Night shift/Mira.png", "New/Mira1.png"]);

        assert_eq!(characters.rename_folder("Harbour", "HARBOUR").unwrap(), "HARBOUR");
        assert_eq!(characters.rename_folder("New", "HARBOUR/Old").unwrap(), "HARBOUR/Old");
        let refused = |from: &str, to: &str| characters.rename_folder(from, to).unwrap_err().to_string();
        assert_eq!(
            refused("HARBOUR/Old", "HARBOUR/Night shift"),
            "There is a folder called “HARBOUR/Night shift” already."
        );
        assert_eq!(refused("HARBOUR", "HARBOUR/Old/New"), "“HARBOUR” can't go into itself.");
        assert_eq!(refused("HARBOUR", " ../.. "), "“ ../.. ” can't be the name of a file.");

        let kept = characters.0.join("HARBOUR/Old/notes.txt");
        fs::write(&kept, "x").unwrap();
        fs::write(characters.0.join("HARBOUR/.DS_Store"), "x").unwrap();
        assert!(!characters.remove_folder("HARBOUR").unwrap());
        assert_eq!(places(&characters), ["Mira.png", "Mira1.png"], "the cards are out of it");
        assert_eq!(characters.folders().unwrap(), ["HARBOUR", "HARBOUR/Old"], "the notes aren't lost");
        fs::remove_file(&kept).unwrap();
        assert!(characters.remove_folder("HARBOUR").unwrap());
        assert_eq!(characters.folders().unwrap(), [""; 0]);
        assert!(characters.remove_folder("").unwrap() && characters.0.exists());
    }

    #[cfg(unix)]
    #[test]
    fn what_leads_in_a_circle_is_left_alone() {
        let (folder, characters) = folder();
        characters.import(&card(&folder, "one.png", "Mira"), "Harbour").unwrap();
        std::os::unix::fs::symlink(&characters.0, characters.0.join("Harbour/again")).unwrap();
        fs::create_dir(characters.0.join(".hidden")).unwrap();
        assert_eq!((places(&characters).len(), characters.folders().unwrap().len()), (1, 1));
    }
}
