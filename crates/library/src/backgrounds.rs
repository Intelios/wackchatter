//! The user's own backgrounds: a folder of pictures, each known by the name of its file.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use wackchatter_story::alphabet::Alphabetical;

use crate::files::{self, file_in, is_junk};
use crate::{Error, Library, Result};

/// The kinds of pictures there can be, by what their files end in.
pub const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// A picture somebody put into the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundFile {
    pub name: String,
    pub path: PathBuf,
    /// When it was last changed, in milliseconds since 1970.
    pub modified: Option<i64>,
}

pub(crate) fn is_picture(name: impl AsRef<OsStr>) -> bool {
    let name = name.as_ref();
    let ending = Path::new(name).extension().unwrap_or_default();
    !is_junk(name) && PICTURES.iter().any(|kind| ending.eq_ignore_ascii_case(kind))
}

/// The pictures right inside a folder, by name. One that isn't there has none.
fn pictures(folder: &Path) -> Result<Vec<BackgroundFile>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.map_err(Error::file(folder))?,
    };
    let file = |entry: fs::DirEntry| {
        let name = entry.file_name();
        let about = fs::metadata(entry.path()).ok().filter(|about| about.is_file() && is_picture(&name))?;
        let since = about.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok();
        let modified = since.and_then(|since| i64::try_from(since.as_millis()).ok());
        // One whose name isn't text could never be written into the settings.
        Some(BackgroundFile { name: name.into_string().ok()?, path: entry.path(), modified })
    };
    let mut all: Vec<_> = entries.flatten().filter_map(file).collect();
    all.sort_by_cached_key(|file| Alphabetical::of(&file.name));
    Ok(all)
}

impl Library {
    fn backgrounds_folder(&self) -> PathBuf {
        self.root.join("backgrounds")
    }

    /// Every background of the user's own, by name.
    pub fn backgrounds(&self) -> Result<Vec<BackgroundFile>> {
        pictures(&self.backgrounds_folder())
    }

    /// A background of the user's own, by the name in the settings.
    pub fn background(&self, name: &str) -> Option<PathBuf> {
        file_in(&self.backgrounds_folder(), name).filter(|path| is_picture(path.file_name().unwrap_or_default()))
    }

    /// Copies a picture into the library and says what it is called there. One that is there already
    /// is never written over: it may be another picture.
    pub fn add_background(&self, from: &Path) -> Result<String> {
        let name = from.file_name().unwrap_or_default();
        if !is_picture(name) {
            return Err(Error::NotAPicture(from.to_owned()));
        }
        let words = |part: Option<&OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
        let (stem, ending) = (words(from.file_stem()), words(from.extension()).to_lowercase());
        let stem = files::name(&stem).ok_or(Error::NoName(stem))?;
        let bytes = fs::read(from).map_err(Error::file(from))?;
        let folder = self.backgrounds_folder();
        let names = (1..).map(|n| if n == 1 { format!("{stem}.{ending}") } else { format!("{stem} ({n}).{ending}") });
        let name = names.into_iter().find(|name| !folder.join(name).exists()).unwrap_or_default();
        files::write(&folder.join(&name), &bytes)?;
        Ok(name)
    }

    pub fn remove_background(&self, name: &str) -> Result<()> {
        let Some(path) = self.background(name) else { return Ok(()) };
        fs::remove_file(&path).map_err(Error::file(&path))
    }

    /// Copies the backgrounds of the SillyTavern in this folder, or the pictures right inside it.
    /// Says which are new and how many were here already, by their names.
    pub fn import_backgrounds(&self, from: &Path) -> Result<(Vec<String>, usize)> {
        // Where one keeps them: what people added to it, what it comes with, and what older ones had.
        const FOLDERS: [&str; 4] =
            ["data/default-user/backgrounds", "default/content/backgrounds", "public/backgrounds", "backgrounds"];
        let mut found = Vec::new();
        for folder in FOLDERS {
            found.extend(pictures(&from.join(folder))?);
        }
        if found.is_empty() {
            found = pictures(from)?;
        }
        let (mut added, mut seen, mut here) = (Vec::new(), BTreeSet::new(), 0);
        for file in found.into_iter().filter(|file| seen.insert(file.name.clone())) {
            // People know these by their names, so none is given another one.
            if self.backgrounds_folder().join(&file.name).exists() {
                here += 1;
            } else {
                files::write(
                    &self.backgrounds_folder().join(&file.name),
                    &fs::read(&file.path).map_err(Error::file(&file.path))?,
                )?;
                added.push(file.name);
            }
        }
        Ok((added, here))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    #[test]
    fn a_background_is_added_beside_the_others_and_never_over_one() {
        let folder = tempfile::tempdir().unwrap();
        sample::write(folder.path(), false).unwrap();
        let library = Library::open(folder.path()).unwrap();
        let names = || library.backgrounds().unwrap().into_iter().map(|file| file.name).collect::<Vec<_>>();
        let before = names();

        let elsewhere = tempfile::tempdir().unwrap();
        let picture = elsewhere.path().join("Low tide.PNG");
        fs::write(&picture, b"one").unwrap();
        assert_eq!(library.add_background(&picture).unwrap(), "Low tide.png");
        fs::write(&picture, b"two").unwrap();
        assert_eq!(library.add_background(&picture).unwrap(), "Low tide (2).png");
        assert_eq!(fs::read(library.background("Low tide.png").unwrap()).unwrap(), b"one");
        assert_eq!(names().len(), before.len() + 2);

        let words = elsewhere.path().join("notes.txt");
        fs::write(&words, b"x").unwrap();
        assert!(library.add_background(&words).is_err());
        assert!(library.background("../settings.json").is_none());
        library.remove_background("Low tide.png").unwrap();
        library.remove_background("Low tide.png").unwrap();
        assert!(library.background("Low tide.png").is_none());
    }

    #[test]
    fn a_sillytavern_brings_its_backgrounds_once() {
        let folder = tempfile::tempdir().unwrap();
        sample::write(folder.path(), false).unwrap();
        let library = Library::open(folder.path()).unwrap();
        let tavern = tempfile::tempdir().unwrap();
        for (place, name) in
            [("data/default-user", "Harbour.jpg"), ("default/content", "Harbour.jpg"), ("default/content", "Moor.webp")]
        {
            let folder = tavern.path().join(place).join("backgrounds");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(name), place).unwrap();
        }
        let (added, here) = library.import_backgrounds(tavern.path()).unwrap();
        assert_eq!((added, here), (vec!["Harbour.jpg".to_owned(), "Moor.webp".to_owned()], 0));
        // What somebody put there themself comes before what everybody has.
        assert_eq!(fs::read(library.background("Harbour.jpg").unwrap()).unwrap(), b"data/default-user");
        assert_eq!(library.import_backgrounds(tavern.path()).unwrap(), (Vec::new(), 2));
        // A folder of pictures does as well.
        let plain = tavern.path().join("default/content/backgrounds");
        assert_eq!(library.import_backgrounds(&plain).unwrap(), (Vec::new(), 2));
    }
}
