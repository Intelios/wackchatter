//! Tournaments: a bracket drawn as a poster, and the matches it is made of.
//!
//! The list is on the left with the career points under it. A match is fought like a blind round, only
//! that a tie or throwing out both has both write again once, and then one of them has to win.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::Arc;

use rune::{Color, Cursor, Cx, El, Span, TextEdit, TextStyle, Tx, col, el, oklcha, rich, row, text, text_input};
use wackchatter_engine::Play;
use wackchatter_engine::arena::{Arena as Shown, Cup, Fight, Ring};
use wackchatter_story::arena::Verdict;
use wackchatter_story::arena::bracket::{Bracket, SIZES, Slot, Tournament, points, shuffle, stage_name, stages};

use super::board::{SIDE, quiet};
use super::duel::{self, Duel, foot, kbd_on, keys, scene, stop};
use super::room::{begins, choice, trouble};
use super::{Armed, caps, figure, ghost, one_line, people, pill};
use crate::app::App;
use crate::controls::{disarms, off, scrolls};
use crate::icons::{self, icon};
use crate::spelling::spelled;
use crate::studio::small;
use crate::theme::{Theme, body, display};

const WIDEST: f32 = 1400.0;
/// The list, the room beside it, and below what there is only one column.
const LIST: f32 = 250.0;
const BESIDE: f32 = 28.0;
const NARROW: f32 = 900.0;
/// Between two stages, and the least a stage and the champion take.
const APART: f32 = 34.0;
const LEAST: [f32; 2] = [170.0, 180.0];
/// How much of the window isn't a match's.
const AROUND: f32 = 140.0;
const POSTER: TextStyle = TextStyle { tracking: -1.44, line_height: 45.6, ..display(48.0, 800.0) };
const NAME: &str = "what the tournament is called";

#[derive(Default)]
pub struct State {
    cup: Option<Arc<str>>,
    /// The one that was just drawn up is another than was asked for before this was heard.
    founds: Option<u64>,
    /// Another name for it, while somebody writes one.
    name: Option<TextEdit>,
    making: Option<Plan>,
}

/// A tournament that isn't there yet.
struct Plan {
    size: usize,
    name: TextEdit,
    entrants: Vec<Arc<str>>,
    stages: Vec<(Option<Arc<str>>, TextEdit)>,
}

/// So many of these, at random.
fn some_of(mut all: Vec<Arc<str>>, count: usize) -> Vec<Arc<str>> {
    shuffle(&mut all, &RandomState::new().build_hasher().finish().to_string());
    all.truncate(count);
    all
}

fn eligible(shown: &Shown) -> Vec<Arc<str>> {
    shown.drawn().map(|one| Arc::clone(&one.id)).collect()
}

impl Plan {
    fn new(shown: &Shown, everybody: Option<&Arc<str>>) -> Self {
        let size = if eligible(shown).len() >= SIZES[1] { SIZES[1] } else { SIZES[0] };
        let mut plan = Self { size, name: TextEdit::new("Model Cup"), entrants: Vec::new(), stages: Vec::new() };
        plan.draw(size, shown, everybody);
        plan
    }

    /// Draws who plays and what is asked, for this many.
    fn draw(&mut self, size: usize, shown: &Shown, anybody: Option<&Arc<str>>) {
        self.size = size;
        self.entrants = some_of(eligible(shown), size);
        let cues: Vec<&str> = shown.settings.cues.iter().filter(|cue| cue.on).map(|cue| &*cue.text).collect();
        let stage = |n: usize| {
            let card = shown.cards.get(n % shown.cards.len().max(1)).or(anybody).cloned();
            (card, TextEdit::new(cues.get(n % cues.len().max(1)).copied().unwrap_or_default()))
        };
        self.stages = (0..stages(size)).map(stage).collect();
    }

    /// Why it can't be drawn up as it is.
    fn blocked(&self, shown: &Shown) -> Option<String> {
        let size = self.size;
        match () {
            () if eligible(shown).len() < size => Some(format!("You need {size} models switched on in the pool.")),
            () if self.entrants.len() != size => Some(format!("Pick exactly {size} models.")),
            () if self.name.text.trim().is_empty() => Some("Give it a name.".into()),
            () if self.stages.iter().any(|(card, cue)| card.is_none() || cue.text.trim().is_empty()) => {
                Some("Every stage needs a character and a cue.".into())
            }
            () => None,
        }
    }
}

