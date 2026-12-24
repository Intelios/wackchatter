//! What isn't the same in a preset as when it was saved, and putting one thing of it back.

use std::collections::HashSet;

use serde_json::Value;

use super::{Draft, SETTINGS};

/// What was changed since a preset was saved, counted the way a person would: a prompt is one thing,
/// however much of it is different, and moving any number of them is another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The settings that are different, by their key.
    pub settings: Vec<&'static str>,
    /// The prompts that are different, new, or gone, by their id.
    pub prompts: Vec<String>,
    /// The prompts there were are in another order.
    pub moved: bool,
}

impl Changes {
    pub fn count(&self) -> usize {
        self.settings.len() + self.prompts.len() + usize::from(self.moved)
    }

    pub fn has(&self, prompt: &str) -> bool {
        self.prompts.iter().any(|id| id == prompt)
    }
}

/// Something to put back as it was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Setting(String),
    /// All of a prompt but its place in the list. One that wasn't there goes, and one that is gone
    /// comes back at the end.
    Prompt(String),
    /// The place of each prompt in the list, and nothing else about them. New ones go last.
    Order,
}

/// A prompt in a preset that is being worked on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prompt<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// `system`, `user`, `assistant`, or `documentation` for notes that nobody is sent.
    pub role: &'a str,
    pub content: &'a str,
    pub on: bool,
    /// How many messages from the end of the chat it goes in. `None` has its place in the list.
    pub depth: Option<u64>,
    /// Among those at one depth, the highest goes last.
    pub order: f64,
    /// It stays, even when the card has one of its own.
    pub last_word: bool,
}

impl Prompt<'_> {
    /// Notes for people.
    pub fn is_notes(&self) -> bool {
        self.role == "documentation"
    }

    /// The app writes it itself when a request is made.
    pub fn is_filled(&self) -> bool {
        crate::preset::FILLED.contains(&self.id)
    }

    /// One of the twelve every preset has.
    pub fn is_built_in(&self) -> bool {
        crate::preset::built_in(self.id)
    }
}

/// Where a prompt with a depth goes until somebody says how deep, and how it ranks there.
pub const DEPTH: u64 = 4;
const ORDER: f64 = 100.0;

impl Draft {
    /// The prompt with this id, when it is in the list.
    pub fn prompt<'a>(&'a self, id: &'a str) -> Option<Prompt<'a>> {
        let place = |part: &str| self.get(&format!("prompt/{id}/{part}"));
        let word = |part: &str| place(part).as_str().unwrap_or_default();
        place("on").is_boolean().then(|| Prompt {
            id,
            name: if word("name").is_empty() { id } else { word("name") },
            role: if word("role").is_empty() { "system" } else { word("role") },
            content: word("content"),
            on: place("on") == &Value::Bool(true),
            depth: place("depth").as_f64().map(|depth| depth as u64),
            order: place("order").as_f64().unwrap_or(ORDER),
            last_word: crate::js::truthy(place("final")),
        })
    }

