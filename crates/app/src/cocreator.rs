//! The Co-Creators: a conversation on the left, and on the right the card it is about, every changed
//! word lit where it stands.
//!
//! They are a place of their own, as Home is, in the app's lime. What somebody does there is a
//! [`Work`], and what comes of it is in the next [`Session`].

mod about;
pub mod ask;
mod bench;
mod card;
mod field;
mod find;
pub mod keep;
pub mod learn;
mod lore;
mod preset;
mod setup;
mod side;
mod start;
mod talk;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use rune::{
    Align, Cx, El, FileDialogOptions, Key, KeyEvent, Side as Below, TextEdit, TextStyle, Tx, col, el, row, text,
};
use serde_json::Value;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{Session, Talk};
use wackchatter_engine::{Command, Library, Sit, Work};
use wackchatter_library::PICTURES;
use wackchatter_story::draft::Side;

use crate::app::App;
use crate::controls::few;
use crate::find::Area;
use crate::island::Notice;
use crate::popup::{self, Popup};
use crate::theme::{Theme, display};

#[cfg(any(debug_assertions, test))]
pub use self::card::cuts;
pub use self::field::dots;
pub use self::start::stands;

/// Under the island, beside the page, and under it.
const ABOVE: f32 = 84.0;
const SIDE: [f32; 2] = [40.0, 24.0];
const BELOW: f32 = 24.0;
/// Between the conversation and the card.
const BETWEEN: f32 = 40.0;
/// How wide the conversation is at most and at least, and the share of the page it takes in between.
const TALK: [f32; 2] = [470.0, 330.0];
const SHARE: f32 = 0.36;
/// The widest all of it gets.
const WIDEST: f32 = 1560.0;
/// How wide a card is at most: a text on it is as wide as anybody likes to read one, and nothing is beside it. The
/// conversation has the rest, up to the same.
const CARD: f32 = 816.0;
const CARD_SHARE: f32 = 0.54;
const TALK_TO_CARD: f32 = 744.0;
/// With less room than this there is only one of the two, and a switch over it.
const BOTH: f32 = 860.0;
const SWITCH: f32 = 46.0;
/// With this much there is room for the bench beside a preset as well.
const ALL_THREE: f32 = 1_200.0;
/// Between those, how wide the two at the sides are, and the share of the page they take.
const NEAR: f32 = 24.0;
const TALK_OF_THREE: ([f32; 2], f32) = ([330.0, 430.0], 0.262);
const BENCH: ([f32; 2], f32) = ([340.0, 460.0], 0.284);
/// The line over a preset and over the bench.
const HEADING: f32 = 30.0;

/// What is in front where not all of it has room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Front {
    #[default]
    Talk,
    Draft,
    Bench,
}

/// What somebody has open here, and what they type.
#[derive(Default)]
pub struct Cocreator {
    /// Somebody is here: with a session open or at the list of them.
    pub here: bool,
    /// The last thing the engine was told on the way here. Until then there may still be a chat.
    came: u64,
    /// The session everything below is about.
    session: Option<Arc<str>>,
    /// What is in the fields of the draft, by their places.
    fields: HashMap<Arc<str>, TextEdit>,
    /// The last thing the engine was told about them ([`App::heard`]).
    sent: u64,
    /// Places that say nothing and are there all the same, because somebody means to write there.
    opened: HashSet<Arc<str>>,
    /// The place somebody writes in. It stays while it is empty, too.
    writing: Option<Arc<str>>,
    /// Long texts that somebody reads all of.
    opened_up: HashSet<Arc<str>>,
    /// Places that show what stood there before, too.
    before: HashSet<Arc<str>>,
    /// The greeting that is shown, unless it is the first message.
    greeting: Option<Arc<str>>,
    /// A place somebody was led to, and since when it is lit.
    led: Option<Arc<str>>,
    /// Which version of each thing to keep that was changed here and in the library.
    choices: HashMap<String, Side>,
    /// What another press does for good.
    armed: Option<Armed>,
    /// The card is being saved, and opened in the Studio after that.
    leaves: Option<u64>,
    /// What is written to the Co-Creator, and what was left in the other sessions, there and on the side.
    said: TextEdit,
    left: HashMap<Arc<str>, [TextEdit; 2]>,
    /// Something it was told before, which somebody puts another way.
    rewords: Option<(usize, TextEdit)>,
    /// Thoughts that are unfolded, by their line and their place in it.
    unfolded: HashSet<(usize, usize)>,
    front: Front,
    /// Which sessions are listed: about cards, about presets, or all of them.
    only: Option<Kind>,
    /// The block of a preset that is open, and the last one a model began to write in.
    block: Option<Arc<str>>,
    pen: Option<Arc<str>>,
    /// The block that was on screen when somebody last looked, and whether what was changed in it still
    /// has to come into view.
    shown: Option<String>,
    brings: bool,
    bench: bench::State,
    side: side::State,
    learn: learn::State,
    setup: setup::State,
    /// What is typed to find a card, and as another tag.
    seek: TextEdit,
    tag: TextEdit,
    /// How wide the conversation was drawn.
    width: Cell<f32>,
    /// What the texts of the draft look like, by their places, and what each said when it was read.
    shades: RefCell<HashMap<Box<str>, (u64, field::Shades)>>,
}

