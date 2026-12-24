//! The first page: who you are, on a card, and everybody else to become.

use rune::{
    Align, Anim, AnimExt, Color, Cursor, Curve, Effect, El, Side, TextStyle, Transition, Tx, Vec2, col, el, row, text,
};
use wackchatter_engine::Somebody;
use wackchatter_story::prompt::{PersonaPlace, Role};

use super::roster::{Roster, roster};
use super::{Page, readable, version};
use crate::app::App;
use crate::choice::deep;
use crate::controls::{QUICK, heading, hint, seek, sought};
use crate::faces::tile;
use crate::icons::{self, icon};
use crate::island::count;
use crate::popup::{Popup, beside, choice, menu, no_choice};
use crate::theme::{SETTLE, Theme, body, display, mono};

pub const SEARCH: &str = "search personas";
const NEW: &str = "new persona";

/// The button that opens somebody's page.
pub fn pencil(id: &str) -> String {
    format!("edit persona {id}")
}

/// Where somebody's description goes, in a few words.
fn placed(one: &Somebody) -> String {
    match one.place {
        PersonaPlace::Prompt => "In the prompt".into(),
        PersonaPlace::NoteTop => "Above the Author’s Note".into(),
        PersonaPlace::NoteBottom => "Below the Author’s Note".into(),
        PersonaPlace::Depth(depth, role) => {
            format!("{}, {}", said(role), deep(depth.max(0).unsigned_abs()))
        }
        PersonaPlace::Nowhere => "Only through {{persona}}".into(),
    }
}

