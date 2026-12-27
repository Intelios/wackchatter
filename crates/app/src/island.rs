//! The island: one thing at the top of the window that changes shape.
//!
//! At rest it says who is in the scene and who you are. While a reply is written it says how far
//! that is, and stops it. Opened, it is whatever there is to choose from: a character or a chat, a
//! persona, anything at all. Other chats join it with their portrait while something is written in
//! them, and stay with a dot once there is something new to read. What just happened is told in a
//! pill under it, for a moment. The tools fold out beside it while the pointer is there.

mod arena;
mod cast;
mod find;
mod model;
mod options;
mod others;
mod persona;
mod recap;
mod search;
mod session;
mod studio;
mod wings;
mod writing;

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::Arc;

use rune::{
    Anim, AnimExt, Color, Cursor, Curve, Cx, Easing, Effect, El, Icon, Live as Bound, LiveRegion, Shadow, TextStyle,
    Transition, Tx, col, el, oklcha, row, text,
};
use wackchatter_engine::memory::{Recap, Remembered};
use wackchatter_engine::{Command, Library, Retell, View};
use wackchatter_library::Job;

pub use self::model::level;
pub use self::options::{armed, count};
pub use self::others::ring;

use self::cast::Cast;
use self::find::Find;
pub use self::find::Marks;
use self::model::{Models, Wants};
use self::options::face_of;
use self::search::Search;
use self::wings::{Place, Wings};
use self::writing::{Doing, Telling};
use crate::app::{App, timers};
use crate::controls::QUICK;
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::margin::{Tool, glides};
use crate::popup::{Pane, Popup};
use crate::theme::{GLIDE, Theme, body, display};

/// Above it, and how tall it is until it is opened.
const ABOVE: f32 = 12.0;
const HEIGHT: f32 = 50.0;
/// How it goes from one shape to the next.
const MORPH: Anim = Anim::new(Curve::tween(0.6, GLIDE));
/// Where the buttons that close, hide and zoom the window end, with a little room after them. They stay as
/// large as they are when everything else is drawn larger.
const CLEAR: f32 = 92.0;
/// From the other side of the window.
const EDGE: f32 = 12.0;
/// How far in from the page's edges something beside it stands.
const IN: f32 = 20.0;
/// In a window narrower than this it shows faces and signs, and leaves out what they are called.
const SNUG: f32 = 1120.0;
/// How long a notice is there to be read, in seconds.
const NOTICE: f64 = 3.2;
/// How long it takes to be out of sight again.
const LEAVES: f64 = 0.6;

/// What the island shows. All of it lies on top of each other, so that one can fade into the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Rest,
    Writing,
    /// Somebody looks for words in the chat.
    Finding,
    Open(Pane),
}

impl Shape {
    fn of(app: &App) -> Self {
        let chat = app.view.chat.as_ref();
        match app.popup {
            // Without a chat there is nobody to say anything about.
            Some(Popup::Island(Pane::Cast)) if chat.is_none() => Self::Rest,
            Some(Popup::Island(Pane::Room)) if app.session().is_none() => Self::Rest,
            Some(Popup::Island(Pane::Changes)) if app.crafted().is_none() => Self::Rest,
            Some(Popup::Island(Pane::Pool | Pane::Entrant)) if !app.is_in_arena() => Self::Rest,
            Some(Popup::Island(pane)) => Self::Open(pane),
            _ if app.island.find.open && chat.is_some() => Self::Finding,
            _ if chat.is_some_and(|chat| Doing::of(chat, app.view.recap.as_deref()).is_some()) => Self::Writing,
            _ => Self::Rest,
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Rest => "island at rest",
            Self::Writing => "island writing",
            Self::Finding => "island finding",
            Self::Open(Pane::Cast) => "island of chats",
            Self::Open(Pane::Persona) => "island of personas",
            Self::Open(Pane::Model(_)) => "island of models",
            Self::Open(Pane::Search) => "island of everything",
            Self::Open(Pane::Recap) => "island of what happened",
            Self::Open(Pane::Sessions) => "island of sessions",
            Self::Open(Pane::Room) => "island of room",
            Self::Open(Pane::Changes) => "island of changes",
            Self::Open(Pane::Pool) => "island of the pool",
            Self::Open(Pane::Entrant) => "island of models for the pool",
        }
    }

