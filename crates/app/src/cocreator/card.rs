//! The card as it stands, to be read and written in like a page.

use std::sync::Arc;

use rune::{Color, Cursor, El, SurfaceFit, TextStyle, Tx, col, el, oklcha, row, text};
use serde_json::{Value, json};
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{DETAILS, FIELDS, Session};
use wackchatter_engine::{Cut, Work};
use wackchatter_library::PICTURES;

use super::field::{self, PAD, Page, Part, See, Touched, bare, is_written, marks, marks_of, part, tool};
use super::{Armed, Front, about, lore};
use crate::app::App;
use crate::controls::{QUICK, disarms, scrolls};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::theme::{Theme, body, display};

/// The portrait.
const FACE: [f32; 2] = [128.0, 151.0];
/// Its name, unless that is long.
const NAME: TextStyle = TextStyle { tracking: -0.92, ..display(46.0, 800.0) };
const LONGER: TextStyle = TextStyle { tracking: -0.6, ..display(30.0, 800.0) };

/// What its page is called.
pub const PAGE: &str = "the card";

/// The part of a picture that is seen here.
fn cut() -> Cut {
    crate::reader::cut(FACE)
}

#[cfg(any(debug_assertions, test))]
pub fn cuts() -> [Cut; 2] {
    [cut(), super::start::cut()]
}

impl App {
    /// Goes to a place on the card, and lights it.
    pub(super) fn show_place(&mut self, place: &str, tx: &mut Tx) {
        if self.session().is_some_and(|session| session.kind == Kind::Preset) {
            return self.show_block(place);
        }
        let first = place.split('/').next().unwrap_or_default();
        let part = match first {
            "greeting" => {
                let id = place.split('/').nth(1).unwrap_or_default();
                self.cocreator.greeting = Some(id.into());
                "greetings".to_owned()
            }
            "greetings" | "first_mes" => {
                self.cocreator.greeting = None;
                "greetings".to_owned()
            }
            "entry" | "update" => place.splitn(3, '/').take(2).collect::<Vec<_>>().join("/"),
            _ => place.to_owned(),
        };
        self.cocreator.front = Front::Draft;
        tx.scroll_center_unless_visible_in(PAGE, format!("part {part}"));
    }

    fn move_greeting(&mut self, id: &str, by: isize) {
        let Some(session) = self.session() else { return };
        let mut list: Vec<String> = session.draft.list("greetings").into_iter().map(str::to_owned).collect();
        let Some(at) = list.iter().position(|other| other == id) else { return };
        let Some(to) = at.checked_add_signed(by).filter(|to| *to < list.len()) else { return };
        list.swap(at, to);
        self.redraft(Work::Change {
            what: "Order of the greetings".into(),
            to: vec![("greetings".into(), json!(list))],
        });
    }

    /// Adds an empty greeting for somebody to write in.
    fn add_greeting(&mut self, tx: &mut Tx) {
        let Some(session) = self.session() else { return };
        let mut list: Vec<String> = session.draft.list("greetings").into_iter().map(str::to_owned).collect();
        let id = lore::fresh();
        list.push(id.clone());
        self.cocreator.greeting = Some(id.as_str().into());
        self.redraft(Work::Change { what: "A new greeting".into(), to: vec![("greetings".into(), json!(list))] });
        tx.focus_when_shown(field::key(&format!("greeting/{id}")), false);
    }

    fn drop_greeting(&mut self, id: &str) {
        let Some(session) = self.session() else { return };
        let list: Vec<&str> = session.draft.list("greetings").into_iter().filter(|other| *other != id).collect();
        let list = if list.is_empty() { Value::Null } else { json!(list) };
        let to = vec![("greetings".into(), list), (format!("greeting/{id}"), Value::Null)];
        self.cocreator.greeting = None;
        self.redraft(Work::Change { what: "A greeting".into(), to });
    }

