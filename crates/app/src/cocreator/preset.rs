//! A session about a preset: its blocks in their order, the one that is open, and whatever else isn't
//! as it is in the library.

use std::sync::Arc;

use rune::{Anim, Cursor, El, TextStyle, Tx, col, el, rich, row, text};
use serde_json::Value;
use wackchatter_engine::Work;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{Session, called};
use wackchatter_story::draft::{Changes, Draft, Part, Prompt, Setting};
use wackchatter_story::js;
use wackchatter_story::marks::Bit;

use super::field::{self, See, Touched, bare, is_written, new_ink, writing};
use super::{Front, Ground};
use crate::app::App;
use crate::controls::{few, scrolls, small_switch};
use crate::icons;
use crate::inspect::grouped;
use crate::preset::source;
use crate::theme::{Theme, body, display};

/// The list of blocks, and what it is where there is less room.
const LIST: [f32; 2] = [206.0, 164.0];
const ROW: f32 = 34.0;
/// Beside what is in the open block.
const PAD: f32 = 24.0;
const TITLE: TextStyle = TextStyle { tracking: -0.5, line_height: 28.0, ..display(24.0, 750.0) };
const PROSE: TextStyle = TextStyle { line_height: 24.0, ..TextStyle::new(15.0, 400.0) };
/// The most of the panel that changed settings take before they scroll.
const SHARE: f32 = 0.4;

/// What scrolls: the open block, and the list of them.
const PAGE: &str = "open block";
pub(super) const BLOCKS: &str = "blocks";

/// A block in the list.
pub(super) fn row_of(block: &str) -> String {
    format!("block {block}")
}

/// All that an open block says.
fn said(block: &str) -> String {
    format!("block page {block}")
}

/// The block a place belongs to.
pub fn block(place: &str) -> Option<&str> {
    place.strip_prefix("prompt/")?.split('/').next()
}

/// What puts part of a preset back as it is in the library.
fn putting_back(session: &Session, what: &str, part: &Part) -> Work {
    let mut then = Draft::clone(&session.draft);
    then.put_back(&session.base, part);
    let to = session.draft.differences(&then).into_iter().map(|change| (change.place, change.after));
    Work::Change { what: what.to_owned(), to: to.collect() }
}

impl App {
    /// Opens a block, or shows a setting that was changed.
    pub(super) fn show_block(&mut self, place: &str) {
        if let Some(id) = block(place) {
            (self.cocreator.block, self.cocreator.brings) = (Some(id.into()), true);
        }
        self.cocreator.front = Front::Draft;
    }

    /// Notes that another block is open, which is to be seen where it was changed.
    pub(super) fn come_to_change(&mut self, session: &Session) {
        let now = open(self, session).filter(|_| session.kind == Kind::Preset).map(|open| open.id.to_owned());
        if self.cocreator.shown != now {
            (self.cocreator.shown, self.cocreator.brings) = (now, true);
        }
    }

    /// Brings what was changed in the open block into view, and the block in the list.
    pub fn follow_change(&mut self, tx: &mut Tx) -> bool {
        if !std::mem::take(&mut self.cocreator.brings) {
            return false;
        }
        if let Some(id) = &self.cocreator.shown {
            tx.scroll_center_highlight_unless_visible_in(PAGE, said(id), field::CHANGE);
            tx.scroll_center_unless_visible_in(BLOCKS, row_of(id));
        }
        true
    }

    /// Opens the block a model has begun to write in, once: whoever looks elsewhere meanwhile stays there.
    pub(super) fn follow_pen(&mut self, session: &Session) {
        let place = session.live.as_ref().and_then(|live| live.writing.as_ref()?.place.as_deref());
        let Some(id) = place.and_then(block) else { return };
        if self.cocreator.pen.as_deref() != Some(id) {
            (self.cocreator.pen, self.cocreator.block) = (Some(id.into()), Some(id.into()));
            self.cocreator.brings = true;
        }
    }
}

/// The block that is open: the one somebody picked, or the first there is something to see in.
pub(super) fn open<'a>(app: &App, session: &'a Session) -> Option<Prompt<'a>> {
    let draft = &session.draft;
    let picked = app.cocreator.block.as_ref().and_then(|id| draft.prompts().find(|prompt| *prompt.id == **id));
    let lit = || session.marks.iter().filter_map(|lit| block(&lit.place)).find_map(|id| draft.prompt(id));
    picked.or_else(lit).or_else(|| draft.prompts().find(|prompt| !prompt.content.is_empty()))
}

