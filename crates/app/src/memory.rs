//! What is kept of a story once it is longer than a model can read: what the summary of the chat on
//! screen says, how much of the chat is in it, and how the next one is written.

mod coverage;
mod habits;
mod page;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rune::{Color, Cursor, Curve, Cx, El, Live, TextEdit, TextStyle, Tx, col, el, icon as sign, row, text};
use wackchatter_engine::memory::{Kind, Memory as Kept, Recollection, Remembering};
use wackchatter_engine::{Act, Command, Remember, Transcript};

use self::page::Writing;
use crate::app::App;
use crate::controls::{self, QUICK, few, hint, quiet, scrolls, solid};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::island::count;
use crate::margin::{AFTER, BEFORE, Tool};
use crate::theme::{SETTLE, Theme, body, mono};

/// What a summary can be, by name.
const KINDS: [(Kind, &str); 3] = [(Kind::Summary, "Summary"), (Kind::Nexus, "Nexus"), (Kind::Nothing, "Off")];
const BUSY: &str = "Wait for the reply to finish";

/// What somebody is doing with it.
pub struct Memory {
    /// The last setting that was changed here ([`App::heard`]).
    sent: u64,
    /// The chat that all of this is about.
    chat: Option<Arc<str>>,
    /// The earlier version somebody looks at, by its place among all of them. 0 is what counts now.
    version: usize,
    /// What is different from the version before is lit up. `glows` is how often a new one came in
    /// while somebody looked.
    changes: bool,
    glows: u32,
    /// The last one that ended, by its number.
    ended: Option<u64>,
    /// What somebody writes in it. It waits there when they go elsewhere.
    writing: Option<Writing>,
    /// Where the pointer is on the line of messages, and how long that is.
    pointed: Option<[f32; 2]>,
    /// Another press brings the version back that is shown.
    sure: bool,
    unfolded: HashSet<&'static str>,
    /// What is in the field of each number, and the field somebody types in.
    numbers: HashMap<&'static str, TextEdit>,
    typing: Option<&'static str>,
    template: TextEdit,
    /// How much of it is written by now.
    share: Live<f32>,
    /// What a model is told to do, while somebody changes that.
    prompt: Option<TextEdit>,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            sent: 0,
            chat: None,
            version: 0,
            changes: false,
            glows: 0,
            ended: None,
            writing: None,
            pointed: None,
            sure: false,
            unfolded: HashSet::new(),
            numbers: HashMap::new(),
            typing: None,
            template: TextEdit::default(),
            share: Live::new(0.0),
            prompt: None,
        }
    }
}

impl App {
    fn remember(&self, what: Remember) {
        self.act(Act::Remember(what));
    }

    /// Opens it on what the last summary changed.
    pub fn show_memory(&mut self, tx: &mut Tx) {
        self.popup = None;
        self.open_tool(Some(Tool::Memory), tx);
        self.memory.changes = true;
        self.memory.glows += 1;
    }

    /// Has the memory of the chat on screen read, for as long as somebody looks.
    pub fn begin_memory(&mut self) {
        self.memory.chat = None;
        self.send(Command::Memory(true));
        self.tend_memory();
    }

    pub fn leave_memory(&mut self) {
        if let Some(field) = self.memory.typing.take() {
            self.take_habit(field, None);
        }
        let left = std::mem::take(&mut self.memory);
        self.memory.writing = left.writing;
        self.send(Command::Memory(false));
    }

    /// Takes in what became of it.
    pub fn tend_memory(&mut self) {
        if self.margin.tool != Some(Tool::Memory) {
            return;
        }
        let chat = self.view.chat.clone();
        let state = &mut self.memory;
        let last = chat.as_ref().and_then(|chat| chat.remembered.clone());
        let number = last.as_ref().map(|last| last.number);
        let id = chat.as_ref().map(|chat| Arc::clone(&chat.chat));
        if state.chat != id {
            (state.chat, state.ended) = (id, number);
            (state.version, state.changes, state.sure, state.pointed) = (0, false, false, None);
        } else if state.ended != number {
            state.ended = number;
            if last.is_some_and(|last| last.trouble.is_none() && last.messages > 0) {
                // What it wrote lights up.
                (state.version, state.changes) = (0, true);
                state.glows += 1;
            }
        }
        let versions = self.view.memory.as_ref().map_or(0, |memory| memory.versions.len());
        if state.version >= versions {
            state.version = 0;
        }
        self.tend_habits();
    }

