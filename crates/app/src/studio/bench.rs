//! The card that is worked on: its sections on the left, the one somebody writes in with the way to save
//! it below, and beside that what the card costs.

use std::sync::Arc;

use rune::{Cursor, Cx, Effect, El, Icon, SurfaceFit, TextStyle, Transition, Tx, Vec2, col, el, row, text};
use rune_kit::watch_scroll_viewport;
use wackchatter_engine::Cut;
use wackchatter_engine::studio::{Crafted, Saving};
use wackchatter_story::card::work::{Section, Work};

use super::{Armed, COMES, book, details, examples, greetings, roughly, side};
use crate::app::App;
use crate::cocreator::keep;
use crate::controls::{QUICK, disarms, scrolls};
use crate::icons::{self, icon};
use crate::theme::{SETTLE, Theme, body, display};

/// How wide the two at the sides are. With less than this much there is no room for the right one.
const RAIL: [f32; 2] = [252.0, 210.0];
const SIDE: f32 = 276.0;
const ALL_THREE: f32 = 1_180.0;
/// Around what is on the sheet.
const PAD: f32 = 40.0;
/// Under the sheet, with the room to either side of it.
const FOOT: f32 = 68.0;
/// The way to the Co-Creator.
pub const TO_COCREATOR: &str = "Co-Creator";
/// The portrait at the top of the sections.
const FACE: [f32; 2] = [52.0, 78.0];

fn cut() -> Cut {
    Cut::of(FACE, 15.0)
}

/// Every part of a card's picture that is seen here, in a window of the usual size.
#[cfg(any(debug_assertions, test))]
pub fn cuts() -> impl Iterator<Item = Cut> {
    [cut(), details::cut()].into_iter().chain(super::desk::cuts())
}

/// What the page of a section is called. Each begins at its top.
pub fn page(section: Section) -> &'static str {
    match section {
        Section::Identity => "sheet of identity",
        Section::Definition => "sheet of the definition",
        Section::Greetings => "sheet of greetings",
        Section::Examples => "sheet of examples",
        Section::Prompts => "sheet of prompts",
        Section::Lorebook => "sheet of the lorebook",
        Section::Metadata => "sheet of metadata",
    }
}

pub fn view(app: &App, open: &Arc<Crafted>, work: &Work, cx: &Cx<App>) -> El {
    let (_, room) = app.margin.room(cx.window_width());
    let all_three = room > ALL_THREE;
    let rail_wide = if all_three { RAIL[0] } else { RAIL[1] };
    let sheet_wide = room - rail_wide - if all_three { SIDE } else { 0.0 };
    let side = all_three.then(|| side::view(open, SIDE, &app.look.theme));
    row()
        .w_full()
        .h_full()
        .items_stretch()
        .child(rail(app, open, work, rail_wide))
        .child(sheet(app, open, work, sheet_wide, cx.window_height()))
        .children(side)
}

