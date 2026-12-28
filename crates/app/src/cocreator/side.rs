//! The side chat: somewhere to think out loud without the Co-Creator hearing it. It stands in the
//! conversation's place while it is open, and nothing in it changes the draft unless somebody uses it.

use std::sync::Arc;

use rune::{Align, El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, memo, row, text};
use serde_json::{Value, json};
use wackchatter_engine::Work;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::side::{Aside, Beside, Piece, Spoken, pieces};
use wackchatter_engine::session::{FIELDS, Session};
use wackchatter_library::Job;

use super::ask::{Small, small, trouble_line};
use super::field::{bare, dots};
use super::talk::{self, PROSE, bubble, prose, tool, tools, worded};
use super::{Armed, Front, Ground, heading, lore};
use crate::app::App;
use crate::chat::selectable;
use crate::choice::{self, Choices};
use crate::controls::{self, closes, disarms, words};
use crate::find::Area;
use crate::icons::{self, icon};
use crate::theme::{Theme, body, display};

const SAY: &str = "ask on the side";
const PAGE: &str = "side chat";
/// Between two things that were said.
const APART: f32 = 14.0;

#[derive(Default)]
pub struct State {
    pub open: bool,
    /// What is typed to be asked.
    pub says: TextEdit,
}

/// Where a text from here can go on a card, by what is said of it. Another greeting and more tags take
/// nothing's place.
const PLACES: [&str; 11] = [
    "name",
    "description",
    "personality",
    "scenario",
    "first_mes",
    "greetings",
    "mes_example",
    "tags",
    "creator_notes",
    "system_prompt",
    "post_history_instructions",
];

fn called(place: &str) -> &'static str {
    match place {
        "greetings" => "Another greeting",
        "tags" => "More tags",
        place => FIELDS.iter().find(|(field, _)| *field == place).map_or("", |(_, name)| name),
    }
}

/// What there is to use in a reply: what it gave to be used as it is, or else all of it.
fn useful(reply: &str) -> String {
    let texts: Vec<&str> = pieces(reply)
        .into_iter()
        .filter_map(|piece| if let Piece::Text(text) = piece { Some(text) } else { None })
        .collect();
    match texts[..] {
        [only] => only.to_owned(),
        _ => reply.trim().to_owned(),
    }
}

impl App {
    pub fn open_side(&mut self, open: bool, tx: &mut Tx) {
        self.cocreator.side.open = open;
        if open {
            self.cocreator.front = Front::Talk;
            tx.scroll_to_bottom_instant(PAGE);
        }
        tx.focus_when_shown(if open { SAY } else { super::ask::ASK }, false);
    }

    fn aside(&mut self, what: Aside) {
        self.work(Work::Aside(what));
    }

    /// Asks this, or what is typed there.
    pub fn ask_aside(&mut self, words: Option<&str>, tx: &mut Tx) {
        let Some(session) = self.session() else { return };
        let typed = words.unwrap_or(&self.cocreator.side.says.text).trim().to_owned();
        if typed.is_empty() || session.side.live.is_some() || session.side.model.is_none() {
            // It waits there, for whoever picks a model first.
            if words.is_some() && !typed.is_empty() {
                controls::refill(&mut self.cocreator.side.says, typed);
            }
            return;
        }
        if words.is_none() {
            controls::refill(&mut self.cocreator.side.says, "");
        }
        tx.scroll_to_bottom_instant(PAGE);
        self.aside(Aside::Say(typed));
    }

    fn begin_aside_anew(&mut self) {
        if self.cocreator.armed == Some(Armed::Side) {
            self.disarm_creation();
            self.aside(Aside::Fresh);
        } else {
            self.cocreator.armed = Some(Armed::Side);
        }
    }

