//! Other chats that something goes on in: a portrait each, with a ring that goes out from it while a
//! reply is written, and a dot once there is one to read.

use std::sync::Arc;

use rune::{Beat, Cursor, Easing, El, LoopSpec, Sequence, Tx, el, row, text};
use wackchatter_engine::{ChatLine, State};

use super::{apart, over};
use crate::app::App;
use crate::controls::QUICK;
use crate::faces::{Size, face};
use crate::theme::{SETTLE, Theme, body, tint};

pub const FACE: Size = Size { across: 26.0, letter: 12.5 };
/// More than these are only counted.
const SHOWN: usize = 6;

const PING: &[Beat] =
    &[Beat::new(0.0).opacity(1.0).scale(0.85), Beat::new(1.6).opacity(0.0).scale(1.25).easing(Easing::EASE_OUT)];

/// All of them, after a line that sets them apart. Pressing one goes there.
pub fn view(app: &App) -> Option<El> {
    let theme = &app.look.theme;
    let line = |id: &str| app.view.chats.iter().find(|line| line.chat.id == id);
    // Home says it of whoever stands in the line there.
    let elsewhere = |id: &&Arc<str>| line(id).is_some_and(|line| !app.is_in_line(&line.chat.character));
    let others: Vec<&Arc<str>> = app.island.others.iter().filter(elsewhere).collect();
    if others.is_empty() {
        return None;
    }
    let faces = others.iter().filter_map(|id| line(id)).take(SHOWN).map(|line| {
        let what = if line.state == State::Writing { "is writing" } else { "has something new" };
        let what = format!("{} {what} · {}", line.character.name, line.chat.title);
        let id = line.chat.id.clone();
        button()
            .key(format!("other {id}"))
            .w(36.0)
            .label(what.clone())
            .help(what)
            .on_press(move |app: &mut App, tx: &mut Tx| app.open_chat(id.clone(), tx))
            .child(portrait(line, FACE, theme, app.still.get()))
    });
    let more = others.len().saturating_sub(SHOWN);
    let more = (more > 0).then(|| {
        let count = text(format!("+{more}")).font(body(12.0, 600.0)).color(theme.muted);
        let count = button().key("more").px(8.0).label(format!("{more} more chats")).child(count);
        // They are wherever they are: the search has every chat there is.
        count.on_press(|app: &mut App, tx: &mut Tx| app.search(tx))
    });
    Some(row().items_center().gap(4.0).child(apart()).children(faces).children(more))
}

fn button() -> El {
    el().h(36.0).center().radius(18.0).hover_fill(over()).hover_motion(QUICK, QUICK).cursor(Cursor::Pointer)
}

/// Who a chat is with, and what goes on in it.
pub fn portrait(line: &ChatLine, size: Size, theme: &Theme, still: bool) -> El {
    let who = &line.character;
    let whole = el().child(face(theme, who.portrait.as_deref(), &who.name, false, size));
    match line.state {
        State::Quiet => whole,
        State::Writing => {
            let accent = tint(&who.colors.aura).at(0.77, 0.15, 1.0);
            whole.child(ring(size.across, 2.0, accent, PING, still))
        }
        State::Unread => {
            let dot = el().w(9.0).h(9.0).radius(4.5).fill(theme.soft);
            whole.child(
                el().pin(None, Some(-3.0), Some(-3.0), None)
                    .w(13.0)
                    .h(13.0)
                    .radius(6.5)
                    .center()
                    .fill(theme.island)
                    .child(dot),
            )
        }
    }
}

/// A ring that goes out from around something this wide, over and over.
pub fn ring(across: f32, width: f32, color: rune::Color, ping: &'static [Beat], still: bool) -> El {
    const OUT: f32 = 4.0;
    let ring = el()
        .pin(Some(-OUT), Some(-OUT), Some(-OUT), Some(-OUT))
        .radius(across / 2.0 + OUT)
        .border(width, color)
        .inert();
    if still { ring } else { ring.looping(LoopSpec::sequence(Sequence::new(ping).repeating())) }
}

/// The one around whoever writes in the chat on screen.
pub const WIDER: &[Beat] =
    &[Beat::new(0.0).opacity(0.9).scale(0.8), Beat::new(1.6).opacity(0.0).scale(1.35).easing(SETTLE)];