/// What another press does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Armed {
    /// Deletes a session.
    Session(Arc<str>),
    /// Goes back to before this turn.
    Back(usize),
    /// Takes something out of the draft.
    Place(Arc<str>),
    Face,
    /// Takes a chat off the bench.
    Trial(usize),
    /// Begins the side chat anew.
    Side,
    /// Throws a set of example cards away.
    Set(Arc<str>),
    /// Throws a preset away that was only there to learn from.
    Reference(String),
}

impl Cocreator {
    /// Goes to another session, and leaves what is written where it is.
    fn turn_to(&mut self, session: Option<&Arc<str>>) {
        let [said, aside] = session.and_then(|id| self.left.remove(id)).unwrap_or_default();
        if let Some(before) = self.session.take() {
            self.left.insert(before, [std::mem::take(&mut self.said), std::mem::take(&mut self.side.says)]);
        }
        *self = Self {
            here: self.here,
            came: self.came,
            session: session.cloned(),
            said,
            side: side::State { says: aside, ..side::State::default() },
            left: std::mem::take(&mut self.left),
            seek: std::mem::take(&mut self.seek),
            width: self.width.clone(),
            only: self.only,
            ..Self::default()
        };
    }
}

impl App {
    /// The session on screen.
    pub fn session(&self) -> Option<&Arc<Session>> {
        let elsewhere = self.view.chat.is_some() || self.studio.here || self.is_for_arena();
        self.view.session.as_ref().filter(|_| !elsewhere)
    }

    /// Whether the Co-Creators are what is on screen.
    pub fn is_creating(&self) -> bool {
        let open = matches!(self.view.library, Library::Open(_));
        let there = self.cocreator.here || self.view.session.is_some() && !self.studio.here;
        open && self.view.chat.is_none() && there && !self.is_for_arena()
    }

    /// Goes to the list of sessions, wherever somebody is.
    pub fn show_sessions(&mut self, tx: &mut Tx) {
        self.list_sessions(None, tx);
    }

    /// Leaves the session on screen for the list it was opened from.
    pub fn back_to_sessions(&mut self, tx: &mut Tx) {
        let kind = self.session().map(|session| session.kind);
        self.list_sessions(self.cocreator.only.filter(|only| kind.is_none_or(|kind| kind == *only)), tx);
    }

    /// The same for one kind of them.
    pub fn list_sessions(&mut self, only: Option<Kind>, tx: &mut Tx) {
        self.cocreator.only = only;
        self.come_to_cocreator(tx);
        if self.view.session.is_some() {
            self.cocreator.came = self.order(Command::Sessions(Sit::Leave));
        }
    }

    fn come_to_cocreator(&mut self, tx: &mut Tx) {
        self.leave_studio();
        self.leave_arena();
        self.fold_island(tx);
        self.popup = None;
        if !self.cocreator.here {
            self.cocreator.here = true;
            self.send(Command::Sessions(Sit::Look));
        }
        if self.margin.tool.is_some() {
            self.open_tool(None, tx);
        }
        if self.view.chat.is_some() {
            self.cocreator.came = self.order(Command::CloseChat);
        }
    }

    /// Begins a session about a new card, or about somebody's.
    pub fn create_card(&mut self, card: Option<String>, tx: &mut Tx) {
        self.come_to_cocreator(tx);
        self.cocreator.came = self.order(Command::Sessions(Sit::Card(card)));
    }

    /// Begins a session about a preset.
    pub fn work_on_preset(&mut self, name: String, tx: &mut Tx) {
        self.come_to_cocreator(tx);
        self.cocreator.came = self.order(Command::Sessions(Sit::Preset(name)));
    }

    pub fn open_session(&mut self, id: &str, tx: &mut Tx) {
        self.come_to_cocreator(tx);
        self.cocreator.came = self.order(Command::Sessions(Sit::Open(id.to_owned())));
    }

