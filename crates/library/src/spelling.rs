//! `spelling.json`: somebody's own words, words that looked wrong and are right where they stand, and what they typed
//! when they meant something else.
//!
//! ```json
//! {
//!   "words": ["Kaelthar"],
//!   "left": [["lost", "there", "way"]],
//!   "fixes": [{ "typed": "teh", "meant": "the", "times": 3 }],
//!   "made_up": [{ "typed": "hte", "meant": "the" }]
//! }
//! ```
//!
//! What is made up is what somebody who knows their slips thinks they will type one day (`tools/spelling/BRIEF.md`).
//! None of it ever leaves the library. The file is kept whole, so what this build doesn't know is still there when it
//! is written back.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde_json::{Map, Value, json};
use wackchatter_story::js;

use crate::{Error, Result, files};

const WORDS: &str = "words";
const LEFT: &str = "left";
const FIXES: &str = "fixes";
const MADE_UP: &str = "made_up";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spelling(Map<String, Value>);

/// Something they typed, what they meant by it, and how often.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fix<'a> {
    pub typed: &'a str,
    pub meant: &'a str,
    pub times: u32,
}

impl Spelling {
    pub(crate) fn read(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            other => other.map_err(Error::file(path))?,
        };
        match serde_json::from_str(&text) {
            Ok(Value::Object(all)) => Ok(Self(all)),
            Ok(_) => Err(Error::damaged(path, "it doesn't hold words")),
            Err(error) => Err(Error::damaged(path, error)),
        }
    }

    pub(crate) fn write(&self, path: &Path) -> Result<()> {
        files::write(path, format!("{}\n", js::stringify_pretty(&self.0)).as_bytes())
    }

    fn list(&self, key: &str) -> impl Iterator<Item = &Value> {
        self.0.get(key).and_then(Value::as_array).into_iter().flatten()
    }

    /// The list under this name, to change it. What was there instead of one is gone.
    fn list_mut(&mut self, key: &str) -> &mut Vec<Value> {
        let list = self.0.entry(key).or_insert_with(|| json!([]));
        if !list.is_array() {
            *list = json!([]);
        }
        match list {
            Value::Array(list) => list,
            _ => unreachable!("it was just made one"),
        }
    }

    /// Their own words, as they were added.
    pub fn words(&self) -> impl Iterator<Item = &str> {
        self.list(WORDS).filter_map(Value::as_str)
    }

    /// `false` when it is one already.
    pub fn add(&mut self, word: &str) -> bool {
        let new = !word.trim().is_empty() && !self.words().any(|one| one == word);
        if new {
            self.list_mut(WORDS).push(word.into());
        }
        new
    }

    /// `false` when it isn't one.
    pub fn remove(&mut self, word: &str) -> bool {
        let there = self.words().any(|one| one == word);
        if there {
            self.list_mut(WORDS).retain(|one| one != word);
        }
        there
    }

    /// Words that are right between two others, with the one before and the one after. Either may be nothing.
    pub fn left(&self) -> impl Iterator<Item = [&str; 3]> {
        self.list(LEFT).filter_map(|three| {
            let three: Vec<&str> = three.as_array()?.iter().filter_map(Value::as_str).collect();
            three.try_into().ok()
        })
    }

    pub fn leave(&mut self, three: [&str; 3]) -> bool {
        let new = !self.left().any(|one| one == three);
        if new {
            self.list_mut(LEFT).push(json!(three));
        }
        new
    }

    pub fn fixes(&self) -> impl Iterator<Item = Fix<'_>> {
        self.pairs(FIXES)
    }

    fn pairs(&self, key: &str) -> impl Iterator<Item = Fix<'_>> {
        self.list(key).filter_map(|fix| {
            let text = |key: &str| fix.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
            let times = fix.get("times").and_then(Value::as_u64).unwrap_or(1);
            Some(Fix { typed: text("typed")?, meant: text("meant")?, times: times.clamp(1, 1 << 20) as u32 })
        })
    }

    /// Notes that they typed this and meant that, once more.
    pub fn note(&mut self, typed: &str, meant: &str) {
        self.count(typed, meant, |times| times.saturating_add(1));
    }

    /// Notes that they typed this and meant that so many times at least.
    pub fn note_times(&mut self, typed: &str, meant: &str, least: u32) {
        self.count(typed, meant, |times| times.max(least.into()));
    }

    fn count(&mut self, typed: &str, meant: &str, more: impl Fn(u64) -> u64) {
        let is = |fix: &Value, key: &str, text: &str| fix.get(key).and_then(Value::as_str) == Some(text);
        let list = self.list_mut(FIXES);
        let known = list.iter_mut().find(|fix| is(fix, "typed", typed) && is(fix, "meant", meant));
        match known.and_then(Value::as_object_mut) {
            Some(fix) => {
                let times = fix.get("times").and_then(Value::as_u64).unwrap_or(1);
                fix.insert("times".into(), more(times).into());
            }
            None => list.push(json!({ "typed": typed, "meant": meant, "times": more(0) })),
        }
    }

    /// Slips that were made up, each once.
    pub fn made_up(&self) -> impl Iterator<Item = Fix<'_>> {
        self.pairs(MADE_UP)
    }

    /// Puts these in place of all that were made up before: what is typed, and what is meant by it.
    pub fn make_up<'s>(&mut self, slips: impl IntoIterator<Item = [&'s str; 2]>) {
        *self.list_mut(MADE_UP) =
            slips.into_iter().map(|[typed, meant]| json!({ "typed": typed, "meant": meant })).collect();
    }

    /// Forgets everything but the words that were added on purpose. `false` when there is nothing else.
    pub fn forget(&mut self) -> bool {
        let rest = [LEFT, FIXES, MADE_UP];
        let learned = rest.iter().any(|key| self.list(key).next().is_some());
        rest.iter().for_each(|key| _ = self.0.shift_remove(*key));
        learned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(text: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("spelling.json");
        fs::write(&path, text).unwrap();
        (folder, path)
    }

    #[test]
    fn it_is_the_same_after_it_was_written() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("spelling.json");
        let mut spelling = Spelling::read(&path).unwrap();
        assert_eq!(spelling, Spelling::default(), "there is none at first");
        assert!(spelling.add("Kaelthar") && spelling.add("wyrmling"));
        assert!(!spelling.add("Kaelthar") && !spelling.add(" "));
        assert!(spelling.leave(["lost", "there", "way"]) && !spelling.leave(["lost", "there", "way"]));
        for _ in 0..3 {
            spelling.note("teh", "the");
        }
        spelling.note("teh", "tech");
        spelling.note_times("teh", "the", 2);
        spelling.note_times("ocasion", "occasion", 4);
        spelling.make_up([["hte", "the"], ["thw", "the"]]);
        spelling.write(&path).unwrap();

        let mut read = Spelling::read(&path).unwrap();
        assert_eq!(read, spelling);
        assert_eq!(read.words().collect::<Vec<_>>(), ["Kaelthar", "wyrmling"]);
        assert_eq!(read.left().collect::<Vec<_>>(), [["lost", "there", "way"]]);
        let fix = |typed, meant, times| Fix { typed, meant, times };
        let fixes = [fix("teh", "the", 3), fix("teh", "tech", 1), fix("ocasion", "occasion", 4)];
        assert_eq!(read.fixes().collect::<Vec<_>>(), fixes);
        assert_eq!(read.made_up().collect::<Vec<_>>(), [fix("hte", "the", 1), fix("thw", "the", 1)]);
        read.make_up([["adn", "and"]]);
        assert_eq!(read.made_up().collect::<Vec<_>>(), [fix("adn", "and", 1)], "it stands for those before");
        assert!(read.remove("Kaelthar") && !read.remove("Kaelthar"));
        assert!(read.forget() && !read.forget());
        let left = [read.words().count(), read.left().count(), read.fixes().count(), read.made_up().count()];
        assert_eq!(left, [1, 0, 0, 0]);
    }

    #[test]
    fn what_nobody_here_knows_stays() {
        let text = r#"{
  "later": { "a": 1 },
  "words": ["Mira", 5],
  "fixes": [
    {
      "typed": "teh",
      "meant": "the",
      "when": "today"
    }
  ]
}
"#;
        let (_folder, path) = file(text);
        let mut spelling = Spelling::read(&path).unwrap();
        spelling.write(&path).unwrap();
        let same = |text: &str| text.split_whitespace().collect::<String>();
        assert_eq!(same(&fs::read_to_string(&path).unwrap()), same(text));
        spelling.note("teh", "the");
        spelling.write(&path).unwrap();
        let after = fs::read_to_string(&path).unwrap();
        assert!(after.contains("\"when\": \"today\"") && after.contains("\"later\"") && after.contains("\"times\": 2"));
    }

    #[test]
    fn what_makes_no_sense_is_left_out() {
        let (_folder, path) = file(
            r#"{ "words": "Mira", "left": [["a"], [1, 2, 3], ["a", "b", "c"]], "fixes": [{}, { "typed": "", "meant": "a" }] }"#,
        );
        let mut spelling = Spelling::read(&path).unwrap();
        assert_eq!((spelling.words().count(), spelling.left().count(), spelling.fixes().count()), (0, 1, 0));
        assert!(spelling.add("Mira"));
        assert_eq!(spelling.words().collect::<Vec<_>>(), ["Mira"]);
        for damaged in ["", "[]", "{", "null"] {
            fs::write(&path, damaged).unwrap();
            assert!(Spelling::read(&path).is_err(), "{damaged}");
        }
    }
}
