//! The island in the Arena: how the visit goes, what the sitting cost, and the pool: the models rounds are
//! drawn from.

use std::sync::Arc;

use rune::{Cursor, Cx, El, Shadow, Shape, TextStyle, Tx, col, el, row, text};
use wackchatter_engine::Play;
use wackchatter_engine::arena::{Arena as Shown, Entrant};

use super::options::{hovers, list};
use super::{HEIGHT, apart, opener, over, pane, stack};
use crate::app::App;
use crate::arena::{Armed, caps, dollars, figure, series, verdict_color};
use crate::controls::{QUICK, disarms, small_switch};
use crate::icons::{self, icon};
use crate::popup::Pane;
use crate::theme::{Theme, body, display};

/// The most marks of a visit there is room for.
const MARKS: usize = 24;
/// How long the list of the pool gets, and how much of the window it may take.
const TALLEST: f32 = 460.0;
const SHARE: f32 = 0.56;

/// What it says while somebody is there.
pub fn rest(app: &App) -> El {
    let theme = &app.look.theme;
    let whole = row().h(HEIGHT).items_center().gap(4.0).px(6.0);
    let name = text("Arena").font(display(14.0, 650.0)).color(theme.accent).nowrap();
    let mark = row().items_center().gap(8.0).pl(12.0).pr(10.0);
    let mark = mark.child(icon(&icons::ARENA, icons::SMALL, theme.accent)).child(name);
    let Some(shown) = &app.view.arena else { return whole.child(mark) };

    let sitting = shown.sitting.as_ref().map(|sitting| {
        let spend = sitting.spend;
        let rounds = super::count(sitting.lately.sitting.to - sitting.lately.sitting.from, "round");
        let more = if spend.complete { "" } else { "+" };
        let (cost, about) = match (spend.priced, spend.complete) {
            (false, _) => (String::new(), "This sitting"),
            (true, true) => (format!(" · {}", dollars(spend.dollars)), "This sitting, at the providers’ listed prices"),
            (true, false) => (
                format!(" · {}{more}", dollars(spend.dollars)),
                "This sitting. Some replies have no recorded usage or price and are left out.",
            ),
        };
        let small = TextStyle { line_height: 13.2, ..body(11.0, 400.0) };
        let first = text(format!("{rounds}{cost}")).font(TextStyle { line_height: 16.25, ..body(13.0, 600.0) });
        let first = first.color(theme.text).nowrap();
        let second = text("This sitting").font(small).color(theme.faint).nowrap();
        stack(first, second).pl(6.0).pr(10.0).help(about)
    });
    let playable = shown.pool().filter(|one| one.drawn).count();
    let small = TextStyle { line_height: 13.2, ..body(11.0, 400.0) };
    let models = text(super::count(playable, "model")).font(TextStyle { line_height: 16.25, ..body(13.0, 600.0) });
    let models = stack(text("Pool").font(small).color(theme.faint).nowrap(), models.color(theme.text).nowrap());
    let pool = opener("the pool", Pane::Pool)
        .label_static("The pool")
        .help("The models the Arena draws from")
        .px(10.0)
        .child(models)
        .child(icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.muted));
    let stop = shown.busy.then(|| {
        el().key("stop generating")
            .size(38.0, 38.0)
            .center()
            .radius(19.0)
            .hover_fill(theme.danger_soft)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static("Stop generating")
            .help("Stop generating")
            .on_press(|app: &mut App, _: &mut Tx| app.play(Play::Stop))
            .child(icon(&icons::STOP, icons::SMALL, theme.danger))
    });
    whole
        .child(mark)
        .children(streak(shown, theme))
        .children(sitting.map(|sitting| row().items_center().gap(4.0).child(apart()).child(sitting)))
        .child(apart())
        .child(pool)
        .children(stop)
}

