//! What every Benchmark round is drawn from: characters, cues, and the preset and persona they are asked
//! with. It is a page rather than a pane of the island, because portraits and whole cues need room.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::Arc;

use rune::{Cursor, El, GrowthSpec, SurfaceFit, TextEdit, TextStyle, Tx, col, el, oklcha, row, text, text_input};
use wackchatter_engine::arena::Arena as Shown;
use wackchatter_engine::{Cut, Person, Play};
use wackchatter_library::{ArenaSettings, Cue};
use wackchatter_story::alphabet::Alphabetical;

use super::board::{SIDE, title};
use super::{Armed, figure, many};
use crate::app::App;
use crate::choice::{Choices, opens};
use crate::controls::{QUICK, disarms, off, refill, scrolls, seek, small_switch};
use crate::icons::{self, icon};
use crate::spelling::spelled;
use crate::studio::small;
use crate::theme::{Theme, body, display, mono};

const WIDEST: f32 = 1280.0;
/// Below this the cues are under the cards.
const NARROW: f32 = 1000.0;
const APART: f32 = 32.0;
/// The least a card takes, the room between two, and how much taller than wide it is.
const LEAST: f32 = 112.0;
const GAP: f32 = 10.0;
const TALL: f32 = 4.2 / 3.0;
const PROSE: TextStyle = TextStyle { line_height: 21.0, ..body(14.0, 400.0) };

/// Somebody on the list, and whether they are in the draw.
type Listed = (Arc<Person>, bool);
type Cards = Arc<[Listed]>;

#[derive(Default)]
pub struct State {
    seek: TextEdit,
    /// A cue that isn't there yet.
    add: TextEdit,
    cues: Vec<(Arc<str>, TextEdit)>,
    /// Those that are listed and whether they are in the draw, with a number that is another whenever
    /// that changes.
    cards: Cards,
    laid: u64,
}

impl State {
    /// Takes in what the cues say.
    pub fn follow(&mut self, settings: &ArenaSettings) {
        let before = std::mem::take(&mut self.cues);
        let mut before: Vec<Option<(Arc<str>, TextEdit)>> = before.into_iter().map(Some).collect();
        let cue = |cue: &Cue| {
            let there = before.iter_mut().find(|one| one.as_ref().is_some_and(|(id, _)| **id == *cue.id));
            let (id, mut edit) =
                there.and_then(Option::take).unwrap_or_else(|| ((*cue.id).into(), TextEdit::default()));
            if edit.text != cue.text {
                refill(&mut edit, cue.text.as_str());
            }
            (id, edit)
        };
        self.cues = settings.cues.iter().map(cue).collect();
    }
}

impl App {
    /// Works out which characters are listed: whoever is in the draw first, and by name.
    pub(super) fn lay_setup(&mut self, shown: &Shown) {
        let wanted = self.arena.setup.seek.text.trim().to_lowercase();
        let all = shown.settings.cards.is_empty();
        let is_in = |person: &Person| all || shown.settings.cards.iter().any(|card| **card == *person.card);
        let found = self.view.people.iter().filter(|person| person.who.name.to_lowercase().contains(&wanted));
        let mut cards: Vec<Listed> = found.map(|one| (Arc::clone(one), is_in(one))).collect();
        cards.sort_by_cached_key(|(person, is_in)| (!is_in, Alphabetical::of(&person.who.name)));
        let setup = &mut self.arena.setup;
        let same = |(a, b): (&Listed, &Listed)| Arc::ptr_eq(&a.0, &b.0) && a.1 == b.1;
        if cards.len() != setup.cards.len() || !cards.iter().zip(setup.cards.iter()).all(same) {
            setup.cards = cards.into();
            setup.laid += 1;
        }
    }

    fn sought_card(&mut self) {
        if let Some(shown) = self.view.arena.clone() {
            self.lay_setup(&shown);
        }
    }

    fn typed_cue(&mut self, at: usize) {
        if let Some((cue, edit)) = self.arena.setup.cues.get(at) {
            self.play(Play::Say { cue: Arc::clone(cue), text: edit.text.clone() });
        }
    }

