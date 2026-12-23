//! The port against 3.3 itself. `tools/answers/run.ts` asked 3.3's code these questions and wrote
//! down what it said. With `ANSWERS`, the questions come from another folder.

use serde_json::{Value, json};
use wackchatter_story::card::intro;
use wackchatter_story::chat::{self, Swipe};
use wackchatter_story::color::{self, Oklch, Rgb};
use wackchatter_story::dialogue::speech;
use wackchatter_story::js;
use wackchatter_story::lore::{Book, Owner, Reason, Search, Settings, Source, Which, Why};
use wackchatter_story::macros::{Environment, Moment, Runtime, Variable, Variables, substitute, substitute_with};
use wackchatter_story::markdown::{Block, Ink, Words, read};
use wackchatter_story::palette::Palette;
use wackchatter_story::preset::Preset;
use wackchatter_story::prompt::{Message, Role};
use wackchatter_story::random::Random;
use wackchatter_story::regex::{Macros, Patterns, Script, escape, run};
use wackchatter_story::tokens::{Counter, Encoding};

/// Asks every question in a file, and shows the first few answers that differ.
fn ask(name: &str, file: &str, mut check: impl FnMut(&Value) -> Result<(), String>) {
    let here = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/answers").into();
    let folder = std::env::var("ANSWERS").unwrap_or(here);
    let answers = std::fs::read_to_string(format!("{folder}/{file}.json")).unwrap();
    let answers: Vec<Value> = serde_json::from_str(&answers).unwrap();
    assert!(!answers.is_empty());
    let wrong: Vec<String> = answers.iter().filter_map(|answer| check(answer).err()).collect();
    assert!(
        wrong.is_empty(),
        "{} of {} {name} differ:\n{}",
        wrong.len(),
        answers.len(),
        wrong[..wrong.len().min(8)].join("\n")
    );
}

fn same<T: PartialEq + std::fmt::Debug>(question: &str, ours: &T, theirs: &T) -> Result<(), String> {
    if ours == theirs { Ok(()) } else { Err(format!("{question:?}\n   ours: {ours:?}\n  3.3's: {theirs:?}")) }
}

fn text<'v>(value: &'v Value, key: &str) -> &'v str {
    value[key].as_str().unwrap()
}

fn texts(value: &Value) -> Vec<&str> {
    value.as_array().unwrap().iter().map(|text| text.as_str().unwrap()).collect()
}

#[test]
fn speech_is_found_in_the_same_places() {
    ask("texts", "speech", |answer| {
        let text = text(answer, "text");
        let ours: Vec<_> = speech(text, &[]).into_iter().map(|range| &text[range]).collect();
        same(text, &ours, &texts(&answer["speech"]))
    });
}

/// Our blocks, in the words `run.ts` put 3.3's in.
fn drawn(blocks: &[Block]) -> Value {
    let shown = |words: &Words| -> Value {
        let mut runs: Vec<(String, String, &str)> = Vec::new();
        for (at, letter) in words.text.char_indices() {
            let look = words.runs.iter().find(|run| run.range.contains(&at)).map(|run| run.look).unwrap_or_default();
            let ink = if look.ink == Ink::Inherit { String::new() } else { format!("{:?}", look.ink) };
            let flags =
                [(look.strong, "strong"), (look.slanted, "slanted"), (look.struck, "struck"), (look.code, "code")];
            let flags = flags.into_iter().filter_map(|(on, name)| on.then_some(name));
            let look = std::iter::once(&*ink).filter(|ink| !ink.is_empty()).chain(flags).collect::<Vec<_>>().join(" ");
            let link = words.links.iter().find(|link| link.range.contains(&at)).map_or("", |link| &link.url);
            match runs.last_mut() {
                Some(last) if (&last.1, last.2) == (&look, link) => last.0.push(letter),
                _ => runs.push((letter.into(), look, link)),
            }
        }
        let runs = runs.into_iter().map(|(text, look, link)| match link {
            "" => json!([text, look]),
            url => json!([text, look, url]),
        });
        runs.collect()
    };
    let one = |block: &Block| match block {
        Block::Paragraph(words) => json!(["p", shown(words)]),
        Block::Line(words) => json!(["line", shown(words)]),
        Block::Heading(depth, words) => json!(["h", depth, shown(words)]),
        Block::Code(text) => json!(["code", text]),
        Block::Quote(blocks) => json!(["quote", drawn(blocks)]),
        Block::Rule => json!(["rule"]),
        Block::Table(rows) => {
            let rows = rows.iter().map(|row| row.iter().map(&shown).collect::<Vec<_>>());
            json!(["table", rows.collect::<Vec<_>>()])
        }
        Block::List(list) => {
            let items = list.items.iter().map(|item| json!([item.ticked, drawn(&item.blocks)]));
            json!(["list", list.from, items.collect::<Vec<_>>()])
        }
    };
    blocks.iter().map(one).collect()
}

