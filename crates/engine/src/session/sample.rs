//! Made-up sessions, for whatever draws them or tries them out. They are played as a real one is, by a
//! model that has its lines from here.

use std::path::Path;

use serde_json::{Value, json};
use wackchatter_library::Library;
use wackchatter_story::draft::{Change, Draft};
use wackcore::{Block, Message, Role};

use crate::cocreator::{CARD, Desk, Kind, Result};

/// Each of them, by its id. The first is about [`HESTER`], and the last thing in it is some of the card
/// written anew.
pub const LETTERS: &str = "made-up-letters";
/// The same, after some of the card moved into its lorebook.
pub const STREET: &str = "made-up-street";
/// A card nobody has saved yet.
pub const FERRYMAN: &str = "made-up-ferryman";
/// The preset the made-up library comes with.
pub const EVENINGS: &str = "made-up-evenings";

/// Who the first two are about. She is one of those in `sample::village`.
pub const HESTER: &str = "Hester Quill.png";

const MODEL: &str = "anthropic/claude-opus-5.6";

/// What a model does, one thing after another.
enum Does<'a> {
    Thinks(&'a str),
    Says(&'a str),
    Calls(&'a str, Value),
}

use Does::{Calls, Says, Thinks};

fn says(blocks: Vec<Block>) -> Message {
    Message { role: Role::Assistant, content: blocks }
}

/// Says something, and has the model answer it.
fn turn(desk: &mut Desk, said: &str, does: Vec<Does<'_>>) -> Result<()> {
    desk.say(said)?;
    desk.brief()?;
    let mut blocks = Vec::new();
    let mut calls = 0;
    for step in does {
        match step {
            Thinks(text) => blocks.push(Block::Thinking { text: text.into(), signature: None }),
            Says(text) => blocks.push(Block::Text { text: text.into() }),
            Calls(name, input) => {
                calls += 1;
                let id = format!("call-{}-{calls}", desk.entries().len());
                blocks.push(Block::ToolUse { id: id.clone(), name: name.into(), input: input.clone() });
                desk.reply(says(std::mem::take(&mut blocks)), MODEL, None, false)?;
                desk.run(&id, name, &input)?;
            }
        }
    }
    if !blocks.is_empty() {
        desk.reply(says(blocks), MODEL, None, false)?;
    }
    Ok(())
}

fn draft(places: &[(&str, Value)]) -> Draft {
    let mut draft = Draft::default();
    for (place, value) in places {
        draft.make(&Change { place: (*place).into(), before: Value::Null, after: value.clone() });
    }
    draft
}

fn hester() -> Vec<(&'static str, Value)> {
    vec![
        ("name", json!("Hester Quill")),
        (
            "description",
            json!(
                "Hester Quill writes letters for people who can’t, and signs them for people who won’t. She is \
                 fifty-one, with ink to the second knuckle and a shop at the wrong end of Cooper’s Row. She has a kind \
                 word for everybody who comes in, and feels bad about it for days. She keeps a copy of every hand she \
                 has ever borrowed."
            ),
        ),
        ("personality", json!("Warm, patient, observant, easily ashamed.")),
        (
            "scenario",
            json!(
                "A letter-writer’s shop near the harbour, late on a wet Thursday. {{user}} only came in to get out of \
                 the rain."
            ),
        ),
        (
            "first_mes",
            json!(
                "“Oh! Good evening. I’m so sorry, would you mind waiting a moment?” Hester puts her pen down at once. \
                 “I’m almost done, I promise.”"
            ),
        ),
        (
            "greeting/1",
            json!("The shutters are down, but the lamp is lit. “It’s open,” she calls. “It’s always open.”"),
        ),
        ("greeting/2", json!("*A letter waits on the counter with your name on it. The ink is still wet.*")),
        ("greetings", json!(["1", "2"])),
        ("tags", json!(["harbour", "forger", "slow burn"])),
        ("creator_notes", json!("Forges letters nobody asked for.")),
        ("entry/1/name", json!("The harbour office")),
        ("entry/1/keys", json!(["harbour office", "permit"])),
        ("entry/1/text", json!("Opens at seven, and closes when the clerk is tired of people.")),
        ("entries", json!(["1"])),
    ]
}

fn letters(desk: &mut Desk) -> Result<()> {
    turn(
        desk,
        "A forger who writes other people’s letters. Keep the card short.",
        vec![Says("Short it is. I kept her trade, her hands and her shop, and left the harbour to the scenario.")],
    )?;
    turn(
        desk,
        "She’s too nice. Make her less polite, and start the chat in her shop.",
        vec![
            Thinks(
                "They want her sharper. The guilt is what makes her soft, so that line goes first. The greeting \
                 apologises twice, which nobody who forges for a living would do.",
            ),
            Says(
                "She still smiles, but she stops asking. Her description told the reader she feels guilty, so that part \
                 is gone. The opening now starts with the letter already signed.",
            ),
            Calls(
                "edit_field",
                json!({
                    "field": "description",
                    "old_text": "everybody who comes in, and feels bad about it for days.",
                    "new_text": "everybody she is about to deceive."
                }),
            ),
            Calls(
                "edit_field",
                json!({ "field": "personality", "old_text": "easily ashamed", "new_text": "never once sorry" }),
            ),
            Calls(
                "write_field",
                json!({
                    "field": "first_message",
                    "text": "“I’ve signed it for you already. You have a lovely hand.” Hester blows on the ink and turns \
                             the page around, so that {{user}} can read their own name at the bottom. The shop smells of \
                             wax and wet coats. “Now. Shall we decide what it says?”"
                }),
            ),
            Says("Should she know who the letter is really for, or find out together with {{user}}?"),
        ],
    )
}

fn street(desk: &mut Desk) -> Result<()> {
    turn(
        desk,
        "Her street and her rival take up half the description. Can that go somewhere else?",
        vec![
            Says(
                "They only matter when somebody brings them up, so both are lorebook entries now. Her description is back to being about her.",
            ),
            Calls(
                "edit_field",
                json!({
                    "field": "description",
                    "old_text": ", a street of eleven shops that used to make barrels and now mostly makes excuses. Her rival across the road, Septimus Vane, copies better but talks too much",
                    "new_text": ""
                }),
            ),
            Calls(
                "write_entry",
                json!({
                    "entry": "Cooper’s Row",
                    "keys": ["Cooper’s Row", "the Row"],
                    "text": "Eleven shops that used to make barrels and now mostly make excuses. Everybody there owes Hester a letter, or is about to."
                }),
            ),
            Calls(
                "write_entry",
                json!({
                    "entry": "Septimus Vane",
                    "keys": ["Vane", "Septimus"],
                    "text": "The forger across the road. He copies better than Hester and talks too much, and she has a letter in his hand that he never wrote."
                }),
            ),
            Says("I gave Hester something on Vane that wasn’t in your card. Undo that one if it’s too much."),
        ],
    )
}

fn ferryman(desk: &mut Desk) -> Result<()> {
    turn(
        desk,
        "Somebody who rows people across at night and never says where to.",
        vec![
            Says(
                "Then he shouldn’t say it to the reader either. I gave him a name and a voice, and left the far shore out.",
            ),
            Calls("write_field", json!({ "field": "name", "text": "Tobias Rook" })),
            Calls(
                "write_field",
                json!({
                    "field": "description",
                    "text": "Tobias Rook rows people across after the last ferry. He takes no money, and he has never once been asked the way back."
                }),
            ),
            Says("What does he want for it?"),
        ],
    )
}

fn evenings(desk: &mut Desk) -> Result<()> {
    turn(
        desk,
        "The replies are too long, and it keeps deciding what I do.",
        vec![
            Says(
                "Two things caused that. Nothing in the preset said whose turn it is to act, and the replies had no shape to end on.",
            ),
            Calls(
                "add_block",
                json!({ "name": "Whose words are whose", "text": "Write what {{char}} does and says, and leave {{user}} to {{user}}. Stop as soon as they would want to answer." }),
            ),
            Calls("change_setting", json!({ "setting": "temperature", "value": 0.9 })),
            Says("I left the length to that first block. A number would only cut a good reply short."),
        ],
    )
}

/// Adds them to a made-up library that has the village in it.
pub fn write(root: &Path) -> Result<()> {
    let library = Library::open(root).map_err(|why| why.to_string())?;
    let mut rambling = hester();
    rambling[1].1 = json!(
        "Hester Quill writes letters for people who can’t, and signs them for people who won’t. She is fifty-one, with \
         ink to the second knuckle and a shop at the wrong end of Cooper’s Row, a street of eleven shops that used to \
         make barrels and now mostly makes excuses. Her rival across the road, Septimus Vane, copies better but talks \
         too much. She has a kind word for everybody she is about to deceive."
    );
    let preset = library.preset(wackchatter_library::sample::LONG_EVENINGS).map_err(|why| why.to_string())?;
    let preset = preset.as_ref().map(Draft::of_preset).unwrap_or_default();
    type Play = fn(&mut Desk) -> Result<()>;
    let all: [(&str, Kind, Option<&str>, Draft, Play); 4] = [
        (EVENINGS, Kind::Preset, Some(wackchatter_library::sample::LONG_EVENINGS), preset, evenings),
        (FERRYMAN, Kind::Card, None, Draft::default(), ferryman),
        (STREET, Kind::Card, Some(HESTER), draft(&rambling), street),
        (LETTERS, Kind::Card, Some(HESTER), draft(&hester()), letters),
    ];
    for (id, kind, file, draft, play) in all {
        let Some(folder) = library.session(id) else { continue };
        let own = if kind == Kind::Card { CARD.trim() } else { "" };
        let mut desk = Desk::create(&folder.journal(), kind, file, draft, own, Vec::new())?;
        play(&mut desk)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cocreator::Entry;

    #[test]
    fn what_the_made_up_model_does_works() {
        let folder = tempfile::tempdir().unwrap();
        wackchatter_library::sample::write(folder.path(), false).unwrap();
        write(folder.path()).unwrap();
        let library = Library::open(folder.path()).unwrap();
        for id in [LETTERS, STREET, FERRYMAN, EVENINGS] {
            let desk = Desk::open(&library.session(id).unwrap().journal(), Vec::new()).unwrap();
            for entry in desk.entries() {
                let Entry::Answer { text, failed, .. } = entry else { continue };
                assert!(!failed, "{id}: {text}");
            }
            assert!(!desk.marks().is_empty(), "{id}");
        }
    }
}