    fn add_cue(&mut self) {
        let field = &mut self.arena.setup.add;
        let text = field.text.trim().to_owned();
        if !text.is_empty() {
            // Whoever adds one often has another.
            refill(field, "");
            let [a, b] = [(); 2].map(|()| RandomState::new().build_hasher().finish());
            self.play(Play::Say { cue: format!("{a:016x}{b:016x}").into(), text });
        }
    }
}

pub fn view(app: &App, shown: &Arc<Shown>) -> El {
    let theme = &app.look.theme;
    let room = app.margin.room(app.window.get()).1;
    let width = room.min(WIDEST) - 2.0 * SIDE;
    let narrow = room <= NARROW;
    let first = if narrow { width } else { (width - APART) * 1.25 / 2.25 };
    let last = if narrow { width } else { width - APART - first };
    let used = shown.settings.cues.iter().filter(|cue| cue.on && !cue.text.trim().is_empty()).count();
    let about =
        format!("{} · {} · what every Benchmark round draws from", many(shown.cards.len(), "card"), many(used, "cue"));
    let head = col().gap(8.0).pt(8.0).child(title("Setup", theme)).child(figure(about, 12.0, 350.0, theme.muted));
    let parts = if narrow { col() } else { row().items_start() };
    let parts = parts.w_full().gap(APART).child(cards(app, shown, first)).child(cues(app, shown, used, last));
    let page = col().w(width).gap(22.0).pt(8.0).pb(48.0).child(head).child(choices(app, shown)).child(parts);
    scrolls(col().key("setup").w_full().h_full().items_center().child(page), theme)
}

/// A setting as a pill with its value.
fn option(label: &str, theme: &Theme) -> El {
    let font = TextStyle { tracking: 0.6, ..mono(10.0) };
    row()
        .h(38.0)
        .items_center()
        .gap(8.0)
        .px(14.0)
        .radius(19.0)
        .fill(theme.raised)
        .border(1.0, theme.line)
        .child(text(label.to_uppercase()).font(font).color(theme.faint).nowrap())
}

fn choices(app: &App, shown: &Shown) -> El {
    let theme = &app.look.theme;
    let value = |label: &'static str, key: &'static str, value: String| {
        let words = text(value).font(body(13.0, 600.0)).color(theme.text).truncate().max_w(220.0);
        let sign = icon(&icons::CHEVRON_DOWN, icons::TINY, theme.faint);
        let edge = if app.is_choosing(key) { theme.accent_line } else { theme.line };
        option(label, theme).border(1.0, edge).hover_border(theme.accent_line).child(words).child(sign)
    };
    let preset = shown.preset.as_deref().unwrap_or("The chat preset").to_owned();
    let preset =
        opens(value("Preset", "arena preset", preset.clone()), "arena preset", "Preset", &preset, app, |app| {
            let names = Arc::clone(&app.view.bench.names);
            let here = app.view.arena.as_ref().and_then(|shown| shown.preset.clone());
            let at = names.iter().position(|name| Some(&**name) == here.as_deref());
            let all = Arc::clone(&names);
            Choices::new(names.iter().cloned(), at, move |app, n, _| app.play(Play::Preset(all[n].clone())))
                .at_least(260.0)
        });
    let is = shown.settings.persona.as_deref();
    let personas = &app.view.desk.personas;
    let persona = personas.iter().find(|one| Some(&*one.id) == is).map_or_else(|| "None".to_owned(), |one| one.title());
    let persona =
        opens(value("Persona", "arena persona", persona.clone()), "arena persona", "Persona", &persona, app, |app| {
            let is = app.view.arena.as_ref().and_then(|shown| shown.settings.persona.clone());
            let all: Vec<_> = app.view.desk.personas.iter().map(|one| (one.id.to_string(), one.title())).collect();
            let at = all.iter().position(|(id, _)| Some(id) == is.as_ref()).map_or(0, |at| at + 1);
            let names: Vec<String> =
                ["None".to_owned()].into_iter().chain(all.iter().map(|(_, name)| name.clone())).collect();
            Choices::new(names, Some(at), move |app, n, _| {
                app.play(Play::Persona(n.checked_sub(1).map(|n| all[n].0.clone())));
            })
            .at_least(220.0)
        });
    let holds = shown.settings.holds;
    let switch = small_switch(holds, theme)
        .key("hold the writing")
        .label_static("Hold the replies until both finish")
        .on_press(move |app: &mut App, _: &mut Tx| app.play(Play::Hold(!holds)));
    let about = "How fast text arrives can give a model away, so blind replies show once both are done.";
    let hold = option("Hold the writing", theme).help(about).child(switch);

    let armed = app.is_armed_arena(&Armed::Clear);
    let clear = small(None, if armed { "Erase every round?" } else { "Erase all rounds" }, armed, theme);
    let clear = clear.key("erase all rounds").help(format!("{} recorded", many(shown.rounds, "blind round")));
    let clear = if shown.rounds == 0 {
        off(clear)
    } else {
        disarms(clear, App::disarm_arena).on_press(|app: &mut App, _: &mut Tx| {
            if app.sure_in_arena(Armed::Clear) {
                app.play(Play::Clear);
            }
        })
    };
    row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(8.0)
        .child(preset)
        .child(persona)
        .child(hold)
        .child(el().grow(1.0))
        .child(clear)
}

