//! Bringing files along into a newer copy of the library they came from.
//!
//! There are three of each: as it was when the first copy was made, as it is here, and as it is in
//! 3.x now. Whichever changed since is taken. If both did, both are kept, because only their owner
//! can say which is right.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use wackchatter_story::js;

use super::{Dates, Kept, carry};
use crate::{Error, Result, STAMP, UNSAVED, files};

/// What a file's name gets when 3.x's has it already.
const OURS: &str = " (from WackChatter 4)";

/// Something that is one thing for the person whose it is, and the files it is in.
type Thing = Vec<(PathBuf, i64)>;

/// What a file is part of. A card is known by its name alone, wherever it is, and a persona has a
/// face in a file of its own.
fn thing(file: &Path) -> String {
    let name = || file.file_name().unwrap_or_default().to_string_lossy();
    match file.iter().next().and_then(OsStr::to_str) {
        Some("characters") => format!("characters/{}", name()),
        Some("personas") => format!("personas/{}", file.file_stem().unwrap_or_default().to_string_lossy()),
        _ => file.to_string_lossy().into_owned(),
    }
}

/// What the files are part of that go this way. The rest is brought along by those who know what is
/// in it.
fn things(dates: &Dates) -> BTreeMap<String, Thing> {
    let mut all: BTreeMap<String, Thing> = BTreeMap::new();
    let others = |file: &Path| {
        let first = file.iter().next().and_then(OsStr::to_str);
        matches!(first, Some("backups" | "settings.json" | "secrets.json" | STAMP | UNSAVED | ".wackchatter"))
    };
    for (file, date) in dates.iter().filter(|(file, _)| !others(file)) {
        all.entry(thing(file)).or_default().push((file.clone(), *date));
    }
    all
}

/// The same thing without where it is, for a card that was only put into another folder.
fn inside(thing: Option<&Thing>) -> Option<Vec<(PathBuf, i64)>> {
    let card = |file: &Path| file.starts_with("characters");
    let part = |(file, date): &(PathBuf, i64)| {
        (if card(file) { file.file_name().unwrap_or_default().into() } else { file.clone() }, *date)
    };
    Some(thing?.iter().map(part).collect())
}

/// Brings what was done to the files in `here` over into `fresh`. `base` is how they were when `here`
/// was copied, and `theirs` how they came with `fresh`.
pub(super) fn bring(here: &Path, fresh: &Path, base: &Dates, theirs: &Dates, kept: &mut Kept) -> Result<()> {
    let (base, ours, theirs) = (things(base), things(&super::dates(here)?), things(theirs));
    let names: BTreeSet<&String> = base.keys().chain(ours.keys()).collect();
    for name in names {
        let (was, mine, new) = (base.get(name), ours.get(name), theirs.get(name));
        let Some(mine) = mine else {
            // Deleted here, unless 3.x went on with it.
            if let Some(new) = new.filter(|new| inside(was) == inside(Some(new))) {
                remove(fresh, new)?;
            }
            continue;
        };
        let changed = inside(was) != inside(Some(mine));
        let moved = was.is_some_and(|was| was[0].0 != mine[0].0);
        match new {
            // Deleted in 3.x, and nobody touched it here.
            None if !changed => {}
            Some(new) if !changed || same(here, mine, fresh, new)? => {
                if moved && new[0].0 != mine[0].0 {
                    let (from, to) = (fresh.join(&new[0].0), fresh.join(&mine[0].0));
                    carry(&from, &to)?;
                    fs::remove_file(&from).map_err(Error::file(&from))?;
                    kept.files += 1;
                }
            }
            Some(new) if inside(was) != inside(Some(new)) => {
                beside(here, mine, fresh)?;
                kept.files += 1;
                kept.files_twice += 1;
            }
            new => {
                if let Some(new) = new {
                    remove(fresh, new)?;
                }
                for (file, _) in mine {
                    carry(&here.join(file), &fresh.join(file))?;
                }
                kept.files += 1;
            }
        }
    }
    folders(here, fresh, base.values().flatten().map(|(file, _)| file))
}

