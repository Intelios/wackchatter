//! Personas: who you are in a chat. A JSON file each, with faces beside them in `avatars/`.
//!
//! The file's name is an opaque id. Chats store it, so a persona can be renamed freely, and two can
//! share a name.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use wackchatter_story::alphabet::Alphabetical;
use wackchatter_story::js;
use wackchatter_story::prompt::{PersonaPlace, Role};

use crate::{Error, Result, file_in, files, is_junk};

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

    /// Where the description goes in a prompt.
    pub fn place(&self) -> PersonaPlace {
        PersonaPlace::read(&self.stored)
    }

    /// How deep in the chat it goes and as whose words, for when that is where it goes.
    pub fn deep(&self) -> (i64, Role) {
        PersonaPlace::deep(&self.stored)
    }

    /// The same with other things in its file, before anybody has written them there.
    pub fn with(&self, changes: &Map<String, Value>) -> Self {
        let mut stored = self.stored.as_object().cloned().unwrap_or_default();
        stored.extend(changes.clone());
        parse(self.id.clone(), stored.into(), self.face.clone())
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
    personas.sort_by_cached_key(|persona| (Alphabetical::of(&persona.name), persona.id.clone()));
    Ok(personas)
}

fn read(id: String, stored: Value, folder: &Path) -> Persona {
    let face = stored.get("avatar").and_then(Value::as_str);
    let face = face.and_then(|name| file_in(&folder.join("avatars"), name));
    parse(id, stored, face)
}

fn parse(id: String, stored: Value, face: Option<PathBuf>) -> Persona {
    let text = |key: &str| {
        let text = stored.get(key).and_then(Value::as_str);
        text.filter(|text| !text.trim().is_empty()).map(str::to_owned)
    };
    Persona {
        name: text("name").unwrap_or_else(|| id.clone()),
        description: text("description").unwrap_or_default(),
        face,
        // Pointing at itself isn't a link, though a hand edit can make one.
        variant_of: text("variantOf").filter(|base| *base != id),
        variant_label: text("variantLabel").map(|label| label.trim().to_owned()),
        id,
        stored,
    }
}

/// The folder with all of them, to be changed.
pub(crate) struct Personas(pub PathBuf);

impl Personas {
    fn path(&self, id: &str) -> PathBuf {
        self.0.join(format!("{id}.json"))
    }

    fn faces(&self) -> PathBuf {
        self.0.join("avatars")
    }

    fn write(&self, id: &str, stored: Value) -> Result<Persona> {
        // As 3.x writes them.
        let text = format!("{}\n", js::stringify_readable(&stored));
        files::write(&self.path(id), text.as_bytes())?;
        Ok(read(id.to_owned(), stored, &self.0))
    }

