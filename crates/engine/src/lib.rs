//! The service behind the window.
//!
//! The window sends a [`Command`] and carries on. Whatever comes of it turns up in the next
//! [`View`], a snapshot it can draw as it is. Files, regex scripts and pictures are all dealt with
//! here, on threads of the engine's own, so nothing on screen ever waits for them.

mod background;
pub mod cast;
pub mod cocreator;
pub mod model;
mod pieces;
mod portrait;
mod service;
mod transcript;

pub use background::Background;
pub use pieces::Pieces;
pub use portrait::Portrait;
pub use service::{ChatLine, Command, Engine, Library, View};
pub use transcript::{Ending, HiddenBy, Reasoning, Row, Speaker, Transcript};