    const fn is_open(self) -> bool {
        matches!(self, Self::Open(_))
    }
}

/// Where in the window there is room for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    window: f32,
    /// How much of it the buttons at its start take.
    clear: f32,
    /// Where the chat's part of the window begins, and how wide that is.
    left: f32,
    room: f32,
    /// How far the wings reach out on either side.
    wings: [f32; 2],
    /// What else stands there.
    taken: [f32; 2],
}

impl Stand {
    /// How far from the window's edges something at either end of the page's top stands.
    pub fn ends(&self) -> [f32; 2] {
        [self.clear.max(self.left + IN), self.window - self.left - self.room + IN]
    }

    /// Whether the wings have room beside something this wide.
    fn seats(&self, wide: f32) -> bool {
        let [before, after] = self.beside();
        self.clear + before + wide + after + EDGE <= self.window
    }

    fn beside(&self) -> [f32; 2] {
        [0, 1].map(|side| self.wings[side] + self.taken[side])
    }

    /// How far beside the middle of the chat something this wide stands. The wings have their room
    /// whether they are out or not: whatever is under the pointer never moves because of them.
    fn aside(&self, wide: f32) -> f32 {
        let [before, after] = if self.seats(wide) { self.beside() } else { self.taken };
        let middle = self.left + (self.room - wide) / 2.0;
        middle.min(self.window - EDGE - after - wide).max(self.clear + before) - middle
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
    cast: Cast,
    models: Models,
    search: Search,
    pub find: Find,
    /// Where the caret was before it opened.
    from: Option<String>,
    /// Other chats that something goes on in, in the order they joined.
    others: Vec<Arc<str>>,
    /// What just happened, and until when that is told.
    notice: Option<Notice>,
    until: Option<f64>,
    /// When it is out of sight, on its way back.
    leaves: Option<f64>,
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
            cast: Cast::default(),
            models: Models::default(),
            search: Search::default(),
            find: Find::default(),
            from: None,
            others: Vec::new(),
            notice: None,
            until: None,
            leaves: None,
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
    /// It was measured before, when it stood here, and moves from here on.
    known: Cell<Option<Stand>>,
}

impl Default for Size2 {
    fn default() -> Self {
        let aside = Bound::new([0.0, 0.0]);
        Self { wide: Bound::new(300.0), tall: Bound::new(HEIGHT), aside, known: Cell::new(None) }
    }
}

impl Size2 {
    fn fit(&self, [wide, tall]: [f32; 2], stand: Stand) {
        let before = self.known.replace(Some(stand));
        if before.is_some() {
            self.wide.set(wide);
            self.tall.set(tall);
        } else {
            self.wide.snap(wide);
            self.tall.snap(tall);
        }
        let aside = [stand.aside(wide), 0.0];
        // It goes along with its own size, and with the window at once.
        let _ = if before == Some(stand) { self.aside.set(aside) } else { self.aside.snap(aside) };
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
    title: Cow<'static, str>,
    text: Arc<str>,
    bad: bool,
    /// It is there until somebody has read it.
    stays: bool,
    /// The way to what it is about.
    opens: Option<fn(&mut App, &mut Tx)>,
}

impl Notice {
    pub fn new(sign: &'static Icon, title: impl Into<Cow<'static, str>>, text: impl Into<Arc<str>>) -> Self {
        Self { sign, title: title.into(), text: text.into(), bad: false, stays: false, opens: None }
    }

    /// Leads somewhere when it is pressed.
    pub fn leads(self, opens: Option<fn(&mut App, &mut Tx)>) -> Self {
        Self { opens, ..self }
    }

    /// Some of it went wrong as well.
    fn but(self, why: &Arc<str>) -> Self {
        let title = format!("{} {}", self.title, self.text);
        Self { title: title.into(), ..Self::problem(why) }
    }

