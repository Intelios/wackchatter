//! Under the card: the way back, how much isn't in the library yet, and saving it there. When the
//! card was changed in the library meanwhile, somebody picks which version to keep of each thing.

use std::path::PathBuf;
use std::sync::Arc;

use rune::{Align, Cursor, El, Icon, Shadow, Side as Below, SurfaceFit, TextStyle, Tx, col, el, oklcha, row, text};
use serde_json::Value;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{Face, Session, called};
use wackchatter_engine::{Command, Tune, Work};
use wackchatter_story::draft::{Clash, Side};

use super::Ground;
use crate::app::App;
use crate::controls::{QUICK, off};
use crate::icons::{self, icon};
use crate::popup::{self, Popup};
use crate::theme::{Theme, body, display};

const TALL: f32 = 44.0;
/// With less room than this it says less.
const ROOMY: f32 = 560.0;
const ROOMY_PRESET: f32 = 470.0;
/// Next to a card there is the way to the Studio as well. With less than the first of these that is only a sign,
/// and with less than the second the button beside it says less.
const WORDY: [f32; 2] = [600.0, 780.0];

/// The way to the Studio, which has the card as it is in the library.
const TO_STUDIO: &str = "to the studio";

impl App {
    /// Puts the draft into the library, over what it came from or as something new.
    fn save_session(&mut self, new: Option<String>) -> u64 {
        let choices = std::mem::take(&mut self.cocreator.choices);
        self.work(Work::Save { choices, new })
    }

    /// Saves what is open here, if there is anything to save.
    pub fn save_draft(&mut self) {
        let Some(session) = self.session() else { return };
        if session.changes > 0 && session.live.is_none() && session.clashes.is_empty() {
            self.save_session(None);
        }
    }

    /// Goes on with this card in the Studio, once it is clear what becomes of the changes here.
    fn take_to_studio(&mut self, tx: &mut Tx) {
        let Some(session) = self.session() else { return };
        match &session.file {
            Some(file) if session.changes == 0 => {
                let file = file.to_string();
                self.come_to_studio(Some(file), tx);
            }
            _ => self.popup = Some(Popup::SaveFirst),
        }
    }

    /// Goes there after all, now that the card is saved. One that couldn't be stays where it says why.
    pub fn follow_to_studio(&mut self, tx: &mut Tx) -> bool {
        if !self.cocreator.leaves.is_some_and(|sent| self.heard(sent)) {
            return false;
        }
        self.cocreator.leaves = None;
        let there = self.session().filter(|session| session.changes == 0).and_then(|session| session.file.clone());
        let Some(file) = there else { return false };
        self.come_to_studio(Some(file.to_string()), tx);
        true
    }
}

/// The button for that, with words where there is room for them.
fn to_studio(session: &Session, width: f32, theme: &Theme) -> Option<El> {
    const LABEL: &str = "Open in Studio";
    if session.kind != Kind::Card || session.file.is_none() && session.changes == 0 {
        return None;
    }
    let button = if width >= WORDY[0] {
        quiet(LABEL, theme).border(0.0, theme.line).px(12.0)
    } else {
        let sign = icon(&icons::STUDIO, 19.0, theme.soft);
        let round = el().size(TALL, TALL).center().radius(TALL / 2.0).cursor(Cursor::Pointer);
        round.hover_fill(theme.hover).hover_motion(QUICK, QUICK).label_static(LABEL).help(LABEL).child(sign)
    };
    Some(button.key(TO_STUDIO).on_press(|app: &mut App, tx: &mut Tx| app.take_to_studio(tx)))
}

/// What to do with the changes first.
pub fn save_first(session: &Session, theme: &Theme) -> El {
    let about = "Your changes come along";
    let saves = if session.live.is_some() {
        popup::no_choice(&icons::CHECK, "Save and open", "Once it is done writing", theme)
    } else {
        popup::choice(&icons::CHECK, "Save and open", about, theme, |app: &mut App, _| {
            app.cocreator.leaves = Some(app.save_session(None));
        })
    };
    let without = session.file.clone().map(|file| {
        let about = "The card as it is in your library. Your changes wait here";
        popup::choice(&icons::STUDIO, "Open without them", about, theme, move |app: &mut App, tx| {
            app.come_to_studio(Some(file.to_string()), tx);
        })
    });
    let menu = popup::menu(theme, std::iter::once(saves).chain(without)).w(250.0).fill(theme.solid.alpha(1.0));
    popup::beside(menu, TO_STUDIO, Below::Top, Align::End, 8.0)
}

