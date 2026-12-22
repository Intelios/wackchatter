//! Ten turns with a real model, and what of each request came from the provider's cache. The
//! person's part is written beforehand, and everything in it is made up.
//!
//!     cargo run -p wackchatter-engine --example live -- <what> --library <folder> --model <id>
//!         [--connection <name>] [--effort <level>] [--session <file>] [--quiet]
//!
//! `what` is `card` for a Co-Creator's work on a card that starts empty, `preset` for its work on a
//! large preset, or `chat` for a chat that is long already.
//!
//! Of the library it uses the connection and its key. `--copy <folder>` first makes it, out of
//! 3.x's. A Co-Creator's session is left in the file, to be read.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use serde_json::{Map, Value};
use tokio_util::sync::CancellationToken;
use wackchatter_engine::cocreator::{CARD, Desk, Entry, Event, Kind, Writer, run};
use wackchatter_engine::model::{Ask, Model};
use wackchatter_library::{Library, copy, sample};
use wackchatter_story::draft::Draft;
use wackchatter_story::preset::{Effort, Preset};
use wackchatter_story::prompt::{HISTORY, Message, Role, cache_marks};
use wackcore::{Delta, Details, Keep, answer_with_retry};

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
    (None, "Put Format right behind it in the list, and make Length a note for people instead of the model."),
    (None, "Style should say “the storyteller” wherever it says “the narrator”."),
    (None, "Have it think harder, and give me something to try all of this on."),
];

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
        "card" => cocreate(&model, effort, Kind::Card, &arguments).await,
        "preset" => cocreate(&model, effort, Kind::Preset, &arguments).await,
        "chat" => chat(&model, effort, &arguments).await,
        other => panic!("{other} is neither card, preset nor chat"),
    };
    println!("\n{} tokens in, {}. ${:.4}", bill.sent, share(bill.read, bill.sent), bill.cost);
}

async fn cocreate(model: &Model, effort: Option<Effort>, kind: Kind, arguments: &Arguments) -> Bill {
    let (draft, own, turns) = match kind {
        Kind::Card => (Draft::default(), CARD, CARD_TURNS),
        Kind::Preset => (Draft::of_preset(&Preset::read(sample::preset()).unwrap()), "", PRESET_TURNS),
    };
    let session = arguments.after("--session").map_or_else(|| std::env::temp_dir().join("cocreator.jsonl"), Into::into);
    if session.exists() {
        std::fs::remove_file(&session).unwrap();
    }
    println!("The session is in {}.", session.display());
    let desk = Mutex::new(Desk::create(&session, kind, draft, own, Vec::new()).unwrap());
    let writer = Writer { model, provider: model.provider(), effort: effort.unwrap_or(Effort::Medium), sampling: None };

    let mut bill = Bill::default();
    for (number, (first, says)) in turns.into_iter().enumerate() {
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
            Event::Used(_) | Event::Again { .. } | Event::Folding | Event::Folded(_) => {
                seen.lock().unwrap().push(event)
            }
            _ => {}
        };
        let ending = run(&desk, &writer, &CancellationToken::new(), &tell).await;
        println!("\n── {} ── {ending:?} after {:.0?}\n   > {says}", number + 1, start.elapsed());
        for event in seen.into_inner().unwrap() {
            match event {
                Event::Used(details) => bill.add(&details),
                other => println!("   {other:?}"),
            }
        }
        happened(&desk.lock().unwrap().entries()[before..], arguments.has("--quiet"));
    }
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
///
/// The prompt is put together by hand, and will be by the prompt engine once that is ported.
async fn chat(model: &Model, effort: Option<Effort>, arguments: &Arguments) -> Bill {
    let folder = std::env::temp_dir().join(format!("wackchatter-live-{}", std::process::id()));
    let library = sample::write(&folder, false).unwrap();
    let chat = library.chats().unwrap().get(sample::LONG).unwrap().unwrap();
    let card = library.character(&chat.character).unwrap().unwrap().card;
    let preset = library.preset(sample::LONG_EVENINGS).unwrap().unwrap();
    std::fs::remove_dir_all(&folder).unwrap();

    let name =
        |raw: &Map<String, Value>, key: &str| raw.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let card = card.data();
    let character = name(card, "name");
    let system = |from: &str, text: String| Message {
        role: Role::System,
        text: text.replace("{{char}}", &character).replace("{{user}}", "Sam"),
        name: None,
        from: vec![from.into()],
    };
    let line = |yours: bool, text: &str| Message {
        role: if yours { Role::User } else { Role::Assistant },
        text: text.into(),
        name: None,
        from: vec![HISTORY.into()],
    };
    let on = preset.prompts().filter(|(_, on)| *on).map(|(prompt, _)| prompt);
    let mut fixed: Vec<Message> =
        on.map(|prompt| system(&name(prompt, "identifier"), name(prompt, "content"))).collect();
    fixed.extend(["description", "personality", "scenario"].map(|field| system(field, name(card, field))));
    fixed.retain(|message| !message.text.is_empty());
    let mut history: Vec<Message> =
        chat.messages[chat.messages.len() - 60..].iter().map(|message| line(message.yours, message.text())).collect();

    let mut bill = Bill::default();
    for (number, says) in CHAT_TURNS.into_iter().enumerate() {
        history.push(line(true, says));
        let mut prompt = [&fixed[..], &history[..]].concat();
        let note = format!("[It is {} minutes past eleven. The wind is getting up.]", 5 + 4 * number);
        prompt.insert(prompt.len() - 1, system("authorsNote", note));
        prompt.push(system("jailbreak", "Write {{char}}'s next reply. Two short paragraphs at most.".into()));
        let marks = cache_marks(&prompt, false);
        let ask = Ask {
            preset: &preset,
            effort,
            capped: true,
            replies: 1,
            marks: &marks,
            keep: Keep::Hour,
            conversation: "live",
        };
        let outgoing = model.ask(&prompt, &ask);
        let first = Mutex::new(None);
        let start = Instant::now();
        let arrivals = |_: Delta| {
            first.lock().unwrap().get_or_insert_with(|| start.elapsed());
        };
        let notify = |again: wackcore::providers::RetryNotice| println!("   {again:?}");
        let (request, extras) = (&outgoing.request, &outgoing.extras);
        let answer = answer_with_retry(model.provider(), request, extras, &arrivals, &notify, 6, None).await;
        println!(
            "\n── {} ── after {:.1?}, {:.1?} to the first word\n   > {says}",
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
        history.push(line(false, reply.trim()));
    }
    bill
}
