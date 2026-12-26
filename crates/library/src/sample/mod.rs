//! A made-up library: people who don't exist, saying things nobody said.
//!
//! Tests, screenshots and benchmarks need chats that use every kind of formatting and chats of
//! every length, and nobody's real ones belong in this repository.

mod arena;
mod long;
mod preset;
mod village;

use std::fs;
use std::path::Path;

use rusqlite::Connection;
use serde_json::{Value, json};
use wackchatter_story::card::Card;
use wackchatter_story::chat::{Chat, Message, Sender, Swipe};
use wackchatter_story::js::date;
use wackchatter_story::preset::Preset;

pub use self::arena::{arena, endless_arena};
pub use self::preset::{LONG_EVENINGS, preset};
pub use self::village::village;
use crate::{Error, Library, Result, backup, chats, png};

/// A chat with the formatting a chat usually has.
pub const LAMP_ROOM: &str = "lamp-room";
/// A chat with all the rest of it, spoken in a gradient, and a very long message of yours.
pub const FERRY_LOG: &str = "ferry-log";
/// A chat nobody has answered in yet. Its greeting has notes, and others to choose from.
pub const FORM: &str = "the-form";
/// As long as a long chat gets: 600 messages.
pub const LONG: &str = "long-watch";
/// A lorebook of its own, which nothing in the library uses.
pub const CAUSEWAY: &str = "The causeway";
/// Longer than any chat gets: 10,000 messages.
pub const ENDLESS: &str = "endless-watch";

const MIRA: &str = "Mira Vale.png";
const ORSOLYA: &str = "Orsolya Reed.png";
const ARCHIVIST: &str = "The Archivist.png";

/// 3 October 2026, a quarter past eight in the evening.
const START: i64 = 1_791_058_500_000;

/// Writes the library into `root`, which has to be new or empty. `endless` adds the chat of 10,000
/// messages, which takes a moment to write.
pub fn write(root: &Path, endless: bool) -> Result<Library> {
    let folder = |name: &str| {
        let path = root.join(name);
        fs::create_dir_all(&path).map_err(Error::file(&path)).map(|()| path)
    };
    let save = |path: &Path, bytes: &[u8]| fs::write(path, bytes).map_err(Error::file(path));

    let (characters, small_hours) = (folder("characters")?, folder("characters/Small hours")?);
    for (folder, file, card, face) in [
        (&characters, MIRA, mira(), [[226, 138, 58], [86, 42, 74], [250, 214, 150]]),
        (&characters, ORSOLYA, orsolya(), [[36, 128, 142], [18, 40, 70], [196, 232, 226]]),
        (&small_hours, ARCHIVIST, archivist(), [[126, 122, 128], [44, 44, 50], [206, 202, 196]]),
    ] {
        let card = Card::read(card).map_err(|why| Error::damaged(&folder.join(file), why))?;
        let picture = portrait(256, 384, face);
        let path = folder.join(file);
        let picture = png::write_card(&picture, &card.to_json(false), &card.to_json(true));
        save(&path, &picture.map_err(Error::file(&path))?)?;
    }

    let personas = folder("personas")?;
    let faces = folder("personas/avatars")?;
    for (id, persona, face) in [
        (
            "sam",
            json!({ "name": "Sam", "description": "Sam rows out with the post twice a week.", "avatar": "sam.png" }),
            Some([[74, 118, 196], [28, 34, 78], [212, 222, 244]]),
        ),
        (
            "wren",
            json!({ "name": "Wren", "description": "Sam's sister. Small, quick, unafraid.", "avatar": "wren.png" }),
            Some([[168, 76, 140], [52, 24, 66], [246, 206, 226]]),
        ),
        ("nobody", json!({ "name": "Nobody in particular", "description": "", "avatar": null }), None),
    ] {
        let text = serde_json::to_string_pretty(&persona).unwrap_or_default();
        save(&personas.join(format!("{id}.json")), text.as_bytes())?;
        if let Some(face) = face {
            save(&faces.join(format!("{id}.png")), &portrait(192, 192, face))?;
        }
    }

    let causeway = serde_json::to_string_pretty(&causeway()).unwrap_or_default();
    save(&folder("lorebooks")?.join(format!("{CAUSEWAY}.json")), causeway.as_bytes())?;
    save(&folder("backgrounds")?.join("harbour.png"), &harbour(640, 360))?;
    let long_evenings = Preset::read(preset()).unwrap_or_default();
    save(&folder("presets")?.join(format!("{LONG_EVENINGS}.json")), long_evenings.to_json().as_bytes())?;
    save(&root.join("settings.json"), serde_json::to_string_pretty(&settings()).unwrap_or_default().as_bytes())?;

    let mut database = Connection::open(root.join("chats.db"))?;
    database.execute_batch(chats::TABLES)?;
    let mut list = vec![lamp_room(), ferry_log(), long::watch(LONG, "The long watch", ORSOLYA, 600), quiet()];
    if endless {
        list.push(long::watch(ENDLESS, "The endless watch", ARCHIVIST, 10_000));
    }
    let transaction = database.transaction()?;
    for chat in &list {
        chats::insert(&transaction, chat)?;
    }
    transaction.commit()?;
    database.close().map_err(|(_, error)| error)?;
    backup::stamp(root, &backup::Stamp { made: backup::now(), ..Default::default() })?;
    Library::open(root)
}