/// The preset, under its heading or under the switch between it and the bench.
pub fn view(app: &App, session: &Arc<Session>, ground: Ground) -> El {
    let theme = &app.look.theme;
    let changes = session.draft.since(&session.base);
    let clashes = super::keep::clashes(app, session, ground.card - 2.0 * PAD);
    let panel = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_stretch()
        .radius(22.0)
        .clip_rounded(22.0)
        .fill(theme.character.at(0.19, 0.018, 0.82))
        .border(1.0, theme.character.at(0.8, 0.14, 0.16));
    let panel = match clashes {
        Some(clashes) => panel.child(scrolls(col().w_full().h_full().child(clashes), theme)),
        None => {
            let list = LIST[usize::from(ground.card < 500.0)];
            let line = el().w(1.0).h_full().fill(theme.character.at(0.8, 0.14, 0.12));
            let open = open(app, session);
            let blocks = blocks(session, open.map(|open| open.id), &changes, theme).w(list);
            let inside = inside(app, session, open, &changes);
            panel.child(blocks).child(line).child(inside)
        }
    };
    col().w_full().grow(1.0).min_h(0.0).children(heading(app, &changes, ground, theme)).child(panel)
}

/// What it is, and how much of it is changed. Where the bench has no room of its own, the way there.
fn heading(app: &App, changes: &Changes, ground: Ground, theme: &Theme) -> Option<El> {
    if ground.talk == 0.0 {
        return None;
    }
    let line = row().w_full().h(super::HEADING).items_baseline().gap(10.0);
    if ground.bench == 0.0 {
        return Some(line.items_center().mb(12.0).child(sides(app.cocreator.front == Front::Bench, theme)));
    }
    let about = text(tally(changes)).font(body(13.0, 400.0)).color(theme.muted).truncate().shrink().min_w(0.0);
    Some(line.child(super::heading("Preset", theme)).child(about))
}

/// The preset or the bench, where there is room for one of the two.
pub fn sides(bench: bool, theme: &Theme) -> El {
    few("What is shown", [("The preset", !bench), ("Bench", bench)], theme, |app, at, _| {
        app.cocreator.front = if at == 1 { Front::Bench } else { Front::Draft };
    })
}

