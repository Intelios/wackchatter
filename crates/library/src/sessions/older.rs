//! Sessions with the Co-Creators of 3.x. They are rows of `chats.db`, and come along as they are asked
//! for. What becomes of one here is a folder like any other, with a note of what it was made from.

use std::path::{Path, PathBuf};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use wackchatter_story::js;

use super::{SessionFolder, Sessions};
use crate::{Result, files};

/// One as its database has it. What is JSON there is taken apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Older {
    pub id: String,
    /// It is about a preset, and otherwise about a card.
    pub preset: bool,
    /// Milliseconds since 1970.
    pub created: i64,
    pub modified: i64,
    pub row: Map<String, Value>,
    /// The rows of its messages, in order. A preset's are in `row`.
    pub said: Vec<Value>,
    /// The preset as it was each time it was changed, oldest first.
    pub drafts: Vec<Value>,
    /// The picture somebody gave to the character.
    pub face: Option<PathBuf>,
}

/// What a session here was made from.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Origin {
    /// When it was last changed there.
    modified: i64,
    /// How long the file was that came of it. One of another length has gone on here.
    length: u64,
}

const ORIGIN: &str = "from-3.json";
const KINDS: [(&str, bool); 2] = [("cocreator_sessions", false), ("preset_cocreator_sessions", true)];

impl SessionFolder {
    fn origin(&self) -> Option<Origin> {
        serde_json::from_slice(&std::fs::read(self.path.join(ORIGIN)).ok()?).ok()
    }

    /// Whether there is nothing here yet of a session that was last changed `modified`, or only what
    /// was made of it when it was shorter. One that was deleted here stays deleted.
    fn wants(&self, modified: i64) -> bool {
        match self.origin() {
            None => !self.exists(),
            Some(origin) => {
                let length = std::fs::metadata(self.journal()).map(|file| file.len());
                modified > origin.modified && length.is_ok_and(|length| length == origin.length)
            }
        }
    }

    /// Writes down what became of one.
    pub fn bring(&self, from: &Older, journal: &str) -> Result<()> {
        files::write(&self.journal(), journal.as_bytes())?;
        let origin = Origin { modified: from.modified, length: journal.len() as u64 };
        let origin = serde_json::to_vec(&origin).unwrap_or_default();
        files::write(&self.path.join(ORIGIN), &origin)
    }

    /// Takes away everything but the note of what it was made from. `false` when there is none.
    pub(super) fn empty(&self) -> bool {
        if self.origin().is_none() {
            return false;
        }
        let Ok(all) = std::fs::read_dir(&self.path) else { return false };
        let others = all.flatten().filter(|entry| entry.file_name() != ORIGIN);
        // What can't be taken away keeps nothing else from going.
        others.filter(|entry| std::fs::remove_file(entry.path()).is_err()).count() == 0
    }
}

/// All that aren't here yet.
pub(crate) fn read(database: &Connection, root: &Path, sessions: &Sessions) -> Result<Vec<Older>> {
    let mut found = Vec::new();
    for (table, preset) in KINDS {
        let has = "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?";
        if database.query_row(has, [table], |row| row.get::<_, i64>(0))? == 0 {
            continue;
        }
        let mut ids = database.prepare(&format!("SELECT id, modified FROM {table}"))?;
        let ids: Vec<(String, f64)> =
            ids.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
        for (id, modified) in ids {
            if !sessions.at(&id).is_some_and(|folder| folder.wants(modified as i64)) {
                continue;
            }
            let rows = |sql: &str| -> rusqlite::Result<Vec<Map<String, Value>>> {
                database.prepare(sql)?.query_map([&id], read_row)?.collect()
            };
            let Some(row) = rows(&format!("SELECT * FROM {table} WHERE id = ?"))?.pop() else { continue };
            let (mut said, mut drafts) = (Vec::new(), Vec::new());
            if preset {
                let all = "SELECT * FROM preset_cocreator_revisions WHERE session_id = ? ORDER BY revision";
                drafts = rows(all)?.into_iter().map(Value::Object).collect();
            } else {
                let all = "SELECT * FROM cocreator_messages WHERE session_id = ? ORDER BY position";
                said = rows(all)?.into_iter().map(Value::Object).collect();
            }
            let number = |key: &str| row.get(key).and_then(Value::as_f64).unwrap_or_default() as i64;
            let face = row
                .get("avatar")
                .and_then(Value::as_str)
                .and_then(|name| files::file_in(&root.join("cocreator/avatars"), name));
            found.push(Older {
                created: number("created"),
                modified: number("modified"),
                id,
                preset,
                row,
                said,
                drafts,
                face,
            });
        }
    }
    Ok(found)
}

