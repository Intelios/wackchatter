//! `settings.json`, as far as it is needed so far.
//!
//! The file is kept whole and read out of on demand, so that a setting this build doesn't know is
//! still there when the file is written back.
//!
//! It also says which settings were made here, and not in the 3.x it was copied from. Those stay
//! when the copy is renewed.

mod models;

use std::fs;
use std::path::Path;

use serde_json::{Map, Value};
use wackchatter_story::macros::{Variables, read_variables};
use wackchatter_story::palette::{Choice, Treatment};
use wackchatter_story::prompt::Guidance;
use wackchatter_story::regex::Script;
use wackchatter_story::{color, js, lore};

pub use self::models::{Job, Pick};
use crate::{Error, Result, files};

/// The names of the settings made here.
const OURS: &str = "setIn4";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings(Map<String, Value>);

impl Settings {
    pub(crate) fn read(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            // A library made by hand has none, and that means the defaults.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            other => other.map_err(Error::file(path))?,
        };
        match serde_json::from_str(&text) {
            Ok(Value::Object(settings)) => Ok(Self(settings)),
            Ok(_) => Err(Error::damaged(path, "it doesn't hold settings")),
            Err(error) => Err(Error::damaged(path, error)),
        }
    }

    pub(crate) fn write(&self, path: &Path) -> Result<()> {
        files::write(path, js::stringify_pretty(&self.0).as_bytes())
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// Changes a setting. `false` when that is what it was already.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) -> bool {
        let value = value.into();
        if self.get(key) == Some(&value) {
            return false;
        }
        self.0.insert(key.to_owned(), value);
        self.note(key);
        true
    }

    /// Notes that something was changed here.
    fn note(&mut self, name: &str) {
        let ours = self.0.entry(OURS).or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(ours) = ours
            && !ours.iter().any(|other| other == name)
        {
            ours.push(name.into());
        }
    }

    fn noted(&self) -> impl Iterator<Item = &str> {
        self.texts(OURS)
    }

    /// Takes over everything that was changed here in `other`.
    pub(crate) fn keep(&mut self, other: &Self) {
        for name in other.noted() {
            if self.keep_connection(name, other) {
                continue;
            }
            if let Some(value) = other.get(name) {
                self.set(name, value.clone());
            }
        }
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::as_str).filter(|text| !text.is_empty())
    }

    fn texts(&self, key: &str) -> impl Iterator<Item = &str> {
        self.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
    }

    fn number(&self, key: &str, otherwise: f64) -> f64 {
        self.get(key).and_then(Value::as_f64).unwrap_or(otherwise)
    }

    /// `builtin:<id>` or `user:<file>`.
    pub fn background(&self) -> Option<&str> {
        self.text("background")
    }

    /// In points.
    pub fn background_blur(&self) -> f64 {
        self.number("backgroundBlur", 8.0).clamp(0.0, 40.0)
    }

    /// How dark the background is held, 0 to 1. The floor under every word on screen.
    pub fn background_dim(&self) -> f64 {
        self.number("backgroundDim", 0.55).clamp(0.0, 1.0)
    }

    /// The persona everything new starts with.
    pub fn persona(&self) -> Option<&str> {
        self.text("personaId")
    }

    /// The personas used last, the last one first. Some may be gone.
    pub fn recent_personas(&self) -> Vec<String> {
        self.texts("recentPersonaIds").map(str::to_owned).collect()
    }

    pub fn preset(&self) -> Option<&str> {
        self.text("presetId")
    }

    /// How a model's tokens are counted, when somebody would rather say. `auto` goes by the model.
    pub fn tokenizer(&self) -> &str {
        self.text("tokenizerEncoding").unwrap_or("auto")
    }

    /// How lore is looked for.
    pub fn lore(&self) -> lore::Settings {
        lore::Settings::read(self.get("worldInfo").unwrap_or(&Value::Null))
    }

    /// The lorebooks that are on in every chat, by their ids.
    pub fn lorebooks(&self) -> impl Iterator<Item = &str> {
        self.texts("globalLorebooks")
    }

    pub fn guidance(&self) -> Guidance {
        Guidance::read(self.get("guidance").unwrap_or(&Value::Null))
    }

    /// Variables shared by every chat.
    pub fn variables(&self) -> Variables {
        self.get("variables").map(read_variables).unwrap_or_default()
    }

    pub fn regex_scripts(&self) -> Vec<Script> {
        let scripts = self.get("regexScripts").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        scripts.iter().map(|raw| Script::read(raw, raw.get("id").and_then(Value::as_str).unwrap_or_default())).collect()
    }

    /// Whether speech is coloured at all.
    pub fn dialogue_colors(&self) -> bool {
        let on = self.get("dialogueColors").and_then(|colors| colors.get("enabled"));
        on.and_then(Value::as_bool).unwrap_or(true)
    }

    /// How a character's speech is coloured, and their light in the background.
    pub fn character_color(&self, avatar: &str) -> Choice {
        self.color("characters", avatar)
    }

    pub fn persona_color(&self, id: &str) -> Choice {
        self.color("personas", id)
    }

    fn color(&self, group: &str, key: &str) -> Choice {
        let color = |hex: &Value| hex.as_str().and_then(color::from_hex);
        let treatment = |raw: &Value, key: &str| match raw.get(key).and_then(Value::as_str) {
            Some("gradient") => Treatment::Gradient,
            Some("off") => Treatment::Off,
            _ => Treatment::Solid,
        };
        match self.get("dialogueColors").and_then(|colors| colors.get(group)?.get(key)) {
            // Before there were palettes: one colour for both, or none for speech.
            Some(hex @ Value::String(_)) => Choice { colors: color(hex).map(|color| vec![color]), ..Choice::default() },
            Some(Value::Null) => Choice { speech: Treatment::Off, ..Choice::default() },
            Some(raw @ Value::Object(_)) => {
                let colors = raw.get("colors").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
                let colors: Vec<_> = colors.iter().filter_map(color).collect();
                let picked = raw.get("source").and_then(Value::as_str) == Some("custom") && !colors.is_empty();
                Choice {
                    aura: treatment(raw, "aura"),
                    speech: treatment(raw, "dialogue"),
                    colors: picked.then_some(colors),
                }
            }
            _ => Choice::default(),
        }
    }
}
