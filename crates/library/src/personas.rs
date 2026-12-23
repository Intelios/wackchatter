//! Personas: who you are in a chat. A JSON file each, with faces beside them in `avatars/`.
//!
//! The file's name is an opaque id. Chats store it, so a persona can be renamed freely, and two can
//! share a name.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{Error, Result, file_in, is_junk};

#[derive(Clone, Debug, PartialEq)]
pub struct Persona {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Its picture, when it has one.
    pub face: Option<PathBuf>,
    /// The persona this is another version of.
    pub variant_of: Option<String>,
    /// What sets the version apart, for lists only.
    pub variant_label: Option<String>,
    /// The file as it was read, keys nobody here knows included.
    pub stored: Value,
}

impl Persona {
    /// The lorebook that is on whenever this is who you are.
    pub fn lorebook(&self) -> Option<&str> {
        self.stored.get("lorebookId").and_then(Value::as_str).filter(|id| !id.is_empty())
    }
}

/// Every persona by name. One that can't be read is listed under its id, so that it can be seen
/// and fixed rather than quietly missing.
pub(crate) fn list(folder: &Path) -> Result<Vec<Persona>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        other => other.map_err(Error::file(folder))?,
    };
    let mut personas: Vec<Persona> = entries
        .flatten()
        .filter(|entry| !is_junk(&entry.file_name()))
        .filter_map(|entry| {
            let path = entry.path();
            let id = path.file_stem()?.to_str()?.to_owned();
            let json = path.extension().is_some_and(|end| end.eq_ignore_ascii_case("json"));
            json.then(|| {
                let stored = fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok());
                read(id, stored.unwrap_or_default(), folder)
            })
        })
        .collect();
    personas.sort_by_cached_key(|persona| (persona.name.to_lowercase(), persona.id.clone()));
    Ok(personas)
}

fn read(id: String, stored: Value, folder: &Path) -> Persona {
    let text = |key: &str| {
        let text = stored.get(key).and_then(Value::as_str);
        text.filter(|text| !text.trim().is_empty()).map(str::to_owned)
    };
    Persona {
        name: text("name").unwrap_or_else(|| id.clone()),
        description: text("description").unwrap_or_default(),
        face: text("avatar").and_then(|name| file_in(&folder.join("avatars"), &name)),
        // Pointing at itself isn't a link, though a hand edit can make one.
        variant_of: text("variantOf").filter(|base| *base != id),
        variant_label: text("variantLabel").map(|label| label.trim().to_owned()),
        id,
        stored,
    }
}
