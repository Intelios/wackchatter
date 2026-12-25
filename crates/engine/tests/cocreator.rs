//! Whole sessions with a Co-Creator, played from a script, and what they would cost.
//!
//! A session has to stay cheap however long it gets: each request is the last one with something
//! added to its end, so Claude reads nearly all of it from its cache. Here the requests go to a
//! stand-in for that cache, which follows the rules Anthropic gives for it. What every turn came to
//! is printed by `cargo test -p wackchatter-engine --test cocreator -- --nocapture`.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use wackchatter_engine::cocreator::{CARD, Desk, Ending, Entry, Kind, Reference, Writer, run};
use wackchatter_engine::model::{Model, Outgoing};
use wackchatter_library::{Connection, sample};
use wackchatter_story::card::Card;
use wackchatter_story::draft::Draft;
use wackchatter_story::preset::{Effort, Preset};
use wackchatter_story::random::Random;
use wackcore::catalog::Listing;
use wackcore::providers::testing::{ScriptedProvider, Step};
use wackcore::{Block, Message, Response, Role, StopReason};

/// Claude's cache, near enough: a token is four characters, the least it keeps is 512 of them, and
/// it looks for something it has read before in the last twenty pieces ahead of each mark.
#[derive(Default)]
struct Cache {
    kept: HashSet<u64>,
    last: Vec<u64>,
}

#[derive(Clone, Copy, Default)]
struct Cost {
    requests: usize,
    sent: usize,
    read: usize,
}

impl Cost {
    fn share(self) -> f64 {
        100.0 * self.read as f64 / self.sent.max(1) as f64
    }

    fn add(&mut self, other: Self) {
        self.requests += other.requests;
        self.sent += other.sent;
        self.read += other.read;
    }
}

impl Cache {
    /// Sends a request, and says whether it was the one before with something more at its end.
    fn send(&mut self, body: &Value) -> (Cost, bool) {
        let (mut size, mut sum) = (0, DefaultHasher::new());
        let mut ends: Vec<(u64, usize, bool)> = Vec::new();
        for (piece, marked) in pieces(body) {
            piece.hash(&mut sum);
            size += piece.len();
            ends.push((sum.finish(), size / 4, marked));
        }
        let marks: Vec<usize> = (0..ends.len()).filter(|at| ends[*at].2).collect();
        assert!((1..=4).contains(&marks.len()), "{} marks", marks.len());
        let known = |mark: &usize| (mark.saturating_sub(20)..=*mark).rev().find(|at| self.kept.contains(&ends[*at].0));
        let read = marks.iter().filter_map(known).map(|at| ends[at].1).max().unwrap_or(0);
        self.kept.extend(marks.iter().map(|at| ends[*at]).filter(|(_, size, _)| *size >= 512).map(|(sum, ..)| sum));
        let sums: Vec<u64> = ends.iter().map(|(sum, ..)| *sum).collect();
        let grew = sums.starts_with(&self.last);
        // Nothing is ever paid for in full twice.
        assert!(!grew || self.last.is_empty() || read == ends[self.last.len() - 1].1);
        self.last = sums;
        (Cost { requests: 1, sent: size / 4, read }, grew)
    }
}

/// A request in the order Claude reads it, and which pieces of it carry a mark.
fn pieces(body: &Value) -> Vec<(String, bool)> {
    let mut pieces = Vec::new();
    let mut add = |before: &str, piece: &Value| {
        let mut piece = piece.clone();
        let mark = piece.as_object_mut().and_then(|piece| piece.shift_remove("cache_control"));
        pieces.push((format!("{before}{piece}"), mark.is_some()));
    };
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    list(&body["tools"]).iter().for_each(|tool| add("", tool));
    for message in list(&body["messages"]) {
        let role = message["role"].as_str().unwrap();
        match &message["content"] {
            Value::Null => {}
            Value::Array(parts) => parts.iter().for_each(|part| add(role, part)),
            // The same thing written shorter.
            text => add(role, &json!({ "type": "text", "text": text })),
        }
        list(&message["tool_calls"]).iter().for_each(|call| add(role, call));
    }
    pieces
}