fn read_row(row: &Row<'_>) -> rusqlite::Result<Map<String, Value>> {
    let columns = row.as_ref().column_names().into_iter().map(str::to_owned).enumerate();
    columns
        .map(|(at, name)| {
            let value = match row.get_ref(at)? {
                ValueRef::Integer(number) => number.into(),
                ValueRef::Real(number) => number.into(),
                ValueRef::Text(text) => {
                    let text = String::from_utf8_lossy(text);
                    let json = text.starts_with(['{', '[']).then(|| js::parse(&text).ok()).flatten();
                    json.unwrap_or_else(|| text.into())
                }
                ValueRef::Null | ValueRef::Blob(_) => Value::Null,
            };
            Ok((name, value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_of_3_x_comes_along_once() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let database = Connection::open_in_memory().unwrap();
        let sessions = Sessions(root.join("cocreator/sessions"));
        assert!(read(&database, root, &sessions).unwrap().is_empty(), "a library that never had any");
        database
            .execute_batch(
                r#"CREATE TABLE cocreator_sessions (id TEXT, title TEXT, created INTEGER, modified INTEGER, stash TEXT, avatar TEXT);
                CREATE TABLE cocreator_messages (session_id TEXT, id TEXT, position INTEGER, is_user INTEGER, swipes TEXT);
                CREATE TABLE preset_cocreator_sessions (id TEXT, title TEXT, created INTEGER, modified INTEGER, document TEXT);
                CREATE TABLE preset_cocreator_revisions (session_id TEXT, revision INTEGER, preset TEXT);
                INSERT INTO cocreator_sessions VALUES ('a-1', '[Hester]', 5, 9.5, '{"name":{"text":"Hester"}}', 'a.png');
                INSERT INTO cocreator_messages VALUES ('a-1', 'y', 1, 0, '["Hm."]'), ('a-1', 'x', 0, 1, '["Hi."]');
                INSERT INTO preset_cocreator_sessions VALUES ('p-1', 'Night', 5, 9, '{"messages":[]}');
                INSERT INTO preset_cocreator_revisions VALUES ('p-1', 1, '{"temperature":1}'), ('p-1', 0, '{}');"#,
            )
            .unwrap();
        files::write(&root.join("cocreator/avatars/a.png"), b"picture").unwrap();
        let found = read(&database, root, &sessions).unwrap();
        let [card, preset] = &found[..] else { panic!("{found:?}") };
        assert_eq!((&*card.id, card.preset, card.created, card.modified), ("a-1", false, 5, 9));
        assert_eq!((&card.row["title"], &card.row["stash"]["name"]["text"]), (&"[Hester]".into(), &"Hester".into()));
        assert_eq!((&card.said[0]["swipes"][0], card.said.len(), card.face.is_some()), (&"Hi.".into(), 2, true));
        assert_eq!((preset.preset, &preset.drafts[1]["preset"]["temperature"]), (true, &1.into()));

        let ids = |sessions: &Sessions| -> Vec<String> {
            read(&database, root, sessions).unwrap().into_iter().map(|one| one.id).collect()
        };
        let here = sessions.at("a-1").unwrap();
        here.bring(card, "{}\n").unwrap();
        assert_eq!(ids(&sessions), ["p-1"]);
        // It went on there, and nobody touched it here.
        database.execute("UPDATE cocreator_sessions SET modified = 12", []).unwrap();
        assert_eq!(ids(&sessions), ["a-1", "p-1"]);
        here.write(&here.journal(), "{}\n{}\n").unwrap();
        assert_eq!(ids(&sessions), ["p-1"], "what was done here stays");
        // One that is thrown away here doesn't come back.
        here.set_face(Some(b"picture")).unwrap();
        here.remove().unwrap();
        assert!(!here.exists() && here.face().is_none());
        assert_eq!(ids(&sessions), ["p-1"]);
        assert!(sessions.all().unwrap().is_empty());
    }
}
