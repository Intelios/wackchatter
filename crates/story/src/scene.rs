//! A chat with everybody in it: the character, the persona and the preset, as far as macros and
//! regex scripts can see them.

use serde_json::Value;

use crate::card::Card;
use crate::chat::{Chat, Message};
use crate::js;
use crate::macros::{Environment, Moment, Runtime, Variables, substitute, substitute_with};
use crate::preset::Preset;
use crate::random::Random;
use crate::regex::{self, At, Macros, On, Patterns, Script, placement};

/// Who `{{user}}` is without a persona.
pub const SOMEBODY: &str = "User";

/// One chat, dressed for macros.
#[derive(Clone, Debug)]
pub struct Scene {
    pub environment: Environment,
    /// Keeps `{{pick}}` on one answer for the whole chat.
    pub seed: String,
    pub local: Variables,
    pub global: Variables,
    pub now: Moment,
}

/// What somebody typed, as it goes into the chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sent {
    pub text: String,
    /// The variables its macros left behind, where they changed any.
    pub local: Option<Variables>,
    pub global: Option<Variables>,
}

/// A message as the transcript shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    pub reasoning: Option<String>,
}

impl Scene {
    /// `persona` is its name and its description. A chat can outlive its card.
    pub fn new(card: Option<&Card>, persona: Option<(&str, &str)>, chat: &Chat, preset: &Preset) -> Self {
        let field = |name: &str| card.map(|card| card.text(name).to_owned()).unwrap_or_default();
        let (user, persona) = persona.unwrap_or((SOMEBODY, ""));
        let environment = Environment {
            character: field("name"),
            user: user.to_owned(),
            description: field("description"),
            personality: field("personality"),
            // A chat can have a scenario of its own, and an empty one is a scenario too.
            scenario: match chat.metadata.get("scenario") {
                Some(Value::String(own)) => own.clone(),
                _ => field("scenario"),
            },
            persona: persona.to_owned(),
            example_messages: field("mes_example"),
            character_version: field("character_version"),
            character_prompt: field("system_prompt"),
            character_post_history: field("post_history_instructions"),
            creator_notes: field("creator_notes"),
            model: String::new(),
            max_context: Some(preset.context()),
            max_response: Some(preset.max_response()),
            ..Environment::default()
        };
        let mut scene = Self {
            environment,
            seed: chat.id.clone(),
            local: chat.variables(),
            global: Variables::new(),
            now: Moment::default(),
        };
        scene.remember(&chat.messages);
        scene
    }

    /// Takes note of what was said last, which macros can quote.
    pub fn remember(&mut self, messages: &[Message]) {
        let last = |wanted: &dyn Fn(&&Message) -> bool| {
            messages.iter().rev().find(wanted).map(|message| message.text().to_owned()).unwrap_or_default()
        };
        self.environment.last_message = last(&|_| true);
        self.environment.last_user_message = last(&|message| message.yours);
        self.environment.last_character_message = last(&|message| !message.yours);
    }

    /// A runtime that is thrown away after one text. Whatever a greeting or a display script sets
    /// is gone with it, so reading a chat never changes a variable.
    fn throwaway(&self) -> Runtime {
        Runtime::new(self.local.clone(), self.global.clone(), self.now, Random::new())
    }

    /// Fills in a text for the eye alone: a greeting, a card's notes.
    pub fn fill(&self, text: &str, source: &str) -> String {
        // Most texts have none, and a runtime copies every variable.
        if !text.contains("{{") && !text.contains('<') {
            return text.to_owned();
        }
        substitute(text, &self.environment, &self.seed, &mut self.throwaway(), source)
    }

    /// Fills in what somebody is about to send. It happens this once, and unlike anything that is
    /// only shown it counts: the variables it changes stay changed, even when nothing is left to
    /// say.
    pub fn send(&self, text: &str) -> Sent {
        let mut runtime = self.throwaway();
        let text = substitute(js::trim(text), &self.environment, &self.seed, &mut runtime, "message");
        Sent {
            text,
            local: runtime.local_changed.then_some(runtime.local),
            global: runtime.global_changed.then_some(runtime.global),
        }
    }

    /// What fills in the macros of a script.
    pub fn macros(&self) -> impl Macros {
        OnScreen(self)
    }

    /// Every message as the transcript shows it: a greeting's macros first, then the scripts that
    /// run on the screen.
    pub fn show(&self, messages: &[Message], scripts: &[Script], patterns: &mut Patterns) -> Vec<Shown> {
        let depths = regex::depths(messages.iter().map(|message| (message.hidden, message.text())), false);
        let scripts: Vec<Script> =
            scripts.iter().filter(|script| script.markdown_only && !script.disabled).cloned().collect();
        let mut macros = OnScreen(self);
        messages
            .iter()
            .zip(depths)
            .enumerate()
            .map(|(i, (message, depth))| {
                let mut run = |text: &str, placement| {
                    let at = At { on: On::Screen, placement, depth };
                    regex::apply(text, &scripts, at, &mut macros, patterns)
                };
                let side = if message.yours { placement::USER } else { placement::CHARACTER };
                Shown {
                    text: if i == 0 && !message.yours {
                        run(&self.fill(message.text(), "greeting"), side)
                    } else {
                        run(message.text(), side)
                    },
                    reasoning: message.current().reasoning().map(|text| run(text, placement::REASONING)),
                }
            })
            .collect()
    }
}

