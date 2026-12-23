//! The island: one thing at the top of the window that changes shape.
//!
//! At rest it says who is in the scene. While a reply is written it says how far that is, and stops
//! it. Opened, it is the list of chats. Other chats join it with their portrait while something is
//! written in them, and stay with a dot once there is something new to read. What just happened is
//! told in a pill under it, for a moment. The tools fold out beside it while the pointer is there.

mod chats;
mod others;
mod wings;
mod writing;

use std::cell::Cell;
use std::sync::Arc;

use rune::{
    Anim, AnimExt, Color, Cursor, Curve, Cx, Easing, El, Icon, Live as Bound, LiveRegion, Shadow, TextStyle, Tx, col,
    el, oklcha, row, text,
};
use wackchatter_engine::{State, Transcript, View};

use self::wings::{Place, Wings};
use self::writing::Telling;
use crate::app::{App, timers};
use crate::controls::QUICK;
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::margin::glides;
use crate::popup::Popup;
use crate::theme::{GLIDE, Theme, body, display};

/// Above it, and how tall it is until it is opened.
const ABOVE: f32 = 12.0;
const HEIGHT: f32 = 50.0;
/// How it goes from one shape to the next.
const MORPH: Anim = Anim::new(Curve::tween(0.6, GLIDE));
/// Where the buttons that close, hide and zoom the window end, with a little room after them.
const CLEAR: f32 = 92.0;
/// How long a notice is there to be read, in seconds.
const NOTICE: f64 = 3.2;

/// What the island shows. All of it lies on top of each other, so that one can fade into the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Rest,
    Writing,
    Chats,
}

impl Shape {
    fn of(app: &App, chat: &Transcript) -> Self {
        match app.popup {
            Some(Popup::Chats) => Self::Chats,
            _ if chat.live.is_some() => Self::Writing,
            _ => Self::Rest,
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Rest => "island at rest",
            Self::Writing => "island writing",
            Self::Chats => "island of chats",
        }
    }
}

pub struct Island {
    /// How large it is, on its way to the size of what it shows.
    size: Size2,
    rest: Shown,
    writing: Shown,
    opened: Bound<f32>,
    wings: Wings,
    telling: Telling,
    /// Other chats that something goes on in, in the order they joined.
    others: Vec<Arc<str>>,
    /// What just happened, and until when that is told.
    notice: Option<Notice>,
    until: Option<f64>,
    told: Shown,
    drop: Bound<[f32; 2]>,
}

impl Default for Island {
    fn default() -> Self {
        Self {
            size: Size2::default(),
            rest: Shown::default(),
            writing: Shown::default(),
            opened: Bound::new(0.0),
            wings: Wings::default(),
            telling: Telling::default(),
            others: Vec::new(),
            notice: None,
            until: None,
            told: Shown::default(),
            drop: Bound::new([0.0, 0.0]),
        }
    }
}

/// A size that is measured where it is drawn.
struct Size2 {
    wide: Bound<f32>,
    tall: Bound<f32>,
    /// How far it stands beside the middle.
    aside: Bound<[f32; 2]>,
    /// It was measured before, in this much room, and moves from here on.
    known: Cell<Option<f32>>,
}

impl Default for Size2 {
    fn default() -> Self {
        let aside = Bound::new([0.0, 0.0]);
        Self { wide: Bound::new(300.0), tall: Bound::new(HEIGHT), aside, known: Cell::new(None) }
    }
}

impl Size2 {
    fn fit(&self, [wide, tall]: [f32; 2], room: f32) {
        let before = self.known.replace(Some(room));
        if before.is_some() {
            self.wide.set(wide);
            self.tall.set(tall);
        } else {
            self.wide.snap(wide);
            self.tall.snap(tall);
        }
        let aside = [self.aside(room), 0.0];
        // It goes along with its own size, and with the window at once.
        let _ = if before == Some(room) { self.aside.set(aside) } else { self.aside.snap(aside) };
    }

    /// With little room it would lie over the buttons that close the window.
    fn aside(&self, room: f32) -> f32 {
        (CLEAR - (room - self.wide.get()) / 2.0).max(0.0)
    }
}

