//! A made-up preset, as large as the ones people share: two dozen blocks, one of them of 15,000
//! letters, and 50,000 in all.

use serde_json::{Value, json};

/// What the preset is called.
pub const LONG_EVENINGS: &str = "Long Evenings";

const BLOCKS: [&str; 13] = [
    "Style",
    "Pacing",
    "Slow Burn",
    "Dialogue",
    "Senses",
    "World",
    "Worn-out Phrases",
    "Format",
    "Thinking",
    "Length",
    "Moods",
    "Crowds",
    "Continuity",
];

const WHEN: [&str; 16] = [
    "a scene begins",
    "somebody new walks in",
    "{{char}} is lying",
    "{{user}} says very little",
    "two people disagree",
    "nothing has happened for a while",
    "an object matters",
    "the weather comes up",
    "{{char}} remembers something",
    "a question goes unanswered",
    "someone is hurt",
    "the place changes",
    "a promise is made",
    "{{char}} is alone",
    "a joke falls flat",
    "the scene is about to end",
];

const THEN: [&str; 14] = [
    "show what their hands are doing before you say what they feel.",
    "let one concrete detail stand for the whole place.",
    "The narrator stays out of it and lets the reader draw the conclusion.",
    "write the shorter sentence first and see whether the longer one is still needed.",
    "keep to what {{char}} could know from where they stand.",
    "The narrator names the thing once and never explains it.",
    "leave {{user}}'s thoughts, words and choices to {{user}}.",
    "let a pause do the work that an adverb would do badly.",
    "bring back something small from earlier, changed a little.",
    "say it plainly, as if to somebody who was there.",
    "give the other person in the room something to do.",
    "The narrator may be wrong, and is never unkind about it.",
    "move the scene forward by one step, not by three.",
    "end the paragraph on what happens and not on what it means.",
];

const TIRED: [&str; 12] = [
    "a breath nobody knew they were holding",
    "a silence that hangs heavy",
    "a voice barely above a whisper",
    "eyes that darken with something unreadable",
    "a shiver that runs down a spine",
    "an air thick with tension",
    "a smile that doesn't reach the eyes",
    "a heart that skips a beat",
    "words that hang between them",
    "a gaze that lingers a moment too long",
    "knuckles that turn white",
    "a jaw that tightens",
];

const RATHER: [&str; 15] = [
    "what the person does with the cup in front of them",
    "the sound the room makes when nobody speaks",
    "what is said next, a little too quickly",
    "where they look instead",
    "the coat that is not taken off",
    "a chair that is moved, and moved back",
    "the wrong answer to an easy question",
    "a door that is left open on purpose",
    "somebody else in the room who notices",
    "the thing they were about to say and did not",
    "a job that did not need doing, done twice",
    "how long the kettle takes",
    "the name they avoid using",
    "a letter folded along the wrong line",
    "the light that somebody forgot to put out",
];

/// The preset as its file holds it.
pub fn preset() -> Value {
    let mut prompts = vec![json!({
        "identifier": "main", "name": "Main Prompt", "system_prompt": true, "role": "system",
        "content": format!(
            "You are the narrator of a long story told by two. You will always write {{{{char}}}}'s next reply in a way \
             that is always vivid. {{{{user}}}} writes their own part, and nobody else does.\n\n{}",
            rules(0, 14)
        ),
    })];
    let mut order = vec![json!({ "identifier": "main", "enabled": true })];
    for (at, name) in BLOCKS.into_iter().enumerate() {
        let about =
            format!("These rules are about {}. Keep the {name} rules in mind above all else.", name.to_lowercase());
        let rules = if name == "Worn-out Phrases" { phrases() } else { rules(at + 1, 24) };
        let id = format!("custom-00000000-0000-4000-8000-{at:012}");
        prompts.push(json!({
            "identifier": id, "name": name, "role": "system", "content": format!("{about}\n\n{rules}"),
            "injection_position": 0, "injection_depth": 4, "injection_order": 100, "forbid_overrides": false,
        }));
        order.push(json!({ "identifier": id, "enabled": name != "Thinking" }));
    }
    for id in [
        "worldInfoBefore",
        "personaDescription",
        "charDescription",
        "charPersonality",
        "scenario",
        "worldInfoAfter",
        "dialogueExamples",
        "chatHistory",
        "jailbreak",
    ] {
        order.push(json!({ "identifier": id, "enabled": true }));
    }
    json!({
        "temperature": 0.95, "top_p": 0.98, "openai_max_context": 128_000, "openai_max_tokens": 8_192,
        "prompts": prompts, "prompt_order": [{ "character_id": 100_001, "order": order }],
    })
}

/// So many rules, others for each block, in paragraphs of six.
fn rules(block: usize, count: usize) -> String {
    let rules: Vec<String> = (0..count)
        .map(|at| {
            let then = THEN[(at * 5 + block * 3) % THEN.len()];
            format!("When {}, {}", WHEN[(at * 7 + block * 5) % WHEN.len()], then)
        })
        .collect();
    rules.chunks(6).map(|rules| rules.join(" ")).collect::<Vec<_>>().join("\n\n")
}

fn phrases() -> String {
    let each = TIRED.iter().flat_map(|tired| RATHER.iter().map(move |rather| (tired, rather)));
    each.map(|(tired, rather)| format!("- Never {tired}. Rather {rather}.\n")).collect()
}

#[cfg(test)]
mod tests {
    use wackchatter_story::preset::Preset;

    use super::*;

    #[test]
    fn it_is_as_large_as_a_real_one() {
        let preset = Preset::read(preset()).unwrap();
        let size = preset.to_json().len();
        assert!((48_000..56_000).contains(&size), "{size}");
        let largest =
            preset.prompts().map(|(prompt, _)| prompt.get("content").map_or(0, |text| text.to_string().len())).max();
        assert!(largest.is_some_and(|size| (14_000..17_000).contains(&size)), "{largest:?}");
        assert_eq!(preset.prompts().count(), 25);
    }
}
