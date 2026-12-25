//! The card's own lorebook: what goes in only when one of its words comes up.

use std::sync::Arc;

use rune::{Cursor, El, TextStyle, Tx, col, el, row, text};
use serde_json::{Value, json};
use wackchatter_engine::Work;
use wackchatter_engine::session::Session;
use wackchatter_story::draft::Entry;

use super::Armed;
use super::field::{self, See, Touched, bare, is_written, marks, new_ink, new_tag, tool, with_marks, writing};
use crate::app::App;
use crate::controls::{QUICK, act_again, disarms, hint};
use crate::icons;
use crate::theme::{Theme, body, display};

const PAD: [f32; 2] = [18.0, 14.0];
const TEXT: TextStyle = TextStyle { line_height: 23.2, ..TextStyle::new(14.5, 400.0) };

/// A name in the draft for something that has none in a file yet.
pub fn fresh() -> String {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    format!("own-{:x}", since.as_micros())
}

/// Whether there is anything to show of one.
pub fn is_there(session: &Session) -> bool {
    !session.draft.list("entries").is_empty()
        || Touched::of(session, "entries").is_any()
        || is_written(session, "entry/")
}

impl App {
    /// Adds an empty entry for somebody to write in.
    pub fn add_lore(&mut self, tx: &mut Tx) {
        let Some(session) = self.session() else { return };
        let id = fresh();
        let mut ids: Vec<String> = session.draft.list("entries").into_iter().map(str::to_owned).collect();
        ids.push(id.clone());
        self.redraft(Work::Change { what: "A new lorebook entry".into(), to: vec![("entries".into(), json!(ids))] });
        tx.focus_when_shown(field::key(&format!("entry/{id}/name")), false);
    }

    fn drop_lore(&mut self, id: &str) {
        let Some(session) = self.session() else { return };
        let ids: Vec<&str> = session.draft.list("entries").into_iter().filter(|other| *other != id).collect();
        let list = if ids.is_empty() { Value::Null } else { json!(ids) };
        let what = session.draft.entry(id).label();
        let parts = ["name", "keys", "text", "always", "off"].map(|part| (format!("entry/{id}/{part}"), Value::Null));
        self.redraft(Work::Change { what, to: std::iter::once(("entries".into(), list)).chain(parts).collect() });
    }

    fn turn_lore(&mut self, id: &str, part: &str, on: bool) {
        let what = self.session().map(|session| session.draft.entry(id).label()).unwrap_or_default();
        let to = if on { Value::Bool(true) } else { Value::Null };
        self.redraft(Work::Change { what, to: vec![(format!("entry/{id}/{part}"), to)] });
    }
}

pub fn view(app: &App, session: &Arc<Session>, width: f32) -> Option<El> {
    if !is_there(session) {
        return None;
    }
    let theme = &app.look.theme;
    let entries: Vec<Entry<'_>> = session.draft.entries().collect();
    let gone = gone(session);
    let about = match entries.len() {
        0 => "Nothing is left in it.".to_owned(),
        1 => "1 entry. It goes in only when one of its words comes up.".to_owned(),
        many => format!("{many} entries. Each goes in only when one of its words comes up."),
    };
    let title = TextStyle { line_height: 27.0, tracking: -0.4, ..display(22.0, 750.0) };
    let title = text("Lorebook").font(title).color(theme.text).nowrap();
    let about = text(about).font(body(13.0, 400.0)).color(theme.muted).wrap().shrink().min_w(0.0);
    let head = row().w_full().items_baseline().flex_wrap().gap(12.0).child(title).child(about);
    let new = bare(&icons::PLUS, "New entry", theme).key("new entry");
    let new = new.on_press(|app: &mut App, tx: &mut Tx| app.add_lore(tx));
    let all = entries.iter().map(|entry| one(app, session, entry, width));
    let gone = gone.into_iter().map(|(id, name)| left(app, session, &id, &name, width));
    let whole = col().key("part entries").w_full().gap(12.0).pt(10.0).child(head).children(all).children(gone);
    Some(whole.child(row().child(new)))
}

/// Entries the last reply took out, by their id and what they were called.
fn gone(session: &Session) -> Vec<(String, String)> {
    let Some(list) = session.marks.iter().find(|lit| &*lit.place == "entries" && !lit.edits.is_empty()) else {
        return Vec::new();
    };
    let now = session.draft.list("entries");
    let before = list.before.as_array().into_iter().flatten().filter_map(Value::as_str);
    let gone = before.filter(|id| !now.contains(id));
    let name = |id: &str| {
        let place = format!("entry/{id}/name");
        let was = session.marks.iter().find(|lit| *lit.place == *place).and_then(|lit| lit.before.as_str());
        was.or_else(|| session.base.entry(id).name.into())
            .filter(|name| !name.is_empty())
            .unwrap_or("An entry")
            .to_owned()
    };
    gone.map(|id| (id.to_owned(), name(id))).collect()
}

/// What is left of one that was taken out: its name, and the way back.
fn left(app: &App, session: &Session, id: &str, name: &str, width: f32) -> El {
    let theme = &app.look.theme;
    let touched = Touched::of(session, &format!("entry/{id}/"));
    let words =
        text(name.to_owned()).font(body(14.5, 600.0)).color(theme.faint).strike(0, name.len(), Some(theme.danger));
    let card = row().w_full().px(PAD[0]).py(PAD[1]).radius(16.0).border(1.0, theme.line).border_dash(3.0, 3.0);
    with_marks(card.child(words), marks(app, &touched, id, See::No, width), width).key(format!("part entry/{id}"))
}