/// How much of something is seen that comes and goes in place.
struct Shown {
    seen: Bound<f32>,
    size: Bound<f32>,
    blur: Bound<f32>,
}

impl Default for Shown {
    fn default() -> Self {
        Self { seen: Bound::new(0.0), size: Bound::new(1.0), blur: Bound::new(0.0) }
    }
}

impl Shown {
    fn show(&self, on: bool, small: f32, blur: f32) {
        self.seen.set(if on { 1.0 } else { 0.0 });
        self.size.set(if on { 1.0 } else { small });
        self.blur.set(if on { 0.0 } else { blur });
    }

    /// One of the island's shapes. The next one waits for a moment, for the last to go.
    fn wear(&self, pane: El, on: bool) -> El {
        self.show(on, 0.94, 6.0);
        let after = if on { 0.07 } else { 0.0 };
        let pane = pane
            .live_opacity(self.seen.smooth_with(Curve::tween(0.2, Easing::EASE).delay(after)))
            .live_scale(self.size.smooth_with(Curve::tween(0.5, GLIDE)))
            .live_blur(self.blur.smooth_with(Curve::tween(0.25, Easing::EASE).delay(after)));
        if on { pane } else { pane.inert().a11y_hidden() }
    }
}

/// Something that just happened.
#[derive(Clone, Debug)]
pub struct Notice {
    sign: &'static Icon,
    /// In bold, before the rest.
    title: &'static str,
    text: Arc<str>,
    bad: bool,
    /// It is there until somebody has read it.
    stays: bool,
}

impl Notice {
    pub fn copied() -> Self {
        Self { sign: &icons::COPY, title: "Copied", text: "".into(), bad: false, stays: false }
    }

    fn failed() -> Self {
        let text = "see the chat for what happened".into();
        Self { sign: &icons::ALERT, title: "Reply failed", text, bad: true, stays: false }
    }

    /// The provider failed, and is asked again without anybody having to do anything.
    fn again(why: &Arc<str>) -> Self {
        Self { sign: &icons::REFRESH, title: "Trying again", text: Arc::clone(why), bad: false, stays: false }
    }

    pub fn problem(why: &Arc<str>) -> Self {
        Self { sign: &icons::ALERT, title: "", text: Arc::clone(why), bad: true, stays: true }
    }
}

impl App {
    /// Says what just happened, in place of whatever was said before.
    pub fn tell(&mut self, notice: Notice, now: f64) {
        self.island.until = (!notice.stays).then_some(now + NOTICE);
        self.island.notice = Some(notice);
        self.island.hang(true);
    }

    fn hush(&mut self) {
        self.island.until = None;
        self.island.hang(false);
    }

    /// Takes in what is different about the chats. `before` is what was shown until now.
    pub fn tend_island(&mut self, before: &View, now: f64) {
        let open = self.view.chat.as_ref();
        let id = open.map(|chat| &chat.chat);
        let goes_on = |id_of: &str| {
            let line = self.view.chats.iter().find(|line| line.chat.id == id_of);
            line.is_some_and(|line| line.state != State::Quiet) && id.is_none_or(|id| **id != *id_of)
        };
        let others = &mut self.island.others;
        others.retain(|id| goes_on(id));
        for line in self.view.chats.iter().filter(|line| line.state != State::Quiet && goes_on(&line.chat.id)) {
            if !others.iter().any(|id| **id == *line.chat.id) {
                others.push(line.chat.id.as_str().into());
            }
        }
        if let Some(chat) = open {
            self.island.telling.follow(chat, now);
        }

        let trouble = |view: &View| view.chat.as_ref().and_then(|chat| chat.trouble.clone());
        let same = before.chat.as_ref().map(|chat| &chat.chat) == id;
        let failed = trouble(&self.view).filter(|why| same && trouble(before).as_ref() != Some(why));
        let again = |view: &View| view.chat.as_ref().and_then(|chat| chat.live.as_ref()?.again.clone());
        let again_now = again(&self.view).filter(|next| same && again(before).as_ref() != Some(next));
        let refused = self.view.problem.clone().filter(|why| before.problem.as_ref() != Some(why));
        // Without a chat there is no island, and the page says it.
        if let Some(why) = refused.filter(|_| self.view.chat.is_some()) {
            self.tell(Notice::problem(&why), now);
        } else if failed.is_some() {
            self.tell(Notice::failed(), now);
        } else if let Some(again) = again_now {
            self.tell(Notice::again(&again.why), now);
        }
    }

