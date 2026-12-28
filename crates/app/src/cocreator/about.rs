//! What a card says about itself: its changelog, and a few words on where it is from. No model reads any of it in a
//! chat.

use std::sync::Arc;

use rune::{El, TextStyle, Tx, col, el, row, text};
use serde_json::{Value, json};
use wackchatter_engine::Work;
use wackchatter_engine::session::{DETAILS, FIELDS, Session};
use wackchatter_story::draft::Update;

use super::Armed;
use super::field::{self, Page, Part, See, Touched, bare, is_written, marks, new_tag, tool, writing};
use super::lore::fresh;
use crate::app::App;
use crate::controls::{act_again, disarms};
use crate::icons;
use crate::theme::body;

const TEXT: TextStyle = TextStyle { line_height: 23.2, ..TextStyle::new(14.5, 400.0) };

/// Whether there is anything to show of the changelog.
pub fn has_updates(session: &Session) -> bool {
    !session.draft.list("updates").is_empty()
        || Touched::of(session, "updates").is_any()
        || is_written(session, "update/")
}

impl App {
    /// Adds an update for today for somebody to write in, on top where the newest is.
    pub fn add_card_update(&mut self, tx: &mut Tx) {
        let Some(session) = self.session() else { return };
        let id = fresh();
        let mut ids: Vec<String> = session.draft.list("updates").into_iter().map(str::to_owned).collect();
        ids.insert(0, id.clone());
        let to =
            vec![("updates".into(), json!(ids)), (format!("update/{id}/label"), self.dates.borrow().stamp().into())];
        self.redraft(Work::Change { what: "A new update".into(), to });
        tx.focus_when_shown(field::key(&format!("update/{id}/text")), false);
    }

    fn drop_card_update(&mut self, id: &str) {
        let Some(session) = self.session() else { return };
        let ids: Vec<&str> = session.draft.list("updates").into_iter().filter(|other| *other != id).collect();
        let list = if ids.is_empty() { Value::Null } else { json!(ids) };
        let parts = ["label", "text"].map(|part| (format!("update/{id}/{part}"), Value::Null));
        let to = std::iter::once(("updates".into(), list)).chain(parts).collect();
        self.redraft(Work::Change { what: "An update".into(), to });
    }
}

/// The changelog, the newest on top.
pub fn updates(app: &App, session: &Arc<Session>, page: &Page) -> El {
    let theme = &app.look.theme;
    let all: Vec<Update<'_>> = session.draft.updates().collect();
    let gone = gone(session);
    let about =
        if all.is_empty() { "Nothing is left of them." } else { "For whoever has the card. No model reads them." };
    let new = bare(&icons::PLUS, "New update", theme).key("new update");
    let new = new.on_press(|app: &mut App, tx: &mut Tx| app.add_card_update(tx));
    let rows = all.iter().enumerate().map(|(n, update)| one(app, session, *update, n == 0, page.words));
    let gone = gone.iter().map(|(id, was)| left(app, session, id, was));
    let inside = col().w_full().gap(4.0).children(rows).children(gone);
    let (key, name) = ("part updates".into(), "Updates".into());
    let part = Part { key, name, about: vec![about.into()], tools: Some(row().child(new)), ..Part::default() };
    part.draw(inside, page, app.still.get(), theme)
}