#[cfg(any(debug_assertions, test))]
impl super::Cocreator {
    /// As if somebody had picked what this session has of a place.
    pub fn keep(&mut self, place: &str) {
        self.choices.insert(place.to_owned(), Side::Here);
    }
}

pub(super) fn view(app: &App, session: &Arc<Session>, ground: Ground) -> El {
    let theme = &app.look.theme;
    let is_preset = session.kind == Kind::Preset;
    let foot = row().key("foot").w_full().h(TALL).mt(if is_preset { 8.0 } else { 16.0 }).items_center().gap(8.0);
    if !session.clashes.is_empty() {
        return choosing(app, session, foot);
    }
    let busy = session.live.is_some();
    let foot = foot.child(step(&icons::UNDO, "Undo", session.can_undo, Work::Undo, theme)).child(step(
        &icons::REDO,
        "Redo",
        session.can_redo,
        Work::Redo,
        theme,
    ));
    let wide = ground.card >= if is_preset { ROOMY_PRESET } else { ROOMY };
    // The buttons need the room of a few of the words.
    let note = text(note(app, session, wide && (is_preset || ground.card >= 680.0)))
        .font(TextStyle { line_height: 18.0, ..body(13.0, 400.0) });
    let note = note.color(theme.muted).wrap().shrink().min_w(76.0).grow(1.0).px(6.0);
    // Beside a preset the bench has some of the room, so what there is to say stands over the buttons.
    let (above, foot) = if is_preset { (Some(note), foot.child(el().grow(1.0))) } else { (None, foot.child(note)) };
    let whole = |foot: El| match above {
        Some(note) => col().w_full().mt(12.0).child(row().w_full().min_h(18.0).child(note)).child(foot),
        None => foot,
    };
    let foot = foot.children(to_studio(session, ground.card, theme));
    let has_file = session.file.is_some();
    let done = has_file && session.changes == 0;
    if done {
        let next = if is_preset { use_it(app, session, theme) } else { start_chat(session, theme) };
        return whole(foot.children(next).child(saved(theme)));
    }
    let nothing = !has_file && session.changes == 0;
    let copy = (has_file && wide).then(|| {
        let long = session.kind == Kind::Card && ground.card >= WORDY[1];
        let label = if long { "Save as a new character" } else { "Save as new" };
        let button = quiet(label, theme);
        let button = if is_preset { button } else { button.border(0.0, theme.line).px(12.0) };
        button.on_press(|app: &mut App, _: &mut Tx| _ = app.save_session(Some(String::new())))
    });
    let label = match (&session.file, session.kind) {
        (Some(_), _) if wide => format!("Save to {}", session.who.name),
        (Some(_), _) => "Save".into(),
        (None, Kind::Card) if wide => "Save as a new character".into(),
        (None, Kind::Preset) if wide => "Save as a new preset".into(),
        (None, _) => "Save".into(),
    };
    let save = pill(&icons::CHECK, label, theme).shrink().min_w(96.0);
    let save = if busy || nothing {
        let empty = if is_preset { "Nothing is written yet" } else { "There is nothing on the card yet" };
        off(save).help(if busy { "Once it is done writing" } else { empty })
    } else {
        save.on_press(|app: &mut App, _: &mut Tx| _ = app.save_session(None))
    };
    whole(foot.children(copy.map(|copy| if busy { off(copy) } else { copy })).child(save))
}

/// What there is to say about it.
fn note(app: &App, session: &Session, wide: bool) -> String {
    let many = session.changes;
    if let (Kind::Preset, Some(file), 1..) = (session.kind, &session.file, many) {
        // The count is over the blocks. What somebody could wonder about is what their chats do meanwhile.
        return if app.view.bench.name.as_deref() == Some(&**file) {
            format!("Your chats use {file} as it was, until you save.")
        } else {
            format!("{file} stays as it was in your library, until you save.")
        };
    }
    let count = if many == 1 { "1 change".to_owned() } else { format!("{many} changes") };
    let is_card = session.kind == Kind::Card;
    match (&session.file, many) {
        (Some(_), 0) if session.saved => "Everything is in your library.".into(),
        (Some(_), 0) => "No changes yet.".into(),
        _ if session.live.is_some() && many > 0 && wide => {
            format!("{count} so far")
        }
        (Some(_), _) if !wide => count,
        (Some(_), _) => format!("{count} to save"),
        (None, _) if session.gone && is_card => "This character isn’t in your library any more.".into(),
        (None, _) if session.gone => "This preset isn’t in your library any more.".into(),
        (None, _) if is_card => "Nobody has this card until you save it.".into(),
        (None, _) => "It isn’t in your library until you save it.".into(),
    }
}

