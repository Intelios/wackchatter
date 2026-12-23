//! The colours of text while somebody writes it.

use rune::{Color, Span};
use wackchatter_story::ink::{Ink, ink};

use super::words::{Voice, along_letters};
use crate::theme::Theme;

/// `command` is for the name of one, where that is what a slash begins.
pub fn inked(words: &str, voice: &Voice, command: Option<Color>, theme: &Theme) -> Vec<Span> {
    let mut spans = Vec::new();
    for (range, ink) in ink(words) {
        let color = match ink {
            Ink::Act => theme.muted,
            Ink::Code => theme.code,
            Ink::Macro => theme.accent,
            Ink::Command => match command {
                Some(color) => color,
                None => continue,
            },
            Ink::Say => match voice {
                Voice::Plain => continue,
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
