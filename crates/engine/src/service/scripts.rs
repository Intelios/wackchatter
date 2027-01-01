//! The regex scripts, while somebody works on them, and the settings that are only a value.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Map, Value};
use wackchatter_library::{self as library, Error};
use wackchatter_story::js;
use wackchatter_story::random::Random;
use wackchatter_story::regex::{Script, run};

use super::Service;

/// What can be done with the scripts. Each goes by its id.
#[derive(Clone, Debug, PartialEq)]
pub enum Amend {
    /// Have the script with this id be this one.
    Put(Box<Script>),
    /// Put a new one at the end. Whoever makes one makes up its id as well.
    New(String),
    /// Put another one like it right below it.
    Copy {
        script: String,
        id: String,
    },
    /// They work one after the other, so their order counts.
    Move {
        script: String,
        to: usize,
    },
    Drop(String),
    Import(PathBuf),
    /// Write one to a file, or all of them.
    Export {
        script: Option<String>,
        to: PathBuf,
    },
    /// Show what a script would make of a text, for as long as it is changed. `None` is enough.
    Try(Option<(String, String)>),
}

/// The scripts as they stand.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub scripts: Arc<[Script]>,
    /// Those whose pattern can't be one, by their ids. They do nothing at all.
    pub broken: Arc<[String]>,
    pub tried: Option<Tried>,
}

/// What a script makes of a text. Macros stay as they are: there is nobody here to fill them in for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tried {
    pub script: String,
    pub text: String,
    /// `None` when it stays as it is.
    pub came: Option<String>,
}

impl Service {
    pub(super) fn amend(&mut self, what: Amend) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let mut scripts = stock.shelf.scripts.clone();
        let place = |id: &str| scripts.iter().position(|script| script.id == id);
        match what {
            Amend::Put(script) => match place(&script.id) {
                Some(at) => scripts[at] = *script,
                None => return Ok(()),
            },
            Amend::New(id) => scripts.push(Script::new(id, free(&scripts))),
            Amend::Copy { script, id } => {
                let Some(at) = place(&script) else { return Ok(()) };
                let name = format!("{} copy", scripts[at].script_name);
                scripts.insert(at + 1, Script { id, script_name: name, ..scripts[at].clone() });
            }
            Amend::Move { script, to } => {
                let Some(at) = place(&script) else { return Ok(()) };
                let script = scripts.remove(at);
                scripts.insert(to.min(scripts.len()), script);
            }
            Amend::Drop(script) => scripts.retain(|one| one.id != script),
            Amend::Import(path) => {
                let text = std::fs::read_to_string(&path).map_err(|error| Error::File { path: path.clone(), error })?;
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let read = js::parse(&text).map(|json| Script::read_file(&json, || Random::new().uuid()));
                match read {
                    Ok(read) if !read.is_empty() => scripts.extend(read),
                    Ok(_) => {
                        self.refuse(&format!("{name} does not contain a regex script."));
                        return Ok(());
                    }
                    Err(_) => {
                        self.refuse(&format!("{name} is not readable JSON."));
                        return Ok(());
                    }
                }
            }
            Amend::Export { script, to } => {
                let text = match script {
                    Some(id) => match place(&id) {
                        Some(at) => Script::to_file(&scripts[at]),
                        None => return Ok(()),
                    },
                    None => Script::to_file(&scripts),
                };
                return std::fs::write(&to, text).map_err(|error| Error::File { path: to, error });
            }
            Amend::Try(what) => {
                self.trial = what;
                self.show_rules();
                return Ok(());
            }
        }
        let written = serde_json::to_value(&scripts).unwrap_or_default();
        self.set("regexScripts", |_| written);
        let Some(stock) = &mut self.stock else { return Ok(()) };
        stock.shelf.scripts = scripts;
        for open in &mut self.open {
            open.draw(&stock.shelf.scripts, &mut self.patterns);
        }
        self.show_rules();
        self.show();
        Ok(())
    }

    pub(super) fn show_rules(&mut self) {
        let Some(stock) = &self.stock else { return };
        let scripts = &stock.shelf.scripts;
        let patterns = &mut self.patterns;
        let broken = scripts
            .iter()
            .filter(|script| !script.find_regex.is_empty() && patterns.get(&script.find_regex).is_none())
            .map(|script| script.id.clone())
            .collect();
        let tried = self.trial.as_ref().and_then(|(id, text)| {
            let script = scripts.iter().find(|script| script.id == *id)?;
            let came = run(script, text, &mut (), patterns).filter(|came| came != text);
            Some(Tried { script: id.clone(), text: text.clone(), came })
        });
        let rules = Arc::new(Rules { scripts: scripts.as_slice().into(), broken, tried });
        self.shared.show(|view| view.rules = rules);
    }

    /// Has a setting be this. `place` is its key, or the way to something inside it, as in
    /// `dialogueColors/enabled`.
    pub(super) fn put(&mut self, place: &str, value: Value) {
        let (key, inside) = place.split_once('/').map_or((place, None), |(key, inside)| (key, Some(inside)));
        self.set(key, |old| put_in(old, inside, value));
        if key == "dialogueColors" {
            for at in 0..self.open.len() {
                self.read_again(at);
            }
            self.show_people();
            self.show();
        } else if key == "coCreator" {
            self.show_people();
            self.show_session();
        } else if key == "spellcheck" {
            self.change_spelling();
        } else if key.starts_with("background") {
            self.show_gallery(None);
        }
    }
}

/// The same value with another one in this place inside it. Everything beside that stays.
fn put_in(old: Option<&Value>, place: Option<&str>, value: Value) -> Value {
    let Some(place) = place else { return value };
    let mut all: Map<String, Value> = old.and_then(Value::as_object).cloned().unwrap_or_default();
    let (key, inside) = place.split_once('/').map_or((place, None), |(key, inside)| (key, Some(inside)));
    let new = put_in(all.get(key), inside, value);
    all.insert(key.to_owned(), new);
    all.into()
}

/// The lowest `Script N` that is free.
fn free(scripts: &[Script]) -> String {
    let taken = |name: &str| scripts.iter().any(|script| script.script_name == name);
    (1..).map(|n| format!("Script {n}")).find(|name| !taken(name)).unwrap_or_default()
}
