//! Home: everybody you talk to, side by side, whoever it was last in front.
//!
//! It is what the app opens on, and what is there whenever no chat is. While nobody is in the library,
//! it is [`welcome`] instead.

mod elsewhere;
mod foot;
mod lineup;
mod strip;
mod welcome;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use rune::{Cx, El, Key, KeyEvent, Live, Pixels, Tx, col, el};
use wackchatter_engine::{ChatLine, Command, Library, Person, Speaker, View};

pub use self::foot::LIME;
use self::lineup::Guest;
use crate::app::App;
use crate::line;

/// The room beside the page, and the same in a narrow one.
const SIDE: f32 = 40.0;
const NARROW: [f32; 2] = [900.0, 24.0];

/// What the line was made of.
type From = (Arc<[ChatLine]>, Arc<[Arc<Person>]>, Option<Arc<str>>);

/// What there is to see, and what somebody does with it.
#[derive(Default)]
pub struct Home {
    /// Whoever is in front, and then the others.
    line: Rc<[Guest]>,
    from: Option<From>,
    /// Whom the pointer is on, and whom the keyboard.
    pointed: Option<Arc<str>>,
    focused: Option<Arc<str>>,
    /// Whom the menu that is open is about.
    asked: Option<Arc<str>>,
    /// Somebody nobody has talked to, who stands in front for now.
    met: Option<Arc<str>>,
    /// Where each strip is on its way to, by its key.
    moves: RefCell<HashMap<Arc<str>, Moves>>,
    /// How wide the window was when the strips were last laid out.
    window: Cell<f32>,
    /// The last picture there was of somebody. Another size of it takes a moment, and one that is a
    /// little small is better than none.
    pictures: RefCell<HashMap<Arc<str>, Pixels>>,
    /// Whoever went into a chat with the keyboard writes with it next.
    writes: bool,
    /// Welcome has looked for a server on this Mac.
    looked: bool,
}

/// How a strip changes, which [`strip::Bound`] has the words for.
struct Moves {
    wide: Live<f32>,
    open: Live<f32>,
    shut: Live<f32>,
    lit: Live<f32>,
    seen: Live<f32>,
    bare: Live<f32>,
}

impl Home {
    /// Somebody comes or goes: whoever is met, and pointed at, is over, and so is whatever moved.
    pub fn leave(&mut self) {
        (self.pointed, self.focused, self.met) = (None, None, None);
        self.moves.borrow_mut().clear();
    }
}

impl App {
    /// Whether Home is what is on screen.
    pub fn is_home(&self) -> bool {
        self.view.chat.is_none()
            && matches!(self.view.library, Library::Open(_))
            && !self.is_creating()
            && !self.is_crafting()
            && !self.is_in_arena()
    }

    /// Takes in who there is now.
    pub fn tend_home(&mut self) {
        let View { chats, people, .. } = &self.view;
        let met = |card: &Arc<str>| {
            let there = people.iter().any(|person| person.card == *card);
            there && !chats.iter().any(|line| *line.chat.character == **card)
        };
        // Whoever was in front to be met has been by now, or is gone.
        self.home.met = self.home.met.take().filter(met);
        let met = &self.home.met;
        let same =
            self.home.from.as_ref().is_some_and(|(had, those, before)| {
                Arc::ptr_eq(had, chats) && Arc::ptr_eq(those, people) && before == met
            });
        if !same {
            self.home.line = lineup::line(chats, people, met.as_deref()).into();
            self.home.from = Some((Arc::clone(chats), Arc::clone(people), met.clone()));
            let there = |card: &Arc<str>| people.iter().any(|person| person.card == *card);
            self.home.pictures.borrow_mut().retain(|card, _| there(card));
        }
        self.tend_welcome();
    }

    /// Whoever stands in front, from whom Home has its colours.
    pub fn host(&self) -> Option<&Arc<Speaker>> {
        self.home.line.first().map(|guest| &guest.who)
    }

    /// Leaves the chat on screen, or the Co-Creator. What is written there goes on.
    pub fn go_home(&mut self, tx: &mut Tx) {
        self.leave_cocreator();
        self.leave_studio();
        self.leave_arena();
        self.fold_island(tx);
        self.popup = None;
        (self.home.met, self.home.writes) = (None, false);
        if self.view.chat.is_some() {
            self.send(Command::CloseChat);
        }
    }