    /// Something was written down of the chat, or why nothing was.
    fn remembered(last: &Remembered) -> Option<Self> {
        let Remembered { messages, anew, trouble, .. } = last;
        if let Some(why) = trouble {
            return Some(Self { title: "Summary stopped".into(), ..Self::problem(why) });
        }
        let told = if *anew {
            Self::new(&icons::MEMORY, "Memory rewritten", format!("from {}", count(*messages, "message")))
        } else {
            let of = if *messages == 1 { "message" } else { "messages" };
            Self::new(&icons::MEMORY, format!("Memory +{messages}"), format!("{of} folded in"))
        };
        // One that was stopped before anything came of it is nothing to tell.
        (*messages > 0).then_some(Self { opens: Some(App::show_memory), ..told })
    }

    /// Somebody asked what happened, and went on before they were told.
    fn retold(recap: &Recap) -> Option<Self> {
        let told = match recap.ended.as_ref()? {
            Ok(()) => Self::new(&icons::REWIND, "Previously on…", "the recap is written"),
            Err(why) => Self { bad: true, ..Self::new(&icons::ALERT, "The recap stopped", Arc::clone(why)) },
        };
        Some(Self { opens: Some(|app, tx| app.open_island(Pane::Recap, tx)), ..told })
    }

    /// So many chats went on in version 3 since the library was copied from there.
    fn fetched(chats: usize) -> Self {
        Self::new(&icons::REFRESH, "From WackChatter 3", format!("{} brought over", count(chats, "chat")))
    }

    pub fn copied() -> Self {
        Self::new(&icons::COPY, "Copied", "")
    }

    fn failed() -> Self {
        Self { bad: true, ..Self::new(&icons::ALERT, "Reply failed", "see the chat for what happened") }
    }

    /// The provider failed, and is asked again without anybody having to do anything.
    fn again(why: &Arc<str>) -> Self {
        Self::new(&icons::REFRESH, "Trying again", Arc::clone(why))
    }

    pub fn problem(why: &Arc<str>) -> Self {
        Self { bad: true, stays: true, ..Self::new(&icons::ALERT, "", Arc::clone(why)) }
    }
}

impl App {
    /// Says what just happened, in place of whatever was said before.
    pub fn tell(&mut self, notice: Notice, now: f64) {
        self.island.until = (!notice.stays).then_some(now + NOTICE);
        self.island.leaves = None;
        self.island.notice = Some(notice);
        self.island.hang(true);
    }

    /// Doesn't say this any more, if that is what is being said.
    pub fn take_back(&mut self, words: &Arc<str>) {
        if self.island.notice.as_ref().is_some_and(|notice| Arc::ptr_eq(&notice.text, words)) {
            self.hush();
        }
    }

    fn hush(&mut self) {
        self.island.until = None;
        self.island.hang(false);
    }

    /// Where there is room for it now.
    pub fn stand(&self) -> Stand {
        let window = self.window.get();
        let (left, room) = self.margin.room(window);
        Stand {
            window,
            clear: CLEAR / self.zoomed.get(),
            left,
            room,
            wings: wings::reach(self),
            taken: wings::taken(self),
        }
    }

    /// Opens it on something, whatever it was open on before.
    pub fn open_island(&mut self, pane: Pane, tx: &Tx) {
        if !matches!(self.popup, Some(Popup::Island(_))) {
            self.island.from = tx.focused().map(str::to_owned);
        }
        self.island.cast = Cast::default();
        self.popup = Some(Popup::Island(pane));
    }

    /// Folds it up again, and puts the caret back where it was.
    pub fn fold_island(&mut self, tx: &mut Tx) {
        let read = self.view.recap.as_ref().is_some_and(|recap| recap.ended.is_some());
        if read && self.popup == Some(Popup::Island(Pane::Recap)) {
            self.send(Command::Recap(Retell::Close));
        }
        self.popup = None;
        if let Some(from) = self.island.from.take() {
            tx.return_focus(from, tx.focus_visible());
        }
    }