fn remove(root: &Path, thing: &Thing) -> Result<()> {
    for (file, _) in thing {
        let path = root.join(file);
        fs::remove_file(&path).map_err(Error::file(&path))?;
    }
    Ok(())
}

/// Whether the two say the same after all.
fn same(here: &Path, mine: &Thing, fresh: &Path, new: &Thing) -> Result<bool> {
    let read = |root: &Path, thing: &Thing| -> Result<Vec<Vec<u8>>> {
        let read = |(file, _): &(PathBuf, i64)| fs::read(root.join(file)).map_err(Error::file(&root.join(file)));
        thing.iter().map(read).collect()
    };
    Ok(mine.len() == new.len() && read(here, mine)? == read(fresh, new)?)
}

/// Puts what is here next to what came from 3.x, under a name that says where it is from.
fn beside(here: &Path, mine: &Thing, fresh: &Path) -> Result<()> {
    let persona = mine[0].0.starts_with("personas");
    let stem = |file: &Path| file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let named = |file: &Path, ending: &str| {
        let kind = file.extension().map(|kind| format!(".{}", kind.to_string_lossy())).unwrap_or_default();
        file.with_file_name(format!("{}{ending}{kind}", stem(file)))
    };
    // A persona's file is called after nothing anybody reads.
    let endings = (1..).map(|n| match (persona, n) {
        (true, n) => format!("-{}", n + 3),
        (false, 1) => OURS.to_owned(),
        (false, n) => format!("{OURS} ({n})"),
    });
    let taken = |ending: &String| {
        let there = |(file, _): &(PathBuf, i64)| {
            let file = named(file, ending);
            // Two cards can't have the same name, in whatever folders they are.
            let everywhere = |all: Vec<PathBuf>| all.iter().any(|one| one.file_name() == file.file_name());
            let card = file.starts_with("characters");
            fresh.join(&file).exists() || card && super::list_files(&fresh.join("characters")).is_ok_and(everywhere)
        };
        mine.iter().any(there)
    };
    let ending = endings.into_iter().find(|ending| !taken(ending)).unwrap_or_default();
    for (file, _) in mine {
        let (from, to) = (here.join(file), fresh.join(named(file, &ending)));
        carry(&from, &to)?;
        if persona && file.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("json")) {
            rename_persona(&to, &ending)?;
        }
    }
    Ok(())
}

/// Has a persona that is there twice say so, and find its face where that is now.
fn rename_persona(path: &Path, ending: &str) -> Result<()> {
    let text = fs::read_to_string(path).map_err(Error::file(path))?;
    let Ok(Value::Object(mut persona)) = js::parse(&text) else { return Ok(()) };
    if let Some(Value::String(name)) = persona.get_mut("name") {
        name.push_str(OURS);
    }
    if let Some(Value::String(face)) = persona.get_mut("avatar")
        && let Some((stem, kind)) = face.rsplit_once('.')
    {
        *face = format!("{stem}{ending}.{kind}");
    }
    files::write(path, js::stringify_readable(&persona).as_bytes())
}

/// Folders for cards that were made here and have none in them.
fn folders<'a>(here: &Path, fresh: &Path, was: impl Iterator<Item = &'a PathBuf>) -> Result<()> {
    let were: BTreeSet<&Path> = was.flat_map(|file| file.ancestors()).collect();
    let mut open = vec![PathBuf::from("characters")];
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(here.join(&folder)).into_iter().flatten().flatten() {
            let inside = folder.join(entry.file_name());
            if !entry.path().is_dir() {
                continue;
            }
            if !were.contains(&*inside) {
                let made = fresh.join(&inside);
                fs::create_dir_all(&made).map_err(Error::file(&made))?;
            }
            open.push(inside);
        }
    }
    Ok(())
}