    /// Every prompt of a preset, in the order of its list.
    pub fn prompts(&self) -> impl Iterator<Item = Prompt<'_>> {
        self.list("prompts").into_iter().filter_map(|id| self.prompt(id))
    }

    /// The kinds of replies a prompt is only for. None is all of them.
    pub fn only(&self, prompt: &str) -> Vec<&str> {
        self.list(&format!("prompt/{prompt}/only"))
    }

    /// Everything about one prompt, by its place.
    fn parts(&self, prompt: &str) -> Vec<&str> {
        self.under(&format!("prompt/{prompt}/"))
    }

    /// What was changed in a preset since it was `saved`.
    pub fn since(&self, saved: &Self) -> Changes {
        let settings = SETTINGS.iter().map(|setting| setting.key).filter(|key| self.get(key) != saved.get(key));
        let (now, before) = (self.list("prompts"), saved.list("prompts"));
        let (there, was): (HashSet<_>, HashSet<_>) = (now.iter().collect(), before.iter().collect());
        let gone = before.iter().filter(|id| !there.contains(id));
        let differs = |id: &&&str| {
            !was.contains(id) || !there.contains(id) || {
                let (now, before) = (self.parts(id), saved.parts(id));
                now.len() != before.len() || now.iter().any(|place| self.get(place) != saved.get(place))
            }
        };
        let both = |list: &[&str], other: &HashSet<&&str>| -> Vec<String> {
            list.iter().filter(|id| other.contains(id)).map(|id| (*id).to_owned()).collect()
        };
        Changes {
            settings: settings.collect(),
            prompts: now.iter().chain(gone).filter(differs).map(|id| (*id).to_owned()).collect(),
            moved: both(&now, &was) != both(&before, &there),
        }
    }

    /// Puts one thing back as it was in `saved`, and leaves everything else as it is.
    pub fn put_back(&mut self, saved: &Self, part: &Part) {
        match part {
            Part::Setting(key) => self.put(key.as_str(), saved.get(key).clone()),
            Part::Prompt(id) => {
                let now: Vec<String> = self.parts(id).into_iter().map(str::to_owned).collect();
                now.into_iter().for_each(|place| self.put(place, Value::Null));
                for place in saved.parts(id) {
                    self.put(place, saved.get(place).clone());
                }
                let mut order: Vec<String> = self.list("prompts").into_iter().map(str::to_owned).collect();
                if !saved.list("prompts").contains(&id.as_str()) {
                    order.retain(|other| other != id);
                } else if !order.contains(id) {
                    order.push(id.clone());
                }
                self.put("prompts", order);
            }
            Part::Order => {
                let (now, before) = (self.list("prompts"), saved.list("prompts"));
                let old = before.iter().filter(|id| now.contains(id));
                let new = now.iter().filter(|id| !before.contains(id));
                let order: Vec<String> = old.chain(new).map(|id| (*id).to_owned()).collect();
                self.put("prompts", order);
            }
        }
    }

    /// Adds a prompt at the end of the list: one that is sent, or notes for people.
    pub fn add_prompt(&mut self, id: &str, notes: bool) {
        let (name, role) = if notes { ("Documentation", "documentation") } else { ("New prompt", "system") };
        let parts = [("on", Value::Bool(true)), ("name", name.into()), ("role", role.into()), ("content", "".into())];
        for (part, value) in parts {
            self.put(format!("prompt/{id}/{part}"), value);
        }
        self.move_prompt(id, usize::MAX);
    }

    /// Has a prompt stand at this place in the list, counted without itself.
    pub fn move_prompt(&mut self, id: &str, to: usize) {
        let mut order: Vec<String> = self.list("prompts").into_iter().map(str::to_owned).collect();
        order.retain(|other| other != id);
        order.insert(to.min(order.len()), id.to_owned());
        self.put("prompts", order);
    }

    /// Takes a prompt out. The built-in ones stay.
    pub fn drop_prompt(&mut self, id: &str) {
        if crate::preset::built_in(id) {
            return;
        }
        let gone: Vec<String> = self.parts(id).into_iter().map(str::to_owned).collect();
        gone.into_iter().for_each(|place| self.put(place, Value::Null));
        let order: Vec<String> =
            self.list("prompts").into_iter().filter(|other| *other != id).map(str::to_owned).collect();
        self.put("prompts", order);
    }
}

