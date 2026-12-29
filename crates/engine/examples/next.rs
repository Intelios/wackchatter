//! What every chat of a library would be sent next, as digests: who speaks, and what it was made
//! from. Never a word of it. `tools/compare` holds them against 3.3's.
//!
//!     cargo run --release -p wackchatter-engine --example next -- <a copy of a library> <folder>

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use wackchatter_engine::cast::{Cast, Ready, Shelf, Wanted};
use wackchatter_engine::model::{Model, Own};
use wackchatter_library::{Job, Library};
use wackchatter_story::chat::{Chat, Message, Swipe};
use wackchatter_story::js;
use wackchatter_story::preset::Preset;
use wackchatter_story::prompt::{Kind, cache_marks, marks_end};
use wackchatter_story::tokens::{Counter, Encoding};

const KINDS: [Kind; 5] = [Kind::Send, Kind::Swipe, Kind::Regenerate, Kind::Continue, Kind::Impersonate];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(library), Some(folder)) = (arguments.next(), arguments.next()) else {
        return Err("a library and a folder to write to, please".into());
    };
    let library = Library::open(library)?;
    let shelf = Shelf::new(library.clone())?;
    let chats = library.chats()?;
    let mut ids: Vec<String> = chats.list()?.into_iter().map(|chat| chat.id).collect();
    ids.sort_unstable();

    let pick = shelf.settings.pick(Job::Chat).ok_or("no model is picked for chats")?;
    let connection = shelf.settings.connections().into_iter().find(|connection| connection.id == pick.connection);
    let connection = connection.ok_or("its connection is gone")?;
    let effort = shelf.settings.chat_effort(&pick).and_then(Own::read);
    let known = Model::new(&connection, None, &pick.model)?.with_effort(effort);
    // Nobody knows how much this one can read, so everything goes in.
    let unknown = Model::known(&connection, None, &pick.model, None)?.with_effort(effort);
    let encoding = Encoding::of(&pick.model, shelf.settings.tokenizer());
    println!("{} chats, {} tokens of window", ids.len(), known.context().map_or("?".into(), |n| n.to_string()));

    let mut presets: Vec<(String, Preset)> = Vec::new();
    for folder in ["presets", "reference-presets"] {
        let mut files: Vec<_> =
            std::fs::read_dir(library.root().join(folder))?.flatten().map(|file| file.path()).collect();
        files.retain(|file| file.extension().is_some_and(|end| end == "json"));
        files.sort();
        for file in files {
            let preset = Preset::read(js::parse(&std::fs::read_to_string(&file)?)?).ok_or("not a preset")?;
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            presets.push((format!("{folder}/{name}"), preset));
        }
    }

    let write = |name: &str| std::fs::File::create(folder.join(name)).map(std::io::BufWriter::new);
    let (mut asis, mut lifted) = (write("ours-asis.jsonl")?, write("ours-lifted.jsonl")?);
    let counter = Counter::new(encoding);
    let mut times: Vec<(usize, usize, Duration, Duration)> = Vec::new();
    for (at, id) in ids.iter().enumerate() {
        let chat = chats.get(id)?.ok_or("a chat went missing")?;
        let mut cast = Cast::read(&chat, &shelf);
        for problem in &cast.problems {
            println!("chat {at}: {problem}");
        }
        if cast.character.is_none() {
            writeln!(asis, "{}", json!({ "at": at, "card": false }))?;
            writeln!(lifted, "{}", json!({ "at": at, "card": false }))?;
            continue;
        }
        let mut said = chat.clone();
        let you = cast.persona.as_ref().map_or("User", |persona| &persona.name);
        said.messages.push(Message::new("new", you, true, Swipe::new("And then what happens?", "")));

        // As the app would: once with nothing counted yet, and once more for another take.
        let fresh = Counter::new(encoding);
        let ask = |counter| {
            let start = Instant::now();
            let ready = cast.ask(&said, &Wanted::default(), &shelf, &known, counter);
            (start.elapsed(), ready.map_or(0, |ready| ready.prompt.tokens))
        };
        let ((first, tokens), (again, _)) = (ask(&fresh), ask(&fresh));
        times.push((tokens, chat.messages.len(), first, again));

        let picked = shelf.settings.preset().map(|id| format!("presets/{id}.json")).unwrap_or_default();
        for (name, preset) in &presets {
            cast.preset = Some(std::sync::Arc::new(preset.clone()));
            for kind in KINDS {
                let chat = if kind == Kind::Send { &said } else { &chat };
                let wanted = Wanted { kind, ..Wanted::default() };
                let label =
                    json!({ "at": at, "preset": name, "kind": if kind == Kind::Send { "send" } else { kind.name() } });
                let line = |model| digest(&label, chat, cast.ask(chat, &wanted, &shelf, model, &counter));
                writeln!(lifted, "{}", line(&unknown))?;
                if *name == picked {
                    writeln!(asis, "{}", line(&known))?;
                }
            }
        }
    }
    times.sort_unstable();
    for (tokens, messages, first, again) in times.iter().rev().take(5) {
        println!("{messages} messages, {tokens} tokens: {first:.1?}, and {again:.1?} for another take");
    }
    let slowest = times.iter().map(|(.., first, _)| *first).max().unwrap_or_default();
    println!("the slowest of all took {slowest:.1?}");
    Ok(())
}

fn digest(label: &Value, chat: &Chat, ready: Option<Ready>) -> Value {
    let mut line = label.clone();
    let hash = |text: &str| format!("{:08x}", js::hash(text));
    let Some(ready) = ready else {
        line["none"] = true.into();
        return line;
    };
    let prompt = &ready.prompt;
    let sent = prompt
        .messages
        .iter()
        .map(|said| json!([said.role.name(), hash(&said.text), said.name.as_deref().map(hash), said.from]));
    let more = BTreeMap::from([
        ("real", json!(if ready.kind == Kind::Send { "send" } else { ready.kind.name() })),
        ("sent", sent.collect()),
        ("total", prompt.tokens.into()),
        ("dropped", prompt.dropped.into()),
        ("counts", json!(prompt.parts)),
        ("lore", ready.lore.fired.len().into()),
        ("marks", json!(cache_marks(&prompt.messages, marks_end(ready.kind, &chat.messages)))),
    ]);
    line.as_object_mut()
        .expect("the label is an object")
        .extend(more.into_iter().map(|(key, value)| (key.into(), value)));
    line
}