fn part(name: &'static str, about: String, width: f32, theme: &Theme) -> El {
    let font = TextStyle { tracking: -0.44, ..display(22.0, 700.0) };
    let name = text(name).font(font).color(theme.text).nowrap();
    let about = figure(about, 11.0, 400.0, theme.faint).truncate();
    col().w(width).gap(12.0).child(row().w_full().items_baseline().justify_between().gap(10.0).child(name).child(about))
}

fn cards(app: &App, shown: &Shown, width: f32) -> El {
    let theme = &app.look.theme;
    let setup = &app.arena.setup;
    let settings = &shown.settings;
    let everybody = app.view.people.len();
    let how = if settings.cards.is_empty() {
        "Every character is in · click to switch".to_owned()
    } else {
        format!("{} of {everybody} in · click to switch", shown.cards.len())
    };
    let find = seek(&setup.seek, "find a card for the draw", "Find a character", "Find a character".into(), theme)
        .on_edit(|app: &mut App| &mut app.arena.setup.seek)
        .on_input_change(|app: &mut App, _: &mut Tx| app.sought_card());
    let find = row()
        .w_full()
        .h(38.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .radius(12.0)
        .fill(theme.raised)
        .border(1.0, theme.line)
        .focus_within_ring(1.0, -1.0, theme.accent_line)
        .child(icon(&icons::SEARCH, icons::SMALL, theme.faint))
        .child(find);
    let gone = settings.cards.len().saturating_sub(shown.cards.len());
    let gone = (gone > 0).then(|| {
        let (is, them) = if gone == 1 { ("card in the draw is", "it") } else { ("cards in the draw are", "them") };
        let words = format!("{gone} {is} gone from the library.");
        let line = el().w_full().h(1.0).fill(theme.accent);
        let take = text(format!("Take {them} out")).font(body(12.5, 400.0)).color(theme.accent).nowrap();
        let take = col()
            .key("tidy the draw")
            .cursor(Cursor::Pointer)
            .label(format!("Take {them} out"))
            .on_press(|app: &mut App, _: &mut Tx| app.play(Play::Tidy))
            .child(take)
            .child(line);
        row().items_center().gap(10.0).child(text(words).font(body(12.5, 400.0)).color(theme.muted)).child(take)
    });
    let none = setup.cards.is_empty() && !setup.seek.text.trim().is_empty();
    let none = none.then(|| text("No character by that name.").font(body(12.5, 400.0)).color(theme.faint));
    part("Cards", how, width, theme).child(find).children(gone).children(none).child(grid(app, width))
}

/// How many cards are beside each other, and how wide one is.
fn across(width: f32) -> (usize, f32) {
    let across = ((width + GAP) / (LEAST + GAP)).floor().max(1.0);
    (across as usize, (width - GAP * (across - 1.0)) / across)
}

fn grid(app: &App, width: f32) -> El {
    let (columns, wide) = across(width);
    let setup = &app.arena.setup;
    let (shown, names) = (Cards::clone(&setup.cards), Cards::clone(&setup.cards));
    col()
        .key("cards of the draw")
        .w_full()
        .role("list")
        .label_static("Cards")
        .growth(GrowthSpec::default())
        .virtual_rows(
            shown.len().div_ceil(columns),
            wide * TALL + GAP,
            move |_: &App, n| format!("{columns} of {}", names[n * columns].0.card).into(),
            move |app: &App, n| {
                let first = n * columns;
                let some = &shown[first..shown.len().min(first + columns)];
                let some = some.iter().map(|(person, on)| card(app, person, *on, wide));
                row().w_full().gap(GAP).pb(GAP).children(some.collect::<Vec<_>>())
            },
        )
        .virtual_rows_version((setup.laid, columns))
}

/// The part of a picture that fills a card this wide. They are cut in steps, or dragging the window would
/// cut all of them again and again.
fn cut(wide: f32) -> Cut {
    const STEP: f32 = 20.0;
    let wide = (wide / STEP).ceil() * STEP;
    Cut::of([wide, wide * TALL], 15.0)
}

#[cfg(any(debug_assertions, test))]
pub fn cuts() -> impl Iterator<Item = Cut> {
    [120.0, 140.0].into_iter().map(cut)
}

fn card(app: &App, person: &Arc<Person>, on: bool, wide: f32) -> El {
    const ROUND: f32 = 16.0;
    let theme = &app.look.theme;
    let name = &person.who.name;
    let picture = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(ROUND);
    let picture = match app.picture(person, cut(wide)) {
        Some(pixels) => picture.pixels_fit(&pixels, SurfaceFit::Fill),
        None => picture.fill(theme.raised),
    };
    let black = |alpha| oklcha(0.0, 0.0, 0.0, alpha);
    let shade = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(ROUND)
        .linear_gradient(std::f32::consts::PI, [(0.0, black(0.0)), (0.45, black(0.0)), (1.0, black(0.8))]);
    let font = TextStyle { tracking: -0.3, line_height: 18.0, ..display(15.0, 750.0) };
    let words = text(name.to_uppercase()).font(font).color(theme.text).truncate();
    let words = row().pin(Some(10.0), None, Some(10.0), Some(9.0)).child(words.shrink().min_w(0.0));
    let tick = el().size(22.0, 22.0).center().radius(11.0).pin(None, Some(8.0), Some(8.0), None);
    let tick = if on {
        tick.fill(theme.accent).child(icon(&icons::CHECK, icons::TINY, theme.accent_ink))
    } else {
        tick.fill(black(0.55)).border(1.5, oklcha(1.0, 0.0, 0.0, 0.4))
    };
    let edge = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(ROUND);
    let edge = if on { edge.border(2.0, theme.accent) } else { edge.border(1.0, theme.line) };
    let id = Arc::clone(&person.card);
    let help = if on { format!("Take {name} out of the draw") } else { format!("Put {name} in the draw") };
    let inside = if on { el() } else { el().grayscale(0.7).group_opacity(0.4, 1.0).group_motion(QUICK, QUICK) };
    let inside = inside.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let inside = inside.group_scale(1.02).child(picture).child(shade).child(words).child(tick).child(edge).inert();
    el().key(format!("draw {id}"))
        .size(wide, wide * TALL)
        .radius(ROUND)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("checkbox")
        .checked(on)
        .label(name.clone())
        .help(help)
        .on_press(move |app: &mut App, _: &mut Tx| app.play(Play::Card { card: Arc::clone(&id), on: !on }))
        .child(inside)
}

fn cues(app: &App, shown: &Shown, used: usize, width: f32) -> El {
    let theme = &app.look.theme;
    let about = format!("{used} in use · {{{{char}}}} and {{{{user}}}} fill in");
    let setup = &app.arena.setup;
    let rows = setup.cues.iter().enumerate().map(|(at, (id, edit))| {
        let on = shown.settings.cues.iter().find(|cue| *cue.id == **id).is_none_or(|cue| cue.on);
        cue(app, at, id, edit, on)
    });
    let rows = rows.collect::<Vec<_>>();
    let field = text_input(&setup.add, PROSE)
        .key("new cue")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.soft)
        .placeholder("Add a cue. Macros like {{char}} work.", theme.faint)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .label_static("New cue")
        .on_submit(|app: &mut App, _: &mut Tx| app.add_cue());
    let field = spelled(field, app, "new cue", &setup.add, |app| Some(&mut app.arena.setup.add), |_, _| {});
    let add = small(None, "Add", false, theme).key("add the cue").preserve_focus_on_press(true);
    let add = if setup.add.text.trim().is_empty() {
        off(add)
    } else {
        add.on_press(|app: &mut App, _: &mut Tx| app.add_cue())
    };
    let new = row()
        .key("another cue")
        .w_full()
        .items_center()
        .gap(10.0)
        .pl(12.0)
        .pr(10.0)
        .py(10.0)
        .radius(14.0)
        .border(1.0, theme.line)
        .child(row().w(24.0).child(icon(&icons::PLUS, icons::TINY, theme.faint)))
        .child(field)
        .child(add);
    part("Cues", about, width, theme).child(col().w_full().gap(6.0).children(rows).child(new))
}

