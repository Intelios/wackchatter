//! A draft going back to where it came from, when that was changed in the meantime.
//!
//! There are three of each: as it was when both were the same, as it is here, and as it is there now.
//! What only one side changed is taken from that side, and so is a change to other words of the same
//! text. What both changed is for a person to say.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use super::{Draft, in_both, reordered};
use crate::passage;

/// The lists of things that have parts of their own, and what the place of a part begins with.
pub(super) const LISTS: [(&str, &str); 4] =
    [("greetings", "greeting"), ("entries", "entry"), ("prompts", "prompt"), ("updates", "update")];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// As it is in this draft.
    Here,
    /// As it is where the draft is going.
    There,
}

/// Something both sides changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    /// `scenario`, `entry/4/text`, or `entry/4` for something that one side took out altogether.
    pub place: String,
    /// What it says on each side. `null` is that it isn't there.
    pub here: Value,
    pub there: Value,
}

impl Draft {
    /// What was made of `base` here, together with what was made of it `there`. Whatever nobody has
    /// chosen between is among the clashes, and as it is here.
    #[must_use]
    pub fn merged(&self, base: &Self, there: &Self, choices: &HashMap<String, Side>) -> (Self, Vec<Clash>) {
        let mut merge = Merge { here: self, base, there, choices, merged: self.clone(), clashes: Vec::new() };
        let mut done: BTreeSet<&str> = LISTS.iter().map(|(list, _)| *list).collect();
        for (list, kind) in LISTS {
            done.extend(merge.list(list, kind));
        }
        for place in base.0.keys().chain(there.0.keys()) {
            if done.insert(place) {
                merge.place(place);
            }
        }
        (merge.merged, merge.clashes)
    }

    /// The draft of a file, with everything in it by the name it has in `self`, which is how it was
    /// when it was last the same. `names` are those the file has another name for.
    ///
    /// Greetings and updates have no names in a file, only an order, so they are known by what they say.
    #[must_use]
    pub fn named_alike(&self, file: &Self, names: &BTreeMap<String, String>) -> Self {
        let entries = file.renamed("entries", "entry", |id| names.get(id).map_or(id, |name| name).to_owned());
        let entries =
            self.alike(entries, "greetings", "greeting", |draft, id| draft.get(&format!("greeting/{id}")).clone());
        self.alike(entries, "updates", "update", |draft, id| {
            let update = draft.update(id);
            Value::from(vec![update.label, update.text])
        })
    }

    /// `file` with the names the things on this list have here.
    fn alike(&self, file: Self, list: &str, kind: &str, says: impl Fn(&Self, &str) -> Value) -> Self {
        let all = |draft: &Self| -> Vec<Value> { draft.list(list).iter().map(|id| says(draft, id)).collect() };
        let (was, is) = (all(self), all(&file));
        let (known, numbers) = (self.list(list), file.list(list));
        let mut called: HashMap<&str, String> = HashMap::new();
        // Between two that are the same on both sides, the others are paired in order.
        let (mut a, mut b) = (0, 0);
        let mut pair = |to_a: usize, to_b: usize, a: &mut usize, b: &mut usize| {
            for (at, number) in numbers[*b..to_b].iter().enumerate() {
                if let Some(name) = known[*a..to_a].get(at) {
                    called.insert(number, (*name).to_owned());
                }
            }
            (*a, *b) = (to_a, to_b);
        };
        for same in in_both(&was, &is) {
            let next =
                |list: &[Value], from: usize| list[from..].iter().position(|item| item == same).map(|at| from + at);
            let (Some(to_a), Some(to_b)) = (next(&was, a), next(&is, b)) else { continue };
            pair(to_a, to_b, &mut a, &mut b);
            pair(to_a + 1, to_b + 1, &mut a, &mut b);
        }
        pair(known.len(), numbers.len(), &mut a, &mut b);
        let mut free = (1..).map(|number| format!("there-{number}")).filter(|name| !known.contains(&&**name));
        file.renamed(list, kind, |id| called.get(id).cloned().or_else(|| free.next()).unwrap_or_default())
    }

