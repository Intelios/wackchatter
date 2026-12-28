//! Ten turns with a real model, and what of each request came from the provider's cache. The
//! person's part is written beforehand, and everything in it is made up.
//!
//!     cargo run -p wackchatter-engine --example live -- <what> --library <folder> --model <id>
//!         [--connection <name>] [--effort <level>] [--samplers <json>] [--session <file>] [--quiet]
//!
//! `what` is `card` for a Co-Creator's work on a card that starts empty, `preset` for its work on a
//! large preset, `greetings` for a few questions about a card with three of them, or `chat` for a chat
//! that is long already.
//!
//! Of the library it uses the connection and its key. `--copy <folder>` first makes it, out of
//! 3.x's. A Co-Creator's session is left in the file, to be read.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use wackchatter_engine::cast::{Cast, Shelf, Wanted};
use wackchatter_engine::cocreator::{CARD, Desk, Entry, Event, Kind, Writer, run, sum_up};
use wackchatter_engine::model::{Model, Own};
use wackchatter_library::{Library, copy, sample};
use wackchatter_story::card::Card;
use wackchatter_story::chat::{Chat, Message, Swipe};
use wackchatter_story::draft::Draft;
use wackchatter_story::preset::{Effort, Preset};
use wackchatter_story::tokens::{Counter, Encoding};
use wackcore::{Delta, Details, answer_with_retry};

