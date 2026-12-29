//! What the Arena is played with.

use std::collections::HashSet;

use serde_json::{Map, Value, json};
use wackchatter_story::js;

use super::{Pick, Settings};

const KEY: &str = "arena";

/// A model that can play.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contender {
    /// What rounds know it by. It stays the same whatever else changes.
    pub id: String,
    /// What somebody calls it. Without one it goes by its model.
    pub name: String,
    /// Its connection may have been deleted since. Then it can't play, and is still who its rounds
    /// say it is.
    pub pick: Option<Pick>,
    /// Whether it is drawn for blind rounds.
    pub drawn: bool,
}

/// Something to say to both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cue {
    pub id: String,
    pub text: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArenaSettings {
    pub contenders: Vec<Contender>,
    /// The cards rounds are played with, by their files. None means all of them.
    pub cards: Vec<String>,
    pub cues: Vec<Cue>,
    /// The preset in use, unless there is one.
    pub preset: Option<String>,
    /// Who says the cues. It doesn't follow the app's persona, or a change somewhere else would change
    /// what is measured.
    pub persona: Option<String>,
    /// Neither reply of a blind round is shown before both are there. How fast somebody writes gives
    /// them away.
    pub holds: bool,
    /// Whose rounds count as whose: the same model on two connections.
    pub merged: Vec<(String, String)>,
    /// Two who look like the same model and aren't to count as one. 3.3 kept this in the browser.
    pub apart: Vec<(String, String)>,
}

impl Default for ArenaSettings {
    fn default() -> Self {
        Self {
            contenders: Vec::new(),
            cards: Vec::new(),
            cues: Vec::new(),
            preset: None,
            persona: None,
            holds: true,
            merged: Vec::new(),
            apart: Vec::new(),
        }
    }
}

/// Everything in a list that has an id of its own, with that.
fn each<'v>(all: &'v Value, key: &str) -> impl Iterator<Item = (String, &'v Map<String, Value>)> {
    let mut seen = HashSet::new();
    all.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(move |raw| {
        let raw = raw.as_object()?;
        let id = js::trim(raw.get("id")?.as_str()?).to_owned();
        (!id.is_empty() && seen.insert(id.clone())).then_some((id, raw))
    })
}

fn word(raw: &Map<String, Value>, key: &str) -> String {
    raw.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

impl ArenaSettings {
    fn read(all: &Value) -> Self {
        let is_on = |raw: &Map<String, Value>| raw.get("enabled") != Some(&Value::Bool(false));
        let some = |key: &str| all.get(key).and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_owned);
        let mut cards: Vec<String> = Vec::new();
        for card in all.get("cardPool").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            let card = js::trim(card);
            if !card.is_empty() && !cards.iter().any(|other| other == card) {
                cards.push(card.to_owned());
            }
        }
        let merged = all.get("mergedContenders").and_then(Value::as_object).into_iter().flatten();
        Self {
            contenders: each(all, "contenders")
                .map(|(id, raw)| Contender {
                    id,
                    name: word(raw, "name"),
                    pick: raw.get("model").and_then(Pick::read),
                    drawn: is_on(raw),
                })
                .collect(),
            cards,
            cues: each(all, "probes").map(|(id, raw)| Cue { id, text: word(raw, "text"), on: is_on(raw) }).collect(),
            preset: some("presetId"),
            persona: some("personaId"),
            holds: all.get("holdBlindUntilComplete") != Some(&Value::Bool(false)),
            merged: merged.filter_map(|(from, to)| Some((from.clone(), to.as_str()?.to_owned()))).collect(),
            apart: all
                .get("keptApart")
                .and_then(|pairs| serde_json::from_value(pairs.clone()).ok())
                .unwrap_or_default(),
        }
    }

    /// Writes it over what is there, and leaves alone whatever it doesn't know.
    fn write(&self, over: &Value) -> Value {
        let known = |key: &str, id: &str| each(over, key).find(|(other, _)| other == id).map(|(_, raw)| raw.clone());
        let contender = |it: &Contender| {
            let mut raw = known("contenders", &it.id).unwrap_or_default();
            raw.insert("id".into(), it.id.as_str().into());
            raw.insert("name".into(), it.name.as_str().into());
            raw.insert("model".into(), it.pick.as_ref().map_or(Value::Null, Pick::write));
            raw.insert("enabled".into(), it.drawn.into());
            Value::Object(raw)
        };
        let cue = |it: &Cue| {
            let mut raw = known("probes", &it.id).unwrap_or_default();
            raw.insert("id".into(), it.id.as_str().into());
            raw.insert("text".into(), it.text.as_str().into());
            // 3.3 only says so of one that is off.
            if it.on {
                raw.shift_remove("enabled");
            } else {
                raw.insert("enabled".into(), false.into());
            }
            Value::Object(raw)
        };
        let mut all = over.as_object().cloned().unwrap_or_default();
        let merged = self.merged.iter().map(|(from, to)| (from.clone(), Value::from(to.as_str())));
        for (key, value) in [
            ("contenders", self.contenders.iter().map(contender).collect()),
            ("cardPool", json!(self.cards)),
            ("probes", self.cues.iter().map(cue).collect()),
            ("presetId", json!(self.preset)),
            ("personaId", json!(self.persona)),
            ("holdBlindUntilComplete", self.holds.into()),
            ("mergedContenders", Value::Object(merged.collect())),
        ] {
            all.insert(key.into(), value);
        }
        // Ours alone, so it is only there once somebody needs it.
        if !self.apart.is_empty() || all.contains_key("keptApart") {
            all.insert("keptApart".into(), json!(self.apart));
        }
        Value::Object(all)
    }
}