/// How much is changed, in words.
fn tally(changes: &Changes) -> String {
    let many = |count: usize, one: &str, several: &str| match count {
        0 => None,
        1 => Some(one.to_owned()),
        count => Some(format!("{count} {several}")),
    };
    let parts = [
        many(changes.prompts.len(), "1 block", "blocks"),
        many(changes.settings.len(), "a setting", "settings"),
        changes.moved.then(|| "the order".to_owned()),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    match &parts[..] {
        [] => "No changes".into(),
        [one] => format!("{} changed", capital(one)),
        [first @ .., last] => format!("{} and {last} changed", capital(&first.join(", "))),
    }
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Every block, in its order.
fn blocks(session: &Session, open: Option<&str>, changes: &Changes, theme: &Theme) -> El {
    let rows = session.draft.prompts().map(|prompt| {
        let here = open == Some(prompt.id);
        let quiet = prompt.is_filled() || !prompt.on || prompt.is_notes();
        let ink = if here || !quiet { theme.text } else { theme.muted };
        let ink = if prompt.on { ink } else { theme.faint };
        let font = body(14.0, 400.0);
        let name = if prompt.is_filled() {
            rich(prompt.name, vec![rune::Span::new(0, prompt.name.len()).italic()]).font(font)
        } else {
            text(prompt.name).font(font)
        };
        let name = name.color(ink).truncate().grow(1.0).min_w(0.0);
        let name = if prompt.on { name } else { name.strike(0, prompt.name.len(), None) };
        let changed = changes.has(prompt.id);
        let dot = changed.then(|| el().size(8.0, 8.0).radius(4.0).fill(theme.accent));
        let weight = session.weight(&format!("prompt/{}/content", prompt.id)).map(|tokens| {
            text(short(tokens)).font(body(12.5, 400.0)).color(theme.muted).font_features([(*b"tnum", 1)]).nowrap()
        });
        let id: Arc<str> = prompt.id.into();
        let says = match (prompt.on, changed) {
            (true, true) => format!("{}, changed", prompt.name),
            (true, false) => prompt.name.to_owned(),
            (false, true) => format!("{}, switched off, changed", prompt.name),
            (false, false) => format!("{}, switched off", prompt.name),
        };
        let line = row()
            .key(row_of(prompt.id))
            .w_full()
            .h(ROW)
            .items_center()
            .gap(8.0)
            .px(10.0)
            .radius(9.0)
            .cursor(Cursor::Pointer)
            .role("option")
            .checked(here)
            .label(says)
            .on_press(move |app: &mut App, _: &mut Tx| app.cocreator.block = Some(Arc::clone(&id)))
            .child(name)
            .children(dot)
            .children(weight);
        if here { line.fill(theme.accent_soft) } else { line.hover_fill(theme.hover) }
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
    });
    let list = col().key(BLOCKS).w_full().h_full().px(8.0).py(12.0).role("listbox").label_static("Blocks");
    scrolls(list.children(rows), theme)
}

/// A number of tokens as short as it can be said.
fn short(tokens: usize) -> String {
    if tokens < 1_000 { tokens.to_string() } else { format!("{:.1}k", tokens as f64 / 1_000.0) }
}

/// The open block, and what else is changed under it.
fn inside(app: &App, session: &Arc<Session>, open: Option<Prompt<'_>>, changes: &Changes) -> El {
    let theme = &app.look.theme;
    let whole = col().grow(1.0).min_w(0.0).h_full();
    let words = match open {
        Some(prompt) => one(app, session, prompt, changes),
        None => col(),
    };
    let page = col().w_full().grow(1.0).min_h(0.0).pt(20.0).px(PAD).pb(PAD);
    let words = words.key(said(open.map_or("", |open| open.id)));
    whole.child(scrolls(page.key(PAGE).child(words), theme)).children(others(session, changes, theme))
}

/// A block: its name, how it is sent, and what it says.
fn one(app: &App, session: &Arc<Session>, prompt: Prompt<'_>, changes: &Changes) -> El {
    let theme = &app.look.theme;
    let place = |part: &str| format!("prompt/{}/{part}", prompt.id);
    let name = if prompt.is_built_in() {
        text(prompt.name).key(field::key(&place("name"))).font(TITLE).color(theme.text).wrap().w_full()
    } else {
        field::words(app, session, &place("name"), "Name", TITLE, "Name").return_inserts_newline(false)
    };
    let (switch, label) = (place("on"), prompt.name.to_owned());
    let on = prompt.on;
    let turn =
        small_switch(on, theme).label(format!("Send {}", prompt.name)).on_press(move |app: &mut App, _: &mut Tx| {
            let to = vec![(switch.clone(), Value::Bool(!on))];
            app.redraft(Work::Change { what: label.clone(), to });
        });
    let turn = (!prompt.is_notes()).then(|| el().pt(5.0).child(turn));
    let top = row().w_full().gap(12.0).child(col().grow(1.0).min_w(0.0).child(name)).children(turn);

    let mut about = vec![match prompt.role {
        _ if prompt.is_notes() => "Notes, never sent".to_owned(),
        "user" => "User".into(),
        "assistant" => "Assistant".into(),
        _ => "System".into(),
    }];
    if let Some(tokens) = session.weight(&place("content")).filter(|_| !prompt.is_notes()) {
        about.push(if tokens == 1 { "1 token".into() } else { format!("{} tokens", grouped(tokens as u64)) });
    }
    match prompt.depth {
        Some(0) => about.push("after the last message".into()),
        Some(1) => about.push("one message from the end".into()),
        Some(depth) => about.push(format!("{depth} messages from the end")),
        None => {}
    }
    if !on {
        about.push("switched off".into());
    }
    let about = text(about.join(" · ")).font(body(13.0, 400.0)).color(theme.muted).wrap().shrink().min_w(0.0);
    let is_written = is_written(session, &format!("prompt/{}/", prompt.id));
    let touched = Touched::of(session, &format!("prompt/{}/", prompt.id));
    let content = place("content");
    let words = if prompt.is_filled() {
        let words = format!("The app fills this in when a message is sent, from {}.", source(prompt.id));
        text(words).font(PROSE).color(theme.muted).wrap().w_full()
    } else {
        field::words(app, session, &content, "Text", PROSE, "Nothing is written here yet.")
    };
    let lit = session.marks.iter().find(|lit| *lit.place == *content);
    let shows = lit.is_some_and(|lit| !lit.is_new() && lit.bits.iter().any(|(bit, _)| *bit == Bit::Gone));
    // A block can be a few pages long. What can be done about a change to it stands where it is seen.
    let marks = field::marks(app, &touched, &content, if shows { See::Sign } else { See::No });
    // What was changed earlier than by the last reply is put back as a whole.
    let back = (marks.is_none() && changes.has(prompt.id) && !is_written).then(|| {
        let work = putting_back(session, prompt.name, &Part::Prompt(prompt.id.to_owned()));
        let label = if session.base.prompt(prompt.id).is_some() { "Put back as it was" } else { "Take it out again" };
        let button = bare(&icons::UNDO, label, theme).key("put back");
        button.on_press(move |app: &mut App, _: &mut Tx| app.redraft(work.clone()))
    });
    let about = row().shrink().min_w(0.0).items_center().gap(10.0).child(about);
    let about = about.children(is_written.then(|| writing(app.still.get(), theme)));
    // Where both don't fit beside each other, what can be done goes below.
    let line = row().w_full().min_h(34.0).flex_wrap().items_center().justify_between().gap(4.0).mt(2.0).mb(10.0);
    let about = line.child(about).children(marks).children(back);
    col().w_full().child(top).child(about).child(words)
}

/// What else isn't as it is in the library: settings, blocks that are gone, and another order.
fn others(session: &Arc<Session>, changes: &Changes, theme: &Theme) -> Option<El> {
    let (draft, base) = (&session.draft, &session.base);
    let line = |key: String, name: &str, was: Option<String>, is: Option<String>, work: Work| {
        let font = body(14.0, 400.0);
        let name = text(name).font(font).color(theme.soft).truncate().shrink().min_w(0.0);
        // Half a number says something else.
        let fits =
            |value: El, long: usize| if long > 12 { value.truncate().shrink().min_w(0.0) } else { value.nowrap() };
        let was = was.map(|was| {
            let long = was.len();
            fits(text(was).font(font).color(theme.faint).strike(0, long, Some(theme.danger)), long)
        });
        let [ink, behind] = new_ink(theme);
        let is = is.map(|is| {
            let long = is.len();
            let value = row().px(4.0).radius(5.0).fill(behind).child(fits(text(is).font(font).color(ink), long));
            if long > 12 { value.shrink().min_w(0.0) } else { value }
        });
        let undo = bare(&icons::UNDO, "Undo", theme);
        let undo = undo.on_press(move |app: &mut App, _: &mut Tx| app.redraft(work.clone()));
        let what = row().grow(1.0).min_w(0.0).items_center().gap(4.0).child(name.mr(4.0)).children(was).children(is);
        row().key(key.clone()).w_full().min_h(30.0).items_center().gap(12.0).child(what).child(undo)
    };
    let settings = changes.settings.iter().map(|key| {
        let usual = Setting::named(key).map_or(&Value::Null, Setting::usual);
        let says = |draft: &Draft| match draft.get(key) {
            Value::Null => readable(usual),
            value => readable(value),
        };
        let name = called(Kind::Preset, draft, key);
        let work = putting_back(session, &name, &Part::Setting((*key).to_owned()));
        line(format!("setting {key}"), &name, Some(says(base)), Some(says(draft)), work)
    });
    let gone = changes.prompts.iter().filter(|id| draft.prompt(id).is_none()).filter_map(|id| {
        let name = base.prompt(id)?.name;
        let work = putting_back(session, name, &Part::Prompt(id.clone()));
        Some(line(format!("gone {id}"), "Taken out", Some(name.to_owned()), None, work))
    });
    let moved = changes.moved.then(|| {
        let work = putting_back(session, "Order", &Part::Order);
        line("moved".into(), "The blocks are in another order", None, None, work)
    });
    let all: Vec<El> = settings.chain(gone).chain(moved).collect();
    if all.is_empty() {
        return None;
    }
    let rule = el().w_full().h(1.0).fill(theme.character.at(0.8, 0.14, 0.16));
    let list = scrolls(col().key("other changes").w_full().py(14.0).children(all), theme);
    Some(col().w_full().max_h_frac(SHARE).px(PAD).child(rule).child(list))
}

/// What a setting says.
fn readable(value: &Value) -> String {
    match value {
        Value::Bool(on) => if *on { "On" } else { "Off" }.into(),
        Value::Number(number) => js::number_to_string(number.as_f64().unwrap_or_default()),
        Value::String(words) if words.trim().is_empty() => "Nothing".into(),
        Value::String(words) => words.split_whitespace().collect::<Vec<_>>().join(" "),
        value => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_changed_is_said_in_words() {
        let changes = |prompts: usize, settings: usize, moved| Changes {
            prompts: (0..prompts).map(|n| n.to_string()).collect(),
            settings: vec!["temperature"; settings],
            moved,
        };
        assert_eq!(tally(&changes(0, 0, false)), "No changes");
        assert_eq!(tally(&changes(0, 1, false)), "A setting changed");
        assert_eq!(tally(&changes(2, 1, false)), "2 blocks and a setting changed");
        assert_eq!(tally(&changes(1, 3, true)), "1 block, 3 settings and the order changed");
    }
}