    /// Puts a text from the side chat on the card, as one edit that can be undone.
    fn use_as(&mut self, place: &str, words: &str, tx: &mut Tx) {
        let Some(session) = self.session().cloned() else { return };
        let words = words.trim();
        let change = |what: &str, to: Vec<(String, Value)>| Work::Change { what: what.to_owned(), to };
        match place {
            "greetings" => {
                let mut list: Vec<&str> = session.draft.list("greetings");
                let id = lore::fresh();
                list.push(&id);
                self.cocreator.greeting = Some(id.as_str().into());
                let to = vec![("greetings".into(), json!(list)), (format!("greeting/{id}"), words.into())];
                self.redraft(change("A new greeting", to));
                self.show_place(&format!("greeting/{id}"), tx);
            }
            "tags" => {
                self.add_tags(words);
                self.show_place(place, tx);
            }
            _ => {
                self.redraft(change(called(place), vec![(place.to_owned(), words.into())]));
                self.show_place(place, tx);
            }
        }
    }
}

/// The button that says what a text could be on the card.
fn uses(app: &App, session: &Session, key: String, words: String, theme: &Theme) -> Option<El> {
    if session.kind != Kind::Card {
        return None;
    }
    let look = bare(&icons::FORWARD, "Use as", theme).h(28.0).px(9.0);
    let look = look.child(icon(&icons::CHEVRON_DOWN, icons::TINY, theme.faint));
    let button = choice::opens(look, key, "Use this as", "", app, move |app| {
        let draft = app.session().map(|session| Arc::clone(&session.draft)).unwrap_or_default();
        let names = PLACES.map(|place| {
            let replaces = !matches!(place, "greetings" | "tags") && !draft.get(place).is_null();
            if replaces { format!("{}, in place of what’s there", called(place)) } else { called(place).to_owned() }
        });
        let words = words.clone();
        Choices::new(names, None, move |app, n, tx| app.use_as(PLACES[n], &words, tx)).at_least(290.0).in_order()
    });
    Some(button)
}

pub fn view(app: &App, session: &Arc<Session>, ground: Ground, tall: f32) -> El {
    let theme = &app.look.theme;
    let side = &session.side;
    let fresh = (!side.said.is_empty()).then(|| {
        let armed = app.cocreator.armed == Some(Armed::Side);
        let button = if armed {
            let words = text("Click again").font(body(12.5, 500.0)).color(theme.danger).nowrap();
            row().h(28.0).items_center().px(10.0).radius(14.0).fill(theme.danger_soft).child(words)
        } else {
            bare(&icons::REFRESH, "Start fresh", theme).h(28.0).px(10.0)
        };
        let button = button.key("start fresh").cursor(rune::Cursor::Pointer).label_static("Start fresh");
        let button = button.help("Throws this chat away. The next one sees everything as it is by then");
        disarms(button.on_press(|app: &mut App, _: &mut Tx| app.begin_aside_anew()), App::disarm_creation)
    });
    let close = closes("Back to the conversation", theme);
    let close = close.on_press(|app: &mut App, tx: &mut Tx| app.open_side(false, tx));
    let head = row().w_full().items_center().gap(6.0).child(heading("Side chat", theme)).child(el().grow(1.0));
    let head = head.children(fresh).child(close);
    let page = if side.said.is_empty() && side.live.is_none() {
        nothing(session, theme)
    } else {
        said(app, session, ground.talk)
    };
    let writes = session.live.is_some().then(|| {
        let words = text("The Co-Creator is still writing").font(body(12.5, 500.0)).color(theme.accent).nowrap();
        row()
            .key("still writing")
            .items_center()
            .gap(9.0)
            .mb(10.0)
            .child(dots(app.still.get(), theme.accent))
            .child(words)
    });
    let composer = small(
        app,
        Small {
            key: SAY,
            edit: &app.cocreator.side.says,
            hint: "Ask something on the side".into(),
            label: "What you ask on the side",
            runs: side.live.is_some(),
            ready: side.model.is_some(),
            edits: |app| &mut app.cocreator.side.says,
            says: |app, tx| app.ask_aside(None, tx),
            stops: |app| app.aside(Aside::Stop),
        },
        tall,
    );
    let composer = composer.on_escape(|app: &mut App, tx: &mut Tx| app.open_side(false, tx));
    col()
        .w_full()
        .h_full()
        .pt(ground.above)
        .child(head.key("head"))
        .child(sees(app, side, theme).key("what it sees"))
        .child(page)
        .children(writes)
        .children(trouble(side, theme).map(|line| line.key("trouble")))
        .child(composer.key("composer"))
}

