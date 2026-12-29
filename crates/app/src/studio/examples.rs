//! Examples of how somebody talks, as the conversations they are.

use rune::{Cursor, El, TextStyle, Transition, Tx, col, el, row, text};
use wackchatter_engine::studio::Crafted;
use wackchatter_story::card::talk::{self, Line};
use wackchatter_story::card::work::Edit;

use super::field::{Spot, Way, head, writes};
use super::{adds, round};
use crate::app::App;
use crate::controls::{QUICK, few};
use crate::icons;
use crate::theme::{Theme, body};

/// How wide whoever says a line is, the room after that, and the button behind the line.
const WHO: f32 = 92.0;
const APART: f32 = 10.0;

impl App {
    /// Changes the examples, and writes them on the card.
    fn change_talks(&mut self, change: impl FnOnce(&mut Vec<Vec<Line>>)) {
        let Some(talks) = &mut self.studio.talks else { return };
        change(talks);
        let text = talk::write(talks);
        self.recraft(Edit::Text("mes_example", text));
    }

    /// Somebody typed in a line of an example.
    pub fn say_in_example(&mut self, talk: usize, line: usize, says: String) {
        self.change_talks(|talks| {
            if let Some(line) = talks.get_mut(talk).and_then(|talk| talk.get_mut(line)) {
                line.text = says;
            }
        });
    }

    fn add_line(&mut self, talk: usize, yours: bool, tx: &mut Tx) {
        let at = self.studio.talks.as_ref().and_then(|talks| talks.get(talk)).map_or(0, Vec::len);
        self.change_talks(|talks| {
            if let Some(talk) = talks.get_mut(talk) {
                talk.push(Line { yours, text: String::new() });
            }
        });
        tx.focus_when_shown(Spot::Said(talk, at).key(), false);
    }

    fn drop_line(&mut self, talk: usize, line: usize) {
        self.change_talks(|talks| {
            if let Some(talk) = talks.get_mut(talk).filter(|talk| line < talk.len()) {
                talk.remove(line);
            }
        });
    }

    fn add_example(&mut self, tx: &mut Tx) {
        let at = self.studio.talks.as_ref().map_or(0, Vec::len);
        let both = [true, false].map(|yours| Line { yours, text: String::new() });
        self.change_talks(|talks| talks.push(both.into()));
        tx.focus_when_shown(Spot::Said(at, 0).key(), false);
    }

    fn drop_example(&mut self, talk: usize) {
        self.change_talks(|talks| {
            if talk < talks.len() {
                talks.remove(talk);
            }
        });
    }
}

pub fn view(app: &App, open: &Crafted) -> Vec<El> {
    let theme = &app.look.theme;
    let talks = app.studio.talks.as_deref();
    let raw = app.studio.raw || talks.is_none();
    let ways = few("How they are shown", [("Conversation", !raw), ("Raw", raw)], theme, |app, at, _| {
        // One that can't be read as a conversation stays as it is.
        app.studio.raw = at == 1;
    });
    let ways = if talks.is_some() {
        ways
    } else {
        ways.help("This dialogue is not written as <START> blocks of {{user}}: and {{char}}: lines")
    };
    let tokens = open.cost.texts.get("mes_example").copied().unwrap_or(0);
    let text = match talks {
        Some(talks) if !raw => conversation(app, talks, theme),
        _ => writes(app, Spot::Text("mes_example"), "Example dialogue", Way::Notes, "<START>"),
    };
    let top = head("Example dialogue", Some(tokens), theme);
    vec![
        col()
            .key("examples")
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .child(top)
            .child(row().child(ways))
            .child(text.transition(Transition::none())),
    ]
}

fn conversation(app: &App, talks: &[Vec<Line>], theme: &Theme) -> El {
    let small = TextStyle { tracking: 0.92, ..body(11.5, 400.0) };
    let boxes = talks.iter().enumerate().map(|(n, talk)| {
        let title = text(format!("EXAMPLE {}", n + 1)).font(small).color(theme.faint).nowrap();
        let gone = round(&icons::TRASH, format!("Remove example {}", n + 1), theme)
            .on_press(move |app: &mut App, _: &mut Tx| app.drop_example(n));
        let top = row().w_full().items_center().justify_between().child(title).child(gone);
        let lines = talk.iter().enumerate().map(|(at, line)| one(app, n, at, line, theme));
        let more = [true, false].map(|yours| {
            let words = if yours { "+ {{user}}" } else { "+ {{char}}" };
            row()
                .key(words)
                .h(26.0)
                .items_center()
                .px(10.0)
                .radius(13.0)
                .border(1.0, theme.line)
                .hover_group()
                .cursor(Cursor::Pointer)
                .label_static(if yours { "Add a line of yours" } else { "Add a line of theirs" })
                .on_press(move |app: &mut App, tx: &mut Tx| app.add_line(n, yours, tx))
                .child(text(words).font(body(12.0, 400.0)).color(theme.faint).group_color(theme.text).nowrap())
        });
        col()
            .key(format!("example {n}"))
            .w_full()
            .gap(8.0)
            .padding(14.0)
            .radius(16.0)
            .border(1.0, theme.line)
            .child(top)
            .children(lines.collect::<Vec<_>>())
            .child(row().gap(6.0).pl(WHO + APART).children(more))
    });
    let add = adds("Add an example", 13.0, 36.0, theme).key("add an example");
    let add = row().child(add.on_press(|app: &mut App, tx: &mut Tx| app.add_example(tx)));
    col().key("conversation").w_full().gap(14.0).children(boxes.collect::<Vec<_>>()).child(add)
}

/// A line, with who says it.
fn one(app: &App, talk: usize, at: usize, line: &Line, theme: &Theme) -> El {
    let (words, ink, fill, whose) = if line.yours {
        ("{{user}}", theme.me, theme.me_soft, "Your line")
    } else {
        ("{{char}}", theme.accent, theme.accent_soft, "Their line")
    };
    let who = row().w(WHO).h(26.0).mt(10.0).center().radius(13.0).fill(fill);
    let who = who.child(text(words).font(body(12.0, 400.0)).color(ink).nowrap());
    let drop = round(&icons::CLOSE, "Remove this line", theme)
        .mt(9.0)
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
        .on_press(move |app: &mut App, _: &mut Tx| app.drop_line(talk, at));
    row()
        .key(format!("line {at}"))
        .w_full()
        .items_start()
        .gap(APART)
        .hover_group()
        .child(who)
        .child(el().grow(1.0).min_w(0.0).child(writes(app, Spot::Said(talk, at), whose, Way::Notes, "")))
        .child(drop)
}