/// What somebody writes on.
fn sheet(app: &App, open: &Crafted, work: &Work, wide: f32, window: f32) -> El {
    let theme = &app.look.theme;
    let section = app.studio.section;
    // What is on it has this much room.
    let inner = wide - 12.0 - 2.0 * PAD;
    let title = TextStyle { tracking: -0.68, line_height: 34.0, ..display(34.0, 760.0) };
    let title = text(section.name()).font(title).color(theme.text).nowrap().mb(24.0);
    let page_of = match section {
        Section::Identity => details::identity(app, open, inner),
        Section::Definition => details::definition(app, open),
        Section::Greetings => greetings::view(app, open, work, inner),
        Section::Examples => examples::view(app, open),
        Section::Prompts => details::prompts(app, open),
        Section::Lorebook => book::view(app, work, window),
        Section::Metadata => details::metadata(app, open, work),
    };
    let comes = Effect { offset: Vec2::new(0.0, COMES), ..Effect::opacity(0.0) };
    let inside = col()
        .key("on the sheet")
        .w_full()
        .min_w(0.0)
        .gap(22.0)
        .transition(Transition { insertion: comes, ..Transition::none() })
        .transition_motion(rune::Curve::tween(0.3, SETTLE), rune::Anim::INSTANT)
        .children(page_of);
    let sheet = col()
        .w_full()
        .min_h(window - super::ABOVE - FOOT)
        .pt(26.0)
        .px(PAD)
        .pb(64.0)
        .radius(20.0)
        .fill(theme.solid)
        .border(1.0, theme.line)
        .child(title)
        .child(inside);
    let place = col().key(page(section)).w(wide).grow(1.0).min_h(0.0).px(6.0).child(sheet);
    // The last one is gone at once, or both could be read for a moment.
    let place = scrolls(place, theme).transition(Transition::none());
    let place = match section {
        Section::Greetings => watch_scroll_viewport(place, greetings::LIST),
        Section::Metadata => watch_scroll_viewport(place, details::UPDATES),
        Section::Lorebook => watch_scroll_viewport(place, crate::lorebooks::ENTRIES),
        _ => place,
    };
    col().w(wide).h_full().child(place).child(saves(app, open))
}

/// How much isn't in the library yet, and saving it there.
fn saves(app: &App, open: &Crafted) -> El {
    let theme = &app.look.theme;
    let (note, ink) = match &open.saving {
        Saving::Done => ("Everything is in your library.".to_owned(), theme.muted),
        Saving::Waits => match open.since.len() {
            0 | 1 => ("1 change to save".to_owned(), theme.muted),
            many => (format!("{many} changes to save"), theme.muted),
        },
        Saving::Failed(why) => (why.to_string(), theme.danger),
    };
    let note = text(note).font(TextStyle { line_height: 18.0, ..body(13.0, 400.0) }).color(ink);
    let button = if open.saving == Saving::Done {
        keep::saved(theme)
    } else {
        // It goes to the card as the library knows it, whatever it is about to be called.
        let label = match app.person(&open.card).map(|person| person.who.name.trim()) {
            Some(name) if !name.is_empty() => format!("Save to {name}"),
            _ => "Save".to_owned(),
        };
        keep::pill(&icons::CHECK, label, theme).on_press(|app: &mut App, _: &mut Tx| app.save_card())
    };
    row()
        .key("foot")
        .w_full()
        .h(FOOT)
        .items_center()
        .gap(12.0)
        .pl(18.0)
        .pr(6.0)
        .child(note.wrap().max_lines(2).grow(1.0).min_w(0.0))
        .child(button)
}

