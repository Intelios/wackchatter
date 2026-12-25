//! The bench beside a preset: chats it is tried in, with what was changed and as it was before.
//!
//! Nothing here runs by itself. A test the Co-Creator asks for waits until somebody has it run.

use std::cell::Cell;
use std::sync::Arc;

use rune::{
    Align, Anim, Cursor, El, ScrollSpec, Shadow, Side as At, TextEdit, TextStyle, Tx, col, el, row, text, text_input,
};
use wackchatter_engine::cocreator::Test;
use wackchatter_engine::session::Session;
use wackchatter_engine::session::trials::{Asked, Line, Setup, Trials, Try, With};
use wackchatter_engine::{Person, Row, Stage, Transcript, Work};
use wackchatter_library::Job;
use wackchatter_story::draft::Side;
use wackchatter_story::markdown;

use super::field::{bare, dots};
use super::{Armed, Front, Ground};
use crate::app::App;
use crate::chat::{After, Setting, Voice, inked, selectable};
use crate::controls::{self, QUICK, chip, disarms, scrolls, seek, small_switch, sought, words};
use crate::faces::{Size, face, tile};
use crate::icons::{self, icon};
use crate::popup::{self, Popup};
use crate::theme::{Theme, body, display, tint};

const PROSE: TextStyle = TextStyle { line_height: 23.25, ..TextStyle::new(15.0, 400.0) };
const LEADING: f32 = 1.55;
/// Between two things that were said.
const APART: f32 = 18.0;
/// The face of whoever speaks, and the room after it.
const FACE: f32 = 30.0;
const BESIDE: f32 = 12.0;
const BUBBLE: [f32; 2] = [15.0, 10.0];
/// The most cards to pick from at once.
const MOST: usize = 40;

const SAY: &str = "say on the bench";
const NOTE: &str = "what about it";
const NEW: &str = "new test";
const WHOM: &str = "try it with";

/// What somebody does on the bench.
#[derive(Default)]
pub struct State {
    /// What is typed to be said in the chat on screen.
    says: TextEdit,
    /// The side somebody looks at that there is no reply on yet.
    wants: Option<Side>,
    /// What is written to the Co-Creator about the last reply, and what goes along.
    giving: Option<TextEdit>,
    with: Option<With>,
    /// Who the next chat is to be with.
    next: Option<Setup>,
    seek: TextEdit,
    /// The chat on screen, and how many takes its last reply had.
    seen: Option<(Arc<str>, usize)>,
}

impl State {
    fn with(&self) -> With {
        // What a reply took is a line or two. A prompt can be longer than the whole conversation, and
        // the Co-Creator knows most of it already.
        self.with.unwrap_or(With { numbers: true, ..With::default() })
    }
}

impl App {
    fn try_out(&mut self, what: Try) -> u64 {
        self.work(Work::Try(what))
    }

    /// Forgets what was about another chat, or about another reply.
    pub(super) fn tend_bench(&mut self, session: &Session) {
        let Some(trials) = &session.trials else { return };
        let now = trials.list.get(trials.at).map(|line| (Arc::clone(&line.id), trials.ran.len()));
        if self.cocreator.bench.seen != now {
            let state = &mut self.cocreator.bench;
            (state.wants, state.giving, state.seen) = (None, None, now);
        }
    }

    fn say_on_bench(&mut self, tx: &mut Tx) {
        let Some(trials) = self.trials() else { return };
        let words = self.cocreator.bench.says.text.trim().to_owned();
        if words.is_empty() || trials.running.is_some() || trials.blocked.is_some() {
            return;
        }
        if trials.list.is_empty() {
            self.try_out(Try::Begin(Setup::clone(&trials.usual)));
        }
        controls::refill(&mut self.cocreator.bench.says, "");
        self.try_out(Try::Say(words));
        self.to_the_end_of_bench(tx);
    }

    fn trials(&self) -> Option<Arc<Trials>> {
        self.session().and_then(|session| session.trials.clone())
    }

    fn to_the_end_of_bench(&self, tx: &mut Tx) {
        if let Some(line) = self.trials().and_then(|trials| trials.list.get(trials.at).map(|line| line.id.clone())) {
            tx.scroll_to_bottom_instant(page(&line));
        }
    }

    /// Shows the reply on this side, or that there is none.
    fn turn_side(&mut self, side: Side) {
        let Some(trials) = self.trials() else { return };
        self.cocreator.bench.giving = None;
        match trials.ran.iter().rposition(|ran| ran.side == side) {
            Some(take) => {
                self.cocreator.bench.wants = None;
                self.try_out(Try::Take(take));
            }
            None => self.cocreator.bench.wants = Some(side),
        }
    }

    fn run_side(&mut self, side: Side, tx: &mut Tx) {
        self.cocreator.bench.wants = None;
        self.try_out(Try::Run(side));
        self.to_the_end_of_bench(tx);
    }

