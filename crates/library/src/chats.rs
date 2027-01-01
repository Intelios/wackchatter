//! `chats.db`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde_json::{Map, Value};
use wackchatter_story::chat::{Chat, Loose, Message, Sender};
use wackchatter_story::js;

use crate::{Error, Result, SCHEMA, bin, files};

/// The two tables a transcript is kept in, as 3.3 makes them, for a library that doesn't come from
/// there.
pub(crate) const TABLES: &str = "
    CREATE TABLE chats (
        id TEXT PRIMARY KEY, character_id TEXT, kind TEXT NOT NULL DEFAULT 'direct', title TEXT NOT NULL,
        created INTEGER NOT NULL, modified INTEGER NOT NULL, revision INTEGER NOT NULL DEFAULT 0,
        save_token TEXT, metadata TEXT NOT NULL DEFAULT '{}');
    CREATE TABLE messages (
        chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE, id TEXT NOT NULL, position INTEGER NOT NULL,
        name TEXT NOT NULL, is_user INTEGER NOT NULL, is_system INTEGER NOT NULL, hidden_by TEXT, persona_id TEXT,
        swipe_id INTEGER NOT NULL DEFAULT 0, swipes TEXT NOT NULL, swipe_info TEXT NOT NULL,
        PRIMARY KEY (chat_id, id)) WITHOUT ROWID;
    CREATE INDEX idx_chats_character ON chats(character_id, modified DESC);
    CREATE UNIQUE INDEX idx_messages_order ON messages(chat_id, position);
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    INSERT INTO meta VALUES ('schema_version', '18');";

/// The chats of one library.
#[derive(Debug)]
pub struct Chats {
    database: Connection,
    /// Where a chat goes that is deleted.
    bin: PathBuf,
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
    /// How its last message starts.
    pub last: String,
    /// How the last thing starts that wasn't said by you, hidden messages left out.
    pub reply: String,
}

impl Chats {
    pub(crate) fn database(&self) -> &Connection {
        &self.database
    }

    pub(crate) fn database_mut(&mut self) -> &mut Connection {
        &mut self.database
    }

    pub(crate) fn open(root: &Path) -> Result<Self> {
        let path = root.join("chats.db");
        let database = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        database.busy_timeout(std::time::Duration::from_secs(5))?;
        match schema(&database)? {
            Some(version) if version > *SCHEMA.end() => return Err(Error::Newer),
            Some(version) if version >= *SCHEMA.start() => {}
            Some(_) => return Err(Error::Older),
            None => return Err(Error::damaged(&path, "it has no chats in it")),
        }
        // This one goes for the connection, not for the file. Without it a chat that is deleted
        // leaves its messages behind, where nobody sees them.
        database.pragma_update(None, "foreign_keys", true)?;
        // A log of its own beside the file is quicker, and one more thing that syncing gets wrong.
        let journal = if crate::place::synced(&path).is_some() { "delete" } else { "wal" };
        database.pragma_update(None, "journal_mode", journal)?;
        // What has been saved is on the disk, even when the power goes a moment later.
        database.pragma_update(None, "synchronous", "full")?;
        Ok(Self { database, bin: root.join("backups") })
    }

