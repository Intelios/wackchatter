//! What 3.3 does otherwise, or never could. Everything the two share is held to its answers in
//! `tests/answers.rs`.

use serde_json::json;

use super::*;
use crate::card::Card;
use crate::chat::{Chat, Swipe};
use crate::tokens::Encoding;

/// A preset with these prompts, in this order, and the ones every preset has switched off.
fn preset(prompts: Value, more: Value) -> Preset {
    let ids: Vec<&str> =
        prompts.as_array().unwrap().iter().map(|prompt| prompt["identifier"].as_str().unwrap()).collect();
    let blank = Preset::read(json!({ "prompts": [], "prompt_order": [] })).unwrap();
    let built_in =
        blank.prompts().map(|(prompt, _)| prompt["identifier"].as_str().unwrap()).filter(|id| !ids.contains(id));
    let order: Vec<Value> = ids
        .iter()
        .map(|id| json!({ "identifier": id, "enabled": true }))
        .chain(built_in.map(|id| json!({ "identifier": id, "enabled": false })))
        .collect();
    let mut raw = json!({ "prompts": prompts, "prompt_order": [{ "character_id": 100001, "order": order }] });
    raw.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    Preset::read(raw).unwrap()
}

fn marker(id: &str) -> Value {
    json!({ "identifier": id, "marker": true })
}

/// `>` in front of what is yours.
fn chat(said: &[&str]) -> Vec<chat::Message> {
    let message = |(at, text): (usize, &&str)| {
        let (yours, text) = text.strip_prefix('>').map_or((false, *text), |text| (true, text));
        let name = if yours { "Sam" } else { "Mira" };
        chat::Message::new(format!("m{at}"), name, yours, Swipe::new(text, ""))
    };
    said.iter().enumerate().map(message).collect()
}

struct Table {
    preset: Preset,
    scene: Scene,
    messages: Vec<chat::Message>,
    counter: Counter,
}

impl Table {
    fn new(preset: Preset, card: Value, said: &[&str]) -> Self {
        let card = Card::read(json!({ "spec": "chara_card_v2", "data": card })).unwrap();
        let empty = Chat {
            id: "c".into(),
            character: "Mira.png".into(),
            title: String::new(),
            created: 0,
            modified: 0,
            revision: 0,
            metadata: Map::new(),
            messages: Vec::new(),
        };
        let scene = Scene::new(Some(&card), Some(("Sam", "Tall.")), &empty, &preset);
        Self { preset, scene, messages: chat(said), counter: Counter::new(Encoding::Cl100k) }
    }

    fn parts(&self, kind: Kind) -> Parts<'_> {
        Parts {
            kind,
            preset: &self.preset,
            scene: &self.scene,
            messages: &self.messages,
            persona: PersonaPlace::Prompt,
            note: Note::default(),
            memory: None,
            guides: Vec::new(),
            steer: String::new(),
            guidance: Guidance::default(),
            scripts: &[],
        }
    }

    fn build(&self, kind: Kind, lore: &Lore, room: Option<usize>) -> Prompt {
        build(&self.parts(kind), lore, room, &self.counter)
    }

    fn texts(&self, kind: Kind) -> Vec<String> {
        self.build(kind, &Lore::default(), None).messages.into_iter().map(|message| message.text).collect()
    }
}

fn talk() -> Value {
    json!([{ "identifier": "main", "content": "Be {{char}}." }, marker(HISTORY)])
}

#[test]
fn without_a_room_everything_goes_in() {
    let long = "The tide came in. ".repeat(2_000);
    let said: Vec<&str> = (0..60).map(|_| long.as_str()).collect();
    // What the preset says fits is SillyTavern's business.
    let table = Table::new(preset(talk(), json!({ "openai_max_context": 4095 })), json!({ "name": "Mira" }), &said);
    let whole = table.build(Kind::Send, &Lore::default(), None);
    assert_eq!((whole.messages.len(), whole.dropped, whole.short), (62, 0, false));
    assert!(whole.tokens > 500_000);
    let half = table.build(Kind::Send, &Lore::default(), Some(whole.tokens / 2));
    assert!(half.short && half.dropped > 30 && half.tokens <= whole.tokens / 2);
}