/// What it knows of, and from when.
fn sees(app: &App, side: &Beside, theme: &Theme) -> El {
    let small = TextStyle { line_height: 18.0, ..body(12.5, 400.0) };
    let words = match side.taken {
        None => "It sees the conversation, the draft and your examples, and changes nothing by itself.".to_owned(),
        Some(taken) => {
            let when = app.dates.borrow().ago(taken.as_millisecond()).unwrap_or_default();
            let when = match when.as_str() {
                "Just now" | "Yesterday" => when.to_lowercase(),
                day if day.ends_with("ago") => when,
                day => format!("on {day}"),
            };
            let on = if side.behind { " Those have gone on since: start fresh to have it see that." } else { "" };
            format!("It sees everything as it was {when}, and changes nothing by itself.{on}")
        }
    };
    let model = side.model.as_ref().map(|model| {
        let change = words_of(model.name.to_string(), theme);
        change.on_press(|app: &mut App, tx: &mut Tx| app.choose_model(Job::SideChat, tx))
    });
    let words = text(words).font(small).color(theme.faint).wrap().w_full();
    col().w_full().gap(3.0).mt(2.0).child(words).children(model.map(|model| row().child(model)))
}

/// Who answers, to be pressed for somebody else.
fn words_of(name: String, theme: &Theme) -> El {
    row()
        .key("who answers on the side")
        .h(22.0)
        .items_center()
        .gap(5.0)
        .hover_group()
        .cursor(rune::Cursor::Pointer)
        .label(format!("Answered by {name}. Pick another model"))
        .child(text(name).font(body(12.5, 500.0)).color(theme.muted).group_color(theme.text).truncate().shrink())
        .child(icon(&icons::CHEVRON_DOWN, icons::TINY, theme.faint).group_color(theme.text))
}

/// Before anything was asked.
fn nothing(session: &Session, theme: &Theme) -> El {
    let font = TextStyle { line_height: 26.0, tracking: -0.3, ..display(19.0, 650.0) };
    let about = match session.kind {
        Kind::Card => {
            "Names, a second opinion, another way to put something. What you like goes on the card with a click."
        }
        Kind::Preset => "A second opinion, or what a setting does. The Co-Creator doesn’t hear any of it.",
    };
    let title = text("Think out loud").font(font).color(theme.muted);
    let about = text(about).font(TextStyle { line_height: 20.0, ..body(13.5, 400.0) }).color(theme.faint);
    let about = about.wrap().align(Align::Center).max_w(300.0);
    col().key(PAGE).w_full().grow(1.0).min_h(0.0).center().gap(6.0).child(title).child(about)
}

fn said(app: &App, session: &Arc<Session>, width: f32) -> El {
    let theme = &app.look.theme;
    let side = &session.side;
    let last = side.said.len().checked_sub(1).filter(|_| side.live.is_none());
    let mut rows: Vec<El> = side
        .said
        .iter()
        .enumerate()
        .map(|(n, one)| {
            if one.yours && app.looks_through(Area::Side) {
                return yours(&one.text, width, theme);
            }
            if one.yours {
                let look = (app.look.revision, width.to_bits());
                return memo(format!("asked {n}"), look, || yours(&one.text, width, theme));
            }
            theirs(app, session, one, n, last == Some(n), width)
        })
        .collect();
    if let Some(live) = &side.live {
        let name = side.model.as_ref().map(|model| &*model.name).unwrap_or_default();
        let coming = talk::coming(app, live, false, width);
        let coming = col().key("their answer").w_full().gap(10.0).child(speaks(name, theme)).children(coming);
        rows.push(coming.instant_changes());
    }
    let page =
        col().key(PAGE).w_full().grow(1.0).min_h(0.0).pt(22.0).pb(16.0).scroll(ScrollSpec { stick_bottom: true });
    let page = page.mt(8.0);
    page.child(col().w_full().gap(APART).children(rows)).clip_fade_linear(0.0, 22.0, 0.0, 18.0)
}

