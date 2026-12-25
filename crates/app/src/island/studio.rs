//! The island in the Studio: the card and whether it is saved, what was changed about it, and the way
//! to another one.

use rune::{Beat, Cursor, El, LoopSpec, Sequence, Span, TextStyle, Tx, col, el, oklcha, rich, row, text};
use wackchatter_engine::studio::{Crafted, Saving};
use wackchatter_story::card::work::{Edit, How, Since};

use super::options::{head, hovers, list, note};
use super::{HEIGHT, Place, apart, opener, over, pane, stack};
use crate::app::App;
use crate::controls::{QUICK, disarms};
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::popup::Pane;
use crate::studio::{Armed, small, stands};
use crate::theme::{Theme, body, display};

/// What it says while somebody is there.
pub fn rest(app: &App, snug: bool) -> El {
    let theme = &app.look.theme;
    let whole = row().h(HEIGHT).items_center().gap(4.0).px(6.0);
    let Some(open) = app.crafted() else {
        let name = text("Studio").font(display(14.0, 650.0)).color(theme.accent).nowrap();
        let mark = row().items_center().gap(8.0).pl(12.0).pr(10.0);
        let mark = mark.child(icon(&icons::STUDIO, icons::SMALL, theme.accent)).child(name);
        return whole.child(mark).child(apart()).child(find(Some("Find a card"), theme));
    };
    let who = who(app, open, snug, theme);
    whole.child(who).child(apart()).child(changes_button(open, theme)).child(find(None, theme))
}

/// The card, and whether its file says the same.
fn who(app: &App, open: &Crafted, snug: bool, theme: &Theme) -> El {
    const BREATHES: &[Beat] = &[Beat::new(0.0).opacity(1.0), Beat::new(0.8).opacity(0.3), Beat::new(1.6).opacity(1.0)];
    let name = open.work.name().trim();
    let name = if name.is_empty() { "Untitled" } else { name };
    let portrait = app.person(&open.card).and_then(|person| person.who.portrait.clone());
    let round = face(theme, portrait.as_deref(), name, false, Size::SMALL);
    let (words, light) = stands(&open.saving, theme);
    let is_bad = matches!(open.saving, Saving::Failed(_));
    let dot = el().key(words).size(6.0, 6.0).radius(3.0).fill(light);
    let dot = if open.saving == Saving::Soon && !app.still.get() {
        dot.looping(LoopSpec::sequence(Sequence::new(BREATHES).repeating()))
    } else {
        dot
    };
    let second = TextStyle { line_height: 13.2, ..body(11.5, 400.0) };
    let words = text(words).font(second).color(if is_bad { theme.danger } else { theme.muted }).nowrap();
    let state = row().items_center().gap(6.0).child(dot).child(words);
    let title = text(name.to_owned()).font(TextStyle { line_height: 16.7, ..display(14.5, 650.0) });
    let whole = row()
        .key("the card")
        .h(38.0)
        .max_w(if snug { 200.0 } else { 280.0 })
        .items_center()
        .gap(9.0)
        .pl(6.0)
        .pr(10.0)
        .child(round)
        .child(stack(title.color(theme.text).truncate(), state).shrink());
    match &open.saving {
        Saving::Failed(why) => whole.help(why.to_string()),
        _ => whole,
    }
}

fn changes_button(open: &Crafted, theme: &Theme) -> El {
    let many = open.since.len();
    let (fill, ink) =
        if many == 0 { (oklcha(1.0, 0.0, 0.0, 0.1), theme.muted) } else { (theme.accent, theme.accent_ink) };
    let count = row().min_w(18.0).h(18.0).px(5.0).center().radius(9.0).fill(fill);
    let count = count.child(text(many.to_string()).font(body(11.0, 700.0)).color(ink).nowrap());
    let words = text("Changes").font(body(13.0, 400.0)).color(theme.muted).group_color(theme.text).nowrap();
    opener("changes", Pane::Changes)
        .label(format!("Changes since you opened the card: {many}"))
        .hover_group()
        .px(10.0)
        .child(icon(&icons::RESTORE, icons::SMALL, theme.muted).group_color(theme.text))
        .child(words)
        .child(count)
}

