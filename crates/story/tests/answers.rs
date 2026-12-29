//! The port against 3.3 itself. `tools/answers/run.ts` asked 3.3's code these questions and wrote
//! down what it said. With `ANSWERS`, the questions come from another folder.

use std::sync::Arc;

use serde_json::{Value, json};
use wackchatter_story::alphabet::Alphabetical;
use wackchatter_story::arena::bracket::{Bracket, Match, Tournament, matches_in, shuffle, stages};
use wackchatter_story::arena::merges::Merges;
use wackchatter_story::arena::ratings::{Line, Move, Replay, Row};
use wackchatter_story::arena::{
    Mark, Record, Round, Side, Usage, Verdict, figures, intervals, ladder, pairing, series,
};
use wackchatter_story::card::openings::Openings;
use wackchatter_story::card::reading::{self, Hits};
use wackchatter_story::card::{Card, intro, sheet};
use wackchatter_story::chat::{self, Chat, Swipe};
use wackchatter_story::color::{self, Oklch, Rgb};
use wackchatter_story::commands::{self, Command};
use wackchatter_story::dialogue::speech;
use wackchatter_story::ink::ink;
use wackchatter_story::js;
use wackchatter_story::lore::{self, Book, Lore, Owner, Reason, Search, Settings, Source, Which, Why};
use wackchatter_story::macros::catalog::{CATALOG, finish, unfinished};
use wackchatter_story::macros::{
    Environment, Extra, Moment, Runtime, Variable, Variables, read_variables, substitute, substitute_with,
};
use wackchatter_story::markdown::{Block, Ink, Words, read};
use wackchatter_story::memory::{self, Coverage, Summary, Tick};
use wackchatter_story::palette::Palette;
use wackchatter_story::preset::Preset;
use wackchatter_story::prompt::{
    Guidance, Guide, HISTORY, Injection, Kind, Memory, Message, Note, Parts, PersonaPlace, Role, build,
};
use wackchatter_story::random::Random;
use wackchatter_story::recap;
use wackchatter_story::regex::{Macros, Patterns, Script, escape, run};
use wackchatter_story::scene::Scene;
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
        extra: [("original", "ORIGINAL"), ("input", "typed")]
            .map(|(name, text)| (name.into(), Extra::Always(text.into())))
            .into(),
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

#[test]
fn a_card_has_the_same_sections() {
    ask("cards", "readings", |answer| {
        let card = Card::read(json!({ "spec": "chara_card_v2", "data": answer["data"] })).unwrap();
        let sections = reading::sections(&card, str::to_owned);
        let ours: Value = sections.iter().map(|section| json!([section.id, section.label, section.text])).collect();
        let asked = js::stringify(&answer["data"]);
        same(&asked, &ours, &answer["sections"])?;
        let place = |id: &Value| sections.iter().position(|section| section.id == *id);
        same(&asked, &Some(reading::first(&sections, None)), &place(&answer["first"]))?;

        let asked = format!("{} in {asked}", answer["query"]);
        let hits = Hits::of(text(answer, "query"), &sections);
        let counts: Option<Value> = hits.as_ref().map(|hits| hits.places.iter().map(Vec::len).collect());
        let labels: Option<Value> = hits.as_ref().map(|hits| hits.labels.iter().copied().collect());
        let nothing = || sections.iter().map(|_| 0).collect::<Value>();
        same(&asked, &counts.unwrap_or_else(nothing), &answer["counts"])?;
        same(&asked, &labels.unwrap_or_else(|| sections.iter().map(|_| false).collect()), &answer["labels"])?;
        let jump = place(&answer["open"]).and_then(|open| hits?.elsewhere(open));
        same(&asked, &jump, &place(&answer["jump"]))
    });
}