/// A mark for every round of this visit.
fn streak(shown: &Shown, theme: &Theme) -> Option<El> {
    const SIZE: [f32; 2] = [5.0, 14.0];
    const EVERY: f32 = SIZE[0] + 3.0;
    let visit = &shown.blind.visit;
    let last = &visit[visit.len().saturating_sub(MARKS)..];
    let shape = last.iter().enumerate().fold(Shape::new(), |shape, (n, verdict)| {
        let at = [n as f32 * EVERY, 0.0, SIZE[0], SIZE[1]];
        shape.rounded_rect(at, 2.0, verdict_color(*verdict, theme).alpha(0.85))
    });
    let marks = el().size(last.len() as f32 * EVERY - 3.0, SIZE[1]).shape(shape);
    (!last.is_empty()).then(|| row().px(8.0).help("This visit, one mark per round").child(marks))
}

impl App {
    fn leave_pool(&mut self, contender: &Arc<str>) {
        if self.sure_in_arena(Armed::Leave(Arc::clone(contender))) {
            self.play(Play::Leave(Arc::clone(contender)));
        }
    }

    fn erase_rounds(&mut self, contender: &Arc<str>) {
        if self.sure_in_arena(Armed::Erase(Arc::clone(contender))) {
            self.play(Play::Erase(Arc::clone(contender)));
        }
    }
}

/// How wide the rating is, and what is after the switch.
const RATING: f32 = 54.0;
const LAST: f32 = 64.0;