    fn give_reply(&mut self, tx: &mut Tx) {
        let Some(note) = self.cocreator.bench.giving.take() else { return };
        let with = self.cocreator.bench.with();
        self.to_the_end_of_talk(tx);
        self.try_out(Try::Give { note: note.text.trim().to_owned(), with });
        self.cocreator.front = Front::Talk;
    }

    /// Opens the sheet on which somebody says who the next chat is with.
    pub fn plan_test(&mut self, tx: &mut Tx) {
        if self.popup == Some(Popup::NewTest) {
            self.popup = None;
            return;
        }
        let Some(trials) = self.trials() else { return };
        let last = trials.setup.as_ref().unwrap_or(&trials.usual);
        // Which greeting it begins with is seen in the chat itself.
        self.cocreator.bench.next = Some(Setup { greeting: 0, ..Setup::clone(last) });
        controls::refill(&mut self.cocreator.bench.seek, "");
        self.popup = Some(Popup::NewTest);
        tx.focus_when_shown(WHOM, false);
    }

    fn begin_test(&mut self) {
        self.popup = None;
        if let Some(setup) = self.cocreator.bench.next.take() {
            self.try_out(Try::Begin(setup));
        }
    }

    fn change_test(&mut self, change: impl FnOnce(&mut Setup)) {
        if let Some(setup) = &mut self.cocreator.bench.next {
            change(setup);
        }
    }

    fn remove_test(&mut self, n: usize) {
        if self.cocreator.armed == Some(Armed::Trial(n)) {
            self.disarm_creation();
            self.try_out(Try::Remove(n));
        } else {
            self.cocreator.armed = Some(Armed::Trial(n));
        }
    }
}

fn page(trial: &str) -> String {
    format!("bench {trial}")
}

pub fn view(app: &App, session: &Arc<Session>, ground: Ground, tall: f32) -> El {
    let theme = &app.look.theme;
    let width = ground.bench;
    let whole = col().key("bench").w(width).h_full().pt(ground.above).pb(super::BELOW);
    let Some(trials) = &session.trials else { return whole };
    let switch = (ground.talk > 0.0 && ground.card == 0.0).then(|| super::preset::sides(true, theme));
    let head = match switch {
        Some(switch) => row().w_full().h(super::HEADING).mb(12.0).items_center().gap(12.0).child(switch),
        None => row().w_full().h(super::HEADING).items_baseline().gap(10.0).child(super::heading("Bench", theme)),
    };
    let head = head.child(model(trials, theme));
    let chat = trials.chat.as_ref().filter(|chat| !chat.rows.is_empty() || chat.live.is_some());
    let said = match chat {
        Some(chat) => conversation(app, trials, chat, width),
        None => nothing(trials, theme),
    };
    let asked = trials.asked.as_ref().map(|asked| wish(asked, trials, theme));
    whole
        .child(head)
        .child(chats(app, trials, theme))
        .child(said)
        .children(trouble(trials, theme))
        .children(asked)
        .child(composer(app, trials, tall))
}

