//! The Co-Creators: a conversation on the left, and on the right the card it is about, every changed
//! word lit where it stands.
//!
//! They are a place of their own, as Home is, in the app's lime. What somebody does there is a
//! [`Work`], and what comes of it is in the next [`Session`].

mod ask;
mod bench;
mod card;
mod field;
mod keep;
mod lore;
mod preset;
mod start;
mod talk;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use rune::{Cx, El, FileDialogOptions, Key, KeyEvent, TextEdit, Tx, col, el, row};
use serde_json::Value;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{Session, Talk};
use wackchatter_engine::{Command, Library, Sit, Work};
use wackchatter_library::PICTURES;
use wackchatter_story::draft::Side;

use crate::app::App;
use crate::controls::few;
use crate::island::Notice;
use crate::margin::glides;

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
/// With less room than this there is only one of the two, and a switch over it.
const BOTH: f32 = 860.0;
const SWITCH: f32 = 46.0;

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
    /// What is written to the Co-Creator, and what was left in the other sessions.
    said: TextEdit,
    left: HashMap<Arc<str>, TextEdit>,
    /// Something it was told before, which somebody puts another way.
    rewords: Option<(usize, TextEdit)>,
    /// Thoughts that are unfolded, by their line and their place in it.
    unfolded: HashSet<(usize, usize)>,
    /// The card is in front, where there is no room for both.
    card_first: bool,
    /// What is typed to find a card, and as another tag.
    seek: TextEdit,
    tag: TextEdit,
    /// How wide the conversation was drawn.
    width: Cell<f32>,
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
}

impl Cocreator {
    /// Goes to another session, and leaves what is written where it is.
    fn turn_to(&mut self, session: Option<&Arc<str>>) {
        let said = session.and_then(|id| self.left.remove(id)).unwrap_or_default();
        if let Some(before) = self.session.take() {
            self.left.insert(before, std::mem::replace(&mut self.said, said));
        } else {
            self.said = said;
        }
        *self = Self {
            here: self.here,
            came: self.came,
            session: session.cloned(),
            said: std::mem::take(&mut self.said),
            left: std::mem::take(&mut self.left),
            seek: std::mem::take(&mut self.seek),
            width: self.width.clone(),
            ..Self::default()
        };
    }
}

impl App {
    /// The session on screen.
    pub fn session(&self) -> Option<&Arc<Session>> {
        self.view.session.as_ref().filter(|_| self.view.chat.is_none())
    }

    /// Whether the Co-Creators are what is on screen.
    pub fn is_creating(&self) -> bool {
        let open = matches!(self.view.library, Library::Open(_));
        open && self.view.chat.is_none() && (self.cocreator.here || self.view.session.is_some())
    }

    /// Goes to the list of sessions, wherever somebody is.
    pub fn show_sessions(&mut self, tx: &mut Tx) {
        self.come_to_cocreator(tx);
        if self.view.session.is_some() {
            self.cocreator.came = self.order(Command::Sessions(Sit::Leave));
        }
    }

    fn come_to_cocreator(&mut self, tx: &mut Tx) {
        self.fold_island(tx);
        self.popup = None;
        if !self.cocreator.here {
            self.cocreator.here = true;
            self.send(Command::Sessions(Sit::Look(true)));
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

    pub fn open_session(&mut self, id: &str, tx: &mut Tx) {
        self.come_to_cocreator(tx);
        self.cocreator.came = self.order(Command::Sessions(Sit::Open(id.to_owned())));
    }

    /// Goes back to Home, or to a chat that opens. Whatever is written in a session goes on.
    pub fn leave_cocreator(&mut self) {
        if !self.cocreator.here && self.view.session.is_none() {
            return;
        }
        self.cocreator.here = false;
        if self.view.session.is_some() {
            self.send(Command::Sessions(Sit::Leave));
        }
        self.send(Command::Sessions(Sit::Look(false)));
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
            self.send(Command::Sessions(Sit::Look(false)));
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
        self.cocreator.here = true;
        if self.heard(self.cocreator.sent) {
            self.follow_draft(&session);
        }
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
    /// What is above them: the island, and the switch between the two where there is one.
    above: f32,
}

impl Ground {
    fn of(room: f32, card_first: bool) -> Self {
        let side = if room < BOTH { SIDE[1] } else { SIDE[0] };
        let width = room - 2.0 * side;
        if room < BOTH {
            let (talk, card) = if card_first { (0.0, width) } else { (width, 0.0) };
            return Self { side, talk, card, above: ABOVE + SWITCH };
        }
        let all = width.min(WIDEST);
        let talk = (all * SHARE).clamp(TALK[1], TALK[0]);
        Self { side: side + (width - all) / 2.0, talk, card: all - talk - BETWEEN, above: ABOVE }
    }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let page = match app.session() {
        Some(session) if session.kind == Kind::Card => about_a_card(app, session, cx).key("session"),
        Some(session) => about_a_card(app, session, cx).key("session"),
        None => start::view(app).key("sessions"),
    };
    glides(col().w_full().h_full().child(page), &app.margin.home)
}

fn about_a_card(app: &App, session: &Arc<Session>, cx: &Cx<App>) -> El {
    let (_, room) = app.margin.room(cx.window_width());
    let tall = cx.window_height();
    let ground = Ground::of(room, app.cocreator.card_first);
    app.cocreator.width.set(ground.talk);
    let talk = (ground.talk > 0.0).then(|| {
        let talk = col().key("conversation").w(ground.talk).h_full().pb(BELOW);
        talk.child(talk::view(app, session, ground, tall)).child(ask::view(app, session, tall))
    });
    let card = (ground.card > 0.0).then(|| {
        let card = col().key("card").w(ground.card).h_full().pt(ground.above).pb(BELOW);
        card.child(card::view(app, session, ground.card)).child(keep::view(app, session, ground))
    });
    let both = row().w_full().h_full().px(ground.side).gap(BETWEEN).children(talk).children(card);
    let one = ground.talk == 0.0 || ground.card == 0.0;
    let switch = one.then(|| {
        let first = app.cocreator.card_first;
        let sides = [("Conversation", !first), ("The card", first)];
        let switch = few("What is shown", sides, &app.look.theme, |app, at, _| app.cocreator.card_first = at == 1);
        row().key("switch").pin(Some(0.0), Some(ABOVE - 6.0), Some(0.0), None).justify_center().child(switch)
    });
    el().w_full().h_full().children(switch.map(|switch| switch.paint_order(1))).child(both)
}

/// What lies over the page.
pub fn over(app: &App) -> Vec<El> {
    start::over(app)
}
