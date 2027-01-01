//! The service behind the window.
//!
//! The window sends a [`Command`] and carries on. Whatever comes of it turns up in the next
//! [`View`], a snapshot it can draw as it is. Files, regex scripts and pictures are all dealt with
//! here, on threads of the engine's own, so nothing on screen ever waits for them.

mod almanac;
pub mod arena;
mod background;
mod bench;
mod books;
pub mod cast;
pub mod cocreator;
mod find;
mod gallery;
pub mod inspect;
mod kept;
mod ledger;
pub mod links;
pub mod memory;
pub mod model;
pub mod models;
mod open;
mod parcels;
mod people;
mod pictures;
mod pieces;
mod portrait;
mod reply;
mod safe;
mod service;
pub mod session;
mod sheet;
mod stats;
pub mod studio;
mod transcript;
mod vocabulary;
pub mod workshop;

pub use background::Background;
pub use bench::{Bench, Share, Weight};
pub use books::{Bookcase, Drawn, OpenBook, Tome};
pub use find::{Finding, Hit};
pub use gallery::{Effect, Gallery, Hang, Hung};
pub use parcels::{Arrived, Offer};
pub use people::{CROP, Cabinet, Facts, Person, Somebody, Sought, by_use};
pub use pictures::{Cut, Pictures};
pub use pieces::Pieces;
pub use portrait::Portrait;
pub use safe::{Care, Safe};
pub use service::{
    Act, Amend, Arrange, Beginning, Change, ChatLine, Choose, Command, Craft, Desk, Engine, Folders, Leaf, Library,
    Older, Outside, Picked, Play, Recast, Remember, Retell, Rules, Shelve, Sit, Sketching, Spell, State, Tried, Tune,
    View, Work,
};
pub use sheet::{Fold, Notes, Reading, Sheet, Text, Update};
pub use transcript::{
    Again, Cached, Drafted, Ending, HiddenBy, Live, Prompt, Reasoning, Row, Speaker, Stage, Transcript,
};
pub use vocabulary::Vocabulary;