impl State {
    pub fn stage(&self, stage: usize) -> Option<&Arc<str>> {
        self.making.as_ref()?.stages.get(stage)?.0.as_ref()
    }

    pub fn set_stage(&mut self, stage: usize, card: &Arc<str>) {
        if let Some(stage) = self.making.as_mut().and_then(|making| making.stages.get_mut(stage)) {
            stage.0 = Some(Arc::clone(card));
        }
    }

    /// The match that is on screen.
    pub fn fight<'s>(&self, shown: &'s Shown) -> Option<&'s Arc<Fight>> {
        shown.cups.fight.as_ref().filter(|fight| self.making.is_none() && self.cup.as_ref() == Some(&fight.cup))
    }
}

impl App {
    /// Keeps one of them open, the newest unless somebody has picked another.
    pub(super) fn tend_cups(&mut self, shown: &Shown) {
        let founded = self.arena.cups.founds.is_some_and(|number| self.heard(number));
        let cups = &mut self.arena.cups;
        if founded {
            (cups.founds, cups.cup) = (None, None);
        }
        let there = |id: &Arc<str>| shown.cups.list.iter().any(|cup| cup.tournament.id == *id);
        if !cups.cup.as_ref().is_some_and(there) {
            cups.name = None;
            cups.cup = shown.cups.list.first().map(|cup| Arc::clone(&cup.tournament.id));
        }
        if let Some(making) = &mut cups.making {
            // Whoever left the pool meanwhile can't play.
            let can = eligible(shown);
            making.entrants.retain(|id| can.contains(id));
        }
    }

    /// Leaves the name as it was.
    pub(super) fn leave_cup_name(&mut self) {
        self.arena.cups.name = None;
    }

    fn rename_cup(&mut self) {
        let cups = &mut self.arena.cups;
        let (Some(edit), Some(cup)) = (cups.name.take(), cups.cup.clone()) else { return };
        let name = edit.text.trim().to_owned();
        if !name.is_empty() {
            self.play(Play::Rename { cup, name });
        }
    }

    fn open_cup(&mut self, cup: &Arc<str>) {
        self.arena.armed = None;
        self.arena.cups = State { cup: Some(Arc::clone(cup)), ..State::default() };
    }

    /// Begins to draw up another one.
    pub fn plan_cup(&mut self) {
        let Some(shown) = self.view.arena.clone() else { return };
        self.arena.armed = None;
        let anybody = self.view.people.first().map(|person| Arc::clone(&person.card));
        self.arena.cups.making = Some(Plan::new(&shown, anybody.as_ref()));
    }

    fn found_cup(&mut self) {
        let Some(shown) = self.view.arena.clone() else { return };
        let Some(plan) = self.arena.cups.making.take_if(|plan| plan.blocked(&shown).is_none()) else { return };
        let stages = plan.stages.into_iter();
        let stages = stages.filter_map(|(card, cue)| Some((card?, cue.text.trim().to_owned()))).collect();
        self.play(Play::Found { name: plan.name.text.trim().to_owned(), entrants: plan.entrants, stages });
        self.arena.cups.founds = Some(self.arena.sent);
    }

    /// Changes how it is drawn up.
    fn replan(&mut self, change: impl FnOnce(&mut Plan, &Shown, Option<&Arc<str>>)) {
        let Some(shown) = self.view.arena.clone() else { return };
        let anybody = self.view.people.first().map(|person| Arc::clone(&person.card));
        if let Some(plan) = &mut self.arena.cups.making {
            change(plan, &shown, anybody.as_ref());
        }
    }
}

pub fn view(app: &App, shown: &Arc<Shown>, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let state = &app.arena.cups;
    let room = app.margin.room(app.window.get()).1;
    let width = room.min(WIDEST) - 2.0 * SIDE;
    let narrow = room <= NARROW;
    let main = if narrow { width } else { width - LIST - BESIDE };
    let list = list(app, shown).w(if narrow { width } else { LIST });
    let cup = shown.cups.list.iter().find(|cup| Some(&cup.tournament.id) == state.cup.as_ref());
    let page = match (&state.making, state.fight(shown), cup) {
        (Some(plan), ..) => wizard(app, shown, plan, main).key("a new tournament"),
        (_, Some(fight), Some(cup)) => {
            let tall = (cx.window_height() - AROUND).max(360.0);
            fought(app, shown, &cup.tournament, fight, main).h(tall).key("match")
        }
        (_, _, Some(cup)) => poster(app, shown, cup, main).key(format!("poster {}", cup.tournament.id)),
        _ => empty(shown, theme).key("no tournaments"),
    };
    let page = page.w(main);
    let both = if narrow { col() } else { row().items_start() };
    let both = both.w(width).gap(BESIDE).pt(8.0).pb(48.0).child(list).child(page);
    scrolls(col().key("tournaments").w_full().h_full().items_center().child(both), theme)
}

