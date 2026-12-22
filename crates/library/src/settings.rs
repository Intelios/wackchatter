//! `settings.json`, as far as it is needed so far.
//!
//! The file is kept whole and read out of on demand, so that a setting this build doesn't know is
//! still there when the file is written back.

use std::fs;
use std::path::Path;

use serde_json::{Map, Value};
use wackchatter_story::macros::Variables;
use wackchatter_story::regex::Script;

use crate::{Error, Result};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings(Map<String, Value>);

/// How somebody's speech is coloured, and their light in the background.
#[derive(Clone, Debug, PartialEq)]
pub enum DialogueColor {
    /// One colour for both.
    Fixed(String),
    /// Speech left plain. The light still follows the portrait.
    Off,
    Palette {
        aura: Treatment,
        dialogue: Treatment,
        source: Source,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Treatment {
    Off,
    Solid,
    Gradient,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Portrait,
    Colors(Vec<String>),
}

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

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::as_str).filter(|text| !text.is_empty())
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

    pub fn preset(&self) -> Option<&str> {
        self.text("presetId")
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

    pub fn character_color(&self, avatar: &str) -> Option<DialogueColor> {
        self.color("characters", avatar)
    }

    pub fn persona_color(&self, id: &str) -> Option<DialogueColor> {
        self.color("personas", id)
    }

    fn color(&self, group: &str, key: &str) -> Option<DialogueColor> {
        let treatment = |raw: &Value, key: &str| match raw.get(key).and_then(Value::as_str) {
            Some("gradient") => Treatment::Gradient,
            Some("off") => Treatment::Off,
            _ => Treatment::Solid,
        };
        match self.get("dialogueColors")?.get(group)?.get(key)? {
            Value::Null => Some(DialogueColor::Off),
            Value::String(hex) => Some(DialogueColor::Fixed(hex.clone())),
            raw @ Value::Object(_) => {
                let colors = raw.get("colors").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
                let colors: Vec<String> = colors.iter().filter_map(|c| c.as_str().map(str::to_owned)).collect();
                let custom = raw.get("source").and_then(Value::as_str) == Some("custom") && !colors.is_empty();
                Some(DialogueColor::Palette {
                    aura: treatment(raw, "aura"),
                    dialogue: treatment(raw, "dialogue"),
                    source: if custom { Source::Colors(colors) } else { Source::Portrait },
                })
            }
            _ => None,
        }
    }
}

/// Variables as they are saved. Anything that is neither text nor a number is left out.
pub(crate) fn read_variables(raw: &Value) -> Variables {
    let Some(raw) = raw.as_object() else { return Variables::new() };
    raw.iter().filter_map(|(name, value)| Some((name.clone(), serde_json::from_value(value.clone()).ok()?))).collect()
}