    /// Takes in what is different about the chats. `before` is what was shown until now.
    pub fn tend_island(&mut self, before: &View, now: f64) {
        let open = self.view.chat.as_ref();
        let id = open.map(|chat| &chat.chat);
        // Each stays where it is for as long as something goes on there, and a new one comes last.
        let busy: Vec<Arc<str>> = self.busy_elsewhere().map(Arc::from).collect();
        self.island.others.retain(|id| busy.contains(id));
        let new = busy.into_iter().filter(|id| !self.island.others.contains(id)).collect::<Vec<_>>();
        self.island.others.extend(new);
        if let Some(chat) = open {
            self.island.telling.follow(chat, self.view.recap.as_deref(), now);
        }

        let trouble = |view: &View| view.chat.as_ref().and_then(|chat| chat.trouble.clone());
        let same = before.chat.as_ref().map(|chat| &chat.chat) == id;
        let failed = trouble(&self.view).filter(|why| same && trouble(before).as_ref() != Some(why));
        let again = |view: &View| view.chat.as_ref().and_then(|chat| chat.live.as_ref()?.again.clone());
        let again_now = again(&self.view).filter(|next| same && again(before).as_ref() != Some(next));
        let refused = self.view.problem.clone().filter(|why| before.problem.as_ref() != Some(why));
        let last = |view: &View| view.chat.as_ref().and_then(|chat| chat.remembered.clone());
        let remembered = last(&self.view).filter(|next| same && last(before).as_ref() != Some(next));
        let writes = |recap: &&Arc<Recap>| recap.ended.is_none();
        let recap = self.view.recap.as_ref().filter(|recap| {
            let was = before.recap.as_ref().filter(writes).is_some_and(|was| was.number == recap.number);
            was && !writes(recap) && self.popup != Some(Popup::Island(Pane::Recap))
        });
        let retold = recap.and_then(|recap| Notice::retold(recap));
        // Without a library there is no island, and the page says it.
        let arrived = self.view.arrived.as_ref().filter(|now| before.arrived.as_ref() != Some(now));
        let arrived = arrived.map(|arrived| Notice::arrived(arrived));
        let fetched = Some(self.view.safe.fetched).filter(|n| *n > 0 && before.safe.fetched != *n);
        let arrived = arrived.or(fetched.map(Notice::fetched));
        if let Some(why) = refused.filter(|_| matches!(self.view.library, Library::Open(_))) {
            self.tell(arrived.map_or_else(|| Notice::problem(&why), |arrived| arrived.but(&why)), now);
        } else if let Some(arrived) = arrived {
            self.tell(arrived, now);
        } else if failed.is_some() {
            self.tell(Notice::failed(), now);
        } else if let Some(again) = again_now {
            self.tell(Notice::again(&again.why), now);
        } else if let Some(notice) = remembered.and_then(|last| Notice::remembered(&last)).or(retold) {
            self.tell(notice, now);
        }
    }

