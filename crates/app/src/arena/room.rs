//! The Benchmark: one room for both ways of comparing models.
//!
//! Blind, a character, a cue and two models are drawn, and only that counts. With the names showing
//! somebody picks all of it themselves, and nothing does. The room doesn't scroll as a page: the replies
//! do, so the seam and the keys never leave the screen.

use std::sync::Arc;

use rune::{Cursor, El, TextEdit, TextStyle, Tx, col, el, row, text};
use wackchatter_engine::Play;
use wackchatter_engine::arena::{Arena as Shown, Bout, Entrant, Fix, Progress, Reply, Ring};

use super::duel::{self, Duel, SMALLER, facts, foot, kbd_on, keys, problem, scene, stop};
use super::{Screen, dot, figure, ghost, one_line, pill, series};
use crate::app::App;
use crate::controls::{QUICK, off, scrolls, small_switch};
use crate::icons::{self, icon};
use crate::popup::Pane;
use crate::spelling::spelled;
use crate::studio::small;
use crate::theme::{Theme, body, display};

/// Beside the room, and under it.
const SIDE: f32 = 22.0;
const UNDER: f32 = 16.0;
const GAP: f32 = 12.0;
/// How many fit beside each other with their names showing.
const MOST: usize = 4;
const CUE: &str = "the cue they all answer";

/// What somebody picks here themselves.
#[derive(Default)]
pub struct State {
    /// The names show, and nothing is scored.
    pub labelled: bool,
    /// Whoever would be compared was picked for the first time.
    begun: bool,
    card: Option<Arc<str>>,
    cue: TextEdit,
    picked: Vec<Arc<str>>,
    /// The run somebody went back to. Otherwise the last one shows.
    at: Option<usize>,
    pub counting: duel::Counting,
}

impl State {
    pub fn card(&self) -> Option<&Arc<str>> {
        self.card.as_ref()
    }

    pub fn compare_on(&mut self, card: &Arc<str>) {
        self.card = Some(Arc::clone(card));
    }
}

impl App {
    /// Takes in what became of the rounds.
    pub(super) fn tend_room(&mut self, shown: &Shown, now: f64) {
        let room = &mut self.arena.room;
        room.counting.follow(shown.blind.bout.as_ref(), shown.blind.moves, now);
        if !std::mem::replace(&mut room.begun, true) {
            let drawn = shown.pool().filter(|one| one.drawn && one.can_play());
            room.picked = drawn.take(2).map(|one| Arc::clone(&one.id)).collect();
            room.cue = TextEdit::new(shown.settings.cues.first().map_or("", |cue| &*cue.text));
        }
        let can = |id: &Arc<str>| shown.pool().any(|one| one.id == *id && one.can_play());
        room.picked.retain(can);
        room.at = room.at.filter(|at| at + 1 < shown.bench.len());
    }

    /// Has names show, or not.
    pub fn show_names(&mut self, labelled: bool) {
        self.arena.room.labelled = labelled;
    }

    fn turn_model(&mut self, id: &Arc<str>) {
        let picked = &mut self.arena.room.picked;
        match picked.iter().position(|other| other == id) {
            Some(at) => _ = picked.remove(at),
            None if picked.len() < MOST => picked.push(Arc::clone(id)),
            None => {}
        }
    }

    /// Why nothing can be run now.
    fn not_run(&self, shown: &Shown) -> Option<String> {
        let room = &self.arena.room;
        match () {
            () if shown.blocked.is_some() => shown.blocked.as_ref().map(|blocked| blocked.why.to_string()),
            () if room.card.is_none() => Some("Choose a character first.".into()),
            () if room.picked.len() < 2 => Some("Pick at least two models.".into()),
            () if room.cue.text.trim().is_empty() => Some("Write a cue.".into()),
            () => None,
        }
    }

