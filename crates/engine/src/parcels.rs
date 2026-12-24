//! Files somebody brings along, from Finder or anywhere else.

use std::path::PathBuf;
use std::sync::Arc;

use wackchatter_library::Parcel;

/// What is held over the window, and wasn't let go yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub files: Vec<PathBuf>,
    /// What each is, and what it is called.
    pub parcels: Vec<(Parcel, String)>,
}

/// What came into the library of what was let go last.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrived {
    /// Another one has another.
    pub number: u64,
    pub parcels: Arc<[(Parcel, String)]>,
}
