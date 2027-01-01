//! Finds what is misspelled in English, and what somebody meant.
//!
//! It has two questions to answer: [`Speller::check`] says which words of a text are wrong, and [`Speller::suggest`]
//! what one of them was meant to be. Both go by how likely things are. How common is this word? How often do people
//! make this slip? What stands next to it? All of that was counted in public texts, once, by the examples beside this
//! crate, and is packed into `words/en.words`. What is only right for one person comes in as [`Own`]: names and words
//! of their world, and what they meant before by what they typed.
//!
//! - [`split`]: what is a word at all.
//! - [`words`] and [`tree`]: every word there is, and how common it is.
//! - [`slips`]: how people get words wrong, and the search for what was meant. [`learn`] is where that comes from.
//! - [`near`]: which words go together, and [`mixed`]: right words in the wrong place.
//! - [`talk`]: what is in no dictionary and still right.

mod english;
pub mod learn;
pub mod letters;
pub mod mixed;
pub mod near;
mod own;
pub mod slips;
pub mod split;
pub mod talk;
pub mod tree;
pub mod words;

pub use english::{Kind, Mark, Speller, between};
pub use own::{Heard, Own};