    fn run_cue(&mut self) {
        let Some(shown) = self.view.arena.clone() else { return };
        if self.not_run(&shown).is_some() || shown.bench.last().is_some_and(|bout| !bout.is_settled()) {
            return;
        }
        let room = &mut self.arena.room;
        let Some(card) = room.card.clone() else { return };
        room.at = None;
        let (cue, who) = (room.cue.text.trim().to_owned(), room.picked.clone());
        self.play(Play::Compare { card, cue, who });
    }
}

/// Whether the next round can be drawn: there is something to draw, and nothing left to decide.
pub fn goes_on(shown: &Shown) -> bool {
    let blind = &shown.blind;
    blind.blocked.is_none() && (blind.bout.is_none() || blind.verdict.is_some())
}

pub fn view(app: &App, shown: &Arc<Shown>) -> El {
    let room = app.margin.room(app.window.get()).1 - 2.0 * SIDE;
    let whole = col().w_full().h_full().px(SIDE).pb(UNDER).gap(GAP);
    if app.arena.room.labelled { labelled(app, shown, whole, room) } else { blind(app, shown, whole, room) }
}

/// What went wrong the last time something was compared in this place.
pub fn trouble(shown: &Shown, ring: Ring, theme: &Theme) -> Option<El> {
    shown.trouble.as_ref().filter(|(at, _)| *at == ring).map(|(_, why)| problem(why, theme))
}

/// Whether the names show, and the way to what rounds are drawn from.
fn ways(app: &App, shown: &Shown) -> [El; 2] {
    let theme = &app.look.theme;
    let blind = !app.arena.room.labelled;
    let writes = |bout: Option<&Arc<Bout>>| bout.is_some_and(|bout| !bout.is_settled());
    let busy = writes(shown.blind.bout.as_ref()) || writes(shown.bench.last());
    let help = if blind { "Who wrote what stays hidden until you vote" } else { "Names show; nothing is scored" };
    let turn = small_switch(blind, theme)
        .key("blind")
        .label_static("Blind")
        .on_press(|app: &mut App, _: &mut Tx| app.show_names(!app.arena.room.labelled));
    let turn = if busy { off(turn) } else { turn };
    let about = if blind { "scored" } else { "labelled, not scored" };
    let switch = row()
        .h(30.0)
        .items_center()
        .gap(9.0)
        .pl(8.0)
        .pr(12.0)
        .radius(15.0)
        .border(1.0, theme.line)
        .help(help)
        .child(turn)
        .child(text("Blind").font(body(13.0, 400.0)).color(theme.soft).nowrap())
        .child(text(about).font(body(12.0, 400.0)).color(theme.faint).nowrap());
    let setup = small(Some(&icons::SLIDERS), "Setup", false, theme)
        .key("to setup")
        .on_press(|app: &mut App, _: &mut Tx| app.show_arena(Screen::Setup));
    [switch, setup]
}

fn top(children: impl IntoIterator<Item = El>) -> El {
    row().w_full().items_center().gap(14.0).pt(6.0).px(4.0).children(children)
}

