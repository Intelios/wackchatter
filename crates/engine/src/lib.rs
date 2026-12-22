//! The service behind the window.
//!
//! The window sends a [`Command`] and carries on. Whatever comes of it turns up in the next
//! [`View`], a snapshot it can draw as it is. Files, regex scripts and pictures are all dealt with
//! here, on threads of the engine's own, so nothing on screen ever waits for them.

mod portrait;
mod service;
mod transcript;

pub use portrait::Portrait;
pub use service::{Background, ChatLine, Command, Engine, Library, Picture, View};
pub use transcript::{Ending, HiddenBy, Reasoning, Row, Speaker, Transcript};