#[test]
fn markdown_reads_the_same() {
    ask("messages", "markdown", |answer| {
        let text = text(answer, "text");
        same(text, &drawn(&read(text)), &answer["blocks"])
    });
}

fn hexes(value: &Value) -> Vec<Rgb> {
    texts(value).into_iter().map(|hex| color::from_hex(hex).unwrap()).collect()
}

#[test]
fn colours_come_out_the_same() {
    let mut i = 0.0;
    ask("colours", "colors", |answer| {
        let colors = hexes(&answer["colors"]);
        let theirs: Vec<f64> = answer["oklch"].as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect();
        let Oklch { l, c, h } = color::to_oklch(colors[0]);
        // A grey's hue is noise.
        let close =
            (l - theirs[0]).abs() < 1e-9 && (c - theirs[1]).abs() < 1e-9 && (c < 1e-6 || (h - theirs[2]).abs() < 1e-6);
        i += 1.0;
        let contrast = color::gradient_contrast(&colors, color::BEHIND_TEXT);
        if !close || (contrast - answer["contrast"].as_f64().unwrap()).abs() > 1e-9 {
            return Err(format!("{answer}: {l} {c} {h}, {contrast}"));
        }
        same("readable", &color::readable(&colors), &hexes(&answer["readable"]))
    });
}

#[test]
fn a_portrait_gives_the_same_palette() {
    ask("portraits", "palettes", |answer| {
        let hex = text(answer, "pixels").as_bytes();
        let digit = |c: u8| (c as char).to_digit(16).unwrap() as u8;
        let pixels: Vec<u8> = hex.chunks(2).map(|pair| digit(pair[0]) << 4 | digit(pair[1])).collect();
        let size = |key: &str| answer[key].as_u64().unwrap() as usize;
        let palette = Palette::of(&pixels, size("width"), size("height")).unwrap();
        same("colors", &palette.colors, &hexes(&answer["colors"]))?;
        same("candidates", &palette.candidates, &hexes(&answer["candidates"]))
    });
}

fn environment() -> Environment {
    Environment {
        character: "Mira Vale".into(),
        user: "Sam".into(),
        description: "Keeps the light.".into(),
        personality: "Dry.".into(),
        scenario: "An evening.".into(),
        persona: "Rows the post.".into(),
        example_messages: "<START>\n{{char}}: Hm.".into(),
        character_version: "1.2".into(),
        character_prompt: "Be her.".into(),
        character_post_history: "Still her.".into(),
        creator_notes: "Notes.".into(),
        model: "some/model".into(),
        last_message: "last".into(),
        last_user_message: "yours".into(),
        last_character_message: "hers".into(),
        max_context: Some(32_000),
        max_response: Some(900),
        extra: [("original".into(), "ORIGINAL".into()), ("input".into(), "typed".into())].into(),
    }
}

fn runtime(local: &[(&str, Variable)]) -> Runtime {
    let local = local.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect();
    Runtime::new(local, Variables::new(), Moment::default(), Random::seeded(1))
}

#[test]
fn macros_fill_in_the_same() {
    ask("macros", "macros", |answer| {
        let mut runtime = runtime(&[("b", Variable::Number(3.0)), ("seed", Variable::Text("12".into()))]);
        let question = text(answer, "text");
        let ours = substitute(question, &environment(), text(answer, "seed"), &mut runtime, "test");
        same(question, &ours.as_str(), &text(answer, "answer"))?;
        for (ours, theirs) in [(&runtime.local, &answer["local"]), (&runtime.global, &answer["global"])] {
            same(question, &serde_json::to_value(ours).unwrap(), theirs)?;
        }
        let changed = [runtime.local_changed, runtime.global_changed].map(Value::Bool);
        same(question, &Value::Array(changed.into()), &answer["changed"])?;
        let warnings: Vec<_> = runtime.warnings.iter().map(|warning| warning.text.as_str()).collect();
        same(question, &warnings, &texts(&answer["warnings"]))
    });
}

