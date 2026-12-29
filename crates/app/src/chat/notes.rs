//! What a card's creator says about its greetings, beside the count of them: which one is number four?
//! It is only there while the greeting is the last message, which is when somebody chooses one.

use std::cell::Cell;
use std::sync::Arc;

use rune::{Align, Anim, Current, Cursor, Curve, El, Side, TextStyle, Tx, col, el, row, text};
use wackchatter_engine::{Notes, Row, Transcript};
use wackchatter_story::markdown::Block;

use super::blocks::{After, Setting};
use super::words::Voice;
use crate::app::App;
use crate::controls::scrolls;
use crate::popup::{Popup, beneath, beside, sheet};
use crate::theme::{LEADING, Theme, body, display, mono};

/// Where a line's text begins: its number stands before that.
const NUMBER: f32 = 23.6;
const PLACE: &str = "creator notes";

/// The greeting somebody can still choose another of, and what is said about them.
pub fn of(chat: &Transcript) -> Option<(&Arc<Row>, &Notes)> {
    let [greeting] = &chat.rows[..] else { return None };
    let notes = chat.notes.as_deref()?;
    (!greeting.yours).then_some((greeting, notes))
}

/// The button they come out of.
pub fn button_of(message: &str) -> String {
    format!("creator notes of {message}")
}

fn line_of(n: usize) -> String {
    format!("greeting {n}")
}

impl App {
    pub fn turn_notes(&mut self, message: &Arc<str>, tx: &mut Tx) {
        let open = Popup::Notes(Arc::clone(message));
        if self.popup.as_ref() == Some(&open) {
            self.popup = None;
            return;
        }
        let shown = self.view.chat.as_ref().and_then(|chat| of(chat)).map(|(greeting, notes)| (greeting.swipe, notes));
        // There can be many, and the one on show is what the others are compared with.
        if let Some((swipe, _)) = shown.filter(|(swipe, notes)| *swipe < notes.lines.len()) {
            tx.scroll_center_in_instant(PLACE, line_of(swipe));
        }
        self.popup = Some(open);
        if tx.press_point().is_none() {
            tx.focus_next_in(PLACE, true);
        }
    }
}

/// Everything they say, over the chat. Picking a line shows that greeting, and the notes stay.
pub fn over(app: &App, window: [f32; 2]) -> Vec<El> {
    let (Some(Popup::Notes(message)), Some(chat)) = (&app.popup, &app.view.chat) else { return Vec::new() };
    let Some((greeting, notes)) = of(chat).filter(|(greeting, _)| greeting.id == *message) else { return Vec::new() };
    let theme = &app.look.theme;
    let width = (window[0] * 0.3).clamp(340.0, 460.0);
    let texts = Cell::new(0);
    let written = |blocks: &[Block], width: f32| {
        Setting::message(theme, &Voice::Plain, &texts).draw(blocks, After::Else(0.0), true, width)
    };
    let title = TextStyle { tracking: -0.17, line_height: 22.1, ..display(17.0, 700.0) };
    let count = notes.lines.len();
    let about = (count > 0).then(|| {
        let words = if greeting.swipe < count {
            format!("Pick a line to show that greeting — {} of {count} is on show.", greeting.swipe + 1)
        } else {
            "A re-roll is on show — pick a line to return to one of the card’s greetings.".to_owned()
        };
        let font = TextStyle { line_height: 12.5 * LEADING, ..body(12.5, 400.0) };
        text(words).font(font).color(theme.faint).wrap().mt(4.0)
    });
    let head = col().w_full().child(text("Creator notes").font(title).color(theme.text)).children(about);
    let inside = width - 34.0;
    let busy = chat.live.is_some();
    let lines = notes.lines.iter().enumerate().map(|(n, blocks)| {
        line(greeting, n, col().children(written(blocks, inside - 20.0 - NUMBER - 4.0)), busy, theme)
    });
    let lines = (count > 0).then(|| col().key("lines").w_full().gap(4.0).children(lines));
    // A paragraph leaves some room under it, whatever comes next.
    let part = |blocks: &[Block], room: f32| {
        (!blocks.is_empty()).then(|| col().w_full().selection_group(true).pb(room).children(written(blocks, inside)))
    };
    let before = part(&notes.before, if count > 0 || !notes.after.is_empty() { 11.2 } else { 0.0 });
    let after = part(&notes.after, 0.0).map(|after| if count > 0 { after.pt(11.2) } else { after });
    let all = col().w_full().children(before).children(lines).children(after);
    let inner = col().key(PLACE).w_full().max_h(window[1] * 0.6).padding(17.0).gap(12.0).child(head).child(all);
    let whole = sheet(theme, width, 0.0).key("notes").role("dialog").label_static("Creator notes");
    let whole = whole.child(scrolls(inner, theme));
    beneath(app).into_iter().chain([beside(whole, button_of(message), Side::Top, Align::Start, 4.0)]).collect()
}

/// What is said about one of them. Pressing it has the message say that.
fn line(greeting: &Row, n: usize, says: El, busy: bool, theme: &Theme) -> El {
    let here = greeting.swipe == n;
    let number = text((n + 1).to_string()).font(TextStyle { line_height: 26.88, ..mono(11.0) });
    let number = number.color(if here { theme.accent } else { theme.faint }).nowrap().w(NUMBER).align(Align::End);
    let edge = here.then(|| el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(2.0).fill(theme.accent));
    let (message, from) = (Arc::clone(&greeting.id), greeting.swipe);
    let line = row()
        .key(line_of(n))
        .w_full()
        .items_start()
        .gap(4.0)
        .pl(12.0)
        .pr(10.0)
        .py(7.0)
        .radius(10.0)
        .clip_rounded(10.0)
        // It is a button, not something to read a word out of.
        .selection_enabled(false)
        .label(format!("Greeting {}", n + 1))
        .children(edge)
        .child(number)
        .child(says.grow(1.0).min_w(0.0));
    let line = if here { line.fill(theme.accent_soft).current(Current::True) } else { line.hover_fill(theme.hover) };
    if n >= greeting.swipes {
        line.disabled(true).opacity(0.5).cursor(Cursor::NotAllowed).help("Added to the card after this chat started")
    } else if busy {
        line.disabled(true).opacity(0.5).cursor(Cursor::NotAllowed)
    } else {
        line.hover_motion(
            Anim::new(Curve::tween(0.12, rune::Easing::EASE)),
            Anim::new(Curve::tween(0.12, rune::Easing::EASE)),
        )
        .press_scale(0.98)
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, _: &mut Tx| {
            if from != n {
                app.turn(&message, from, n);
            }
        })
    }
}
