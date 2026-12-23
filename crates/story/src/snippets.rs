//! Short texts a person keeps under a name: the guides of a chat, which go with every reply, and
//! the quick commands of the app, which are put into the composer.

use serde_json::{Map, Value};

use crate::js;
use crate::random::Random;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub text: String,
    /// A guide can be switched off without being thrown away.
    pub on: bool,
}

/// What a list is of. New ones are named after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Guides,
    Commands,
}

/// A change to a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// A new one at the end. Without a name it gets the lowest number that is free.
    Add {
        name: Option<String>,
        text: String,
    },
    Name {
        id: String,
        name: String,
    },
    Text {
        id: String,
        text: String,
    },
    Turn {
        id: String,
        on: bool,
    },
    Remove(String),
}

impl Snippet {
    pub fn list(raw: Option<&Value>) -> Vec<Self> {
        let text = |one: &Value, key: &str| one.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        let list = raw.and_then(Value::as_array).into_iter().flatten();
        list.filter(|one| one.is_object())
            .map(|one| Self {
                id: text(one, "id"),
                name: text(one, "name"),
                text: text(one, "text"),
                on: one.get("enabled").is_none_or(js::truthy),
            })
            .collect()
    }

    /// Whether anything would come of it: a blank one does nothing, and isn't offered or counted.
    pub fn counts(&self) -> bool {
        self.on && !js::trim(&self.text).is_empty()
    }

    /// What a menu calls it: its name, or how it begins.
    pub fn label(&self) -> String {
        let name = js::trim(&self.name);
        if !name.is_empty() {
            return name.to_owned();
        }
        let line = js::trim(js::trim(&self.text).split('\n').next().unwrap_or_default());
        match line.char_indices().nth(32) {
            Some((end, _)) => format!("{}…", &line[..end]),
            None => line.to_owned(),
        }
    }
}

/// Makes a change to a list as it is stored. Whatever else is written about each of them stays.
pub fn edit(raw: Option<&Value>, of: Of, edit: Edit) -> Value {
    let mut list = raw.and_then(Value::as_array).cloned().unwrap_or_default();
    let is = |one: &Value, id: &str| one.get("id").and_then(Value::as_str) == Some(id);
    let mut set = |id: &str, key: &str, value: Value| {
        if let Some(Value::Object(one)) = list.iter_mut().find(|one| is(one, id)) {
            one.insert(key.to_owned(), value);
        }
    };
    match edit {
        Edit::Name { id, name } => set(&id, "name", name.into()),
        Edit::Text { id, text } => set(&id, "text", text.into()),
        Edit::Turn { id, on } => set(&id, "enabled", on.into()),
        Edit::Remove(id) => list.retain(|one| !is(one, &id)),
        Edit::Add { name, text } => {
            let mut one = Map::new();
            one.insert("id".into(), Random::new().uuid().into());
            one.insert("name".into(), name.unwrap_or_else(|| unnamed(&list, of)).into());
            one.insert("text".into(), text.into());
            if of == Of::Guides {
                one.insert("enabled".into(), true.into());
            }
            list.push(Value::Object(one));
        }
    }
    Value::Array(list)
}

/// `Guide 2`, when there is a `Guide 1` and a `Guide 3`.
fn unnamed(list: &[Value], of: Of) -> String {
    let what = match of {
        Of::Guides => "Guide",
        Of::Commands => "Command",
    };
    let taken = |name: &str| list.iter().any(|one| one.get("name").and_then(Value::as_str) == Some(name));
    let names = (1_usize..).map(|n| format!("{what} {n}"));
    names.into_iter().find(|name| !taken(name)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_new_one_takes_the_lowest_free_number() {
        let add = |raw: Option<&Value>, of| edit(raw, of, Edit::Add { name: None, text: String::new() });
        let list = json!([{ "id": "a", "name": "Guide 1" }, { "id": "b", "name": "Guide 3" }, { "name": "Mine" }]);
        let names = |raw: &Value| Snippet::list(Some(raw)).into_iter().map(|one| one.name).collect::<Vec<_>>();
        assert_eq!(names(&add(Some(&list), Of::Guides)), ["Guide 1", "Guide 3", "Mine", "Guide 2"]);
        let first = add(None, Of::Commands);
        assert_eq!(names(&first), ["Command 1"]);
        assert!(first[0].get("enabled").is_none(), "only a guide can be off");
        let named = edit(None, Of::Guides, Edit::Add { name: Some("Rude".into()), text: "Be rude.".into() });
        assert_eq!((&named[0]["name"], &named[0]["enabled"]), (&json!("Rude"), &json!(true)));
    }

    #[test]
    fn a_change_leaves_the_rest_alone() {
        let list = json!([{ "id": "a", "name": "One", "text": "x", "enabled": true, "later": 1 }, { "id": "b" }]);
        let list = edit(Some(&list), Of::Guides, Edit::Text { id: "a".into(), text: "y".into() });
        let list = edit(Some(&list), Of::Guides, Edit::Turn { id: "a".into(), on: false });
        let list = edit(Some(&list), Of::Guides, Edit::Name { id: "nobody".into(), name: "z".into() });
        assert_eq!(list[0], json!({ "id": "a", "name": "One", "text": "y", "enabled": false, "later": 1 }));
        assert_eq!(edit(Some(&list), Of::Guides, Edit::Remove("a".into())), json!([{ "id": "b" }]));
    }

    #[test]
    fn labels() {
        let label = |name: &str, text: &str| {
            Snippet { id: String::new(), name: name.into(), text: text.into(), on: true }.label()
        };
        assert_eq!(label(" Ending ", "Write one."), "Ending");
        assert_eq!(label(" ", "\n Write an ending.\nA sad one."), "Write an ending.");
        assert_eq!(label("", &"é".repeat(40)), format!("{}…", "é".repeat(32)));
    }
}