/// Which model answers here, to pick another.
fn model(trials: &Trials, theme: &Theme) -> El {
    let name = trials.model.as_ref().map_or("Choose a model", |model| &*model.name);
    let ink = if trials.model.is_some() { theme.muted } else { theme.accent };
    row()
        .key("bench model")
        .shrink()
        .min_w(0.0)
        .items_center()
        .gap(4.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label(format!("{name}. The model for the bench"))
        .help("The model that answers here. Without one of its own it is your chats’")
        .on_press(|app: &mut App, tx: &mut Tx| app.choose_model(Job::Bench, tx))
        .child(text(name).font(body(13.0, 400.0)).color(ink).group_color(theme.text).truncate().shrink().min_w(0.0))
        .child(icon(&icons::CHEVRON_DOWN, 13.0, theme.faint).group_color(theme.text))
}

/// The chats there are, and the way to begin another.
fn chats(app: &App, trials: &Trials, theme: &Theme) -> El {
    let several = trials.list.len() > 1;
    let chats = trials.list.iter().enumerate().map(|(n, line)| one(app, line, n, n == trials.at, several, theme));
    let chats: Vec<El> = chats.collect();
    let new = pill(theme)
        .key(NEW)
        .pl(11.0)
        .pr(15.0)
        .expanded(app.popup == Some(Popup::NewTest))
        .label_static("New test")
        .on_press(|app: &mut App, tx: &mut Tx| app.plan_test(tx))
        .child(icon(&icons::PLUS, 14.0, theme.soft))
        .child(text("New test").font(body(13.5, 500.0)).color(theme.text).nowrap());
    row().w_full().flex_wrap().items_center().gap(6.0).children(chats).child(new)
}

fn pill(theme: &Theme) -> El {
    row()
        .h(34.0)
        .items_center()
        .gap(8.0)
        .radius(17.0)
        .border(1.0, theme.line_strong)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
}

fn one(app: &App, line: &Line, n: usize, here: bool, several: bool, theme: &Theme) -> El {
    let name = text(&*line.who.name).font(body(13.5, 500.0)).truncate().shrink().min_w(0.0);
    let state = if line.writing {
        Some(dots(app.still.get(), theme.accent))
    } else {
        // What it says was written before something was changed.
        line.behind.then(|| el().size(6.0, 6.0).radius(3.0).fill(theme.accent))
    };
    let armed = app.cocreator.armed == Some(Armed::Trial(n));
    let removes = here.then(|| {
        let label = if armed { "Click again to remove this test" } else { "Remove this test" };
        let button = row().key("remove").h(20.0).center().radius(10.0).cursor(Cursor::Pointer).label_static(label);
        let button = button.fill(theme.solid.alpha(1.0));
        let button = if armed {
            let words = text("Click again").font(body(11.5, 500.0)).color(theme.danger).nowrap();
            button.px(9.0).border(1.0, theme.danger_line).child(words)
        } else {
            let button = button.w(20.0).border(1.0, theme.line_strong).child(icon(&icons::CLOSE, 11.0, theme.soft));
            button.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK)
        };
        // At its corner, so that the name has all of the room.
        let button = button.pin(Some(-6.0), Some(-6.0), None, None);
        disarms(button.on_press(move |app: &mut App, _: &mut Tx| app.remove_test(n)), App::disarm_creation)
    });
    let chip = pill(theme)
        .key(format!("test {}", line.id))
        .max_w(200.0)
        .pl(3.0)
        .pr(14.0)
        .role("tab")
        .checked(here)
        .label(line.who.name.clone())
        .on_press(move |app: &mut App, _: &mut Tx| _ = app.try_out(Try::Show(n)))
        .child(tile(theme, &line.who, 28.0, 14.0, 13.0))
        .child(name.color(if here { theme.text } else { theme.soft }))
        .children(state)
        .children(removes);
    // One alone needs no sign that it is the one.
    if here && several { chip.fill(theme.accent_soft).border(1.0, theme.accent_line) } else { chip }
}

/// Before anything is tried.
fn nothing(trials: &Trials, theme: &Theme) -> El {
    let font = TextStyle { line_height: 26.0, tracking: -0.3, ..display(19.0, 650.0) };
    let (title, about) = if trials.list.is_empty() {
        (
            "Try it out",
            "Say something below, and somebody answers with the preset as it is here. Your chats don’t change.",
        )
    } else {
        ("Say something", "They have no greeting, so you begin.")
    };
    let title = text(title).font(font).color(theme.muted);
    let about = text(about).font(TextStyle { line_height: 20.0, ..body(13.5, 400.0) }).color(theme.faint);
    let about = about.wrap().align(Align::Center).max_w(270.0);
    col().w_full().grow(1.0).min_h(0.0).center().gap(6.0).child(title).child(about)
}

/// What was said, and what can be done with the last of it.
fn conversation(app: &App, trials: &Trials, chat: &Arc<Transcript>, width: f32) -> El {
    let theme = &app.look.theme;
    let state = &app.cocreator.bench;
    let live = chat.live.as_ref();
    let mut rows = Vec::new();
    let last = chat.rows.len().checked_sub(1).filter(|_| live.is_none());
    for (n, said) in chat.rows.iter().enumerate() {
        let is_last = last == Some(n);
        if is_last && !said.yours {
            rows.extend(both_sides(app, trials, theme));
        }
        if is_last && !trials.ran.is_empty() && state.wants.is_some() {
            rows.extend(state.wants.map(|side| not_yet(side, theme)));
        } else {
            rows.push(message(said, width, None, theme).key(format!("said {}", said.id)));
        }
        if is_last {
            rows.extend(after(app, trials, chat, said, width));
        }
    }
    if let Some(live) = live {
        rows.extend(both_sides(app, trials, theme));
        if let Some(said) = &live.row {
            let waits = (live.stage != Stage::Writing).then(|| match live.stage {
                Stage::Thinking => "Thinking",
                _ => "Waiting",
            });
            rows.push(message(said, width, Some((waits, app.still.get())), theme).key(format!("said {}", said.id)));
        }
    }
    let page = col().key(page(&chat.chat)).w_full().grow(1.0).min_h(0.0).pt(16.0).pb(16.0);
    let page = page.mt(6.0).scroll(ScrollSpec { stick_bottom: true });
    page.child(col().w_full().gap(APART).children(rows)).clip_fade_linear(0.0, 18.0, 0.0, 18.0)
}