/// One step back or forth.
fn step(sign: &'static Icon, label: &'static str, can: bool, work: Work, theme: &Theme) -> El {
    let button = el()
        .key(label)
        .size(TALL, TALL)
        .center()
        .radius(TALL / 2.0)
        .label_static(label)
        .preserve_focus_on_press(true)
        .child(icon(sign, 19.0, theme.text));
    if !can {
        return button.disabled(true).opacity(0.4).cursor(Cursor::Default);
    }
    let keys = if label == "Undo" { "Undo (⌘Z)" } else { "Redo (⇧⌘Z)" };
    let button = button.hover_fill(theme.hover).hover_motion(QUICK, QUICK).cursor(Cursor::Pointer).help(keys);
    button.on_press(move |app: &mut App, _: &mut Tx| app.redraft(work.clone()))
}

/// The one that all of this leads to.
pub fn pill(sign: &'static Icon, label: impl Into<String>, theme: &Theme) -> El {
    let label = label.into();
    let glow = Shadow { y: 8.0, blur: 24.0, spread: -12.0, color: theme.accent, ..Shadow::default() };
    row()
        .key("save")
        .h(TALL)
        .items_center()
        .gap(8.0)
        .pl(16.0)
        .pr(20.0)
        .radius(TALL / 2.0)
        .fill(theme.accent)
        .box_shadow(glow)
        .hover_brightness(1.06)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(label.clone())
        .child(icon(sign, 17.0, theme.accent_ink))
        .child(text(label).font(body(15.0, 600.0)).color(theme.accent_ink).truncate().shrink().min_w(0.0).max_w(280.0))
}

/// One beside it, with only a line around it.
fn quiet(label: &'static str, theme: &Theme) -> El {
    row()
        .key(label)
        .h(TALL)
        .items_center()
        .px(18.0)
        .radius(TALL / 2.0)
        .border(1.0, theme.line_strong)
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(text(label).font(body(14.0, 500.0)).color(theme.soft).nowrap())
}

/// What stands there once there is nothing to save.
pub fn saved(theme: &Theme) -> El {
    row()
        .key("saved")
        .h(TALL)
        .items_center()
        .gap(8.0)
        .pl(16.0)
        .pr(20.0)
        .radius(TALL / 2.0)
        .fill(theme.accent_soft)
        .child(icon(&icons::CHECK, 17.0, theme.accent))
        .child(text("Saved").font(body(15.0, 600.0)).color(theme.accent).nowrap())
}

/// Once the library has them, there is somebody to talk to.
fn start_chat(session: &Session, theme: &Theme) -> Option<El> {
    let card = session.file.as_ref().filter(|_| session.saved)?.to_string();
    let chat = quiet("Start a chat", theme);
    Some(chat.on_press(move |app: &mut App, _: &mut Tx| app.send(Command::NewChat(card.clone()))))
}

/// Once the library has it, chats can be written with it, unless they are already.
fn use_it(app: &App, session: &Session, theme: &Theme) -> Option<El> {
    let name = session.file.as_ref().filter(|file| app.view.bench.name.as_ref() != Some(file))?.to_string();
    let button = quiet("Use it in your chats", theme);
    Some(button.on_press(move |app: &mut App, _: &mut Tx| app.send(Command::Preset(Tune::Pick(name.clone())))))
}

/// While somebody picks what to keep.
fn choosing(app: &App, session: &Session, foot: El) -> El {
    let theme = &app.look.theme;
    let left = session.clashes.iter().filter(|clash| !app.cocreator.choices.contains_key(&clash.place)).count();
    let note = match left {
        0 => "That is all of them.".to_owned(),
        1 => "1 left to choose.".to_owned(),
        left => format!("{left} left to choose."),
    };
    let note = text(note).font(body(13.0, 400.0)).color(theme.muted).nowrap();
    let hold = quiet("Don’t save yet", theme).on_press(|app: &mut App, _: &mut Tx| {
        app.cocreator.choices.clear();
        app.work(Work::Hold);
    });
    let save = pill(&icons::CHECK, format!("Save to {}", session.who.name), theme);
    let save = if left > 0 {
        off(save)
    } else {
        // They are still needed if something else changes once more before it is written.
        save.on_press(|app: &mut App, _: &mut Tx| {
            let choices = app.cocreator.choices.clone();
            app.work(Work::Save { choices, new: None });
        })
    };
    foot.child(note).child(el().grow(1.0)).child(hold).child(save)
}