/// These are what 3.3's `src/shell/preset.test.ts` asks.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::Preset;
    use serde_json::json;

    fn saved() -> Draft {
        let raw = json!({
            "temperature": 1, "top_p": 0.9,
            "prompts": [
                { "identifier": "main", "name": "Main Prompt", "role": "system", "content": "Write." },
                { "identifier": "chatHistory", "name": "Chat History", "marker": true },
                { "identifier": "custom-a", "name": "Combat", "role": "system", "content": "Fight well." },
                { "identifier": "custom-doc", "name": "Notes", "role": "documentation", "content": "For you." },
            ],
            "prompt_order": [{ "character_id": 100001, "order": [
                { "identifier": "main", "enabled": true },
                { "identifier": "custom-a", "enabled": false },
                { "identifier": "chatHistory", "enabled": true },
                { "identifier": "custom-doc", "enabled": true },
            ] }],
        });
        Draft::of_preset(&Preset::read(raw).unwrap())
    }

    /// The first four, which are the ones above. The other built-in ones come behind them.
    fn order(draft: &Draft) -> Vec<&str> {
        draft.list("prompts").into_iter().take(4).collect()
    }

    #[test]
    fn changes_are_counted_as_a_person_would() {
        let saved = saved();
        assert_eq!(saved.since(&saved).count(), 0);
        let mut now = saved.clone();
        now.put("temperature", 1.2);
        now.put("prompt/main/content", "Write well.");
        now.put("prompt/main/name", "Main");
        now.put("prompt/custom-a/on", true);
        now.move_prompt("chatHistory", 0);
        let changes = now.since(&saved);
        assert_eq!((&*changes.settings, changes.moved, changes.count()), (&["temperature"][..], true, 4));
        assert_eq!(changes.prompts, ["main", "custom-a"]);

        now.put_back(&saved, &Part::Order);
        assert_eq!((order(&now), now.since(&saved).moved), (order(&saved), false));
        assert_eq!(now.text("prompt/main/content"), "Write well.");
        now.put("temperature", 1);
        now.put("prompt/main/content", "Write.");
        now.put("prompt/main/name", "Main Prompt");
        now.put("prompt/custom-a/on", false);
        assert_eq!(now.since(&saved), Changes::default(), "put back by hand");
    }

    #[test]
    fn one_change_is_put_back_and_no_other() {
        let saved = saved();
        let mut now = saved.clone();
        now.put("temperature", 2);
        now.put("seed", 4);
        now.put_back(&saved, &Part::Setting("temperature".into()));
        now.put_back(&saved, &Part::Setting("seed".into()));
        assert_eq!((now.get("temperature"), now.get("seed")), (&json!(1), saved.get("seed")));

        now.put("prompt/custom-a/content", "Changed.");
        now.put("prompt/custom-a/depth", 2);
        now.put("prompt/custom-a/on", true);
        now.move_prompt("custom-a", 0);
        now.put_back(&saved, &Part::Prompt("custom-a".into()));
        let prompt = now.prompt("custom-a").unwrap();
        assert_eq!((prompt.content, prompt.depth, prompt.on), ("Fight well.", None, false));
        assert_eq!(order(&now), ["custom-a", "main", "chatHistory", "custom-doc"], "it stays where it was put");
        assert_eq!((now.since(&saved).prompts.len(), now.since(&saved).moved), (0, true));
    }

    #[test]
    fn new_prompts_go_and_deleted_ones_come_back() {
        let saved = saved();
        let mut now = saved.clone();
        now.add_prompt("custom-b", false);
        now.add_prompt("documentation-c", true);
        assert_eq!(now.list("prompts")[saved.list("prompts").len()..], ["custom-b", "documentation-c"]);
        assert!(now.prompt("documentation-c").unwrap().is_notes());
        let changes = now.since(&saved);
        assert_eq!((&*changes.prompts, changes.moved), (&["custom-b".into(), "documentation-c".into()][..], false));
        now.put_back(&saved, &Part::Prompt("custom-b".into()));
        now.drop_prompt("documentation-c");
        assert_eq!(now, saved);

        now.drop_prompt("custom-a");
        now.drop_prompt("main");
        assert_eq!((now.prompt("custom-a"), now.prompt("main").is_some()), (None, true));
        assert_eq!(now.since(&saved).prompts, ["custom-a"]);
        now.put_back(&saved, &Part::Prompt("custom-a".into()));
        assert_eq!(now.list("prompts").last(), Some(&"custom-a"));
        assert_eq!(now.since(&saved).prompts, Vec::<String>::new());

        now.drop_prompt("custom-a");
        now.add_prompt("custom-d", false);
        now.move_prompt("chatHistory", 0);
        now.put_back(&saved, &Part::Order);
        assert_eq!(
            (order(&now)[..2].to_vec(), now.list("prompts").last()),
            (vec!["main", "chatHistory"], Some(&"custom-d"))
        );
    }
}
