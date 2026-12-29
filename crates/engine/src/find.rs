//! Finding words in a chat, as they are on screen.

use std::ops::Range;
use std::sync::Arc;

use wackchatter_story::find::Haystack;
use wackchatter_story::markdown::texts;

use crate::transcript::Row;

/// Everywhere some words are in the chat on screen. What is still being written isn't looked through.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// Another one has another.
    pub number: u64,
    pub chat: Arc<str>,
    pub words: Arc<str>,
    /// From the first message to the last.
    pub hits: Arc<[Hit]>,
}

/// Where they are once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// Which of the chat's rows, and what it was then.
    pub message: usize,
    pub revision: u64,
    pub piece: usize,
    /// Which of the piece's texts, in the order they are drawn, and where in it.
    pub text: usize,
    pub range: Range<usize>,
}

pub(crate) fn find(rows: &[Arc<Row>], words: &str) -> Arc<[Hit]> {
    let mut hits = Vec::new();
    for (message, row) in rows.iter().enumerate() {
        for (piece, blocks) in row.pieces.iter().enumerate() {
            for (text, said) in texts(blocks).into_iter().enumerate() {
                let found = Haystack::new(said).find(words);
                hits.extend(found.into_iter().map(|range| Hit { message, revision: row.revision, piece, text, range }));
            }
        }
    }
    hits.into()
}
