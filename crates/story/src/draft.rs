//! A card or a preset while somebody works on it.
//!
//! Either is a flat list of places and what stands in each: `description`, `greeting/2`,
//! `prompt/main/content`. That makes an edit, taking it back, and what changed since somebody last
//! looked the same few lines for both. What no place holds, such as another tool's keys, stays in
//! the original, and a finished draft is laid over that.

mod card;
mod changes;
pub mod lore;
mod merge;
mod preset;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use card::{TEXTS, Update};
pub use changes::{Changes, DEPTH, Part, Prompt};
pub use lore::Entry;
pub use merge::{Clash, Side};
pub use preset::{Kind, SETTINGS, Setting};

use crate::passage;
use merge::LISTS;

/// The places, and what is in each. One with nothing in it isn't there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Draft(Map<String, Value>);

/// What one place held and what it holds now. `null` is nothing at all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub place: String,
    pub before: Value,
    pub after: Value,
}

impl Change {
    fn reversed(&self) -> Self {
        Self { place: self.place.clone(), before: self.after.clone(), after: self.before.clone() }
    }

    /// The same change made to what stands there now, which may have been changed since. `None`
    /// when the part it is about is gone.
    fn carried(&self, now: &Value) -> Option<Value> {
        match (now, &self.before, &self.after) {
            (now, before, after) if now == before => Some(after.clone()),
            (Value::String(now), Value::String(before), Value::String(after)) => {
                passage::carry(now, before, after).map(Value::String)
            }
            (now, before, after) if before.is_array() || after.is_array() => {
                Some(reordered(listed(now)?, listed(before)?, listed(after)?).into())
            }
            _ => None,
        }
    }
}

impl Draft {
    pub fn get(&self, place: &str) -> &Value {
        self.0.get(place).unwrap_or(&Value::Null)
    }

    /// What a place says, empty when it says nothing.
    pub fn text(&self, place: &str) -> &str {
        self.get(place).as_str().unwrap_or_default()
    }

    /// A place that holds a list, such as the order of a card's greetings.
    pub fn list(&self, place: &str) -> Vec<&str> {
        self.get(place).as_array().into_iter().flatten().filter_map(Value::as_str).collect()
    }

    /// Every place whose name begins like this, such as the parts of one prompt.
    pub fn under(&self, beginning: &str) -> Vec<&str> {
        self.0.keys().map(String::as_str).filter(|place| place.starts_with(beginning)).collect()
    }

    fn put(&mut self, place: impl Into<String>, value: impl Into<Value>) {
        self.make(&Change { place: place.into(), before: Value::Null, after: value.into() });
    }