/// Something that was said, on its side. `writing` is what somebody waits for in it.
fn message(said: &Row, width: f32, writing: Option<(Option<&'static str>, bool)>, theme: &Theme) -> El {
    let voice = Voice::new(&said.speaker.colors.speech, said.yours, theme);
    let texts = Cell::new(0);
    let mut setting = Setting::card(theme, PROSE.size, LEADING, &texts).even(9.0);
    setting.pen.voice = &voice;
    (setting.growing, setting.color) = (writing.is_some(), theme.text);
    let blocks: Vec<_> = said.pieces.iter().flat_map(|piece| piece.iter().cloned()).collect();
    if said.yours {
        let most = width * 0.84;
        // A short one is as wide as its words.
        let words = if let [markdown::Block::Paragraph(_)] = &blocks[..] {
            let words = text(&*said.text).font(PROSE).color(theme.text).wrap().wrap_anywhere();
            selectable(words, theme).max_w(most - 2.0 * BUBBLE[0])
        } else {
            let inner = most - 2.0 * BUBBLE[0];
            col().w(inner).children(setting.draw(&blocks, After::Else(0.0), true, inner))
        };
        let bubble = el().px(BUBBLE[0]).py(BUBBLE[1]).radius(18.0).fill(theme.character.at(0.27, 0.025, 0.9));
        return row().w_full().justify_end().child(bubble.child(words));
    }
    let who = said.speaker.portrait.as_deref();
    let face = face(theme, who, &said.name, false, Size { across: FACE, letter: 14.0 });
    let aura = &said.speaker.colors.aura;
    let ink = if aura.is_empty() { theme.text } else { tint(aura).at(0.8, 0.14, 1.0) };
    let name = text(&*said.name).font(TextStyle { line_height: 18.0, ..display(15.0, 650.0) }).color(ink).truncate();
    let inner = width - FACE - BESIDE;
    let words = setting.draw(&blocks, After::Else(0.0), true, inner);
    let waits = writing.and_then(|(waits, still)| waits.map(|waits| (waits, still))).map(|(waits, still)| {
        let words = text(waits).font(body(13.5, 500.0)).color(theme.muted).nowrap();
        row().h(24.0).items_center().gap(9.0).child(dots(still, theme.accent)).child(words)
    });
    let is_waiting = waits.is_some();
    let words = col().w_full().children((!is_waiting).then(|| col().w_full().children(words))).children(waits);
    let said = col().grow(1.0).min_w(0.0).gap(4.0).child(name).child(words);
    row().w_full().gap(BESIDE).child(el().pt(2.0).child(face)).child(said)
}

/// The switch between what was said before the changes and with them, once there are any.
fn both_sides(app: &App, trials: &Trials, theme: &Theme) -> Option<El> {
    if !trials.changed || (trials.ran.is_empty() && trials.running.is_none()) {
        return None;
    }
    let side = side(app, trials);
    let one = |name: &'static str, on: Side| {
        let here = side == on;
        let ink = if here { theme.accent } else { theme.muted };
        let words = text(name).font(body(13.5, 600.0)).color(ink).truncate();
        let one = row().key(name).grow(1.0).flex_basis(0.0).h(34.0).center().px(8.0).radius(17.0).role("radio");
        let one = one.checked(here).label_static(name).child(words);
        let one = if here { one.fill(theme.accent_soft) } else { one.hover_fill(theme.hover) };
        let one = one.hover_motion(QUICK, QUICK);
        if trials.running.is_some() {
            return one.cursor(Cursor::Default);
        };
        one.cursor(Cursor::Pointer).on_press(move |app: &mut App, _: &mut Tx| app.turn_side(on))
    };
    let both = row().key("both sides").w_full().padding(3.0).radius(20.0).border(1.0, theme.line_strong);
    let both = both.role("radiogroup").label_static("Which preset it was written with");
    Some(both.child(one("Before the changes", Side::There)).child(one("With them", Side::Here)))
}

/// The side that is shown.
fn side(app: &App, trials: &Trials) -> Side {
    let shown = trials.ran.get(trials.showing).map_or(Side::Here, |ran| ran.side);
    trials.running.or(app.cocreator.bench.wants).unwrap_or(shown)
}

/// In place of a reply on a side that has none.
fn not_yet(side: Side, theme: &Theme) -> El {
    let words = match side {
        Side::Here => "The same message, with what is changed now. Nobody has answered it that way yet.",
        Side::There => "The same message, with the preset as it was. Nobody has answered it that way yet.",
    };
    let font = TextStyle { line_height: 20.0, ..body(13.5, 400.0) };
    let words = text(words).font(font).color(theme.muted).wrap().w_full();
    let run = small(&icons::PLAY, "Run", theme).on_press(move |app: &mut App, tx: &mut Tx| app.run_side(side, tx));
    col().key("not yet").w_full().gap(12.0).child(words).child(row().child(run))
}

/// A small button in the page's colour.
fn small(sign: &'static rune::Icon, label: &'static str, theme: &Theme) -> El {
    row()
        .key(label)
        .h(40.0)
        .items_center()
        .gap(9.0)
        .pl(17.0)
        .pr(21.0)
        .radius(20.0)
        .fill(theme.accent)
        .hover_brightness(1.06)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(icon(sign, 14.0, theme.accent_ink))
        .child(text(label).font(body(14.5, 600.0)).color(theme.accent_ink).nowrap())
}

