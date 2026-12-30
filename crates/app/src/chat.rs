//! The transcript: every message of a chat in one list, however long it is.
//!
//! A row of the list is a piece of a message, not all of it. A row is laid out in the frame it
//! scrolls into view, and a page of text takes longer than a frame has.

mod blocks;
mod copying;
mod editor;
mod ink;
mod live;
mod menu;
mod message;
pub mod notes;
mod plan;
mod words;

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use rune::{Align, Cx, El, GrowthSpec, ScrollSpec, Shadow, Side, TextStyle, Tx, VirtualFill, col, el, memo, row, text};
use rune_kit::{ScrollBar, ScrollBarStyle};
use wackchatter_engine::{Act, Command, Row, Transcript};
use wackchatter_story::prompt::Kind;

pub use self::blocks::{After, Setting};
pub use self::editor::{Edit, name as field_of};
pub use self::ink::inked;
pub use self::live::dots_width;
use self::message::{Edits, Sight, Stance, Wait, piece};
pub use self::message::{FADES, Part, Turn, Way, face_of, glimmer, more_of, newest};
pub use self::plan::{Place, Plan};
#[cfg(test)]
pub use self::words::balanced;
pub use self::words::{Voice, along_letters, selectable};
use crate::app::App;
use crate::controls::{off, words};
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::line::REMEMBERS;
use crate::margin::column;
use crate::popup::{self, Popup};
use crate::theme::{COLUMN, Theme, body, display};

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
    let (_, width) = column(app.margin.room(cx.window_width()).1, COLUMN);
    let scale = cx.env().scale;
    app.width.set(width);
    let plan = &app.plan;
    plan.want(width, scale);
    // Heights from before the window changed size are still the best guess there is.
    let stale = plan.is_stale(width, scale);
    let troubles = [&chat.trouble, &chat.unsaved].map(Option::is_some);
    let version = (plan.version, stale, width.to_bits(), app.shape, troubles);
    let end = format!("end {version:?}");

    let list = col()
        .key("messages")
        .w(width)
        .selection_group(true)
        .on_selection_change(|app: &mut App, change, tx: &mut Tx| app.let_go_of_word(change, tx))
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
        // For whoever looks for something from here on.
        .on_visible_rows(|app: &mut App, rows| {
            app.island.find.seen = rows;
            false
        })
        // Always the same number: with a new one Rune lets go of what is selected, and a chat changes
        // with every word of a reply. It checks the two ends itself.
        .virtual_document_copy(0, {
            let (chat, places) = (Arc::clone(chat), Rc::clone(plan.places()));
            move |range| copying::copy(&chat, &places, range)
        });

    // Comes and goes as the system's own do.
    let bar = ScrollBarStyle::neutral(true).thumb(theme.line_strong).thumb_hover(theme.faint);
    let messages = chat.rows.len() + usize::from(chat.live.as_ref().is_some_and(|live| live.row.is_some()));
    let nobody = (messages == 0).then(|| {
        let words = format!("No messages yet. Say something to {}.", chat.character.name);
        text(words).font(body(16.0, 400.0)).color(theme.muted).wrap().align(Align::Center).py(30.0).w(width)
    });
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
        .child(memo("cover", (&chat.chat, app.look.revision, messages, width.to_bits()), || {
            cover(chat, messages, theme, width)
        }))
        .children(nobody)
        // Nothing goes after it: its rows may grow, and would lie over that until they are done.
        .child(list)
        .scroll_bar_styled(bar)
        .clip_fade_linear(0.0, FADE[0], 0.0, FADE[1])
}

/// What its page is called.
pub fn name(chat: &Transcript) -> String {
    format!("chat-{}", chat.chat)
}

/// Rune takes new heights for the rows near the window, and patches in the others, one after
/// another, at the next touch of the scroll bar. In a very long chat that is a frame anybody would
/// notice, and until then the bar goes by the old ones. Only when a row has another name does it take
/// them all at once, in a tenth of the time. So after the last there is one more, and its name is new
/// whenever the heights are. Nearly always there is nothing in it.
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
    let Some((said, at)) = app.plan.at(place) else {
        let trouble = app.view.chat.as_ref().is_some_and(|chat| chat.trouble.is_some() || chat.unsaved.is_some());
        return (!trouble).then_some(0.0);
    };
    let edited = |part| app.edits.iter().any(|edit| edit.is_of(&said.id, part));
    if edited(Part::Words) {
        // All of it is in the first.
        return if at.piece == 0 { None } else { Some(0.0) };
    }
    // One with its reasoning unfolded was measured with it folded.
    if stale || at.piece == 0 && app.unfolded.contains(&said.id) { None } else { app.plan.height(place) }
}