#[test]
fn a_card_gets_the_same_line() {
    ask("cards", "intros", |answer| {
        let description = text(answer, "description");
        same(description, &intro(description).as_str(), &text(answer, "intro"))
    });
}

struct Filled;

impl Macros for Filled {
    fn expand(&mut self, text: &str, source: &str) -> String {
        substitute(text, &environment(), "", &mut runtime(&[("x", Variable::Text("a.b".into()))]), source)
    }
    fn expand_escaped(&mut self, text: &str, source: &str) -> String {
        let mut runtime = runtime(&[("x", Variable::Text("a.b".into()))]);
        substitute_with(text, &environment(), "", &mut runtime, source, Some(&escape))
    }
}

#[test]
fn regex_scripts_do_the_same() {
    let mut patterns = Patterns::default();
    ask("scripts", "regex", |answer| {
        let script = Script::read(&answer["script"], "s");
        let question = text(answer, "text");
        let ours = run(&script, question, &mut Filled, &mut patterns).unwrap_or_else(|| question.to_owned());
        let asked = format!("{question} — {}", js::stringify(&answer["script"]));
        same(&asked, &ours.as_str(), &text(answer, "answer"))
    });
}

/// To the letter, and in the same order: this is what a preset's file will say once it is saved.
#[test]
fn a_presets_gaps_are_filled_the_same_way() {
    ask("presets", "presets", |answer| {
        let preset = Preset::read(answer["raw"].clone()).unwrap();
        let read: Value = serde_json::from_str(&preset.to_json()).unwrap();
        same(&answer["raw"].to_string(), &js::stringify(&read).as_str(), &text(answer, "read"))
    });
}

#[test]
fn tokens_are_counted_the_same() {
    let counters = [Encoding::Cl100k, Encoding::O200k].map(Counter::new);
    ask("counts", "tokens", |answer| {
        if let Some(model) = answer["model"].as_str() {
            let chosen = text(answer, "chosen");
            let ours = match Encoding::of(model, chosen) {
                Encoding::Cl100k => "cl100k_base",
                Encoding::O200k => "o200k_base",
            };
            return same(&format!("{model}, {chosen}"), &ours, &text(answer, "encoding"));
        }
        let ours = match answer["messages"].as_array() {
            Some(messages) => {
                let messages: Vec<Message> = messages.iter().map(message).collect();
                counters.each_ref().map(|counter| counter.request(&messages))
            }
            None => counters.each_ref().map(|counter| counter.text(text(answer, "text"))),
        };
        same(&answer.to_string(), &json!(ours), &answer["counts"])
    });
}

fn message(value: &Value) -> Message {
    let role = match text(value, "role") {
        "system" => Role::System,
        "user" => Role::User,
        _ => Role::Assistant,
    };
    Message {
        role,
        text: text(value, "content").into(),
        name: value["name"].as_str().map(str::to_owned),
        from: Vec::new(),
    }
}

/// What an answer calls a message of the chat.
fn said(value: &Value) -> chat::Message {
    let on = |key: &str| value[key].as_bool().unwrap_or_default();
    let mut message =
        chat::Message::new(text(value, "id"), text(value, "name"), on("is_user"), Swipe::new(text(value, "mes"), ""));
    message.hidden = on("is_system");
    message
}

