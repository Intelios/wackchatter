//! What a prompt can be for, and what goes into it beside the preset, the card and the messages:
//! memory, notes and guidance. Those belong to a chat or to the app, and say themselves where they
//! go.

use serde_json::{Map, Value};

use super::Role;
use crate::chat;
use crate::js;

/// What a reply is asked for as. A preset can have prompts that only go with some of these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    #[default]
    Send,
    /// Another take on the last reply.
    Swipe,
    /// The last reply again, in its place.
    Regenerate,
    /// More of the last reply.
    Continue,
    /// The next message, written as you.
    Impersonate,
}

impl Kind {
    /// What a preset calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Send => "normal",
            Self::Swipe => "swipe",
            Self::Regenerate => "regenerate",
            Self::Continue => "continue",
            Self::Impersonate => "impersonate",
        }
    }

    /// The messages a reply of this kind goes on from, and what it is really asked for as. `None`
    /// where there is no reply to take again or to carry on.
    pub fn basis(self, messages: &[chat::Message]) -> Option<(Self, &[chat::Message])> {
        let reply = messages.last().is_some_and(|last| !last.yours);
        match self {
            Self::Send | Self::Impersonate => Some((self, messages)),
            // The last try came to nothing, or its reply was deleted.
            Self::Regenerate if !messages.is_empty() && !reply => Some((Self::Send, messages)),
            _ if !reply => None,
            Self::Continue => Some((self, messages)),
            Self::Swipe | Self::Regenerate => Some((self, &messages[..messages.len() - 1])),
        }
    }
}

/// Where something goes that no preset has a place for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// In front of the prompt it belongs to: the scenario for a note, the main prompt for memory.
    Before,
    After,
    /// Among the messages, with this many after it.
    Depth(i64),
    #[default]
    Nowhere,
}

/// The persona's description, in the place the persona names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PersonaPlace {
    /// Where the preset has it.
    #[default]
    Prompt,
    /// In the author's note, in front of the rest or after it.
    NoteTop,
    NoteBottom,
    Depth(i64, Role),
    /// Only where `{{persona}}` is.
    Nowhere,
}

impl PersonaPlace {
    /// Reads it from a saved persona.
    pub fn read(persona: &Value) -> Self {
        match text(persona, "position") {
            Some("topAuthorNote") => Self::NoteTop,
            Some("bottomAuthorNote") => Self::NoteBottom,
            Some("atDepth") => {
                let (depth, role) = Self::deep(persona);
                Self::Depth(depth, role)
            }
            Some("none") => Self::Nowhere,
            _ => Self::Prompt,
        }
    }

    /// How deep in the chat a saved persona goes, and as whose words. It stays written down while
    /// the persona goes somewhere else.
    pub fn deep(persona: &Value) -> (i64, Role) {
        (depth(persona, "depth", 2), role(persona, "role"))
    }

    /// What a saved persona says of it.
    pub fn write(self) -> Map<String, Value> {
        let position = match self {
            Self::Prompt => "inPrompt",
            Self::NoteTop => "topAuthorNote",
            Self::NoteBottom => "bottomAuthorNote",
            Self::Depth(..) => "atDepth",
            Self::Nowhere => "none",
        };
        let mut persona = Map::from_iter([("position".to_owned(), position.into())]);
        if let Self::Depth(depth, role) = self {
            persona.extend([("depth".to_owned(), depth.into()), ("role".to_owned(), role.name().into())]);
        }
        persona
    }
}

/// The author's note: said again and again near the end, so that it isn't forgotten.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    /// How many messages of yours from one time to the next. Nought is never.
    pub every: f64,
    pub place: Place,
    pub role: Role,
}

impl Default for Note {
    fn default() -> Self {
        Self::read(&Value::Null)
    }
}

impl Note {
    /// Reads it from a chat's details.
    pub fn read(note: &Value) -> Self {
        Self {
            text: text(note, "text").unwrap_or_default().to_owned(),
            every: note.get("interval").and_then(Value::as_f64).unwrap_or(1.0),
            place: match text(note, "position") {
                Some("beforeScenario") => Place::Before,
                Some("afterScenario") => Place::After,
                _ => Place::Depth(depth(note, "depth", 4)),
            },
            role: role(note, "role"),
        }
    }

    /// What it says this time, with a persona that wants to be in it. Often nothing.
    pub(super) fn says(&self, messages: &[chat::Message], place: PersonaPlace, persona: &str) -> String {
        let yours = messages.iter().filter(|message| message.yours).count();
        let every = self.every.floor().max(1.0) as usize;
        if self.every <= 0.0 || yours == 0 || !yours.is_multiple_of(every) {
            return String::new();
        }
        let persona = |wanted| if place == wanted { persona } else { "" };
        let parts = [persona(PersonaPlace::NoteTop), &self.text, persona(PersonaPlace::NoteBottom)];
        parts.into_iter().filter(|part| !js::trim(part).is_empty()).collect::<Vec<_>>().join("\n")
    }
}