fn blind(app: &App, shown: &Arc<Shown>, whole: El, room: f32) -> El {
    let theme = &app.look.theme;
    let blind = &shown.blind;
    let ways = ways(app, shown);
    let Some(bout) = &blind.bout else {
        let words = "A character, a cue and two models, drawn for you. Sides are a coin flip.";
        let words = text(words).font(TextStyle { line_height: 19.6, ..body(14.5, 400.0) }).color(theme.soft);
        let first = duel::line("Blind benchmark".into(), words.truncate(), theme);
        return whole
            .child(top([first].into_iter().chain(ways)))
            .children(trouble(shown, Ring::Blind, theme))
            .child(start(shown, theme));
    };
    let decided = blind.verdict.is_some();
    let number = blind.visit.len() + usize::from(!decided);
    let about = format!("{} · round {number} this visit", app.card_name(&bout.card));
    let duel = Duel { ring: Ring::Blind, bout, verdict: blind.verdict, ties: true, points: None };
    let next = |label: &'static str| {
        let next = pill(None, label, 46.0, theme).key("next round").child(kbd_on("↵", theme));
        let next = next.on_press(|app: &mut App, _: &mut Tx| app.play(Play::Round));
        if blind.blocked.is_none() { next } else { off(next) }
    };
    let foot = if decided {
        let failed = shown.trouble.as_ref().is_some_and(|(ring, _)| *ring == Ring::Blind);
        let recorded = text(if failed { "" } else { "Recorded." }).font(body(12.5, 400.0)).color(theme.faint);
        foot([recorded, next("Next round")])
    } else if !bout.is_settled() {
        foot([stop(theme)])
    } else {
        let all = keys(&[("1", "A"), ("2", "B"), ("3", "Tie"), ("4", "Both bad")], theme);
        let broken = (!bout.can_be_judged()).then(|| {
            let words = if bout.sides.iter().any(|side| side.state == Progress::Failed) {
                "A reply failed. Try it again, or draw the next round."
            } else {
                "Stopped. Try it again, or draw the next round."
            };
            let skip = small(None, "Skip this round", false, theme)
                .key("skip this round")
                .on_press(|app: &mut App, _: &mut Tx| app.play(Play::Round));
            [text(words).font(body(12.5, 400.0)).color(theme.faint).nowrap(), skip]
        });
        foot([all].into_iter().chain(broken.into_iter().flatten()))
    };
    whole
        .child(top([scene(app, &bout.card, about, &bout.cue)].into_iter().chain(ways)))
        .children(trouble(shown, Ring::Blind, theme))
        .child(duel::view(app, &duel, room))
        .child(foot.key("foot"))
}

/// Before the first round, and where there is none to be had.
fn start(shown: &Shown, theme: &Theme) -> El {
    let Some(blocked) = &shown.blind.blocked else {
        let go = pill(None, "Start a round", 46.0, theme)
            .key("next round")
            .child(kbd_on("↵", theme))
            .on_press(|app: &mut App, _: &mut Tx| app.play(Play::Round));
        let about = "Pick the reply you would keep. Names, speed and cost show after you vote.";
        return begins("Ready when you are", about, theme).child(go);
    };
    let to_setup = |label: &'static str| {
        ghost(None, label, theme).on_press(|app: &mut App, _: &mut Tx| app.show_arena(Screen::Setup))
    };
    let fix = blocked.fix.map(|fix| match fix {
        Fix::Cards => to_setup("Pick characters in Setup"),
        Fix::Cues => to_setup("Add a cue in Setup"),
        Fix::CueOff => to_setup("Switch one on in Setup"),
        Fix::Pool => {
            let open = ghost(None, "Open the pool", theme);
            open.on_press(|app: &mut App, tx: &mut Tx| app.open_island(Pane::Pool, tx))
        }
    });
    let why = text(blocked.why.to_string()).font(body(15.0, 400.0)).color(theme.muted).wrap();
    middle().child(why.align(rune::Align::Center)).children(fix.map(|fix| fix.key("mend it")))
}

/// In the middle of what is otherwise empty.
fn middle() -> El {
    col().w_full().grow(1.0).min_h(0.0).center().gap(12.0).padding(20.0)
}

/// What a place is for, before there is anything in it.
pub fn begins(title: &'static str, about: &'static str, theme: &Theme) -> El {
    let font = TextStyle { tracking: -0.64, line_height: 48.0, ..display(32.0, 750.0) };
    let about = text(about).font(body(15.0, 400.0)).color(theme.muted).wrap().align(rune::Align::Center);
    middle().child(text(title).font(font).color(theme.text).nowrap()).child(about.max_w(480.0))
}

