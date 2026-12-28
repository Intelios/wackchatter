//! What there is to find something in in the preset: every prompt, whichever of them is open, and the settings
//! that are words.

use rune::TextEdit;
use wackchatter_story::draft::{Kind, SETTINGS};

use super::Preset;
use super::prompt::{NAME, TEXT};
use super::sent::FOLDS;
use crate::app::App;
use crate::find::{Part, Place, Text};

/// What the setting with this key is folded away in.
fn fold(key: &str) -> Option<&'static str> {
    FOLDS.iter().find(|(_, _, keys)| keys.contains(&key)).map(|(name, ..)| *name)
}

impl Preset {
    /// A field of the prompt that is open, and what it is called.
    pub fn field(&mut self, part: Part) -> Option<(&mut TextEdit, String)> {
        let editor = self.editor.as_mut()?;
        match part {
            Part::Name => Some((&mut editor.name, NAME.to_owned())),
            _ => Some((&mut editor.text, TEXT.to_owned())),
        }
    }
}

impl App {
    pub fn say_preset<'a>(&'a self, texts: &mut Vec<Text<'a>>) -> bool {
        let state = &self.preset;
        for prompt in self.prompts() {
            let open = state
                .editor
                .as_ref()
                .filter(|editor| editor.id == prompt.id && state.open.as_deref() == Some(prompt.id));
            let place = |part: Part| Place::Prompt(prompt.id.to_owned(), part);
            let key = |key: &str| open.map(|_| key.to_owned());
            let name = open.map_or(prompt.name, |editor| &editor.name.text);
            texts.push(Text::new(place(Part::Name), key(NAME), name));
            if !prompt.is_filled() {
                let content = open.map_or(prompt.content, |editor| &editor.text.text);
                texts.push(Text::new(place(Part::Words), key(TEXT), content));
            }
        }
        for setting in SETTINGS.iter().filter(|setting| setting.kind == Kind::Text) {
            if let Some(edit) = state.fields.get(setting.key) {
                let shows = state.open.is_none() && fold(setting.key).is_some_and(|fold| state.unfolded.contains(fold));
                let key = shows.then(|| setting.key.to_owned());
                texts.push(Text::new(Place::Setting(setting.key), key, &*edit.text));
            }
        }
        true
    }

    pub fn show_prompt(&mut self, id: &str) {
        if self.preset.open.as_deref() != Some(id) {
            self.turn_prompt(id);
        }
    }

    /// Goes back to the page the settings are on, and unfolds the one with this key.
    pub fn show_preset_setting(&mut self, key: &str) {
        if self.preset.open.is_some() {
            self.close_prompt();
        }
        self.preset.unfolded.extend(fold(key));
    }
}
