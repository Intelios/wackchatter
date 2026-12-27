//! Where the library is and how it is kept safe.

use std::path::PathBuf;
use std::sync::Arc;

use wackchatter_library::{Binned, Verdict};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Safe {
    pub root: PathBuf,
    /// What it goes by outside, in the usage log and in links.
    pub goes_by: String,
    /// Where it would be if nobody had moved it. `None` when it can't be moved.
    pub usual: Option<PathBuf>,
    /// What to know about the folder it is in.
    pub warnings: Arc<[String]>,
    /// Its bytes and how many files they are in, once somebody wanted to know.
    pub size: Option<(u64, usize)>,
    /// The deleted chats, the last one first, once somebody wanted to know.
    pub bin: Option<Arc<[Binned]>>,
    /// The 3.x library it was copied from, and when.
    pub origin: Option<(PathBuf, i64)>,
    /// How many chats came from there when this one was opened.
    pub fetched: usize,
    /// How far a backup is, from 0 to 1, while one is made.
    pub backing_up: Option<f32>,
    /// What became of the folder somebody typed, by what they typed.
    pub verdict: Option<Arc<(String, Verdict)>>,
    /// What came of the last move, or of the last time it was brought up to date.
    pub told: Option<Arc<str>>,
}

/// What to do with the library as a whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Care {
    /// See how large it is and what is in the bin.
    Look,
    /// Put all of it into this file, with the keys or without.
    BackUp { to: PathBuf, keys: bool },
    /// Take a chat out of the bin, and open it.
    Restore(String),
    /// Throw one away for good, or all of them.
    Discard(Option<String>),
    /// See whether the library could be in this folder. Nothing forgets about it.
    Consider(String),
    /// Have it there from now on: moved into the folder, or the one used that is there already.
    Settle(PathBuf),
    /// Use the usual place again, whatever is in it. The one that is somewhere else stays there.
    GoHome,
    /// Fetch what is new in the 3.x library it was copied from, and keep what was done here.
    Renew,
}
