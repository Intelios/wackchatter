use std::path::{Path, PathBuf};

use wackchatter_story::chat::NotAChat;

/// What can go wrong with a library, worded for the person whose library it is.
#[derive(Debug)]
pub enum Error {
    NoLibrary(PathBuf),
    /// A 3.x library, which this app only ever copies.
    NotACopy(PathBuf),
    /// Last opened by a version whose database this one can't read.
    Older,
    /// Written by a version newer than this one.
    Newer,
    /// The folder a copy should go to has something in it already.
    NotEmpty(PathBuf),
    /// A folder inside another, one of which was to be copied onto the other.
    Overlapping,
    File {
        path: PathBuf,
        error: std::io::Error,
    },
    Database(rusqlite::Error),
    /// Whoever wanted it didn't want it any more.
    Stopped,
    /// Another app has the library open.
    InUse,
    /// Somebody else saved the chat, or deleted it, since it was read.
    Changed,
    /// This match of a tournament is over already.
    Played,
    /// Something else has the name already. `what` is what the two are.
    Taken {
        what: &'static str,
        name: String,
    },
    /// A folder that was to go into one inside it.
    IntoItself(String),
    /// Nothing of this can be the name of a file.
    NoName(String),
    /// Somebody took the card away while it was worked on.
    Gone,
    NotAChat(NotAChat),
    /// Not one this app can show.
    NotAPicture(PathBuf),
    /// Readable, and not what it should be.
    Damaged {
        path: PathBuf,
        why: String,
    },
}

impl Error {
    pub(crate) fn file(path: &Path) -> impl FnOnce(std::io::Error) -> Self {
        move |error| Self::File { path: path.to_owned(), error }
    }

    pub(crate) fn damaged(path: &Path, why: impl std::fmt::Display) -> Self {
        Self::Damaged { path: path.to_owned(), why: why.to_string() }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoLibrary(path) => write!(f, "There is no WackChatter library in {}.", path.display()),
            Self::NotACopy(path) => {
                write!(f, "{} belongs to WackChatter 3. WackChatter 4 works on a copy of it.", path.display())
            }
            Self::Older => f.write_str(
                "This library was last opened by an older WackChatter. Open it once in WackChatter 3.3, then try again.",
            ),
            Self::Newer => f.write_str("This library was last opened by a newer WackChatter than this one."),
            Self::NotEmpty(path) => write!(f, "{} already has something in it.", path.display()),
            Self::Overlapping => f.write_str("A library can't be copied into itself. Pick a folder outside it."),
            Self::File { path, error } => write!(f, "{} couldn't be read or written: {error}", path.display()),
            Self::Database(error) => write!(f, "The chats couldn't be read or written: {error}"),
            Self::Stopped => f.write_str("Stopped before it was done."),
            Self::InUse => f.write_str(
                "The chats are open somewhere else, and moving them now could damage them. Close every other \
                 WackChatter and try again.",
            ),
            Self::Changed => f.write_str("Another WackChatter changed this chat in the meantime. Open it again to go on."),
            Self::Played => f.write_str("This match has been played already."),
            Self::Taken { what, name } => write!(f, "There is a {what} called “{name}” already."),
            Self::IntoItself(name) => write!(f, "“{name}” can't go into itself."),
            Self::NoName(name) => write!(f, "“{name}” can't be the name of a file."),
            Self::Gone => f.write_str("This card isn't in your library any more."),
            Self::NotAChat(why) => why.fmt(f),
            Self::NotAPicture(path) => {
                write!(f, "{} isn't a picture this app can show.", path.file_name().unwrap_or_default().display())
            }
            Self::Damaged { path, why } => write!(f, "{} is damaged: {why}", path.display()),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::File { error, .. } => Some(error),
            Self::Database(error) => Some(error),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}