    /// Takes in every place of `other` that isn't there.
    pub fn fill_in(&mut self, other: &Self) {
        for (place, value) in &other.0 {
            if !self.0.contains_key(place) {
                self.0.insert(place.clone(), value.clone());
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The same without every place that isn't `shown`.
    #[must_use]
    pub fn part(&self, shown: impl Fn(&str) -> bool) -> Self {
        Self(self.0.iter().filter(|(place, _)| shown(place)).map(|(at, value)| (at.clone(), value.clone())).collect())
    }

    /// What it would change to have `value` there, if anything.
    pub fn changing(&self, place: impl Into<String>, value: impl Into<Value>) -> Option<Change> {
        let place = place.into();
        let after = settled(&place, value.into());
        let before = self.get(&place).clone();
        (before != after).then_some(Change { place, before, after })
    }

    pub fn make(&mut self, change: &Change) {
        match settled(&change.place, change.after.clone()) {
            Value::Null => _ = self.0.shift_remove(&change.place),
            value => _ = self.0.insert(change.place.clone(), value),
        }
    }

    /// Makes a change that was made to another copy of this draft, which may have been further on.
    /// What doesn't fit here stays as it is. What was put last on a list is the last here too.
    pub fn follow(&mut self, change: &Change) {
        if let (Some(before), Some(after)) = (listed(&change.before), listed(&change.after))
            && let Some(more) = after.strip_prefix(before)
            && let Some(now) = listed(self.get(&change.place))
        {
            let after: Vec<Value> = now.iter().filter(|item| !more.contains(item)).chain(more).cloned().collect();
            let after = after.into();
            return self.make(&Change { after, ..change.clone() });
        }
        if let Some(after) = change.carried(self.get(&change.place)) {
            self.make(&Change { after, ..change.clone() });
        }
    }

    /// The same, except that a change that doesn't fit is made all the same, over what stands here.
    pub fn insist(&mut self, change: &Change) {
        let after = change.carried(self.get(&change.place)).unwrap_or_else(|| change.after.clone());
        self.make(&Change { after, ..change.clone() });
    }

    /// What it takes to undo `changes`, whatever else has been changed since. The error is the
    /// place where something newer is in the way.
    pub fn undoing(&self, changes: &[Change]) -> Result<Vec<Change>, String> {
        let mut then = self.clone();
        let mut undoing = Vec::new();
        for change in changes.iter().rev().map(Change::reversed) {
            let after = change.carried(then.get(&change.place)).ok_or_else(|| change.place.clone())?;
            if let Some(change) = then.changing(change.place, after) {
                then.make(&change);
                undoing.push(change);
            }
        }
        // Whoever went on with something since doesn't lose that by the way.
        for (list, kind) in LISTS {
            let left = then.list(list);
            let mut gone = self.list(list).into_iter().filter(|id| !left.contains(id));
            if gone.any(|id| !then.thing(&format!("{kind}/{id}")).is_empty()) {
                return Err(list.to_owned());
            }
        }
        Ok(undoing)
    }

    /// Every place that isn't the same in the two, in `now`'s order.
    pub fn differences(&self, now: &Self) -> Vec<Change> {
        let gone = self.0.keys().filter(|place| !now.0.contains_key(*place));
        now.0.keys().chain(gone).filter_map(|place| self.changing(place, now.get(place).clone())).collect()
    }
}

/// Whether a place only says which greetings, entries, blocks or updates there are, and in which order.
pub fn is_order(place: &str) -> bool {
    LISTS.iter().any(|(list, _)| *list == place)
}

/// What stands in a place once this is put there. A list that nothing is left on isn't there, or a
/// card that got its first greeting and lost it again would count as changed.
fn settled(place: &str, value: Value) -> Value {
    let is_list = ["tags", "source"].contains(&place) || place.ends_with("/keys") || is_order(place);
    if is_list && value.as_array().is_some_and(Vec::is_empty) { Value::Null } else { value }
}

/// What is on a list. None at all is an empty one.
fn listed(value: &Value) -> Option<&[Value]> {
    match value {
        Value::Array(items) => Some(items),
        Value::Null => Some(&[]),
        _ => None,
    }
}

/// `now` with what was put in, taken out or moved between `before` and `after`. Each goes behind
/// the one it went behind then.
fn reordered(now: &[Value], before: &[Value], after: &[Value]) -> Vec<Value> {
    let stayed = in_both(before, after);
    let mut list: Vec<Value> =
        now.iter().filter(|item| after.contains(item) || !before.contains(item)).cloned().collect();
    for (at, item) in after.iter().enumerate().filter(|(_, item)| !stayed.contains(item)) {
        list.retain(|other| other != item);
        let ahead = after[..at].iter().rev().find_map(|ahead| list.iter().position(|other| other == ahead));
        list.insert(ahead.map_or(0, |ahead| ahead + 1), item.clone());
    }
    list
}

/// The most of the items two lists share that are in the same order in both.
fn in_both<'a>(a: &'a [Value], b: &[Value]) -> Vec<&'a Value> {
    let mut most = vec![vec![0_usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            most[i][j] = if a[i] == b[j] { most[i + 1][j + 1] + 1 } else { most[i + 1][j].max(most[i][j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut both = Vec::new();
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            both.push(&a[i]);
            (i, j) = (i + 1, j + 1);
        } else if most[i + 1][j] >= most[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    both
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn draft(places: Value) -> Draft {
        let Value::Object(places) = places else { unreachable!() };
        Draft(places)
    }

    #[test]
    fn what_was_put_last_on_a_list_is_the_last_on_another_one_too() {
        let mut here = draft(json!({ "greetings": ["2", "1", "mine"] }));
        let mut there = draft(json!({ "greetings": ["1", "2"] }));
        let added = change(&mut here, "greetings", json!(["2", "1", "mine", "new"]));
        there.follow(&added[0]);
        assert_eq!(there.list("greetings"), ["1", "2", "new"]);
        there.follow(&added[0]);
        assert_eq!(there.list("greetings"), ["1", "2", "new"], "once is enough");
        let gone = change(&mut here, "greetings", json!(["1", "mine", "new"]));
        there.follow(&gone[0]);
        assert_eq!(there.list("greetings"), ["1", "new"]);
    }

    fn change(draft: &mut Draft, place: &str, value: Value) -> Vec<Change> {
        let change = draft.changing(place, value).unwrap();
        draft.make(&change);
        vec![change]
    }

    #[test]
    fn an_edit_is_taken_back_from_under_a_newer_one() {
        let mut card =
            draft(json!({ "description": "Tall. Tired. She keeps the lamp at the point, alone.", "name": "Wren" }));
        let first =
            change(&mut card, "description", json!("Tall. Wide awake. She keeps the lamp at the point, alone."));
        change(&mut card, "description", json!("Tall. Wide awake. She keeps the lamp at the point, with a dog."));
        let undoing = card.undoing(&first).unwrap();
        assert_eq!(undoing[0].after, json!("Tall. Tired. She keeps the lamp at the point, with a dog."));

        // The same words were changed again.
        change(&mut card, "description", json!("Tall. Half asleep. She keeps the lamp at the point, with a dog."));
        assert_eq!(card.undoing(&first), Err("description".to_owned()));
        // Nothing is left of it.
        change(&mut card, "description", json!("Tall. Tired. She keeps the lamp."));
        assert!(card.undoing(&[]).unwrap().is_empty());
        change(&mut card, "description", Value::Null);
        assert_eq!(card.undoing(&first), Err("description".to_owned()));
    }

    #[test]
    fn an_order_takes_changes_from_two_sides() {
        let list = |items: &str| -> Vec<Value> { items.chars().map(|item| json!(item.to_string())).collect() };
        let after = |now: &str, before: &str, after: &str| -> String {
            reordered(&list(now), &list(before), &list(after)).iter().filter_map(Value::as_str).collect()
        };
        assert_eq!(after("abc", "abc", "abxc"), "abxc");
        assert_eq!(after("dabc", "abc", "abxc"), "dabxc", "behind the one it was put behind");
        assert_eq!(after("abd", "abc", "ab"), "abd", "somebody took it out already");
        assert_eq!(after("abcd", "abc", "cab"), "cabd", "one that was moved");
        assert_eq!(after("abxc", "abxc", "abc"), "abc");
        assert_eq!(after("acd", "ab", "axb"), "axcd", "what it stood in front of is gone");
    }

    #[test]
    fn the_first_of_a_list_is_taken_back_from_under_the_second() {
        let mut card = draft(json!({ "name": "Wren" }));
        let add = |card: &mut Draft, id: &str, entries: Value| {
            let mut changes = change(card, &format!("entry/{id}/text"), json!(format!("About {id}.")));
            changes.extend(change(card, "entries", entries));
            changes
        };
        let first = add(&mut card, "a", json!(["a"]));
        let second = add(&mut card, "b", json!(["a", "b"]));
        let both = card.clone();
        let undo = |card: &mut Draft, changes: &[Change]| {
            let undoing = card.undoing(changes).unwrap();
            undoing.iter().for_each(|change| card.make(change));
            undoing
        };
        let undone = undo(&mut card, &first);
        assert_eq!(card, draft(json!({ "name": "Wren", "entries": ["b"], "entry/b/text": "About b." })));
        undo(&mut card, &undone);
        assert!(card.differences(&both).is_empty(), "and it comes back in front of the other");
        undo(&mut card, &first);
        undo(&mut card, &second);
        assert_eq!(card, draft(json!({ "name": "Wren" })), "nothing is left of either");

        // Somebody went on with it. Without this, what they did would stay behind and belong to nobody.
        let mut card = both;
        change(&mut card, "entry/a/always", json!(true));
        assert_eq!(card.undoing(&first), Err("entries".to_owned()));
    }

    #[test]
    fn differences_are_what_it_takes_to_catch_up() {
        let before = draft(json!({ "name": "Wren", "scenario": "Night.", "tags": ["a"] }));
        let now = draft(json!({ "name": "Wren", "tags": ["a", "b"], "personality": "Dry." }));
        let differences = before.differences(&now);
        let places: Vec<_> = differences.iter().map(|change| change.place.as_str()).collect();
        assert_eq!(places, ["tags", "personality", "scenario"]);
        let mut caught_up = before;
        differences.iter().for_each(|change| caught_up.make(change));
        assert!(caught_up.differences(&now).is_empty() && now.differences(&caught_up).is_empty());
    }

    #[test]
    fn following_a_change_keeps_what_the_other_side_doesnt_know() {
        // The model believes the first sentence is as it was, and changes the last.
        let mut believed = draft(json!({ "scenario": "The lamp room is cold. Rain on the glass." }));
        let mut now = draft(json!({ "scenario": "The lamp room is warm. Rain on the glass." }));
        let edit = change(&mut now, "scenario", json!("The lamp room is warm. Snow on the glass."));
        believed.follow(&edit[0]);
        assert_eq!(believed.text("scenario"), "The lamp room is cold. Snow on the glass.");
        assert_eq!(believed.differences(&now).len(), 1, "and the first is still news");

        let edit = change(&mut now, "scenario", json!("The lamp room is hot. Snow on the glass."));
        believed.follow(&edit[0]);
        assert_eq!(believed.text("scenario"), "The lamp room is cold. Snow on the glass.", "both changed that");
        believed.insist(&edit[0]);
        assert_eq!(believed, now);
    }
}
