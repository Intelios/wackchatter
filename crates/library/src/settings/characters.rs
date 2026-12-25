//! What somebody thinks of each character, where their portrait is cut, and how the list of them is laid
//! out.

use serde_json::{Map, Value};
use wackchatter_story::js;

use super::Settings;

const RATINGS: &str = "characterRatings";
const CROPS: &str = "characterCrops";
/// These two have an entry for each character, and one is noted as this, a `/` and their file.
const EACH: [&str; 2] = [RATINGS, CROPS];
const SORT: &str = "characterListSort";
const FOLDED: &str = "collapsedCharacterFolders";

impl Settings {
    /// From one star to five, or none at all.
    pub fn rating(&self, avatar: &str) -> Option<u8> {
        let stars = self.get(RATINGS)?.get(avatar)?.as_f64()?;
        (1..=5).find(|star| f64::from(*star) == stars)
    }

    /// `false` when that is what it was already.
    pub fn set_rating(&mut self, avatar: &str, stars: Option<u8>) -> bool {
        self.set_one(RATINGS, avatar, stars.map(|stars| stars.clamp(1, 5).into()))
    }

    /// Where the strip behind somebody in the list is cut out of their portrait, from 0 at the top to
    /// 100, when that was set by hand.
    pub fn crop(&self, avatar: &str) -> Option<f64> {
        self.get(CROPS)?.get(avatar)?.as_f64().map(crop)
    }

    /// `None` has it cut where everybody's is.
    pub fn set_crop(&mut self, avatar: &str, at: Option<f64>) -> bool {
        self.set_one(CROPS, avatar, at.map(|at| js::json_number(crop(at))))
    }

    /// Whether the best come first in the list, instead of going by name.
    pub fn by_rating(&self) -> bool {
        self.text(SORT) == Some("rating")
    }

    pub fn set_by_rating(&mut self, on: bool) -> bool {
        self.set(SORT, if on { "rating" } else { "name" })
    }

    /// The folders whose characters aren't listed until somebody opens them.
    pub fn folded_folders(&self) -> Vec<String> {
        self.texts(FOLDED).map(str::to_owned).collect()
    }

    pub fn set_folded_folders(&mut self, folders: Vec<String>) -> bool {
        self.set(FOLDED, folders)
    }

    /// Has everything that is set for a character be so for the file they are in now, or for nobody.
    /// `false` when there was nothing.
    pub fn follow_character(&mut self, from: &str, to: Option<&str>) -> bool {
        let mut changed = false;
        for setting in EACH {
            let Some(value) = self.get(setting).and_then(|all| all.get(from)).cloned() else { continue };
            changed |= self.set_one(setting, from, None);
            changed |= to.is_some_and(|to| self.set_one(setting, to, Some(value)));
        }
        changed |= self.move_color(from, to);
        // Where characters are picked from, in a list each.
        let follow = |cards: &mut Value| {
            let Some(cards) = cards.as_array_mut().filter(|cards| cards.iter().any(|card| card == from)) else {
                return false;
            };
            match to {
                Some(to) => cards.iter_mut().filter(|card| *card == from).for_each(|card| *card = to.into()),
                None => cards.retain(|card| card != from),
            }
            true
        };
        for key in ["coCreator", "arena"] {
            let Some(mut all) = self.get(key).cloned() else { continue };
            let mut moved = all.get_mut("cardPool").is_some_and(follow);
            for set in all.get_mut("exampleSets").and_then(Value::as_array_mut).into_iter().flatten() {
                moved |= set.get_mut("cards").is_some_and(follow);
            }
            if moved {
                changed |= self.set(key, all);
            }
        }
        changed
    }

    fn set_one(&mut self, setting: &str, key: &str, value: Option<Value>) -> bool {
        let entries = |settings: &Self| settings.get(setting).and_then(Value::as_object).cloned().unwrap_or_default();
        let mut all: Map<String, Value> = entries(self);
        if all.get(key) == value.as_ref() {
            return false;
        }
        match value {
            Some(value) => _ = all.insert(key.to_owned(), value),
            None => _ = all.shift_remove(key),
        }
        self.0.insert(setting.to_owned(), all.into());
        self.note(&format!("{setting}/{key}"));
        true
    }

    /// Takes over what `other` has for one character, when that is what `name` is a note of.
    pub(super) fn keep_one(&mut self, name: &str, other: &Self) -> bool {
        let Some((setting, key)) = name.split_once('/').filter(|(setting, _)| EACH.contains(setting)) else {
            return false;
        };
        self.set_one(setting, key, other.get(setting).and_then(|all| all.get(key)).cloned());
        // Whatever it was before, it was set here.
        self.note(name);
        true
    }
}

