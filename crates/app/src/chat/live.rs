//! The reply that is being written: dots until there is something of it, then its thoughts, then its
//! words. In the list it is the message after the last, and keeps its name there once it is finished.

use std::sync::Arc;

use rune::{El, col, memo};
use wackchatter_engine::{Live, Row};

use super::message::{BESIDE_FACE, Edits, Sight, Stance, UNDER_HEAD, head, piece, placed};
use crate::app::App;
use crate::dots::{self, Dots};
use crate::faces::Size;

/// The dots start a little to the left of where the words will.
const OUT: f32 = 8.0;
/// Room they leave between the name and what comes under them, and how far under it they reach.
const TALL: f32 = 44.0;
const UNDER: f32 = 4.0;

/// How wide the dots of a reply are in a column this wide.
pub fn dots_width(column: f32) -> f32 {
    column - Size::MEDIUM.across - BESIDE_FACE + OUT
}

/// A piece of it, called this.
pub fn view(app: &App, live: &Live, said: &Arc<Row>, n: usize, name: String, sight: Sight<'_>) -> El {
    let stance = Stance { growing: true, turned: app.turned(&said.id), ..Stance::default() };
    if live.is_silent() {
        let dots = app.dots.as_ref().map(|(_, dots)| Dots::view(dots));
        let dots = dots.map(|dots| dots.absolute(-OUT, TALL + UNDER - dots::HEIGHT).w(dots_width(sight.width)));
        let line = col().w_full().h(TALL).children(dots);
        let line = match stance.turned {
            Some(turn) => turn.arrive(line),
            None => line,
        };
        let line = col().w_full().mt(UNDER_HEAD).child(line);
        let inside = col().grow(1.0).min_w(0.0).child(head(said, sight)).child(line);
        return placed(said, true, true, &stance, inside, sight.theme).key(name);
    }
    // Its marks say which pieces have something new.
    let same = (live.number, live.marks[n], said.pieces.len(), app.look.revision, &stance, sight.width.to_bits());
    memo(name, same, || piece(said, n, &stance, Edits::default(), sight))
}