    fn change_tags(&mut self, tags: &[&str]) {
        let tags = if tags.is_empty() { Value::Null } else { json!(tags) };
        self.redraft(Work::Change { what: "Tags".into(), to: vec![("tags".into(), tags)] });
    }

    fn add_tag(&mut self) {
        let typed = std::mem::take(&mut self.cocreator.tag.text);
        crate::controls::refill(&mut self.cocreator.tag, "");
        self.add_tags(&typed);
    }

    /// Adds those that aren't there yet. There are commas between them.
    pub(super) fn add_tags(&mut self, typed: &str) {
        let Some(session) = self.session().cloned() else { return };
        let mut tags = session.draft.list("tags");
        let new = typed.split(',').map(str::trim).filter(|tag| !tag.is_empty());
        let before = tags.len();
        for tag in new {
            if !tags.iter().any(|other| other.eq_ignore_ascii_case(tag)) {
                tags.push(tag);
            }
        }
        if tags.len() > before {
            self.change_tags(&tags);
        }
    }
}

pub fn view(app: &App, session: &Arc<Session>, width: f32) -> El {
    let theme = &app.look.theme;
    let page = &Page::of(session, width, theme);
    let mut parts = vec![head(app, session)];
    let draft = &session.draft;
    let state = &app.cocreator;
    // It is there while it says something, or did until a moment ago, or somebody means to write there.
    let there = |place: &str| {
        !draft.get(place).is_null()
            || state.opened.contains(place)
            || state.writing.as_deref() == Some(place)
            || Touched::of(session, place).is_any()
            || is_written(session, place)
    };
    let mut blank = Vec::new();
    for (place, name) in FIELDS.iter().filter(|(place, _)| *place != "name") {
        match *place {
            "first_mes" => {
                if there("first_mes") || there("greetings") || !draft.list("greetings").is_empty() {
                    parts.push(greetings(app, session, page));
                } else {
                    blank.push((*place, *name));
                }
            }
            "greetings" => {}
            "updates" => {
                if about::has_updates(session) {
                    parts.push(about::updates(app, session, page));
                } else {
                    blank.push((*place, *name));
                }
            }
            "creator" => {
                if about::has_details(app, session) {
                    parts.push(about::details(app, session, page));
                } else {
                    blank.push(("creator", "Details"));
                }
            }
            place if DETAILS.contains(&place) => {}
            "tags" => {
                if there("tags") {
                    parts.push(tags(app, session, page));
                } else {
                    blank.push((*place, *name));
                }
            }
            _ if there(place) => {
                parts.push(part(app, session, (place, name), hint(place), (None, None), page));
            }
            _ => blank.push((*place, *name)),
        }
        // The lorebook stands behind what says who this is, before what is only for few.
        if *place == "mes_example" {
            parts.extend(lore::view(app, session, page));
        }
    }
    let lore = lore::is_there(session);
    parts.extend((!blank.is_empty() || !lore).then(|| blanks(&blank, !lore, page, theme)));
    let whole = col().w_full().children(parts);
    let panel = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(22.0)
        .clip_rounded(22.0)
        .fill(page.ground(false, theme))
        .border(1.0, page.own.at(0.8, 0.1, 0.18));
    let clashes = super::keep::clashes(app, session, width);
    panel.child(scrolls(col().key(PAGE).w_full().h_full().child(clashes.unwrap_or(whole)), theme))
}

fn hint(place: &str) -> &'static str {
    match place {
        "description" => "Who they are, and what anybody would notice first.",
        "personality" => "A few words on how they are.",
        "scenario" => "Where this begins, and why {{user}} is there.",
        "mes_example" => "<START>\n{{user}}: What they say.\n{{char}}: How they answer.",
        "creator_notes" => "For whoever downloads the card. No model reads it.",
        _ => "Nothing is written here yet.",
    }
}

