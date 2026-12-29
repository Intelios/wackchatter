//! The island while somebody is with a Co-Creator: who they are working on, the model that helps, and
//! how much of it the conversation takes.

use std::sync::Arc;

use rune::{El, LineCap, Path, Shape as Drawing, TextStyle, Tx, col, el, oklcha, row, text};
use wackchatter_engine::cocreator::{Kind, Room};
use wackchatter_engine::session::{COUNTED, Session, SessionLine};
use wackchatter_engine::{State, Work};

use super::model::cache;
use super::options::{end, feet, foot, head, hovers, list, option, pill, tick};
use super::{opener, pane, stack};
use crate::app::App;
use crate::cocreator::{dots, stands};
use crate::controls::{off, switch};
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::popup::Pane;
use crate::theme::{Theme, body, display};

/// How large the ring is, and how thick.
const RING: f32 = 20.0;
const THICK: f32 = 2.6;

/// Who it is about, as a face or a sign.
fn mark(kind: Kind, who: &wackchatter_engine::Speaker, theme: &Theme) -> El {
    match kind {
        Kind::Card => face(theme, who.portrait.as_deref(), &who.name, false, Size::SMALL),
        Kind::Preset => {
            let sign = icon(&icons::SLIDERS, 17.0, theme.accent);
            el().w(30.0).h(30.0).center().radius(10.0).fill(theme.accent_soft).child(sign)
        }
    }
}

/// Where it comes from, and where it will go.
fn whence(app: &App, session: &Session) -> String {
    let line = app.view.sessions.iter().find(|line| line.id == session.id);
    match (session.kind, session.file.is_some()) {
        (_, false) if session.gone => "No longer in your library".into(),
        (Kind::Card, true) => "From your library".into(),
        (Kind::Card, false) => {
            format!("New card · {} of {COUNTED}", line.map_or(0, |line| line.about.written))
        }
        (Kind::Preset, true) if app.view.bench.name == session.file => "Your chat preset".into(),
        (Kind::Preset, _) => "A preset".into(),
    }
}

/// The part of the island at rest that says what is being worked on.
pub fn who(app: &App, session: &Session, snug: bool) -> El {
    let theme = &app.look.theme;
    let name = TextStyle { line_height: 16.7, ..display(14.5, 650.0) };
    let second = TextStyle { line_height: 13.2, ..body(11.5, 400.0) };
    let names = stack(
        text(session.who.name.as_str()).font(name).color(theme.text).truncate(),
        text(whence(app, session)).font(second).color(theme.muted).truncate(),
    );
    opener("sessions", Pane::Sessions)
        .label(format!("{}. Other sessions", session.who.name))
        .max_w(if snug { 200.0 } else { 280.0 })
        .pl(6.0)
        .pr(10.0)
        .child(mark(session.kind, &session.who, theme))
        .child(names.shrink())
        .child(icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.muted))
}

/// How full the model is.
pub fn ring(app: &App, session: &Session) -> El {
    let theme = &app.look.theme;
    let percent = session.room.percent();
    let share = percent.map_or(0.0, |percent| (percent as f32 / 100.0).clamp(0.0, 1.0));
    let color = tone(session.room, theme);
    let summing = session.live.as_ref().is_some_and(|live| live.folding);
    let said = match percent {
        _ if summing => "Summing up the conversation".into(),
        Some(percent) => format!("{percent}% of the model’s context is used"),
        None => "How much of the model’s context is used".into(),
    };
    let drawn = el().size(RING, RING).shape(ring_of(share, color));
    opener("room", Pane::Room).w(34.0).justify_center().label(said.clone()).help(said).child(drawn)
}

fn ring_of(share: f32, color: rune::Color) -> Drawing {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let (middle, radius) = ([RING / 2.0; 2], (RING - THICK) / 2.0 - 1.0);
    let whole = Path::arc(middle, radius, 0.0, TAU);
    let track = Drawing::new().stroke_path(&whole, THICK, LineCap::Butt, oklcha(1.0, 0.0, 0.0, 0.16));
    if share <= 0.0 {
        return track;
    }
    let arc = Path::arc(middle, radius, -FRAC_PI_2, TAU.mul_add(share, -FRAC_PI_2));
    track.stroke_path(&arc, THICK, LineCap::Round, color)
}

/// The accent, until it is close to the end.
fn tone(room: Room, theme: &Theme) -> rune::Color {
    match room.percent() {
        Some(100..) => theme.danger,
        _ => theme.accent,
    }
}

/// The other sessions, to go to one of them.
pub fn sessions(app: &App) -> El {
    let theme = &app.look.theme;
    let here = app.session().map(|session| &session.id);
    let is_card = app.session().is_some_and(|session| session.kind == Kind::Card);
    let rows = app.view.sessions.iter().map(|line| one(app, line, here == Some(&line.id)));
    let all = pill(&icons::LIST, "All sessions", theme).key("all sessions");
    let all = all.on_press(|app: &mut App, tx: &mut Tx| app.show_sessions(tx));
    let new = pill(&icons::PLUS, "New card", theme).key("new card");
    let new = new.on_press(|app: &mut App, tx: &mut Tx| app.create_card(None, tx));
    pane(440.0)
        .child(head("Sessions", None, theme))
        .child(list(360.0).children(rows))
        .child(row().w_full().items_center().gap(8.0).pt(2.0).px(4.0).children(is_card.then_some(new)).child(all))
}