impl Settings {
    pub fn arena(&self) -> ArenaSettings {
        ArenaSettings::read(self.get(KEY).unwrap_or(&Value::Null))
    }

    pub fn set_arena(&mut self, arena: &ArenaSettings) -> bool {
        *arena != self.arena() && self.set(KEY, arena.write(self.get(KEY).unwrap_or(&Value::Null)))
    }

    /// Has whatever goes by a preset of its own go by its new name, or by the preset in use when it is
    /// gone. `false` when nothing did.
    pub fn follow_preset(&mut self, from: &str, to: Option<&str>) -> bool {
        let mut changed = false;
        for key in ["coCreator", KEY] {
            let Some(Value::Object(mut all)) = self.get(key).cloned() else { continue };
            let mut moved = all.get("presetId").and_then(Value::as_str) == Some(from);
            if moved {
                all.insert("presetId".into(), json!(to));
            }
            // The ones to learn from.
            if let Some(names) = all.get_mut("referencePresets").and_then(Value::as_array_mut)
                && let Some(at) = names.iter().position(|name| name == from)
            {
                match to {
                    Some(to) => names[at] = to.into(),
                    None => _ = names.remove(at),
                }
                moved = true;
            }
            changed |= moved && self.set(key, all);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arena_reads_3_x_and_leaves_what_it_doesnt_know() {
        let raw = json!({
            "contenders": [
                { "id": "a", "name": "Big", "model": { "connectionId": "c", "modelId": "m" }, "enabled": true, "x": 1 },
                { "id": " a ", "name": "twice" },
                { "name": "nobody" },
                { "id": "b", "name": 3, "model": null, "enabled": false },
            ],
            "cardPool": ["ada.png", "", "ada.png", 4, "bo.png"],
            "probes": [{ "id": "p", "text": "Hi." }, { "id": "q", "text": "*waves*", "enabled": false, "y": 2 }],
            "presetId": "", "personaId": "me", "columns": 3, "mergedContenders": { "b": "a", "c": 7 },
        });
        let mut settings = Settings(Map::from_iter([("arena".to_owned(), raw)]));
        let mut arena = settings.arena();
        let ids = |arena: &ArenaSettings| arena.contenders.iter().map(|it| it.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&arena), ["a", "b"]);
        assert_eq!(arena.contenders[0].pick, Some(Pick::new("c", "m")));
        assert_eq!((arena.contenders[1].drawn, arena.cues[1].on, arena.holds), (false, false, true));
        assert_eq!((&arena.preset, arena.persona.as_deref()), (&None, Some("me")));
        assert_eq!(
            (&*arena.cards, &*arena.merged),
            (&["ada.png".into(), "bo.png".into()][..], &[("b".into(), "a".into())][..])
        );
        assert!(!settings.set_arena(&arena), "nothing is written for nothing");

        arena.contenders.swap(0, 1);
        arena.cues[1].on = true;
        assert!(settings.set_arena(&arena));
        assert_eq!(settings.arena(), arena);
        let raw = settings.get("arena").unwrap();
        assert_eq!((&raw["columns"], &raw["contenders"][1]["x"]), (&json!(3), &json!(1)));
        assert_eq!(raw["probes"], json!([{ "id": "p", "text": "Hi." }, { "id": "q", "text": "*waves*", "y": 2 }]));
        assert_eq!(Settings::default().arena(), ArenaSettings::default());
    }

    #[test]
    fn a_preset_of_its_own_is_followed() {
        let arena = ArenaSettings { preset: Some("Old".into()), ..ArenaSettings::default() };
        let mut settings = Settings::default();
        assert!(settings.set_arena(&arena) && settings.follow_preset("Old", Some("New")));
        assert_eq!(settings.arena().preset.as_deref(), Some("New"));
        assert!(!settings.follow_preset("Old", None) && settings.follow_preset("New", None));
        settings.set("coCreator", json!({ "referencePresets": ["Old", "Other"] }));
        assert!(settings.follow_preset("Old", Some("New")));
        assert_eq!(settings.get("coCreator").unwrap()["referencePresets"], json!(["New", "Other"]));
        assert!(settings.follow_preset("Other", None));
        assert_eq!(settings.get("coCreator").unwrap()["referencePresets"], json!(["New"]));
        assert_eq!(settings.arena().preset, None);
    }
}
