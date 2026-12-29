//! Models as the settings have them: the connections, which model does what, and what a picker
//! remembers.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use wackchatter_story::js;

use super::Settings;
use crate::Connection;

/// How many models are remembered as used last.
const RECENT: usize = 8;

/// What a connection is noted under when it was changed here, whether it is still there or not.
const CONNECTION: &str = "connection:";
/// The same for its key, which isn't in the settings.
const KEY: &str = "key:";

/// A model on a connection. The two are only ever picked together.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pick {
    /// The connection's id.
    pub connection: String,
    pub model: String,
}

impl Pick {
    pub fn new(connection: impl Into<String>, model: impl Into<String>) -> Self {
        Self { connection: connection.into(), model: model.into() }
    }

    pub fn read(raw: &Value) -> Option<Self> {
        let text = |key| raw.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
        let model = js::trim(text("modelId")?);
        if model.is_empty() { None } else { Some(Self::new(text("connectionId")?, model)) }
    }

    pub fn write(&self) -> Value {
        json!({ "connectionId": self.connection, "modelId": self.model })
    }
}

/// What a model is picked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Job {
    Chat,
    Summary,
    Cocreator,
    SideChat,
    /// The chats a preset is tried in.
    Bench,
}

impl Job {
    pub const ALL: [Self; 5] = [Self::Chat, Self::Summary, Self::Cocreator, Self::SideChat, Self::Bench];

    fn key(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Summary => "summary",
            Self::Cocreator => "cocreator",
            Self::SideChat => "sideChat",
            Self::Bench => "bench",
        }
    }

    /// What it is called in the middle of a sentence.
    pub fn noun(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Summary => "summary",
            Self::Cocreator => "Co-Creator",
            Self::SideChat => "side chat",
            Self::Bench => "bench",
        }
    }

    /// Whether the chat's model does it when none is picked for it. The side chat never borrows
    /// another's.
    pub fn follows_chat(self) -> bool {
        matches!(self, Self::Summary | Self::Cocreator | Self::Bench)
    }
}

impl Settings {
    pub fn connections(&self) -> Vec<Connection> {
        Connection::list(self.get("connections"))
    }

    fn raw_connections(&self) -> Vec<Value> {
        self.get("connections").and_then(Value::as_array).cloned().unwrap_or_default()
    }

    /// Adds a connection, or writes it over the one with its id.
    pub fn put_connection(&mut self, connection: &Connection) {
        let mut list = self.raw_connections();
        match list.iter_mut().find(|raw| is(raw, &connection.id)) {
            Some(Value::Object(raw)) => connection.write(raw),
            _ => {
                let mut raw = Map::new();
                connection.write(&mut raw);
                list.push(Value::Object(raw));
            }
        }
        self.0.insert("connections".into(), Value::Array(list));
        self.note(&format!("{CONNECTION}{}", connection.id));
    }

    /// Removes a connection, and with it whatever ran on it. What follows the chat's model follows it
    /// again, and the rest says that a model has to be picked.
    pub fn remove_connection(&mut self, id: &str) {
        let mut list = self.raw_connections();
        list.retain(|raw| !is(raw, id));
        self.0.insert("connections".into(), Value::Array(list));
        self.note(&format!("{CONNECTION}{id}"));
        for job in Job::ALL {
            if self.pick(job).is_some_and(|pick| pick.connection == id) {
                self.set_pick(job, None);
            }
        }
        for key in ["recentModels", "favoriteModels"] {
            let mut picks = self.picks(key);
            let before = picks.len();
            picks.retain(|pick| pick.connection != id);
            if picks.len() < before {
                self.set_picks(key, &picks);
            }
        }
        if let Some(Value::Object(mut efforts)) = self.get("chatReasoningEfforts").cloned() {
            efforts.shift_remove(id);
            self.set("chatReasoningEfforts", efforts);
        }
        // One of those for each of a Co-Creator's models.
        if let Some(Value::Object(mut jobs)) = self.get("coCreatorReasoningEfforts").cloned() {
            for efforts in jobs.values_mut().filter_map(Value::as_object_mut) {
                efforts.shift_remove(id);
            }
            self.set("coCreatorReasoningEfforts", jobs);
        }
    }

    /// Notes that a connection's key was changed here. The key itself is never in the settings.
    pub fn note_key(&mut self, connection: &str) {
        self.note(&format!("{KEY}{connection}"));
    }

    /// The connections whose key was changed here.
    pub(crate) fn keys_changed(&self) -> impl Iterator<Item = &str> {
        self.noted().filter_map(|name| name.strip_prefix(KEY))
    }