/// Before there are any.
fn empty(shown: &Shown, theme: &Theme) -> El {
    let blocked = shown.cups.blocked.as_deref();
    let new = pill(None, "New tournament", 38.0, theme).key("new tournament");
    let new = if blocked.is_some() { off(new) } else { new.on_press(|app: &mut App, _: &mut Tx| app.plan_cup()) };
    let about = "Four, eight or sixteen models, knocked out blind, stage by stage. Points double each stage.";
    let why = blocked.map(|why| text(why.to_owned()).font(body(12.5, 400.0)).color(theme.faint).wrap());
    begins("No tournaments yet", about, theme).child(new).children(why).py(80.0)
}

fn list(app: &App, shown: &Shown) -> El {
    let theme = &app.look.theme;
    let state = &app.arena.cups;
    let one = |cup: &Arc<Cup>| {
        let it = &cup.tournament;
        let here = state.making.is_none() && state.cup.as_ref() == Some(&it.id);
        let bracket = Bracket::of(it);
        let day = app.dates.borrow().day(it.created).unwrap_or_default();
        let how = match (bracket.champion(), bracket.next()) {
            (Some(champion), _) => format!("Won by {} · {day}", shown.name(champion)),
            _ if it.abandoned => "Stopped".into(),
            (_, Some(next)) => format!("{} models · {}", it.size, stage_name(it.size, next.stage)),
            _ => format!("{} models · under way", it.size),
        };
        let id = Arc::clone(&it.id);
        let name = text(it.name.clone()).font(body(13.5, 650.0)).color(if here { theme.text } else { theme.soft });
        let row = col()
            .key(format!("tournament {id}"))
            .w_full()
            .gap(1.0)
            .px(12.0)
            .py(10.0)
            .radius(12.0)
            .cursor(Cursor::Pointer)
            .role("option")
            .checked(here)
            .label(it.name.clone())
            .on_press(move |app: &mut App, _: &mut Tx| app.open_cup(&id))
            .child(name.truncate())
            .child(text(how).font(body(12.0, 400.0)).color(theme.faint).truncate());
        if here {
            row.fill(theme.raised).border(1.0, theme.line)
        } else {
            row.border(1.0, Color::TRANSPARENT).hover_fill(oklcha(1.0, 0.0, 0.0, 0.04))
        }
    };
    let why = shown.cups.blocked.as_deref();
    let new = row()
        .key("start a tournament")
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(10.0)
        .radius(12.0)
        .cursor(Cursor::Pointer)
        .label_static("New tournament")
        .child(icon(&icons::PLUS, icons::SMALL, theme.accent))
        .child(text("New tournament").font(body(13.5, 400.0)).color(theme.accent).nowrap());
    let new = match why {
        Some(why) => row().w_full().help(why.to_owned()).child(off(new)),
        None => new
            .help("Start a bracket")
            .hover_fill(oklcha(1.0, 0.0, 0.0, 0.04))
            .on_press(|app: &mut App, _: &mut Tx| app.plan_cup()),
    };
    let label = |words| row().px(12.0).pb(6.0).child(caps(words, theme));
    let mut rungs = shown.cups.ladder.iter().filter(|rung| rung.points > 0).take(8).enumerate().peekable();
    let ladder = rungs.peek().is_some().then(|| {
        let rungs = rungs.map(|(n, rung)| {
            let about = format!("{} titles, {} wins", rung.titles.len(), rung.wins);
            let name = text(shown.name(&rung.contender).to_owned()).font(body(13.0, 400.0)).color(theme.soft);
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .px(12.0)
                .py(5.0)
                .child(row().w(22.0).child(figure((n + 1).to_string(), 12.0, 400.0, theme.faint)))
                .child(name.truncate().grow(1.0).min_w(0.0))
                .child(figure(rung.points.to_string(), 13.0, 400.0, theme.soft).help(about))
        });
        col().w_full().gap(2.0).mt(18.0).child(label("Career points")).children(rungs.collect::<Vec<_>>())
    });
    col()
        .gap(4.0)
        .pt(14.0)
        .child(label("Tournaments"))
        .children(shown.cups.list.iter().map(one))
        .child(new)
        .children(ladder)
}

