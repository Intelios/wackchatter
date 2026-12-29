//! Every card there is: the one that was changed last lies on the desk, and the others under it.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rune::{Cursor, Cx, El, GrowthSpec, SurfaceFit, TextEdit, TextStyle, Tx, col, el, oklcha, row, text};
use wackchatter_engine::studio::Saving;
use wackchatter_engine::{Cut, Person, Sought};
use wackchatter_story::alphabet::Alphabetical;

use super::{COMES, Cards, ghost, pill, stands};
use crate::app::App;
use crate::controls::{QUICK, scrolls, seek};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::theme::{Theme, body, display};

/// How wide the page gets, and what is beside it at least.
const WIDEST: f32 = 1280.0;
const SIDE: f32 = 44.0;
/// The picture of the card on the desk.
const FACE: [f32; 2] = [220.0, 330.0];
/// The least a card in the grid takes, and the room between two of them.
const LEAST: f32 = 160.0;
const APART: [f32; 2] = [18.0, 24.0];
/// Pictures are cut for widths in steps of this, or dragging the window would cut all of them anew.
const STEP: f32 = 20.0;
/// Under the picture of a card: its name on one line, and when it was changed.
const UNDER: f32 = 6.0 + 19.55 + 6.0 + 18.0;

/// What somebody looks for here, and what there is of it.
#[derive(Default)]
pub struct State {
    seek: TextEdit,
    pub folder: Option<Arc<str>>,
    pub pointed: Option<Arc<str>>,
    /// Those that are listed, the one changed last in front, and a number that is another whenever they are.
    shown: Cards,
    laid: u64,
    from: Option<(Arc<[Arc<Person>]>, Waiting)>,
}

/// The cards with changes that aren't saved, and when the last of them was made.
type Waiting = Arc<[(Arc<str>, i64)]>;

/// When somebody last did something to a card, saved or not.
fn touched(person: &Person, waiting: &Waiting) -> Option<i64> {
    let waits = waiting.iter().find(|(card, _)| *card == person.card).map(|(_, at)| *at);
    waits.or(person.facts.modified)
}

impl State {
    fn is_narrowed(&self) -> bool {
        self.folder.is_some() || !self.seek.text.trim().is_empty()
    }
}

impl App {
    /// Works out which cards are listed, if there are others than before.
    pub(super) fn lay_desk(&mut self) {
        let desk = &mut self.studio.desk;
        let (people, waiting) = (&self.view.people, &self.view.studio.waiting);
        // With a card open nobody knows what waits, and nobody sees this either.
        let is_new = |from: &(Arc<_>, Waiting)| !Arc::ptr_eq(&from.0, people) || from.1 != *waiting;
        if desk.from.as_ref().is_none_or(is_new) && self.view.studio.open.is_none() {
            desk.from = Some((Arc::clone(people), Arc::clone(waiting)));
            self.narrow_desk();
        }
    }

    fn narrow_desk(&mut self) {
        let desk = &mut self.studio.desk;
        let sought = Sought::read(&desk.seek.text);
        let there = |person: &&Arc<Person>| {
            desk.folder.as_deref().is_none_or(|folder| person.facts.folder == folder) && sought.finds(person)
        };
        let mut shown: Vec<Arc<Person>> = self.view.people.iter().filter(there).cloned().collect();
        shown.sort_by_key(|person| std::cmp::Reverse(touched(person, &self.view.studio.waiting)));
        desk.shown = shown.into();
        desk.laid += 1;
    }

    fn pick_folder(&mut self, folder: Option<Arc<str>>) {
        let desk = &mut self.studio.desk;
        desk.folder = folder.filter(|folder| desk.folder.as_ref() != Some(folder));
        self.narrow_desk();
    }

    /// The page has the colours of whoever is under the pointer.
    fn point_at_card(&mut self, card: Option<&Arc<str>>) {
        if self.studio.desk.pointed.as_ref() != card {
            self.studio.desk.pointed = card.cloned();
            self.wear_colors();
        }
    }

    /// As if somebody had typed this.
    #[cfg(any(debug_assertions, test))]
    pub fn look_for_card(&mut self, words: &str) {
        self.studio.desk.seek = TextEdit::new(words);
        self.narrow_desk();
    }
}

/// The field to find a card with.
pub const SEARCH: &str = "search cards";

/// The part of a card's picture that fills a place this large.
fn cut(size: [f32; 2]) -> Cut {
    Cut::of(size, 15.0)
}

#[cfg(any(debug_assertions, test))]
pub fn cuts() -> impl Iterator<Item = Cut> {
    [160.0, 180.0, 200.0, FACE[0]].into_iter().map(|across| cut([across, across * 1.5]))
}