    /// Goes back to Home, or to a chat that opens. Whatever is written in a session goes on.
    pub fn leave_cocreator(&mut self) {
        self.cocreator.here = false;
        if self.view.session.is_some() {
            self.cocreator.came = self.order(Command::Sessions(Sit::Leave));
        }
    }

    /// Does something in the session on screen.
    pub fn work(&mut self, work: Work) -> u64 {
        let Some(id) = self.session().map(|session| Arc::clone(&session.id)) else { return 0 };
        self.order(Command::Session { id, work })
    }

    /// The same for something that changes the draft: its fields say what comes of it.
    fn redraft(&mut self, work: Work) {
        self.cocreator.sent = self.work(work);
    }

    /// Takes in what became of the session on screen.
    pub fn tend_session(&mut self) {
        if self.view.chat.is_some() && self.cocreator.here && self.heard(self.cocreator.came) {
            // Somebody went to a chat from here.
            self.cocreator.here = false;
        }
        let session = self.session().cloned();
        let id = session.as_ref().map(|session| &session.id);
        if self.cocreator.session.as_ref() != id {
            self.cocreator.turn_to(id);
            if self.is_creating() {
                self.popup = None;
            }
        }
        let Some(session) = session else { return };
        // Until the engine has heard that somebody left, there still is one.
        self.cocreator.here |= self.heard(self.cocreator.came);
        self.follow_draft(&session, self.heard(self.cocreator.sent));
        self.follow_pen(&session);
        self.come_to_change(&session);
        self.tend_bench(&session);
        let busy = session.live.is_some();
        let asked =
            |turn: usize| session.talk.iter().any(|talk| matches!(talk, Talk::You { turn: n, .. } if *n == turn));
        self.cocreator.rewords = self.cocreator.rewords.take().filter(|(turn, _)| !busy && asked(*turn));
        if session.clashes.is_empty() {
            self.cocreator.choices.clear();
        }
    }

    /// A key that nothing with the keyboard's attention wanted.
    pub fn session_key(&mut self, event: &KeyEvent, _: &mut Tx) -> bool {
        if self.session().is_none() {
            return false;
        }
        match event.key {
            Key::Command('z') if !event.mods.shift => self.redraft(Work::Undo),
            Key::Command('z' | 'Z') => self.redraft(Work::Redo),
            _ => return false,
        }
        true
    }

    /// Whether the fields say what became of everything that was done to the draft.
    #[cfg(test)]
    pub fn follows_draft(&self) -> bool {
        self.heard(self.cocreator.sent)
    }

    fn disarm_creation(&mut self) {
        self.cocreator.armed = None;
    }

