//! A made-up library: people who don't exist, saying things nobody said.
//!
//! Tests, screenshots and benchmarks need chats that use every kind of formatting and chats of
//! every length, and nobody's real ones belong in this repository.

mod long;
mod preset;

use std::fs;
use std::path::Path;

use rusqlite::{Connection, params};
use serde_json::{Value, json};
use wackchatter_story::card::Card;
use wackchatter_story::chat::{Chat, Message, Sender, Swipe};
use wackchatter_story::preset::Preset;

pub use self::preset::{LONG_EVENINGS, preset};
use crate::{Error, Library, Result, backup, png};

/// A chat with the formatting a chat usually has.
pub const LAMP_ROOM: &str = "lamp-room";
/// A chat with all the rest of it, spoken in a gradient, and a very long message of yours.
pub const FERRY_LOG: &str = "ferry-log";
/// As long as a long chat gets: 600 messages.
pub const LONG: &str = "long-watch";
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

    save(&folder("backgrounds")?.join("harbour.png"), &harbour(640, 360))?;
    let long_evenings = Preset::read(preset()).unwrap_or_default();
    save(&folder("presets")?.join(format!("{LONG_EVENINGS}.json")), long_evenings.to_json().as_bytes())?;
    save(&root.join("settings.json"), serde_json::to_string_pretty(&settings()).unwrap_or_default().as_bytes())?;

    let mut database = Connection::open(root.join("chats.db"))?;
    database.execute_batch(SCHEMA)?;
    let mut chats = vec![lamp_room(), ferry_log(), long::watch(LONG, "The long watch", ORSOLYA, 600), quiet()];
    if endless {
        chats.push(long::watch(ENDLESS, "The endless watch", ARCHIVIST, 10_000));
    }
    let transaction = database.transaction()?;
    for chat in &chats {
        insert(&transaction, chat)?;
    }
    transaction.commit()?;
    database.close().map_err(|(_, error)| error)?;
    backup::stamp(root, None)?;
    Library::open(root)
}

/// The two tables a transcript is read from, as 3.3 makes them.
const SCHEMA: &str = "
    CREATE TABLE chats (
        id TEXT PRIMARY KEY, character_id TEXT, kind TEXT NOT NULL DEFAULT 'direct', title TEXT NOT NULL,
        created INTEGER NOT NULL, modified INTEGER NOT NULL, revision INTEGER NOT NULL DEFAULT 0,
        save_token TEXT, metadata TEXT NOT NULL DEFAULT '{}');
    CREATE TABLE messages (
        chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, id TEXT NOT NULL, position INTEGER NOT NULL,
        name TEXT NOT NULL, is_user INTEGER NOT NULL, is_system INTEGER NOT NULL, hidden_by TEXT, persona_id TEXT,
        swipe_id INTEGER NOT NULL DEFAULT 0, swipes TEXT NOT NULL, swipe_info TEXT NOT NULL,
        PRIMARY KEY (chat_id, id)) WITHOUT ROWID;
    CREATE UNIQUE INDEX idx_messages_order ON messages(chat_id, position);
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    INSERT INTO meta VALUES ('schema_version', '18');";

fn insert(database: &Connection, chat: &Chat) -> Result<()> {
    database.prepare_cached("INSERT INTO chats VALUES (?, ?, 'direct', ?, ?, ?, ?, NULL, ?)")?.execute(params![
        chat.id,
        chat.character,
        chat.title,
        chat.created,
        chat.modified,
        chat.revision,
        Value::Object(chat.metadata.clone()).to_string()
    ])?;
    let mut query = database.prepare_cached("INSERT INTO messages VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?;
    for (position, message) in chat.messages.iter().enumerate() {
        let texts: Vec<_> = message.swipes().iter().map(|swipe| swipe.text.as_str()).collect();
        let info: Vec<_> = message.swipes().iter().map(|swipe| &swipe.info).collect();
        let sender = match &message.sender {
            Sender::NotRecorded => None,
            Sender::NoPersona => Some(""),
            Sender::Persona(id) => Some(id.as_str()),
        };
        query.execute(params![
            chat.id,
            message.id,
            i64::try_from(position).unwrap_or(i64::MAX),
            message.name,
            message.yours,
            message.hidden,
            message.hidden_by,
            sender,
            i64::try_from(message.selected()).unwrap_or(0),
            json!(texts).to_string(),
            json!(info).to_string(),
        ])?;
    }
    Ok(())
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

/// Her greetings are the takes on the first message of [`LAMP_ROOM`].
fn mira() -> Value {
    let greetings = lamp_room().messages.swap_remove(0);
    let mut greetings = greetings.swipes().iter().map(|swipe| swipe.text.as_str());
    let (first, others) = (greetings.next(), greetings.collect::<Vec<_>>());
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

fn archivist() -> Value {
    json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {
            "name": "The Archivist",
            "description": "Files the hours nobody remembers.",
            "creator_notes": "",
            "extensions": {}
        }
    })
}

/// A face, more or less: a pale round shape on a two-coloured ground, lit from the upper left.
fn portrait(width: u32, height: u32, [light, dark, face]: [[u8; 3]; 3]) -> Vec<u8> {
    let (w, h) = (f64::from(width), f64::from(height));
    png::picture(width, height, |x, y| {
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
    png::picture(width, height, |x, y| {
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

/// A moment, as 3.x writes them.
fn date(ms: i64) -> String {
    // Days since 1970 into a calendar date (Howard Hinnant's algorithm).
    let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:03}Z", rest % 1000)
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
    let greeting = Swipe::new("The form is already on the desk. It has your name on it, {{user}}.", date(START));
    chat("the-form", "The form", ARCHIVIST, "nobody", vec![Message::new("form-0", "The Archivist", false, greeting)])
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