fn labelled(app: &App, shown: &Arc<Shown>, whole: El, room: f32) -> El {
    let theme = &app.look.theme;
    let state = &app.arena.room;
    let cue = one_line(&state.cue, CUE, 14.0, 42.0, theme)
        .grow(1.0)
        .min_w(0.0)
        .placeholder("Write the cue they both answer, e.g. *I say nothing, and wait.*", theme.faint)
        .label_static("Cue")
        .on_submit(|app: &mut App, _: &mut Tx| app.run_cue());
    let cue = spelled(cue, app, CUE, &state.cue, |app| Some(&mut app.arena.room.cue), |_, _| {});
    let first = [super::people::picks(app, None, state.card.as_deref()), cue];
    let last = shown.bench.len().saturating_sub(1);
    let at = state.at.unwrap_or(last);
    let writes = shown.bench.last().is_some_and(|bout| !bout.is_settled());

    let full = state.picked.len() >= MOST;
    let chips = shown.pool().filter(|one| one.can_play()).map(|one| chip(app, shown, one, full));
    let chips = row().grow(1.0).min_w(0.0).flex_wrap().gap(6.0).children(chips);
    let pager = (shown.bench.len() > 1).then(|| {
        let turn = |sign, label, to: Option<usize>| {
            let button = icon_button(sign, label, theme);
            match to.filter(|to| *to <= last) {
                Some(to) => button.on_press(move |app: &mut App, _: &mut Tx| app.arena.room.at = Some(to)),
                None => off(button),
            }
        };
        let words = figure(format!("Run {} of {}", at + 1, last + 1), 11.5, 400.0, theme.muted);
        let before = turn(&icons::CHEVRON_LEFT, "Earlier run", at.checked_sub(1));
        row().items_center().gap(4.0).child(before).child(words).child(turn(
            &icons::CHEVRON_RIGHT,
            "Later run",
            Some(at + 1),
        ))
    });
    let go = if writes {
        small(Some(&icons::STOP), "Stop", false, theme)
            .key("stop")
            .on_press(|app: &mut App, _: &mut Tx| app.play(Play::Stop))
    } else {
        let why = app.not_run(shown);
        let run = pill(Some(&icons::FORWARD), "Run", 32.0, theme).key("run");
        match why {
            Some(why) => row().help(why).child(off(run)),
            None => run.help("Run the cue on every picked model").on_press(|app: &mut App, _: &mut Tx| app.run_cue()),
        }
    };
    let picks = row().w_full().items_center().gap(6.0).child(chips).children(pager).child(go);
    let whole = whole.child(top(first.into_iter().chain(ways(app, shown)))).child(picks).children(trouble(
        shown,
        Ring::Bench,
        theme,
    ));
    let Some(bout) = shown.bench.get(at) else {
        let about = "Pick a character and the models, write a cue, and run it. Nothing here is scored: only blind \
                     rounds move the leaderboard.";
        return whole.child(begins("Side by side, names showing", about, theme));
    };
    let many = bout.sides.len().max(1) as f32;
    let wide = (room - GAP * (many - 1.0)) / many;
    let columns = bout.sides.iter().enumerate().map(|(n, reply)| column(app, shown, bout, reply, n, wide, writes));
    let columns = columns.collect::<Vec<_>>();
    whole.child(row().key(format!("run {}", bout.id)).w_full().grow(1.0).min_h(0.0).gap(GAP).children(columns))
}

/// A model to have in it, or not.
fn chip(app: &App, shown: &Shown, one: &Entrant, full: bool) -> El {
    let theme = &app.look.theme;
    let on = app.arena.room.picked.contains(&one.id);
    let id = Arc::clone(&one.id);
    let dot = dot(shown.colour(&one.id));
    let chip = choice(shown.name(&one.id).to_owned(), Some(dot), on, 30.0, theme).key(format!("compare {id}"));
    if full && !on {
        row().help("Four at a time at most").child(off(chip))
    } else {
        chip.on_press(move |app: &mut App, _: &mut Tx| app.turn_model(&id))
    }
}