#[test]
fn a_cards_page_says_the_same() {
    ask("notes", "notes", |answer| {
        let card = Card::read(json!({ "spec": "chara_card_v2", "data": answer["data"] })).unwrap();
        let notes = text(answer, "notes");
        let folds: Value = sheet::folds(&card).into_iter().map(|fold| json!([fold.label, fold.texts])).collect();
        same(notes, &folds, &answer["folds"])?;
        let updates = sheet::updates(&card, "Mira Vale", "Sam").into_iter();
        same(notes, &updates.map(|update| json!([update.label, update.text])).collect(), &answer["updates"])?;
        let words = sheet::words(&sheet::readable(notes, "Mira Vale", "Sam"));
        same(notes, &words.as_str(), &text(answer, "words"))?;
        let [lead, trail] = sheet::glimpse(notes);
        same(notes, &json!({ "lead": lead, "trail": trail }), &answer["glimpse"])?;
        let count = answer["count"].as_u64().unwrap() as usize;
        let Openings { before, lines, after } = Openings::read(notes, count);
        same(&format!("{count} greetings: {notes}"), &json!([before, lines, after]), &answer["openings"])
    });
}

#[test]
fn a_line_of_keys_is_split_the_same() {
    ask("lines of keys", "keys", |answer| {
        let line = text(answer, "line");
        let keys = lore::split(line);
        same(line, &json!(keys), &answer["keys"])?;
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        same(line, &lore::join(&keys).as_str(), &text(answer, "joined"))
    });
}

