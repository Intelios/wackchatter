//! The transcript: every message of a chat in one list, however long it is.
//!
//! A row of the list is a piece of a message, not all of it. A row is laid out in the frame it
//! scrolls into view, and a page of text takes longer than a frame has.

mod blocks;
mod copying;
mod message;
mod plan;
mod words;

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use rune::{Align, Cx, El, GrowthSpec, ScrollSpec, Shadow, TextStyle, VirtualFill, col, el, memo, text};
use rune_kit::{ScrollBar, ScrollBarStyle};
use wackchatter_engine::{Row, Transcript};

use self::message::{Sight, Stance, piece};
pub use self::message::{Turn, Way};
use self::plan::Place;
pub use self::plan::Plan;
#[cfg(test)]
pub use self::words::balanced;
use crate::app::App;
use crate::faces::{Size, face};
use crate::theme::{COLUMN, Theme, body, display};

/// Room beside the column.
const BESIDE: f32 = 32.0;
/// Under the island, and what is left at the end of a chat.
const ABOVE: f32 = 86.0;
const BELOW: f32 = 24.0;
/// How far words fade out at the top, under the island, and at the bottom.
const FADE: [f32; 2] = [96.0, 28.0];
/// The widest a line about the character gets: sixty zeros.
const INTRO: f32 = 579.42;
/// A piece that says nothing.
const SHORTEST: f32 = 27.0;
/// How much is laid out beyond the window, in windows, and how near its end may come before more
/// is. Little, because all of it is laid out in the same frame.
const BEYOND: [f32; 2] = [0.25, 0.1];

pub fn view(app: &App, chat: &Arc<Transcript>, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let (width, scale) = (column(cx), cx.env().scale);
    app.width.set(width);
    let plan = &app.plan;
    plan.want(width, scale);
    // Heights from before the window changed size are still the best guess there is.
    let stale = plan.is_stale(width, scale);
    let version = (plan.version, stale, width.to_bits(), app.unfolded.len());
    let end = format!("end {version:?}");

    let list = col()
        .key("messages")
        .w(width)
        .selection_group(true)
        .growth(GrowthSpec::default())
        .virtual_rows(plan.len() + 1, SHORTEST, move |app: &App, place| key(app, place, &end), build)
        .virtual_rows_version(version)
        .virtual_row_heights(move |app: &App, place| height(app, place, stale))
        .virtual_row_heights_version(version)
        .virtual_row_estimates(|app: &App, place| {
            app.plan.height(place).or_else(|| Some(app.plan.at(place).map_or(0.0, |(said, _)| plan::guess(said))))
        })
        .virtual_row_estimates_version(version)
        .virtual_fill(VirtualFill::Lazy)
        .virtual_overscan(BEYOND[0], BEYOND[1])
        // Always the same number: with a new one Rune lets go of what is selected, and a chat changes
        // with every word of a reply. It checks the two ends itself.
        .virtual_document_copy(0, {
            let (chat, places) = (Arc::clone(chat), Rc::clone(plan.places()));
            move |range| copying::copy(&chat, &places, range)
        });

    // Comes and goes as the system's own do.
    let bar = ScrollBarStyle::neutral(true).thumb(theme.line_strong).thumb_hover(theme.faint);
    let messages = chat.rows.len();
    col()
        // A chat of its own, so that each opens at its end and none keeps another's place.
        .key(name(chat))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .pt(ABOVE)
        .pb(BELOW)
        .scroll(ScrollSpec { stick_bottom: true })
        .child(memo("cover", (&chat.chat, app.look.revision, messages, width.to_bits()), || cover(chat, theme, width)))
        .child(list)
        .scroll_bar_styled(bar)
        .clip_fade_linear(0.0, FADE[0], 0.0, FADE[1])
}

/// How wide the column of messages is.
fn column(cx: &Cx<App>) -> f32 {
    (cx.window_width() - 2.0 * BESIDE).min(COLUMN)
}