    fn turn_version(&mut self, version: usize) {
        (self.memory.version, self.memory.sure) = (version, false);
    }

    /// Brings back the version that is shown, the second time somebody asks for it.
    fn bring_back(&mut self) {
        self.memory.sure = !self.memory.sure;
        if let (false, Some(before)) = (self.memory.sure, self.memory.version.checked_sub(1)) {
            self.remember(Remember::BringBack(before));
            self.turn_version(0);
        }
    }

    fn turn_memory_fold(&mut self, fold: &'static str) {
        if !self.memory.unfolded.remove(fold) {
            self.memory.unfolded.insert(fold);
        }
    }

    /// Whether what the last summary changed is lit up.
    #[cfg(test)]
    pub fn lights_memory(&self) -> bool {
        self.memory.changes
    }

    /// For the pictures of it.
    #[cfg(any(debug_assertions, test))]
    pub fn unfold_memory(&mut self, folds: &[&'static str], changes: bool) {
        self.memory.unfolded.extend(folds);
        self.memory.changes = changes;
    }
}

/// What is said under its name.
pub fn about(app: &App) -> String {
    let chat = app.view.chat.as_ref();
    chat.map_or_else(|| "What a chat keeps once it is long".into(), |chat| format!("Story memory for “{}”", chat.title))
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    if let Some(prompt) = &app.memory.prompt {
        return habits::prompt(app, prompt, cx.window_height());
    }
    let theme = &app.look.theme;
    let page = |inside: El| {
        let page = inside.key("memory").w_full().gap(16.0).pt(8.0).pr(AFTER).pb(60.0).pl(BEFORE);
        scrolls(page, theme)
    };
    let (chat, kept) = (app.view.chat.as_ref(), app.view.memory.as_deref());
    let kept = kept.filter(|kept| chat.is_some_and(|chat| chat.chat == kept.chat));
    if chat.is_some() && kept.is_none() {
        // It is there in a moment.
        return page(col());
    }
    let kind = kept.map_or(app.view.desk.habits.starts, |kept| kept.kind);
    let kinds = KINDS.map(|(one, name)| (name, one == kind));
    let kinds = few("Story memory for this chat", kinds, theme, |app, n, _| app.remember(Remember::With(KINDS[n].0)));
    let kinds = match chat {
        Some(_) => kinds,
        None => controls::off(kinds).help("Open a chat to choose its memory"),
    };
    let whole = col().child(row().w_full().child(kinds));
    let whole = match (chat, kept) {
        (Some(chat), Some(kept)) if kind == Kind::Summary => summary(app, chat, kept, whole),
        (Some(_), Some(_)) if kind == Kind::Nexus => {
            let later = "Nexus comes to WackChatter 4 later. What it knows of this chat stays in the chat’s file, and \
                         nothing of it goes into the prompt until then.";
            whole.child(hint(later, theme))
        }
        _ => whole,
    };
    page(whole.child(habits::view(app, kind)))
}

/// The summary: how much of the chat is in it, what can be done with it, and what it says.
fn summary(app: &App, chat: &Transcript, kept: &Kept, whole: El) -> El {
    let theme = &app.look.theme;
    let state = &app.memory;
    let running = chat.remembering;
    let busy = chat.live.is_some();
    let blocked = kept.blocked.as_deref();
    let trouble = chat.remembered.as_ref().and_then(|last| last.trouble.as_deref()).or(blocked);
    let trouble = trouble.filter(|_| running.is_none()).map(|why| {
        let font = TextStyle { line_height: 17.4, ..body(12.0, 400.0) };
        text(why).key("trouble").font(font).color(theme.danger).wrap().mt(-6.0).role("alert").selectable(true)
    });
    let version = kept.versions.get(state.version).filter(|_| state.version > 0);
    let shown = version.or_else(|| kept.versions.first());
    let earlier = kept.versions.len() > 1;
    whole
        .children(coverage::view(app, chat, &kept.covers))
        .child(acts(app, kept, running, busy))
        .children(trouble)
        .children(version.map(|version| looked_at(app, version, running.is_some())))
        .children(shown.map(|shown| page::view(app, shown, version.is_none(), running.is_some())))
        .children(earlier.then(|| versions(app, &kept.versions)))
}

/// What can be done with it.
fn acts(app: &App, kept: &Kept, running: Option<Remembering>, busy: bool) -> El {
    let theme = &app.look.theme;
    let covers = &kept.covers;
    let why = kept.blocked.as_deref().or(busy.then_some(BUSY));
    let mono = |words: String, ink: Color| text(words).font(mono(11.0)).color(ink.alpha(0.75 * ink.a)).nowrap();
    let update = match running {
        Some(Remembering { done, of }) => {
            let share = done as f32 / of.max(1) as f32;
            app.memory.share.set(share);
            let grows = app.memory.share.smooth_with(Curve::tween(0.3, SETTLE));
            let bar = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert();
            let bar = bar.child(el().w_full().h_full().origin(0.0, 0.5).live_w_frac(grows).fill(theme.accent_soft));
            pill(theme.raised)
                .key("stop the memory")
                .clip_rounded(15.0)
                .border(1.0, theme.accent_line)
                .label_static("Stop")
                .cursor(Cursor::Pointer)
                .on_press(|app: &mut App, _: &mut Tx| app.remember(Remember::Stop))
                .child(bar)
                .child(sign(&icons::STOP, 14.0).color(theme.text))
                .child(said("Stop", theme.text))
                .child(mono(format!("{} of {}", grouped(done as u64), grouped(of as u64)), theme.text))
        }
        None => {
            let why = why.or((covers.fresh == 0).then_some("Nothing new to fold in"));
            let ink = if why.is_some() { theme.faint } else { theme.accent_ink };
            let button = pill(if why.is_some() { theme.raised } else { theme.accent })
                .key("update the memory")
                .label_static("Update")
                .child(icon(&icons::SPARK, icons::SMALL, ink))
                .child(said("Update", ink))
                .children((covers.fresh > 0).then(|| mono(grouped(covers.fresh as u64), ink)));
            let help = || format!("Fold in {}", count(covers.fresh, "new message"));
            let button = button.help(why.map_or_else(help, str::to_owned));
            if why.is_some() {
                button.disabled(true)
            } else {
                button
                    .cursor(Cursor::Pointer)
                    .hover_brightness(1.06)
                    .on_press(|app: &mut App, _: &mut Tx| app.remember(Remember::Update))
            }
        }
    };
    let ghost = |label: &'static str, sign, help: String, there: bool, what: Remember| {
        let button = quiet(sign, label, theme.muted, theme).key(label).help(help);
        if there {
            button.on_press(move |app: &mut App, _: &mut Tx| app.remember(what.clone()))
        } else {
            button.disabled(true).opacity(0.4).cursor(Cursor::Default)
        }
    };
    let idle = running.is_none();
    let since = |changed: usize| {
        let have = if changed == 1 { "message has" } else { "messages have" };
        format!("{} summarised {have} changed since. Rewrite reads everything again.", grouped(changed as u64))
    };
    let again = match (why, covers.changed) {
        (Some(why), _) => why.to_owned(),
        (None, 0) => "Start over from the first message".into(),
        (None, changed) => since(changed),
    };
    let any = !covers.ticks.is_empty();
    let rewrite = ghost("Rewrite", &icons::REFRESH, again, idle && why.is_none() && any, Remember::Anew);
    let earlier = kept.versions.len() > 1;
    let before = "Bring back the version before".to_owned();
    let undo = ghost("Undo", &icons::RESTORE, before, idle && earlier, Remember::Undo);
    let changes = (earlier && idle && app.memory.version == 0).then(|| {
        let on = app.memory.changes;
        let ink = if on { theme.text } else { theme.muted };
        let button = row()
            .key("changes")
            .h(30.0)
            .items_center()
            .px(12.0)
            .radius(15.0)
            .border(1.0, if on { theme.accent_line } else { theme.line })
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static("Changes")
            .checked(on)
            .help("Light up what the last run added or changed")
            .on_press(|app: &mut App, _: &mut Tx| app.memory.changes = !app.memory.changes)
            .child(text("Changes").font(body(12.5, 400.0)).color(ink).nowrap());
        if on { button.fill(theme.accent_soft) } else { button.hover_fill(theme.hover) }
    });
    let apart = el().key("apart").grow(1.0);
    let row = row().w_full().flex_wrap().items_center().gap(6.0).child(update).child(rewrite).child(undo);
    row.child(apart).children(changes)
}