fn head(name: El, about: String, theme: &Theme) -> El {
    col().gap(8.0).child(name).child(figure(about, 12.0, 350.0, theme.muted))
}

fn poster(app: &App, shown: &Shown, cup: &Arc<Cup>, width: f32) -> El {
    let theme = &app.look.theme;
    let it = &cup.tournament;
    let bracket = Bracket::of(it);
    let name = match &app.arena.cups.name {
        Some(edit) => col()
            .child(
                text_input(edit, POSTER)
                    .key(NAME)
                    .single_line()
                    .w(width.min(560.0))
                    .h(56.0)
                    .py((56.0 - POSTER.line_height) / 2.0)
                    .color(theme.text)
                    .caret(theme.text, theme.selection)
                    .no_focus_ring()
                    .label_static("Tournament name")
                    .on_edit_opt(|app: &mut App| app.arena.cups.name.as_mut())
                    .on_submit(|app: &mut App, _: &mut Tx| app.rename_cup())
                    .on_focus_change(|app: &mut App, here: bool, _: &mut Tx| {
                        if !here {
                            app.leave_cup_name();
                        }
                    }),
            )
            .child(el().w_full().h(1.0).fill(theme.accent_line)),
        None => text(it.name.clone()).font(POSTER).color(theme.text).wrap().max_w(width),
    };
    let day = app.dates.borrow().day(it.created).unwrap_or_default();
    let halted = if it.abandoned { " · stopped" } else { "" };
    let count = stages(it.size);
    let about = format!("{} models · {count} stages · points double each stage · started {day}{halted}", it.size);
    let rename = small(None, "Rename", false, theme).key("rename").on_press({
        let name = it.name.clone();
        move |app: &mut App, tx: &mut Tx| {
            app.arena.cups.name = Some(TextEdit::new(name.clone()));
            tx.focus_when_shown(NAME, false);
        }
    });
    let halt = bracket.champion().is_none().then(|| {
        let (id, halts) = (Arc::clone(&it.id), !it.abandoned);
        small(None, if halts { "Stop" } else { "Resume" }, false, theme)
            .key("stop or resume")
            .on_press(move |app: &mut App, _: &mut Tx| app.play(Play::Halt { cup: Arc::clone(&id), halt: halts }))
    });
    let armed = Armed::Cup(Arc::clone(&it.id));
    let sure = app.is_armed_arena(&armed);
    let delete = small(None, if sure { "Delete it and its matches?" } else { "Delete" }, sure, theme).key("delete");
    let delete = disarms(delete, App::disarm_arena).on_press({
        let id = Arc::clone(&it.id);
        move |app: &mut App, _: &mut Tx| {
            if app.sure_in_arena(armed.clone()) {
                app.play(Play::Delete(Arc::clone(&id)));
            }
        }
    });
    let head = row()
        .w_full()
        .flex_wrap()
        .items_end()
        .gaps(10.0, 12.0)
        .child(head(name, about, theme))
        .child(el().grow(1.0))
        .child(rename)
        .children(halt)
        .child(delete);
    let note = "Matches are blind. A tie or “both bad” re-rolls both replies once; after that one of them has to win.";
    col()
        .gap(20.0)
        .pt(10.0)
        .child(head)
        .children(trouble(shown, Ring::Cup, theme))
        .child(drawn(app, shown, cup, &bracket, width))
        .child(text(note).font(body(12.5, 400.0)).color(theme.faint).wrap())
}

