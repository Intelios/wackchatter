//! Where somebody tells the Co-Creator what they want.

use std::sync::Arc;

use rune::{Cursor, El, ScrollSpec, Shadow, TextEdit, TextStyle, Tx, col, el, row, text, text_input};
use wackchatter_engine::Work;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{Session, Talk};
use wackchatter_library::Job;

use super::Front;
use super::field::bare;
use super::talk::tool;
use crate::app::App;
use crate::chat::{Voice, inked};
use crate::controls::{QUICK, words};
use crate::icons::{self, icon};
use crate::island::Notice;
use crate::popup::Popup;
use crate::spelling::spelled;
use crate::theme::{Theme, body};

/// The field.
pub const ASK: &str = "what you want";
const WRITING: TextStyle = TextStyle { line_height: 23.25, ..TextStyle::new(15.0, 400.0) };
/// The most of the window's height it takes before it scrolls.
const TALLEST: f32 = 0.32;
const ROUND: f32 = 44.0;
/// The button that opens the quick commands, and how wide the conversation is with room for its name.
pub const COMMANDS: &str = "quick commands button";
const WORDS: f32 = 370.0;
/// And for the last of them as well.
const ALL_WORDS: f32 = 440.0;

impl App {
    /// Says what is written, unless something is still being answered.
    pub fn say_to_cocreator(&mut self, tx: &mut Tx) {
        let Some(session) = self.session() else { return };
        let words = self.cocreator.said.text.trim().to_owned();
        if words.starts_with('/') {
            self.creator_command(&words, tx);
            return;
        }
        if words.is_empty() || session.live.is_some() || session.model.is_none() {
            return;
        }
        crate::controls::refill(&mut self.cocreator.said, "");
        // What was new until now isn't any more.
        self.cocreator.before.clear();
        self.to_the_end_of_talk(tx);
        self.work(Work::Say(words));
    }

    /// What begins with a slash is for the app. `/side` is the only one there is here.
    fn creator_command(&mut self, words: &str, tx: &mut Tx) {
        let (command, rest) = words.split_once(char::is_whitespace).unwrap_or((words, ""));
        if !command.eq_ignore_ascii_case("/side") {
            let why = "There is no such command here. Use /side, or /side and a question.";
            self.tell(Notice::problem(&why.into()), tx.clock());
            return;
        }
        crate::controls::refill(&mut self.cocreator.said, "");
        self.open_side(true, tx);
        if !rest.trim().is_empty() {
            self.ask_aside(Some(rest), tx);
        }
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
        .no_focus_ring()
        .label_static("What you want")
        .on_submit(|app: &mut App, tx: &mut Tx| app.say_to_cocreator(tx));
    let field = spelled(field, app, ASK, edit, |app| Some(&mut app.cocreator.said), |_, _| {});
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

/// What stands beside the round button. Where there is no room for words, their signs do.
fn helpers(app: &App, session: &Session) -> Vec<El> {
    let theme = &app.look.theme;
    let one = |sign, label: &'static str, key: &'static str, room: f32| {
        let button = if app.cocreator.width.get() >= room {
            bare(sign, label, theme).mr(12.0)
        } else {
            tool(sign, label, theme)
        };
        button.key(key)
    };
    let open = matches!(app.popup, Some(Popup::CreatorCommands | Popup::EditCreatorCommands));
    let commands = one(&icons::SPARKLES, "Quick commands", COMMANDS, WORDS).expanded(open);
    let commands = commands.on_press(|app: &mut App, tx: &mut Tx| app.open_sheet(Popup::CreatorCommands, tx));
    let side = one(&icons::LAYERS, "Side chat", "side chat button", WORDS);
    let side = side.on_press(|app: &mut App, tx: &mut Tx| app.open_side(true, tx));
    // Something was said there, or is just being said.
    let there = !session.side.said.is_empty();
    let mark = there.then(|| el().size(5.0, 5.0).radius(2.5).fill(theme.accent).mt(-8.0));
    let told = one(&icons::PENCIL, "Instructions", super::setup::INSTRUCTIONS, ALL_WORDS);
    let told = told.expanded(app.popup == Some(Popup::Instructions));
    let told = told.on_press(|app: &mut App, tx: &mut Tx| app.open_instructions(tx));
    vec![commands, side.children(mark), told]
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
    let link = |label: &'static str| words(label, body(13.5, 600.0), theme.accent);
    let choose = |label| link(label).on_press(|app: &mut App, tx: &mut Tx| app.choose_model(Job::Cocreator, tx));
    // It may be the reason for whatever else went wrong.
    if let Some(model) = session.model.as_ref().filter(|model| model.no_tools) {
        let thing = if session.kind == Kind::Card { "card" } else { "preset" };
        let cant = format!("{} can’t use tools, so it can talk about the {thing} but not change it.", model.name);
        let why = session.trouble.as_ref().map(|why| format!("{why} ")).unwrap_or_default() + &cant;
        return Some(trouble_line(&why, Some(choose("Choose another")), theme));
    }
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
        None if session.model.is_none() => ("The Co-Creator has no model yet.".into(), Some(choose("Choose a model"))),
        None => return None,
    };
    Some(trouble_line(&why, way, theme))
}

/// Something that didn't work, over the field it was asked in.
pub fn trouble_line(why: &str, way: Option<El>, theme: &Theme) -> El {
    let small = TextStyle { line_height: 20.0, ..body(13.5, 400.0) };
    let why = text(why.to_owned()).font(small).color(theme.soft).wrap().wrap_anywhere().shrink().min_w(0.0);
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
    line.child(icon(&icons::ALERT, icons::SMALL, theme.danger)).child(why.grow(1.0)).children(way)
}

/// A smaller field like it, for a conversation beside this one.
pub struct Small<'a> {
    pub key: &'static str,
    pub edit: &'a TextEdit,
    pub hint: String,
    /// What it is called for those who don't see it.
    pub label: &'static str,
    /// Something is being answered there.
    pub runs: bool,
    /// Whether anything could be.
    pub ready: bool,
    pub edits: fn(&mut App) -> &mut TextEdit,
    pub says: fn(&mut App, &mut Tx),
    pub stops: fn(&mut App),
}