fn one(app: &App, line: &SessionLine, here: bool) -> El {
    let theme = &app.look.theme;
    let before = match line.state {
        State::Unread => {
            let dot = el().w(9.0).h(9.0).radius(4.5).fill(theme.accent).pin(None, Some(-1.0), Some(-1.0), None);
            el().child(mark(line.kind, &line.who, theme)).child(dot)
        }
        _ => mark(line.kind, &line.who, theme),
    };
    let last = if here {
        tick(theme)
    } else if line.state == State::Writing {
        dots(app.still.get(), theme.accent)
    } else {
        end(app.dates.borrow().short(line.about.modified.as_millisecond()).unwrap_or_default(), theme)
    };
    let id = Arc::clone(&line.id);
    hovers(option(before, &line.who.name, &stands(line, theme).0, Some(last), theme))
        .key(format!("session {}", line.id))
        .label(line.who.name.clone())
        .on_press(move |app: &mut App, tx: &mut Tx| if here { app.fold_island(tx) } else { app.open_session(&id, tx) })
}

/// What fills the model, and a way to make room in it.
pub fn room(app: &App, session: &Session) -> El {
    let theme = &app.look.theme;
    let (room, words) = (session.room, body(12.5, 400.0));
    let number = |tokens: u64| format!("~{}", grouped(tokens));
    let name = session.model.as_ref().map_or("No model yet", |model| &*model.name);
    let name = text(name.to_owned()).font(display(16.0, 700.0)).color(theme.text).truncate().shrink().min_w(0.0);
    let percent = room
        .percent()
        .map(|percent| text(format!("{percent}%")).font(display(24.0, 750.0)).color(tone(room, theme)).nowrap());
    let top = row().w_full().items_center().justify_between().gap(12.0).px(6.0).child(name).children(percent);

    let used = match room.holds {
        Some(holds) => format!("{} of {} tokens", number(room.used), grouped(holds)),
        None => format!("{} tokens. Nobody says how much this model holds.", number(room.used)),
    };
    let used = text(used).font(words).color(theme.muted).wrap().px(6.0);
    let kind = if session.kind == Kind::Card { "the card" } else { "the preset" };
    let part = |label: String, tokens: u64| {
        row()
            .w_full()
            .justify_between()
            .gap(12.0)
            .child(text(label).font(words).color(theme.soft).wrap().shrink().min_w(0.0))
            .child(text(number(tokens)).font(words).color(theme.muted).nowrap())
    };
    let parts = col()
        .w_full()
        .gap(6.0)
        .px(6.0)
        .py(10.0)
        .border_sides([1.0, 0.0, 1.0, 0.0], theme.line)
        .child(part(format!("Instructions, {kind} and what it learns from"), room.fixed))
        .children((room.summary > 0).then(|| part("The summary of what came before".into(), room.summary)))
        .child(part("The conversation since".into(), room.talk()))
        .child(cache(session.cached, "session", theme));

    let itself = session.set.get("sumsUp").and_then(serde_json::Value::as_bool).unwrap_or(true);
    let says = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text("Sum up by itself").font(body(13.0, 500.0)).color(theme.text).nowrap())
        .child(foot("Once the model is nearly full. Everything you both said stays here to read.", theme));
    let turn = switch(itself, theme).label_static("Sum up by itself").on_press(move |app: &mut App, _: &mut Tx| {
        app.work(Work::Set { what: "sumsUp".into(), to: (!itself).into() });
    });
    let by_itself = row().w_full().items_center().gap(14.0).px(6.0).child(says).child(turn);

    let live = session.live.as_ref();
    let now = match live {
        Some(live) if live.folding => {
            pill(&icons::STOP, "Stop summing up", theme).on_press(|app: &mut App, _: &mut Tx| _ = app.work(Work::Stop))
        }
        Some(_) => off(pill(&icons::MEMORY, "Sum up now", theme)).help("Wait until the Co-Creator is done"),
        None if !session.can_fold => {
            off(pill(&icons::MEMORY, "Sum up now", theme)).help("There is nothing to sum up yet")
        }
        None => pill(&icons::MEMORY, "Sum up now", theme)
            .help("Has the model sum up what was said so far, and go on from there")
            .on_press(|app: &mut App, tx: &mut Tx| {
                app.work(Work::SumUp);
                app.fold_island(tx);
            }),
    };
    let about = foot("Counts are estimates until the provider says.", theme);
    pane(400.0)
        .child(head("How full the model is", None, theme))
        .child(top)
        .child(used)
        .child(parts)
        .child(by_itself)
        .child(feet([about, now.key("sum up")]))
}