fn role(role: Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

#[test]
fn the_same_lore_comes_in() {
    let counter = Counter::new(Encoding::Cl100k);
    ask("chats", "lore", |answer| {
        let names: Vec<String> = (0..3).map(|at| format!("book {at}")).collect();
        let raw = answer["raw"].as_array().unwrap();
        let books: Vec<Book> = raw.iter().zip(&names).map(|(raw, name)| Book::read(raw, name)).collect();
        let sources: Vec<Source> =
            books.iter().zip(&names).map(|(book, name)| Source { owner: Owner::Everywhere, name, book }).collect();
        let messages: Vec<_> = answer["messages"].as_array().unwrap().iter().map(said).collect();
        let settings = Settings::read(&answer["settings"]);
        let budget = settings.budget(answer["context"].as_u64().unwrap());
        let search = Search {
            sources: &sources,
            messages: &messages,
            settings,
            names: answer["names"] == true,
            seed: text(answer, "seed").into(),
            counter: &counter,
        };
        let lore = search.run(Some(budget));

        let which = |which: &Which| vec![json!(which.book), json!(which.uid), json!(which.label)];
        let fired = lore.fired.iter().map(|fired| {
            let (reason, key, by) = match &fired.reason {
                Reason::Always => ("constant", None, None),
                Reason::Said { key, by } => ("keyword", Some(key), by.as_ref()),
                Reason::Entry { key } => ("recursion", Some(key), None),
            };
            let rest = [
                json!(reason),
                json!(key),
                json!(by),
                json!(fired.round),
                json!(fired.tokens),
                json!(fired.moved_from),
            ];
            [which(&fired.entry), rest.to_vec()].concat()
        });
        let skipped = lore.skipped.iter().map(|skipped| {
            let (why, tokens) = match skipped.why {
                Why::Off => ("disabled", None),
                Why::Empty => ("empty", None),
                Why::Vectorized => ("vectorized", None),
                Why::NoRoom(tokens) => ("budget", Some(tokens)),
                Why::Chance => ("probability", None),
                Why::Group => ("group", None),
                Why::Waiting => ("delayed", None),
            };
            [which(&skipped.entry), vec![json!(why), json!(tokens)]].concat()
        });
        let depth = lore.depths.iter().map(
            |at| json!({ "depth": at.depth, "order": at.order as i64, "role": role(at.role), "content": at.text }),
        );
        let ours = json!({
            "budget": budget, "before": lore.before, "after": lore.after, "depth": depth.collect::<Vec<_>>(),
            "tokens": lore.tokens, "full": lore.full, "activated": fired.collect::<Vec<_>>(), "skipped": skipped.collect::<Vec<_>>(),
        });
        let ours = ours.as_object().unwrap();
        let theirs = ours.keys().map(|key| (key.clone(), answer[key].clone())).collect();
        same(&answer.to_string(), ours, &theirs)
    });
}

#[test]
fn a_book_reads_and_writes_the_same_in_both_shapes() {
    ask("books", "books", |answer| {
        let compact = |json: &str| js::stringify(&serde_json::from_str::<Value>(json).unwrap());
        let (mut book, file) = match answer["card"].as_object() {
            Some(card) => (Book::from_card(card), Book::read(&answer["card"], "A file")),
            None => {
                let book = Book::read(&answer["raw"], "Fallback");
                same("its name", &book.name(), &text(answer, "name"))?;
                (book.clone(), book)
            }
        };
        let question = answer.to_string();
        let mut written = book.to_card("Mira");
        // 3.3 finds an entry in the card again by its number. One that had none, or that of
        // another, loses what other tools wrote in it there and keeps it here.
        let mut numbers = std::collections::HashSet::new();
        let entries = answer["card"]["entries"].as_array().into_iter().flatten();
        let lost: Vec<&Value> =
            entries.filter(|raw| raw["id"].is_null() || !numbers.insert(raw["id"].to_string())).collect();
        if lost.is_empty() {
            same(&question, &js::stringify(&written).as_str(), &text(answer, "written"))?;
        } else {
            let mut theirs: Value = serde_json::from_str(text(answer, "written")).unwrap();
            for entry in theirs["entries"].as_array_mut().unwrap() {
                let ours = written["entries"].as_array_mut().unwrap().iter_mut().find(|ours| ours["id"] == entry["id"]);
                let ours = ours.unwrap().as_object_mut().unwrap();
                let kept: Vec<String> = ours.keys().filter(|key| entry.get(key).is_none()).cloned().collect();
                for key in kept {
                    if !lost.iter().any(|raw| raw.get(&key) == ours.get(&key)) {
                        return Err(format!("{question}\n{key} came from nowhere"));
                    }
                    ours.shift_remove(&key);
                }
            }
            same(&question, &Value::Object(written), &theirs)?;
        }
        same(&question, &compact(&file.to_json("A file")).as_str(), &text(answer, "file"))?;
        same(&question, &json!(book.add()), &answer["next"])
    });
}