/// One turn: what the person does to the draft and says, and what the model does about it.
#[derive(Default)]
struct Turn {
    first: Option<fn(&mut Desk)>,
    says: &'static str,
    /// The calls of each reply, and at the end its words.
    calls: Vec<Vec<(&'static str, Value)>>,
}

fn turn(says: &'static str, calls: Vec<Vec<(&'static str, Value)>>) -> Turn {
    Turn { first: None, says, calls }
}

fn after(first: fn(&mut Desk), turn: Turn) -> Turn {
    Turn { first: Some(first), ..turn }
}

/// Plays a session and says what each turn came to. The provider never says what was used, so
/// that the app has to go by its own estimate.
async fn play(name: &str, desk: Desk, model: &Model, turns: Vec<Turn>) -> (Desk, Vec<f64>, Cost) {
    let desk = Mutex::new(desk);
    let mut cache = Cache::default();
    let (mut shares, mut total) = (Vec::new(), Cost::default());
    println!("\n{name}\nturn  requests  tokens sent  from cache  least  edits  failed  tokens an edit");
    for (number, turn) in turns.into_iter().enumerate() {
        let before = desk.lock().unwrap().entries().len();
        if let Some(first) = turn.first {
            first(&mut desk.lock().unwrap());
        }
        desk.lock().unwrap().say(turn.says).unwrap();
        let mut steps: Vec<Step> = Vec::new();
        for (reply, calls) in turn.calls.into_iter().enumerate() {
            let blocks = calls.into_iter().enumerate().map(|(at, (tool, input))| Block::ToolUse {
                id: format!("{number}-{reply}-{at}"),
                name: tool.into(),
                input,
            });
            let words = Block::Text { text: "Working on that now.".into() };
            steps.push(answer(std::iter::once(words).chain(blocks).collect(), StopReason::ToolUse));
        }
        let words = Block::Text { text: prose(900 + number as u64, 5) };
        steps.push(answer(vec![words], StopReason::EndTurn));

        // A summary takes a request of its own, so there is one ready in case.
        let provider = Folds::new(steps);
        let writer = Writer { model, provider: &provider, effort: Effort::High, sampling: None };
        let ending = run(&desk, &writer, &CancellationToken::new(), &|_| {}).await;
        assert_eq!(ending, Ok(Ending::Done));

        let mut cost = Cost::default();
        let mut least: f64 = 100.0;
        for (request, extras) in provider.script.requests().into_iter().zip(provider.script.extras()) {
            let body = model.body(&Outgoing { request, extras: extras.unwrap() });
            let (one, grew) = cache.send(&body);
            cost.add(one);
            let begins_again = total.requests == 0 && cost.requests == 1 || provider.folded() && !grew;
            assert!(grew || begins_again, "turn {}: a request isn't the one before it and more", number + 1);
            if !begins_again {
                shares.push(one.share());
                least = least.min(one.share());
            }
        }
        total.add(cost);
        let desk = desk.lock().unwrap();
        let (edits, failed, tokens) = edits(&desk.entries()[before..]);
        println!(
            "{:>4}  {:>8}  {:>11}  {:>9.0}%  {least:>4.0}%  {edits:>5}  {failed:>6}  {:>14}{}",
            number + 1,
            cost.requests,
            cost.sent,
            cost.share(),
            tokens.checked_div(edits).map_or("-".into(), |each| each.to_string()),
            if provider.folded() { "   summarised" } else { "" },
        );
    }
    println!("all   {:>8}  {:>11}  {:>9.0}%", total.requests, total.sent, total.share());
    (desk.into_inner().unwrap(), shares, total)
}

/// A script that has a summary ready whenever one is asked for.
struct Folds {
    script: ScriptedProvider,
    folds: Mutex<usize>,
}

impl Folds {
    fn new(steps: Vec<Step>) -> Self {
        Self { script: ScriptedProvider::new(steps), folds: Mutex::new(0) }
    }

    fn folded(&self) -> bool {
        *self.folds.lock().unwrap() > 0
    }
}

