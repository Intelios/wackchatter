//! Changing what a message says, where it stands.

use std::sync::Arc;

use rune::{Color, El, Key, KeyEvent, Span, TextEdit, TextStyle, Tx, col, row, text, text_input};
use wackchatter_engine::{Row, Transcript};
use wackchatter_story::ink::{Ink, ink};

use super::blocks::PROSE;
use super::message::Part;
use super::words::{Voice, along_letters};
use crate::app::App;
use crate::controls::{ghost, solid};
use crate::theme::{Theme, body};

/// What somebody is changing and hasn't saved.
#[derive(Debug)]
pub struct Edit {
    pub chat: Arc<str>,
    pub message: Arc<str>,
    /// Which take of it.
    pub take: usize,
    pub part: Part,
    pub text: TextEdit,
    /// What it said.
    pub was: Arc<str>,
    /// It has been saved, and the chat doesn't show that yet.
    pub sent: bool,
}

impl Edit {
    /// `None` when the message has no such part.
    pub fn new(chat: &Arc<str>, said: &Row, part: Part) -> Option<Self> {
        let was = Arc::clone(part.of(said)?);
        let mut text = TextEdit::new(was.to_string());
        text.set_caret(was.len());
        let message = Arc::clone(&said.id);
        Some(Self { chat: Arc::clone(chat), message, take: said.swipe, part, text, was, sent: false })
    }

    pub fn is_of(&self, message: &str, part: Part) -> bool {
        self.part == part && *self.message == *message
    }

    /// Whether it is still about what the chat says.
    pub fn stands(&self, chat: &Transcript) -> bool {
        if *self.chat != *chat.chat {
            return true;
        }
        let said = chat.rows.iter().rfind(|said| said.id == self.message && said.swipe == self.take);
        said.and_then(|said| self.part.of(said)).is_some_and(|now| !self.sent || *now == self.was)
    }
}

/// What the field somebody edits this in is called.
pub fn name(message: &str, part: Part) -> String {
    let part = if part == Part::Words { "words" } else { "thoughts" };
    format!("edit {part} {message}")
}

/// The field, and under it what to do with it.
pub fn view(said: &Row, part: Part, edit: &TextEdit, theme: &Theme) -> El {
    let (accent, on_it, line) = if said.yours {
        (theme.me, theme.me_ink, theme.me_line)
    } else {
        (theme.accent, theme.accent_ink, theme.accent_line)
    };
    let style = match part {
        Part::Words => PROSE,
        Part::Thoughts => TextStyle { line_height: 23.1, ..TextStyle::new(14.0, 400.0) },
    };
    let done = |save: bool| {
        let id = Arc::clone(&said.id);
        move |app: &mut App, tx: &mut Tx| app.finish_edit(&id, part, save, tx)
    };
    let cancel = done(false);
    let (id, voice) = (Arc::clone(&said.id), Voice::new(&said.speaker.colors.speech, said.yours, theme));
    let field = text_input(edit, style)
        .key(name(&said.id, part))
        .w_full()
        .color(theme.text)
        .caret(accent, line)
        .spans(inked(&edit.text, voice, accent, theme))
        .spellcheck(true)
        .return_inserts_newline(true)
        .reveal_caret_on_focus(true)
        .no_focus_ring()
        .label_static(if part == Part::Words { "Edit message" } else { "Edit reasoning" })
        .on_edit_opt(move |app: &mut App| {
            app.edits.iter_mut().find(|edit| edit.is_of(&id, part)).map(|edit| &mut edit.text)
        })
        .on_submit(done(true))
        .on_input_key(move |app: &mut App, event: &KeyEvent, tx: &mut Tx| {
            let leave = event.key == Key::Escape;
            if leave {
                cancel(app, tx);
            }
            leave
        });
    let hint = text("⌘↵ saves · Esc cancels").font(body(12.0, 400.0)).color(theme.faint).nowrap();
    let under = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(10.0)
        .mt(8.0)
        .pt(10.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.line)
        .child(hint)
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(ghost("Cancel", theme).on_press(done(false)))
                .child(solid("Save", accent, on_it).on_press(done(true))),
        );
    let editor = col().w_full().child(field).child(under);
    if said.yours && part == Part::Words {
        // Your bubble is one already.
        return editor;
    }
    editor.px(17.0).pt(13.0).pb(11.0).radius(16.0).fill(theme.raised).border(1.0, line)
}

/// The colours of text while somebody writes it.
fn inked(words: &str, voice: Voice, accent: Color, theme: &Theme) -> Vec<Span> {
    let mut spans = Vec::new();
    for (range, ink) in ink(words) {
        let color = match ink {
            Ink::Act => theme.muted,
            Ink::Code => theme.code,
            Ink::Macro => theme.accent,
            Ink::Command => continue,
            Ink::Say => match &voice {
                Voice::Plain => accent,
                Voice::One(color) => *color,
                Voice::Many(colors) => {
                    along_letters(&words[range.clone()], colors, |at, color| {
                        spans.push(Span::new(range.start + at.start, range.start + at.end).color(color));
                    });
                    continue;
                }
            },
        };
        spans.push(Span::new(range.start, range.end).color(color));
    }
    spans
}
