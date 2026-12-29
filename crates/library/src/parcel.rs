//! What a file is that somebody brings along. SillyTavern's kinds all end in `.json`, and a card is a
//! picture, so only what is inside says it.

use std::fs;
use std::io::BufReader;
use std::path::Path;

use serde_json::Value;
use wackchatter_story::card::Card;
use wackchatter_story::chat::Chat;
use wackchatter_story::js;
use wackchatter_story::preset::Preset;
use wackchatter_story::regex::Script;

use crate::backgrounds::is_picture;
use crate::png;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Parcel {
    Character,
    Chat,
    Preset,
    Lorebook,
    Scripts,
    /// Something to hang behind the chat.
    Picture,
    Unknown,
}

impl Parcel {
    /// What it is, and what it is called.
    pub fn of(path: &Path) -> (Self, String) {
        let stem = || path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let whole = || path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Somebody only holds them over the window yet, and a film may be among them. So nothing is read
        // that can't be one of ours, and of a picture only what is written beside it.
        if is_picture(whole()) {
            let card = fs::File::open(path).and_then(|file| png::read_card(&mut BufReader::new(file))).ok().flatten();
            let card = card.and_then(|text| Card::read(js::parse(js::trim(&text)).ok()?).ok());
            return match card {
                Some(card) => (Self::Character, card.name().to_owned()),
                None if path.is_file() => (Self::Picture, stem()),
                None => (Self::Unknown, whole()),
            };
        }
        let ours = path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("json"));
        let Some(text) = ours.then(|| fs::read_to_string(path).ok()).flatten() else {
            return (Self::Unknown, whole());
        };
        if let Ok(chat) = Chat::from_json(&text) {
            return (Self::Chat, chat.title);
        }
        let Ok(json) = js::parse(js::trim(&text)) else { return (Self::Unknown, whole()) };
        let mut n = 0;
        let scripts = Script::read_file(&json, || {
            n += 1;
            n.to_string()
        });
        let has = |key: &str, is: fn(&Value) -> bool| json.get(key).is_some_and(is);
        // Some wrap a preset, as cards are.
        let wrapped = json.get("data").is_some_and(|data| data.get("prompts").is_some_and(Value::is_array));
        if let Some(first) = scripts.first() {
            let more = scripts.len() - 1;
            let name = &first.script_name;
            (Self::Scripts, if more == 0 { name.clone() } else { format!("{name} and {more} more") })
        } else if has("prompts", Value::is_array) || has("prompt_order", Value::is_array) || wrapped {
            (Self::Preset, stem())
        } else if let Ok(card) = Card::read(json.clone()) {
            (Self::Character, card.name().to_owned())
        // A card with a book in it is a card, and a book is known by nothing but its entries.
        } else if has("entries", |all| all.is_object() || all.is_array()) {
            (Self::Lorebook, stem())
        } else if Preset::import(json).is_some() {
            // One with nothing but samplers.
            (Self::Preset, stem())
        } else {
            (Self::Unknown, whole())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    #[test]
    fn a_file_is_what_is_in_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("library");
        sample::write(&root, false).unwrap();
        let first = |place: &str, ending: &str| {
            let mut files: Vec<_> = fs::read_dir(root.join(place)).unwrap().map(|one| one.unwrap().path()).collect();
            files.sort();
            files.into_iter().find(|file| file.extension().is_some_and(|end| end == ending)).unwrap()
        };
        let (kind, name) = Parcel::of(&first("characters", "png"));
        assert!(kind == Parcel::Character && ["Mira Vale", "Orsolya Reed"].contains(&&*name), "{kind:?} {name}");
        assert_eq!(Parcel::of(&first("backgrounds", "png")), (Parcel::Picture, "harbour".into()));
        assert_eq!(Parcel::of(&first("presets", "json")), (Parcel::Preset, sample::LONG_EVENINGS.into()));
        assert_eq!(Parcel::of(&first("lorebooks", "json")), (Parcel::Lorebook, sample::CAUSEWAY.into()));

        let write = |name: &str, text: &str| {
            let path = folder.path().join(name);
            fs::write(&path, text).unwrap();
            Parcel::of(&path)
        };
        let known = [
            (
                r#"{ "name": "Ada", "description": "", "personality": "", "scenario": "", "first_mes": "Hello.", "mes_example": "" }"#,
                Parcel::Character,
                "Ada",
            ),
            (
                r#"{ "spec": "chara_card_v2", "data": { "name": "Bo", "character_book": { "entries": [] } } }"#,
                Parcel::Character,
                "Bo",
            ),
            (r#"[{ "scriptName": "One" }, { "scriptName": "Two" }]"#, Parcel::Scripts, "One and 1 more"),
            (r#"{ "id": "a", "characterId": "Ada.png", "title": "Tea", "messages": [] }"#, Parcel::Chat, "Tea"),
            (r#"{ "temperature": 1, "openai_max_context": 8000 }"#, Parcel::Preset, "file"),
            (r#"{ "data": { "prompts": [] } }"#, Parcel::Preset, "file"),
            (r#"{ "anything": 1 }"#, Parcel::Unknown, "file.json"),
            ("Dear Ada,", Parcel::Unknown, "file.json"),
        ];
        for (text, kind, name) in known {
            assert_eq!(write("file.json", text), (kind, name.into()), "{text}");
        }
        assert_eq!(Parcel::of(folder.path()).0, Parcel::Unknown, "a folder isn't a file");
    }
}