#[async_trait::async_trait]
impl wackcore::Provider for Folds {
    async fn stream(
        &self,
        request: &wackcore::Request,
        deltas: wackcore::providers::DeltaSink<'_>,
    ) -> Result<Response, wackcore::LlmError> {
        self.script.stream(request, deltas).await
    }

    async fn answer(
        &self,
        request: &wackcore::Request,
        extras: &wackcore::Extras,
        arrivals: &dyn wackcore::providers::Arrivals,
    ) -> Result<wackcore::Answer, wackcore::LlmError> {
        if request.tools.is_empty() {
            *self.folds.lock().unwrap() += 1;
            let words = Block::Text { text: prose(77, 40) };
            return Ok(Response {
                message: Message { role: Role::Assistant, content: vec![words] },
                stop: StopReason::EndTurn,
                usage: None,
            }
            .into());
        }
        self.script.answer(request, extras, arrivals).await
    }
}

fn answer(content: Vec<Block>, stop: StopReason) -> Step {
    Step::Reply(Response { message: Message { role: Role::Assistant, content }, stop, usage: None })
}

/// How many edits were made, how many calls failed, and what the model wrote to make them. No
/// failed call may be the last word on what it was about.
fn edits(entries: &[Entry]) -> (usize, usize, usize) {
    let (mut made, mut failed, mut size) = (0, 0, 0);
    let mut open = Vec::new();
    for entry in entries {
        match entry {
            Entry::Reply { message, .. } => {
                open.extend(
                    message.tool_uses().map(|(id, tool, input)| (id.to_owned(), tool.to_owned(), input.clone())),
                );
            }
            Entry::Answer { call, failed: wrong, edit, text, .. } => {
                let at = open.iter().position(|(id, ..)| id == call).unwrap();
                let (_, tool, input) = open.remove(at);
                if edit.is_some() && tool.starts_with("edit_") {
                    size += input.to_string().len() / 4;
                }
                made += usize::from(edit.is_some());
                failed += usize::from(*wrong);
                let later = entries.iter().rev().find_map(|entry| match entry {
                    Entry::Answer { failed, .. } => Some(!failed),
                    _ => None,
                });
                assert!(!*wrong || later == Some(true), "left failed: {text}");
            }
            _ => {}
        }
    }
    (made, failed, size)
}