/// The bracket: a column for each stage, and whoever won at the end.
fn drawn(app: &App, shown: &Shown, cup: &Cup, bracket: &Bracket<'_>, width: f32) -> El {
    let theme = &app.look.theme;
    let it = &cup.tournament;
    let count = bracket.stages.len() as f32;
    let least = count * (LEAST[0] + APART) + LEAST[1];
    let each = ((width - count * APART) / (count + 1.0)).max(LEAST[0]);
    let last = (width - count * (each + APART)).max(LEAST[1]);
    let stage = |(n, slots): (usize, &Vec<Slot<'_>>)| {
        let font = TextStyle { tracking: -0.22, ..display(22.0, 750.0) };
        let name = text(stage_name(it.size, n)).font(font).color(theme.soft).nowrap();
        let card = it.stages.get(n).map(|stage| app.card_name(&stage.card)).unwrap_or_default();
        let about = format!("{card} · {}", worth(n));
        let name = col().child(name).child(figure(about, 10.5, 400.0, theme.faint).truncate());
        let slots: Vec<El> = slots.iter().map(|slot| played(shown, cup, slot, theme)).collect();
        // They stand halfway between the two before them, however many those are.
        let all = col().grow(1.0).justify_around().gap(14.0).children(slots);
        col().w(each).gap(12.0).child(name).child(all)
    };
    let bracket_wide = row()
        .items_stretch()
        .gap(APART)
        .children(bracket.stages.iter().enumerate().map(stage).collect::<Vec<_>>())
        .child(col().w(last).justify_center().child(champion(shown, bracket, count as usize, theme)));
    if least > width {
        col().w(width).scroll_x().pb(6.0).child(bracket_wide.w(count * (each + APART) + last))
    } else {
        bracket_wide.w(width).pb(6.0)
    }
}

/// What a stage is worth.
fn worth(stage: usize) -> String {
    let points = points(stage);
    format!("{points} {}", if points == 1 { "pt" } else { "pts" })
}

fn champion(shown: &Shown, bracket: &Bracket<'_>, count: usize, theme: &Theme) -> El {
    let won = bracket.champion();
    let (played, all) = bracket.progress();
    let name = won.map_or("Champion", |champion| shown.name(champion)).to_owned();
    let about = match won {
        Some(_) => format!("{} points for the final", points(count - 1)),
        None => format!("{played} of {all} matches played"),
    };
    let ink = if won.is_some() { theme.accent } else { theme.faint };
    let font = TextStyle { line_height: 28.6, ..display(26.0, 800.0) };
    let name = text(name).font(font).color(if won.is_some() { theme.text } else { theme.faint }).wrap();
    let whole = col()
        .w_full()
        .items_start()
        .gap(8.0)
        .padding(20.0)
        .radius(22.0)
        .child(icon(&icons::ARENA, icons::MEDIUM, ink))
        .child(name)
        .child(text(about).font(body(12.0, 400.0)).color(ink).wrap());
    if won.is_some() {
        let down = std::f32::consts::PI;
        whole
            .linear_gradient(down, [(0.0, theme.accent_soft), (1.0, theme.accent_soft.alpha(0.0))])
            .border(1.0, theme.accent_line)
    } else {
        whole.border(1.0, theme.line_strong).border_dash(3.0, 3.0)
    }
}

/// A match: who plays, who won, and the way in.
fn played(shown: &Shown, cup: &Cup, slot: &Slot<'_>, theme: &Theme) -> El {
    let winner = slot.winner();
    let side = |who: Option<&Arc<str>>, n: usize| {
        let place = row().w_full().min_h(34.0).items_center().px(12.0).py(8.0);
        let font = body(13.0, 400.0);
        let Some(who) = who else {
            let words = if slot.stage == 0 { "—".into() } else { format!("Winner of match {}", slot.place * 2 + n) };
            let long = words.len();
            let words = rich(words, vec![Span::new(0, long).italic()]).font(font).color(theme.faint).truncate();
            return place.child(words.shrink().min_w(0.0));
        };
        let name = shown.name(who).to_owned();
        match winner {
            None => place.child(text(name).font(font).color(theme.soft).wrap().shrink()),
            Some(winner) if winner == who => {
                let edge = el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(3.0).fill(theme.accent);
                let name = text(name).font(body(13.0, 600.0)).color(theme.text).wrap().shrink();
                place.child(edge).child(name)
            }
            Some(_) => {
                let long = name.len();
                let name = text(name).font(font).color(theme.faint).wrap().shrink();
                place.child(name.strike(0, long, Some(oklcha(1.0, 0.0, 0.0, 0.2))))
            }
        }
    };
    let open = cup.open.iter().find(|(stage, place, _)| (*stage, *place) == (slot.stage, slot.place));
    let fight = open.map(|(stage, place, why)| {
        let (id, stage, place) = (Arc::clone(&cup.tournament.id), *stage, *place);
        let button = pill(None, "Fight · blind", 30.0, theme).key("fight").w_full().justify_center();
        let button = match why {
            Some(why) => row().w_full().help(why.to_string()).child(off(button)),
            None => button.help("Fight this match blind").on_press(move |app: &mut App, _: &mut Tx| {
                app.play(Play::Fight { cup: Arc::clone(&id), stage, place });
            }),
        };
        row().w_full().px(8.0).pb(8.0).child(button)
    });
    col()
        .key(format!("match {} {}", slot.stage, slot.place))
        .w_full()
        .radius(14.0)
        .clip_rounded(14.0)
        .fill(theme.solid)
        .border(1.0, if open.is_some() { theme.accent_line } else { theme.line })
        .child(side(slot.left, 1))
        .child(el().w_full().h(1.0).fill(theme.line))
        .child(side(slot.right, 2))
        .children(fight)
}