pub fn small(app: &App, it: Small<'_>, tall: f32) -> El {
    let theme = &app.look.theme;
    let Small { key, edit, edits, says, stops, .. } = it;
    let field = text_input(edit, WRITING)
        .key(key)
        .w_full()
        .min_w(0.0)
        .wrap_anywhere()
        .color(theme.text)
        .placeholder(it.hint, theme.faint)
        .caret(theme.accent, theme.selection)
        .spans(inked(&edit.text, &Voice::Plain, None, theme))
        .no_focus_ring()
        .label_static(it.label)
        .on_submit(says);
    let field = spelled(field, app, key, edit, move |app| Some(edits(app)), |_, _| {});
    let field = col().grow(1.0).min_w(0.0).max_h(0.2 * tall).scroll(ScrollSpec { stick_bottom: false }).child(field);
    let round = el().key("say it here").size(34.0, 34.0).center().radius(17.0).cursor(Cursor::Pointer);
    let round = round.preserve_focus_on_press(true).hover_motion(QUICK, QUICK);
    let round = if it.runs {
        let round = round.border(1.0, theme.accent_line).hover_fill(theme.accent_soft).label_static("Stop the reply");
        round.on_press(move |app: &mut App, _: &mut Tx| stops(app)).child(icon(&icons::STOP, 13.0, theme.accent))
    } else {
        let round = round.fill(theme.accent).label_static("Say it").child(icon(&icons::SEND, 15.0, theme.accent_ink));
        if edit.text.trim().is_empty() || !it.ready {
            round.opacity(0.35).disabled(true).cursor(Cursor::Default)
        } else {
            let glow = Shadow { y: 5.0, blur: 14.0, spread: -7.0, color: theme.accent, ..Shadow::default() };
            round.box_shadow(glow).on_press(says)
        }
    };
    row()
        .key(format!("composer of {key}"))
        .w_full()
        .items_end()
        .gap(8.0)
        .pl(17.0)
        .pr(6.0)
        .py(6.0)
        .radius(23.0)
        .fill(theme.background.alpha(0.72))
        .border(1.0, theme.line)
        .focus_within_ring(1.0, -1.0, theme.accent_line)
        .on_press(move |_: &mut App, tx: &mut Tx| tx.focus(key, false))
        .cursor(Cursor::Text)
        .child(el().grow(1.0).min_w(0.0).py(5.5).child(field.w_full()))
        .child(round)
        .instant_changes()
}