fn settings() -> Value {
    let script = |id: &str, name: &str, find: &str, replace: &str, placement: Value| {
        json!({
            "id": id, "scriptName": name, "findRegex": find, "replaceString": replace, "trimStrings": [],
            "placement": placement, "disabled": false, "markdownOnly": true, "promptOnly": false, "runOnEdit": true,
            "substituteRegex": 1, "minDepth": null, "maxDepth": null
        })
    };
    json!({
        "settingsRevision": 1,
        "background": "user:harbour.png",
        "backgroundBlur": 8,
        "backgroundDim": 0.55,
        "presetId": LONG_EVENINGS,
        "personaId": "sam",
        "revealReplies": "finished",
        "dialogueColors": {
            "enabled": true,
            "characters": {
                ORSOLYA: { "aura": "gradient", "dialogue": "gradient", "source": "custom", "colors": ["#38c6d9", "#b48cf2"] },
                ARCHIVIST: "#c8b48a"
            },
            "personas": { "wren": { "aura": "single", "dialogue": "solid", "source": "portrait" } }
        },
        "regexScripts": [
            script("tags", "Hide status tags", "/<status>[\\s\\S]*?<\\/status>\\s*/g", "", json!([2])),
            script("speaker", "Hide speaker tags", "^\\[({{char}}|{{user}})\\]:\\s?", "", json!([1, 2])),
        ],
        "variables": {}
    })
}

/// A lorebook as SillyTavern writes one, with an entry of every kind.
fn causeway() -> Value {
    let entry = |uid: u32, comment: &str, key: &[&str], content: &str, more: Value| {
        let mut entry = json!({
            "uid": uid, "key": key, "keysecondary": [], "comment": comment, "content": content, "constant": false,
            "vectorized": false, "selective": true, "selectiveLogic": 0, "addMemo": true, "order": 100,
            "position": 0, "disable": false, "excludeRecursion": false, "preventRecursion": false,
            "delayUntilRecursion": false, "probability": 100, "useProbability": true, "depth": 4, "group": "",
            "groupOverride": false, "groupWeight": 100, "scanDepth": null, "caseSensitive": null,
            "matchWholeWords": null, "useGroupScoring": null, "automationId": "", "role": null, "sticky": 0,
            "cooldown": 0, "delay": 0, "displayIndex": uid
        });
        for (key, value) in more.as_object().into_iter().flatten() {
            entry[key] = value.clone();
        }
        entry
    };
    let entries = [
        entry(
            0,
            "The causeway",
            &["causeway", "/cross(es|ing)?/i"],
            "It is dry for three hours, twice a day. Nobody runs on it.",
            json!({}),
        ),
        entry(
            1,
            "Tide tables",
            &["tide", "tides"],
            "They hang by every door in the village, and are wrong by ten minutes.",
            json!({ "keysecondary": ["high", "spring"], "order": 40 }),
        ),
        entry(
            2,
            "What everyone knows",
            &[],
            "The light has never once gone out.",
            json!({ "constant": true, "position": 4, "depth": 2, "role": 0 }),
        ),
        entry(
            3,
            "The old ferry",
            &["old ferry"],
            "It lies under the third marker. On a clear day you can see the rail.",
            json!({ "disable": true }),
        ),
    ];
    let entries: serde_json::Map<_, _> = entries.into_iter().map(|entry| (entry["uid"].to_string(), entry)).collect();
    json!({ "entries": entries })
}

/// What a card says first: the takes on the first message of a chat with it.
fn greetings(mut chat: Chat) -> (Option<String>, Vec<String>) {
    let greetings = chat.messages.swap_remove(0);
    let mut greetings = greetings.swipes().iter().map(|swipe| swipe.text.clone());
    (greetings.next(), greetings.collect())
}