type Turn = (Option<fn(&mut Desk)>, &'static str);

const CARD_TURNS: [Turn; 10] = [
    (
        None,
        "I'd like somebody who keeps a lighthouse nobody needs any more. Ask me what you need to know, five questions at most.",
    ),
    (
        None,
        "She's called Wren, she's thirty-four, and she stays because leaving would prove her father right about her. Dry, patient, never sentimental. Nobody comes by, apart from the post boat twice a week. Decide the rest yourself. Write the description, the personality and the scenario now.",
    ),
    (None, "Make her forty-one. And take out one thing in the description that is a cliché."),
    (
        Some(|desk| hand(desk, "description", |text| format!("{text} She counts the stairs out loud.").into())),
        "I added a sentence at the end of the description. Work it into the personality too, briefly. Then write the first message.",
    ),
    (None, "In the first message she should be sitting down when it starts. Change only what you need to for that."),
    (Some(undo), "I took your last edit back. Leave the beginning, and make the last paragraph shorter instead."),
    (None, "Two more ways in, please: one in a storm, and one on the day the post boat stops coming."),
    (None, "The post boat one goes first. And add some tags."),
    (None, "She's called Merrin now, everywhere."),
    (None, "Write short creator's notes. Then read the whole card once more and fix what doesn't fit together."),
];

const PRESET_TURNS: [Turn; 10] = [
    (None, "What do you make of this preset? Three sentences, please."),
    (None, "Main Prompt has a sentence with “always” in it twice. Fix that one sentence."),
    (None, "Style and Pacing both begin with two sentences about what they are. Take those out of both."),
    (
        Some(|desk| {
            let senses = block(desk, "Senses");
            hand(desk, &format!("prompt/{senses}/on"), |_| false.into());
            hand(desk, "temperature", |_| 0.8.into());
        }),
        "I switched Senses off and turned the temperature down. Take the two best sentences of Slow Burn over into Pacing, then remove Slow Burn.",
    ),
    (None, "In Worn-out Phrases, take out every line about a jaw."),
    (
        Some(undo),
        "I took your last edit back, whatever it was. Leave it like that. Which rules in Dialogue contradict each other?",
    ),
    (
        None,
        "Add a short block that keeps replies from ending on a question. It goes into the chat, one message from the end.",
    ),
    (
        None,
        "Put Format right behind it in the list. Make Length a note for people instead of the model, and call it “How long”.",
    ),
    (None, "Style should say “the storyteller” wherever it says “the narrator”."),
    (None, "Have it think harder, and give me something to try all of this on."),
];

/// Greeting 1 is in the kitchen, 2 on the stairs and 3 at the landing stage. Whoever counts them another way is
/// found out.
const GREETING_TURNS: [Turn; 4] = [
    (None, "Which of the greetings is set on the stairs, and which at the landing stage? Only say their numbers."),
    (
        None,
        "One greeting begins with rain and one with fog. Take the weather out of both, and tell me which you changed.",
    ),
    (None, "Shorten greeting 2 to one sentence."),
    (None, "Note what we changed today in the card's updates, and call it 1.1."),
];

fn three_greetings() -> Draft {
    let card = json!({ "spec": "chara_card_v2", "spec_version": "2.0", "data": {
        "name": "Wren",
        "description": "Wren keeps a lighthouse nobody needs any more. She is forty-one, dry and patient.",
        "first_mes": "The kettle is on, and Wren has her boots under the kitchen table. “You're early,” she says.",
        "alternate_greetings": [
            "Rain runs down the inside of the wall. Wren sits halfway up the stairs with a bucket. “Mind the fourth step. It lies.”",
            "Fog, all the way down to the water. Wren stands at the landing stage with a rope. “That isn't the post boat.”",
        ],
    }});
    Draft::of_card(&Card::read(card).unwrap())
}

const CHAT_TURNS: [&str; 10] = [
    "I hang my coat on the nail by the door and don't sit down. \"How long has it been like this?\"",
    "\"You could have written.\" I look at the lamp, not at her.",
    "I put the bread on the table. It's still warm. \"Eat first. Then tell me.\"",
    "\"And the boat? Who has it now?\"",
    "I open the logbook at the last page that has anything on it, and read it twice.",
    "\"This isn't your hand.\"",
    "I go to the window. There is a light out there where there shouldn't be one.",
    "\"Do you see that? No. Left of the rock.\"",
    "I take the oilskin back off the nail. \"Then we had better go down.\"",
    "On the stairs I count under my breath, and lose count at forty.",
];

fn hand(desk: &mut Desk, place: &str, change: impl Fn(&str) -> Value) {
    let new = change(desk.draft().text(place));
    let change = desk.draft().changing(place, new);
    desk.change(place, change.into_iter().collect()).unwrap();
}

fn undo(desk: &mut Desk) {
    if let Some(last) = desk.edits().last().map(|edit| edit.id) {
        desk.undo(last).unwrap();
    }
}

fn block(desk: &Desk, name: &str) -> String {
    let draft = desk.draft();
    let ids = draft.list("prompts");
    ids.into_iter().find(|id| draft.text(&format!("prompt/{id}/name")) == name).unwrap().to_owned()
}

struct Arguments(Vec<String>);

impl Arguments {
    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|argument| argument == name)
    }

    fn after(&self, name: &str) -> Option<&str> {
        let at = self.0.iter().position(|argument| argument == name)?;
        self.0.get(at + 1).map(String::as_str)
    }
}

/// What all of it came to.
#[derive(Default)]
struct Bill {
    sent: u64,
    read: u64,
    cost: f64,
}

impl Bill {
    fn add(&mut self, details: &Details) {
        let used = details.usage.unwrap_or_default();
        let all = used.context_tokens();
        self.sent += all;
        self.read += used.cache_read;
        self.cost += details.cost.unwrap_or_default();
        let known = if details.cache_reported { "" } else { ", or nobody said" };
        println!("   {all:>6} in, {}{known}, {:>5} out", share(used.cache_read, all), used.output);
    }
}

fn share(read: u64, all: u64) -> String {
    format!("{:>3.0}% of it from cache", 100.0 * read as f64 / all.max(1) as f64)
}