/// Under the last thing that was said: once more, to the Co-Creator, or from the beginning.
fn after(app: &App, trials: &Trials, chat: &Transcript, said: &Row, width: f32) -> Vec<El> {
    let theme = &app.look.theme;
    let state = &app.cocreator.bench;
    let begun = chat.rows.iter().any(|row| row.yours);
    let line = row().w_full().flex_wrap().items_center().gap(16.0).ml(-1.0);
    if !begun {
        // Its greeting can be another one until somebody has answered it.
        let takes = (said.swipes > 1).then(|| swipes(said.swipe, said.swipes, (0..said.swipes).collect(), theme));
        return takes.into_iter().map(|takes| line.clone().child(takes)).collect();
    }
    if said.yours {
        let again = bare(&icons::REFRESH, "Get a reply", theme);
        return vec![line.child(again.on_press(|app: &mut App, tx: &mut Tx| app.run_side(Side::Here, tx)))];
    }
    if state.wants.is_some() {
        return Vec::new();
    }
    let side = side(app, trials);
    let shown = trials.ran.get(trials.showing);
    let behind = shown.is_some_and(|ran| !ran.current).then(|| {
        let words = text("Written before the last change.").font(body(13.0, 400.0)).color(theme.muted).nowrap();
        row().w_full().items_center().gap(8.0).child(el().size(6.0, 6.0).radius(3.0).fill(theme.accent)).child(words)
    });
    if let Some(note) = &state.giving {
        return behind.into_iter().chain([giving(note, state.with(), trials, theme)]).collect();
    }
    let mine: Vec<usize> = (0..trials.ran.len()).filter(|take| trials.ran[*take].side == side).collect();
    let at = mine.iter().position(|take| *take == trials.showing).unwrap_or_default();
    let takes = (mine.len() > 1).then(|| swipes(at, mine.len(), mine, theme));
    let again =
        bare(&icons::REFRESH, "Run again", theme).on_press(move |app: &mut App, tx: &mut Tx| app.run_side(side, tx));
    let give = if trials.given { "Sent to the Co-Creator" } else { "Send to the Co-Creator" };
    let give = bare(&icons::SPARKLES, give, theme).key("give it").on_press(|app: &mut App, tx: &mut Tx| {
        app.cocreator.bench.giving = Some(TextEdit::default());
        tx.focus_when_shown(NOTE, false);
    });
    let over = bare(&icons::RESTORE, "Start over", theme)
        .help("The same people from the beginning, as a test of its own")
        .on_press(|app: &mut App, _: &mut Tx| _ = app.try_out(Try::Over));
    let _ = width;
    let line = line.children(takes).child(again).child(give).child(over);
    behind.into_iter().chain([line]).collect()
}

/// The arrows between several takes, and which of them is shown. `all` are their numbers.
fn swipes(at: usize, count: usize, all: Vec<usize>, theme: &Theme) -> El {
    let arrow = |sign, label: &'static str, to: Option<usize>| {
        let button = el().key(label).size(26.0, 26.0).center().radius(8.0).label_static(label);
        let button = button.child(icon(sign, icons::SMALL, if to.is_some() { theme.soft } else { theme.faint }));
        match to {
            Some(to) => button
                .hover_fill(theme.hover)
                .cursor(Cursor::Pointer)
                .on_press(move |app: &mut App, _: &mut Tx| _ = app.try_out(Try::Take(to))),
            None => button.disabled(true).opacity(0.5),
        }
    };
    let before = at.checked_sub(1).and_then(|at| all.get(at)).copied();
    let count = text(format!("{} of {count}", at + 1)).font(body(12.5, 400.0)).color(theme.muted);
    row()
        .key("takes")
        .items_center()
        .gap(3.0)
        .ml(-6.0)
        .child(arrow(&icons::CHEVRON_LEFT, "The one before", before))
        .child(count.nowrap())
        .child(arrow(&icons::CHEVRON_RIGHT, "The next one", all.get(at + 1).copied()))
}

