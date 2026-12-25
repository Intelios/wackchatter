//! How a chat with somebody can begin: every greeting on a shelf, and the one somebody writes or reads.

use std::cell::Cell;
use std::rc::Rc;

use rune::{Cursor, El, TextStyle, Transition, Tx, col, el, row, text};
use rune_kit::{SortableItem, SortableLiftStyle, SortableList, SortableMove};
use wackchatter_engine::studio::{Crafted, Greeting};
use wackchatter_engine::{Command, Craft};
use wackchatter_story::card::work::{Edit, Section, Work};

use super::details::{KIT, carried, grip};
use super::field::{Spot, Way, counted, writes};
use super::{Armed, adds, bench, roughly, small};
use crate::app::App;
use crate::chat::{After, Setting, Voice};
use crate::controls::{QUICK, disarms, few};
use crate::faces::{Size, face};
use crate::icons;
use crate::theme::{body, display};

pub const LIST: &str = "greetings";
/// How wide the shelf is, and the least room for it beside the text.
const SHELF: f32 = 230.0;
const BESIDE: f32 = 560.0;

impl App {
    pub fn pick_greeting(&mut self, which: Greeting) {
        self.studio.greeting = which;
        self.studio.armed = None;
        if self.studio.reads {
            self.read_greeting_as(true);
        }
    }

    /// Shows the greeting as a chat would, or as it is written.
    pub fn read_greeting_as(&mut self, reads: bool) {
        self.studio.reads = reads;
        let which = reads.then_some(self.studio.greeting);
        self.send(Command::Studio(Craft::Read(which)));
    }

    fn add_craft_greeting(&mut self, tx: &mut Tx) {
        self.recraft(Edit::AddGreeting(String::new()));
        if self.studio.reads {
            self.read_greeting_as(false);
        }
        if let Some((id, _)) = self.studio.work.as_ref().and_then(|work| work.greetings().last()) {
            let id = *id;
            self.pick_greeting(Greeting::Other(id));
            tx.focus_when_shown(Spot::Greeting(id).key(), false);
        }
    }

    fn drop_craft_greeting(&mut self, id: u32) {
        if !self.sure_to_craft(Armed::Greeting(id)) {
            return;
        }
        let Some(work) = &self.studio.work else { return };
        let at = work.greetings().iter().position(|(own, _)| *own == id).unwrap_or(0);
        // The one before it is what is there then.
        let next = at.checked_sub(1).map_or(Greeting::First, |at| Greeting::Other(work.greetings()[at].0));
        self.recraft(Edit::DropGreeting(id));
        self.pick_greeting(next);
    }

    fn open_with(&mut self, id: u32) {
        self.recraft(Edit::OpenWith(id));
        self.pick_greeting(Greeting::First);
    }

    fn move_craft_greeting(&mut self, moved: &SortableMove) {
        let Some(work) = &self.studio.work else { return };
        let ids = work.greetings().iter().map(|(id, _)| *id).collect();
        if let Some(ids) = carried(ids, moved) {
            self.recraft(Edit::OrderGreetings(ids));
        }
    }
}

pub fn view(app: &App, open: &Crafted, work: &Work, width: f32) -> Vec<El> {
    let beside = width >= BESIDE;
    let shelf = shelf(app, open, work);
    if !beside {
        return vec![shelf.w_full(), at_work(app, open, work, width)];
    }
    let words = at_work(app, open, work, width - SHELF - 22.0).grow(1.0);
    let shelf = shelf.w(SHELF).sticky_top(0.0);
    vec![row().key("shelf and text").w_full().items_start().gap(22.0).child(shelf).child(words)]
}