/// One of several that can be picked together.
pub fn choice(label: String, first: Option<El>, on: bool, tall: f32, theme: &Theme) -> El {
    let ink = if on { theme.text } else { theme.muted };
    let font = body(if tall < 30.0 { 12.0 } else { 12.5 }, 400.0);
    row()
        .h(tall)
        .items_center()
        .gap(7.0)
        .px(12.0)
        .radius(tall / 2.0)
        .fill(if on { theme.accent_soft } else { theme.raised })
        .border(1.0, if on { theme.accent_line } else { rune::Color::TRANSPARENT })
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("checkbox")
        .checked(on)
        .label(label.clone())
        .children(first)
        .child(text(label).font(font).color(ink).group_color(theme.text).nowrap())
}

/// A round button with only a sign.
pub fn icon_button(sign: &'static rune::Icon, label: &'static str, theme: &Theme) -> El {
    el().key(label)
        .size(28.0, 28.0)
        .center()
        .radius(14.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(icon(sign, icons::SMALL, theme.faint).group_color(theme.text))
}

/// What one of them wrote.
fn column(app: &App, shown: &Shown, bout: &Arc<Bout>, reply: &Arc<Reply>, at: usize, wide: f32, busy: bool) -> El {
    let theme = &app.look.theme;
    let who = reply.by.as_ref().map(|by| &by.contender);
    let name = who.map_or("", |who| shown.name(who)).to_owned();
    let about = match reply.state {
        Progress::Done => reply.by.as_ref().map(facts).unwrap_or_default(),
        Progress::Failed => "Failed".into(),
        Progress::Stopped => "Stopped".into(),
        Progress::Waiting | Progress::Writing => "Writing…".into(),
    };
    let again = (!busy && !reply.state.is_going_on()).then(|| {
        let bout = Arc::clone(&bout.id);
        icon_button(&icons::REFRESH, "Run this one again", theme).help("Run this one again").on_press(
            move |app: &mut App, _: &mut Tx| {
                app.play(Play::Again { ring: Ring::Bench, bout: Arc::clone(&bout), side: at });
            },
        )
    });
    // Beside a long name there would be no room for the figures.
    const ROOM: f32 = 380.0;
    const PAD: f32 = 20.0;
    let name = text(name).font(display(18.0, 700.0)).color(theme.text).wrap().shrink();
    let about = figure(about, 11.0, 400.0, theme.faint);
    let first = row().w_full().min_h(28.0).items_center().gap(10.0).child(name);
    let head = col().w_full().mb(12.0);
    let head = if wide < ROOM {
        head.child(first.justify_between().children(again)).child(about.wrap().w_full())
    } else {
        head.child(first.child(about.truncate().grow(1.0).min_w(0.0)).children(again))
    };
    let inner = wide - 2.0 * PAD;
    let said = match reply.state {
        // The head says that it is being written.
        Progress::Waiting | Progress::Writing if reply.pieces.iter().all(Vec::is_empty) => None,
        _ => Some(duel::said(app, &bout.id, at, reply, SMALLER, inner.min(duel::widest(SMALLER)))),
    };
    let why = duel::ended(reply, theme).filter(|_| reply.state == Progress::Failed);
    let page = col().key("page").w_full().h_full().pt(16.0).px(PAD).pb(22.0).child(head).children(said).children(why);
    let edge = el().pin(Some(0.0), Some(0.0), Some(0.0), None).h(20.0).clip_rounded(20.0);
    let color = who.map_or(theme.line, |who| series(shown.colour(who)));
    let edge = edge.child(el().w_full().h(2.0).fill(color)).inert();
    col()
        .key(format!("column {at}"))
        .w(wide)
        .h_full()
        .radius(20.0)
        .fill(theme.solid)
        .child(scrolls(page, theme))
        .child(edge)
}