fn build(app: &App, place: usize) -> El {
    let Some(chat) = &app.view.chat else { return el() };
    let theme = &app.look.theme;
    let width = app.width.get();
    let Some((said, at)) = app.plan.at(place) else { return troubles(chat, theme, width) };
    let dates = app.dates.borrow();
    let sight = Sight { theme, dates: &dates, width, marks: app.island.find.marks(said, at) };
    let coming = chat.live.as_ref().filter(|live| live.row.is_some());
    if let Some(live) = coming.filter(|_| at.message == chat.rows.len()) {
        return live::view(app, live, said, at.piece, name_of(said, at).into_owned(), sight);
    }
    let last = at.message + 1 == chat.rows.len() && coming.is_none();
    let remembers = chat.remembering.is_some().then(|| REMEMBERS.into());
    let wait = if chat.live.is_some() { Some(Wait::Busy) } else { remembers.or(chat.blocked.clone()).map(Wait::For) };
    let stance = Stance {
        last,
        wait: wait.filter(|_| last),
        growing: false,
        unfolded: app.unfolded.contains(&said.id),
        turned: app.turned(&said.id),
        lit: app.is_lit(&said.id),
        armed: app.armed.as_ref() == Some(&said.id),
        card: (!said.yours && !chat.reading.sections.is_empty())
            .then(|| matches!(&app.popup, Some(Popup::Glance(of)) if *of == said.id)),
        notes: notes::of(chat)
            .filter(|(greeting, _)| last && greeting.id == said.id)
            .map(|_| matches!(app.popup, Some(Popup::Notes(_)))),
    };
    let edit = |part| app.edits.iter().find(|edit| edit.is_of(&said.id, part)).map(|edit| (app, &edit.text));
    let edits = Edits { words: edit(Part::Words), thoughts: edit(Part::Thoughts) };
    if edits.words.is_some() || edits.thoughts.is_some() {
        // It is another with every key that is pressed.
        return piece(said, at.piece, &stance, edits, sight).key(name_of(said, at).into_owned());
    }
    memo(
        name_of(said, at),
        (said.revision, app.look.revision, &stance, dates.today(), width.to_bits(), sight.marks.stamp()),
        || piece(said, at.piece, &stance, edits, sight),
    )
}

/// What went wrong, where the reply would have been, with the way out beside it.
fn troubles(chat: &Transcript, theme: &Theme, width: f32) -> El {
    let busy = chat.live.is_some();
    let mut troubles = col().w(width);
    if let Some(why) = &chat.trouble {
        let waiting = chat.rows.last().is_some_and(|row| row.yours);
        let again = waiting.then(|| {
            let again = words("Try again", body(13.5, 600.0), theme.accent);
            if busy || chat.blocked.is_some() || chat.remembering.is_some() {
                off(again)
            } else {
                again.on_press(|app: &mut App, _: &mut Tx| app.write(Kind::Regenerate))
            }
        });
        troubles = troubles.child(trouble("The reply didn't arrive.", why, again, theme, width));
    }
    if let Some(why) = &chat.unsaved {
        let again = words("Try saving again", body(13.5, 600.0), theme.accent);
        let again = if busy { off(again) } else { again.on_press(|app: &mut App, _: &mut Tx| app.send(Command::Save)) };
        troubles = troubles.child(trouble("This chat couldn't be saved.", why, Some(again), theme, width));
    }
    troubles
}

fn trouble(what: &'static str, why: &str, way_out: Option<El>, theme: &Theme, width: f32) -> El {
    const LEFT: f32 = 54.0;
    let head = row()
        .items_center()
        .gap(8.0)
        .child(icon(&icons::ALERT, icons::MEDIUM, theme.danger))
        .child(text(what).font(body(15.0, 600.0)).color(theme.text));
    let why = text(why).font(TextStyle { line_height: 21.7, ..body(14.0, 400.0) }).color(theme.muted);
    let about = col()
        .w(f32::min(620.0, width - LEFT))
        .items_start()
        .px(15.0)
        .py(13.0)
        .radius(14.0)
        .fill(theme.danger_soft)
        .border(1.0, theme.danger_line)
        .child(head)
        .child(why.wrap().wrap_anywhere().selectable(true).w_full().my(6.0))
        .children(way_out);
    row().w(width).pl(LEFT).py(8.0).child(about)
}

/// Who this is with, at the top of the page.
fn cover(chat: &Transcript, messages: usize, theme: &Theme, width: f32) -> El {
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
    let count = if messages == 1 { "1 message".into() } else { format!("{messages} messages") };
    let about = format!("{} · {count}", chat.title);
    cover.child(text(about).font(body(12.5, 400.0)).wrap().align(Align::Center).color(theme.faint))
}

/// What else can be done with a message, beside the button that has it.
pub fn more(app: &App) -> Vec<El> {
    let Some(Popup::More(message)) = &app.popup else { return Vec::new() };
    let Some((at, said)) = app.row(message) else { return Vec::new() };
    let theme = &app.look.theme;
    let id = Arc::clone(message);
    let branch = popup::choice(
        &icons::BRANCH,
        "Branch from here",
        "A new chat that ends at this message",
        theme,
        move |app, _| app.act(Act::Branch(Arc::clone(&id))),
    );
    let (sign, label, about) = match said.hidden {
        Some(_) => (&icons::EYE, "Show to the model", "It goes back into the prompt"),
        None => (&icons::EYE_OFF, "Hide from the prompt", "Stays in the chat, left out of the prompt"),
    };
    let hidden = said.hidden.is_none();
    let hide = popup::choice(sign, label, about, theme, move |app, _| app.act(Act::Hide { from: at, to: at, hidden }));
    let menu = popup::menu(theme, [branch, hide]).key("menu");
    popup::beneath(app)
        .into_iter()
        .chain([popup::beside(menu, more_of(message), Side::Top, Align::Start, 4.0)])
        .collect()
}