/// Their portrait, their name, and what the card comes to.
fn head(app: &App, session: &Arc<Session>) -> El {
    let theme = &app.look.theme;
    let place = "name";
    let touched = Touched::of(session, place);
    let name = session.draft.text(place);
    let font = if name.chars().count() > 22 { LONGER } else { NAME };
    let font = TextStyle { line_height: font.size * 1.08, ..font };
    let shows = session.marks.iter().any(|lit| *lit.place == *place && !lit.is_new());
    let words = field::words(app, session, place, "Name", font, "Name").return_inserts_newline(false);
    let who = col().grow(1.0).min_w(0.0).pb(2.0).gap(9.0).child(words).child(comes_to(session, theme));
    let see = if shows { See::Sign } else { See::No };
    let top = row().w_full().items_end().gap(22.0).px(PAD[0]).py(PAD[0]).child(portrait(app, session)).child(who);
    top.children(marks(app, &touched, place, see)).key("part name")
}

/// Where the card is from, and how much of it goes with every message.
fn comes_to(session: &Session, theme: &Theme) -> El {
    let font = TextStyle { line_height: 18.2, ..body(13.0, 400.0) };
    let from = match (&session.file, session.gone) {
        (Some(_), _) => "From your library",
        (None, true) => "Its card isn’t in your library any more",
        (None, false) => "A new card",
    };
    let (now, before) = session.always;
    let tokens = format!("{} {} always sent", grouped(now as u64), if now == 1 { "token" } else { "tokens" });
    let quiet = |words: String| text(words).font(font).color(theme.muted).nowrap();
    let line = row().w_full().flex_wrap().gap(4.0).child(quiet(format!("{from} ·")));
    if now == before || before == 0 {
        return line.child(quiet(tokens));
    }
    let by = now.abs_diff(before);
    let told = format!("{} {} than before", grouped(by as u64), if now < before { "fewer" } else { "more" });
    let bold = text(tokens).font(TextStyle { weight: 600.0, ..font }).color(theme.accent).nowrap();
    // The comma goes with what it stands behind when the line is too long for one.
    line.child(row().child(bold).child(quiet(",".into()))).child(quiet(told))
}

/// Their picture, which can be another one.
fn portrait(app: &App, session: &Arc<Session>) -> El {
    let theme = &app.look.theme;
    let face = session.face.as_deref();
    let picture = face.and_then(|face| app.pictures.as_ref()?.get(&face.path, face.changed, cut()));
    let place = el().size(FACE[0], FACE[1]).radius(14.0);
    let place = match (&picture, face) {
        (Some(picture), _) => place.pixels_fit(picture, SurfaceFit::Fill),
        (None, Some(_)) => place.fill(theme.raised),
        (None, None) => {
            let words = text("Drop a portrait").font(body(12.0, 400.0)).color(theme.muted).nowrap();
            let sign = icon(&icons::UPLOAD, icons::SMALL, theme.muted);
            place
                .fill(theme.raised)
                .border(1.0, theme.line)
                .child(col().w_full().h_full().center().gap(8.0).child(sign).child(words))
        }
    };
    let about = if face.is_some() { "Replace the portrait" } else { "Drop a picture here, or click to choose one" };
    let shade = face.is_some().then(|| {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .radius(14.0)
            .fill(oklcha(0.1, 0.01, theme.character.hue, 0.6))
            .group_opacity(0.0, 1.0)
            .group_motion(QUICK, QUICK)
            .child(text("Replace").font(body(12.5, 500.0)).color(theme.text).nowrap())
    });
    let place = place
        .key("portrait")
        .cursor(Cursor::Pointer)
        .label_static(about)
        .help(about)
        .on_press(|app: &mut App, tx: &mut Tx| app.pick_portrait(tx))
        .accepts_extensions(&PICTURES)
        .on_drop_files(|app: &mut App, files, _: &mut Tx| app.give_portrait(files.first().cloned()))
        .children(shade);
    // One that the card has in the library is there as long as the card is.
    let armed = app.cocreator.armed == Some(Armed::Face);
    let removes = session.own_face.then(|| {
        let help = if armed { "Click again to remove it" } else { "Remove this portrait" };
        let button = el()
            .key("remove the portrait")
            .pin(None, Some(6.0), Some(6.0), None)
            .size(26.0, 26.0)
            .center()
            .radius(13.0)
            .fill(if armed { theme.danger_soft } else { oklcha(0.1, 0.01, theme.character.hue, 0.7) })
            .border(1.0, if armed { theme.danger_line } else { Color::TRANSPARENT })
            .cursor(Cursor::Pointer)
            .label_static(help)
            .help(help)
            .on_press(|app: &mut App, _: &mut Tx| {
                if app.cocreator.armed == Some(Armed::Face) {
                    app.give_portrait(None);
                } else {
                    app.cocreator.armed = Some(Armed::Face);
                }
            })
            .child(icon(&icons::CLOSE, icons::TINY, if armed { theme.danger } else { theme.text }));
        let button = disarms(button, App::disarm_creation);
        if armed { button } else { button.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK) }
    });
    el().hover_group().child(place).children(removes)
}