    /// Every chat, the last one used first. Group chats from 2.x are still in the file and are
    /// never shown.
    pub fn list(&self) -> Result<Vec<ChatSummary>> {
        let mut query = self.database.prepare_cached(
            "SELECT id, character_id, title, created, modified,
                    (SELECT count(*) FROM messages WHERE chat_id = chats.id),
                    (SELECT substr(json_extract(swipes, '$[' || swipe_id || ']'), 1, 200)
                       FROM messages WHERE chat_id = chats.id ORDER BY position DESC LIMIT 1),
                    (SELECT substr(json_extract(swipes, '$[' || swipe_id || ']'), 1, 600)
                       FROM messages WHERE chat_id = chats.id AND NOT is_user AND NOT is_system
                      ORDER BY position DESC LIMIT 1)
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
                last: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
                reply: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The id of every chat.
    pub fn ids(&self) -> Result<Vec<String>> {
        let mut query = self.database.prepare_cached("SELECT id FROM chats WHERE kind = 'direct' ORDER BY id")?;
        let rows = query.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Everything that was said in a chat, as it stands now, and whether that was you.
    pub fn said(&self, id: &str) -> Result<Vec<(bool, String)>> {
        let mut query = self.database.prepare_cached(
            "SELECT is_user, json_extract(swipes, '$[' || swipe_id || ']')
               FROM messages WHERE chat_id = ? ORDER BY position",
        )?;
        let rows =
            query.query_map([id], |row| Ok((row.get(0)?, row.get::<_, Option<String>>(1)?.unwrap_or_default())))?;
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

    /// Adds a chat that isn't in here yet.
    pub fn create(&mut self, chat: &Chat) -> Result<()> {
        let transaction = self.database.transaction()?;
        insert(&transaction, chat)?;
        Ok(transaction.commit()?)
    }

    /// Writes down what became of a chat, all of it or nothing: its title and details, the messages
    /// in `changed`, and which messages there are now, in which order. New messages and missing ones
    /// it finds by itself.
    ///
    /// A chat that somebody else saved since it was read is left as it is.
    pub fn save(&mut self, chat: &mut Chat, changed: &HashSet<String>, now: i64) -> Result<()> {
        let transaction = self.database.transaction()?;
        let known = transaction
            .prepare_cached(
                "UPDATE chats SET title = ?, metadata = ?, modified = ?, revision = revision + 1, save_token = NULL
                  WHERE id = ? AND revision = ? AND kind = 'direct'",
            )?
            .execute(params![chat.title, js::stringify(&chat.metadata), now, chat.id, chat.revision])?;
        if known == 0 {
            return Err(Error::Changed);
        }

        let stored: Vec<String> = transaction
            .prepare_cached("SELECT id FROM messages WHERE chat_id = ? ORDER BY position")?
            .query_map([&chat.id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let now_there = chat.messages.iter().map(|message| &message.id);
        // Nearly always the ones that were there, with perhaps some more behind them.
        let moved = stored.len() > chat.messages.len() || stored.iter().zip(now_there.clone()).any(|(a, b)| a != b);
        let order = if moved { js::stringify(&now_there.collect::<Vec<_>>()) } else { String::new() };
        if moved {
            // No two messages may ever be in one place, not even for a moment. So those that move
            // wait below nought until all the others are where they belong.
            transaction
                .prepare_cached(
                    "DELETE FROM messages WHERE chat_id = ? AND id NOT IN (SELECT value FROM json_each(?))",
                )?
                .execute([&chat.id, &order])?;
            transaction
                .prepare_cached(
                    "UPDATE messages SET position = -1 - o.key FROM (SELECT key, value FROM json_each(?2)) AS o
                      WHERE chat_id = ?1 AND messages.id = o.value AND position != o.key",
                )?
                .execute([&chat.id, &order])?;
        }
        let stored: HashSet<&str> = stored.iter().map(String::as_str).collect();
        for (position, message) in chat.messages.iter().enumerate() {
            if changed.contains(&message.id) || !stored.contains(&*message.id) {
                put(&transaction, &chat.id, position, message)?;
            }
        }
        if moved {
            transaction
                .prepare_cached("UPDATE messages SET position = -1 - position WHERE chat_id = ? AND position < 0")?
                .execute([&chat.id])?;
        }
        transaction.commit()?;
        (chat.modified, chat.revision) = (now, chat.revision + 1);
        Ok(())
    }

    /// Deletes a chat. It goes into the bin first, and if it can't, nothing is deleted. `false` when
    /// there was no such chat.
    pub fn delete(&mut self, id: &str, now: i64) -> Result<bool> {
        let Some(chat) = self.get(id)? else { return Ok(false) };
        files::write(&self.bin.join(bin::file_name(&chat, now)), chat.to_json().as_bytes())?;
        self.remove(id)?;
        Ok(true)
    }

    /// Every chat with the character in this file, whoever that is.
    pub fn with(&self, character: &str) -> Result<Vec<String>> {
        let mut query =
            self.database.prepare_cached("SELECT id FROM chats WHERE character_id = ? AND kind = 'direct'")?;
        Ok(query.query_map([character], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// Has every chat with a character know them by their new file, and every round that was played with
    /// them. Nobody went on with any of the chats, so they stay where they are in the list, and whoever has
    /// one open can still save it.
    pub fn follow(&mut self, from: &str, to: &str) -> Result<()> {
        self.database.execute("UPDATE chats SET character_id = ?2 WHERE character_id = ?1", [from, to])?;
        self.arena()?.follow(from, to)
    }

    /// Writes the whole database into a new file, as it is at this moment.
    pub(crate) fn copy_to(&self, path: &Path) -> Result<()> {
        self.database.execute("VACUUM INTO ?", [path.to_string_lossy()])?;
        Ok(())
    }

    /// Takes a chat out with nothing left of it.
    pub(crate) fn remove(&mut self, id: &str) -> Result<()> {
        self.database.execute("DELETE FROM chats WHERE id = ? AND kind = 'direct'", [id])?;
        Ok(())
    }
}

/// Adds a chat and all of its messages.
pub(crate) fn insert(database: &Connection, chat: &Chat) -> Result<()> {
    database
        .prepare_cached(
            "INSERT INTO chats (id, character_id, title, created, modified, revision, metadata)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )?
        .execute(params![
            chat.id,
            chat.character,
            chat.title,
            chat.created,
            chat.modified,
            chat.revision,
            js::stringify(&chat.metadata)
        ])?;
    chat.messages.iter().enumerate().try_for_each(|(position, message)| put(database, &chat.id, position, message))
}

/// Writes a message, whether it is there already or not.
fn put(database: &Connection, chat: &str, position: usize, message: &Message) -> Result<()> {
    let texts: Vec<&str> = message.swipes().iter().map(|swipe| &*swipe.text).collect();
    let info: Vec<_> = message.swipes().iter().map(|swipe| &swipe.info).collect();
    // Nothing means it wasn't recorded, and empty means there was none. They stay apart.
    let sender = match &message.sender {
        Sender::NotRecorded => None,
        Sender::NoPersona => Some(""),
        Sender::Persona(id) => Some(&**id),
    };
    database
        .prepare_cached(
            "INSERT INTO messages (chat_id, id, position, name, is_user, is_system, hidden_by, persona_id, swipe_id,
                                   swipes, swipe_info)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (chat_id, id) DO UPDATE SET
                 position = excluded.position, name = excluded.name, is_user = excluded.is_user,
                 is_system = excluded.is_system, hidden_by = excluded.hidden_by, persona_id = excluded.persona_id,
                 swipe_id = excluded.swipe_id, swipes = excluded.swipes, swipe_info = excluded.swipe_info",
        )?
        .execute(params![
            chat,
            message.id,
            i64::try_from(position).unwrap_or(i64::MAX),
            message.name,
            message.yours,
            message.hidden,
            message.hidden_by,
            sender,
            i64::try_from(message.selected()).unwrap_or(0),
            js::stringify(&texts),
            js::stringify(&info),
        ])?;
    Ok(())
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
pub(crate) fn whole(row: &Row<'_>, column: usize) -> rusqlite::Result<i64> {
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

#[cfg(test)]
mod tests;