fn shelf(app: &App, open: &Crafted, work: &Work) -> El {
    let theme = &app.look.theme;
    let room = || el().w(16.0);
    let first = item(app, Greeting::First, "First message".into(), work.text("first_mes"), open.cost.first_message);
    let first = first.0.child(room()).child(first.1);
    let items = work.greetings().iter().enumerate().map(|(n, (id, says))| {
        let (id, title) = (*id, format!("Greeting {}", n + 2));
        let tokens = open.cost.greetings.get(&id).copied().unwrap_or(0);
        let parts = Rc::new(item(app, Greeting::Other(id), title.clone(), says, tokens));
        let (theme, name) = (theme.clone(), title.clone());
        SortableItem::with_handle(id.to_string(), title, move |handle| {
            let (whole, words) = (parts.0.clone(), parts.1.clone());
            let grip = grip(format!("Move {name}"), 40.0, &theme).w(16.0).group_opacity(0.0, 1.0);
            whole.child(handle.bind(grip).focus_ring(2.0, 2.0, theme.accent)).child(words)
        })
    });
    let list = (!work.greetings().is_empty()).then(|| {
        SortableList::new(LIST)
            .label("Greetings")
            .gap(2.0)
            .items(items)
            .scroll_viewport_key(bench::page(Section::Greetings))
            .clamp_drag_to_viewport(true)
            .lift_style(SortableLiftStyle::flat_with(1.0))
            .state(&app.studio.sorting[0], |app: &mut App| &mut app.studio.sorting[0])
            .on_move_tx(|app: &mut App, moved: SortableMove, _: &mut Tx| app.move_craft_greeting(&moved))
            .build(&KIT)
    });
    let add = adds("Add a greeting", 13.0, 36.0, theme)
        .key("add a greeting")
        .on_press(|app: &mut App, tx: &mut Tx| app.add_craft_greeting(tx));
    col().key("shelf").gap(2.0).child(first).children(list).child(row().mt(6.0).child(add))
}

/// A greeting on the shelf, and what is in it. Something to hold it by goes before that.
fn item(app: &App, which: Greeting, title: String, says: &str, tokens: usize) -> (El, El) {
    let theme = &app.look.theme;
    let (here, is_first) = (app.studio.greeting == which, which == Greeting::First);
    let small = TextStyle { tracking: 0.66, line_height: 16.5, ..body(11.0, 500.0) };
    let ink = if is_first { theme.accent } else { theme.muted };
    let name = text(title.to_uppercase()).font(small).color(ink).nowrap();
    let count = text(if tokens > 0 { roughly(tokens) } else { String::new() });
    let count = count.font(TextStyle { tracking: 0.0, ..small }).color(theme.faint).nowrap();
    let words: Vec<&str> = says.split_whitespace().take(60).collect();
    let words = if words.is_empty() { "Empty".to_owned() } else { words.join(" ") };
    let words = text(words).font(TextStyle { line_height: 17.94, ..body(13.0, 400.0) }).color(theme.soft);
    let inside = col()
        .key("pick")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .pt(8.0)
        .pr(10.0)
        .pb(9.0)
        .pl(2.0)
        .cursor(Cursor::Pointer)
        .role("tab")
        .a11y_selected(here)
        .label(title)
        .on_press(move |app: &mut App, _: &mut Tx| app.pick_greeting(which))
        .child(row().w_full().justify_between().gap(8.0).child(name).child(count))
        .child(words.wrap().wrap_anywhere().max_lines(2).w_full());
    let whole = row().key(format!("{which:?}")).w_full().items_start().radius(12.0).hover_group();
    let whole = if here {
        whole.fill(theme.accent_soft).border(1.0, theme.accent_line)
    } else {
        whole.hover_fill(theme.hover).hover_motion(QUICK, QUICK)
    };
    (whole, inside)
}