/// The way to another card, or to a part of this one.
fn find(words: Option<&'static str>, theme: &Theme) -> El {
    let key = text("⌘K").font(TextStyle { line_height: 16.5, ..body(11.0, 400.0) }).color(theme.muted).nowrap();
    let key = el().px(7.0).py(2.0).radius(6.0).border(1.0, theme.line_strong).child(key);
    let label = words.unwrap_or("Find a card or a section");
    let words =
        words.map(|words| text(words).font(body(13.0, 400.0)).color(theme.muted).group_color(theme.text).nowrap());
    row()
        .key("search everything")
        .h(38.0)
        .items_center()
        .gap(8.0)
        .px(10.0)
        .radius(19.0)
        .hover_group()
        .hover_fill(over())
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .shortcut_hint("⌘K")
        .on_focus_change(|app: &mut App, on, tx| app.visit(Place::Keyboard, on, tx))
        .on_press(|app: &mut App, tx: &mut Tx| app.search(tx))
        .child(icon(&icons::SEARCH, icons::MEDIUM, theme.muted).group_color(theme.text))
        .children(words)
        .child(key)
}

impl App {
    fn put_card_back(&mut self, since: &Since) {
        if self.sure_to_craft(Armed::Back(format!("{:?}", since.part))) {
            self.put_back(Edit::PutBack(since.part.clone()));
        }
    }

    fn put_card_all_back(&mut self, tx: &mut Tx) {
        if self.sure_to_craft(Armed::AllBack) {
            self.put_all_back();
            self.fold_island(tx);
        }
    }
}

/// Everything about the card that is another than when it was opened.
pub fn changes(app: &App, open: &Crafted, window: f32) -> El {
    let theme = &app.look.theme;
    let was = open.since.iter().find(|since| since.part == wackchatter_story::card::work::Part::Name);
    let name = match was.map(|since| &since.how) {
        Some(How::From { before, .. }) => before.clone(),
        _ => open.work.name().to_owned(),
    };
    let title = format!("Since you opened {}", if name.is_empty() { "the card" } else { &name });
    let pane = pane(460.0).gap(6.0).child(head(&title, Some(note(open.since.len().to_string(), theme)), theme));
    if open.since.is_empty() {
        let nothing = text("Nothing changed yet.").font(body(13.0, 400.0)).color(theme.muted);
        return pane.child(nothing.px(8.0).pt(6.0).pb(8.0));
    }
    let rows = open.since.iter().map(|since| one(app, since, theme));
    let armed = app.is_armed_craft(&Armed::AllBack);
    let label = if armed { "Click again to put everything back" } else { "Put everything back" };
    let all = disarms(small(None, label, armed, theme).key("put everything back"), App::disarm_craft);
    let all = all.on_press(|app: &mut App, tx: &mut Tx| app.put_card_all_back(tx));
    let foot = row().w_full().justify_end().pt(8.0).border_sides([1.0, 0.0, 0.0, 0.0], oklcha(1.0, 0.0, 0.0, 0.08));
    pane.child(list(window * 0.52).children(rows)).child(foot.child(all))
}

fn one(app: &App, since: &Since, theme: &Theme) -> El {
    let font = TextStyle { line_height: 18.0, ..body(12.0, 400.0) };
    let (new, behind) = (oklcha(0.88, 0.12, 150.0, 1.0), oklcha(0.85, 0.12, 150.0, 0.14));
    let struck = theme.danger.alpha(0.5);
    let (mut words, mut spans, mut strikes) = (String::new(), Vec::new(), Vec::new());
    let mut say = |part: &str, how: Option<bool>| {
        let from = words.len();
        words.push_str(part);
        match how {
            Some(true) if !part.is_empty() => spans.push(Span::new(from, words.len()).color(new).bg(behind, 1.0)),
            Some(false) if !part.is_empty() => {
                spans.push(Span::new(from, words.len()).color(theme.danger));
                strikes.push((from, words.len(), Some(struck)));
            }
            _ => {}
        }
    };
    match &since.how {
        How::Words(diff) => {
            say(&diff.lead, None);
            say(&diff.gone, Some(false));
            say(&diff.added, Some(true));
            say(&diff.tail, None);
        }
        How::From { before, after } => {
            say(before, Some(false));
            say("  →  ", None);
            say(after, Some(true));
        }
        How::Plain(what) => say(what, None),
    }
    let words = words.replace('\n', " ");
    let words = rich(words, spans).strikes(strikes).span_radius(3.0).font(font).color(theme.muted).truncate();
    let title = text(since.label.clone()).font(TextStyle { line_height: 19.5, ..body(13.0, 600.0) });
    let armed = app.is_armed_craft(&Armed::Back(format!("{:?}", since.part)));
    let back = small(None, if armed { "Click again" } else { "Put back" }, armed, theme);
    let back = back.label(format!("Put back {}", since.label));
    let this = since.clone();
    let back = disarms(back.key("put back"), App::disarm_craft)
        .on_press(move |app: &mut App, _: &mut Tx| app.put_card_back(&this));
    let row = row().w_full().items_center().gap(12.0).padding(8.0).radius(12.0);
    hovers(row)
        .key(format!("since {:?}", since.part))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(title.color(theme.text).truncate()).child(words))
        .child(back)
}