fn pill(fill: Color) -> El {
    row().h(30.0).items_center().gap(6.0).px(14.0).radius(15.0).fill(fill).hover_motion(QUICK, QUICK)
}

fn said(words: &'static str, ink: Color) -> El {
    text(words).font(body(12.5, 600.0)).color(ink).nowrap()
}

/// Which earlier version is shown, and the ways back.
fn looked_at(app: &App, version: &Recollection, running: bool) -> El {
    let theme = &app.look.theme;
    let holds =
        version.holds.map(|holds| text(count(holds, "message")).font(mono(10.5)).color(theme.muted).nowrap().ml(8.0));
    let when = text(written(app, version)).font(body(13.0, 400.0)).color(theme.text).nowrap();
    let label = if app.memory.sure { "Restore? Click again" } else { "Restore" };
    let restore = if app.memory.sure {
        words(label, theme.danger, theme).fill(theme.danger_soft).border(1.0, theme.danger_line)
    } else {
        words(label, theme.muted, theme)
    };
    let restore = controls::disarms(restore, |app| app.memory.sure = false).key("restore");
    let restore = if running {
        restore.disabled(true).opacity(0.4)
    } else {
        restore.on_press(|app: &mut App, _: &mut Tx| app.bring_back())
    };
    let back = words("Back to now", theme.muted, theme).on_press(|app: &mut App, _: &mut Tx| app.turn_version(0));
    row()
        .key("looked at")
        .w_full()
        .items_center()
        .gap(8.0)
        .padding(8.0)
        .pl(14.0)
        .radius(12.0)
        .fill(theme.accent_soft)
        .border(1.0, theme.accent_line)
        .child(row().grow(1.0).min_w(0.0).items_baseline().child(when).children(holds))
        .child(restore)
        .child(back)
}

