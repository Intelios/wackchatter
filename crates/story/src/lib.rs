//! What a roleplay is made of: characters, presets, macros, lore, regex scripts, and how a chat
//! becomes a request.
//!
//! Nothing here opens a file, talks to a server or draws. The formats are SillyTavern's, and the
//! rules that keep other people's cards and presets working are pinned by tests beside the code.

pub mod alphabet;
pub mod arena;
pub mod card;
pub mod chat;
pub mod color;
pub mod commands;
pub mod dialogue;
pub mod dice;
pub mod draft;
pub mod find;
pub mod ink;
pub mod js;
pub mod loose;
pub mod lore;
pub mod macros;
pub mod markdown;
pub mod marks;
pub mod memory;
pub mod palette;
pub mod passage;
pub mod preset;
pub mod prompt;
pub mod quote;
pub mod random;
pub mod recap;
pub mod regex;
pub mod scene;
pub mod sketch;
pub mod snippets;
pub mod tokens;