/// A match that is being played.
fn fought(app: &App, shown: &Shown, cup: &Tournament, fight: &Fight, width: f32) -> El {
    let theme = &app.look.theme;
    let bout = &fight.bout;
    let again = if fight.again { " · re-rolled, one of them must win" } else { "" };
    let about = format!("{} · {} · {}{again}", cup.name, stage_name(cup.size, fight.stage), app.card_name(&bout.card));
    let back = small(None, "Back to the bracket", false, theme).key("leave the match");
    let back = if bout.is_settled() { back.on_press(leave) } else { off(back) };
    let decided = fight.verdict.is_some();
    let foot = if decided {
        let recorded = text("Recorded.").font(body(12.5, 400.0)).color(theme.faint);
        let back = pill(None, "Back to the bracket", 46.0, theme).key("next round").child(kbd_on("↵", theme));
        foot([recorded, back.on_press(leave)])
    } else if !bout.is_settled() {
        foot([stop(theme)])
    } else {
        let all = [("1", "A"), ("2", "B"), ("3", "Tie, re-roll"), ("4", "Both bad, re-roll")];
        foot([keys(&all[..if fight.again { 2 } else { 4 }], theme)])
    };
    let verdict = fight.verdict.filter(|verdict| matches!(verdict, Verdict::Left | Verdict::Right));
    let duel = Duel { ring: Ring::Cup, bout, verdict, ties: !fight.again, points: Some(points(fight.stage)) };
    let top = row().w_full().items_center().gap(14.0).pt(6.0).px(4.0);
    col()
        .gap(12.0)
        .child(top.child(scene(app, &bout.card, about, &bout.cue)).child(back))
        .children(trouble(shown, Ring::Cup, theme))
        .child(duel::view(app, &duel, width))
        .child(foot.key("foot"))
}

fn leave(app: &mut App, _: &mut Tx) {
    app.play(Play::Back);
}

/// Where a new one is drawn up.
fn wizard(app: &App, shown: &Shown, plan: &Plan, width: f32) -> El {
    let theme = &app.look.theme;
    let can = eligible(shown);
    let size = plan.size;
    let about = format!(
        "{size} models, {} matches, {} replies. Every stage asks its own character and cue.",
        size - 1,
        2 * (size - 1)
    );
    let part = |name: El, inside: El| col().w_full().gap(10.0).child(name).child(inside);
    let chips = |all: Vec<El>| row().w_full().flex_wrap().gap(6.0).children(all);

    let sizes = SIZES.iter().map(|count| {
        let count = *count;
        let chip = choice(format!("{count} models"), None, size == count, 30.0, theme).key(format!("{count} models"));
        if can.len() < count {
            return row().help(format!("Needs {count} models in the pool")).child(off(chip));
        }
        chip.on_press(move |app: &mut App, _: &mut Tx| {
            app.replan(|plan, shown, anybody| plan.draw(count, shown, anybody));
        })
    });
    let sizes = part(caps("Size", theme), chips(sizes.collect()));

    let entrants = can.iter().map(|id| {
        let on = plan.entrants.contains(id);
        let chip = choice(shown.name(id).to_owned(), None, on, 30.0, theme).key(format!("enter {id}"));
        if !on && plan.entrants.len() >= size {
            return off(chip);
        }
        let id = Arc::clone(id);
        chip.on_press(move |app: &mut App, _: &mut Tx| {
            app.replan(|plan, _, _| match plan.entrants.iter().position(|other| *other == id) {
                Some(at) => _ = plan.entrants.remove(at),
                None => plan.entrants.push(Arc::clone(&id)),
            });
        })
    });
    let again = quiet("Pick at random", theme).key("pick at random").on_press(|app: &mut App, _: &mut Tx| {
        app.replan(|plan, shown, _| plan.entrants = some_of(eligible(shown), plan.size));
    });
    let title_in = caps(&format!("Who’s in · {} of {size}", plan.entrants.len()), theme);
    let entrants = part(row().items_center().gap(10.0).child(title_in).child(again), chips(entrants.collect()));

    let stages = plan.stages.iter().enumerate().map(|(n, stage)| asks(app, shown, plan.size, n, stage, width));
    let stages = part(caps("Stages", theme), col().w_full().gap(10.0).children(stages.collect::<Vec<_>>()));

    let name = one_line(&plan.name, "tournament name", 14.0, 40.0, theme)
        .w(width.min(420.0))
        .label_static("Tournament name")
        .on_edit_opt(|app: &mut App| app.arena.cups.making.as_mut().map(|plan| &mut plan.name));
    let name = part(caps("Name", theme), name);

    let cancel =
        ghost(None, "Cancel", theme).key("cancel").on_press(|app: &mut App, _: &mut Tx| app.arena.cups.making = None);
    let draw = pill(None, "Draw the bracket", 38.0, theme).key("draw the bracket");
    let draw = match plan.blocked(shown) {
        Some(why) => row().help(why).child(off(draw)),
        None => draw.on_press(|app: &mut App, _: &mut Tx| app.found_cup()),
    };
    col()
        .gap(20.0)
        .pt(10.0)
        .child(head(text("New tournament").font(POSTER).color(theme.text).wrap(), about, theme))
        .child(sizes)
        .child(entrants)
        .child(stages)
        .child(name)
        .children(trouble(shown, Ring::Cup, theme))
        .child(row().w_full().justify_end().gap(10.0).child(cancel).child(draw))
}