fn one(app: &App, session: &Arc<Session>, update: Update<'_>, first: bool, width: f32) -> El {
    let theme = &app.look.theme;
    let id = update.id;
    let begins = format!("update/{id}/");
    let place = |part: &str| format!("{begins}{part}");
    let touched = Touched::of(session, &begins);
    let shows = session.marks.iter().any(|lit| *lit.place == *place("text") && !lit.is_new() && !lit.edits.is_empty());
    let name = TextStyle { line_height: 20.0, ..body(14.0, 600.0) };
    let name = field::words(app, session, &place("label"), "Label of the update", name, "A version, a date or a title");
    let armed = Armed::Place(format!("update/{id}").into());
    let removes = if app.cocreator.armed.as_ref() == Some(&armed) {
        act_again("Click again to delete this update", theme)
    } else {
        tool(&icons::TRASH, "Delete this update", "Delete this update", theme).size(28.0, 28.0)
    };
    let dropped = id.to_owned();
    let removes = removes.key("delete the update").on_press(move |app: &mut App, _: &mut Tx| {
        if app.cocreator.armed.as_ref() == Some(&armed) {
            app.disarm_creation();
            app.drop_card_update(&dropped);
        } else {
            app.cocreator.armed = Some(armed.clone());
        }
    });
    let head = row()
        .w_full()
        .min_h(30.0)
        .items_center()
        .gap(10.0)
        .child(el().grow(1.0).min_w(60.0).child(name.return_inserts_newline(false)))
        .child(disarms(removes, App::disarm_creation))
        .children(touched.new.then(|| new_tag(theme)))
        .children(is_written(session, &begins).then(|| writing(app.still.get(), theme)))
        .children(marks(app, &touched, &place("text"), See::of(shows, width)));
    let words = field::words(app, session, &place("text"), "What changed", TEXT, "What changed");
    let whole = col()
        .key(format!("part update/{id}"))
        .w_full()
        .gap(2.0)
        .pt(if first { 0.0 } else { 10.0 })
        .pb(8.0)
        .hover_group()
        .child(head)
        .child(words);
    if first { whole } else { whole.border_sides([1.0, 0.0, 0.0, 0.0], theme.line) }
}

/// Updates the last reply took out, by their id and what they said.
fn gone(session: &Session) -> Vec<(String, String)> {
    let Some(list) = session.marks.iter().find(|lit| &*lit.place == "updates" && !lit.edits.is_empty()) else {
        return Vec::new();
    };
    let now = session.draft.list("updates");
    let before = list.before.as_array().into_iter().flatten().filter_map(Value::as_str);
    let was = |id: &str, part: &str| {
        let place = format!("update/{id}/{part}");
        session.marks.iter().find(|lit| *lit.place == *place).and_then(|lit| lit.before.as_str().map(str::to_owned))
    };
    let says = |id: &str| was(id, "label").or_else(|| was(id, "text")).unwrap_or_else(|| "An update".into());
    before.filter(|id| !now.contains(id)).map(|id| (id.to_owned(), says(id))).collect()
}

/// What is left of one that was taken out, and the way back.
fn left(app: &App, session: &Session, id: &str, was: &str) -> El {
    let theme = &app.look.theme;
    let touched = Touched::of(session, &format!("update/{id}/"));
    let words =
        text(was.to_owned()).font(body(14.0, 600.0)).color(theme.faint).strike(0, was.len(), Some(theme.danger));
    let row = row().key(format!("part update/{id}")).w_full().min_h(46.0).items_center();
    let row = row.border_sides([1.0, 0.0, 0.0, 0.0], theme.line);
    row.child(words.truncate().grow(1.0).min_w(0.0)).children(marks(app, &touched, id, See::No))
}

/// Whether any of the details says something, or somebody means it to.
pub fn has_details(app: &App, session: &Session) -> bool {
    let state = &app.cocreator;
    DETAILS.iter().any(|place| {
        !session.draft.get(place).is_null()
            || state.opened.contains(*place)
            || state.writing.as_deref() == Some(place)
            || Touched::of(session, place).is_any()
            || is_written(session, place)
    })
}

/// Who made the card, which one of it this is, and where it came from: a line each.
pub fn details(app: &App, session: &Arc<Session>, page: &Page) -> El {
    let theme = &app.look.theme;
    let rows = DETAILS.iter().map(|place| {
        let name = FIELDS.iter().find(|(field, _)| field == place).map_or("", |(_, name)| name);
        let hint = match *place {
            "creator" => "Who made it",
            "character_version" => "1.0",
            "nickname" => "What {{char}} becomes when it is set",
            _ => "Where it came from, with commas",
        };
        let font = TextStyle { line_height: 22.0, ..body(14.5, 400.0) };
        let field = field::words(app, session, place, name, font, hint).return_inserts_newline(false);
        let touched = Touched::of(session, place);
        let name = text(name).font(body(13.0, 500.0)).color(theme.muted).nowrap();
        row()
            .key(format!("part {place}"))
            .w_full()
            .min_h(34.0)
            .items_center()
            .gap(12.0)
            .child(el().w(84.0).child(name))
            .child(el().grow(1.0).min_w(0.0).child(field))
            .children(marks(app, &touched, place, See::No))
    });
    let part = Part { key: "part details".into(), name: "Details".into(), ..Part::default() };
    part.draw(col().w_full().children(rows), page, app.still.get(), theme)
}