pub fn view(app: &App, _: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let room = app.margin.room(app.window.get()).1;
    let width = (room - 2.0 * SIDE).min(WIDEST);
    let desk = &app.studio.desk;
    let first = desk.shown.first().filter(|_| !desk.is_narrowed());
    let rest = desk.shown.len() - usize::from(first.is_some());
    let label = (first.is_some() && rest > 0).then(|| {
        let font = TextStyle { tracking: 0.96, ..body(12.0, 400.0) };
        text("EVERYTHING ELSE").font(font).color(theme.faint).mb(12.0)
    });
    let none =
        (rest == 0 && desk.is_narrowed()).then(|| text("No card matches.").font(body(15.0, 400.0)).color(theme.muted));
    let page = col()
        .w(width)
        .pt(6.0)
        .child(head(app, width))
        .child(filter(app))
        .children(first.map(|person| on_desk(app, person, width)))
        .children(label)
        .children(none)
        .child(grid(app, usize::from(first.is_some()), width));
    let page = col().key("desk").w_full().h_full().pb(48.0).items_center().child(page);
    scrolls(page, theme)
}

fn head(app: &App, width: f32) -> El {
    let theme = &app.look.theme;
    let size = if width < 720.0 { 34.0 } else { 46.0 };
    let title = TextStyle { tracking: -0.025 * size, line_height: size, ..display(size, 780.0) };
    let title = text("Your cards").font(title).color(theme.text).nowrap();
    let many = crate::island::count(app.view.people.len(), "card");
    let many = text(many).font(body(13.0, 400.0)).color(theme.faint).nowrap();
    let new = pill(Some(&icons::PLUS), "New card", None, theme)
        .key("new card")
        .hover_brightness(1.06)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("New card")
        .on_press(|app: &mut App, _: &mut Tx| app.new_craft());
    let creator = ghost(&icons::SPARK, "Start with the Co-Creator", theme)
        .key("start with the co-creator")
        .on_press(|app: &mut App, tx: &mut Tx| app.create_card(None, tx));
    let import = ghost(&icons::UPLOAD, "Import", theme)
        .key("import cards")
        .on_press(|app: &mut App, tx: &mut Tx| app.import_craft(tx));
    let acts = row().flex_wrap().gap(8.0).child(new).child(creator).child(import);
    let words = col().gap(10.0).child(title).child(many);
    row().w_full().flex_wrap().items_end().justify_between().gap(16.0).pt(18.0).pb(22.0).child(words).child(acts)
}