/// The greeting that is on the page, unless it is the first message.
pub(super) fn open_greeting<'a>(app: &'a App, session: &'a Session) -> Option<&'a str> {
    // Whatever is written right now is what somebody wants to see.
    let live = session.live.as_ref().and_then(|live| live.writing.as_ref()?.place.as_deref());
    let live = live.and_then(|place| match place {
        "first_mes" => Some(None),
        place => place.strip_prefix("greeting/").map(Some),
    });
    live.unwrap_or(app.cocreator.greeting.as_deref()).filter(|id| session.draft.list("greetings").contains(id))
}

/// What a tag is called.
pub(super) fn tag_key(tag: &str) -> String {
    format!("tag {tag}")
}

/// How a chat can begin. There is one of them on the page at a time.
fn greetings(app: &App, session: &Arc<Session>, page: &Page) -> El {
    let theme = &app.look.theme;
    let ids = session.draft.list("greetings");
    let shown = open_greeting(app, session);
    let place = shown.map_or_else(|| "first_mes".to_owned(), |id| format!("greeting/{id}"));
    if ids.is_empty() {
        let more = bare(&icons::PLUS, "Another greeting", theme).key("another greeting");
        let more = more.on_press(|app: &mut App, tx: &mut Tx| app.add_greeting(tx));
        let (what, more) = (("first_mes", "First message"), (None, Some(row().child(more))));
        let first = part(app, session, what, "What they do first.", more, page);
        return col().key("part greetings").w_full().child(first);
    }
    let tab = |id: Option<&str>, words: String| {
        let here = id == shown;
        let place = id.map_or_else(|| "first_mes".to_owned(), |id| format!("greeting/{id}"));
        let touched = Touched::of(session, &place);
        let ink = if here { theme.text } else { theme.muted };
        let dot = el().size(5.0, 5.0).radius(2.5).fill(theme.accent);
        let id: Option<Arc<str>> = id.map(Into::into);
        row()
            .key(format!("tab {place}"))
            .h(26.0)
            .items_center()
            .gap(6.0)
            .px(10.0)
            .radius(13.0)
            .fill(if here { page.own.at(0.38, 0.09, 1.0) } else { Color::TRANSPARENT })
            .hover_fill(if here { page.own.at(0.38, 0.09, 1.0) } else { theme.hover })
            .cursor(Cursor::Pointer)
            .role("tab")
            .a11y_selected(here)
            .label(if id.is_none() { "First message".to_owned() } else { format!("Greeting {words}") })
            .on_press(move |app: &mut App, _: &mut Tx| app.cocreator.greeting.clone_from(&id))
            .child(text(words).font(body(12.5, 500.0)).color(ink).nowrap())
            .children((!touched.edits.is_empty()).then_some(dot))
    };
    // They are counted as everybody counts them, a Co-Creator too: what a chat usually begins with is the first.
    let first = tab(None, "1".into());
    let others = ids.iter().enumerate().map(|(n, id)| tab(Some(id), (n + 2).to_string()));
    let tabs = row().flex_wrap().role("tablist").label_static("Greetings").child(first).children(others);
    let add = tool(&icons::PLUS, "Another greeting", "Another greeting", theme).key("another greeting");
    let add = add.size(28.0, 28.0).group_opacity(1.0, 1.0).on_press(|app: &mut App, tx: &mut Tx| app.add_greeting(tx));
    let moves = shown.map(|id| {
        let at = ids.iter().position(|other| *other == id).unwrap_or_default();
        let step = |sign, label: &'static str, by: isize, can: bool| {
            let id = id.to_owned();
            let button = tool(sign, label, label, theme).key(label).size(28.0, 28.0).group_opacity(1.0, 1.0);
            let press = move |app: &mut App, _: &mut Tx| app.move_greeting(&id, by);
            if can { button.on_press(press) } else { button.disabled(true).opacity(0.35).cursor(Cursor::Default) }
        };
        let armed = Armed::Place(format!("greeting/{id}").into());
        let is_armed = app.cocreator.armed.as_ref() == Some(&armed);
        let gone = id.to_owned();
        let removes = if is_armed {
            crate::controls::act_again("Click again to delete this greeting", theme)
        } else {
            tool(&icons::TRASH, "Delete this greeting", "Delete this greeting", theme).size(28.0, 28.0)
        };
        let removes = removes.key("delete the greeting").group_opacity(1.0, 1.0);
        let removes = removes.on_press(move |app: &mut App, _: &mut Tx| {
            if app.cocreator.armed.as_ref() == Some(&armed) {
                app.disarm_creation();
                app.drop_greeting(&gone);
            } else {
                app.cocreator.armed = Some(armed.clone());
            }
        });
        row()
            .items_center()
            .child(step(&icons::CHEVRON_LEFT, "Move it earlier", -1, at > 0))
            .child(step(&icons::CHEVRON_RIGHT, "Move it later", 1, at + 1 < ids.len()))
            .child(disarms(removes, App::disarm_creation))
    });
    let at = shown.map(|id| ids.iter().position(|other| *other == id).unwrap_or_default() + 2);
    let name = at.map_or_else(|| "First message".to_owned(), |at| format!("Greeting {at}"));
    let of = at.is_none().then(|| format!("Greeting 1 of {}", ids.len() + 1));
    let tools = if page.margin {
        // Its signs stand under the names, and not the ground around them.
        let moves = moves.map(|moves| moves.ml(-6.0));
        col().w_full().gap(2.0).child(tabs.items_center().child(add)).children(moves)
    } else {
        row().w_full().items_center().gap(6.0).child(tabs).child(add).children(moves)
    };
    let text = part(app, session, (&place, &name), "What they do first.", (of, Some(tools)), page);
    col().key("part greetings").w_full().child(text)
}