fn mira() -> Value {
    let (first, others) = greetings(lamp_room());
    json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {
            "name": "Mira Vale",
            "description": "{{char}} keeps the Candlewick Light: fifty feet of stairs, one lamp, and a gate that sticks.",
            "personality": "Dry, practical, kinder than she lets on. Gets calmer as things get worse.",
            "scenario": "An evening visit to the lighthouse, on a night when the gate was open.",
            "first_mes": first,
            "alternate_greetings": others,
            "mes_example": "<START>\n{{user}}: Is it haunted?\n{{char}}: \"It's *damp*. People mix the two up.\"",
            "creator_notes": "Keeper of the Candlewick Light, and the last person who believes the sea keeps its promises.\n\nBest played slowly, after dark. **She will offer tea.**",
            "creator": "WackChatter",
            "character_version": "1.2",
            "tags": ["made up", "lighthouse", "slow burn"],
            "extensions": {}
        }
    })
}

fn orsolya() -> Value {
    json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {
            "name": "Orsolya Reed",
            "description": "{{char}} captains the night ferry and has never once been early.",
            "personality": "Loud, generous, superstitious about whistling.",
            "scenario": "The night ferry, somewhere past the last buoy.",
            "creator_notes": "Captain of the night ferry. Do not whistle.",
            "creator": "WackChatter",
            "tags": ["made up", "ferry"],
            "extensions": {}
        }
    })
}

/// All that can be on a card: sections of its own, notes that list its greetings, a changelog and a
/// lorebook.
fn archivist() -> Value {
    let (first, others) = greetings(quiet());
    let entry = |id: u32, comment: &str, keys: &[&str], content: &str| {
        json!({
            "id": id, "keys": keys, "secondary_keys": [], "comment": comment, "content": content, "constant": false,
            "selective": true, "insertion_order": 100, "enabled": true, "position": "before_char", "use_regex": true,
            "extensions": { "position": 0, "probability": 100, "useProbability": true, "depth": 4, "selectiveLogic": 0, "display_index": id }
        })
    };
    json!({
        "spec": "chara_card_v3",
        "spec_version": "3.0",
        "data": {
            "name": "The Archivist",
            "description": "Files the hours nobody remembers.\n\n## Appearance\nGrey gloves, a grey coat, ink to the elbows. Nobody has seen both hands at once.\n\n## Manner\nAs polite as a closed door. Never asks a question whose answer is already on file.\n\n## The archive\nFour floors down, and warmer the further you go. {{user}} has a drawer.",
            "personality": "Patient. Exact. A little lonely.",
            "scenario": "The reading room, at an hour that isn't on the clock.",
            "first_mes": first,
            "alternate_greetings": others,
            "mes_example": "<START>\n{{user}}: Whose handwriting is this?\n{{char}}: \"Yours. *Will* be.\"",
            "creator_notes": "Three ways in:\n1. The form, and what it asks\n2. A drawer that was yours\n3. After closing time",
            "updates": [
                { "label": "1.2", "text": "A third way in, **after closing time**." },
                { "label": "1.1", "text": "The gloves are grey now, and so is the coat." },
                { "text": "The first version." }
            ],
            "character_book": {
                "name": "The archive's index",
                "extensions": {},
                "entries": [
                    entry(0, "Drawers", &["drawer", "drawers"], "Every drawer has a name on it. Some of the names are still to be born."),
                    entry(1, "The stove", &["stove"], "It burns receipts, and only receipts."),
                ]
            },
            "character_version": "1.2",
            "tags": ["made up", "archive"],
            "extensions": {}
        }
    })
}

/// A face, more or less: a pale round shape on a two-coloured ground, lit from the upper left.
fn portrait(width: u32, height: u32, [light, dark, face]: [[u8; 3]; 3]) -> Vec<u8> {
    let (w, h) = (f64::from(width), f64::from(height));
    png::picture::<3>(width, height, |x, y| {
        let (x, y) = (f64::from(x) / w, f64::from(y) / h);
        let ground = (x * 0.35 + y * 0.75).clamp(0.0, 1.0);
        let head = 1.0 - (((x - 0.5) / 0.24).powi(2) + ((y - 0.3) * h / w / 0.3).powi(2)).sqrt();
        let body = 1.0 - (((x - 0.5) / 0.46).powi(2) + ((y - 1.0) / 0.5).powi(2)).sqrt();
        let edge = |distance: f64| (distance * 14.0).clamp(0.0, 1.0);
        let shade = 1.0 - (x - 0.38).max(0.0) * 0.9;
        std::array::from_fn(|i| {
            let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
            let ground = mix(f64::from(light[i]), f64::from(dark[i]), ground);
            let coat = mix(f64::from(dark[i]), f64::from(light[i]), 0.35) * shade;
            let with_body = mix(ground, coat, edge(body));
            mix(with_body, f64::from(face[i]) * shade, edge(head)) as u8
        })
    })
}

