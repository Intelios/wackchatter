//! `chats.db`.

use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, Row};
use serde_json::{Map, Value};
use wackchatter_story::chat::{Chat, Loose, Message, Sender};
use wackchatter_story::js;

use crate::{Error, Result, SCHEMA};

/// The chats of one library, open for reading.
#[derive(Debug)]
pub struct Chats {
    database: Connection,
}

/// A chat as a list shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatSummary {
    pub id: String,
    /// The character's file name.
    pub character: String,
    pub title: String,
    pub created: i64,
    pub modified: i64,
    pub messages: usize,
}

impl Chats {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let database = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        database.busy_timeout(std::time::Duration::from_secs(5))?;
        match schema(&database)? {
            Some(version) if version > *SCHEMA.end() => Err(Error::Newer),
            Some(version) if version >= *SCHEMA.start() => Ok(Self { database }),
            Some(_) => Err(Error::Older),
            None => Err(Error::damaged(path, "it has no chats in it")),
        }
    }

    /// Every chat, the last one used first. Group chats from 2.x are still in the file and are
    /// never shown.
    pub fn list(&self) -> Result<Vec<ChatSummary>> {
        let mut query = self.database.prepare_cached(
            "SELECT id, character_id, title, created, modified,
                    (SELECT count(*) FROM messages WHERE chat_id = chats.id)
               FROM chats WHERE kind = 'direct' ORDER BY modified DESC, id",
        )?;
        let rows = query.query_map([], |row| {
            Ok(ChatSummary {
                id: row.get(0)?,
                character: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                title: row.get(2)?,
                created: whole(row, 3)?,
                modified: whole(row, 4)?,
                messages: usize::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// One chat, whole.
    pub fn get(&self, id: &str) -> Result<Option<Chat>> {
        let mut query = self.database.prepare_cached(
            "SELECT character_id, title, created, modified, revision, metadata
               FROM chats WHERE id = ? AND kind = 'direct'",
        )?;
        let chat = query.query_row([id], |row| {
            Ok(Chat {
                id: id.to_owned(),
                character: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                title: row.get(1)?,
                created: whole(row, 2)?,
                modified: whole(row, 3)?,
                revision: whole(row, 4)?,
                metadata: object(&row.get::<_, String>(5)?),
                messages: Vec::new(),
            })
        });
        let Some(mut chat) = chat.optional()? else { return Ok(None) };

        let mut query = self.database.prepare_cached(
            "SELECT id, name, is_user, is_system, hidden_by, persona_id, swipe_id, swipes, swipe_info
               FROM messages WHERE chat_id = ? ORDER BY position",
        )?;
        chat.messages = query.query_map([id], message)?.collect::<rusqlite::Result<_>>()?;
        Ok(Some(chat))
    }
}

/// The version of the database, or `None` for one with no chats in it.
pub(crate) fn schema(database: &Connection) -> Result<Option<i64>> {
    let has = |table: &str| -> rusqlite::Result<bool> {
        database.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?", [table], |row| {
            row.get::<_, i64>(0).map(|count| count > 0)
        })
    };
    if !has("chats")? {
        return Ok(None);
    }
    // From before versions were written down.
    if !has("meta")? {
        return Ok(Some(0));
    }
    let version: Option<String> =
        database.query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |row| row.get(0)).optional()?;
    Ok(Some(version.and_then(|version| version.parse().ok()).unwrap_or(0)))
}

/// JavaScript wrote these numbers, and now and then wrote one as a fraction.
fn whole(row: &Row<'_>, column: usize) -> rusqlite::Result<i64> {
    row.get::<_, i64>(column).or_else(|_| row.get::<_, f64>(column).map(|n| n as i64))
}

fn object(json: &str) -> Map<String, Value> {
    match js::parse(json) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

fn message(row: &Row<'_>) -> rusqlite::Result<Message> {
    let json = |column| Ok::<_, rusqlite::Error>(js::parse(row.get_ref(column)?.as_str()?).unwrap_or_default());
    Ok(Message::read(Loose {
        id: row.get(0)?,
        name: row.get(1)?,
        yours: row.get(2)?,
        hidden: row.get(3)?,
        hidden_by: row.get(4)?,
        // Nothing means it wasn't recorded, and empty means there was none. They stay apart.
        sender: match row.get::<_, Option<String>>(5)? {
            None => Sender::NotRecorded,
            Some(id) if id.is_empty() => Sender::NoPersona,
            Some(id) => Sender::Persona(id),
        },
        selected: whole(row, 6)?,
        swipes: json(7)?,
        info: json(8)?,
    }))
}