fn one(app: &App, session: &Arc<Session>, entry: &Entry<'_>, width: f32) -> El {
    let theme = &app.look.theme;
    let id = entry.id;
    let begins = format!("entry/{id}/");
    let place = |part: &str| format!("{begins}{part}");
    let touched = Touched::of(session, &begins);
    let written = is_written(session, &begins);
    let shows = session.marks.iter().any(|lit| *lit.place == *place("text") && !lit.is_new() && !lit.edits.is_empty());
    let label = entry.label();

    let name = TextStyle { line_height: 20.0, ..body(14.5, 600.0) };
    let name = field::words(app, session, &place("name"), "Name of the entry", name, "What it is about");
    let name = name.return_inserts_newline(false);
    let armed = Armed::Place(format!("entry/{id}").into());
    let is_armed = app.cocreator.armed.as_ref() == Some(&armed);
    let removes = if is_armed {
        act_again("Click again to delete this entry", theme)
    } else {
        tool(&icons::TRASH, "Delete this entry", "Delete this entry", theme).size(28.0, 28.0)
    };
    let gone = id.to_owned();
    let removes = removes.key("delete the entry").on_press(move |app: &mut App, _: &mut Tx| {
        if app.cocreator.armed.as_ref() == Some(&armed) {
            app.disarm_creation();
            app.drop_lore(&gone);
        } else {
            app.cocreator.armed = Some(armed.clone());
        }
    });
    let removes = disarms(removes, App::disarm_creation);
    let turns = |part: &'static str, on: bool, words: [&'static str; 2], help: [&'static str; 2]| {
        let at = usize::from(on);
        let ink = if on { theme.soft } else { theme.faint };
        let id = id.to_owned();
        let look = row()
            .key(part)
            .h(24.0)
            .items_center()
            .px(9.0)
            .radius(12.0)
            .border(1.0, if on { theme.line_strong } else { theme.line })
            .hover_fill(theme.hover)
            .cursor(Cursor::Pointer)
            .role("switch")
            .checked(on)
            .label_static(words[at])
            .help(help[at])
            .on_press(move |app: &mut App, _: &mut Tx| app.turn_lore(&id, part, !on))
            .child(text(words[at]).font(body(12.0, 400.0)).color(ink).nowrap());
        if on { look } else { look.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK) }
    };
    let always = ["Always", "Always in"];
    let always =
        turns("always", entry.always, always, ["Have it go in with every reply", "It goes in with every reply"]);
    let off = turns("off", entry.off, ["Switch off", "Off"], ["Have it never go in", "It never goes in"]);
    let head = row()
        .w_full()
        .items_center()
        .gap(10.0)
        .child(el().grow(1.0).min_w(60.0).child(name))
        .child(always)
        .child(off)
        .child(removes)
        // At the edge, as the buttons before them are only seen under the pointer.
        .children(touched.new.then(|| new_tag(theme)))
        .children(written.then(|| writing(app.still.get(), theme)));

    let hinted = "What the model should know then.";
    let words = field::words(app, session, &place("text"), &format!("What {label} says"), TEXT, hinted);
    let (fill, line) = if touched.new {
        (theme.character.at(0.8, 0.14, 0.08), theme.accent_line)
    } else {
        (theme.raised.alpha(0.4), theme.line)
    };
    let quiet = if entry.off { 0.6 } else { 1.0 };
    let card = col()
        .w_full()
        .gap(6.0)
        .pt(PAD[1])
        .px(PAD[0])
        .pb(PAD[1] + 2.0)
        .radius(16.0)
        .fill(fill)
        .border(1.0, line)
        .hover_group()
        .child(head)
        .child(words.opacity(quiet))
        .child(keys(app, session, entry, theme).opacity(quiet));
    with_marks(card, marks(app, &touched, &place("text"), if shows { See::Under } else { See::No }, width), width)
        .key(format!("part entry/{id}"))
}

/// The words that bring it in, as one line with commas.
fn keys(app: &App, session: &Session, entry: &Entry<'_>, theme: &Theme) -> El {
    if entry.always && entry.keys.is_empty() {
        return hint("It needs no words, as it always goes in.", theme);
    }
    let place = format!("entry/{}/keys", entry.id);
    let label = text("When").font(body(12.5, 500.0)).color(theme.faint).nowrap().mt(1.0);
    let small = TextStyle { line_height: 20.0, ..body(13.0, 400.0) };
    let field =
        field::words(app, session, &place, "Words that bring it in", small, "Words that bring it in, with commas");
    let new: Vec<&str> = match session.marks.iter().find(|lit| *lit.place == *place && !lit.edits.is_empty()) {
        Some(lit) => {
            let before: Vec<&str> = lit.before.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            entry.keys.iter().copied().filter(|key| !before.contains(key)).collect()
        }
        None => Vec::new(),
    };
    let [ink, _] = new_ink(theme);
    let field = if new.is_empty() { field.color(theme.soft) } else { field.color(ink) };
    let whole = row().w_full().items_start().gap(8.0).mt(2.0).child(label);
    whole.child(el().grow(1.0).min_w(0.0).child(field))
}
