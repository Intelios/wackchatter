//! More people for the made-up library, for whatever shows many of them at once.

use std::path::Path;

use rusqlite::Connection;
use serde_json::json;
use wackchatter_story::card::Card;
use wackchatter_story::chat::{Chat, Message, Swipe};

use super::{START, chat, date, portrait};
use crate::{Error, Result, chats, png};

/// Somebody, how many messages there are with them, what they say, and the colours of their portrait. Nobody has
/// talked yet to those with none.
struct Villager {
    name: &'static str,
    messages: usize,
    says: &'static str,
    about: &'static str,
    face: [[u8; 3]; 3],
}

const VILLAGE: [Villager; 9] = [
    Villager {
        name: "Fenna Moor",
        messages: 84,
        says: "\"That loaf isn’t for you,\" Fenna says without turning round. \"The one behind it is.\"",
        about: "Bakes for the village, and knows who is awake.",
        face: [[214, 122, 74], [66, 26, 30], [246, 206, 170]],
    },
    Villager {
        name: "Dagny Holt",
        messages: 41,
        says: "*Dagny tilts her head.* \"Say the word again. Slower.\"",
        about: "Collects words nobody uses.",
        face: [[146, 98, 196], [38, 22, 66], [226, 204, 236]],
    },
    Villager {
        name: "Bettina Crane",
        messages: 29,
        says: "\"Stand where I can see you. Not under the hook.\"",
        about: "Runs the only crane on the quay.",
        face: [[206, 176, 66], [58, 46, 20], [238, 214, 176]],
    },
    Villager {
        name: "Emil and the dog",
        messages: 63,
        says: "\"He says no,\" says Emil. \"The dog, I mean. The dog says no.\"",
        about: "One of them does the talking.",
        face: [[70, 156, 168], [18, 46, 58], [224, 212, 196]],
    },
    Villager {
        name: "Corin Ash",
        messages: 18,
        says: "\"This street was here on Tuesday.\"",
        about: "Draws maps of places that move.",
        face: [[86, 164, 92], [22, 52, 34], [218, 210, 178]],
    },
    Villager {
        name: "Hester Quill",
        messages: 0,
        says: "\"I’ve signed it for you already. You have a lovely hand.\"",
        about: "Forges letters nobody asked for.",
        face: [[92, 110, 196], [24, 28, 66], [220, 214, 232]],
    },
    Villager {
        name: "Aldous Finch",
        messages: 0,
        says: "",
        about: "Counts gulls, and rounds up.",
        face: [[196, 164, 62], [60, 50, 26], [232, 210, 170]],
    },
    Villager {
        name: "Ivo Marsh",
        messages: 0,
        says: "\"There’s a way through. I’d rather not say it out loud.\"",
        about: "Knows the way through the reeds.",
        face: [[130, 150, 72], [36, 46, 26], [214, 200, 160]],
    },
    Villager {
        name: "Wilhelmina Tack",
        messages: 0,
        says: "\"Hold still. What is it you can’t carry?\"",
        about: "Sews pockets.",
        face: [[204, 88, 124], [66, 24, 44], [246, 208, 214]],
    },
];

/// Adds them to a made-up library.
pub fn village(root: &Path) -> Result<()> {
    let mut list: Vec<Chat> = Vec::new();
    for Villager { name, messages, says, about, face } in VILLAGE {
        let file = format!("{name}.png");
        let path = root.join("characters").join(&file);
        let card = json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {
                "name": name, "description": about, "personality": "", "scenario": "", "first_mes": says,
                "mes_example": "", "creator_notes": about, "creator": "WackChatter", "tags": ["made up"], "extensions": {}
            }
        });
        let card = Card::read(card).map_err(|why| Error::damaged(&path, why))?;
        let picture = png::write_card(&portrait(400, 600, face), &card.to_json(false), &card.to_json(true));
        std::fs::write(&path, picture.map_err(Error::file(&path))?).map_err(Error::file(&path))?;
        if messages > 0 {
            // It begins and ends with them.
            let said = (0..messages).map(|at| {
                let yours = at % 2 == 1 && at + 1 < messages;
                let (who, words) = if yours { ("Sam", "\"Go on.\"") } else { (name, says) };
                Message::new(format!("{name}-{at}"), who, yours, Swipe::new(words, date(START)))
            });
            list.push(chat(&format!("with-{}", list.len()), "New chat", &file, "sam", said.collect()));
        }
    }
    let mut database = Connection::open(root.join("chats.db"))?;
    let transaction = database.transaction()?;
    for chat in &list {
        chats::insert(&transaction, chat)?;
    }
    transaction.commit()?;
    database.close().map_err(|(_, error)| Error::from(error))
}
