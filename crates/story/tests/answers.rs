//! The port against 3.3 itself. `tools/answers/run.ts` asked 3.3's code these questions and wrote
//! down what it said.

use serde_json::{Value, json};
use wackchatter_story::card::intro;
use wackchatter_story::color::{self, Oklch, Rgb};
use wackchatter_story::dialogue::speech;
use wackchatter_story::js;
use wackchatter_story::macros::{Environment, Moment, Runtime, Variable, Variables, substitute, substitute_with};
use wackchatter_story::markdown::{Block, Ink, Words, read};
use wackchatter_story::palette::Palette;
use wackchatter_story::preset::Preset;
use wackchatter_story::random::Random;
use wackchatter_story::regex::{Macros, Patterns, Script, escape, run};

/// Asks every question in a file, and shows the first few answers that differ.
fn ask(name: &str, answers: &str, mut check: impl FnMut(&Value) -> Result<(), String>) {
    let answers: Vec<Value> = serde_json::from_str(answers).unwrap();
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
    ask("texts", include_str!("answers/speech.json"), |answer| {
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
    ask("messages", include_str!("answers/markdown.json"), |answer| {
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
    ask("colours", include_str!("answers/colors.json"), |answer| {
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
    ask("portraits", include_str!("answers/palettes.json"), |answer| {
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
    ask("macros", include_str!("answers/macros.json"), |answer| {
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
    ask("cards", include_str!("answers/intros.json"), |answer| {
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
    ask("scripts", include_str!("answers/regex.json"), |answer| {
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
    ask("presets", include_str!("answers/presets.json"), |answer| {
        let preset = Preset::read(answer["raw"].clone()).unwrap();
        let read: Value = serde_json::from_str(&preset.to_json()).unwrap();
        same(&answer["raw"].to_string(), &js::stringify(&read).as_str(), &text(answer, "read"))
    });
}
