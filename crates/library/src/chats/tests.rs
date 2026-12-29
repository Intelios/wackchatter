use std::fs;

use serde_json::json;
use wackchatter_story::chat::{Place, Reply};

use super::*;
use crate::sample::{self, LAMP_ROOM, LONG};

struct Room {
    folder: tempfile::TempDir,
    chats: Chats,
    chat: Chat,
}

impl Room {
    fn new(id: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let chats = sample::write(folder.path(), false).unwrap().chats().unwrap();
        let chat = chats.get(id).unwrap().unwrap();
        Self { folder, chats, chat }
    }

    /// Saves, and looks whether what lies there now is what is in memory.
    fn saved(&mut self, changed: impl IntoIterator<Item = String>) {
        self.chats.save(&mut self.chat, &changed.into_iter().collect(), 77).unwrap();
        assert!(self.chats.get(&self.chat.id).unwrap().unwrap() == self.chat, "what is stored is something else");
    }
}

#[test]
fn whatever_happens_to_a_chat_is_what_is_stored() {
    let mut room = Room::new(LAMP_ROOM);
    let revision = room.chat.revision;
    let id = |room: &Room, at: usize| room.chat.messages[at].id.clone();

    let said = room.chat.say("new".into(), "Sam", Sender::Persona("sam".into()), "And \"then\"?\n", "now");
    room.saved([said]);
    assert_eq!((room.chat.modified, room.chat.revision), (77, revision + 1));

    let place = Place::New { id: "reply".into(), name: "Mira Vale".into() };
    let extra = json!({ "model": "m", "trace": { "end": 12, "sent": 0.5 } }).as_object().unwrap().clone();
    let reply =
        Reply { text: "Then 灯台.".into(), extra, others: vec![("Or.".into(), Map::new())], ..Reply::default() };
    let put = room.chat.put(&place, reply).unwrap();
    room.saved([put]);

    let (first, third) = (id(&room, 0), id(&room, 2));
    room.chat.edit(&third, "Something else.").unwrap();
    room.chat.select(&first, 1).unwrap();
    room.saved([first, third]);

    // Out of the middle: everything behind it moves up.
    let gone = id(&room, 3);
    room.chat.remove(&gone).unwrap();
    room.saved([]);

    let hidden = room.chat.hide(1..=4, true);
    room.saved(hidden);

    let last = room.chat.messages.last().unwrap().id.clone();
    let place = Place::Instead { message: last, id: "again".into() };
    let put = room.chat.put(&place, Reply { text: "Again.".into(), ..Reply::default() }).unwrap();
    room.saved([put]);

    room.chat.title = "Renamed".into();
    room.chat.metadata.insert("guides".into(), json!([{ "id": "g", "text": "be brief" }]));
    room.saved([]);

    // Nothing the app does today, and it has to hold all the same.
    room.chat.messages.reverse();
    room.chat.messages.remove(1);
    let new = Message::new("middle", "Sam", true, wackchatter_story::chat::Swipe::new("Between.", "now"));
    room.chat.messages.insert(2, new);
    room.saved([]);
    room.chat.messages.clear();
    room.saved([]);
}

#[test]
fn a_message_nobody_named_is_left_as_it_was() {
    let mut room = Room::new(LAMP_ROOM);
    let before = room.chats.get(LAMP_ROOM).unwrap().unwrap();
    let (named, silent) = (room.chat.messages[1].id.clone(), room.chat.messages[2].id.clone());
    room.chat.edit(&named, "Named.").unwrap();
    room.chat.edit(&silent, "Not named.").unwrap();
    room.chats.save(&mut room.chat, &HashSet::from([named]), 77).unwrap();
    let after = room.chats.get(LAMP_ROOM).unwrap().unwrap();
    assert_eq!((after.messages[1].text(), &after.messages[2]), ("Named.", &before.messages[2]));
}

#[test]
fn a_chat_somebody_else_saved_is_not_written_over() {
    let mut room = Room::new(LAMP_ROOM);
    let mut other = room.chat.clone();
    other.title = "Theirs".into();
    room.chats.save(&mut other, &HashSet::new(), 78).unwrap();
    room.chat.title = "Mine".into();
    room.chat.messages.clear();
    assert!(matches!(room.chats.save(&mut room.chat, &HashSet::new(), 79), Err(Error::Changed)));
    assert!(room.chats.get(LAMP_ROOM).unwrap().unwrap() == other);
}

#[test]
fn a_branch_and_a_new_chat_are_stored_whole() {
    let mut room = Room::new(LONG);
    let branch = room.chat.branch(&room.chat.messages[299].id, 99).unwrap();
    room.chats.create(&branch).unwrap();
    assert!(room.chats.get(&branch.id).unwrap().unwrap() == branch);
    assert_eq!(room.chats.list().unwrap()[0].messages, 600, "the one from 1970 isn't the first");
    assert!(room.chats.create(&branch).is_err(), "there can only be one of it");
    assert!(room.chats.get(LONG).unwrap().unwrap() == room.chat);
}

#[test]
fn a_deleted_chat_is_in_the_bin() {
    let mut room = Room::new(LAMP_ROOM);
    assert!(room.chats.delete(LAMP_ROOM, 123).unwrap());
    assert!(!room.chats.delete(LAMP_ROOM, 124).unwrap());
    assert_eq!(room.chats.get(LAMP_ROOM).unwrap(), None);
    let left: i64 = room
        .chats
        .database
        .query_row("SELECT count(*) FROM messages WHERE chat_id = ?", [LAMP_ROOM], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 0, "its messages went with it");
    let bin = room.folder.path().join("backups");
    let file = bin.join(format!("123__{}__{LAMP_ROOM}.json", room.chat.title));
    assert_eq!(fs::read_to_string(file).unwrap(), room.chat.to_json());

    // Where it can't be kept, it isn't deleted.
    fs::remove_dir_all(&bin).unwrap();
    fs::write(&bin, "not a folder").unwrap();
    assert!(room.chats.delete(LONG, 125).is_err());
    assert!(room.chats.get(LONG).unwrap().is_some());
}

#[test]
fn a_group_chat_from_2_x_is_left_alone() {
    let mut room = Room::new(LAMP_ROOM);
    room.chats.database.execute("UPDATE chats SET kind = 'group' WHERE id = ?", [LAMP_ROOM]).unwrap();
    assert_eq!(room.chats.get(LAMP_ROOM).unwrap(), None);
    assert!(room.chats.list().unwrap().iter().all(|chat| chat.id != LAMP_ROOM));
    assert!(matches!(room.chats.save(&mut room.chat, &HashSet::new(), 1), Err(Error::Changed)));
    assert!(!room.chats.delete(LAMP_ROOM, 1).unwrap());
    room.chats.remove(LAMP_ROOM).unwrap();
    let there: i64 = room.chats.database.query_row("SELECT count(*) FROM chats", [], |row| row.get(0)).unwrap();
    assert_eq!(there, 4);
}