/// The one that is picked.
fn at_work(app: &App, open: &Crafted, work: &Work, width: f32) -> El {
    let theme = &app.look.theme;
    let state = &app.studio;
    let which = state.greeting;
    let (title, tokens, spot) = match which {
        Greeting::First => ("First message".to_owned(), open.cost.first_message, Spot::Text("first_mes")),
        Greeting::Other(id) => {
            let at = work.greetings().iter().position(|(own, _)| *own == id).unwrap_or(0);
            let tokens = open.cost.greetings.get(&id).copied().unwrap_or(0);
            (format!("Greeting {}", at + 2), tokens, Spot::Greeting(id))
        }
    };
    let name = text(title.clone()).font(display(20.0, 700.0)).color(theme.text).nowrap();
    let ways = few("How it is shown", [("Write", !state.reads), ("Read", state.reads)], theme, |app, at, _| {
        app.read_greeting_as(at == 1);
    });
    let more = match which {
        Greeting::First => None,
        Greeting::Other(id) => {
            let first = small(None, "Make it the first", false, theme)
                .key("make it the first")
                .on_press(move |app: &mut App, _: &mut Tx| app.open_with(id));
            let armed = app.is_armed_craft(&Armed::Greeting(id));
            // It stays as wide as it is, or it could go to another line from under the pointer.
            let remove = if armed {
                small(None, "Click again", true, theme).label_static("Click again to remove")
            } else {
                small(Some(&icons::TRASH), "Remove", false, theme)
            };
            let remove = remove.min_w(88.0).justify_center().key("remove the greeting");
            let remove = disarms(remove, App::disarm_craft)
                .on_press(move |app: &mut App, _: &mut Tx| app.drop_craft_greeting(id));
            Some([first, remove])
        }
    };
    let bar = row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(10.0)
        .child(name)
        .child(counted(tokens, theme))
        .child(el().grow(1.0))
        .child(ways)
        .children(more.into_iter().flatten());
    let text = if state.reads {
        reads(app, open, work, width)
    } else {
        writes(app, spot, title, Way::Prose, "How the chat opens")
    };
    col()
        .key(format!("text of {which:?}"))
        .min_w(0.0)
        .gap(12.0)
        .transition(Transition::none())
        .child(bar)
        .child(text.transition(Transition::none()))
}

/// A greeting as the chat will show it.
fn reads(app: &App, open: &Crafted, work: &Work, width: f32) -> El {
    let theme = &app.look.theme;
    let who = app.person(&open.card).map(|person| &person.who);
    let portrait = who.and_then(|who| who.portrait.as_deref());
    let round = face(theme, portrait, work.name(), false, Size { across: 34.0, letter: 15.0 });
    let name = text(work.name().to_owned()).font(display(15.0, 650.0)).color(theme.accent).truncate();
    let you = app.somebody().map(|you| {
        let words = |words: String| text(words).font(body(12.0, 400.0)).color(theme.faint).nowrap();
        let round = face(theme, you.who.portrait.as_deref(), &you.who.name, true, Size { across: 22.0, letter: 10.0 });
        row().items_center().gap(6.0).child(words("to".into())).child(round).child(words(you.who.name.clone()))
    });
    let top = row().w_full().items_center().gap(10.0).child(round).child(name.grow(1.0).min_w(0.0)).children(you);
    let shown = open.reads.as_ref().filter(|reads| reads.0 == app.studio.greeting);
    let is_empty = app.studio.greeting.of(work).is_none_or(|says| says.trim().is_empty());
    let texts = Cell::new(0);
    let voice = who.map_or(Voice::Plain, |who| Voice::new(&who.colors.speech, false, theme));
    let blocks = shown.filter(|_| !is_empty).map(|reads| {
        let inner = width - 48.0;
        let drawn = Setting::message(theme, &voice, &texts).draw(&reads.1, After::Else(0.0), true, inner);
        col().key("as it reads").w_full().selection_group(true).children(drawn)
    });
    let nothing = is_empty.then(|| text("Nothing written yet.").font(body(15.0, 400.0)).color(theme.faint));
    col()
        .key("read")
        .w_full()
        .gap(12.0)
        .pt(20.0)
        .px(24.0)
        .pb(20.0)
        .radius(16.0)
        .fill(theme.background)
        .border(1.0, theme.line)
        .child(top)
        .children(blocks)
        .children(nothing)
}