#[tokio::main]
async fn main() {
    let arguments = Arguments(std::env::args().skip(1).collect());
    let folder = PathBuf::from(arguments.after("--library").expect("say which library with --library"));
    if let Some(from) = arguments.after("--copy") {
        copy(&PathBuf::from(from), &folder, |_| {}).unwrap();
    }
    let library = Library::open(&folder).unwrap();
    let id = arguments.after("--model").expect("say which model with --model");
    let name = arguments.after("--connection").unwrap_or("For Agents to Use");
    let connections = library.settings().unwrap().connections();
    let connection = connections.iter().find(|each| each.name == name).expect("there is no connection of that name");
    let model = Model::new(connection, library.key(&connection.id).unwrap().as_ref(), id).unwrap();
    let effort = arguments.after("--effort").map(|word| Effort::read(word).expect("no such level"));
    println!("{id} through {name}, which holds {:?} tokens.", model.context());

    let bill = match &*arguments.0[0] {
        what @ ("card" | "preset" | "greetings") => cocreate(&model, effort, what, &arguments).await,
        "chat" => {
            let own = arguments.after("--effort").and_then(Own::read);
            chat(&model.with_effort(own), &arguments).await
        }
        other => panic!("{other} is neither card, preset, greetings nor chat"),
    };
    println!("\n{} tokens in, {}. ${:.4}", bill.sent, share(bill.read, bill.sent), bill.cost);
}

async fn cocreate(model: &Model, effort: Option<Effort>, what: &str, arguments: &Arguments) -> Bill {
    let (kind, draft, own, turns) = match what {
        "card" => (Kind::Card, Draft::default(), CARD, &CARD_TURNS[..]),
        "greetings" => (Kind::Card, three_greetings(), CARD, &GREETING_TURNS[..]),
        _ => (Kind::Preset, Draft::of_preset(&Preset::read(sample::preset()).unwrap()), "", &PRESET_TURNS[..]),
    };
    let session = arguments.after("--session").map_or_else(|| std::env::temp_dir().join("cocreator.jsonl"), Into::into);
    if session.exists() {
        std::fs::remove_file(&session).unwrap();
    }
    println!("The session is in {}.", session.display());
    let desk = Mutex::new(Desk::create(&session, kind, None, draft, own, Vec::new()).unwrap());
    let samplers = arguments.after("--samplers").map(|json| Preset::read(serde_json::from_str(json).unwrap()).unwrap());
    let effort = effort.unwrap_or(Effort::Medium);
    let writer = Writer { model, provider: model.provider(), effort, sampling: samplers.as_ref() };

    let mut bill = Bill::default();
    for (number, (first, says)) in turns.iter().enumerate() {
        let before = {
            let mut desk = desk.lock().unwrap();
            if let Some(first) = first {
                first(&mut desk);
            }
            desk.say(says).unwrap();
            desk.entries().len()
        };
        let seen = Mutex::new(Vec::new());
        let start = Instant::now();
        let tell = |event| match event {
            Event::Came { .. } | Event::Again { .. } | Event::Folding | Event::Folded(_) => {
                seen.lock().unwrap().push(event)
            }
            _ => {}
        };
        let ending = run(&desk, &writer, &CancellationToken::new(), &tell).await;
        println!("\n── {} ── {ending:?} after {:.0?}\n   > {says}", number + 1, start.elapsed());
        for event in seen.into_inner().unwrap() {
            match event {
                Event::Came { details, .. } => bill.add(&details),
                other => println!("   {other:?}"),
            }
        }
        happened(&desk.lock().unwrap().entries()[before..], arguments.has("--quiet"));
    }
    println!("\n── And a summary of all that ──");
    let used = Mutex::new(Vec::new());
    let tell = |event| {
        if let Event::Came { details, .. } = event {
            used.lock().unwrap().push(details);
        }
    };
    let ending = sum_up(&desk, &writer, &CancellationToken::new(), &tell).await;
    used.into_inner().unwrap().iter().for_each(|details| bill.add(details));
    println!("   {ending:?}");
    let desk = desk.into_inner().unwrap();
    let failed = desk.entries().iter().filter(|entry| matches!(entry, Entry::Answer { failed: true, .. })).count();
    println!("\n{} edits, {failed} failed calls.", desk.edits().len());
    bill
}

