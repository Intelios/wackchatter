//! Made-up sessions, for whatever draws them or tries them out. They are played as a real one is, by a
//! model that has its lines from here.

use std::path::Path;

use jiff::Timestamp;
use serde_json::{Value, json};
use wackchatter_library::Library;
use wackchatter_story::chat::{self, Chat, Swipe};
use wackchatter_story::draft::{Change, Draft};
use wackchatter_story::js;
use wackcore::{Block, Message, Role};

use super::side::{Kept, Spoken};
use super::trials::{RAN, Setup, version};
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

const LAMP_KEEPER: &str = "Mira Vale.png";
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
        "Every reply ends on a question. It’s like being interviewed.",
        vec![
            Says(
                "Pacing never said where a reply may end, so I put that in. I also put “What will you do?” among the \
                 worn-out phrases, and took the temperature down a little, as it liked to pile endings on top of each \
                 other.",
            ),
            Calls(
                "edit_block",
                json!({
                    "block": "Pacing",
                    "old_text": "Keep the Pacing rules in mind above all else.",
                    "new_text": "End where the scene has somewhere to go. That can be a look, a sound or a closed door. \
                                 Ask {{user}} a question only when {{char}} wants to know."
                }),
            ),
            Calls(
                "edit_block",
                json!({
                    "block": "Worn-out Phrases",
                    "old_text": "- Never a silence that hangs heavy. Rather what the person does with the cup in front of them.",
                    "new_text": "- Never “What will you do?” or anything like it. Rather an end that leaves room for an answer.\n\
                                 - Never a silence that hangs heavy. Rather what the person does with the cup in front of them."
                }),
            ),
            Calls("change_setting", json!({ "setting": "temperature", "value": "0.9" })),
            Calls(
                "propose_test",
                json!({
                    "message": "I sit down across from her and say nothing.",
                    "restart": false,
                    "why": "With nothing to answer, it should let the silence stand.",
                }),
            ),
            Says("I’ve left a test for you beside it. A flat line like that one is where it used to ask back."),
        ],
    )
}

/// What was tried on the bench: a flat line, answered by the preset as it was and as it is.
fn bench(library: &Library, desk: &Desk) -> Result<String> {
    let card = library.character(LAMP_KEEPER).map_err(|why| why.to_string())?;
    let card = card.ok_or("The made-up library has no lamp keeper.")?.card;
    let (first, later) = ("2026-10-05T19:20:00.000Z", "2026-10-05T19:21:00.000Z");
    let mut chat = Chat::start(LAMP_KEEPER, &card, None, "off", (1_791_228_000_000, first));
    let yours = Swipe::new("I put the lamp down. Nothing else.", later);
    chat.messages.push(chat::Message::new("bench-1", "Sam", true, yours));
    let take = |text: &str, with: &Draft| {
        let mut take = Swipe::new(text, later);
        take.set_extra(RAN, version(with));
        take
    };
    let before = "Mira looks at the lamp, then at you, and the wind leans on the glass as if it wanted to be told as \
                  well.\n\n\"You carried that up a hundred and twelve steps to put it on my table.\" She does not touch \
                  it. \"So what will you do now? Go back down? Or tell me what you are really here for?\"";
    let with = "Mira looks at the lamp, then at you. The wind leans on the glass.\n\nShe moves the second mug an inch \
                towards your side of the table, and goes back to her sum.";
    let mut reply = chat::Message::new("bench-2", card.name(), false, take(before, desk.base()));
    reply.push(take(with, desk.draft()));
    chat.messages.push(reply);
    let setup = Setup { card: Some(LAMP_KEEPER.into()), ..Setup::default() };
    let chat = js::parse(&chat.to_json()).map_err(|why| why.to_string())?;
    Ok(js::stringify(&json!({ "at": 0, "dealt": [], "tests": [{ "setup": setup, "global": {}, "chat": chat }] })))
}

/// What somebody asked beside the first of them.
fn aside(desk: &Desk) -> Kept {
    let said = [
        (true, "The rival across the road needs a better name. Three ideas?"),
        (
            false,
            "Something that sounds like it was chosen by his mother, and has been lived up to since:\n\n\
             - **Septimus Vane** is neat, vain, and says what he is.\n\
             - **Aurelio Finch** copies well and sings about it.\n\
             - **Corwin Lathe** is the driest of them, and would never raise his voice.\n\nI’d take Lathe. Next to \
             Quill it sounds like the other half of a trade.",
        ),
        (true, "Lathe. Give me one line about him for the scenario"),
        (
            false,
            "It says that he is better at half of it, which is what would bother her:\n\n```text\nAcross the road, \
             Corwin Lathe copies a hand so well that its owner pays him to stop. He has never once got a letter’s \
             feelings right, and Hester has told him so in writing.\n```\n\nIt fits after the sentence about Cooper’s \
             Row.",
        ),
    ];
    let said = said.map(|(yours, text)| Spoken {
        yours,
        text: text.into(),
        model: (!yours).then(|| "Claude Opus 5.6".into()),
        cut: false,
    });
    let background = crate::cocreator::side::background(desk, &[]);
    Kept { taken: Timestamp::now(), from: desk.entries().len(), background, said: said.into() }
}

/// What somebody set for all of them.
fn workshop(root: &Path, library: &Library) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let path = root.join("settings.json");
    let mut settings: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    settings["coCreator"] = json!({
        "quickCommands": [
            { "id": "a", "name": "Shorter", "text": "Make it shorter, and keep what is specific." },
            { "id": "b", "name": "Read it through", "text": "Read the whole card once more and fix what doesn’t fit together." },
            { "id": "c", "name": "Clichés", "text": "Find three clichés on the card and take them out." }
        ],
        "exampleSets": [
            { "id": "a", "name": "Quiet ones", "cards": [LAMP_KEEPER, "Fenna Moor.png"], "fields": { "tags": false } },
            { "id": "b", "name": "Good first messages", "cards": [LAMP_KEEPER, HESTER], "fields": { "first_mes": true } }
        ]
    });
    std::fs::write(&path, serde_json::to_string_pretty(&settings)?)?;
    let preset = json!({
        "temperature": 0.9,
        "prompts": [{ "identifier": "main", "name": "Main Prompt", "role": "system", "content": "Write as somebody who is up late." }]
    });
    library.add_reference_preset("Night Owl", &preset.to_string())?;
    Ok(())
}

/// Adds them to a made-up library that has the village in it.
pub fn write(root: &Path) -> Result<()> {
    let library = Library::open(root).map_err(|why| why.to_string())?;
    workshop(root, &library).map_err(|why| why.to_string())?;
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
        if id == LETTERS {
            let learns = json!({ "cards": [LAMP_KEEPER, "Fenna Moor.png"], "fields": { "tags": false } });
            desk.set("examples", learns)?;
            let side = serde_json::to_string(&aside(&desk)).map_err(|why| why.to_string())?;
            folder.write(&folder.side(), &side).map_err(|why| why.to_string())?;
        }
        if kind == Kind::Preset {
            desk.set("examples", json!({ "kept": ["Night Owl"] }))?;
            let bench = bench(&library, &desk)?;
            folder.write(&folder.tests(), &bench).map_err(|why| why.to_string())?;
        }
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