#[test]
fn the_newest_message_always_goes() {
    let long = format!(">{}", "The tide came in. ".repeat(500));
    let table = Table::new(preset(talk(), json!({})), json!({ "name": "Mira" }), &["Hello.", &long]);
    let prompt = table.build(Kind::Send, &Lore::default(), Some(100));
    let from_chat: Vec<_> = prompt.messages.iter().filter(|message| message.is_history()).collect();
    assert_eq!(from_chat.len(), 1);
    assert!(from_chat[0].text.starts_with("The tide"));
    assert_eq!((prompt.dropped, prompt.short), (1, true));
    assert!(prompt.tokens > 100, "for the maker of the model to refuse, or not");
}

#[test]
fn words_around_nothing_are_left_out() {
    let prompts = json!([marker("scenario"), marker("charPersonality"), marker("worldInfoBefore"), marker(HISTORY)]);
    let around = json!({ "scenario_format": "[Where: {{scenario}}]", "personality_format": "[Who: {{personality}}]", "wi_format": "[Lore: {0}]", "new_chat_prompt": "" });
    let table =
        Table::new(preset(prompts.clone(), around), json!({ "name": "Mira", "scenario": "A pier." }), &[">Hi."]);
    assert_eq!(table.texts(Kind::Send), ["[Where: A pier.]", "Hi."]);

    // An empty box is no words around it, not no scenario.
    let empty = json!({ "scenario_format": "", "personality_format": " ", "wi_format": "", "new_chat_prompt": "" });
    let card = json!({ "name": "Mira", "scenario": "A pier.", "personality": "Dry." });
    let table = Table::new(preset(prompts, empty), card, &[">Hi."]);
    let lore = Lore { before: "The $& lamp.".into(), ..Lore::default() };
    let texts: Vec<_> = table.build(Kind::Send, &lore, None).messages.into_iter().map(|m| m.text).collect();
    assert_eq!(texts, ["A pier.", "Dry.", "The $& lamp.", "Hi."]);
}

#[test]
fn a_cards_macros_are_filled_in_where_a_preset_names_its_text() {
    let own = json!({ "identifier": "own", "content": "About {{user}}: {{persona}}" });
    let prompts = json!([marker("scenario"), marker("charPersonality"), own, marker(HISTORY)]);
    let card = json!({ "name": "Mira", "scenario": "{{user}} is late.", "personality": "<USER>'s friend." });
    let mut table = Table::new(preset(prompts, json!({ "new_chat_prompt": "" })), card, &[">Hi."]);
    table.scene.environment.persona = "{{user}} rows for {{char}}.".into();
    // 3.3 sends the braces, and SillyTavern doesn't.
    assert_eq!(table.texts(Kind::Send), ["Sam is late.", "Sam's friend.", "About Sam: Sam rows for Mira.", "Hi."]);
    assert!(table.build(Kind::Send, &Lore::default(), None).warnings.is_empty());
}

#[test]
fn a_reply_is_carried_on_and_nothing_else_is() {
    let prompts = json!([marker(HISTORY), { "identifier": "own", "role": "assistant", "content": "Mm." }]);
    let raw = json!({ "continue_prefill": true, "continue_postfix": "", "new_chat_prompt": "" });
    let table = Table::new(preset(prompts, raw), json!({ "name": "Mira" }), &[">Well?", "The lamp"]);
    // 3.3 has the model carry on "Mm.".
    assert_eq!(table.texts(Kind::Continue), ["Well?", "Mm.", "The lamp"]);
}

#[test]
fn the_last_message_is_the_one_that_was_said() {
    let prompts =
        json!([marker(HISTORY), { "identifier": "own", "content": "{{lastCharMessage}}/{{lastUserMessage}}" }]);
    let table =
        Table::new(preset(prompts, json!({ "new_chat_prompt": "" })), json!({ "name": "Mira" }), &["Hello.", ">Hi."]);
    // Where 3.3 reads the reply that hasn't been written yet.
    assert_eq!(table.texts(Kind::Send).last().unwrap(), "Hello./Hi.");
}