/// Macros in a script that runs on the screen.
struct OnScreen<'s>(&'s Scene);

impl Macros for OnScreen<'_> {
    fn expand(&mut self, text: &str, source: &str) -> String {
        self.0.fill(text, source)
    }

    fn expand_escaped(&mut self, text: &str, source: &str) -> String {
        let scene = self.0;
        substitute_with(text, &scene.environment, &scene.seed, &mut scene.throwaway(), source, Some(&regex::escape))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Swipe;
    use serde_json::json;

    fn chat(messages: Vec<Message>) -> Chat {
        Chat {
            id: "a".into(),
            character: "Mira.png".into(),
            title: "Chat".into(),
            created: 0,
            modified: 0,
            revision: 0,
            metadata: json!({ "variables": { "hour": 3 } }).as_object().unwrap().clone(),
            messages,
        }
    }

    fn message(yours: bool, text: &str) -> Message {
        Message::new("m", if yours { "Sam" } else { "Mira" }, yours, Swipe::new(text, ""))
    }

    fn scene(chat: &Chat) -> Scene {
        let card = json!({ "spec": "chara_card_v2", "data": { "name": "Mira", "scenario": "An evening." } });
        Scene::new(Some(&Card::read(card).unwrap()), Some(("Sam", "Rows.")), chat, &Preset::default())
    }

    fn script(find: &str, replace: &str, placement: &[i64], extra: Value) -> Script {
        let mut raw = json!({
            "scriptName": "s", "findRegex": find, "replaceString": replace, "placement": placement, "markdownOnly": true,
        });
        raw.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        Script::read(&raw, "s")
    }

    #[test]
    fn what_is_sent_counts() {
        let scene = scene(&chat(Vec::new()));
        let sent = scene.send("  I am {{user}}. {{incvar::hour}} o'clock.{{setglobalvar::seen::yes}}\n");
        assert_eq!(sent.text, "I am Sam. 4 o'clock.");
        assert_eq!(serde_json::to_value(sent.local).unwrap(), json!({ "hour": 4 }));
        assert_eq!(serde_json::to_value(sent.global).unwrap(), json!({ "seen": "yes" }));
        assert_eq!(scene.send("Well."), Sent { text: "Well.".into(), ..Sent::default() });
        assert_eq!(scene.send(" {{setvar::hour::9}} ").text, "", "there is nothing to say, and it is nine");
    }

    #[test]
    fn only_a_greeting_has_its_macros_filled_in() {
        let chat = chat(vec![
            message(false, "Hello, {{user}}. {{setvar::hour::4}}{{getvar::hour}}"),
            message(true, "I am {{user}}."),
            message(false, "Yes, {{user}}."),
        ]);
        let scene = scene(&chat);
        let shown: Vec<_> =
            scene.show(&chat.messages, &[], &mut Patterns::default()).into_iter().map(|shown| shown.text).collect();
        assert_eq!(shown, ["Hello, Sam. 4", "I am {{user}}.", "Yes, {{user}}."]);
        assert_eq!(scene.fill("{{getvar::hour}}", "x"), "3", "nothing it set is kept");

        let yours = [message(true, "{{user}}")];
        assert_eq!(scene.show(&yours, &[], &mut Patterns::default())[0].text, "{{user}}");
    }

    #[test]
    fn scripts_run_after_the_macros_and_by_their_place() {
        let mut thinking = message(false, "Sam nods. <ooc>note</ooc>");
        let mut swipe = Swipe::new("Sam nods. <ooc>note</ooc>", "");
        swipe.set_extra("reasoning", "Sam thinks.");
        thinking.push(swipe);
        let chat = chat(vec![message(false, "Hi {{user}}"), message(true, "Sam waves"), thinking]);
        let scripts = [
            script("/<ooc>.*<\\/ooc>/g", "", &[placement::CHARACTER], json!({})),
            script("/{{user}}/g", "**{{user}}**", &[placement::CHARACTER], json!({ "substituteRegex": 2 })),
            script("/Sam/g", "sam", &[placement::REASONING], json!({})),
            script("/waves/g", "bows", &[placement::USER], json!({ "minDepth": 1, "maxDepth": 1 })),
            script("/./g", "", &[placement::CHARACTER], json!({ "disabled": true })),
            script("/./g", "", &[placement::CHARACTER], json!({ "markdownOnly": false, "promptOnly": true })),
        ];
        let shown = scene(&chat).show(&chat.messages, &scripts, &mut Patterns::default());
        assert_eq!(shown[0].text, "Hi **Sam**");
        assert_eq!(shown[1].text, "Sam bows");
        assert_eq!(shown[2], Shown { text: "**Sam** nods. ".into(), reasoning: Some("sam thinks.".into()) });
    }

    #[test]
    fn a_chat_can_have_its_own_scenario() {
        let mut chat = chat(vec![]);
        assert_eq!(scene(&chat).environment.scenario, "An evening.");
        chat.metadata.insert("scenario".into(), json!(""));
        assert_eq!(scene(&chat).environment.scenario, "");
    }
}
