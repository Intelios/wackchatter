//! A character's card, set out to be read: on a page of its own, beside a chat, and over the
//! greeting the chat began with.

use std::sync::Arc;

use serde_json::Value;
use wackchatter_library::Character;
use wackchatter_story::card::openings::Openings;
use wackchatter_story::card::reading::{Section, sections};
use wackchatter_story::card::sheet::{folds, glimpse, notes, readable, updates, words};
use wackchatter_story::card::{Card, sheet};
use wackchatter_story::js;
use wackchatter_story::markdown::{Block, read};
use wackchatter_story::scene::Scene;
use wackchatter_story::tokens::Counter;

/// Everything on a card, for whoever wants to know what they have there.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    /// The name of its file.
    pub card: Arc<str>,
    /// What whoever made it has to say. It can be nothing.
    pub notes: Vec<Block>,
    /// What came with each version of it, the newest first.
    pub updates: Vec<Update>,
    pub folds: Vec<Fold>,
    /// How many entries its own lorebook has.
    pub entries: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    /// Which version it is, or nothing.
    pub label: String,
    pub text: Vec<Block>,
}

/// A part of a card, folded until somebody wants to read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    pub label: String,
    /// What all of it takes of a request.
    pub tokens: usize,
    /// More than one only for greetings, each to be read on its own.
    pub texts: Vec<Text>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub text: Arc<str>,
    pub tokens: usize,
    /// How it begins: two paragraphs, each on one line.
    pub begins: [String; 2],
}

impl Sheet {
    pub(crate) fn of(character: &Character, you: &str, counter: &Counter) -> Self {
        let (card, name) = (&character.card, character.name());
        let fold = |sheet::Fold { label, texts }| {
            let texts = texts.into_iter().map(|raw| {
                let text = readable(&raw, name, you);
                Text { begins: glimpse(&text), text: text.into(), tokens: counter.text(&raw) }
            });
            let texts: Vec<Text> = texts.collect();
            Fold { label, tokens: texts.iter().map(|text| text.tokens).sum(), texts }
        };
        let update = |sheet::Update { label, text }| Update { label, text: read(&text) };
        let entries = card.data().get("character_book").and_then(|book| book.get("entries"));
        Self {
            card: character.file.avatar.as_str().into(),
            notes: read(&notes(card, name, you)),
            updates: updates(card, name, you).into_iter().map(update).collect(),
            folds: folds(card).into_iter().map(fold).collect(),
            entries: entries.and_then(Value::as_array).map_or(0, Vec::len),
        }
    }
}

/// The card a chat is played with, in the sections it is read in while the chat goes on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// Nothing only when there is no such card any more.
    pub sections: Vec<Section>,
    /// How each of them reads.
    pub blocks: Vec<Vec<Block>>,
}

impl Reading {
    pub(crate) fn of(card: &Card, scene: &Scene) -> Self {
        let sections = sections(card, |text| scene.fill(text, "card"));
        Self { blocks: sections.iter().map(|section| read(&section.text)).collect(), sections }
    }
}

/// What a card's creator says about it at its first message, where the greetings are to choose from.
#[derive(Clone, Debug, PartialEq)]
pub struct Notes {
    pub before: Vec<Block>,
    /// What is said about each greeting, when that is what they say.
    pub lines: Vec<Vec<Block>>,
    pub after: Vec<Block>,
}

impl Notes {
    pub(crate) fn of(card: &Card, scene: &Scene) -> Option<Self> {
        let notes = words(&scene.fill(card.text("creator_notes"), "creator_notes"));
        if js::trim(&notes).is_empty() {
            return None;
        }
        let Openings { before, lines, after } = Openings::read(&notes, card.greetings().len());
        let lines = lines.iter().map(|line| read(line)).collect();
        Some(Self { before: read(&before), lines, after: read(&after) })
    }
}
