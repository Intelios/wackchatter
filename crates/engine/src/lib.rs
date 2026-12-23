//! The service behind the window.
//!
//! The window sends a [`Command`] and carries on. Whatever comes of it turns up in the next
//! [`View`], a snapshot it can draw as it is. Files, regex scripts and pictures are all dealt with
//! here, on threads of the engine's own, so nothing on screen ever waits for them.

mod background;
pub mod cast;
pub mod cocreator;
pub mod inspect;
mod ledger;
pub mod model;
mod open;
mod people;
mod pieces;
mod portrait;
mod reply;
mod service;
mod transcript;

pub use background::Background;
pub use people::{Facts, Person, Somebody, by_use};
pub use pieces::Pieces;
pub use portrait::Portrait;
pub use service::{Act, ChatLine, Command, Desk, Engine, Folders, Library, Picked, State, View};
pub use transcript::{Again, Drafted, Ending, HiddenBy, Live, Reasoning, Row, Speaker, Stage, Transcript};
