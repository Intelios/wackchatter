//! What 4.0 sends, beside what 3.3 sends for the same chat.
//!
//! `tools/answers/run.ts` put made-up chats, cards and presets through 3.3's own code and wrote
//! down each request. Here the same prompt, settings, connection and model go through this engine
//! and WackCore. The two have to be the same but for the changes [`expected`] makes, each of which
//! is there because a provider refuses or ignores what 3.3 sends it.
//!
//! `cargo test -p wackchatter-engine --test requests -- --nocapture` says how often each came up.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use wackchatter_engine::model::{Ask, Model, replies};
use wackchatter_library::Connection;
use wackchatter_story::chat::{self, Swipe};
use wackchatter_story::preset::{Effort, Preset};
use wackchatter_story::prompt::{Kind, Message, Role, cache_marks, marks_end};
use wackcore::Keep;

/// What a model is sent for min, low, medium, high and max.
type Levels = [&'static str; 5];

const FIVE: Levels = ["low", "low", "medium", "high", "max"];
/// The levels every model that has any takes.
const THREE: Levels = ["low", "low", "medium", "high", "high"];
const NO_MEDIUM: Levels = ["low", "low", "low", "high", "max"];
const XHIGH: Levels = ["low", "low", "medium", "high", "xhigh"];
const MINIMAL: Levels = ["minimal", "low", "medium", "high", "high"];

#[derive(Clone, Copy)]
enum Thinks {
    /// Bought by the token, which is all 3.3 knows for Claude.
    ByTheToken,
    ByLevel(Levels),
    Never,
}

/// Which sampling settings a model takes.
#[derive(Clone, Copy)]
enum Takes {
    All,
    NoPenalties,
    /// Temperature up to 1, or top-p. While it thinks, neither.
    OneOfTwo,
    /// None at all. A seed is only a hint and may stay.
    Seed,
}

/// Where in a conversation a system message can stay one.
#[derive(Clone, Copy, PartialEq)]
enum Instructs {
    Anywhere,
    /// Straight before a reply. Anywhere else the request is refused.
    BeforeReply,
    /// Ahead of everything. Later ones would be moved there, and take the cache with them.
    AtStart,
    /// The same, and only the last of those is read, so they go as one.
    AsOne,
}

/// Each model asked about, by its maker's own documentation.
fn rules(host: &str, model: &str) -> (Thinks, Takes, Instructs) {
    use Instructs::{Anywhere, AsOne, AtStart, BeforeReply};
    use Takes::{All, NoPenalties, OneOfTwo, Seed};
    use Thinks::{ByLevel, ByTheToken, Never};
    match (host, model) {
        ("openrouter.ai", "anthropic/claude-haiku-4.5") => (ByTheToken, OneOfTwo, AtStart),
        ("openrouter.ai", "anthropic/claude-sonnet-4.6") => (ByLevel(FIVE), OneOfTwo, AtStart),
        ("openrouter.ai", "anthropic/claude-opus-4.7" | "anthropic/claude-sonnet-5") => (ByLevel(FIVE), Seed, AtStart),
        ("openrouter.ai", model) if model.starts_with("anthropic/") => (ByLevel(FIVE), Seed, BeforeReply),
        ("proxy.example", "claude-opus-5-5") => (ByLevel(THREE), Seed, AtStart),
        ("proxy.example", "claude-sonnet-4-5") => (ByLevel(THREE), OneOfTwo, AtStart),
        ("openrouter.ai", "google/gemini-3.5-flash") => (ByLevel(MINIMAL), All, Anywhere),
        ("openrouter.ai", "google/gemini-3.8-flash") => (ByLevel(THREE), NoPenalties, Anywhere),
        ("generativelanguage.googleapis.com", "gemini-2.5-flash") => (ByLevel(THREE), All, AsOne),
        ("generativelanguage.googleapis.com", "gemini-3.5-flash") => (ByLevel(MINIMAL), All, AsOne),
        ("generativelanguage.googleapis.com", "gemini-3.8-flash") => (ByLevel(THREE), NoPenalties, AsOne),
        ("openrouter.ai", "deepseek/deepseek-v4.1-flash" | "moonshotai/kimi-k3") | ("api.deepseek.com", _) => {
            (ByLevel(NO_MEDIUM), All, Anywhere)
        }
        ("api.moonshot.ai", _) => (ByLevel(NO_MEDIUM), Seed, Anywhere),
        ("openrouter.ai", "openai/gpt-5.6-sol") => (ByLevel(FIVE), Seed, Anywhere),
        ("api.openai.com", "gpt-5.6") => (ByLevel(XHIGH), Seed, Anywhere),
        ("api.openai.com", "gpt-4.1") | ("openrouter.ai", "gryphe/mythomax-l2-13b") => (Never, All, Anywhere),
        ("api.x.ai", _) => (ByLevel(XHIGH), NoPenalties, Anywhere),
        _ => (ByLevel(THREE), All, Anywhere),
    }
}

/// A request being changed, and why.
struct Changed {
    body: Map<String, Value>,
    why: Vec<&'static str>,
}

impl Changed {
    fn because(&mut self, why: &'static str, change: impl FnOnce(&mut Map<String, Value>)) {
        let before = self.body.clone();
        change(&mut self.body);
        if self.body != before {
            self.why.push(why);
        }
    }
}

fn set(fields: &mut Map<String, Value>, key: &str, value: Option<impl Into<Value>>) {
    match value {
        Some(value) => drop(fields.insert(key.into(), value.into())),
        None => drop(fields.remove(key)),
    }
}

/// 3.3's request with everything changed that 4.0 means to change.
fn expected(case: &Value) -> Changed {
    let model = case["model"].as_str().unwrap();
    let host = case["connection"]["baseUrl"].as_str().unwrap().split('/').nth(2).unwrap();
    let (thinks, takes, instructs) = rules(host, model);
    let (router, openai) = (host == "openrouter.ai", host == "api.openai.com");
    let google = instructs == Instructs::AsOne;
    let preset = &case["preset"];
    let effort = case["effort"].as_str().or(preset["reasoning_effort"].as_str()).unwrap();
    let asked = ["min", "low", "medium", "high", "max"].iter().position(|word| *word == effort);
    let mut changed = Changed { body: case["body"].as_object().unwrap().clone(), why: Vec::new() };

    changed.because("OpenRouter counts tokens without being asked", |body| set(body, "usage", None::<Value>));
    changed.because("every other server is asked to, unless told not to", |body| {
        if !router && case["connection"]["reportUsage"] != false {
            body.insert("stream_options".into(), json!({ "include_usage": true }));
        }
    });
    changed.because("thinking is asked for by a level the model has", |body| {
        let level = match thinks {
            Thinks::ByTheToken => return,
            Thinks::ByLevel(levels) => asked.map(|word| levels[word]),
            Thinks::Never => None,
        };
        if router {
            let reasoning = body["reasoning"].as_object_mut().unwrap();
            reasoning.remove("max_tokens");
            set(reasoning, "effort", level);
        } else if !google {
            set(body, "reasoning_effort", level);
        } else if model != "gemini-2.5-flash" {
            set(body["extra_body"]["google"]["thinking_config"].as_object_mut().unwrap(), "thinking_level", level);
        }
    });
    changed.because("settings the model refuses are left out", |body| {
        let six = ["temperature", "top_p", "top_k", "min_p", "top_a", "repetition_penalty"];
        let penalties = ["frequency_penalty", "presence_penalty"];
        let gone: Vec<&str> = match takes {
            Takes::All => Vec::new(),
            Takes::NoPenalties => penalties.into(),
            Takes::Seed => [&six[..], &penalties].concat(),
            Takes::OneOfTwo if asked.is_some() => six.into(),
            Takes::OneOfTwo => {
                let temperature = body["temperature"].as_f64().unwrap();
                if temperature > 1.0 {
                    body.insert("temperature".into(), json!(1));
                }
                // The one that was changed is the one that was meant.
                vec![if temperature >= 1.0 && body["top_p"] != 1 { "temperature" } else { "top_p" }]
            }
        };
        gone.iter().for_each(|key| drop(body.remove(*key)));
    });
    changed.because("no reply is capped, whatever its preset says", |body| drop(body.remove("max_tokens")));
    changed.because("where somebody else would cap a reply, all the model can write is asked for", |body| {
        let most = match model {
            "anthropic/claude-haiku-4.5" | "claude-sonnet-4-5" => 64_000,
            _ if model.contains("claude") => 128_000,
            _ if host == "api.deepseek.com" => 393_216,
            _ => return,
        };
        body.insert("max_tokens".into(), json!(most));
    });
    changed.because("thinking is bought by the token as if a reply had room for 32,000", |body| {
        if let (Thinks::ByTheToken, Some(word)) = (&thinks, asked) {
            body["reasoning"]["max_tokens"] = json!([1_024, 3_200, 8_000, 16_000, 30_400][word]);
        }
    });
    changed.because("OpenAI finds a chat's cache by a key", |body| {
        if openai {
            body.insert("prompt_cache_key".into(), json!("chat-1"));
        }
    });
    changed.because("system messages go where the provider reads them", |body| {
        let apart = google || model.contains("claude") || model.contains("gemini");
        let messages = body["messages"].as_array_mut().unwrap();
        place(messages, instructs, apart);
    });
    // What OpenRouter would do to a chat on its way to Claude, done so that Claude's cache holds.
    let claude = router && model.starts_with("anthropic/");
    changed.because("names are part of the text for Claude", |body| {
        for message in body["messages"].as_array_mut().unwrap().iter_mut().filter(|_| claude) {
            if let Some(Value::String(name)) = message.as_object_mut().unwrap().remove("name") {
                let words = json!(format!("{name}: {}", text(message)));
                let marked = message["content"].is_array();
                *(if marked { &mut message["content"][0]["text"] } else { &mut message["content"] }) = words;
            }
        }
    });
    changed.because("the person opens a chat with Claude, so that a greeting stays the character's", |body| {
        let messages = body["messages"].as_array_mut().unwrap();
        let first = messages.iter().position(|message| message["role"] != "system");
        if let Some(first) = first.filter(|first| claude && messages[*first]["role"] == "assistant") {
            messages.insert(first, json!({ "role": "user", "content": "Let's get started." }));
        }
    });
    changed.because("what one speaker says in a row is one message to Claude", |body| {
        if claude {
            join(body["messages"].as_array_mut().unwrap());
        }
    });
    changed
}

fn join(messages: &mut Vec<Value>) {
    let parts = |message: &Value| match &message["content"] {
        Value::Array(parts) => parts.clone(),
        words => vec![json!({ "type": "text", "text": words })],
    };
    let mut at = 1;
    while at < messages.len() {
        let role = &messages[at]["role"];
        if *role == messages[at - 1]["role"] && role != "system" {
            let both = [parts(&messages[at - 1]), parts(&messages[at])].concat();
            messages[at - 1]["content"] = json!(both);
            messages.remove(at);
        } else {
            at += 1;
        }
    }
}

/// `apart` is for a model whose instructions aren't part of the conversation: it needs somebody to
/// say something.
fn place(messages: &mut Vec<Value>, instructs: Instructs, apart: bool) {
    let system = |message: &Value| message["role"] == "system";
    let mut opening = messages.iter().take_while(|message| system(message)).count();
    if apart && opening == messages.len() {
        opening -= 1;
        messages[opening]["role"] = json!("user");
    }
    let mut at = opening;
    while at < messages.len() {
        let together = messages[at..].iter().take_while(|message| system(message)).count();
        let before = messages.get(at.wrapping_sub(1)).map(|message| message["role"].clone());
        let stays = match instructs {
            Instructs::Anywhere => true,
            Instructs::BeforeReply => {
                before == Some(json!("user"))
                    && messages.get(at + together).is_none_or(|next| next["role"] == "assistant")
            }
            Instructs::AtStart | Instructs::AsOne => false,
        };
        if !stays {
            messages[at..at + together].iter_mut().for_each(|message| message["role"] = json!("user"));
        }
        at += together.max(1);
    }
    if instructs == Instructs::AsOne && opening > 0 {
        let said = |message: Value| match message["name"].as_str() {
            Some(name) => format!("{name}: {}", text(&message)),
            None => text(&message).to_owned(),
        };
        let said: Vec<String> = messages.drain(..opening).map(said).collect();
        messages.insert(0, json!({ "role": "system", "content": said.join("\n\n") }));
    }
}

/// A message's words, marked for the cache or not.
fn text(message: &Value) -> &str {
    message["content"].as_str().or(message["content"][0]["text"].as_str()).unwrap()
}

/// What the engine makes of the same prompt and settings.
fn ours(case: &Value) -> Value {
    let connection = Connection::read(&case["connection"]).unwrap();
    let model = Model::new(&connection, None, case["model"].as_str().unwrap()).unwrap();
    let model = model.with_effort(case["effort"].as_str().and_then(Effort::read));
    let preset = Preset::read(case["preset"].clone()).unwrap();
    let messages = case["body"]["messages"].as_array().unwrap();
    let prompt = messages.iter().zip(case["origins"].as_array().unwrap()).map(|(message, from)| Message {
        role: match message["role"].as_str().unwrap() {
            "system" => Role::System,
            "user" => Role::User,
            _ => Role::Assistant,
        },
        text: text(message).to_owned(),
        name: message["name"].as_str().map(str::to_owned),
        from: from.as_array().unwrap().iter().map(|from| from.as_str().unwrap().to_owned()).collect(),
    });
    let prompt: Vec<Message> = prompt.collect();
    // Who wrote each message, and which request each of its takes came from.
    let chat = case["chat"].as_array().unwrap().iter().map(|message| {
        let takes = message[1].as_array().unwrap().iter().map(|id| {
            let mut take = Swipe::new("x", "");
            take.set_extra("generation_id", id.clone());
            take
        });
        let mut takes = takes.collect::<Vec<_>>().into_iter();
        let first = takes.next().unwrap_or_default();
        let mut message = chat::Message::new("m", "", message[0] == true, first);
        takes.for_each(|take| message.push(take));
        message
    });
    let kind = match case["mode"].as_str().unwrap() {
        "send" => Kind::Send,
        "swipe" => Kind::Swipe,
        "regenerate" => Kind::Regenerate,
        "continue" => Kind::Continue,
        _ => Kind::Impersonate,
    };
    let marks = cache_marks(&prompt, marks_end(kind, &chat.collect::<Vec<_>>()));
    let outgoing = model.ask(
        &prompt,
        &Ask {
            preset: &preset,
            replies: replies(kind, &preset),
            marks: &marks,
            keep: Keep::FiveMinutes,
            conversation: "chat-1",
        },
    );
    model.body(&outgoing)
}

#[test]
fn a_chat_is_sent_as_3_3_sends_it() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("answers/requests.json")).unwrap();
    let mut wrong = Vec::new();
    let mut why: BTreeMap<&str, usize> = BTreeMap::new();
    let mut marked = 0;
    for (index, case) in cases.iter().enumerate() {
        let theirs = expected(case);
        theirs.why.iter().for_each(|reason| *why.entry(reason).or_default() += 1);
        marked += usize::from(case["body"].to_string().contains("cache_control"));
        let (theirs, ours) = (theirs.body, ours(case));
        let ours = ours.as_object().unwrap();
        for key in theirs.keys().chain(ours.keys().filter(|key| !theirs.contains_key(*key))) {
            let (their, our) = (theirs.get(key), ours.get(key));
            if their != our {
                let place =
                    format!("{index}: {} at {}, {}", case["model"], case["connection"]["baseUrl"], case["mode"]);
                wrong.push(format!("{place}\n  {key}, 3.3: {}\n  {key}, 4.0: {}", json!(their), json!(our)));
            }
        }
    }
    println!("{} requests, {marked} with marks for the cache. Changed on purpose:", cases.len());
    why.iter().for_each(|(reason, times)| println!("  {times:4}  {reason}"));
    assert!(marked > 100, "too few of these chats say anything about the cache");
    assert!(wrong.is_empty(), "{} differences:\n{}", wrong.len(), wrong[..wrong.len().min(6)].join("\n"));
}