/// As exact as anybody can drag it.
fn crop(at: f64) -> f64 {
    (at.clamp(0.0, 100.0) * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn settings(raw: Value) -> Settings {
        Settings(raw.as_object().unwrap().clone())
    }

    #[test]
    fn a_character_has_stars_and_a_crop() {
        let mut all = settings(json!({
            "characterRatings": { "a.png": 5, "b.png": 6, "c.png": 2.5, "d.png": "4" },
            "characterCrops": { "a.png": 31.46, "b.png": -4, "c.png": null }
        }));
        let stars = |name: &str| all.rating(name);
        assert_eq!(["a.png", "b.png", "c.png", "d.png", "e.png"].map(stars), [Some(5), None, None, None, None]);
        assert_eq!(["a.png", "b.png", "c.png"].map(|name| all.crop(name)), [Some(31.5), Some(0.0), None]);
        assert!(all.set_rating("a.png", None) && !all.set_rating("e.png", None));
        assert!(all.set_rating("e.png", Some(3)) && all.set_crop("e.png", Some(40.0)));
        let raw = |key: &str| js::stringify(all.get(key).unwrap());
        assert_eq!(raw(RATINGS), r#"{"b.png":6,"c.png":2.5,"d.png":"4","e.png":3}"#);
        assert_eq!(raw(CROPS), r#"{"a.png":31.46,"b.png":-4,"c.png":null,"e.png":40}"#);
    }

    #[test]
    fn what_is_set_for_somebody_follows_them() {
        let all = settings(json!({
            "characterRatings": { "a.png": 5, "b.png": 1 }, "characterCrops": { "a.png": 31 },
            "dialogueColors": { "characters": { "a.png": "#a78bfa" }, "personas": { "a.png": "#ffffff" } },
            "coCreator": { "exampleSets": [{ "id": "x", "cards": ["b.png", "a.png"] }], "instructions": "Hm." },
            "arena": { "cardPool": ["a.png"], "presetId": null },
        }));
        let mut moved = all.clone();
        assert!(moved.follow_character("a.png", Some("c.png")) && !moved.follow_character("a.png", None));
        let says = |settings: &Settings, key: &str| js::stringify(settings.get(key).unwrap());
        assert_eq!(says(&moved, RATINGS), r#"{"b.png":1,"c.png":5}"#);
        assert_eq!((moved.rating("c.png"), moved.crop("c.png"), moved.rating("b.png")), (Some(5), Some(31.0), Some(1)));
        let colors = r##"{"characters":{"c.png":"#a78bfa"},"personas":{"a.png":"#ffffff"}}"##;
        assert_eq!(says(&moved, "dialogueColors"), colors);
        assert!(says(&moved, "coCreator").contains(r#""cards":["b.png","c.png"]"#));
        assert_eq!(says(&moved, "arena"), r#"{"cardPool":["c.png"],"presetId":null}"#);

        let mut gone = all.clone();
        assert!(gone.follow_character("a.png", None));
        assert!(
            !js::stringify(&gone.0).contains(r#"["a.png"]"#) && gone.character_color("a.png") == Default::default()
        );
        assert!(says(&gone, "coCreator").contains(r#""cards":["b.png"]"#));

        // Whoever 3.x still knows by the old name gets nothing back when the copy is renewed.
        let mut fresh = all;
        fresh.keep(&moved);
        assert_eq!((fresh.rating("a.png"), fresh.rating("c.png")), (None, Some(5)));
        assert_eq!(says(&fresh, "dialogueColors"), colors);
    }

    #[test]
    fn only_what_was_set_here_is_kept() {
        let first = json!({ "characterRatings": { "a.png": 1, "b.png": 1 }, "characterListSort": "name" });
        let mut here = settings(first.clone());
        here.set_rating("a.png", None);
        here.set_rating("c.png", Some(4));
        here.set_by_rating(true);
        here.set_folded_folders(vec!["Harbour".into()]);
        let mut fresh = settings(first);
        // Meanwhile, in 3.x.
        fresh.0.insert(RATINGS.into(), json!({ "a.png": 2, "b.png": 5 }));
        fresh.keep(&here);
        assert_eq!(fresh.get(RATINGS), Some(&json!({ "b.png": 5, "c.png": 4 })));
        assert!(fresh.by_rating());
        assert_eq!(fresh.folded_folders(), ["Harbour"]);
        // And the next time it is copied.
        let mut later = settings(json!({ "characterRatings": { "a.png": 2, "c.png": 1 } }));
        later.keep(&fresh);
        assert_eq!(later.get(RATINGS), Some(&json!({ "c.png": 4 })));
    }
}