fn rail(app: &App, open: &Crafted, work: &Work, wide: f32) -> El {
    let theme = &app.look.theme;
    let name = work.name().trim();
    let title = TextStyle { tracking: -0.33, line_height: 28.0, ..display(22.0, 760.0) };
    let title = text(if name.is_empty() { "Untitled" } else { name }).font(title).color(theme.text).truncate();
    let folder = if open.folder.is_empty() { "Top level" } else { &open.folder };
    let folder = text(folder.to_owned()).font(body(12.0, 400.0)).color(theme.faint).truncate();
    let place = el().size(FACE[0], FACE[1]).radius(10.0);
    let picture = app.crafted_picture(open, cut());
    let face = match picture {
        Some(picture) => place.pixels_fit(&picture, SurfaceFit::Fill),
        None => place.fill(theme.raised),
    };
    let who = row()
        .w_full()
        .items_center()
        .gap(12.0)
        .pt(4.0)
        .px(4.0)
        .pb(18.0)
        .child(face)
        .child(col().grow(1.0).min_w(0.0).child(title).child(folder));
    let sections = Section::ALL.into_iter().map(|section| {
        let here = app.studio.section == section;
        let wrong = open.problems.iter().any(|problem| problem.section == section);
        let ink = if here { theme.text } else { theme.muted };
        let tokens = open.cost.of(section);
        let tokens = (tokens > 0).then(|| {
            let font = body(12.0, 400.0);
            text(roughly(tokens)).font(font).font_features([(*b"tnum", 1)]).color(theme.faint).nowrap()
        });
        let dot = wrong.then(|| el().size(7.0, 7.0).radius(3.5).fill(theme.danger).help("Something here needs fixing"));
        let bar = here.then(|| {
            el().key("here").pin(Some(-8.0), Some(11.0), None, Some(11.0)).w(3.0).radius(1.5).fill(theme.accent).inert()
        });
        let label = text(section.name()).font(body(14.5, 550.0)).color(ink).group_color(theme.text).nowrap();
        let one = row()
            .key(section.name())
            .w_full()
            .h(40.0)
            .items_center()
            .gap(6.0)
            .px(12.0)
            .radius(12.0)
            .hover_group()
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .role("tab")
            .a11y_selected(here)
            .label_static(section.name())
            .on_press(move |app: &mut App, _: &mut Tx| app.show_section(section))
            .child(label.key("name"))
            .child(el().key("between").grow(1.0))
            .children(tokens.map(|tokens| tokens.key("tokens")))
            .children(dot.map(|dot| dot.key("wrong")))
            .children(bar);
        if here { one.fill(theme.accent_soft) } else { one.hover_fill(theme.hover) }
    });
    let sections = col().w_full().gap(2.0).role("tablist").label_static("Card sections").children(sections);
    // Where the window is low, the sections scroll and what can be done with the card stays.
    let place = col().key("sections").w_full().grow(1.0).min_h(0.0).pl(20.0).pr(14.0);
    let sections = scrolls(place.child(who).child(sections), theme);
    col().key("rail").w(wide).h_full().pt(8.0).pb(18.0).child(sections).child(foot(app, open, work, theme))
}

/// What can be done with the whole card.
fn foot(app: &App, open: &Crafted, work: &Work, theme: &Theme) -> El {
    let one = |sign: &'static Icon, label: &'static str| {
        row()
            .key(label)
            .w_full()
            .h(34.0)
            .items_center()
            .gap(10.0)
            .px(10.0)
            .radius(10.0)
            .hover_group()
            .hover_fill(theme.hover)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static(label)
            .child(icon(sign, icons::SMALL, theme.muted).group_color(theme.text))
            .child(text(label).font(body(13.0, 400.0)).color(theme.muted).group_color(theme.text).nowrap())
    };
    let export = |label: &'static str, kind: &'static str| {
        let (card, name) = (open.card.to_string(), work.name().to_owned());
        one(&icons::DOWNLOAD, label)
            .label(format!("Export as {label}"))
            .grow(1.0)
            .flex_basis(0.0)
            .on_press(move |app: &mut App, tx: &mut Tx| app.export_craft(&card, &name, kind, tx))
    };
    let copied = open.card.to_string();
    let armed = app.is_armed_craft(&Armed::Card);
    let delete = if armed {
        one(&icons::TRASH, "Click again to delete").fill(theme.danger_soft).border(1.0, theme.danger)
    } else {
        one(&icons::TRASH, "Delete card")
    };
    let delete = disarms(delete.key("delete the card"), App::disarm_craft);
    let line = el().h(1.0).fill(theme.line).mx(0.0).mb(12.0);
    col()
        .w_full()
        .pl(20.0)
        .pr(14.0)
        .pt(8.0)
        .gap(2.0)
        .child(line)
        .child(
            one(&icons::SPARK, TO_COCREATOR)
                .help("Continue this card in the Co-Creator")
                .on_press(|app: &mut App, tx: &mut Tx| app.hand_to_cocreator(tx)),
        )
        .child(row().w_full().gap(2.0).child(export("PNG", "png")).child(export("JSON", "json")))
        .child(
            one(&icons::COPY, "Duplicate")
                .on_press(move |app: &mut App, _: &mut Tx| app.duplicate_card(copied.clone())),
        )
        .child(delete.on_press(|app: &mut App, _: &mut Tx| app.delete_card()))
}