    /// Changes what a file says key by key, and leaves alone what else is in it. A file that is gone
    /// is written again, as it was when it was last read.
    pub fn change(&self, persona: &Persona, changes: &Map<String, Value>) -> Result<Persona> {
        let path = self.path(&persona.id);
        let mut stored = match fs::read_to_string(&path) {
            Ok(text) => js::parse(&text).map_err(|error| Error::damaged(&path, error.to_string()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => persona.stored.clone(),
            Err(error) => return Err(Error::file(&path)(error)),
        };
        if !stored.is_object() {
            stored = json!({ "id": persona.id, "name": persona.name });
        }
        if let Some(stored) = stored.as_object_mut() {
            stored.extend(changes.clone());
        }
        self.write(&persona.id, stored)
    }

    pub fn add(&self, id: &str, name: &str) -> Result<Persona> {
        self.write(id, json!({ "id": id, "name": name, "description": "", "avatar": null }))
    }

    /// Makes another version of somebody, with all they have. A version of a version belongs to the
    /// person they both are.
    pub fn vary(&self, id: &str, of: &Persona) -> Result<Persona> {
        let base = of.variant_of.as_ref().unwrap_or(&of.id);
        let labels = list(&self.0)?.into_iter().filter(|one| one.variant_of.as_ref() == Some(base));
        let labels: Vec<String> = labels.filter_map(|one| Some(one.variant_label?.to_lowercase())).collect();
        let more = (2..).map(|n| format!("Variant {n}"));
        let label = std::iter::once("Variant".to_owned()).chain(more).find(|one| !labels.contains(&one.to_lowercase()));
        // A picture of its own: replacing it can't take away the other one's.
        let face = of.face.as_ref().and_then(|face| {
            let name = named(id, face);
            fs::copy(face, self.faces().join(&name)).ok().map(|_| name)
        });
        let mut stored = of.stored.as_object().cloned().unwrap_or_default();
        stored.insert("id".into(), id.into());
        stored.insert("avatar".into(), face.into());
        stored.insert("variantOf".into(), base.as_str().into());
        stored.insert("variantLabel".into(), label.into());
        self.write(id, stored.into())
    }

    /// Gives a persona this picture. It gets a copy, which goes by the persona's id.
    pub fn set_face(&self, persona: &Persona, picture: &Path) -> Result<Persona> {
        let name = named(&persona.id, picture);
        let bytes = fs::read(picture).map_err(Error::file(picture))?;
        files::write(&self.faces().join(&name), &bytes)?;
        let changed = self.change(persona, &Map::from_iter([("avatar".to_owned(), name.into())]))?;
        if let Some(old) = persona.face.as_ref().filter(|old| Some(*old) != changed.face.as_ref()) {
            fs::remove_file(old).ok();
        }
        Ok(changed)
    }

    pub fn remove(&self, persona: &Persona) -> Result<()> {
        if let Some(path) = file_in(&self.0, &format!("{}.json", persona.id)) {
            fs::remove_file(&path).map_err(Error::file(&path))?;
        }
        // Nobody could find it without the persona.
        if let Some(face) = &persona.face {
            fs::remove_file(face).ok();
        }
        Ok(())
    }
}

/// What a persona's copy of a picture is called.
fn named(id: &str, picture: &Path) -> String {
    let end = picture.extension().map(|end| end.to_string_lossy().to_lowercase());
    format!("{id}.{}", end.as_deref().unwrap_or("png"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, Personas) {
        let folder = tempfile::tempdir().unwrap();
        let personas = Personas(folder.path().join("personas"));
        (folder, personas)
    }

    fn change(changes: Value) -> Map<String, Value> {
        changes.as_object().unwrap().clone()
    }

    #[test]
    fn what_nobody_here_knows_stays_in_the_file() {
        let (_folder, personas) = folder();
        let ada = personas.add("ada", "Ada").unwrap();
        assert_eq!((&*ada.name, ada.place()), ("Ada", PersonaPlace::Prompt));
        let path = personas.0.join("ada.json");
        fs::write(&path, r#"{"id":"ada","name":"Ada","description":"Old.","avatar":null,"shoes":{"size":38}}"#)
            .unwrap();
        let changes = change(json!({ "description": "New.", "position": "atDepth", "depth": 3, "role": "user" }));
        let soon = ada.with(&changes);
        assert_eq!((&*soon.description, soon.place()), ("New.", PersonaPlace::Depth(3, Role::User)));
        let ada = personas.change(&ada, &changes).unwrap();
        assert_eq!((&*ada.name, &*ada.description), ("Ada", "New."));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"size\": 38") && text.ends_with("}\n"), "{text}");
        assert_eq!(list(&personas.0).unwrap(), std::slice::from_ref(&ada));

        // A file that is gone comes back with everything, and a broken one isn't written over.
        fs::remove_file(&path).unwrap();
        let ada = personas.change(&ada, &change(json!({ "name": "Ada B." }))).unwrap();
        assert_eq!((&*ada.name, &*ada.description), ("Ada B.", "New."));
        fs::write(&path, "{ not json").unwrap();
        assert!(personas.change(&ada, &change(json!({ "name": "C" }))).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");
    }

    #[test]
    fn a_version_has_all_of_somebody_and_a_picture_of_its_own() {
        let (folder, personas) = folder();
        let picture = folder.path().join("Me.PNG");
        fs::write(&picture, b"one").unwrap();
        let ada = personas.add("ada", "Ada").unwrap();
        let ada = personas.change(&ada, &change(json!({ "description": "Tall.", "lorebookId": "Sea" }))).unwrap();
        let ada = personas.set_face(&ada, &picture).unwrap();
        assert_eq!(ada.face.as_ref().unwrap().file_name().unwrap(), "ada.png");

        let first = personas.vary("a", &ada).unwrap();
        let second = personas.vary("b", &first).unwrap();
        assert_eq!((first.variant_of.as_deref(), first.variant_label.as_deref()), (Some("ada"), Some("Variant")));
        assert_eq!((second.variant_of.as_deref(), second.variant_label.as_deref()), (Some("ada"), Some("Variant 2")));
        assert_eq!((&*second.name, &*second.description, second.lorebook()), ("Ada", "Tall.", Some("Sea")));

        // Another kind of picture takes the old one's place, and only this one's.
        let other = folder.path().join("other.webp");
        fs::write(&other, b"two").unwrap();
        let first = personas.set_face(&first, &other).unwrap();
        assert_eq!(first.face.as_ref().unwrap().file_name().unwrap(), "a.webp");
        let left = || {
            let mut left: Vec<_> =
                fs::read_dir(personas.faces()).unwrap().flatten().map(|one| one.file_name()).collect();
            left.sort();
            left
        };
        assert_eq!(left(), ["a.webp", "ada.png", "b.png"]);
        personas.remove(&first).unwrap();
        assert_eq!(left(), ["ada.png", "b.png"]);
        assert_eq!(list(&personas.0).unwrap().len(), 2);
    }
}