    /// The same with other names for the things on a list.
    #[must_use]
    pub fn renamed(&self, list: &str, kind: &str, mut name: impl FnMut(&str) -> String) -> Self {
        let names: HashMap<&str, String> = self.list(list).into_iter().map(|id| (id, name(id))).collect();
        let place = |place: &str| -> Option<String> {
            let (id, part) = place.strip_prefix(kind)?.strip_prefix('/').map(|rest| match rest.split_once('/') {
                Some((id, part)) => (id, Some(part)),
                None => (rest, None),
            })?;
            let name = names.get(id)?;
            Some(part.map_or_else(|| format!("{kind}/{name}"), |part| format!("{kind}/{name}/{part}")))
        };
        let renamed = self.0.iter().map(|(at, value)| {
            if at == list {
                let ids: Vec<&str> = self.list(list).into_iter().map(|id| &*names[id]).collect();
                return (at.clone(), Value::from(ids));
            }
            (place(at).unwrap_or_else(|| at.clone()), value.clone())
        });
        Self(renamed.collect())
    }

    /// All there is about one thing on a list: its one text, or its parts.
    pub(super) fn thing(&self, thing: &str) -> Vec<(&str, &Value)> {
        let parts = format!("{thing}/");
        self.0
            .iter()
            .filter(|(at, _)| *at == thing || at.starts_with(&parts))
            .map(|(at, value)| (&**at, value))
            .collect()
    }
}

struct Merge<'a> {
    here: &'a Draft,
    base: &'a Draft,
    there: &'a Draft,
    choices: &'a HashMap<String, Side>,
    merged: Draft,
    clashes: Vec<Clash>,
}

impl<'a> Merge<'a> {
    /// What somebody chose for this, or the word that they have to.
    fn chosen(&mut self, place: &str, here: Value, there: Value) -> Side {
        self.choices.get(place).copied().unwrap_or_else(|| {
            self.clashes.push(Clash { place: place.to_owned(), here, there });
            Side::Here
        })
    }

    /// Takes in what was done there to the things on a list, and says which places that was about.
    fn list(&mut self, list: &str, kind: &str) -> Vec<&'a str> {
        let (here, base, there) = (self.here, self.base, self.there);
        let items = |draft: &Draft| draft.get(list).as_array().cloned().unwrap_or_default();
        let mut order = reordered(&items(here), &items(base), &items(there));
        let ids = |draft: &'a Draft| draft.list(list);
        let mut places = Vec::new();
        let all: BTreeSet<&str> = ids(base).into_iter().chain(ids(there)).collect();
        for id in all {
            let thing = format!("{kind}/{id}");
            let parts = |draft: &'a Draft| draft.thing(&thing);
            places.extend([here, base, there].into_iter().flat_map(parts).map(|(place, _)| place));
            let in_list = |draft| ids(draft).contains(&id);
            // What it says, for whoever has to choose.
            let says = |draft: &'a Draft| {
                let text = ["", "/text", "/content"].map(|part| draft.get(&format!("{thing}{part}")));
                in_list(draft).then(|| text.into_iter().find(|text| !text.is_null()).cloned().unwrap_or("".into()))
            };
            let known = in_list(base);
            match (known && !in_list(here), known && !in_list(there)) {
                (true, true) => {}
                // It was taken out on one side. That stands, unless the other went on with it.
                (false, true) => {
                    let gone = parts(here) == parts(base)
                        || self.chosen(&thing, says(here).unwrap_or_default(), Value::Null) == Side::There;
                    if gone {
                        parts(here).into_iter().for_each(|(place, _)| _ = self.merged.0.shift_remove(place));
                    } else {
                        put_back(&mut order, &items(here), id);
                    }
                }
                (true, false) => {
                    let gone = parts(there) == parts(base)
                        || self.chosen(&thing, Value::Null, says(there).unwrap_or_default()) == Side::Here;
                    if !gone {
                        put_back(&mut order, &items(there), id);
                        parts(there).into_iter().for_each(|(place, value)| self.merged.put(place, value.clone()));
                    }
                }
                (false, false) => {
                    let each: BTreeSet<&str> = parts(base).into_iter().chain(parts(there)).map(|(at, _)| at).collect();
                    each.into_iter().for_each(|place| self.place(place));
                }
            }
        }
        if order != items(here) {
            self.merged.put(list, order);
        }
        places
    }

    /// The same for one place.
    fn place(&mut self, place: &str) {
        let [here, base, there] = [self.here, self.base, self.there].map(|draft| draft.get(place));
        if base == there || here == there {
            return;
        }
        let both = match (base, here, there) {
            (Value::Array(was), Value::Array(here), Value::Array(there)) => Some(reordered(here, was, there).into()),
            (Value::String(was), Value::String(here), Value::String(there)) => {
                passage::both(was, here, there).map(Value::String)
            }
            (was, here, there) => (was == here).then(|| there.clone()),
        };
        let both = both.unwrap_or_else(|| match self.chosen(place, here.clone(), there.clone()) {
            Side::Here => here.clone(),
            Side::There => there.clone(),
        });
        self.merged.put(place, both);
    }
}