fn cue(app: &App, at: usize, id: &Arc<str>, edit: &TextEdit, on: bool) -> El {
    let theme = &app.look.theme;
    let number = row().w(24.0).pt(3.0).child(figure(format!("{:02}", at + 1), 11.0, 400.0, theme.faint));
    let key = format!("cue {id}");
    let field = text_input(edit, PROSE)
        .key(key.clone())
        .grow(1.0)
        .min_w(0.0)
        .wrap_anywhere()
        .color(theme.soft)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .label(format!("Cue {}", at + 1));
    let field = spelled(
        field,
        app,
        key,
        edit,
        move |app| app.arena.setup.cues.get_mut(at).map(|(_, edit)| edit),
        move |app, _| app.typed_cue(at),
    );
    let turn = {
        let id = Arc::clone(id);
        small_switch(on, theme)
            .key("use")
            .mt(2.5)
            .label(format!("Use cue {}", at + 1))
            .on_press(move |app: &mut App, _: &mut Tx| app.play(Play::Use { cue: Arc::clone(&id), on: !on }))
    };
    let what = Armed::Cue(Arc::clone(id));
    let armed = app.is_armed_arena(&what);
    let label = if armed { "Click again to delete" } else { "Delete this cue" };
    let sign = if armed { &icons::TRASH } else { &icons::CLOSE };
    let drop = el()
        .key("delete")
        .size(24.0, 24.0)
        .center()
        .radius(12.0)
        .hover_group()
        .hover_fill(theme.hover)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .help(label)
        .child(icon(sign, icons::TINY, if armed { theme.danger } else { theme.faint }).group_color(theme.text));
    let drop = if armed { drop.fill(theme.danger_soft) } else { drop };
    let drop = disarms(drop, App::disarm_arena).on_press(move |app: &mut App, _: &mut Tx| {
        if app.sure_in_arena(what.clone())
            && let Armed::Cue(id) = &what
        {
            app.play(Play::Drop(Arc::clone(id)));
        }
    });
    let whole = row()
        .key(format!("row of cue {id}"))
        .w_full()
        .items_start()
        .gap(10.0)
        .pl(12.0)
        .pr(10.0)
        .py(10.0)
        .radius(14.0)
        .fill(theme.solid)
        .border(1.0, theme.line)
        .child(number)
        .child(field)
        .child(turn)
        .child(drop);
    if on { whole } else { whole.opacity(0.5) }
}
