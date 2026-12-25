//! The characters in their folders, as the lines of a list.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::iter::successors;
use std::sync::Arc;

use wackchatter_engine::{Cabinet, Person, Sought};
use wackchatter_story::alphabet::Alphabetical;

/// A line, and how many folders it is in.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Folder {
        /// All of it, `/` between its parts.
        path: Arc<str>,
        depth: usize,
        /// Everybody in it, and in the folders in it.
        people: usize,
        folded: bool,
    },
    Person {
        who: Arc<Person>,
        depth: usize,
    },
}

/// What a folder is called: the last part of its path.
pub fn name(folder: &str) -> &str {
    folder.rsplit('/').next().unwrap_or(folder)
}

/// The folder a folder is in. Nothing is the top.
pub fn parent(folder: &str) -> &str {
    folder.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// A folder and all that it is in, but for the top.
fn upward(folder: &str) -> impl Iterator<Item = &str> {
    let is_one = |folder: &&str| !folder.is_empty();
    successors(Some(folder).filter(is_one), move |folder| Some(parent(folder)).filter(is_one))
}

/// What is directly in each folder, and how many people are anywhere in it.
struct Tree<'p> {
    cabinet: &'p Cabinet,
    folders: HashMap<&'p str, Vec<&'p str>>,
    people: HashMap<&'p str, Vec<&'p Arc<Person>>>,
    counts: HashMap<&'p str, usize>,
}

impl Tree<'_> {
    fn list(&self, folder: &str, depth: usize, lines: &mut Vec<Line>) {
        for path in self.folders.get(folder).into_iter().flatten() {
            let folded = self.cabinet.folded.iter().any(|folded| folded == path);
            let people = self.counts.get(path).copied().unwrap_or(0);
            lines.push(Line::Folder { path: (*path).into(), depth, people, folded });
            if !folded {
                self.list(path, depth + 1, lines);
            }
        }
        let people = self.people.get(folder).into_iter().flatten();
        lines.extend(people.map(|who| Line::Person { who: Arc::clone(who), depth }));
    }
}

/// Everybody in their folders, which come before the people beside them. `people` are in the order of
/// their names.
///
/// Whoever looks for somebody only gets who was found, and no folders. A card is dropped into a folder
/// to see it there, and most of them wouldn't be.
pub fn lines(people: &[Arc<Person>], cabinet: &Cabinet, query: &str) -> Vec<Line> {
    let mut people: Vec<&Arc<Person>> = people.iter().collect();
    if cabinet.by_rating {
        people.sort_by_key(|person| Reverse(person.rating));
    }
    if !query.trim().is_empty() {
        let sought = Sought::read(query);
        let found = people.into_iter().filter(|person| sought.finds(person));
        return found.map(|who| Line::Person { who: Arc::clone(who), depth: 0 }).collect();
    }
    let mut tree = Tree { cabinet, folders: HashMap::new(), people: HashMap::new(), counts: HashMap::new() };
    // One that somebody made in the Finder can be known from a card in it before it is on the list.
    let folders = cabinet.folders.iter().map(String::as_str).chain(people.iter().map(|who| &*who.facts.folder));
    for folder in folders.flat_map(upward).collect::<HashSet<_>>() {
        tree.folders.entry(parent(folder)).or_default().push(folder);
    }
    for folders in tree.folders.values_mut() {
        folders.sort_by_cached_key(|folder| (Alphabetical::of(folder), *folder));
    }
    for who in people {
        tree.people.entry(&who.facts.folder).or_default().push(who);
        for folder in upward(&who.facts.folder) {
            *tree.counts.entry(folder).or_default() += 1;
        }
    }
    let mut lines = Vec::new();
    tree.list("", 0, &mut lines);
    lines
}

/// A path nothing has yet, so that the button for a new folder can be pressed twice.
pub fn free(folder: &str, taken: &[String]) -> String {
    let numbered = (2..).map(|n| format!("{folder} {n}"));
    let mut paths = std::iter::once(folder.to_owned()).chain(numbered);
    paths.find(|path| !taken.contains(path)).unwrap_or_else(|| folder.to_owned())
}

#[cfg(test)]
mod tests {
    use wackchatter_engine::{Facts, Speaker};
    use wackchatter_story::palette::Choice;

    use super::*;