/// As whose words.
pub fn said(role: Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

pub fn view(app: &App, page: El) -> El {
    let theme = &app.look.theme;
    let (desk, search) = (&app.view.desk, &app.personas.search);
    let roster = roster(&desk.personas, app.you(), &desk.recent, &search.text);
    let looks = !search.text.trim().is_empty();

    let field =
        seek(search, SEARCH, "Search personas", format!("Search {}", count(desk.personas.len(), "persona")), theme)
            .on_edit(|app: &mut App| &mut app.personas.search);
    let open = app.popup == Some(Popup::NewPersona);
    let ink = if open { theme.text } else { theme.soft };
    let new = row()
        .key(NEW)
        .h(38.0)
        .items_center()
        .gap(6.0)
        .pr(14.0)
        .pl(11.0)
        .radius(12.0)
        .fill(if open { theme.hover } else { theme.raised })
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label_static("New persona")
        .expanded(open)
        .on_press(|app: &mut App, _: &mut Tx| {
            app.popup = (app.popup != Some(Popup::NewPersona)).then_some(Popup::NewPersona);
        })
        .child(icon(&icons::PLUS, icons::SMALL, ink).group_color(theme.text))
        .child(text("New persona").font(body(13.0, 400.0)).color(ink).group_color(theme.text).nowrap());
    let tools = row().w_full().items_center().gap(8.0).child(sought(field, theme)).child(new);

    let others = if roster.others.is_empty() {
        let none = match search.text.trim() {
            "" if desk.personas.is_empty() => "No personas yet. Make one with New persona.".into(),
            "" => "No one else yet.".into(),
            wanted => format!("No persona matches “{wanted}”."),
        };
        hint(none, theme)
    } else {
        let rows = roster.others.iter().map(|(one, versions)| other(one, *versions, theme));
        col().w_full().gap(2.0).mt(-4.0).instant_changes().children(rows)
    };
    page.child(tools)
        .child(card(&roster, theme))
        .child(heading(if looks { "Matches" } else { "Everyone else" }, None, theme))
        .child(others)
}

/// Whoever is on the card now came there a moment ago.
fn settles(part: El, later: f32) -> El {
    let insertion = Effect { offset: Vec2::new(0.0, 6.0), scale: 0.97, ..Effect::opacity(0.0) };
    let motion = Anim::new(Curve::tween(0.4, SETTLE)).delay(later);
    part.transition(Transition { insertion, ..Transition::none() }).transition_motion(motion, Anim::INSTANT)
}

/// Who you are.
fn card(roster: &Roster<'_>, theme: &Theme) -> El {
    let kicker = text("WRITING AS").font(TextStyle { tracking: 0.8, ..mono(10.0) }).color(theme.accent).nowrap();
    let named = |name: &str| {
        let font = TextStyle { tracking: -0.26, line_height: 27.3, ..display(26.0, 750.0) };
        text(name).font(font).color(theme.text).wrap_anywhere().shrink().min_w(0.0)
    };
    let said = TextStyle { line_height: 20.925, ..body(13.5, 400.0) };
    let card = row()
        .w_full()
        .items_start()
        .gap(14.0)
        .mt(4.0)
        .mb(8.0)
        .padding(16.0)
        .radius(20.0)
        .fill(theme.raised)
        .border(1.0, theme.line)
        .role("group")
        .label_static("Writing as");
    let texts = || col().grow(1.0).min_w(0.0).gap(7.0).child(kicker);
    let Some(you) = roster.you else {
        let face = el().size(92.0, 92.0).radius(24.0).center().fill(theme.hover);
        let words = "Your messages go out as “User”, with no description in the prompt. Pick someone below to write \
                     as them.";
        let face = face.child(icon(&icons::PERSONA, icons::MEDIUM, theme.faint));
        let texts = texts().child(named("No persona")).child(text(words).font(said).color(theme.soft).wrap());
        return card.child(settles(face.key("nobody's face"), 0.0)).child(settles(texts.key("nobody"), 0.04));
    };

    let label = you.label.as_deref().filter(|_| roster.versions.is_empty());
    let label = label.map(|label| text(label).font(body(13.0, 400.0)).color(theme.muted).nowrap());
    let name =
        row().w_full().flex_wrap().items_baseline().gap(8.0).pr(92.0).child(named(&you.who.name)).children(label);
    let versions = (!roster.versions.is_empty()).then(|| {
        let tabs = roster.versions.iter().map(|one| tab(one, one.id == you.id, theme));
        let of = roster.versions[0].id.clone();
        let add = el()
            .w(26.0)
            .h(26.0)
            .center()
            .radius(13.0)
            .hover_group()
            .hover_fill(theme.hover)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static("Add a variant")
            .help("Add a variant")
            .on_press(move |app: &mut App, tx: &mut Tx| app.vary_persona(&of, tx))
            .child(icon(&icons::PLUS, icons::TINY, theme.faint).group_color(theme.text));
        row().w_full().flex_wrap().gap(4.0).children(tabs).child(add)
    });
    let about = readable(you, 600);
    let about = if about.is_empty() { "No description yet.".to_owned() } else { about };
    let book = you.book.as_ref().map(|book| format!(" · Lorebook: {book}")).unwrap_or_default();
    let facts = format!("{} · {}{book}", count(you.tokens, "token"), placed(you));
    let texts = texts()
        .child(name)
        .children(versions)
        .child(text(about).font(said).color(theme.soft).max_lines(3))
        .child(text(facts).font(TextStyle { line_height: 15.0, ..mono(10.0) }).color(theme.faint).wrap());

    let small = |label: String| {
        row()
            .h(28.0)
            .items_center()
            .gap(6.0)
            .px(9.0)
            .radius(14.0)
            .hover_group()
            .hover_fill(theme.hover)
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .cursor(Cursor::Pointer)
            .help(label.clone())
            .label(label)
    };
    let id = you.id.to_string();
    let words = text("Edit").font(body(12.5, 400.0)).color(theme.muted).group_color(theme.text).nowrap();
    let edit = small(format!("Edit {}", you.title()))
        .key(pencil(&id))
        .on_press(move |app: &mut App, _: &mut Tx| app.show_personas(Page::One(id.clone())))
        .child(icon(&icons::PENCIL, icons::TINY, theme.muted).group_color(theme.text))
        .child(words);
    let nobody = small("Write as no persona".into())
        .key("write as nobody")
        .on_press(|app: &mut App, _: &mut Tx| app.play_as(None))
        .child(icon(&icons::CLOSE, icons::TINY, theme.muted).group_color(theme.text));
    let actions = row().pin(None, Some(10.0), Some(10.0), None).gap(2.0).child(edit).child(nobody);
    let face = tile(theme, &you.who, 92.0, 24.0, 40.0);
    card.child(settles(face.key(format!("face of {}", you.id)), 0.0))
        .child(settles(texts.key(format!("words of {}", you.id)), 0.04))
        .child(actions)
}

/// One of your versions.
fn tab(one: &Somebody, here: bool, theme: &Theme) -> El {
    let (name, id) = (version(one), one.id.to_string());
    let ink = if here { theme.text } else { theme.muted };
    let tab = row()
        .key(format!("version {id}"))
        .h(26.0)
        .items_center()
        .px(11.0)
        .radius(13.0)
        .border(1.0, if here { theme.accent_line } else { theme.line })
        .hover_group()
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .checked(here)
        .label(name.to_owned())
        .help(format!("Write as {}", one.title()))
        .on_press(move |app: &mut App, _: &mut Tx| {
            if !here {
                app.play_as(Some(id.clone()));
            }
        })
        .child(text(name).font(body(12.5, 400.0)).color(ink).group_color(theme.text).nowrap());
    if here { tab.fill(theme.accent_soft) } else { tab.fill(Color::TRANSPARENT).hover_fill(theme.hover) }
}

/// Somebody else.
fn other(one: &Somebody, versions: usize, theme: &Theme) -> El {
    let name = text(one.who.name.as_str()).font(body(14.0, 550.0)).color(theme.text).truncate().shrink().min_w(0.0);
    let label = one.label.as_deref();
    let label = label.map(|label| text(label).font(body(12.0, 400.0)).color(theme.muted).nowrap());
    let about = readable(one, 300);
    let about = if about.is_empty() { "No description".to_owned() } else { about };
    let about = text(about).font(body(12.5, 400.0)).color(theme.faint).truncate();
    let names = row().w_full().min_w(0.0).items_baseline().gap(7.0).child(name).children(label);
    let versions =
        (versions > 0).then(|| text(count(versions, "variant")).font(mono(10.0)).color(theme.faint).nowrap());
    let id = one.id.to_string();
    let pick = row()
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(12.0)
        .px(8.0)
        .py(7.0)
        .radius(14.0)
        .cursor(Cursor::Pointer)
        .label(one.title())
        .help(format!("Write as {}", one.title()))
        .on_press(move |app: &mut App, _: &mut Tx| app.play_as(Some(id.clone())))
        .child(tile(theme, &one.who, 38.0, 19.0, 16.0))
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(names).child(about))
        .children(versions);
    let id = one.id.to_string();
    let edit = el()
        .key(pencil(&id))
        .w(30.0)
        .h(30.0)
        .mr(6.0)
        .center()
        .radius(9.0)
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(format!("Edit {}", one.title()))
        .help(format!("Edit {}", one.title()))
        .on_press(move |app: &mut App, _: &mut Tx| app.show_personas(Page::One(id.clone())))
        .child(icon(&icons::PENCIL, icons::SMALL, theme.faint));
    row()
        .key(format!("persona row {}", one.id))
        .w_full()
        .items_center()
        .radius(14.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .child(pick)
        .child(edit)
}

/// The two ways to make one, over everything.
pub fn over(app: &App) -> Option<El> {
    if app.popup != Some(Popup::NewPersona) {
        return None;
    }
    let theme = &app.look.theme;
    let blank =
        choice(&icons::PERSONA, "Blank", "A name, a picture and a description you write", theme, App::new_persona);
    let why = if app.view.people.is_empty() {
        Some("No characters in your library yet.")
    } else if app.view.desk.model.is_none() {
        Some("Pick a chat model in the island first.")
    } else {
        None
    };
    let from = match why {
        Some(why) => no_choice(&icons::SPARKLES, "From a character", why, theme),
        None => {
            let about = "Pick a card and the chat model drafts a persona from it";
            choice(&icons::SPARKLES, "From a character", about, theme, |app, tx| app.begin_draft(tx))
        }
    };
    let menu = menu(theme, [blank, from]).w(290.0).key("new persona menu");
    Some(beside(menu, NEW, Side::Bottom, Align::End, 4.0))
}