/// A harbour at dusk, as far as three bands and a few lights go.
fn harbour(width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (f64::from(width), f64::from(height));
    png::picture::<3>(width, height, |x, y| {
        let (x, y) = (f64::from(x) / w, f64::from(y) / h);
        let sky = (y / 0.62).min(1.0);
        let light = |cx: f64, cy: f64| (-(((x - cx) * w / h).powi(2) + (y - cy).powi(2)) * 900.0).exp();
        let glow = light(0.2, 0.56) + light(0.47, 0.58) + light(0.71, 0.54) + light(0.86, 0.6);
        let water = if y > 0.62 { ((y * 90.0 + (x * 14.0).sin() * 1.6).sin() * 0.5 + 0.5) * 14.0 } else { 0.0 };
        let base =
            if y > 0.62 { [16.0, 28.0, 52.0] } else { [40.0 + 150.0 * sky, 44.0 + 66.0 * sky, 92.0 + 20.0 * sky] };
        std::array::from_fn(|i| (base[i] + water + glow * [255.0, 190.0, 110.0][i]).clamp(0.0, 255.0) as u8)
    })
}

fn chat(id: &str, title: &str, character: &str, persona: &str, messages: Vec<Message>) -> Chat {
    let last = messages.last().map_or(START, |_| START + 60_000 * i64::try_from(messages.len()).unwrap_or(0));
    let metadata = json!({ "persona": persona, "memoryMode": "off", "variables": {} });
    Chat {
        id: id.into(),
        character: character.into(),
        title: title.into(),
        created: START,
        modified: last,
        revision: 1,
        metadata: metadata.as_object().cloned().unwrap_or_default(),
        messages,
    }
}

/// A chat that has only just begun.
fn quiet() -> Chat {
    let mut greeting = Message::new(
        "form-0",
        "The Archivist",
        false,
        Swipe::new("The form is already on the desk. It has your name on it, {{user}}.", date(START)),
    );
    greeting.push_behind([
        Swipe::new("\"This one was yours,\" the Archivist says, and pulls the drawer all the way out.", date(START)),
        Swipe::new("The lamps go down one by one. Yours stays.", date(START)),
    ]);
    chat(FORM, "The form", ARCHIVIST, "nobody", vec![greeting])
}

fn lamp_room() -> Chat {
    chat(LAMP_ROOM, "The lamp room", MIRA, "wren", played("lamp", "Mira Vale", include_str!("lamp-room.txt")))
}

fn ferry_log() -> Chat {
    chat(FERRY_LOG, "The ferry's log", ORSOLYA, "wren", played("ferry", "Orsolya Reed", include_str!("ferry-log.txt")))
}

/// Reads a script: a line of `@@` starts a message, a further take on it, or its thinking. The
/// first take is the one that shows.
fn played(id: &str, character: &str, source: &str) -> Vec<Message> {
    let mut messages: Vec<Message> = Vec::new();
    let mut thinking = String::new();
    let mut flags: Vec<&str> = Vec::new();

    for part in source.split("@@ ").skip(1) {
        let (head, body) = part.split_once('\n').unwrap_or((part, ""));
        let body = body.strip_suffix('\n').unwrap_or(body);
        let mut words = head.split(' ');
        let kind = words.next().unwrap_or_default();
        if kind == "thinking" {
            body.clone_into(&mut thinking);
            continue;
        }
        if kind != "text" {
            flags = words.collect();
        }
        // What was thought comes before what was said, so this message is still to come.
        if body.is_empty() {
            continue;
        }
        let find = |name: &str| flags.iter().find_map(|flag| flag.strip_prefix(name)?.strip_prefix('='));
        let count = messages.len();
        let mut swipe = Swipe::new(body, date(START + 97_000 * i64::try_from(count).unwrap_or(0)));
        if let Some(model) = find("model") {
            swipe.set_extra("model", model);
        }
        if let Some(tokens) = find("tokens").and_then(|tokens| tokens.parse::<u64>().ok()) {
            swipe.set_extra("token_count", tokens);
        }
        if !thinking.is_empty() {
            swipe.set_extra("reasoning", std::mem::take(&mut thinking));
        }
        if flags.contains(&"cut") {
            swipe.set_extra("truncated", true);
            swipe.set_extra("finish_reason", "length");
        }
        if flags.contains(&"filtered") {
            swipe.set_extra("finish_reason", "content_filter");
        }

        if kind == "swipe" {
            if let Some(message) = messages.last_mut() {
                message.push(swipe);
                message.select(0);
            }
            continue;
        }
        let yours = head.starts_with("you");
        let sender = find("as");
        let name = match sender {
            Some("wren") => "Wren",
            _ if yours => "Sam",
            _ => character,
        };
        let mut message = Message::new(format!("{id}-{count}"), name, yours, swipe);
        message.hidden = flags.contains(&"hidden");
        if yours {
            message.sender = sender.map_or(Sender::NotRecorded, |id| Sender::Persona(id.into()));
        }
        messages.push(message);
    }
    messages
}

#[cfg(test)]
mod tests;