/// What was changed here and in the library, side by side.
pub fn clashes(app: &App, session: &Arc<Session>, width: f32) -> Option<El> {
    if session.clashes.is_empty() {
        return None;
    }
    let theme = &app.look.theme;
    let title = TextStyle { line_height: 32.0, tracking: -0.5, ..display(27.0, 780.0) };
    let what = if session.kind == Kind::Card { "This card" } else { "This preset" };
    let title = text(format!("{what} was changed in your library too")).font(title).color(theme.text).wrap();
    let about = "Everything else goes together. For these, pick the version you want to keep, then save.";
    let about = text(about).font(TextStyle { line_height: 22.0, ..body(14.5, 400.0) }).color(theme.muted).wrap();
    let all = session.clashes.iter().map(|clash| one(app, session, clash, width));
    let head = col().w_full().gap(6.0).child(title).child(about);
    Some(col().key("clashes").w_full().gap(26.0).pt(30.0).px(34.0).pb(34.0).child(head).children(all))
}

fn one(app: &App, session: &Session, clash: &Clash, width: f32) -> El {
    let theme = &app.look.theme;
    let name = match &*clash.place {
        "portrait" => "Portrait".to_owned(),
        place => called(session.kind, &session.draft, place),
    };
    let chosen = app.cocreator.choices.get(&clash.place);
    let side = |side: Side, title: &'static str, value: &Value| {
        let here = chosen == Some(&side);
        let place = clash.place.clone();
        let inside = if clash.place == "portrait" {
            face(app, value)
        } else {
            let said = readable(value);
            let ink = if said.is_none() { theme.faint } else { theme.soft };
            let words = said.unwrap_or_else(|| "It isn’t there.".into());
            let words = text(words).font(TextStyle { line_height: 22.4, ..body(14.0, 400.0) }).color(ink);
            words.wrap().wrap_anywhere().w_full()
        };
        let mark = el().size(18.0, 18.0).center().radius(9.0);
        let mark = if here {
            mark.fill(theme.accent).child(icon(&icons::CHECK, 11.0, theme.accent_ink))
        } else {
            mark.border(1.0, theme.line_strong)
        };
        let title = text(title).font(body(12.5, 600.0)).color(if here { theme.accent } else { theme.muted }).nowrap();
        col()
            .key(if side == Side::Here { "this one" } else { "the library’s" })
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .gap(8.0)
            .px(16.0)
            .py(14.0)
            .radius(16.0)
            .fill(if here { theme.accent_soft } else { theme.raised.alpha(0.4) })
            .border(1.0, if here { theme.accent_line } else { theme.line })
            .hover_border(theme.accent_line)
            .cursor(Cursor::Pointer)
            .role("radio")
            .checked(here)
            .on_press(move |app: &mut App, _: &mut Tx| _ = app.cocreator.choices.insert(place.clone(), side))
            .child(row().items_center().gap(8.0).child(mark).child(title))
            .child(inside)
    };
    let label = text(name).font(display(16.0, 700.0)).color(theme.text);
    let there = side(Side::There, "In your library", &clash.there);
    let here = side(Side::Here, "Here", &clash.here);
    let both = if width < 480.0 { col().w_full().gap(10.0) } else { row().w_full().items_stretch().gap(14.0) };
    let both = both.role("radiogroup").child(there).child(here);
    col().key(format!("clash {}", clash.place)).w_full().gap(9.0).child(label).child(both)
}

/// What a place says, for somebody to read.
fn readable(value: &Value) -> Option<String> {
    Some(match value {
        Value::Null => return None,
        Value::String(text) => text.clone(),
        Value::Bool(on) => if *on { "On" } else { "Off" }.into(),
        Value::Array(items) => {
            let items = items.iter().map(|item| item.as_str().map_or_else(|| item.to_string(), str::to_owned));
            items.collect::<Vec<_>>().join(", ")
        }
        value => value.to_string(),
    })
}

fn face(app: &App, value: &Value) -> El {
    const SIZE: [f32; 2] = [128.0, 192.0];
    let place = el().size(SIZE[0], SIZE[1]).radius(12.0).fill(oklcha(0.1, 0.01, app.look.theme.character.hue, 0.6));
    let Some(path) = value.as_str() else { return place };
    let face = Face { path: PathBuf::from(path), changed: None };
    let picture = app.pictures.as_ref().and_then(|cut| cut.get(&face.path, face.changed, crate::reader::cut(SIZE)));
    match picture {
        Some(picture) => place.pixels_fit(&picture, SurfaceFit::Fill),
        None => place,
    }
}