    /// Takes over a connection as it is in `other`, when that is what `name` is a note of. `false`
    /// when it is a note of something else.
    pub(super) fn keep_connection(&mut self, name: &str, other: &Self) -> bool {
        if name.starts_with(KEY) {
            self.note(name);
            return true;
        }
        let Some(id) = name.strip_prefix(CONNECTION) else { return false };
        let mut list = self.raw_connections();
        let at = list.iter().position(|raw| is(raw, id));
        match (at, other.raw_connections().into_iter().find(|raw| is(raw, id))) {
            (Some(at), Some(theirs)) => list[at] = theirs,
            (None, Some(theirs)) => list.push(theirs),
            (Some(at), None) => _ = list.remove(at),
            (None, None) => {}
        }
        self.0.insert("connections".into(), Value::Array(list));
        self.note(name);
        true
    }

    /// The model picked for something. Its connection may be gone since.
    pub fn pick(&self, job: Job) -> Option<Pick> {
        Pick::read(self.get("models")?.get(job.key())?)
    }

    /// `false` when that is what it was already.
    pub fn set_pick(&mut self, job: Job, pick: Option<&Pick>) -> bool {
        let mut models = self.get("models").and_then(Value::as_object).cloned().unwrap_or_default();
        models.insert(job.key().into(), pick.map_or(Value::Null, Pick::write));
        self.set("models", models)
    }

    fn picks(&self, key: &str) -> Vec<Pick> {
        let mut picks = Vec::new();
        for pick in self.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Pick::read) {
            if !picks.contains(&pick) {
                picks.push(pick);
            }
        }
        picks
    }

    fn set_picks(&mut self, key: &str, picks: &[Pick]) -> bool {
        self.set(key, picks.iter().map(Pick::write).collect::<Vec<_>>())
    }

    /// The models picked last, the last one first.
    pub fn recent_models(&self) -> Vec<Pick> {
        self.picks("recentModels")
    }

    pub fn remember_model(&mut self, pick: &Pick) -> bool {
        let mut recent = self.recent_models();
        recent.retain(|other| other != pick);
        recent.insert(0, pick.clone());
        recent.truncate(RECENT);
        self.set_picks("recentModels", &recent)
    }

    /// The models somebody starred, in the order they did.
    pub fn favorite_models(&self) -> Vec<Pick> {
        self.picks("favoriteModels")
    }

    pub fn star_model(&mut self, pick: &Pick, starred: bool) -> bool {
        let mut favorites = self.favorite_models();
        favorites.retain(|other| starred || other != pick);
        if starred && !favorites.contains(pick) {
            favorites.push(pick.clone());
        }
        self.set_picks("favoriteModels", &favorites)
    }

    /// Which groups of models were folded or unfolded in a picker, by the group's name there. One
    /// that nobody touched isn't here.
    pub fn model_groups(&self) -> HashMap<String, bool> {
        let groups = self.get("modelPickerGroups").and_then(Value::as_object).into_iter().flatten();
        groups.filter_map(|(name, open)| Some((name.clone(), open.as_bool()?))).collect()
    }

    pub fn fold_models(&mut self, group: &str, open: bool) -> bool {
        let mut groups = self.get("modelPickerGroups").and_then(Value::as_object).cloned().unwrap_or_default();
        groups.insert(group.to_owned(), open.into());
        self.set("modelPickerGroups", groups)
    }

    /// How hard a model thinks at something, where that was set for the model itself. 3.x has the words
    /// of a preset for it, and 4.0 adds the levels of models those leave out.
    pub fn effort(&self, at: Thinks, pick: &Pick) -> Option<&str> {
        let efforts = match at.place() {
            (key, None) => self.get(key)?,
            (key, Some(of)) => self.get(key)?.get(of)?,
        };
        efforts.get(&pick.connection)?.get(&pick.model)?.as_str()
    }

    /// `None` leaves it as it is without.
    pub fn set_effort(&mut self, at: Thinks, pick: &Pick, effort: Option<&str>) -> bool {
        let (key, of) = at.place();
        let object = |value: Option<&Value>| value.and_then(Value::as_object).cloned().unwrap_or_default();
        let mut all = object(self.get(key));
        let mut efforts = match of {
            None => all.clone(),
            Some(of) => object(all.get(of)),
        };
        let mut models = object(efforts.get(&pick.connection));
        match effort {
            Some(effort) => _ = models.insert(pick.model.clone(), effort.into()),
            None => _ = models.shift_remove(&pick.model),
        }
        if models.is_empty() {
            efforts.shift_remove(&pick.connection);
        } else {
            efforts.insert(pick.connection.clone(), models.into());
        }
        if efforts.is_empty() && self.get(key).is_none() {
            return false;
        }
        match of {
            None => all = efforts,
            Some(of) => _ = all.insert(of.to_owned(), efforts.into()),
        }
        self.set(key, all)
    }

    pub fn chat_effort(&self, pick: &Pick) -> Option<&str> {
        self.effort(Thinks::Chat, pick)
    }

    pub fn set_chat_effort(&mut self, pick: &Pick, effort: Option<&str>) -> bool {
        self.set_effort(Thinks::Chat, pick, effort)
    }
}