/// What narrows them down: words, and the folder they are in.
fn filter(app: &App) -> El {
    let theme = &app.look.theme;
    let desk = &app.studio.desk;
    let field = seek(&desk.seek, SEARCH, "Search cards", "Search cards".into(), theme)
        .on_edit(|app: &mut App| &mut app.studio.desk.seek)
        .on_input_change(|app: &mut App, _: &mut Tx| app.narrow_desk());
    let search = row()
        .w(260.0)
        .h(38.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .radius(12.0)
        .fill(theme.raised)
        .focus_within_ring(1.0, -1.0, theme.accent_line)
        .child(icon(&icons::SEARCH, icons::SMALL, theme.faint))
        .child(field);
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for person in app.view.people.iter() {
        *counts.entry(&person.facts.folder).or_default() += 1;
    }
    let known = app.view.cabinet.folders.iter().map(String::as_str).chain(counts.keys().copied());
    let folders: BTreeMap<_, &str> =
        known.filter(|folder| !folder.is_empty()).map(|folder| ((Alphabetical::of(folder), folder), folder)).collect();
    let here = desk.folder.as_deref();
    let one = |label: &str, many: usize, folder: Option<&str>| {
        let on = here == folder;
        let ink = if on { theme.text } else { theme.muted };
        let goes: Option<Arc<str>> = folder.map(Into::into);
        folder_chip(label, on, theme)
            .key(format!("folder {folder:?}"))
            .child(text(grouped(many as u64)).font(body(11.0, 400.0)).color(theme.faint).nowrap())
            .label(format!("{label}, {many}"))
            .on_press(move |app: &mut App, _: &mut Tx| app.pick_folder(goes.clone()))
            .hover_brightness(if ink == theme.text { 1.0 } else { 1.05 })
    };
    let chips = (!folders.is_empty()).then(|| {
        let top = counts.get("").map(|many| one("Top level", *many, Some("")));
        let folders =
            folders.values().map(|folder| one(folder, counts.get(folder).copied().unwrap_or(0), Some(folder)));
        let all = one("All", app.view.people.len(), None);
        row().flex_wrap().gap(4.0).shrink().child(all).children(top).children(folders.collect::<Vec<_>>())
    });
    row().w_full().flex_wrap().items_center().gap(12.0).mb(24.0).child(search).children(chips)
}

/// A folder to pick.
pub fn folder_chip(label: &str, on: bool, theme: &Theme) -> El {
    let ink = if on { theme.text } else { theme.muted };
    let chip = row()
        .h(30.0)
        .items_center()
        .gap(6.0)
        .px(12.0)
        .radius(15.0)
        .border(1.0, if on { theme.accent_line } else { theme.line })
        .hover_group()
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .checked(on)
        .child(text(label.to_owned()).font(body(12.5, 400.0)).color(ink).group_color(theme.text).nowrap());
    if on { chip.fill(theme.accent_soft) } else { chip.hover_fill(theme.hover) }
}

/// Whether somebody did something to this card that isn't saved.
fn waits(app: &App, person: &Person) -> bool {
    app.view.studio.waiting.iter().any(|(card, _)| *card == person.card)
}

fn name_of(person: &Person) -> String {
    let name = person.who.name.trim();
    if name.is_empty() { "Untitled".into() } else { name.to_owned() }
}

/// Fills a place with a card's picture, once it is there.
fn portrait(app: &App, person: &Person, place: El, size: [f32; 2]) -> El {
    match app.picture(person, cut(size)) {
        Some(picture) => place.pixels_fit(&picture, SurfaceFit::Fill),
        None => place.fill(app.look.theme.raised),
    }
}

/// The one that was changed last, as large as it deserves.
fn on_desk(app: &App, person: &Arc<Person>, width: f32) -> El {
    let theme = &app.look.theme;
    let when = person.facts.modified.and_then(|at| app.dates.borrow().edited(at)).unwrap_or_default();
    let eyebrow = if waits(app, person) {
        "ON YOUR DESK · NOT SAVED YET".to_owned()
    } else {
        format!("ON YOUR DESK · EDITED {}", when.to_uppercase())
    };
    let eyebrow = text(eyebrow).font(TextStyle { tracking: 0.72, ..body(12.0, 400.0) }).color(theme.accent).nowrap();
    let title = TextStyle { tracking: -0.8, line_height: 40.0, ..display(40.0, 760.0) };
    let title = text(name_of(person)).font(title).color(theme.text).wrap().w_full();
    let quote = (!person.hello.is_empty()).then(|| {
        let quote = text(&*person.hello).font(TextStyle { line_height: 24.8, ..body(15.5, 400.0) }).color(theme.soft);
        quote.wrap().wrap_anywhere().max_lines(4).max_w(600.0)
    });
    let small = body(12.5, 400.0);
    let tokens = app.view.studio.last.as_ref().filter(|(card, _)| *card == person.card).map(|(_, tokens)| {
        let number =
            text(grouped(*tokens as u64)).font(TextStyle { weight: 600.0, ..small }).color(theme.soft).nowrap();
        let words = text("tokens of description").font(small).color(theme.faint).nowrap();
        row().gap(4.0).child(number).child(words)
    });
    let fact = |words: &str| text(words.to_owned()).font(small).color(theme.faint).nowrap();
    let facts = row()
        .flex_wrap()
        .gap(20.0)
        .children(tokens)
        .children(person.facts.book.then(|| fact("Lorebook")))
        .children((!person.facts.folder.is_empty()).then(|| fact(&person.facts.folder)));
    let go = pill(None, "Keep working", Some(&icons::CHEVRON_RIGHT), theme).mt(4.0);
    let words = col().grow(1.0).min_w(0.0).items_start().gap(12.0);
    let words = words.child(eyebrow).child(title).children(quote).child(facts).child(go);
    let (card, pointed) = (person.card.to_string(), Arc::clone(&person.card));
    let wide = width >= 620.0;
    let art = wide.then(|| portrait(app, person, el().size(FACE[0], FACE[1]).radius(14.0), FACE));
    let comes = rune::Effect { offset: rune::Vec2::new(0.0, COMES), ..rune::Effect::opacity(0.0) };
    row()
        .key("on the desk")
        .w_full()
        .gap(30.0)
        .mb(34.0)
        .padding(22.0)
        .radius(22.0)
        .fill(theme.solid)
        .border(1.0, theme.line)
        .hover_border(theme.accent_line)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(format!("Keep working on {}", name_of(person)))
        .on_hover_change(move |app: &mut App, here, _: &mut Tx| app.point_at_card(here.then_some(&pointed)))
        .on_press(move |app: &mut App, _: &mut Tx| app.take_card(Some(card.clone())))
        .transition(rune::Transition { insertion: comes, ..rune::Transition::none() })
        .children(art)
        .child(words)
}

/// The others, however many there are. `from` is the first of them.
fn grid(app: &App, from: usize, width: f32) -> El {
    let across = ((width + APART[0]) / (LEAST + APART[0])).floor().max(1.0);
    let wide = (width - APART[0] * (across - 1.0)) / across;
    let columns = across as usize;
    let shown = Cards::clone(&app.studio.desk.shown);
    let names = Cards::clone(&shown);
    let rows = shown.len().saturating_sub(from).div_ceil(columns);
    let tall = wide * 1.5 + UNDER + APART[1];
    col()
        .key("cards")
        .w_full()
        .role("list")
        .label_static("Cards")
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows,
            tall,
            move |_: &App, n| format!("{columns} of {}", names[from + n * columns].card).into(),
            move |app: &App, n| {
                let first = from + n * columns;
                let some = &shown[first..shown.len().min(first + columns)];
                row()
                    .w_full()
                    .items_start()
                    .gap(APART[0])
                    .pb(APART[1])
                    .children(some.iter().map(|who| one(app, who, wide)))
            },
        )
        .virtual_rows_version((app.studio.desk.laid, columns, from))
}