/// The words somebody finds it by.
fn tags(app: &App, session: &Arc<Session>, page: &Page) -> El {
    let theme = &app.look.theme;
    let place = "tags";
    let touched = Touched::of(session, place);
    let now = session.draft.list(place);
    let lit = session.marks.iter().find(|lit| *lit.place == *place && !lit.edits.is_empty());
    let before: Option<Vec<&str>> =
        lit.map(|lit| lit.before.as_array().into_iter().flatten().filter_map(Value::as_str).collect());
    let chip = |words: &str, new: bool| {
        let [ink, behind] = field::new_ink(theme);
        let (ink, fill) = if new { (ink, behind) } else { (page.ink(), page.own.at(0.29, 0.05, 1.0)) };
        let words = text(words).font(body(13.0, 400.0)).color(ink).nowrap();
        row().h(26.0).items_center().gap(4.0).pl(11.0).radius(13.0).fill(fill).child(words)
    };
    let chips = now.iter().map(|tag| {
        let new = !touched.new && before.as_ref().is_some_and(|before| !before.contains(tag));
        let rest: Vec<String> = now.iter().filter(|other| *other != tag).map(|&tag| tag.to_owned()).collect();
        let removes = el()
            .size(20.0, 20.0)
            .center()
            .radius(10.0)
            .mr(3.0)
            .hover_group()
            .hover_fill(theme.hover)
            .cursor(Cursor::Pointer)
            .label(format!("Remove {tag}"))
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.change_tags(&rest.iter().map(String::as_str).collect::<Vec<_>>());
            })
            .child(icon(&icons::CLOSE, 10.0, theme.faint).group_color(theme.text));
        chip(tag, new).key(tag_key(tag)).child(removes)
    });
    let gone = before.iter().flatten().filter(|tag| !now.contains(tag)).map(|tag| {
        let words = text(*tag).font(body(13.0, 400.0)).color(theme.faint).nowrap();
        let words = words.strike(0, tag.len(), Some(theme.danger));
        row().key(format!("gone {tag}")).h(26.0).items_center().px(11.0).child(words)
    });
    let add = rune::text_input(&app.cocreator.tag, TextStyle { line_height: 20.0, ..body(13.0, 400.0) })
        .key("add a tag")
        .single_line()
        .w(110.0)
        .h(26.0)
        .px(6.0)
        .py(3.0)
        .color(theme.text)
        .placeholder("Add a tag", theme.faint)
        .caret(theme.accent, theme.selection)
        .no_focus_ring()
        .label_static("Add a tag")
        .on_edit(|app: &mut App| &mut app.cocreator.tag)
        .on_submit(|app: &mut App, _: &mut Tx| app.add_tag())
        .on_focus_change(|app: &mut App, here: bool, _: &mut Tx| {
            if !here && !app.cocreator.tag.text.trim().is_empty() {
                app.add_tag();
            }
        });
    let all = row().w_full().flex_wrap().gap(6.0).children(chips.collect::<Vec<_>>()).children(gone).child(add);
    let part = Part {
        key: "part tags".into(),
        name: "Tags".into(),
        new: touched.new,
        written: is_written(session, place),
        marks: marks_of(app, &touched, place, See::No),
        ..Part::default()
    };
    part.draw(all, page, app.still.get(), theme)
}