/// What happened before the messages that are sent: a summary, or what Nexus remembers of it.
/// There is only ever one of the two. Both would tell the model the same events twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Memory {
    /// `summary` or `memories`: the macro that stands for the text, and what its part is called.
    pub name: &'static str,
    pub text: String,
    /// What goes around it.
    pub template: String,
    pub place: Place,
    pub role: Role,
}

impl Memory {
    /// A chat's summary. `None` when it has none.
    pub fn summary(summary: &Value, settings: &Value) -> Option<Self> {
        let text = text(summary, "text")?;
        Self::read("summary", text, settings, "[Summary: {{summary}}]", "afterMain")
    }

    /// What Nexus found for this turn.
    pub fn recalled(text: &str, settings: &Value) -> Option<Self> {
        let around = "[Story knowledge. Respect chronology, attribution and who knows each fact.\n{{memories}}]";
        // Among the messages, because it is another every turn: in front of the card it would cost
        // the cache of everything after it.
        Self::read("memories", text, settings, around, "atDepth")
    }

    fn read(name: &'static str, said: &str, settings: &Value, around: &str, otherwise: &str) -> Option<Self> {
        let said = js::trim(said);
        let place = |word: &str| {
            Some(match word {
                "beforeMain" => Place::Before,
                "afterMain" => Place::After,
                "atDepth" => Place::Depth(depth(settings, "depth", 2)),
                "none" => Place::Nowhere,
                _ => return None,
            })
        };
        (!said.is_empty()).then(|| Self {
            name,
            text: said.to_owned(),
            template: text(settings, "template").unwrap_or(around).to_owned(),
            place: text(settings, "position").and_then(place).or_else(|| place(otherwise)).unwrap_or_default(),
            role: role(settings, "role"),
        })
    }
}

/// How a reply is steered: by what is typed for this one, and by guides that stay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guidance {
    /// What goes around the text typed for one reply, `{{input}}`.
    pub template: String,
    pub depth: i64,
    pub role: Role,
    pub guide_depth: i64,
    pub guide_role: Role,
}

impl Default for Guidance {
    fn default() -> Self {
        Self::read(&Value::Null)
    }
}

impl Guidance {
    /// Reads it from the app's settings.
    pub fn read(settings: &Value) -> Self {
        let around = "[Take the following into special consideration for your next message: {{input}}]";
        Self {
            template: text(settings, "template").unwrap_or(around).to_owned(),
            depth: depth(settings, "depth", 0),
            role: role(settings, "role"),
            guide_depth: depth(settings, "guideDepth", 1),
            guide_role: role(settings, "guideRole"),
        }
    }

    /// Writes it into what is stored already. Whatever else is written there stays.
    pub fn write(self, settings: Option<&Value>) -> Value {
        let mut all = settings.and_then(Value::as_object).cloned().unwrap_or_default();
        all.insert("template".into(), self.template.into());
        all.insert("depth".into(), self.depth.into());
        all.insert("role".into(), self.role.name().into());
        all.insert("guideDepth".into(), self.guide_depth.into());
        all.insert("guideRole".into(), self.guide_role.name().into());
        all.into()
    }
}

/// An instruction that goes with every reply of a chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guide {
    pub id: String,
    pub text: String,
}

impl Guide {
    /// Reads those of a chat that are switched on.
    pub fn read(guides: &Value) -> Vec<Self> {
        let on = guides.as_array().into_iter().flatten().filter(|guide| guide.get("enabled").is_some_and(js::truthy));
        on.map(|guide| Self {
            id: text(guide, "id").unwrap_or_default().to_owned(),
            text: text(guide, "text").unwrap_or_default().to_owned(),
        })
        .collect()
    }
}

fn text<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
    value.get(key).and_then(Value::as_str)
}

fn depth(value: &Value, key: &str, otherwise: i64) -> i64 {
    value.get(key).and_then(Value::as_f64).map_or(otherwise, |depth| depth.floor().max(0.0) as i64)
}

fn role(value: &Value, key: &str) -> Role {
    text(value, key).and_then(Role::read).unwrap_or(Role::System)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Guidance, Role};

    #[test]
    fn guidance_is_read_back_as_it_was_written() {
        let stored = json!({ "depth": 3, "somebody else's": true });
        let guidance = Guidance {
            template: "Do this: {{input}}".into(),
            guide_depth: 4,
            guide_role: Role::User,
            ..Guidance::read(&stored)
        };
        let written = guidance.clone().write(Some(&stored));
        assert_eq!(Guidance::read(&written), guidance);
        assert_eq!((&written["depth"], &written["guideRole"]), (&json!(3), &json!("user")));
        assert_eq!(written["somebody else's"], true);
        assert_eq!(Guidance::read(&Guidance::default().write(None)), Guidance::default());
    }
}