#[test]
fn names_stand_in_the_same_order() {
    ask("pairs of names", "names", |answer| {
        let [a, b] = ["a", "b"].map(|key| text(answer, key));
        let order = Alphabetical::of(a).cmp(&Alphabetical::of(b)) as i64;
        same(&format!("{a} | {b}"), &order, &answer["order"].as_i64().unwrap())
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
    Message {
        role: Role::read(text(value, "role")).unwrap(),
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
            |at| json!({ "depth": at.depth, "order": at.order as i64, "role": at.role.name(), "content": at.text }),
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

/// Everything a preset, a card, a persona, a chat and the app's settings can put into a prompt.
#[test]
fn prompts_come_out_the_same() {
    let counter = Counter::new(Encoding::Cl100k);
    ask("prompts", "prompts", |answer| {
        let preset = Preset::read(answer["raw"].clone()).unwrap();
        let card = Card::read(json!({ "spec": "chara_card_v2", "data": answer["character"] })).unwrap();
        let persona = &answer["persona"];
        let messages: Vec<_> = answer["messages"].as_array().unwrap().iter().map(said).collect();
        let chat = Chat {
            id: text(answer, "seed").into(),
            character: "Mira.png".into(),
            title: String::new(),
            created: 0,
            modified: 0,
            revision: 0,
            metadata: json!({ "variables": answer["variables"] }).as_object().unwrap().clone(),
            messages: Vec::new(),
        };
        let name = persona["name"].as_str().filter(|name| !name.is_empty()).unwrap_or("User");
        let description = persona["description"].as_str().unwrap_or_default();
        let mut scene = Scene::new(Some(&card), Some((name, description)), &chat, &preset);
        scene.global = read_variables(&answer["globals"]);

        let lore = &answer["lore"];
        let at = |at: &Value| Injection {
            depth: at["depth"].as_i64().unwrap(),
            order: at["order"].as_f64().unwrap(),
            role: Role::read(text(at, "role")).unwrap(),
            text: text(at, "content").into(),
        };
        let lore = Lore {
            before: text(lore, "before").into(),
            after: text(lore, "after").into(),
            depths: lore["depth"].as_array().unwrap().iter().map(at).collect(),
            ..Lore::default()
        };
        let slot = &answer["slot"];
        let scripts: Vec<Script> = answer["scripts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|script| Script::read(script, text(script, "id")))
            .collect();
        let parts = Parts {
            kind: match text(answer, "kind") {
                "swipe" => Kind::Swipe,
                "regenerate" => Kind::Regenerate,
                "continue" => Kind::Continue,
                "impersonate" => Kind::Impersonate,
                _ => Kind::Send,
            },
            preset: &preset,
            scene: &scene,
            messages: &messages,
            persona: PersonaPlace::read(persona),
            note: Note::read(&answer["note"]),
            memory: match text(answer, "memoryMode") {
                "classic" => Memory::summary(&json!({ "text": answer["memory"] }), slot),
                _ => None,
            },
            guides: Guide::read(&answer["guides"]),
            steer: text(answer, "guidance").into(),
            guidance: Guidance::read(&answer["guidanceSettings"]),
            scripts: &scripts,
        };
        let room = preset.context().saturating_sub(preset.max_response()) as usize;
        let ours = build(&parts, &lore, Some(room), &counter);

        // 3.3 refuses when the fixed part alone is too long, and can leave out even the newest
        // message. Here that one always goes, and the model's maker has the last word.
        let sent = answer["sent"].as_array().unwrap();
        let from_chat = |from: &str| from == HISTORY;
        let has = ours.messages.iter().any(|message| message.from.iter().any(|from| from_chat(from)));
        let had = sent.iter().any(|m| m[3].as_array().unwrap().iter().any(|from| from_chat(from.as_str().unwrap())));
        if answer["ok"] == false || (has && !had) {
            return if ours.short { Ok(()) } else { Err(format!("everything fits in {answer}")) };
        }

        // The order of the parts first: when that is off, every text after it is too.
        let question = answer.to_string();
        let order: Vec<Value> = ours.messages.iter().map(|m| json!([m.role.name(), m.from])).collect();
        let theirs: Vec<Value> = sent.iter().map(|m| json!([m[0], m[3]])).collect();
        same(&question, &json!(order).to_string(), &json!(theirs).to_string())?;
        let words: Vec<Value> = ours.messages.iter().map(|m| json!([m.role.name(), m.text, m.name, m.from])).collect();
        for (at, (ours, theirs)) in words.iter().zip(sent).enumerate() {
            same(&format!("message {at} of {question}"), ours, theirs)?;
        }
        // 3.3 counts two things it can end up not sending: a note that comes out blank, and what
        // it says for you in a preset that has no place for the chat.
        let mut counts = answer["counts"].clone();
        for (part, from) in [("authorNote", "authorNote"), ("emptyUserMessageReplacement", "sendIfEmpty")] {
            if !theirs.iter().any(|m| m[1].as_array().unwrap().contains(&json!(from))) {
                counts.as_object_mut().unwrap().remove(part);
            }
        }
        same(&question, &json!(ours.parts), &counts)?;
        same(&question, &json!([ours.tokens, ours.dropped]), &json!([answer["total"], answer["dropped"]]))?;
        let warnings: Vec<Value> = ours.warnings.iter().map(|w| json!([w.text, w.source])).collect();
        same(&question, &json!(warnings), &answer["warnings"])?;
        same(&question, &json!(ours.local), &answer["local"])?;
        same(&question, &json!(ours.global), &answer["global"])
    });
}

#[test]
fn a_draft_has_the_same_colours() {
    ask("drafts", "ink", |answer| {
        let text = text(answer, "text");
        let ours: Vec<_> =
            ink(text).into_iter().map(|(range, ink)| json!([format!("{ink:?}").to_lowercase(), text[range]])).collect();
        same(text, &json!(ours), &answer["parts"])
    });
}

#[test]
fn commands_are_read_the_same() {
    ask("commands", "commands", |answer| {
        let text = text(answer, "text");
        let ends = |range: &Option<(usize, usize)>| (range.map(|(start, _)| start), range.map(|(_, end)| end));
        let read = commands::read(text).map(|read| match read {
            Ok(command) => {
                let command = match &command {
                    Command::Hide(range) => json!({"type": "hide", "start": ends(range).0, "end": ends(range).1}),
                    Command::Unhide(range) => json!({"type": "unhide", "start": ends(range).0, "end": ends(range).1}),
                    Command::Jump(index) => json!({"type": "jump", "index": index}),
                    Command::Rename(title) => json!({"type": "rename", "title": title}),
                    Command::Reload => json!({"type": "reload"}),
                    Command::Card(query) => json!({"type": "card", "query": query}),
                    Command::Persona(query) => json!({"type": "persona", "query": query}),
                    Command::Roll(formula) => json!({"type": "roll", "formula": formula.to_string()}),
                    Command::Impersonate(how) => json!({"type": "impersonate", "instruction": how}),
                };
                json!({"ok": true, "command": command})
            }
            Err(error) => json!({"ok": false, "error": error}),
        });
        same(text, &json!(read), &answer["read"])?;
        let suggested = commands::suggest(text)
            .map(|found| (found.helps.iter().map(|help| help.name).collect::<Vec<_>>(), found.unfinished));
        same(text, &json!(suggested), &answer["suggested"])
    });
}

#[test]
fn macros_are_found_the_same() {
    let mut ours = CATALOG.iter();
    ask("macros", "catalog", |theirs| {
        let ours = ours.next().map(|entry| (entry.name, entry.also, entry.group.name(), entry.usage, entry.about));
        same("", &json!(ours), theirs)
    });
    assert_eq!(ours.next(), None);
    ask("drafts", "completions", |answer| {
        let (text, before) = (text(answer, "text"), text(answer, "before"));
        let found = unfinished(text, before.len());
        let names = found.as_ref().map(|found| found.entries.iter().map(|entry| entry.name).collect::<Vec<_>>());
        same(text, &json!(names), &answer["found"])?;
        let taken = found.map(|found| {
            let (taken, caret) = finish(text, found.range.clone(), found.entries.last().unwrap());
            json!([&text[..found.range.start], [taken, taken[..caret]]])
        });
        let theirs = json!([answer["start"], answer["taken"]]);
        same(text, &taken.unwrap_or(json!([null, null])), &theirs)
    });
}

/// Messages as `run.ts` made them up.
fn chatter(messages: &Value) -> Vec<chat::Message> {
    let read = |raw: &Value| {
        let mut message = chat::Message::new(
            text(raw, "id"),
            text(raw, "name"),
            raw["is_user"] == true,
            Swipe::new(text(raw, "mes"), ""),
        );
        message.hidden = raw["is_system"] == true;
        message.hidden_by = raw.get("hiddenBy").and_then(Value::as_str).map(Into::into);
        message.sender = match raw.get("persona_id") {
            None => chat::Sender::NotRecorded,
            Some(Value::Null) => chat::Sender::NoPersona,
            Some(id) => chat::Sender::Persona(id.as_str().unwrap().into()),
        };
        message
    };
    messages.as_array().unwrap().iter().map(read).collect()
}

#[test]
fn a_summary_holds_the_same_messages() {
    ask("chats", "coverage", |answer| {
        let messages = chatter(&answer["messages"]);
        let summary = Summary::read(Some(&answer["summary"]));
        let coverage = Coverage::of(&messages, summary.as_ref().map(|summary| &summary.now));
        let prints: Vec<&str> = coverage.all().iter().map(|(_, print)| &**print).collect();
        same("prints", &prints, &texts(&answer["prints"]))?;
        let word = |tick| match tick {
            Tick::In => "in",
            Tick::Hidden => "hidden",
            Tick::Changed => "changed",
            Tick::New => "new",
            Tick::Out => "out",
        };
        let runs: Value = coverage.runs().into_iter().map(|(tick, count)| json!([word(tick), count])).collect();
        same("runs", &runs, &answer["runs"])?;
        let counts = json!([
            coverage.count(Tick::In) + coverage.count(Tick::Hidden),
            coverage.count(Tick::Changed),
            coverage.fresh().len(),
            coverage.count(Tick::Hidden),
            coverage.cut()
        ]);
        let theirs = ["inMemory", "changed", "fresh", "hidden", "cut"].map(|key| answer[key].clone());
        same("counts", &counts, &theirs.into_iter().collect())?;
        same("holds", &json!(coverage.holds), &answer["holds"])?;

        let written = |summary: Option<Summary>| summary.map_or(Value::Null, |summary| summary.write());
        let mut kept = summary.clone();
        if let Some(kept) = &mut kept {
            kept.put_away();
        }
        same("put away", &written(kept), &answer["kept"])?;
        same("undone", &written(summary.clone().and_then(Summary::undo)), &answer["undone"])?;
        same("brought back", &written(summary.and_then(|summary| summary.bring_back(1))), &answer["restored"])?;
        let held: Vec<String> = texts(&answer["some"]).into_iter().map(Into::into).collect();
        let hides = memory::to_hide(&messages, &held, answer["keep"].as_u64().unwrap() as usize);
        let hides: Vec<&str> = hides.into_iter().map(|at| &*messages[at].id).collect();
        same("hides", &hides, &texts(&answer["hides"]))
    });
}

/// How `run.ts` counts, which is no way to count tokens.
fn letters(messages: &[Message]) -> usize {
    3 + messages.iter().map(|message| message.text.encode_utf16().count() + 4).sum::<usize>()
}

fn sent(messages: &[Message]) -> Value {
    messages.iter().map(|message| json!([message.role.name(), message.text])).collect()
}

#[test]
fn a_summary_is_asked_for_the_same_way() {
    ask("requests", "summaries", |answer| {
        let messages = chatter(&answer["messages"]);
        let (card, persona) = (&answer["card"], &answer["persona"]);
        let you = persona["name"].as_str().filter(|name| !name.is_empty()).unwrap_or("User");
        let about_you = persona["description"].as_str().unwrap_or_default();
        let cast =
            memory::Cast::new(text(card, "name"), text(card, "description"), text(card, "scenario"), you, about_you);
        let told = memory::instructions(text(answer, "prompt"), answer["words"].as_u64().unwrap() as u32, &cast);
        let scripts: Vec<Script> =
            answer["scripts"].as_array().unwrap().iter().map(|raw| Script::read(raw, "s")).collect();
        let lines = messages.iter().map(|message| (message, message.text()));
        let lines = memory::lines(lines, &scripts, &mut (), &mut Patterns::default());
        let which: Vec<usize> = lines.iter().map(|(n, _)| *n).collect();
        same("which", &json!(which), &answer["which"])?;
        let lines: Vec<&str> = lines.iter().map(|(_, line)| &**line).collect();
        let so_far = text(answer, "memory");
        let build = |lines: &[&str]| memory::request(&told, &cast, so_far, lines);
        same("sent", &sent(&build(&lines)), &answer["sent"])?;
        let room = answer["budget"].as_u64().unwrap() as usize;
        let count = |text: &str| text.encode_utf16().count();
        let fit = memory::that_fit(&lines, room, count, |lines| letters(&build(lines)));
        same("fit", &json!(fit), &answer["fit"])
    });
}

#[test]
fn a_summary_reads_the_same() {
    ask("texts", "recollections", |answer| {
        let (now, before) = (text(answer, "now"), text(answer, "before"));
        let sections = memory::sections(now);
        let changes = memory::changes(&sections, &memory::sections(before));
        let drawn = |line: &memory::Line| {
            let (text, bits) = line.drawn();
            let mut parts = Vec::new();
            let mut at = 0;
            for (range, bit) in bits {
                parts.push(json!([&text[at..range.start], ""]));
                parts.push(json!([&text[range.clone()], if bit == memory::Bit::Strong { "strong" } else { "em" }]));
                at = range.end;
            }
            parts.push(json!([&text[at..], ""]));
            parts.into_iter().filter(|part| part[0] != "").collect::<Value>()
        };
        let read: Value = sections
            .iter()
            .zip(&changes)
            .map(|(section, changes)| {
                let lines = section.lines().into_iter().zip(changes).map(|(line, change)| {
                    let change = change.map(|change| if change == memory::Change::New { "new" } else { "changed" });
                    json!([line.item, line.text, change, drawn(&line)])
                });
                json!([section.title, section.body, lines.collect::<Value>()])
            })
            .collect();
        same(now, &read, &answer["sections"])?;
        let edited = memory::with_section(now, answer["at"].as_u64().unwrap() as usize, " other\n");
        same(now, &json!(edited), &answer["edited"])
    });
}

#[test]
fn a_recap_is_asked_for_the_same_way() {
    ask("chats", "recaps", |answer| {
        let messages = chatter(&answer["messages"]);
        let recap = recap::ask(&messages, answer["room"].as_u64().map(|room| room as usize), letters);
        let ours = recap.map(|recap| (sent(&recap.messages), json!(recap.told), json!(recap.dropped)));
        let theirs = (answer["fits"] == true)
            .then(|| (answer["sent"].clone(), answer["total"].clone(), answer["dropped"].clone()));
        same("a recap", &ours, &theirs)
    });
}

fn ids(value: &Value) -> Vec<Arc<str>> {
    texts(value).into_iter().map(Into::into).collect()
}

/// The rounds `tools/answers/run.ts` asked about, put together as it does.
fn fought(rounds: &Value) -> Vec<Arc<Round>> {
    let round = |(at, round): (usize, &Value)| {
        let word = |of: usize| round[of].as_str().unwrap();
        let side = |who: usize, words: usize, used: &Value| Side {
            contender: word(who).into(),
            model: format!("model-{}{}", word(who), if at % 7 == 0 { "-new" } else { "" }).into(),
            provider: "openrouter".into(),
            text: vec!["word"; round[words].as_u64().unwrap() as usize].join("\n ").into(),
            usage: used.is_array().then(|| Usage {
                connection: if at % 5 == 0 { "free" } else { "paid" }.into(),
                read: used[0].as_u64(),
                written: used[1].as_u64(),
                ..Usage::default()
            }),
        };
        Arc::new(Round {
            id: format!("r{at}").into(),
            created: round[0].as_i64().unwrap(),
            card: ["ada.png", "bo.png", "cy.png"][round[1].as_u64().unwrap() as usize].into(),
            cue: "Hi.".into(),
            left: side(2, 5, &round[7]),
            right: side(3, 6, &round[8]),
            verdict: Verdict::read(word(4)).unwrap(),
        })
    };
    // Whoever reads them says in which order they were played, and not where they stand.
    let mut rounds: Vec<_> = rounds.as_array().unwrap().iter().enumerate().map(round).collect();
    rounds.reverse();
    rounds
}

#[test]
fn an_arena_comes_to_the_same() {
    let record = |record: Record| json!([record.wins, record.losses, record.ties]);
    let with = |mut list: Value, more: Value| {
        list.as_array_mut().unwrap().extend(more.as_array().unwrap().iter().cloned());
        list
    };
    let price = |connection: &str, model: &str| {
        let read = model.len() as f64;
        (connection != "free").then_some((read, read * 4.0))
    };
    let short = |number: f64| js::json_number((number * 1e9).round() / 1e9);
    let upset = |upset: &figures::Upset| {
        let (winner, loser) = upset.sides();
        json!([upset.number, *winner.contender, *loser.contender, upset.gap])
    };
    ask("histories", "arena", |answer| {
        let links = answer["merged"].as_object().unwrap();
        let merges = Merges::new(links.iter().map(|(from, to)| (from.as_str(), to.as_str().unwrap())));
        let (rounds, collapsed) = merges.view(&fought(&answer["rounds"]));
        let mut pool = ids(&answer["pool"]);
        let places: Vec<Arc<str>> = pool.clone();
        pool.retain(|id| merges.is_own(id));
        let replay = Replay::new(&rounds, &pool);
        let rows = &replay.rows;
        let marks = |marks: Vec<Mark>| -> String {
            marks
                .iter()
                .map(|mark| match mark {
                    Mark::Won => 'w',
                    Mark::Lost => 'l',
                    Mark::Tie => 't',
                    Mark::Bad => 'b',
                })
                .collect()
        };
        let [left, right, verdict] = [0, 1, 2].map(|at| answer["preview"][at].as_str().unwrap());
        let (mine, theirs) = replay.preview(left, right, Verdict::read(verdict).unwrap());
        let went = |Move { before, after }| json!([before, after]);
        let cards = ids(&answer["cards"]);
        let draw =
            pairing::draw(&pool, &cards, answer["cues"].as_u64().unwrap() as usize, &rounds, text(answer, "seed"));
        let mut bands: Vec<_> =
            intervals::intervals(&rounds).into_iter().map(|(id, band)| json!([*id, band.low, band.high])).collect();
        let mut theirs_bands = answer["bands"].as_array().unwrap().clone();
        [&mut bands, &mut theirs_bands].into_iter().for_each(|bands| bands.sort_by_key(|band| band.to_string()));
        let met = figures::Matchups::of(&rounds);
        let lately = figures::lately(&replay, answer["now"].as_i64().unwrap()).map(|lately| {
            let everybody: Vec<_> = lately
                .everybody
                .iter()
                .map(|sat| with(json!([*sat.contender, sat.change]), record(sat.record)))
                .collect();
            json!({ "everybody": everybody, "upset": lately.upset.as_ref().map(upset) })
        });
        let votes = figures::Votes::of(&replay.rounds);
        let spend = figures::spend(&rounds, price);
        let everybody = ["a1", "b2", "c3", "d4", "e5", "f6", "07", "18", "29", "gone", "g0"];
        let own: Vec<_> = everybody.into_iter().filter(|id| merges.is_own(id)).collect();
        let row = |row: &Row| {
            let start = with(json!([*row.contender, *row.model, row.rating]), record(row.record));
            with(start, json!([row.record.rejected, row.provisional]))
        };
        let line = |line: &Line| line.points.iter().map(|point| [point.rating, point.change]).collect::<Vec<_>>();
        let versus = |a: &Row, b: &Row| {
            let met = met.between(&a.contender, &b.contender);
            with(record(met), json!([met.rejected]))
        };
        let on_board: Vec<&str> = rows.iter().map(|row| &*row.contender).collect();
        let colours = series::colours(&on_board, &places.iter().map(|id| &**id).collect::<Vec<_>>());
        let colours: Vec<_> = colours.iter().map(|colour| format!("var(--wc-series-{})", colour + 1)).collect();
        let sittings: Vec<_> = figures::sittings(&replay.rounds).iter().map(|s| [s.from, s.to]).collect();
        let form: Vec<_> = on_board.iter().map(|id| marks(figures::form(&replay.rounds, id, 10))).collect();
        let best = |best: &figures::Best| {
            let leaders = best.leaders.iter().map(|(id, won)| with(json!([**id]), record(*won)));
            json!([*best.card, best.rounds, leaders.collect::<Vec<_>>()])
        };
        let length =
            |length: &figures::Length| json!([*length.contender, length.words, short(length.record.share().unwrap())]);
        let out = |(id, share): &(Arc<str>, f64)| json!([**id, short(*share)]);
        let list = |list: &mut dyn Iterator<Item = Value>| Value::Array(list.collect());
        let ours = [
            ("collapsed", json!(collapsed)),
            ("own", json!(own)),
            ("rows", list(&mut rows.iter().map(row))),
            ("lines", json!(replay.lines.iter().map(line).collect::<Vec<_>>())),
            ("preview", json!([left, right, verdict, went(mine), went(theirs)])),
            ("draw", json!(draw.map(|at| json!([*cards[at.card], at.cue, *pool[at.left], *pool[at.right]])))),
            ("met", list(&mut rows.iter().map(|a| list(&mut rows.iter().map(|b| versus(a, b)))))),
            ("colours", json!(colours)),
            ("sittings", json!(sittings)),
            ("lately", json!(lately)),
            ("form", json!(form)),
            ("best", list(&mut figures::best_per_card(&replay.rounds).iter().map(best))),
            ("lengths", list(&mut figures::lengths(&replay.rounds).iter().map(length))),
            ("votes", json!(votes.each)),
            ("out", list(&mut votes.thrown_out.iter().map(out))),
            ("upsets", list(&mut figures::upsets(&replay, 3, 0).iter().map(upset))),
            ("spend", json!([short(spend.dollars), spend.tokens, spend.priced, spend.complete])),
        ];
        same("bands", &bands, &theirs_bands)?;
        ours.iter().try_for_each(|(what, ours)| same(what, ours, &answer[*what]))
    });
}

#[test]
fn a_tournament_goes_the_same_way() {
    ask("tournaments", "tournaments", |answer| {
        let side = |id: &Value, at: usize| Side {
            contender: id.as_str().unwrap().into(),
            model: format!("{} in {at}", id.as_str().unwrap()).into(),
            provider: "p".into(),
            text: "".into(),
            usage: None,
        };
        let tournaments: Vec<Tournament> = answer["tournaments"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(at, tournament)| Tournament {
                id: format!("t{at}").into(),
                created: at as i64,
                name: "Cup".into(),
                abandoned: false,
                size: tournament["size"].as_u64().unwrap() as usize,
                entrants: ids(&tournament["entrants"]),
                stages: Vec::new(),
                matches: tournament["matches"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|one| Match {
                        id: "".into(),
                        created: one[0].as_i64().unwrap(),
                        stage: one[1].as_u64().unwrap() as usize,
                        place: one[2].as_u64().unwrap() as usize,
                        card: "".into(),
                        cue: "".into(),
                        left: side(&one[3], at),
                        right: side(&one[4], at),
                        left_won: one[5].as_bool().unwrap(),
                        again: false,
                    })
                    .collect(),
            })
            .collect();
        let mut picked = ids(&answer["picked"]);
        shuffle(&mut picked, text(answer, "seed"));
        same("shuffled", &picked, &ids(&answer["shuffled"]))?;
        let brackets: Vec<_> = tournaments.iter().map(|tournament| {
            let bracket = Bracket::of(tournament);
            assert_eq!(bracket.stages.len(), stages(tournament.size));
            assert!(bracket.stages.iter().enumerate().all(|(at, row)| row.len() == matches_in(tournament.size, at)));
            json!({
                "slots": bracket.slots().map(|slot| [slot.left, slot.right, slot.winner()].map(|id| id.map(|id| id.to_string()))).collect::<Vec<_>>(),
                "champion": bracket.champion().map(|id| id.to_string()),
                "next": bracket.next().map(|slot| [slot.stage, slot.place]),
                "played": bracket.progress().0,
            })
        }).collect();
        same("brackets", &json!(brackets), &answer["brackets"])?;
        let texts = |ids: &[Arc<str>]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
        let rung = |rung: &ladder::Rung| {
            let from = rung.from.iter().map(|(id, points, wins)| json!([**id, points, wins]));
            json!([
                *rung.contender,
                rung.points,
                rung.wins,
                rung.losses,
                rung.tournaments,
                texts(&rung.titles),
                *rung.model,
                rung.furthest,
                from.collect::<Vec<_>>(),
            ])
        };
        let ladder: Vec<_> = ladder::ladder(&tournaments, &ids(&answer["pool"])).iter().map(rung).collect();
        same("ladder", &json!(ladder), &answer["ladder"])
    });
}