fn yours(words: &str, width: f32, theme: &Theme) -> El {
    let said = selectable(text(words).font(PROSE).color(theme.text).wrap().wrap_anywhere(), theme);
    let said = said.max_w(width * 0.86 - 30.0);
    let said = el().px(15.0).py(10.0).radius(18.0).fill(bubble(theme)).child(said);
    col().w_full().items_end().child(said)
}

fn speaks(model: &str, theme: &Theme) -> El {
    text(model.to_owned()).font(body(13.0, 600.0)).color(theme.soft).truncate().w_full()
}

fn theirs(app: &App, session: &Session, one: &Spoken, n: usize, last: bool, width: f32) -> El {
    let theme = &app.look.theme;
    let texts = pieces(&one.text);
    let several = texts.len() > 1;
    let parts = texts.into_iter().enumerate().map(|(at, piece)| match piece {
        Piece::Words(words) => prose(words, width, false, theme).key(format!("words {at}")),
        Piece::Text(words) => {
            let copied = words.to_owned();
            let copy = tool(&icons::COPY, "Copy this", theme);
            let copy = copy.on_press(move |app: &mut App, tx: &mut Tx| app.copy(&copied, tx));
            let foot = row().w_full().items_center().justify_end().gap(4.0).mt(6.0);
            let foot = foot.children(uses(app, session, format!("use text {n} {at}"), words.to_owned(), theme));
            col()
                .key(format!("text {at}"))
                .w_full()
                .pt(13.0)
                .pb(8.0)
                .px(15.0)
                .radius(16.0)
                .fill(theme.solid)
                .border(1.0, theme.line)
                .child(prose(words, width - 30.0, false, theme))
                .child(foot.child(copy))
        }
    });
    let whole: Vec<El> = parts.collect();
    let copied = Arc::clone(&one.text);
    let copy = tool(&icons::COPY, "Copy", theme).on_press(move |app: &mut App, tx: &mut Tx| app.copy(&copied, tx));
    let words = useful(&one.text);
    let takes = (!several).then(|| uses(app, session, format!("use {n}"), words.clone(), theme)).flatten();
    let send = worded(&icons::SEND, "To the Co-Creator", theme);
    let send = send.help("Puts it into the message box of the conversation");
    let send = send.on_press(move |app: &mut App, tx: &mut Tx| {
        app.cocreator.side.open = false;
        app.suggest_to_cocreator(&words, tx);
    });
    let again = last.then(|| {
        tool(&icons::REFRESH, "Another answer", theme).on_press(|app: &mut App, tx: &mut Tx| {
            tx.scroll_to_bottom_instant(PAGE);
            app.aside(Aside::Again);
        })
    });
    let cut = one.cut.then(|| text("Stopped early").font(body(12.0, 400.0)).color(theme.accent).nowrap().ml(6.0));
    let tools = tools(last).ml(-7.0).mt(2.0).children(takes).child(send).children(again).child(copy).children(cut);
    col()
        .key(format!("answered {n}"))
        .w_full()
        .gap(10.0)
        .hover_group()
        .child(speaks(one.model.as_deref().unwrap_or("Side chat"), theme))
        .children(whole)
        .child(tools)
}

/// Why there is no answer, and the way on.
fn trouble(side: &Beside, theme: &Theme) -> Option<El> {
    let waits = side.live.is_none() && side.said.last().is_some_and(|last| last.yours);
    let link = |label: &'static str| words(label, body(13.0, 600.0), theme.accent).cursor(rune::Cursor::Pointer);
    if side.model.is_none() {
        let choose = link("Choose a model");
        let choose = choose.on_press(|app: &mut App, tx: &mut Tx| app.choose_model(Job::SideChat, tx));
        return Some(trouble_line("The side chat has a model of its own, and none yet.", Some(choose), theme));
    }
    let again = waits.then(|| link("Try again").on_press(|app: &mut App, _: &mut Tx| app.aside(Aside::Again)));
    match &side.trouble {
        Some(why) => Some(trouble_line(why, again, theme)),
        None if waits => Some(trouble_line("Nothing answered this.", again, theme)),
        None => None,
    }
}