    /// Moves on what moves by itself, and says whether something else has to be drawn.
    pub fn move_island(&mut self, tx: &mut Tx) -> bool {
        let (now, sees) = (tx.clock(), tx.window_visible());
        let mut changed = false;
        self.move_wings(tx);
        if let Some(until) = self.island.until {
            if now >= until {
                self.hush();
            } else {
                tx.wake_at_key(timers::NOTICE, until);
            }
        }
        if let Some(live) = self.view.chat.as_ref().and_then(|chat| chat.live.as_ref()) {
            let (folded, next) = self.island.telling.go_on(live, now, &self.look.theme, self.still.get());
            changed |= folded;
            if sees {
                tx.wake_after_key(timers::ISLAND, next);
            }
        }
        changed
    }
}

impl Island {
    /// How far beside the middle of this much room it stands.
    pub fn aside(&self, room: f32) -> f32 {
        self.size.aside(room)
    }

    /// Lets the notice come out from under the island, or go back there.
    fn hang(&self, out: bool) {
        self.told.show(out, 0.6, 0.0);
        self.drop.set([0.0, if out { 0.0 } else { -18.0 }]);
    }
}

#[cfg(test)]
impl Island {
    pub fn count(&self) -> Arc<str> {
        self.telling.count()
    }

    /// Whether something that just happened is being told.
    pub fn tells(&self) -> bool {
        self.told.seen.get() > 0.0
    }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    /// More room than any of the shapes needs, so that none is squeezed while the island grows.
    const ROOM: f32 = 400.0;
    let theme = &app.look.theme;
    let window = cx.window_width();
    let room = app.margin.leaves(window);
    let anchor = col().pin(Some(0.0), Some(ABOVE), Some(window - room), None).items_center();
    let anchor = glides(anchor, &app.margin.island);
    let Some(chat) = &app.view.chat else { return anchor };
    let island = &app.island;
    let shape = Shape::of(app, chat);
    if let Some(size) = cx.layout_size(shape.key()) {
        island.size.fit(size, room);
    }
    island.opened.set(if shape == Shape::Chats { 1.0 } else { 0.0 });

    let rest = island.rest.wear(rest(app, chat).key(Shape::Rest.key()), shape == Shape::Rest);
    let writing = writing::view(app, shape == Shape::Writing).key(Shape::Writing.key());
    let writing = island.writing.wear(writing, shape == Shape::Writing);
    let chats = (shape == Shape::Chats).then(|| chats::view(app, chat).key(Shape::Chats.key()));
    let place = |pane: El| col().pin(Some(-ROOM), Some(1.0), Some(-ROOM), None).items_center().child(pane);
    let all = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let radius = if shape == Shape::Chats { 28.0 } else { HEIGHT / 2.0 };
    let glow = all().radius(28.0).box_shadow(shade(30.0, 80.0, -20.0, 0.85)).box_shadow(Shadow {
        blur: 60.0,
        spread: -20.0,
        color: theme.accent_line,
        ..Shadow::default()
    });
    let glow = glow.live_opacity(island.opened.smooth_with(Curve::tween(0.5, Easing::EASE)));
    let body = el()
        .live_width(island.size.wide.smooth_with(MORPH))
        .live_height(island.size.tall.smooth_with(MORPH))
        .live_offset(island.size.aside.smooth_with(MORPH))
        .on_hover_change(|app: &mut App, on, tx| app.visit(Place::Island, on, tx))
        .child(glow)
        .child(surface(theme, radius).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
        .child(all().clip_rounded(radius).children([rest, writing].map(place)).children(chats.map(place)))
        // It comes out from under the island, and the keyboard gets there after it.
        .child(wings::right(app).paint_order(-1));
    anchor.child(body).children(notice(app, room))
}

/// Who is in the scene, and in which chat.
fn rest(app: &App, chat: &Transcript) -> El {
    let theme = &app.look.theme;
    let who = &chat.character;
    let names = stack(
        text(who.name.as_str())
            .font(TextStyle { line_height: 16.7, ..display(14.5, 650.0) })
            .color(theme.text)
            .truncate(),
        text(&*chat.title).font(TextStyle { line_height: 13.2, ..body(11.5, 400.0) }).color(theme.muted).truncate(),
    );
    let button = opener()
        .max_w(280.0)
        .pl(6.0)
        .pr(10.0)
        .child(face(theme, who.portrait.as_deref(), &who.name, false, Size::SMALL))
        .child(names.shrink())
        .child(icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.muted));
    row().h(HEIGHT).items_center().gap(4.0).px(6.0).child(button).children(others::view(app))
}

