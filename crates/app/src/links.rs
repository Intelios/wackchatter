//! Goes where a link leads that somebody followed in another app.

use std::sync::Arc;

use rune::Tx;
use wackchatter_engine::Library;
use wackchatter_engine::links::{Destination, Link};

use crate::app::App;
use crate::island::Notice;
use crate::settings::Place;

#[derive(Debug, Default)]
pub struct Links {
    /// The one that waits until the command with this number was carried out. What starts the app is
    /// here before the library is.
    waits: Option<(u64, Link)>,
    /// Why the last one led nowhere.
    missed: Option<Arc<str>>,
}

impl App {
    /// Somebody pressed a link to us.
    pub fn follow_link(&mut self, link: &str, tx: &mut Tx) {
        // It may be minimised.
        tx.focus_window("main");
        if let Some(link) = Link::read(link) {
            self.links.waits = Some((self.asked(), link));
            self.arrive_by_link(tx);
        }
    }

    pub fn arrive_by_link(&mut self, tx: &mut Tx) {
        let heard = self.links.waits.as_ref().is_some_and(|(asked, _)| self.heard(*asked));
        let Some((_, link)) = self.links.waits.take_if(|_| heard) else { return };
        if let Some(why) = self.links.missed.take() {
            self.take_back(&why);
        }
        // Where there is no library, the page says why.
        if !matches!(self.view.library, Library::Open(_)) {
            return;
        }
        if link.library != self.view.safe.goes_by {
            return self.miss("This link belongs to another WackChatter library.".into(), None, tx);
        }
        match link.to {
            Destination::Here => {}
            Destination::Chat(id) => {
                if !self.view.chats.iter().any(|line| line.chat.id == id) {
                    self.lack("This chat", tx);
                } else if self.view.chat.as_ref().is_none_or(|chat| *chat.chat != *id) {
                    self.fold_island(tx);
                    self.open_chat(id, tx);
                }
            }
            Destination::Character(card) => {
                if self.person(&card).is_none() {
                    self.lack("This character", tx);
                } else if !self.is_crafting() {
                    self.come_to_studio(Some(card), tx);
                } else if self.crafted().is_none_or(|crafted| *crafted.card != *card) {
                    self.fold_island(tx);
                    self.popup = None;
                    self.take_card(Some(card));
                }
            }
        }
    }

    /// Says that something isn't here, and where to get it when it may only be too new.
    fn lack(&mut self, what: &str, tx: &Tx) {
        let mut why = format!("{what} isn’t in this library.");
        let copied = self.view.safe.origin.is_some();
        if copied {
            why.push_str(" If it is newer than your copy, bring that up to date in Settings.");
        }
        let settings = |app: &mut App, tx: &mut Tx| app.show_setting(&Place::Origin, tx);
        self.miss(why.into(), copied.then_some(settings), tx);
    }

    fn miss(&mut self, why: Arc<str>, leads: Option<fn(&mut App, &mut Tx)>, tx: &Tx) {
        self.tell(Notice::problem(&why).leads(leads), tx.clock());
        self.links.missed = Some(why);
    }
}