    /// Moves on what moves by itself, and says whether something else has to be drawn.
    pub fn move_island(&mut self, tx: &mut Tx) -> bool {
        let (now, sees) = (tx.clock(), tx.window_visible());
        let mut changed = self.move_wings(tx);
        if let Some(until) = self.island.until {
            if now >= until {
                self.hush();
            } else {
                tx.wake_at_key(timers::NOTICE, until);
            }
        }
        // Once out of sight it goes altogether, or a screen reader would still find it.
        if self.island.notice.is_some() && self.island.told.seen.get() == 0.0 {
            let gone = *self.island.leaves.get_or_insert(now + LEAVES);
            if now >= gone {
                (self.island.notice, self.island.leaves) = (None, None);
                changed = true;
            } else {
                tx.wake_at_key(timers::NOTICE, gone);
            }
        }
        let chat = self.view.chat.as_ref();
        if let Some(doing) = chat.and_then(|chat| Doing::of(chat, self.view.recap.as_deref())) {
            let (folded, next) = self.island.telling.go_on(&doing, now, &self.look.theme, self.still.get());
            changed |= folded;
            if sees {
                tx.wake_after_key(timers::ISLAND, next);
            }
        }
        changed
    }
}

impl Island {
    /// Where its middle is when it stands here.
    pub fn middle(&self, stand: Stand) -> f32 {
        stand.left + stand.room / 2.0 + stand.aside(self.size.wide.get())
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
    let stand = app.stand();
    let right = stand.window - stand.left - stand.room;
    // As wide as the window, though it stands in the middle of the chat: macOS looks for what is under the pointer
    // only inside of what holds it, and the tools' buttons reach out over the one that is open.
    let anchor = col().pin(Some(0.0), Some(ABOVE), Some(0.0), None).pl(stand.left).pr(right).items_center();
    let anchor = glides(anchor, &app.margin.island);
    if !matches!(app.view.library, Library::Open(_)) {
        return anchor;
    }
    let island = &app.island;
    let shape = Shape::of(app);
    if let Some(size) = cx.layout_size(shape.key()) {
        island.size.fit(size, stand);
    }
    island.opened.set(if shape.is_open() { 1.0 } else { 0.0 });
    app.spread_wings();

    let rest = island.rest.wear(rest(app).key(Shape::Rest.key()), shape == Shape::Rest);
    let writing = writing::view(app, shape == Shape::Writing).key(Shape::Writing.key());
    let writing = island.writing.wear(writing, shape == Shape::Writing);
    let open = match (shape, &app.view.chat) {
        (Shape::Open(Pane::Cast), Some(chat)) => Some(cast::view(app, chat)),
        (Shape::Open(Pane::Persona), _) => Some(persona::view(app)),
        (Shape::Open(Pane::Model(job)), _) => Some(model::view(app, Wants::Job(job), cx)),
        (Shape::Open(Pane::Entrant), _) => Some(model::view(app, Wants::Entrant, cx)),
        (Shape::Open(Pane::Pool), _) => app.view.arena.as_ref().map(|shown| arena::pool(app, shown, cx)),
        (Shape::Open(Pane::Search), _) => Some(search::view(app, cx)),
        (Shape::Finding, _) => Some(morphs(find::view(app))),
        (Shape::Open(Pane::Recap), _) => app.view.recap.as_ref().map(|recap| recap::view(app, recap, cx)),
        (Shape::Open(Pane::Sessions), _) => Some(session::sessions(app)),
        (Shape::Open(Pane::Room), _) => app.session().map(|open| session::room(app, open)),
        (Shape::Open(Pane::Changes), _) => app.crafted().map(|open| studio::changes(app, open, cx.window_height())),
        _ => None,
    };
    let open = open.map(|pane| pane.key(shape.key()));
    let place = |pane: El| col().pin(Some(-ROOM), Some(1.0), Some(-ROOM), None).items_center().child(pane);
    let all = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let radius = if shape.is_open() { 28.0 } else { HEIGHT / 2.0 };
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
        .on_hover_change(|app: &mut App, on, tx| app.visit(Place::Island, on, tx))
        .child(glow)
        .child(surface(theme, radius).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
        .child(all().clip_rounded(radius).children([rest, writing].map(place)).children(open.map(place)))
        // They come out from under the island, and the keyboard gets there after it.
        .children(wings::beside(app, stand).into_iter().map(|wing| wing.paint_order(-1)));
    // An open one is there to be read, and nothing hangs over what is under it.
    let below = (!shape.is_open()).then(|| wings::below(app, stand)).flatten().map(|wing| wing.paint_order(-1));
    let whole = col().items_center().live_offset(island.size.aside.smooth_with(MORPH));
    anchor.child(whole.child(body).children(below).children(notice(app, stand)))
}

/// What the island opens to.
fn pane(wide: f32) -> El {
    let pane = col().w(wide).padding(14.0).gap(10.0);
    morphs(pane.on_escape(|app: &mut App, tx: &mut Tx| app.fold_island(tx)))
}

/// Comes out of the shape before, and goes into the next.
fn morphs(pane: El) -> El {
    let insertion = Effect { scale: 0.94, blur: 4.0, ..Effect::opacity(0.0) };
    let fades = |after: f32| Curve::tween(0.2, Easing::EASE).delay(after);
    pane.transition(Transition { insertion, removal: insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.5, GLIDE), Curve::tween(0.5, GLIDE))
        .transition_opacity_motion(fades(0.07), fades(0.0))
}

/// Who is in the scene and in which chat, who you are, and the way to everything else.
fn rest(app: &App) -> El {
    let theme = &app.look.theme;
    let snug = app.window.get() < SNUG;
    if app.is_crafting() {
        return studio::rest(app, snug);
    }
    if app.is_in_arena() {
        return arena::rest(app);
    }
    let second = TextStyle { line_height: 13.2, ..body(11.5, 400.0) };
    let who = app.view.chat.as_ref().map(|chat| {
        let who = &chat.character;
        let name = TextStyle { line_height: 16.7, ..display(14.5, 650.0) };
        let names = stack(
            text(who.name.as_str()).font(name).color(theme.text).truncate(),
            text(&*chat.title).font(second).color(theme.muted).truncate(),
        );
        opener("chats", Pane::Cast)
            .label_static("Chats")
            .max_w(if snug { 200.0 } else { 280.0 })
            .pl(6.0)
            .pr(10.0)
            .child(face(theme, who.portrait.as_deref(), &who.name, false, Size::SMALL))
            .child(names.shrink())
            .child(icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.muted))
    });
    let who = who.map(|who| row().items_center().gap(4.0).child(who).child(apart()));

    let you = app.somebody();
    let face = match you {
        Some(you) => face_of(&you.who, true, theme),
        None => face(theme, None, "?", true, Size::SMALL),
    };
    let called = you.map_or("No persona", |you| &you.who.name);
    let me = opener("persona switch", Pane::Persona).label_static("Switch persona").px(6.0).child(face);
    let me = if snug {
        me.help(you.map_or_else(|| called.to_owned(), |you| format!("You are {}", you.title())))
    } else {
        let name = TextStyle { line_height: 16.1, ..display(14.0, 650.0) };
        let names = stack(
            text(called).font(name).color(theme.me).truncate(),
            text("Your persona").font(second).color(theme.muted).nowrap(),
        );
        me.max_w(280.0).pr(10.0).child(names.shrink())
    };

    let key = text("⌘K").font(TextStyle { line_height: 16.5, ..body(11.0, 400.0) }).color(theme.muted).nowrap();
    let key = el().px(7.0).py(2.0).radius(6.0).border(1.0, theme.line_strong).child(key);
    let search = row()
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
        .label_static("Search everything")
        .shortcut_hint("⌘K")
        .on_focus_change(|app: &mut App, on, tx| app.visit(Place::Keyboard, on, tx))
        .on_press(|app: &mut App, tx: &mut Tx| app.search(tx))
        .child(icon(&icons::SEARCH, icons::MEDIUM, theme.muted).group_color(theme.text));
    let search = if snug { search.help("Search everything") } else { search.child(key) };
    let whole = row().h(HEIGHT).items_center().gap(4.0).px(6.0);
    if app.is_creating() {
        // Nobody plays anybody here, and it is about the card.
        let who = app.session().map(|open| row().items_center().gap(4.0).child(session::who(app, open, snug)));
        let ring = app.session().map(|open| session::ring(app, open));
        let whole = whole.children(who.map(|who| who.child(apart()))).child(writer(app, Job::Cocreator, snug));
        return whole.child(apart()).child(search).children(ring).children(others::view(app));
    }
    let whole = whole.children(who).child(writer(app, Job::Chat, snug)).child(apart());
    whole.child(me).child(search).children(others::view(app))
}

/// The model that writes here.
fn writer(app: &App, job: Job, snug: bool) -> El {
    let theme = &app.look.theme;
    let name = app.model_at(job).filter(|model| model.connection.is_some()).map(|model| &*model.name);
    let light = if name.is_some() { theme.accent } else { theme.danger };
    let glow = Shadow { blur: 8.0, color: light, ..Shadow::default() };
    let dot = el().w(7.0).h(7.0).radius(3.5).ml(4.0).fill(light).box_shadow(glow);
    let ink = if name.is_some() { theme.text } else { theme.accent };
    let said = text(name.unwrap_or("Choose a model").to_owned());
    let said = said.font(TextStyle { line_height: 16.25, ..body(13.0, 600.0) }).color(ink).truncate();
    let what = TextStyle { line_height: 13.2, ..body(11.5, 400.0) };
    let label = name.map_or_else(|| "Choose a model".to_owned(), |name| format!("Model: {name}. Change it"));
    let (what_, help) = match job {
        Job::Chat => ("Model", "The model writing this chat"),
        _ => ("Co-Creator", "The model the Co-Creators work with"),
    };
    let mut names = [text(what_).font(what).color(theme.muted).nowrap(), said];
    if job != Job::Chat {
        names.reverse();
    }
    row()
        .key("model")
        .h(38.0)
        .max_w(if snug { 150.0 } else { 240.0 })
        .items_center()
        .gap(9.0)
        .px(10.0)
        .radius(19.0)
        .hover_fill(over())
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(label)
        .help(help)
        .on_focus_change(|app: &mut App, on, tx| app.visit(Place::Keyboard, on, tx))
        .on_press(move |app: &mut App, tx: &mut Tx| app.choose_model(job, tx))
        .child(dot)
        .child(col().min_w(0.0).shrink().children(names))
}

/// Two lines of small text.
fn stack(first: El, second: El) -> El {
    col().min_w(0.0).child(first).child(second)
}

/// The line between two parts of it.
fn apart() -> El {
    el().w(1.0).h(22.0).mx(2.0).fill(oklcha(1.0, 0.0, 0.0, 0.1))
}

/// A part of it that opens it on something.
fn opener(key: &'static str, pane: Pane) -> El {
    row()
        .key(key)
        .h(38.0)
        .items_center()
        .gap(9.0)
        .radius(19.0)
        .hover_fill(over())
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .on_focus_change(|app: &mut App, on, tx| app.visit(Place::Keyboard, on, tx))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            if pane == Pane::Persona && app.view.desk.personas.is_empty() {
                // There is nobody to pick yet, and that is where one is made.
                return app.open_tool(Some(Tool::Personas), tx);
            }
            app.open_island(pane, tx);
            // Whoever came by the keyboard goes on with it.
            if tx.press_point().is_none() {
                tx.focus_next_in(Shape::Open(pane).key(), true);
            }
        })
}

/// What just happened.
fn notice(app: &App, stand: Stand) -> Option<El> {
    let (theme, island) = (&app.look.theme, &app.island);
    let Notice { sign, title, text: more, bad, stays, opens } = island.notice.as_ref()?;
    let glide = || Curve::tween(0.55, GLIDE);
    let words = body(13.0, 400.0);
    let bold = TextStyle { weight: 600.0, ..words };
    let title = (!title.is_empty()).then(|| text(&**title).font(bold).color(theme.text).nowrap());
    let dot = (title.is_some() && !more.is_empty()).then(|| text(" · ").font(words).color(theme.soft).nowrap());
    let said = |more: &str| text(more).font(words).color(theme.soft).wrap().wrap_anywhere().shrink().min_w(0.0);
    let more = (!more.is_empty()).then(|| said(more));
    let opens = opens.map(|open| {
        row()
            .key("open what happened")
            .h(28.0)
            .items_center()
            .px(10.0)
            .ml(9.0)
            .radius(14.0)
            .fill(theme.accent_soft)
            .hover_brightness(1.2)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static("Open")
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.hush();
                open(app, tx);
            })
            .child(text("Open").font(body(12.5, 600.0)).color(theme.accent).nowrap())
    });
    let ends = *stays || opens.is_some();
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
        .max_w(f32::min(560.0, stand.room - 24.0))
        .items_center()
        .pl(14.0)
        .pr(if ends { 11.0 } else { 14.0 })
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
        .children(opens)
        .children(close);
    // It is still there on its way out, and nobody means to press it then.
    Some(if ends && island.told.seen.get() > 0.0 { pill } else { pill.inert() })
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