/// A thin pill without a sign.
fn words(label: &'static str, ink: Color, theme: &Theme) -> El {
    row()
        .h(30.0)
        .items_center()
        .px(12.0)
        .radius(15.0)
        .border(1.0, theme.line)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(text(label).font(body(12.5, 400.0)).color(ink).group_color(theme.text).nowrap())
}

/// What counts now, and what counted before that.
fn versions(app: &App, all: &[Recollection]) -> El {
    let theme = &app.look.theme;
    let rows = all.iter().enumerate().map(|(n, version)| {
        let here = app.memory.version == n;
        let when = if n == 0 { "Now".to_owned() } else { written(app, version) };
        let dot = el().w(7.0).h(7.0).mx(3.5).radius(3.5);
        let dot = if n == 0 { dot.fill(theme.accent) } else { dot.border(1.0, theme.muted) };
        let holds = version.holds.map(|holds| count(holds, "message")).unwrap_or_default();
        let row = row()
            .key(format!("version {n}"))
            .h(34.0)
            .mx(-8.0)
            .px(8.0)
            .items_center()
            .gap(10.0)
            .radius(10.0)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label(format!("{when}, {holds}"))
            .checked(here)
            .on_press(move |app: &mut App, _: &mut Tx| app.turn_version(n))
            .child(dot)
            .child(text(when).font(body(13.0, 400.0)).color(theme.soft).nowrap().grow(1.0).min_w(0.0))
            .child(text(holds).font(mono(10.5)).color(theme.faint).nowrap());
        if here { row.fill(theme.accent_soft) } else { row.hover_fill(theme.hover) }
    });
    let head = text("VERSIONS").font(TextStyle { tracking: 0.8, ..mono(10.0) }).color(theme.faint).nowrap();
    col().key("versions").w_full().gap(8.0).child(head).child(col().w_full().gap(2.0).children(rows))
}

/// When a version was written, as short as that can be said now.
fn written(app: &App, version: &Recollection) -> String {
    version.written.and_then(|at| app.dates.borrow().ago(at)).unwrap_or_else(|| "Earlier".into())
}

/// What ends it when somebody writes, with what they wrote or without it.
fn ends(
    theme: &Theme,
    running: bool,
    cancel: impl Fn(&mut App, &mut Tx) + 'static,
    done: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let all = solid("Done", theme.accent, theme.accent_ink);
    // It waits, and keeps what was written.
    let all = if running { controls::off(all).help("Wait for the memory to finish.") } else { all.on_press(done) };
    row().w_full().justify_end().gap(6.0).child(words("Cancel", theme.muted, theme).on_press(cancel)).child(all)
}