/// What isn't on the card yet. Pressing one asks how it should get there.
fn blanks(blank: &[(&'static str, &'static str)], lore: bool, page: &Page, theme: &Theme) -> El {
    let chip = |place: &'static str, name: &'static str| {
        row()
            .key(blank_key(place))
            .h(28.0)
            .items_center()
            .gap(6.0)
            .pl(9.0)
            .pr(12.0)
            .radius(14.0)
            .border(1.0, theme.line)
            .hover_group()
            .hover_fill(theme.hover)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label(format!("{name}, not written yet"))
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.popup = Some(crate::popup::Popup::Blank(place));
            })
            .child(icon(&icons::PLUS, icons::TINY, theme.faint).group_color(theme.text))
            .child(text(name).font(body(12.5, 400.0)).color(theme.muted).group_color(theme.text).nowrap())
    };
    let chips = blank.iter().map(|(place, name)| chip(place, name));
    let lore = lore.then(|| chip("entries", "Lorebook"));
    let chips = row().w_full().flex_wrap().gap(6.0).children(chips).children(lore);
    let all = page.aside("Not written yet", chips, theme).key("not written yet");
    all.px(PAD[0]).py(PAD[1]).border_sides([1.0, 0.0, 0.0, 0.0], page.line())
}

/// What a chip for something that isn't written is called.
pub fn blank_key(place: &str) -> String {
    format!("blank {place}")
}