fn name(chat: &Transcript) -> String {
    format!("chat-{}", chat.chat)
}

/// Rune takes new heights for the rows near the window, and patches in the others, one after
/// another, at the next touch of the scroll bar. In a very long chat that is a frame anybody would
/// notice, and until then the bar goes by the old ones. Only when a row has another name does it take
/// them all at once, in a tenth of the time. So after the last there is one of no height, and its
/// name is new whenever the heights are.
fn key(app: &App, place: usize, end: &str) -> Cow<'static, str> {
    name_at(&app.plan, place).map_or_else(|| end.to_owned().into(), |name| name.into_owned().into())
}

/// What a row of the list is called.
pub fn name_at(plan: &Plan, place: usize) -> Option<Cow<'_, str>> {
    plan.at(place).map(|(said, place)| name_of(said, place))
}

/// The first piece is named after its message, and keeps its name however many more there are.
fn name_of(said: &Row, place: Place) -> Cow<'_, str> {
    if place.piece == 0 { Cow::Borrowed(&*said.id) } else { Cow::Owned(format!("{}/{}", said.id, place.piece)) }
}

fn height(app: &App, place: usize, stale: bool) -> Option<f32> {
    let Some((said, at)) = app.plan.at(place) else { return Some(0.0) };
    // One with its reasoning unfolded was measured with it folded.
    if stale || at.piece == 0 && app.unfolded.contains(&said.id) { None } else { app.plan.height(place) }
}

fn build(app: &App, place: usize) -> El {
    let Some((said, at)) = app.plan.at(place) else { return el() };
    let newest = app.view.chat.as_ref().map_or(0, |chat| chat.rows.len());
    let stance = Stance {
        last: at.message + 1 == newest,
        unfolded: app.unfolded.contains(&said.id),
        turned: app.turned.as_ref().filter(|(message, _)| *message == said.id).map(|(_, turn)| *turn),
    };
    let dates = app.dates.borrow();
    let width = app.width.get();
    memo(name_of(said, at), (said.revision, app.look.revision, stance, dates.today(), width.to_bits()), || {
        piece(said, at.piece, stance, Sight { theme: &app.look.theme, dates: &dates, width })
    })
}

/// Who this is with, at the top of the page.
fn cover(chat: &Transcript, theme: &Theme, width: f32) -> El {
    let who = &chat.character;
    let ring = |spread: f32, color| Shadow { spread, color, ..Shadow::default() };
    let glow = Shadow { y: 20.0, blur: 60.0, spread: -10.0, color: theme.accent_line, ..Shadow::default() };
    let portrait = face(theme, who.portrait.as_deref(), &who.name, false, Size::COVER)
        .mb(6.0)
        // The last is in front.
        .box_shadow(glow)
        .box_shadow(ring(5.5, theme.accent_line))
        .box_shadow(ring(4.0, theme.background));
    let centred = |words: &str, style, most| {
        text(words).font(style).wrap().align(Align::Center).max_w(words::balanced(words, style, most))
    };
    let name = TextStyle { tracking: -0.45, line_height: 39.0, ..display(30.0, 750.0) };
    let mut cover = col()
        .w(width)
        .items_center()
        .gap(8.0)
        .pt(26.0)
        // The line under it is a pixel of this.
        .pb(31.0)
        .mb(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
        .child(portrait)
        .child(centred(&who.name, name, width).color(theme.text));
    if !chat.intro.is_empty() {
        let intro = centred(&chat.intro, body(14.5, 400.0), INTRO.min(width)).color(theme.muted);
        // Chrome sets these lines a pixel higher.
        cover = cover.child(intro.mt(-1.0).mb(1.0));
    }
    let count = if chat.rows.len() == 1 { "1 message".into() } else { format!("{} messages", chat.rows.len()) };
    let about = format!("{} · {count}", chat.title);
    cover.child(text(about).font(body(12.5, 400.0)).wrap().align(Align::Center).color(theme.faint))
}