    /// Asks for a picture of whoever the card is about.
    fn pick_portrait(&mut self, tx: &mut Tx) {
        let pictures = PICTURES.map(str::to_owned);
        let filters = vec![("Pictures".into(), pictures.into())];
        let options = FileDialogOptions { title: "Pick a portrait".into(), filters, ..FileDialogOptions::default() };
        tx.open_file(options, |app: &mut App, picked, tx| match picked {
            Ok(Some(path)) => app.give_portrait(Some(path)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn give_portrait(&mut self, picture: Option<PathBuf>) {
        self.disarm_creation();
        self.work(Work::Face(picture));
    }

    /// Types something into a place of the draft for somebody.
    fn type_into(&mut self, place: &str, value: Value) {
        self.redraft(Work::Type { place: place.to_owned(), value });
    }
}

/// How the page is shared out: where it begins, how wide the conversation is, and the card. One of them
/// is nothing where there is no room for both.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ground {
    side: f32,
    talk: f32,
    card: f32,
    /// The bench, which only a preset has.
    bench: f32,
    gap: f32,
    /// What is above them: the island, and the switch between the two where there is one.
    above: f32,
}

impl Ground {
    fn of(kind: Kind, room: f32, front: Front) -> Self {
        let side = if room < BOTH { SIDE[1] } else { SIDE[0] };
        let width = room - 2.0 * side;
        let nothing = Self { side, talk: 0.0, card: 0.0, bench: 0.0, gap: 0.0, above: ABOVE };
        if room < BOTH {
            let above = ABOVE + SWITCH;
            return match front {
                Front::Bench if kind == Kind::Preset => Self { bench: width, above, ..nothing },
                Front::Talk => Self { talk: width, above, ..nothing },
                _ => Self { card: width, above, ..nothing },
            };
        }
        if kind == Kind::Preset && room >= ALL_THREE {
            // Three of them have more to say than two.
            let all = width.min(WIDEST + BENCH.0[1]);
            let share = |([least, most], share): ([f32; 2], f32)| (all * share).clamp(least, most);
            let (talk, bench) = (share(TALK_OF_THREE), share(BENCH));
            let card = all - talk - bench - 2.0 * NEAR;
            return Self { side: side + (width - all) / 2.0, talk, card, bench, gap: NEAR, above: ABOVE };
        }
        if kind == Kind::Card {
            let both = (width - BETWEEN).min(CARD + TALK_TO_CARD);
            let card = (both * CARD_SHARE).min(CARD);
            let (talk, side) = (both - card, side + (width - BETWEEN - both) / 2.0);
            return Self { side, talk, card, bench: 0.0, gap: BETWEEN, above: ABOVE };
        }
        let all = width.min(WIDEST);
        let talk = (all * SHARE).clamp(TALK[1], TALK[0]);
        let rest = all - talk - NEAR;
        let (card, bench) = if front == Front::Bench { (0.0, rest) } else { (rest, 0.0) };
        Self { side: side + (width - all) / 2.0, talk, card, bench, gap: NEAR, above: ABOVE }
    }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let page = match app.session() {
        Some(session) => at_work(app, session, cx).key("session"),
        None => start::view(app).key("sessions"),
    };
    col().w_full().h_full().child(page)
}

fn at_work(app: &App, session: &Arc<Session>, cx: &Cx<App>) -> El {
    let (_, room) = app.margin.room(cx.window_width());
    let tall = cx.window_height();
    let ground = Ground::of(session.kind, room, app.cocreator.front);
    app.cocreator.width.set(ground.talk);
    let talk = (ground.talk > 0.0).then(|| {
        if app.cocreator.side.open {
            let side = col().key("side").w(ground.talk).h_full().pb(BELOW);
            return side.child(app.marks(Area::Side, side::view(app, session, ground, tall)));
        }
        let talk = col().key("conversation").w(ground.talk).h_full().pb(BELOW);
        talk.child(talk::view(app, session, ground)).child(ask::view(app, session, tall))
    });
    let card = (ground.card > 0.0).then(|| {
        let card = col().key("card").w(ground.card).h_full().pt(ground.above).pb(BELOW);
        let inside = match session.kind {
            Kind::Card => card::view(app, session, ground.card),
            Kind::Preset => preset::view(app, session, ground),
        };
        card.child(app.marks(Area::Draft, inside)).child(keep::view(app, session, ground))
    });
    let bench = (ground.bench > 0.0).then(|| app.marks(Area::Bench, bench::view(app, session, ground, tall)));
    let both = row().w_full().h_full().px(ground.side).gap(ground.gap).children(talk).children(card).children(bench);
    let switch = (room < BOTH).then(|| {
        let front = app.cocreator.front;
        let is_card = session.kind == Kind::Card;
        let draft = if is_card { "The card" } else { "The preset" };
        let sides = [("Conversation", Front::Talk), (draft, Front::Draft), ("Bench", Front::Bench)];
        let sides = sides.into_iter().take(if is_card { 2 } else { 3 }).map(|(name, side)| (name, side == front));
        let switch = few("What is shown", sides, &app.look.theme, |app, at, _| {
            app.cocreator.front = [Front::Talk, Front::Draft, Front::Bench][at];
        });
        row().key("switch").pin(Some(0.0), Some(ABOVE - 6.0), Some(0.0), None).justify_center().child(switch)
    });
    el().w_full().h_full().children(switch.map(|switch| switch.paint_order(1))).child(both)
}

/// The name over a part of the page.
fn heading(name: &'static str, theme: &Theme) -> El {
    let font = TextStyle { tracking: -0.3, line_height: 24.0, ..display(20.0, 750.0) };
    text(name).font(font).color(theme.text).nowrap()
}

/// What lies over the page.
pub fn over(app: &App, tall: f32) -> Vec<El> {
    if let Some(session) = app.session() {
        let (sheet, button) = match app.popup {
            Some(Popup::Learn) => (learn::sheet(app, session, tall), learn::title(session.kind)),
            Some(Popup::Setup) => (setup::sheet(app, session, tall), "Setup"),
            Some(Popup::Instructions) => {
                let sheet = setup::instructions(app, tall);
                let sheet = popup::beside(sheet, setup::INSTRUCTIONS, Below::Top, Align::Start, 14.0);
                return popup::beneath(app).into_iter().chain([sheet]).collect();
            }
            Some(Popup::SaveFirst) => {
                let sheet = keep::save_first(session, &app.look.theme);
                return popup::beneath(app).into_iter().chain([sheet]).collect();
            }
            _ => return start::over(app, tall),
        };
        let sheet = popup::beside(sheet, button, Below::Bottom, Align::End, 12.0);
        return popup::beneath(app).into_iter().chain([sheet]).collect();
    }
    start::over(app, tall)
}