/// Made-up sentences, different ones for each seed and always the same for one.
fn prose(seed: u64, sentences: usize) -> String {
    const WHO: [&str; 12] = [
        "The keeper",
        "Her brother",
        "A gull",
        "The ferry",
        "Nobody",
        "The lamp",
        "Old Marrow",
        "The tide",
        "A stranger",
        "The bell",
        "Every evening the wind",
        "The narrator",
    ];
    const DOES: [&str; 12] = [
        "watches",
        "forgets",
        "carries",
        "mends",
        "remembers",
        "circles",
        "answers",
        "avoids",
        "counts",
        "borrows",
        "describes",
        "waits for",
    ];
    const WHAT: [&str; 12] = [
        "the narrow stairs",
        "a cold kettle",
        "the last letter",
        "the harbour wall",
        "an unlit window",
        "the wrong key",
        "two wet coats",
        "a patient silence",
        "the ledger",
        "someone else's boots",
        "the smell of oil",
        "a half-finished sentence",
    ];
    const HOW: [&str; 12] = [
        "without a word",
        "until morning",
        "as if it were owed",
        "twice a week",
        "in the rain",
        "with both hands",
        "and says nothing of it",
        "long after midnight",
        "for no good reason",
        "the way her father did",
        "before anyone asks",
        "and is late for it",
    ];
    let mut random = Random::seeded(seed);
    let mut pick = |from: [&'static str; 12]| from[random.index(12).unwrap()];
    let sentences: Vec<String> =
        (0..sentences).map(|_| format!("{} {} {} {}.", pick(WHO), pick(DOES), pick(WHAT), pick(HOW))).collect();
    sentences.chunks(5).map(|chunk| chunk.join(" ")).collect::<Vec<_>>().join("\n\n")
}

/// `text` with a sentence put in the middle of it, for a script to find again.
fn with(text: &str, sentence: &str) -> String {
    let middle = text[text.len() / 2..].find("\n\n").map_or(text.len(), |at| text.len() / 2 + at);
    format!("{} {sentence}{}", &text[..middle], &text[middle..])
}

fn model(listing: Option<Listing>) -> Model {
    let connection =
        json!({ "id": "c", "name": "Test", "provider": "openrouter", "baseUrl": "https://openrouter.ai/api/v1" });
    let connection = Connection::read(&connection).unwrap();
    match listing {
        None => Model::new(&connection, None, "anthropic/claude-opus-5.6").unwrap(),
        known => Model::known(&connection, None, "anthropic/claude-opus-5.6", known).unwrap(),
    }
}

fn example(name: &str, seed: u64) -> Reference {
    let card = json!({ "spec": "chara_card_v2", "data": {
        "name": name, "description": prose(seed, 45), "personality": prose(seed + 1, 4),
        "scenario": prose(seed + 2, 5), "first_mes": prose(seed + 3, 16), "tags": ["sea", "slow burn"],
    }});
    Reference { name: name.into(), draft: Draft::of_card(&Card::read(card).unwrap()) }
}

fn hand(desk: &mut Desk, place: &str, value: impl Into<Value>) {
    let change = desk.draft().changing(place, value);
    desk.change(place, change.into_iter().collect()).unwrap().unwrap();
}

/// The id of the block with this name.
fn block(desk: &Desk, name: &str) -> String {
    let draft = desk.draft();
    let ids = draft.list("prompts");
    ids.into_iter().find(|id| draft.text(&format!("prompt/{id}/name")) == name).unwrap().to_owned()
}

/// A character from nothing to its creator's notes, with the person changing their mind.
fn a_card() -> Vec<Turn> {
    let edit =
        |field: &str, old: &str, new: &str| ("edit_field", json!({ "field": field, "old_text": old, "new_text": new }));
    let write = |field: &str, text: String| ("write_field", json!({ "field": field, "text": text }));
    vec![
        turn("I want somebody who keeps a lighthouse nobody needs any more. Have a look at the examples.", vec![]),
        turn(
            "1. Wren. 2. Thirty-four. 3. She stayed because leaving would mean her father was wrong. 4. Dry, patient, never sentimental. Write the profile.",
            vec![vec![
                write("name", "Wren".into()),
                write(
                    "description",
                    with(
                        &with(&prose(1, 34), "She is thirty-four and has never been seen asleep."),
                        "There is always a kettle on.",
                    ),
                ),
                write("personality", "Dry, patient, exact. Kind in deeds and never in words.".into()),
                write("scenario", prose(3, 4)),
            ]],
        ),
        turn(
            "Good, but she's older than that, forty-one. And no kettle, everybody has a kettle.",
            vec![vec![
                edit("description", "She is thirty-four and has", "She is forty-one and has"),
                edit("description", "There is always a kettle on.", "The stove is never lit."),
            ]],
        ),
        after(
            |desk| {
                let text = desk
                    .draft()
                    .text("description")
                    .replace("The stove is never lit.", "The stove is lit for guests only.");
                hand(desk, "description", text);
            },
            turn(
                "I changed the bit about the stove myself. Write the first message.",
                vec![vec![write(
                    "first_message",
                    with(
                        &prose(4, 18),
                        "“You’re late,” she says, to nobody in particular. The keeper doesn’t look up.",
                    ),
                )]],
            ),
        ),
        turn(
            "“To nobody in particular” is a cliché, let her say it to the lamp.",
            vec![
                vec![edit(
                    "first_message",
                    "\"You're late,\" she tells nobody in particular.",
                    "“You’re late,” she tells the lamp.",
                )],
                vec![edit("first_message", "she says, to nobody in particular.", "she tells the lamp.")],
            ],
        ),
        after(
            |desk| {
                let last = desk.edits().last().unwrap().id;
                desk.undo(last).unwrap();
            },
            turn(
                "No, that was better before. But she should be sitting down.",
                vec![vec![edit(
                    "first_message",
                    "to nobody in particular.",
                    "to nobody in particular, without getting up.",
                )]],
            ),
        ),
        turn(
            "Two more ways in: a storm, and the day the ferry stops coming.",
            vec![vec![write("alternate_greeting", prose(5, 14)), write("alternate_greeting", prose(6, 15))]],
        ),
        turn(
            "The ferry one first. And tags.",
            vec![vec![
                ("move_greeting", json!({ "number": 2, "to": 1 })),
                write("tags", "lighthouse, slow burn, sea, melancholy".into()),
            ]],
        ),
        turn(
            "I think she's called Merrin.",
            vec![vec![
                write("name", "Merrin".into()),
                (
                    "edit_field",
                    json!({ "field": "description", "old_text": "The keeper", "new_text": "Merrin", "everywhere": true }),
                ),
                (
                    "edit_field",
                    json!({ "field": "first_message", "old_text": "The keeper", "new_text": "Merrin", "everywhere": true }),
                ),
            ]],
        ),
        turn(
            "Now the creator's notes, short. Then tell me what's still missing.",
            vec![vec![write("creator_notes", prose(7, 5))]],
        ),
    ]
}

#[tokio::test]
async fn ten_turns_on_a_card() {
    let folder = tempfile::tempdir().unwrap();
    let examples = vec![example("Marrow", 40), example("The Ferryman", 50)];
    let desk =
        Desk::create(&folder.path().join("a.jsonl"), Kind::Card, None, Draft::default(), CARD, examples).unwrap();
    let (desk, shares, total) = play("A character card", desk, &model(None), a_card()).await;
    good(&shares, total);
    let draft = desk.draft();
    assert!(
        draft.text("description").contains("She is forty-one")
            && draft.text("description").contains("lit for guests only")
    );
    assert!(draft.text("first_mes").contains("she says, to nobody in particular, without getting up."));
    assert_eq!((draft.text("name"), draft.list("greetings").len(), draft.list("tags").len()), ("Merrin", 2, 4));
}

fn good(shares: &[f64], total: Cost) {
    let least = shares.iter().copied().fold(100.0, f64::min);
    assert!(least >= 85.0, "a request read only {least:.0}% from cache");
    assert!(total.share() >= 85.0);
}

fn a_preset() -> Draft {
    Draft::of_preset(&Preset::read(sample::preset()).unwrap())
}

fn on_a_preset() -> Vec<Turn> {
    let edit =
        |block: &str, old: &str, new: &str| ("edit_block", json!({ "block": block, "old_text": old, "new_text": new }));
    vec![
        turn("What do you make of it?", vec![]),
        turn(
            "Fix the sentence with two always in it.",
            vec![vec![edit("Main Prompt", "in a way that is always vivid", "vividly")]],
        ),
        turn(
            "The style block goes on and on. Start with the sentence about the rules, and the same one in Pacing.",
            vec![vec![
                edit("Style", "Keep the Style rules in mind above all else.", "These rules go first."),
                edit("Pacing", "Keep the Pacing rules in mind above all else.", "Take your time."),
            ]],
        ),
        after(
            |desk| {
                hand(desk, &format!("prompt/{}/on", block(desk, "Senses")), false);
                hand(desk, "temperature", 0.8);
            },
            turn(
                "I switched Senses off and turned the temperature down. Fold Slow Burn into Pacing and take it out.",
                vec![vec![
                    edit(
                        "Pacing",
                        "Take your time.",
                        "Take your time. Nothing is confessed before it has been avoided twice.",
                    ),
                    ("remove_block", json!({ "block": "Slow Burn" })),
                ]],
            ),
        ),
        turn(
            "Dialogue: people shouldn't explain themselves.",
            vec![
                vec![
                    edit("Dialog rules", "x", "y"),
                    edit(
                        "Dialogue",
                        "Always keep the dialogue rules in mind above everything.",
                        "Nobody explains themselves.",
                    ),
                ],
                vec![edit(
                    "Dialogue",
                    "Keep the Dialogue rules in mind above all else.",
                    "Nobody explains themselves.",
                )],
            ],
        ),
        after(
            |desk| {
                let last = desk.edits().last().unwrap().id;
                desk.undo(last).unwrap();
            },
            turn(
                "I took that back, it was fine. Put it at the end of the block instead, as a sentence of its own.",
                vec![vec![edit(
                    "Dialogue",
                    "Keep the Dialogue rules in mind above all else.",
                    "Keep the Dialogue rules in mind above all else. Nobody explains themselves.",
                )]],
            ),
        ),
        turn(
            "Add a short block that keeps replies from ending on a question, right after Length, and put it into the chat.",
            vec![vec![
                (
                    "add_block",
                    json!({ "name": "Endings", "text": "End on something that happens. Never on a question.", "after": "Length", "depth": 1 }),
                ),
                ("move_block", json!({ "block": "Format", "after": "Endings" })),
            ]],
        ),
        turn(
            "How does Nova do its dialogue?",
            vec![
                vec![("read_reference", json!({ "preset": "Nova" }))],
                vec![("read_reference", json!({ "preset": "Nova", "block": "Dialogue" }))],
            ],
        ),
        turn(
            "Do ours like that. And let it think harder, then give me something to try it on.",
            vec![vec![
                ("write_block", json!({ "block": "Worn-out Phrases", "text": prose(60, 20) })),
                ("change_setting", json!({ "setting": "reasoning_effort", "value": "high" })),
                (
                    "propose_test",
                    json!({ "message": "I sit down next to her and say nothing.", "restart": true, "why": "Whether it ends on something that happens." }),
                ),
            ]],
        ),
        turn(
            "Good. Write down for people what Pacing is for, and call the narrator the storyteller in Style.",
            vec![vec![
                (
                    "add_block",
                    json!({ "name": "About Pacing", "role": "documentation", "text": "Pacing holds back what a scene is about." }),
                ),
                (
                    "edit_block",
                    json!({ "block": "Style", "old_text": "The narrator", "new_text": "The storyteller", "everywhere": true }),
                ),
            ]],
        ),
    ]
}

#[tokio::test]
async fn ten_turns_on_a_preset() {
    let folder = tempfile::tempdir().unwrap();
    let nova = Reference { name: "Nova".into(), draft: a_preset() };
    let desk = Desk::create(&folder.path().join("a.jsonl"), Kind::Preset, None, a_preset(), "", vec![nova]).unwrap();
    let (desk, shares, total) = play("A preset of 50,000 letters", desk, &model(None), on_a_preset()).await;
    good(&shares, total);
    let draft = desk.draft();
    let text = |name: &str| draft.text(&format!("prompt/{}/content", block(&desk, name)));
    assert!(text("Main Prompt").contains("next reply vividly."));
    assert!(text("Style").contains("The storyteller") && !text("Style").contains("The narrator"));
    assert_eq!(draft.get(&format!("prompt/{}/on", block(&desk, "Senses"))), &json!(false));
    assert!(!draft.list("prompts").iter().any(|id| draft.text(&format!("prompt/{id}/name")) == "Slow Burn"));
}

/// The same work on a model that can't hold all of it.
#[tokio::test]
async fn a_session_too_long_for_its_model() {
    let folder = tempfile::tempdir().unwrap();
    let examples = vec![example("Marrow", 40), example("The Ferryman", 50)];
    let desk =
        Desk::create(&folder.path().join("a.jsonl"), Kind::Card, None, Draft::default(), CARD, examples).unwrap();
    let small = Listing { context: Some(10_000), ..Listing::default() };
    let (desk, ..) = play("A card, on a model that holds 10,000 tokens", desk, &model(Some(small)), a_card()).await;
    let folds = desk.entries().iter().filter(|entry| matches!(entry, Entry::Opening { summary: Some(_), .. })).count();
    assert!((1..=3).contains(&folds), "{folds}");
    assert!(desk.draft().text("first_mes").contains("she says, to nobody in particular, without getting up."));
}