    fn person(name: &str, folder: &str, rating: Option<u8>) -> Arc<Person> {
        let mut facts = Facts::default();
        facts.folder = folder.into();
        Arc::new(Person {
            card: format!("{name}.png").into(),
            who: Arc::new(Speaker { name: name.into(), ..Speaker::default() }),
            intro: "".into(),
            hello: "".into(),
            facts: Arc::new(facts),
            rating,
            crop: None,
            colors: Choice::default(),
        })
    }

    fn cabinet(folders: &[&str], folded: &[&str]) -> Cabinet {
        let all = |folders: &[&str]| folders.iter().map(|folder| (*folder).to_owned()).collect();
        Cabinet { folders: all(folders), folded: all(folded), ..Cabinet::default() }
    }

    /// Everybody by name first, as the engine has them.
    fn shape(people: &[(&str, &str)], cabinet: &Cabinet, query: &str) -> Vec<String> {
        let rating = |name: &str| ["Zoe", "Adam", "Adler"].iter().position(|rated| *rated == name).map(|n| 3 + n as u8);
        let mut people: Vec<_> = people.iter().map(|(name, folder)| person(name, folder, rating(name))).collect();
        people.sort_by_cached_key(|one| Alphabetical::of(&one.who.name));
        let lines = lines(&people, cabinet, query).into_iter().map(|line| match line {
            Line::Folder { path, depth, people, .. } => format!("{depth}:[{}] {people}", name(&path)),
            Line::Person { who, depth } => format!("{depth}:{}", who.who.name),
        });
        lines.collect()
    }

    #[test]
    fn folders_come_before_people() {
        let people = [("Zoe", ""), ("Adam", ""), ("Elf", "Fantasy")];
        let all = shape(&people, &cabinet(&["Fantasy", "Archive"], &[]), "");
        assert_eq!(all, ["0:[Archive] 0", "0:[Fantasy] 1", "1:Elf", "0:Adam", "0:Zoe"]);
        let people = [("A", "Fantasy"), ("B", "Fantasy/Elves"), ("Top", "")];
        let folders = ["Fantasy", "Fantasy/Elves"];
        let all = shape(&people, &cabinet(&folders, &[]), "   ");
        assert_eq!(all, ["0:[Fantasy] 2", "1:[Elves] 1", "2:B", "1:A", "0:Top"], "a space isn't looked for");
        assert_eq!(shape(&people, &cabinet(&folders, &["Fantasy"]), ""), ["0:[Fantasy] 2", "0:Top"]);
        let inner = shape(&people, &cabinet(&folders, &["Fantasy/Elves"]), "");
        assert_eq!(inner, ["0:[Fantasy] 2", "1:[Elves] 1", "1:A", "0:Top"]);
    }

    #[test]
    fn nobody_is_in_a_folder_that_isnt_there() {
        let all = shape(&[("Deep", "Fantasy/Elves/Woodland")], &Cabinet::default(), "");
        assert_eq!(all, ["0:[Fantasy] 1", "1:[Elves] 1", "2:[Woodland] 1", "3:Deep"]);
    }

    #[test]
    fn whoever_is_found_stands_alone() {
        let people = [("Elf", "Fantasy/Elves"), ("Dwarf", "Fantasy"), ("Zoe", "")];
        assert_eq!(shape(&people, &cabinet(&["Fantasy"], &["Fantasy"]), "f"), ["0:Dwarf", "0:Elf"]);
    }

    #[test]
    fn the_best_come_first_in_their_folder() {
        let people = [("Zoe", ""), ("Adam", ""), ("Bo", ""), ("Ada", ""), ("Adler", ""), ("Elf", "Fantasy")];
        let cabinet = Cabinet { by_rating: true, ..Cabinet::default() };
        let all = shape(&people, &cabinet, "");
        assert_eq!(all, ["0:[Fantasy] 1", "1:Elf", "0:Adler", "0:Adam", "0:Zoe", "0:Ada", "0:Bo"]);
        assert_eq!(shape(&people, &cabinet, "ad"), ["0:Adler", "0:Adam", "0:Ada"]);
    }

    #[test]
    fn a_new_folder_has_a_name_of_its_own() {
        let taken = ["New folder".to_owned(), "New folder 2".to_owned(), "Old/New folder".to_owned()];
        assert_eq!(free("New folder", &taken), "New folder 3");
        assert_eq!(free("Old/New folder", &taken), "Old/New folder 2");
        assert_eq!(free("Other", &taken), "Other");
    }
}