/// What a model can be told apart for to think harder at, or less.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Thinks {
    Chat,
    /// A character with the Co-Creator.
    Card,
    /// A preset with it.
    Preset,
    Side,
    /// Trying a preset out.
    Bench,
}

impl Thinks {
    /// Where the settings have it, and what 3.x calls it there.
    fn place(self) -> (&'static str, Option<&'static str>) {
        const COCREATOR: &str = "coCreatorReasoningEfforts";
        match self {
            Self::Chat => ("chatReasoningEfforts", None),
            Self::Card => (COCREATOR, Some("character")),
            Self::Preset => (COCREATOR, Some("presetAssistant")),
            Self::Side => (COCREATOR, Some("sideChat")),
            Self::Bench => (COCREATOR, Some("presetBench")),
        }
    }
}

/// Whether this is the connection with that id, as the settings have it.
fn is(raw: &Value, id: &str) -> bool {
    raw.get("id").and_then(Value::as_str).map(js::trim) == Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(raw: Value) -> Settings {
        let Value::Object(raw) = raw else { unreachable!() };
        Settings(raw)
    }

    fn library() -> Settings {
        settings(json!({
            "connections": [
                { "id": "a", "name": "One", "provider": "custom", "baseUrl": "http://one/v1", "someday": true },
                "nonsense",
                { "id": " b ", "name": "Two", "provider": "openrouter" },
            ],
            "models": {
                "chat": { "connectionId": "a", "modelId": " big " },
                "summary": { "connectionId": "b", "modelId": "small" },
                "sideChat": { "connectionId": "gone", "modelId": "lost" },
                "nexus": { "connectionId": "a", "modelId": "big" },
                "someday": 1,
            },
            "recentModels": [
                { "connectionId": "a", "modelId": "big" }, { "connectionId": "b", "modelId": "small" },
                { "connectionId": "a", "modelId": "big" }, 7,
            ],
            "favoriteModels": [{ "connectionId": "b", "modelId": "small" }],
            "chatReasoningEfforts": { "a": { "big": "high" }, "b": { "small": "min" } },
            "coCreatorReasoningEfforts": { "character": { "b": { "small": "max" } }, "sideChat": {} },
        }))
    }

    #[test]
    fn each_job_has_its_own_effort() {
        let mut settings = library();
        let small = Pick::new("b", "small");
        let effort = |settings: &Settings, at| settings.effort(at, &small).map(str::to_owned);
        assert_eq!((effort(&settings, Thinks::Card), effort(&settings, Thinks::Preset)), (Some("max".into()), None));
        assert!(settings.set_effort(Thinks::Preset, &small, Some("low")));
        assert!(settings.set_effort(Thinks::Card, &small, None));
        assert_eq!((effort(&settings, Thinks::Card), effort(&settings, Thinks::Preset)), (None, Some("low".into())));
        assert_eq!(effort(&settings, Thinks::Chat), Some("min".into()));
        assert_eq!(settings.get("coCreatorReasoningEfforts").unwrap()["sideChat"], json!({}));
    }

    #[test]
    fn every_job_has_a_model_of_its_own() {
        let mut settings = library();
        assert_eq!(settings.pick(Job::Chat), Some(Pick::new("a", "big")));
        assert_eq!(settings.pick(Job::Cocreator), None);
        assert_eq!(settings.pick(Job::SideChat), Some(Pick::new("gone", "lost")), "it is said that it is gone");
        assert!(settings.set_pick(Job::Cocreator, Some(&Pick::new("b", "other"))));
        assert!(!settings.set_pick(Job::Cocreator, Some(&Pick::new("b", "other"))));
        assert_eq!(settings.pick(Job::Cocreator), Some(Pick::new("b", "other")));
        assert_eq!(settings.get("models").unwrap()["someday"], 1);
        assert_eq!(settings.get("models").unwrap()["nexus"]["modelId"], "big", "3.3 may want it back");
        settings.set_pick(Job::Chat, None);
        assert_eq!((settings.pick(Job::Chat), settings.pick(Job::Summary)), (None, Some(Pick::new("b", "small"))));
    }

    #[test]
    fn a_picker_remembers() {
        let mut settings = library();
        assert_eq!(settings.recent_models(), [Pick::new("a", "big"), Pick::new("b", "small")]);
        settings.remember_model(&Pick::new("b", "small"));
        assert_eq!(settings.recent_models()[0], Pick::new("b", "small"));
        for n in 0..20 {
            settings.remember_model(&Pick::new("a", format!("m{n}")));
        }
        let recent = settings.recent_models();
        assert_eq!((recent.len(), &*recent[0].model, &*recent[7].model), (8, "m19", "m12"));

        let new = Pick::new("a", "big");
        assert!(settings.star_model(&new, true) && !settings.star_model(&new, true));
        assert_eq!(settings.favorite_models(), [Pick::new("b", "small"), new.clone()], "in the order they came");
        assert!(settings.star_model(&new, false));
        assert_eq!(settings.favorite_models(), [Pick::new("b", "small")]);

        assert!(settings.model_groups().is_empty());
        settings.fold_models("recent", false);
        settings.fold_models("vendor:b:meta", true);
        assert_eq!(settings.model_groups(), [("recent".into(), false), ("vendor:b:meta".into(), true)].into());
    }

    #[test]
    fn a_model_remembers_how_hard_it_thinks() {
        let mut settings = library();
        let (big, small) = (Pick::new("a", "big"), Pick::new("b", "small"));
        assert_eq!(settings.chat_effort(&big), Some("high"));
        assert!(settings.set_chat_effort(&big, Some("xhigh")));
        assert_eq!(settings.chat_effort(&big), Some("xhigh"));
        assert!(settings.set_chat_effort(&big, None));
        assert_eq!((settings.chat_effort(&big), settings.chat_effort(&small)), (None, Some("min")));
        assert_eq!(settings.get("chatReasoningEfforts"), Some(&json!({ "b": { "small": "min" } })));
        let mut none = Settings::default();
        assert!(!none.set_chat_effort(&big, None));
        assert_eq!(none, Settings::default(), "nothing is written about nothing");
    }

    #[test]
    fn a_connection_takes_what_ran_on_it_along() {
        let mut settings = library();
        let mut one = settings.connections()[0].clone();
        one.name = "Mine".into();
        settings.put_connection(&one);
        let raw = settings.get("connections").unwrap();
        assert_eq!(
            raw[0],
            json!({ "id": "a", "name": "Mine", "provider": "custom", "baseUrl": "http://one/v1", "someday": true })
        );
        assert_eq!(raw[1], "nonsense", "whatever that is, it isn't ours to remove");

        settings.put_connection(&Connection { id: "c".into(), name: "Three".into(), ..one });
        let names = |settings: &Settings| settings.connections().iter().map(|one| one.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&settings), ["Mine", "Two", "Three"]);

        settings.remove_connection("b");
        assert_eq!(names(&settings), ["Mine", "Three"]);
        assert_eq!((settings.pick(Job::Chat), settings.pick(Job::Summary)), (Some(Pick::new("a", "big")), None));
        assert_eq!((settings.recent_models(), settings.favorite_models()), (vec![Pick::new("a", "big")], vec![]));
        assert_eq!(settings.get("chatReasoningEfforts"), Some(&json!({ "a": { "big": "high" } })));
        assert_eq!(settings.get("coCreatorReasoningEfforts"), Some(&json!({ "character": {}, "sideChat": {} })));
    }

    #[test]
    fn a_renewed_copy_has_the_connections_of_both() {
        let mut here = library();
        let mut one = here.connections()[0].clone();
        one.name = "Changed here".into();
        here.put_connection(&one);
        here.put_connection(&Connection { id: "new".into(), name: "New here".into(), ..one });
        here.remove_connection("b");
        here.note_key("new");

        let mut theirs = library();
        theirs.0["connections"].as_array_mut().unwrap().push(json!({ "id": "d", "name": "New there" }));
        theirs.0["connections"][0]["name"] = "Changed there".into();
        theirs.keep(&here);
        let names: Vec<_> = theirs.connections().into_iter().map(|one| one.name).collect();
        assert_eq!(names, ["Changed here", "New there", "New here"]);
        assert_eq!(theirs.keys_changed().collect::<Vec<_>>(), ["new"]);
        // And the next time as well.
        let mut again = library();
        again.keep(&theirs);
        let names: Vec<_> = again.connections().into_iter().map(|one| one.name).collect();
        assert_eq!(names, ["Changed here", "New here"]);
        assert_eq!(again.keys_changed().collect::<Vec<_>>(), ["new"]);
    }
}