/// One of them. What else can be done with it is only there under the pointer.
fn one(app: &App, person: &Arc<Person>, wide: f32) -> El {
    let theme = &app.look.theme;
    let across = (wide / STEP).ceil() * STEP;
    let picture = portrait(app, person, el().w_full().h_full(), [across, across * 1.5]);
    let picture = picture.group_scale(1.04).group_motion(rune::Curve::tween(0.5, crate::theme::SETTLE), QUICK);
    let thumb = el().size(wide, wide * 1.5).radius(14.0).clip_rounded(14.0).child(picture);
    let edge =
        el().pin(Some(0.0), Some(0.0), Some(0.0), None).h(wide * 1.5).radius(14.0).border(1.0, theme.line).inert();
    let name = name_of(person);
    let title = text(name.clone()).font(TextStyle { line_height: 19.55, ..display(17.0, 700.0) }).color(theme.text);
    let small = TextStyle { line_height: 18.0, ..body(12.0, 400.0) };
    let when = if waits(app, person) {
        let (words, light) = stands(&Saving::Waits, theme);
        let dot = el().size(6.0, 6.0).radius(3.0).fill(light);
        row().items_center().gap(6.0).child(dot).child(text(words).font(small).color(theme.muted).nowrap())
    } else {
        let when = person.facts.modified.and_then(|at| app.dates.borrow().edited(at)).unwrap_or_default();
        text(when).font(small).color(theme.faint).nowrap()
    };
    let card = person.card.to_string();
    let open = col()
        .key("open")
        .w_full()
        .gap(6.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label(name.clone())
        .on_press(move |app: &mut App, _: &mut Tx| app.take_card(Some(card.clone())))
        .child(thumb)
        .child(title.wrap().wrap_anywhere().w_full())
        .child(when);
    let tool = |sign, label: String, help: &'static str| {
        el().key(help)
            .size(30.0, 30.0)
            .center()
            .radius(15.0)
            .fill(oklcha(0.0, 0.0, 0.0, 0.65))
            .cursor(Cursor::Pointer)
            .label(label)
            .help(help)
            .child(icon(sign, icons::TINY, rune::Color::WHITE))
    };
    let (copied, exported, called) = (person.card.to_string(), person.card.to_string(), name.clone());
    let copy = tool(&icons::COPY, format!("Duplicate {name}"), "Duplicate")
        .on_press(move |app: &mut App, _: &mut Tx| app.duplicate_card(copied.clone()));
    let export = tool(&icons::DOWNLOAD, format!("Export {name} as PNG"), "Export PNG")
        .on_press(move |app: &mut App, tx: &mut Tx| app.export_craft(&exported, &called, "png", tx));
    let tools = row()
        .pin(None, Some(8.0), Some(8.0), None)
        .gap(4.0)
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
        .child(copy)
        .child(export);
    let pointed = Arc::clone(&person.card);
    col()
        .key(format!("card {}", person.card))
        .w(wide)
        .role("listitem")
        .hover_group()
        .on_hover_change(move |app: &mut App, here, _: &mut Tx| app.point_at_card(here.then_some(&pointed)))
        .child(open)
        .child(edge)
        .child(tools)
}