/// What goes to the Co-Creator with a reply.
fn giving(note: &TextEdit, with: With, trials: &Trials, theme: &Theme) -> El {
    let field = text_input(note, PROSE)
        .key(NOTE)
        .w_full()
        .min_w(0.0)
        .wrap_anywhere()
        .color(theme.text)
        .placeholder("What about it?", theme.faint)
        .caret(theme.accent, theme.selection)
        .spellcheck(theme.spells)
        .no_focus_ring()
        .label_static("What to tell the Co-Creator about it")
        .on_edit_opt(|app: &mut App| app.cocreator.bench.giving.as_mut())
        .on_submit(|app: &mut App, tx: &mut Tx| app.give_reply(tx));
    let part = |name: &'static str, on: bool, turn: fn(&mut With)| {
        chip(name, on, theme).preserve_focus_on_press(true).on_press(move |app: &mut App, _: &mut Tx| {
            let mut with = app.cocreator.bench.with();
            turn(&mut with);
            app.cocreator.bench.with = Some(with);
        })
    };
    let prompt = trials.kept.then(|| part("The whole prompt", with.prompt, |with| with.prompt = !with.prompt));
    let parts = row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(6.0)
        .child(part("What it took", with.numbers, |with| with.numbers = !with.numbers))
        .child(part("The chat before it", with.chat, |with| with.chat = !with.chat))
        .children(prompt);
    let cancel = words("Cancel", body(13.5, 500.0), theme.muted).cursor(Cursor::Pointer);
    let cancel = cancel.on_press(|app: &mut App, _: &mut Tx| app.cocreator.bench.giving = None);
    let send = small(&icons::SPARKLES, "Send", theme).h(36.0);
    let send = send.on_press(|app: &mut App, tx: &mut Tx| app.give_reply(tx));
    let foot = row().w_full().items_center().justify_end().gap(16.0).child(cancel).child(send);
    col()
        .key("giving")
        .w_full()
        .gap(12.0)
        .padding(14.0)
        .radius(18.0)
        .fill(theme.background.alpha(0.72))
        .border(1.0, theme.accent_line)
        .on_escape(|app: &mut App, _: &mut Tx| app.cocreator.bench.giving = None)
        .child(field)
        .child(parts)
        .child(foot)
}

/// Why something couldn't be tried.
fn trouble(trials: &Trials, theme: &Theme) -> Option<El> {
    let failed = trials.chat.as_ref().and_then(|chat| chat.trouble.as_deref());
    let choose = (failed.is_none() && trials.model.is_none()).then(|| {
        let choose = words("Choose a model", body(13.0, 600.0), theme.accent).cursor(Cursor::Pointer);
        choose.on_press(|app: &mut App, tx: &mut Tx| app.choose_model(Job::Bench, tx))
    });
    let none = choose.is_some().then_some("The bench has no model yet.");
    let why = failed.or(none).or(trials.blocked.as_deref())?;
    let why = text(why).font(TextStyle { line_height: 19.0, ..body(13.0, 400.0) }).color(theme.soft).wrap();
    let line = row().key("trouble").role("alert").w_full().items_center().gap(9.0).mb(10.0).px(13.0).py(9.0);
    let line = line.radius(14.0).fill(theme.danger_soft).border(1.0, theme.danger_line);
    let why = why.wrap_anywhere().grow(1.0).min_w(0.0);
    Some(line.child(icon(&icons::ALERT, icons::SMALL, theme.danger)).child(why).children(choose))
}

/// A test the Co-Creator would like to see.
fn wish(asked: &Asked, trials: &Trials, theme: &Theme) -> El {
    let Asked { line, test, more } = asked;
    let line = *line;
    let title = if *more == 0 {
        "The Co-Creator would like to try".to_owned()
    } else {
        format!("The Co-Creator would like to try · {more} more")
    };
    let title = row()
        .items_center()
        .gap(9.0)
        .child(icon(&icons::SPARKLES, 14.0, theme.accent))
        .child(text(title).font(body(13.0, 600.0)).color(theme.accent).truncate().shrink().min_w(0.0));
    let says = text(format!("“{}”", test.message.trim())).font(TextStyle { line_height: 21.0, ..body(14.5, 600.0) });
    let says = says.color(theme.text).wrap().wrap_anywhere().w_full();
    let small_print = TextStyle { line_height: 19.0, ..body(13.0, 400.0) };
    let why = (!test.why.trim().is_empty())
        .then(|| text(test.why.trim()).font(small_print).color(theme.muted).wrap().wrap_anywhere().w_full());
    let ready = trials.running.is_none() && trials.blocked.is_none();
    let run = small(&icons::PLAY, "Run", theme);
    let run = if ready {
        run.help(if test.restart || trials.list.is_empty() { "In a chat of its own" } else { "In the chat above" })
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.try_out(Try::Asked { line, run: true });
                app.to_the_end_of_bench(tx);
            })
    } else {
        controls::off(run)
    };
    let no = row()
        .key("No, thanks")
        .h(40.0)
        .items_center()
        .px(17.0)
        .radius(20.0)
        .border(1.0, theme.line_strong)
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("No, thanks")
        .on_press(move |app: &mut App, _: &mut Tx| _ = app.try_out(Try::Asked { line, run: false }))
        .child(text("No, thanks").font(body(14.0, 500.0)).color(theme.text).nowrap());
    let words = scrolls(col().key("the wish").w_full().max_h(150.0).gap(5.0).child(says).children(why), theme);
    col()
        .key("wish")
        .w_full()
        .mb(10.0)
        .gap(10.0)
        .px(16.0)
        .pt(13.0)
        .pb(16.0)
        .radius(20.0)
        .fill(theme.background.alpha(0.72))
        .border(1.0, theme.line_strong)
        .child(title)
        .child(words)
        .child(row().items_center().gap(8.0).child(run).child(no))
}