/// Puts something back on a list, behind what it stood behind.
fn put_back(order: &mut Vec<Value>, was: &[Value], id: &str) {
    let ahead = was.iter().take_while(|item| **item != id);
    let ahead: Vec<&Value> = ahead.collect();
    if !order.iter().any(|item| *item == id) {
        let at = order.iter().rposition(|item| ahead.contains(&item)).map_or(0, |at| at + 1);
        order.insert(at, id.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::Card;
    use serde_json::json;

    fn wren() -> Card {
        Card::read(json!({ "spec": "chara_card_v2", "data": {
            "name": "Wren", "description": "Tall. Tired. She keeps the lamp.", "scenario": "Night.", "tags": ["sea"],
            "alternate_greetings": ["Fog.", "Rain.", "Snow."],
            "character_book": { "entries": [
                { "id": 0, "keys": ["lamp"], "content": "Old." }, { "id": 1, "keys": ["wreck"], "content": "Rusty." },
            ] },
        } }))
        .unwrap()
    }

    fn with(draft: &Draft, changes: Value) -> Draft {
        let mut draft = draft.clone();
        for (place, value) in changes.as_object().unwrap() {
            draft.put(place.as_str(), value.clone());
        }
        draft
    }

    fn merged(here: &Draft, there: &Draft, choices: &[(&str, Side)]) -> (Draft, Vec<String>) {
        let choices = choices.iter().map(|(place, side)| ((*place).to_owned(), *side)).collect();
        let (merged, clashes) = here.merged(&Draft::of_card(&wren()), there, &choices);
        (merged, clashes.into_iter().map(|clash| clash.place).collect())
    }

    #[test]
    fn each_side_keeps_what_only_it_changed() {
        let base = Draft::of_card(&wren());
        let here = with(
            &base,
            json!({ "personality": "Dry.", "description": "Tall. Wide awake. She keeps the lamp.", "tags": ["sea", "slow"] }),
        );
        let there = with(
            &base,
            json!({ "scenario": "Dawn.", "description": "Tall. Tired. She keeps the light.", "tags": ["fog", "sea"] }),
        );
        let (both, clashes) = merged(&here, &there, &[]);
        assert_eq!(clashes, [""; 0]);
        assert_eq!((both.text("personality"), both.text("scenario")), ("Dry.", "Dawn."));
        assert_eq!(both.text("description"), "Tall. Wide awake. She keeps the light.", "other words of one text");
        assert_eq!(both.list("tags"), ["fog", "sea", "slow"]);
        assert_eq!(merged(&here, &base, &[]), (here.clone(), vec![]));
        assert_eq!(merged(&base, &there, &[]), (there, vec![]));
    }

    #[test]
    fn what_both_changed_is_for_a_person_to_say() {
        let base = Draft::of_card(&wren());
        let here = with(&base, json!({ "scenario": "Noon.", "name": "Wrenna", "entry/0/text": "New." }));
        let there = with(&base, json!({ "scenario": "Dawn.", "name": "Wrenna", "entry/0/text": "Older." }));
        let (both, clashes) = merged(&here, &there, &[]);
        assert_eq!((clashes, both.text("scenario")), (vec!["entry/0/text".into(), "scenario".into()], "Noon."));
        let (both, clashes) = merged(&here, &there, &[("scenario", Side::There), ("entry/0/text", Side::Here)]);
        assert_eq!((clashes.len(), both.text("scenario"), both.text("entry/0/text")), (0, "Dawn.", "New."));
    }

    #[test]
    fn what_one_side_took_out_is_gone_unless_the_other_went_on_with_it() {
        let base = Draft::of_card(&wren());
        let without =
            |draft: &Draft| with(draft, json!({ "entries": ["0"], "entry/1/keys": null, "entry/1/text": null }));
        let here = with(&base, json!({ "personality": "Dry." }));
        let (both, clashes) = merged(&here, &without(&base), &[]);
        assert_eq!((clashes.len(), both.list("entries"), both.thing("entry/1").len()), (0, vec!["0"], 0));

        let went_on = with(&here, json!({ "entry/1/text": "Green." }));
        for (side, left) in [(None, 2), (Some(Side::Here), 2), (Some(Side::There), 1)] {
            let choices: Vec<_> = side.map(|side| ("entry/1", side)).into_iter().collect();
            let (both, clashes) = merged(&went_on, &without(&base), &choices);
            assert_eq!((clashes.len(), both.list("entries").len()), (usize::from(side.is_none()), left), "{side:?}");
        }
        for (side, left) in [(Side::Here, 1), (Side::There, 2)] {
            let (both, clashes) = merged(&without(&base), &went_on, &[("entry/1", side)]);
            assert_eq!((clashes.len(), both.list("entries").len(), both.text("personality")), (0, left, "Dry."));
            assert_eq!(both.text("entry/1/text"), if left == 2 { "Green." } else { "" });
        }
    }

    #[test]
    fn a_file_is_read_with_the_names_used_here() {
        // Two greetings of its own, and an entry that got a number when it was written.
        let base = with(
            &Draft::of_card(&wren()),
            json!({ "greetings": ["2", "new-7", "1"], "greeting/3": null, "greeting/new-7": "Hail.",
                    "entries": ["0", "new-3"], "entry/1/keys": null, "entry/1/text": null, "entry/new-3/text": "Loud." }),
        );
        let written = base.onto_card(&wren());
        let names = BTreeMap::from([("2".to_owned(), "new-3".to_owned())]);
        assert_eq!(base.named_alike(&Draft::of_card(&written), &names), base);

        // One was changed there, one is new in front, and one is gone.
        let mut there = Draft::of_card(&written);
        there.put("greetings", json!(["4", "1", "2"]));
        there.put("greeting/4", "Thaw.");
        there.put("greeting/2", "Hail and wind.");
        there.put("entry/2/text", "Quiet.");
        let named = base.named_alike(&there, &names);
        assert_eq!(named.list("greetings"), ["there-1", "2", "new-7"]);
        assert_eq!((named.text("greeting/new-7"), named.text("greeting/there-1")), ("Hail and wind.", "Thaw."));
        assert_eq!((named.list("entries"), named.text("entry/new-3/text")), (vec!["0", "new-3"], "Quiet."));
        let (both, clashes) = base.merged(&base, &named, &HashMap::new());
        assert_eq!((both == named, clashes.len()), (true, 0));
    }

    #[test]
    fn a_changelog_that_went_on_in_both_has_everything() {
        let mut card = wren();
        card = card.with(json!({ "updates": [{ "text": "Made." }] }).as_object().unwrap().clone());
        let base = Draft::of_card(&card);
        let here = with(&base, json!({ "updates": ["new-1", "1"], "update/new-1/text": "A dog." }));
        let theirs = json!({ "updates": [{ "label": "1.1", "text": "A cat." }, { "text": "Made." }] });
        let there =
            base.named_alike(&Draft::of_card(&card.with(theirs.as_object().unwrap().clone())), &BTreeMap::new());
        let (both, clashes) = here.merged(&base, &there, &HashMap::new());
        assert_eq!(clashes.len(), 0);
        let mut said: Vec<_> = both.updates().map(|update| update.text).collect();
        assert_eq!(said.pop(), Some("Made."));
        said.sort_unstable();
        assert_eq!(said, ["A cat.", "A dog."]);
        assert_eq!(both.onto_card(&card).data()["updates"].as_array().unwrap().len(), 3);
    }
}
