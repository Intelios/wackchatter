//! What SillyTavern keeps in its folder that can come along: cards, presets and lorebooks, each in
//! the format it has here as well. Its files are only read.

use std::fs;
use std::path::{Path, PathBuf};

use crate::is_junk;

/// What is in somebody's SillyTavern.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tavern {
    pub cards: Vec<PathBuf>,
    pub presets: Vec<PathBuf>,
    pub books: Vec<PathBuf>,
}

impl Tavern {
    /// Looks in the folder somebody picked. That can be SillyTavern's own, or one in it: a new one
    /// keeps everybody's things in `data`, a folder for each user, and an old one had them in
    /// `public`. `None` when there is nothing of it to be found.
    pub fn find(picked: &Path) -> Option<Self> {
        let data = [picked.join("data"), picked.to_owned()];
        let users = data.iter().flat_map(|data| folders(data)).collect::<Vec<_>>();
        let known = data.iter().map(|data| data.join("default-user"));
        let known = known.chain([picked.to_owned(), picked.join("public")]).chain(users);
        // Somebody who is already in the folder with the cards.
        let known = known.chain(picked.parent().map(Path::to_owned));
        known.map(|home| Self::at(&home)).find(|all| all.count() > 0)
    }

    fn at(home: &Path) -> Self {
        Self {
            cards: files(&home.join("characters"), "png"),
            presets: files(&home.join("OpenAI Settings"), "json"),
            books: files(&home.join("worlds"), "json"),
        }
    }

    pub fn count(&self) -> usize {
        self.cards.len() + self.presets.len() + self.books.len()
    }
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<_> = entries.filter(|entry| !is_junk(&entry.file_name())).map(|entry| entry.path()).collect();
    all.sort();
    all
}

fn folders(folder: &Path) -> Vec<PathBuf> {
    entries(folder).into_iter().filter(|path| path.is_dir()).collect()
}

fn files(folder: &Path, ending: &str) -> Vec<PathBuf> {
    let ours = |path: &PathBuf| path.extension().is_some_and(|end| end.eq_ignore_ascii_case(ending)) && path.is_file();
    entries(folder).into_iter().filter(ours).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_found_from_wherever_somebody_points() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("SillyTavern");
        let put = |file: &str| {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        };
        put("data/_storage/a");
        for file in ["characters/Ada.png", "characters/Ada/joy.png", "OpenAI Settings/Mine.json", "worlds/Sea.json"] {
            put(&format!("data/default-user/{file}"));
        }
        put("data/default-user/characters/.DS_Store");
        put("data/default-user/worlds/readme.txt");
        put("data/second/characters/Bo.png");
        let all = Tavern::find(&root).unwrap();
        let named = |files: &[PathBuf]| files.iter().map(|one| one.file_name().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!((named(&all.cards), named(&all.presets)), (vec!["Ada.png".into()], vec!["Mine.json".into()]));
        assert_eq!(named(&all.books), ["Sea.json"]);
        for place in ["data", "data/default-user", "data/default-user/characters"] {
            assert_eq!(Tavern::find(&root.join(place)).as_ref(), Some(&all), "{place}");
        }
        assert_eq!(named(&Tavern::find(&root.join("data/second")).unwrap().cards), ["Bo.png"]);
        assert_eq!(Tavern::find(folder.path()), None);

        // One from before there were users.
        let old = folder.path().join("old");
        fs::create_dir_all(old.join("public/characters")).unwrap();
        fs::write(old.join("public/characters/Cy.png"), "x").unwrap();
        assert_eq!(named(&Tavern::find(&old).unwrap().cards), ["Cy.png"]);
    }
}