/// Where somebody writes what they say in it.
fn composer(app: &App, trials: &Trials, tall: f32) -> El {
    let theme = &app.look.theme;
    let edit = &app.cocreator.bench.says;
    let who = trials.setup.as_ref().unwrap_or(&trials.usual).persona.as_deref();
    let who = who.and_then(|id| app.view.desk.personas.iter().find(|one| *one.id == *id));
    let hint = match who {
        Some(who) => format!("Write as {}", who.who.name),
        None => "Say something".into(),
    };
    let field = text_input(edit, PROSE)
        .key(SAY)
        .w_full()
        .min_w(0.0)
        .wrap_anywhere()
        .color(theme.text)
        .placeholder(hint, theme.faint)
        .caret(theme.accent, theme.selection)
        .spans(inked(&edit.text, &Voice::Plain, None, theme))
        .spellcheck(theme.spells)
        .no_focus_ring()
        .label_static("What you say on the bench")
        .on_edit(|app: &mut App| &mut app.cocreator.bench.says)
        .on_submit(|app: &mut App, tx: &mut Tx| app.say_on_bench(tx));
    let field = col().grow(1.0).min_w(0.0).max_h(0.2 * tall).scroll(ScrollSpec { stick_bottom: false }).child(field);
    let round = el().key("say it here").size(34.0, 34.0).center().radius(17.0).cursor(Cursor::Pointer);
    let round = round.preserve_focus_on_press(true).hover_motion(QUICK, QUICK);
    let empty = edit.text.trim().is_empty() || trials.blocked.is_some();
    let round = if trials.running.is_some() {
        let round = round.border(1.0, theme.accent_line).hover_fill(theme.accent_soft).label_static("Stop the reply");
        let round = round.on_press(|app: &mut App, _: &mut Tx| _ = app.try_out(Try::Stop));
        round.child(icon(&icons::STOP, 13.0, theme.accent))
    } else {
        let round = round.fill(theme.accent).label_static("Say it").child(icon(&icons::SEND, 15.0, theme.accent_ink));
        if empty {
            round.opacity(0.35).disabled(true).cursor(Cursor::Default)
        } else {
            let glow = Shadow { y: 5.0, blur: 14.0, spread: -7.0, color: theme.accent, ..Shadow::default() };
            round.box_shadow(glow).on_press(|app: &mut App, tx: &mut Tx| app.say_on_bench(tx))
        }
    };
    row()
        .key("bench composer")
        .w_full()
        .items_end()
        .gap(8.0)
        .pl(17.0)
        .pr(6.0)
        .py(6.0)
        .radius(23.0)
        .fill(theme.background.alpha(0.72))
        .border(1.0, theme.line)
        .focus_within_ring(1.0, -1.0, theme.accent_line)
        .on_press(|_: &mut App, tx: &mut Tx| tx.focus(SAY, false))
        .cursor(Cursor::Text)
        .child(el().grow(1.0).min_w(0.0).py(5.5).child(field.w_full()))
        .child(round)
        .instant_changes()
}