/// Two lines of small text.
fn stack(first: El, second: El) -> El {
    col().min_w(0.0).child(first).child(second)
}

/// The part of it that opens the list of chats.
fn opener() -> El {
    row()
        .key("chats")
        .h(38.0)
        .items_center()
        .gap(9.0)
        .radius(19.0)
        .hover_fill(over())
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("Chats")
        .on_focus_change(|app: &mut App, on, tx| app.visit(Place::Keyboard, on, tx))
        .on_press(|app: &mut App, _: &mut Tx| app.popup = Some(Popup::Chats))
}

/// What just happened.
fn notice(app: &App, room: f32) -> Option<El> {
    let (theme, island) = (&app.look.theme, &app.island);
    let Notice { sign, title, text: more, bad, stays } = island.notice.as_ref()?;
    let glide = || Curve::tween(0.55, GLIDE);
    let words = body(13.0, 400.0);
    let bold = TextStyle { weight: 600.0, ..words };
    let title = (!title.is_empty()).then(|| text(*title).font(bold).color(theme.text).nowrap());
    let dot = (title.is_some() && !more.is_empty()).then(|| text(" · ").font(words).color(theme.soft).nowrap());
    let said = |more: &str| text(more).font(words).color(theme.soft).wrap().wrap_anywhere().shrink().min_w(0.0);
    let more = (!more.is_empty()).then(|| said(more));
    let close = stays.then(|| {
        el().w(24.0)
            .h(24.0)
            .center()
            .radius(12.0)
            .ml(9.0)
            .hover_group()
            .hover_fill(over())
            .cursor(Cursor::Pointer)
            .label_static("Dismiss")
            .on_press(|app: &mut App, _: &mut Tx| app.hush())
            .child(icon(&icons::CLOSE, icons::TINY, theme.faint).group_color(theme.text))
    });
    let pill = surface(theme, 21.0)
        .key("notice")
        .mt(8.0)
        .min_h(42.0)
        .max_w(f32::min(560.0, room - 24.0))
        .items_center()
        .pl(14.0)
        .pr(if *stays { 11.0 } else { 14.0 })
        .py(6.0)
        .role("status")
        .live_region(LiveRegion::Polite)
        .origin(0.5, 0.0)
        .live_opacity(island.told.seen.smooth_with(Curve::tween(0.25, Easing::EASE)))
        .live_scale(island.told.size.smooth_with(glide()))
        .live_offset(island.drop.smooth_with(glide()))
        .child(icon(sign, icons::MEDIUM, if *bad { theme.danger } else { theme.accent }).mr(9.0))
        .children(title)
        .children(dot)
        .children(more)
        .children(close);
    Some(if *stays { pill } else { pill.inert() })
}

fn shade(y: f32, blur: f32, spread: f32, alpha: f32) -> Shadow {
    Shadow { y, blur, spread, color: oklcha(0.0, 0.0, 0.0, alpha), ..Shadow::default() }
}

/// What it is made of.
fn surface(theme: &Theme, radius: f32) -> El {
    row()
        .radius(radius)
        .fill(theme.island)
        .border(1.0, theme.island_edge)
        .box_shadow(shade(10.0, 30.0, -10.0, 0.7))
        .box_shadow(shade(0.0, 0.0, 1.0, 0.5))
}

/// Behind what the pointer is on.
fn over() -> Color {
    oklcha(1.0, 0.0, 0.0, 0.07)
}
