//! Where somebody tells the Co-Creator what they want.

use std::sync::Arc;

use rune::{Cursor, El, ScrollSpec, Shadow, TextStyle, Tx, col, el, row, text, text_input};
use wackchatter_engine::Work;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{Session, Talk};
use wackchatter_library::Job;

use super::Front;
use crate::app::App;
use crate::chat::{Voice, inked};
use crate::controls::{QUICK, words};
use crate::icons::{self, icon};
use crate::theme::{Theme, body};

/// The field.
pub const ASK: &str = "what you want";
const WRITING: TextStyle = TextStyle { line_height: 23.25, ..TextStyle::new(15.0, 400.0) };
/// The most of the window's height it takes before it scrolls.
const TALLEST: f32 = 0.32;
const ROUND: f32 = 44.0;

impl App {
    /// Says what is written, unless something is still being answered.
    pub fn say_to_cocreator(&mut self, tx: &mut Tx) {
        let Some(session) = self.session() else { return };
        let words = self.cocreator.said.text.trim().to_owned();
        if words.is_empty() || session.live.is_some() || session.model.is_none() {
            return;
        }
        crate::controls::refill(&mut self.cocreator.said, "");
        // What was new until now isn't any more.
        self.cocreator.before.clear();
        self.to_the_end_of_talk(tx);
        self.work(Work::Say(words));
    }

    /// Puts something under what is written, for somebody to go on with.
    pub fn suggest_to_cocreator(&mut self, words: &str, tx: &mut Tx) {
        let written = self.cocreator.said.text.trim_end();
        let both = if written.is_empty() { words.to_owned() } else { format!("{written}\n{words}") };
        crate::controls::refill(&mut self.cocreator.said, both.as_str());
        self.cocreator.said.set_selection(both.len(), both.len());
        self.cocreator.front = Front::Talk;
        tx.focus_when_shown(ASK, false);
    }
}

pub fn view(app: &App, session: &Arc<Session>, tall: f32) -> El {
    let theme = &app.look.theme;
    let state = &app.cocreator;
    let busy = session.live.is_some();
    let edit = &state.said;
    let hint = match session.kind {
        _ if session.model.is_none() => "Choose a model first",
        _ if busy => "You can already write what comes next",
        _ if session.talk.is_empty() && session.file.is_none() && session.kind == Kind::Card => {
            "Who are they, and what is it about them?"
        }
        _ => "Tell the Co-Creator what to change",
    };
    let field = text_input(edit, WRITING)
        .key(ASK)
        .w_full()
        .min_w(0.0)
        .wrap_anywhere()
        .color(theme.text)
        .placeholder(hint, theme.faint)
        .caret(theme.accent, theme.selection)
        .spans(inked(&edit.text, &Voice::Plain, None, theme))
        .spellcheck(theme.spells)
        .no_focus_ring()
        .label_static("What you want")
        .on_edit(|app: &mut App| &mut app.cocreator.said)
        .on_submit(|app: &mut App, tx: &mut Tx| app.say_to_cocreator(tx));
    let field = col().w_full().max_h(TALLEST * tall).scroll(ScrollSpec { stick_bottom: false }).child(field);
    let foot = row().w_full().items_center().gap(4.0).children(helpers(app, session)).child(el().grow(1.0));
    let foot = foot.child(round(session, edit.text.trim().is_empty(), theme));
    let panel = col()
        .key("ask")
        .w_full()
        .min_h(100.0)
        .justify_between()
        .gap(8.0)
        .pt(14.0)
        .pr(12.0)
        .pb(10.0)
        .pl(18.0)
        .radius(20.0)
        .fill(theme.background.alpha(0.72))
        .border(1.0, theme.line)
        .focus_within_ring(1.0, -1.0, theme.accent_line)
        .on_press(|_: &mut App, tx: &mut Tx| tx.focus(ASK, false))
        .cursor(Cursor::Text)
        .child(field)
        .child(foot);
    col().w_full().children(trouble(session, theme)).child(panel).instant_changes()
}

/// What stands beside the round button.
fn helpers(app: &App, session: &Session) -> Vec<El> {
    let _ = (app, session);
    Vec::new()
}

/// Sends, and stops what is being written.
fn round(session: &Session, empty: bool, theme: &Theme) -> El {
    let button = el()
        .key("say it")
        .size(ROUND, ROUND)
        .center()
        .radius(ROUND / 2.0)
        .preserve_focus_on_press(true)
        .cursor(Cursor::Pointer)
        .press_scale(0.94)
        .hover_motion(QUICK, QUICK);
    if session.live.is_some() {
        return button
            .border(1.0, theme.accent_line)
            .hover_fill(theme.accent_soft)
            .label_static("Stop")
            .help("Stop. What it wrote so far stays")
            .on_press(|app: &mut App, _: &mut Tx| _ = app.work(Work::Stop))
            .child(icon(&icons::STOP, 15.0, theme.accent));
    }
    let sign = icon(&icons::SEND, 18.0, theme.accent_ink);
    let button = button.fill(theme.accent).label_static("Send").child(sign);
    if empty || session.model.is_none() {
        return button.opacity(0.35).disabled(true).cursor(Cursor::Default);
    }
    let glow = Shadow { y: 6.0, blur: 18.0, spread: -8.0, color: theme.accent, ..Shadow::default() };
    let button = button.box_shadow(glow).hover_brightness(1.06).help("Send (Enter)");
    button.on_press(|app: &mut App, tx: &mut Tx| app.say_to_cocreator(tx))
}

/// Why something didn't work, and the way on.
fn trouble(session: &Session, theme: &Theme) -> Option<El> {
    let small = TextStyle { line_height: 20.0, ..body(13.5, 400.0) };
    let link = |label: &'static str| words(label, body(13.5, 600.0), theme.accent);
    let (why, way): (String, Option<El>) = match &session.trouble {
        Some(why) => {
            let waits = matches!(session.talk.last(), Some(Talk::You { .. })) && session.live.is_none();
            let again = waits.then(|| {
                link("Try again").on_press(|app: &mut App, tx: &mut Tx| {
                    app.to_the_end_of_talk(tx);
                    app.work(Work::Answer);
                })
            });
            (why.to_string(), again)
        }
        None if session.model.is_none() => {
            let choose = link("Choose a model");
            let choose = choose.on_press(|app: &mut App, tx: &mut Tx| app.choose_model(Job::Cocreator, tx));
            ("The Co-Creator has no model yet.".into(), Some(choose))
        }
        None => return None,
    };
    let why = text(why).font(small).color(theme.soft).wrap().wrap_anywhere().shrink().min_w(0.0);
    let line = row()
        .key("trouble")
        .role("alert")
        .w_full()
        .items_center()
        .gap(9.0)
        .mb(10.0)
        .px(14.0)
        .py(10.0)
        .radius(14.0)
        .fill(theme.danger_soft)
        .border(1.0, theme.danger_line);
    let line = line.child(icon(&icons::ALERT, icons::SMALL, theme.danger)).child(why.grow(1.0));
    Some(line.children(way))
}