/// A test the model would like to see run, where it asked for it.
pub fn proposed(app: &App, test: &Arc<Test>, theme: &Theme) -> El {
    let trials = app.trials();
    let waits = trials.is_some_and(|trials| trials.asked.as_ref().is_some_and(|asked| *asked.test == **test));
    let words = if waits { "Has a test for you on the bench" } else { "Had a test for the bench" };
    let line = row()
        .key("on the bench")
        .items_center()
        .gap(7.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label_static(words)
        .on_press(|app: &mut App, _: &mut Tx| app.cocreator.front = Front::Bench)
        .child(icon(&icons::PLAY, icons::SMALL, theme.accent))
        .child(text(words).font(body(13.0, 500.0)).color(theme.soft).group_color(theme.text).nowrap());
    row().child(line)
}

/// Who the next chat is with: which card, played by whom, with which lore.
fn sheet(app: &App, trials: &Trials, setup: &Setup) -> El {
    let theme = &app.look.theme;
    let state = &app.cocreator.bench;
    let looks_for = state.seek.text.trim().to_lowercase();
    let fits = |person: &&Arc<Person>| looks_for.is_empty() || person.who.name.to_lowercase().contains(&looks_for);
    // Whoever it was with last comes first, and stays there while somebody picks.
    let usual = trials.setup.as_ref().unwrap_or(&trials.usual).card.as_deref();
    let mut found: Vec<&Arc<Person>> = app.view.people.iter().filter(fits).collect();
    found.sort_by_key(|person| usual != Some(&*person.card));
    found.truncate(MOST);
    let field = seek(&state.seek, WHOM, "Try it with", "Try it with …".into(), theme)
        .on_edit(|app: &mut App| &mut app.cocreator.bench.seek)
        .on_submit(|app: &mut App, _: &mut Tx| app.begin_test());
    let one = |key: String, name: String, picture: El, card: Option<String>| {
        let here = setup.card == card;
        let line = row()
            .key(key)
            .w_full()
            .items_center()
            .gap(11.0)
            .px(8.0)
            .py(5.0)
            .radius(12.0)
            .cursor(Cursor::Pointer)
            .role("option")
            .checked(here)
            .label(name.clone())
            .on_press(move |app: &mut App, _: &mut Tx| app.change_test(|setup| setup.card.clone_from(&card)))
            .child(picture)
            .child(text(name).font(body(14.0, 500.0)).color(theme.text).truncate().grow(1.0).min_w(0.0))
            .children(here.then(|| icon(&icons::CHECK, 14.0, theme.accent)));
        if here { line.fill(theme.accent_soft) } else { line.hover_fill(theme.hover) }
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
    };
    let people = found.into_iter().map(|person| {
        let name = person.who.name.clone();
        one(
            format!("with {}", person.card),
            name,
            tile(theme, &person.who, 30.0, 9.0, 13.0),
            Some(person.card.to_string()),
        )
    });
    let nobody = looks_for.is_empty().then(|| {
        let sign = el().size(30.0, 30.0).center().radius(9.0).fill(theme.raised);
        one("with nobody".into(), "No card".into(), sign.child(icon(&icons::SLIDERS, 14.0, theme.muted)), None)
    });
    let list = col().key("whom").w_full().max_h(210.0).role("listbox").label_static("Cards");
    let mut people: Vec<El> = people.collect();
    let second = people.len().min(1);
    people.splice(second..second, nobody);
    let list = scrolls(list.children(people), theme);

    let label = |words: &'static str| text(words).font(body(12.0, 600.0)).color(theme.muted).nowrap().px(8.0);
    let chips = |label: El, chips: Vec<El>| {
        let chips = row().w_full().flex_wrap().gap(6.0).px(8.0).children(chips);
        col().w_full().gap(7.0).child(label).child(scrolls(col().w_full().max_h(96.0).child(chips), theme))
    };
    let you = |name: String, id: Option<String>| {
        let on = setup.persona == id;
        chip(name, on, theme).on_press(move |app: &mut App, _: &mut Tx| {
            app.change_test(|setup| setup.persona.clone_from(&id));
        })
    };
    let personas = app.view.desk.personas.iter().map(|one| {
        let name = match &one.label {
            Some(label) => format!("{} · {label}", one.who.name),
            None => one.who.name.clone(),
        };
        you(name, Some(one.id.to_string()))
    });
    let personas = std::iter::once(you("Nobody".into(), None)).chain(personas).collect();
    let books: Vec<El> = app
        .view
        .desk
        .books
        .iter()
        .map(|book| {
            let (name, on) = (book.clone(), setup.books.contains(book));
            chip(book.clone(), on, theme).on_press(move |app: &mut App, _: &mut Tx| {
                app.change_test(|setup| {
                    if on { setup.books.retain(|book| *book != name) } else { setup.books.push(name.clone()) }
                });
            })
        })
        .collect();
    let books = (!books.is_empty()).then(|| chips(label("Lorebooks, besides their own"), books));
    let scripts = (!app.view.rules.scripts.is_empty()).then(|| {
        let on = setup.scripts;
        let switch = small_switch(on, theme).label_static("Run your regex scripts");
        let switch = switch.on_press(move |app: &mut App, _: &mut Tx| app.change_test(|setup| setup.scripts = !on));
        let words = text("Run your regex scripts").font(body(13.5, 400.0)).color(theme.soft);
        row().w_full().items_center().justify_between().px(8.0).child(words).child(switch)
    });
    let start = small(&icons::PLAY, "Start", theme).on_press(|app: &mut App, _: &mut Tx| app.begin_test());
    popup::sheet(theme, 350.0, 12.0)
        .gap(12.0)
        .role("dialog")
        .label_static("New test")
        .child(row().w_full().child(sought(field, theme)))
        .child(list)
        .child(chips(label("You are"), personas))
        .children(books)
        .children(scripts)
        .child(row().w_full().justify_end().child(start))
}

/// The sheet, while it is open.
pub fn over(app: &App) -> Option<El> {
    let setup = app.cocreator.bench.next.as_ref().filter(|_| app.popup == Some(Popup::NewTest))?;
    let trials = app.trials()?;
    Some(popup::beside(sheet(app, &trials, setup), NEW, At::Bottom, Align::End, 8.0))
}

/// As if somebody had done this on the bench, for pictures of it.
#[cfg(any(debug_assertions, test))]
impl App {
    pub fn begin_giving(&mut self, note: &str) {
        self.cocreator.bench.giving = Some(TextEdit::new(note));
    }

    pub fn show_bench(&mut self) {
        self.cocreator.front = Front::Bench;
    }
}