/// What a stage asks, and whom.
fn asks(app: &App, shown: &Shown, size: usize, n: usize, stage: &(Option<Arc<str>>, TextEdit), width: f32) -> El {
    let theme = &app.look.theme;
    let name = text(stage_name(size, n)).font(display(16.0, 700.0)).color(theme.text).nowrap();
    let name = col().w(150.0).pt(10.0).child(name).child(figure(worth(n), 10.5, 400.0, theme.faint));
    let font = TextStyle { line_height: 18.9, ..body(13.5, 400.0) };
    let key = format!("cue of stage {n}");
    let cue = text_input(&stage.1, font)
        .key(key.clone())
        .w_full()
        .min_w(0.0)
        .min_h(2.0 * font.line_height + 20.0)
        .px(12.0)
        .py(10.0)
        .wrap_anywhere()
        .radius(12.0)
        .fill(theme.raised)
        .color(theme.soft)
        .placeholder("The cue both models answer", theme.faint)
        .caret(theme.text, theme.selection)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .label(format!("{} cue", stage_name(size, n)));
    let cue = spelled(
        cue,
        app,
        key,
        &stage.1,
        move |app| app.arena.cups.making.as_mut()?.stages.get_mut(n).map(|(_, cue)| cue),
        |_, _| {},
    );
    let ready = shown.settings.cues.iter().take(6).map(|cue| {
        const LONG: usize = 32;
        let short: String = cue.text.chars().take(LONG).collect();
        let short = if cue.text.chars().count() > LONG { format!("{short}…") } else { short };
        let words: Arc<str> = cue.text.as_str().into();
        choice(short, None, false, 26.0, theme)
            .key(format!("ask {}", cue.id))
            .role("button")
            .help(cue.text.clone())
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.replan(|plan, _, _| {
                    if let Some((_, cue)) = plan.stages.get_mut(n) {
                        crate::controls::refill(cue, &*words);
                    }
                });
            })
    });
    let ready: Vec<El> = ready.collect();
    let ready = (!ready.is_empty()).then(|| row().w_full().flex_wrap().gap(6.0).children(ready));
    let asks = col().grow(1.0).min_w(0.0).gap(8.0).child(cue).children(ready);
    let picks = people::picks(app, Some(n), stage.0.as_deref());
    let whole = if width < 640.0 {
        let first = row().w_full().items_center().gap(12.0).child(name).child(picks);
        col().gap(8.0).child(first).child(asks.w_full())
    } else {
        row().items_start().gap(12.0).child(name).child(picks).child(asks)
    };
    whole.key(format!("stage {n}")).w_full().padding(12.0).radius(16.0).fill(theme.solid)
}