    /// Goes on with somebody where it was left, or starts if that is nowhere yet.
    fn visit_guest(&mut self, card: &str, tx: &mut Tx) {
        let Some(guest) = self.home.line.iter().find(|guest| *guest.card == *card) else { return };
        self.home.writes |= tx.focus_visible();
        match &guest.last {
            Some(last) => self.open_chat(last.id.clone(), tx),
            None => self.go_to(card.to_owned()),
        }
    }

    /// Starts over with somebody.
    pub fn start_with(&mut self, card: &str, tx: &mut Tx) {
        self.popup = None;
        self.home.writes |= tx.focus_visible();
        self.send(Command::NewChat(card.to_owned()));
    }

    /// Puts the caret where somebody writes, once the chat is there they went into with the keyboard.
    pub fn hand_on_keyboard(&mut self, tx: &mut Tx) {
        if let Some(chat) = self.view.chat.as_ref().filter(|_| std::mem::take(&mut self.home.writes)) {
            tx.focus_when_shown(line::field(&chat.chat), false);
        }
    }

    /// Has somebody else in front whom nobody has talked to yet.
    pub fn meet_somebody(&mut self) {
        let talked_to = |person: &Person| self.view.chats.iter().any(|line| *line.chat.character == *person.card);
        let others = |person: &&Arc<Person>| !talked_to(person) && Some(&person.card) != self.home.met.as_ref();
        let strangers: Vec<&Arc<Person>> = self.view.people.iter().filter(others).collect();
        if let Some(who) = lineup::any(&strangers) {
            self.put_in_front(Some(Arc::clone(&who.card)));
        }
    }

    fn put_in_front(&mut self, card: Option<Arc<str>>) {
        self.home.met = card;
        self.tend_home();
        self.wear_colors();
    }

    /// A key on Home that nothing with the keyboard's attention wanted.
    pub fn home_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.is_home() || self.popup.is_some() {
            return false;
        }
        let Some(first) = self.home.line.first().map(|guest| Arc::clone(&guest.card)) else { return false };
        match event.key {
            Key::Enter => {
                self.home.writes = true;
                self.visit_guest(&first, tx);
            }
            // The arrows go along the line from there on.
            Key::Right | Key::Down => tx.focus(self.home.line.get(1).map_or(strip::GO.into(), Guest::key), true),
            Key::Left | Key::Up => tx.focus(strip::GO, true),
            Key::Escape if self.home.met.is_some() => self.put_in_front(None),
            _ => return false,
        }
        true
    }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let view = &app.view;
    let page = match &view.library {
        Library::Open(_) if view.beginning.is_some() => welcome::view(app, cx).key("welcome"),
        // They are still being read, which takes no longer than a blink.
        Library::Open(_) if view.people.is_empty() && view.chats.is_empty() => el(),
        Library::Open(_) => lineup::view(app, cx).key("everybody"),
        _ => elsewhere::view(app).key("elsewhere"),
    };
    col().w_full().h_full().child(page)
}

impl App {
    /// Whether somebody stands in the line, where it says what goes on with them.
    pub fn is_in_line(&self, card: &str) -> bool {
        let fit = self.fit();
        let seen = self.home.line.iter().take(fit.many + 1);
        self.is_home() && seen.into_iter().any(|guest| *guest.card == *card)
    }
}

/// How much of the page there is to stand on, and what is left beside it.
fn ground(app: &App) -> (f32, f32) {
    side(app.margin.room(app.window.get()).1)
}

fn side(room: f32) -> (f32, f32) {
    let side = if room < NARROW[0] { NARROW[1] } else { SIDE };
    (room - 2.0 * side, side)
}

/// Every part of somebody's picture that is seen here, in a window as large as those the scenes are drawn in, with so
/// many people in the line.
#[cfg(any(debug_assertions, test))]
pub fn cuts(person: &Person, many: usize) -> Vec<wackchatter_engine::Cut> {
    const WINDOWS: [[f32; 2]; 3] = [[1440.0, 900.0], [1280.0, 860.0], [760.0, 520.0]];
    WINDOWS.iter().flat_map(|window| lineup::sizes(*window, many)).map(|size| strip::cut(person, size)).collect()
}

#[cfg(any(debug_assertions, test))]
impl Home {
    pub fn point_at(&mut self, card: &str) {
        self.pointed = Some(card.into());
    }
}

#[cfg(any(debug_assertions, test))]
impl App {
    /// The cards of everybody in the line.
    #[cfg(test)]
    pub fn lined_up(&self) -> Vec<String> {
        self.home.line.iter().map(|guest| guest.card.to_string()).collect()
    }

    pub fn meet(&mut self, card: &str) {
        self.put_in_front(Some(card.into()));
    }
}