/// What the model said and did in a turn.
fn happened(entries: &[Entry], quiet: bool) {
    let mut calls: Vec<(&str, &str, &Value)> = Vec::new();
    for entry in entries {
        match entry {
            Entry::Reply { message, .. } => {
                calls.extend(message.tool_uses());
                let words = message.text();
                if !quiet && !words.trim().is_empty() {
                    println!("   {}", words.trim().replace('\n', "\n   "));
                }
            }
            Entry::Answer { call, text, failed, .. } => {
                let at = calls.iter().position(|(id, ..)| id == call).unwrap();
                let (_, tool, input) = calls.remove(at);
                let input = input.to_string();
                let answer: String = text.chars().take(if *failed { 400 } else { 90 }).collect();
                let mark = if *failed { "✗" } else { "✓" };
                println!("   {mark} {tool} (~{} tokens): {}", input.len() / 4, answer.replace('\n', " ⏎ "));
                if *failed {
                    println!("     {}", input.chars().take(400).collect::<String>());
                }
            }
            _ => {}
        }
    }
}

/// A chat of sixty messages, a card and a large preset. Every turn something changes near the end
/// of the prompt, as an author's note does.
async fn chat(model: &Model, arguments: &Arguments) -> Bill {
    let folder = std::env::temp_dir().join(format!("wackchatter-live-{}", std::process::id()));
    let library = sample::write(&folder, false).unwrap();
    let mut chat = library.chats().unwrap().get(sample::LONG).unwrap().unwrap();
    let shelf = Shelf::new(library).unwrap();
    let mut cast = Cast::read(&chat, &shelf);
    std::fs::remove_dir_all(&folder).unwrap();

    chat.messages.drain(..chat.messages.len() - 60);
    let character = cast.character.as_mut().unwrap();
    let last = json!({ "post_history_instructions": "Write {{char}}'s next reply. Two short paragraphs at most." });
    character.card = character.card.with(last.as_object().unwrap().clone());
    let name = character.name().to_owned();
    let counter = Counter::new(Encoding::of(model.id(), shelf.settings.tokenizer()));

    let mut bill = Bill::default();
    for (number, says) in CHAT_TURNS.into_iter().enumerate() {
        let say = |chat: &mut Chat, yours: bool, name: &str, text: &str| {
            let id = format!("turn-{}", chat.messages.len());
            chat.messages.push(Message::new(id, name, yours, Swipe::new(text, "")));
        };
        say(&mut chat, true, "Sam", says);
        let note = format!("[It is {} minutes past eleven. The wind is getting up.]", 5 + 4 * number);
        chat.metadata.insert("authorNote".into(), json!({ "text": note, "depth": 1 }));
        let ready = cast.ask(&chat, &Wanted::default(), &shelf, model, &counter).unwrap();
        println!("\n   {} tokens by our own count", ready.prompt.tokens);
        let outgoing = ready.outgoing;
        let first = Mutex::new(None);
        let start = Instant::now();
        let arrivals = |_: Delta| {
            first.lock().unwrap().get_or_insert_with(|| start.elapsed());
        };
        let notify = |again: wackcore::providers::RetryNotice| println!("   {again:?}");
        let (request, extras) = (&outgoing.request, &outgoing.extras);
        let answer = answer_with_retry(model.provider(), request, extras, &arrivals, &notify, 6, None).await;
        println!(
            "── {} ── after {:.1?}, {:.1?} to the first word\n   > {says}",
            number + 1,
            start.elapsed(),
            first.into_inner().unwrap().unwrap_or_default()
        );
        let answer = answer.unwrap();
        bill.add(&answer.details);
        let reply = answer.response.message.text();
        if !arguments.has("--quiet") {
            println!("   {}", reply.trim().replace('\n', "\n   "));
        }
        println!("   It ended with {:?}.", answer.details.stop);
        say(&mut chat, false, &name, reply.trim());
    }
    bill
}
