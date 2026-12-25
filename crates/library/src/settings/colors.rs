//! The colours somebody chose for a speaker: how what they say is coloured, and their light in the
//! background.

use serde_json::{Value, json};
use wackchatter_story::color;
use wackchatter_story::palette::{Choice, Treatment};

use super::Settings;

const COLORS: &str = "dialogueColors";
/// What a speaker is noted under when they were given colours here: this, their group and their id.
const COLOR: &str = "dialogueColors/";

/// The two kinds of speaker, as the file calls them.
const CHARACTERS: &str = "characters";
const PERSONAS: &str = "personas";

impl Settings {
    /// Whether speech is coloured at all.
    pub fn dialogue_colors(&self) -> bool {
        self.get(COLORS).and_then(|colors| colors.get("enabled")?.as_bool()).unwrap_or(true)
    }

    /// `avatar` is the name of the character's file.
    pub fn character_color(&self, avatar: &str) -> Choice {
        self.color(CHARACTERS, avatar)
    }

    pub fn persona_color(&self, id: &str) -> Choice {
        self.color(PERSONAS, id)
    }

    /// `false` when that is what it was already.
    pub fn set_character_color(&mut self, avatar: &str, choice: &Choice) -> bool {
        self.set_color(CHARACTERS, avatar, choice)
    }

    pub fn set_persona_color(&mut self, id: &str, choice: &Choice) -> bool {
        self.set_color(PERSONAS, id, choice)
    }

    fn raw_color(&self, group: &str, key: &str) -> Option<&Value> {
        self.get(COLORS)?.get(group)?.get(key)
    }

    fn color(&self, group: &str, key: &str) -> Choice {
        let color = |hex: &Value| hex.as_str().and_then(color::from_hex);
        let treatment = |raw: &Value, key: &str| match raw.get(key).and_then(Value::as_str) {
            Some("gradient") => Treatment::Gradient,
            Some("off") => Treatment::Off,
            _ => Treatment::Solid,
        };
        match self.raw_color(group, key) {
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

    fn set_color(&mut self, group: &str, key: &str, choice: &Choice) -> bool {
        if self.color(group, key) == *choice {
            return false;
        }
        let word = |treatment, solid| match treatment {
            Treatment::Gradient => "gradient",
            Treatment::Off => "off",
            Treatment::Solid => solid,
        };
        let mut raw = json!({ "source": "portrait" });
        if let Some(colors) = &choice.colors {
            let colors: Vec<String> = colors.iter().map(|color| color::to_hex(*color)).collect();
            raw = json!({ "source": "custom", "colors": colors });
        }
        raw["aura"] = word(choice.aura, "single").into();
        raw["dialogue"] = word(choice.speech, "solid").into();
        // Whoever goes by their portrait is no exception, and needs no word about it.
        self.put_color(group, key, (*choice != Choice::default()).then_some(raw));
        true
    }

    fn put_color(&mut self, group: &str, key: &str, raw: Option<Value>) {
        let mut colors = self.get(COLORS).and_then(Value::as_object).cloned().unwrap_or_default();
        let mut speakers = colors.get(group).and_then(Value::as_object).cloned().unwrap_or_default();
        match raw {
            Some(raw) => _ = speakers.insert(key.to_owned(), raw),
            None => _ = speakers.shift_remove(key),
        }
        colors.insert(group.to_owned(), speakers.into());
        self.0.insert(COLORS.to_owned(), colors.into());
        self.note(&format!("{COLOR}{group}/{key}"));
    }

    /// Has a character's colours be those of the file they are in now, or nobody's.
    pub(super) fn move_color(&mut self, from: &str, to: Option<&str>) -> bool {
        let Some(raw) = self.raw_color(CHARACTERS, from).cloned() else { return false };
        self.put_color(CHARACTERS, from, None);
        if let Some(to) = to {
            self.put_color(CHARACTERS, to, Some(raw));
        }
        true
    }

    /// Takes over a speaker's colours as they are in `other`, when that is what `name` is a note of.
    pub(super) fn keep_color(&mut self, name: &str, other: &Self) -> bool {
        let Some((group, key)) = name.strip_prefix(COLOR).and_then(|name| name.split_once('/')) else { return false };
        self.put_color(group, key, other.raw_color(group, key).cloned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Settings {
        let raw = json!({ "dialogueColors": {
            "enabled": false,
            "characters": { "Old.png": "#a78bfa", "Quiet.png": null },
            "personas": { "sam": { "source": "custom", "colors": ["#ff0000", "#00ff00"], "aura": "gradient", "dialogue": "off" } },
            "someday": 1,
        } });
        Settings(raw.as_object().unwrap().clone())
    }

    #[test]
    fn colours_come_out_as_they_went_in() {
        let mut settings = library();
        let red = [255.0, 0.0, 0.0];
        assert!(!settings.dialogue_colors());
        assert_eq!(settings.character_color("Old.png").colors, Some(vec![[167.0, 139.0, 250.0]]));
        assert_eq!(settings.character_color("Quiet.png").speech, Treatment::Off);
        let sam = settings.persona_color("sam");
        assert_eq!(
            (sam.aura, sam.speech, sam.colors.as_ref().unwrap().len()),
            (Treatment::Gradient, Treatment::Off, 2)
        );

        assert!(!settings.set_persona_color("sam", &sam), "nothing changed");
        let choices = [
            Choice { colors: Some(vec![red]), ..Choice::default() },
            Choice { aura: Treatment::Gradient, ..Choice::default() },
            Choice { speech: Treatment::Off, aura: Treatment::Solid, colors: Some(vec![red, red, red]) },
        ];
        for choice in choices {
            assert!(settings.set_character_color("Old.png", &choice));
            assert_eq!(settings.character_color("Old.png"), choice);
        }
        let raw = settings.get(COLORS).unwrap().clone();
        assert_eq!(raw["characters"]["Old.png"]["colors"][0], "#ff0000");
        assert_eq!(
            (&raw["enabled"], &raw["someday"], raw["characters"]["Quiet.png"].is_null()),
            (&json!(false), &json!(1), true)
        );
        assert!(settings.set_character_color("Old.png", &Choice::default()));
        assert_eq!(settings.raw_color(CHARACTERS, "Old.png"), None, "the portrait's are no exception");
    }

    #[test]
    fn a_new_copy_keeps_the_ones_chosen_here() {
        let mut here = library();
        here.set_character_color("Old.png", &Choice::default());
        here.set_persona_color("wren", &Choice { speech: Treatment::Off, ..Choice::default() });
        // Meanwhile somebody else got other colours in 3.x.
        let mut fresh = library();
        fresh.0[COLORS]["personas"]["sam"] = "#0000ff".into();
        fresh.keep(&here);
        assert_eq!(fresh.character_color("Old.png"), Choice::default());
        assert_eq!(fresh.persona_color("wren").speech, Treatment::Off);
        assert_eq!(fresh.persona_color("sam").colors, Some(vec![[0.0, 0.0, 255.0]]));
        assert_eq!(fresh.noted().count(), 2, "and the next copy keeps them too");
    }
}