/// Everybody who can be drawn, and those who were.
pub fn pool(app: &App, shown: &Arc<Shown>, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let add = row()
        .key("add a model")
        .w_full()
        .h(38.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .radius(12.0)
        .fill(theme.raised)
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("Add a model")
        .on_press(|app: &mut App, tx: &mut Tx| app.choose_entrant(tx))
        .child(icon(&icons::PLUS, icons::SMALL, theme.accent))
        .child(text("Add a model").font(body(13.0, 400.0)).color(theme.accent).nowrap());
    let on = shown.pool().filter(|one| one.drawn).count();
    let head = row()
        .w_full()
        .justify_between()
        .px(8.0)
        .child(caps(&format!("In the pool · {on} of {}", shown.pool().count()), theme))
        // Over the numbers, which have a switch and a button after them.
        .child(caps("Rating", theme).mr(LAST + 28.0 + 20.0));
    let there = shown.pool().map(|one| entrant(app, shown, one, theme));
    let gone = shown.everybody.iter().filter(|one| !one.in_pool).map(|one| removed(app, shown, one, theme));
    let (there, gone): (Vec<El>, Vec<El>) = (there.collect(), gone.collect());
    let none = there.is_empty().then(|| {
        let none = text("No models yet. Add two to start.").font(body(13.0, 400.0)).color(theme.faint);
        none.px(8.0).py(10.0)
    });
    let group = (!gone.is_empty()).then(|| row().px(8.0).pt(10.0).pb(4.0).child(caps("Removed · results kept", theme)));
    let tallest = (cx.window_height() * SHARE).min(TALLEST);
    let list = list(tallest).gap(1.0).children(none).children(there).children(group).children(gone);
    pane(460.0).padding(8.0).gap(8.0).child(add).child(head).child(list)
}

fn whole(one: &Entrant) -> El {
    let row = row().w_full().items_center().gap(10.0).px(8.0).py(6.0).radius(10.0);
    hovers(row).key(format!("entrant {}", one.id))
}

/// Their colour, what they are called, and something about them.
fn who(shown: &Shown, one: &Entrant, about: String, quiet: bool, theme: &Theme) -> [El; 2] {
    let dot = el().size(8.0, 8.0).radius(4.0).fill(series(shown.colour(&one.id)));
    let name = text(shown.name(&one.id).to_owned()).font(TextStyle { line_height: 16.9, ..body(13.5, 600.0) });
    let name = name.color(theme.text).truncate();
    let about = text(about).font(TextStyle { line_height: 14.4, ..body(11.5, 400.0) }).color(theme.faint).truncate();
    let dims = |part: El| if quiet { part.opacity(0.5) } else { part };
    let names = col().grow(1.0).min_w(0.0).child(dims(name)).child(about);
    [row().w(10.0).child(dims(dot)), names]
}

fn rating(one: &Entrant, theme: &Theme) -> El {
    let said = one.rating.map_or("—".into(), |(rating, provisional)| {
        format!("{rating}{}", if provisional && one.in_pool { "?" } else { "" })
    });
    row().w(RATING).justify_end().child(figure(said, 11.5, 400.0, theme.soft))
}

fn entrant(app: &App, shown: &Shown, one: &Entrant, theme: &Theme) -> El {
    let about = match (one.blocked, &one.counts_as) {
        (Some(why), _) => why.to_owned(),
        (_, Some(other)) => format!("Counted as {}", shown.name(other)),
        _ if one.drawn => one.model.to_string(),
        _ => "Sitting out".into(),
    };
    let turn = {
        let (id, on) = (Arc::clone(&one.id), one.drawn);
        small_switch(on, theme)
            .key("plays")
            .label(format!("{} in the next rounds", shown.name(&id)))
            .on_press(move |app: &mut App, _: &mut Tx| app.play(Play::Draw { contender: Arc::clone(&id), on: !on }))
    };
    let armed = app.is_armed_arena(&Armed::Leave(Arc::clone(&one.id)));
    let help =
        if armed { "Click again to remove. Its results stay on the leaderboard." } else { "Remove from the pool" };
    let id = Arc::clone(&one.id);
    let leaves = last("remove", armed, if armed { Some("Remove") } else { None }, theme)
        .label(format!("Remove {} from the pool", shown.name(&one.id)))
        .help(help)
        .on_press(move |app: &mut App, _: &mut Tx| app.leave_pool(&id));
    whole(one)
        .children(who(shown, one, about, !one.drawn || !one.can_play(), theme))
        .child(rating(one, theme))
        .child(turn)
        .child(row().w(LAST).justify_end().child(leaves))
}

/// Somebody who isn't in it any more, with rounds that still count.
fn removed(app: &App, shown: &Shown, one: &Entrant, theme: &Theme) -> El {
    let armed = app.is_armed_arena(&Armed::Erase(Arc::clone(&one.id)));
    let id = Arc::clone(&one.id);
    let short = one.model.rsplit('/').next().unwrap_or_default().to_owned();
    let erase = last("erase", armed, Some(if armed { "Erase its rounds" } else { "Erase" }), theme)
        .help("Delete every round this model played")
        .on_press(move |app: &mut App, _: &mut Tx| app.erase_rounds(&id));
    whole(one)
        .children(who(shown, one, short, true, theme))
        .child(rating(one, theme))
        .child(row().min_w(LAST + 38.0).justify_end().child(erase))
}

/// What takes somebody away: a sign, or words.
fn last(key: &'static str, armed: bool, words: Option<&'static str>, theme: &Theme) -> El {
    const TALL: f32 = 26.0;
    let button = row().key(key).h(TALL).center().radius(TALL / 2.0).hover_group().cursor(Cursor::Pointer);
    let ink = if armed { theme.text } else { theme.faint };
    let button = match words {
        Some(words) => {
            let label = text(words).font(body(11.5, 400.0)).color(ink).group_color(theme.text).nowrap();
            button.px(9.0).label_static(words).child(label)
        }
        None => button.w(TALL).child(icon(&icons::CLOSE, icons::TINY, ink).group_color(theme.text)),
    };
    let button = disarms(button, App::disarm_arena);
    if armed {
        let line = Shadow { spread: 1.0, color: theme.danger, inset: true, ..Shadow::default() };
        button.fill(theme.danger_soft).box_shadow(line)
    } else {
        button.hover_fill(over())
    }
}
