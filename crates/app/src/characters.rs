//! The characters: everybody in their folders, and a page about each of them. Looking at a page never
//! changes the chat.

mod list;
mod sheet;
mod tree;

use std::sync::Arc;

use rune::{Anim, Curve, Effect, El, Transition, Tx, Vec2, col};
use wackchatter_engine::{Arrange, Command, Cut, Person};

pub use self::list::over;
use self::list::{List, about_button};
use self::sheet::Page;
use crate::app::App;
use crate::colors::Whose;
use crate::controls::scrolls;
use crate::inspect::grouped;
use crate::margin::{AFTER, BEFORE, Tool};
use crate::theme::SETTLE;

/// What somebody is doing with them.
#[derive(Default)]
pub struct Characters {
    /// Whose page is open. Without one it is the list.
    page: Option<Arc<str>>,
    list: List,
    sheet: Page,
    /// The last thing the engine was told to change about them ([`App::heard`]).
    sent: u64,
    /// The last time it was asked to read a card.
    asked: u64,
}

impl Characters {
    /// The field the list has to find somebody with.
    pub fn search_field(&self) -> Option<&'static str> {
        self.page.is_none().then_some(list::SEARCH)
    }

    /// The list begins at the top the next time.
    pub fn forget_place(&mut self) {
        self.list.forget_place();
    }
}

impl App {
    /// The character on this card.
    pub fn person(&self, card: &str) -> Option<&Arc<Person>> {
        self.view.people.iter().find(|person| *person.card == *card)
    }

    /// Has the engine change something about the characters.
    pub fn arrange(&mut self, what: Arrange) {
        self.characters.sent = self.order(Command::Characters(what));
    }

    /// Who the page that is open is about.
    fn studied(&self) -> Option<&Arc<Person>> {
        self.person(self.characters.page.as_ref()?)
    }

    /// The part of somebody's picture that is seen somewhere, once it is there.
    pub fn picture(&self, person: &Person, cut: Cut) -> Option<rune::Pixels> {
        self.pictures.as_ref()?.get(&person.facts.path, person.facts.modified, cut)
    }

    /// Opens the page about somebody, whatever else is open.
    pub fn read_about(&mut self, card: &Arc<str>, tx: &mut Tx) {
        if self.margin.tool != Some(Tool::Characters) {
            self.open_tool(Some(Tool::Characters), tx);
        } else {
            self.remember_characters(tx);
        }
        self.show_character(Some(Arc::clone(card)));
        if tx.press_point().is_none() {
            tx.focus_next_in(page(card), true);
        }
    }

    pub fn show_character(&mut self, card: Option<Arc<str>>) {
        self.characters.list.put_away();
        if self.characters.page != card {
            self.characters.sheet = Page::default();
            self.characters.asked = self.order(Command::Study(card.as_deref().map(str::to_owned)));
        }
        self.color_for(card.clone().map(Whose::Character));
        self.characters.page = card;
    }

    /// Back to the list, where it was left. Whoever came by the keyboard finds themselves there too.
    fn list_characters(&mut self, tx: &mut Tx) {
        if let Some(card) = &self.characters.page
            && tx.press_point().is_none()
        {
            tx.focus_when_shown(about_button(card), true);
        }
        self.show_character(None);
        self.begin_characters(tx);
    }

    /// The tool is opened, or shows the list again.
    pub fn begin_characters(&mut self, tx: &mut Tx) {
        self.lay_out_characters();
        self.characters.list.go_back(tx);
    }

    pub fn leave_characters(&mut self) {
        self.show_character(None);
        self.characters.list.forget_search();
    }

    /// Takes in what became of them.
    pub fn tend_characters(&mut self) {
        if self.characters.page.is_some() && self.studied().is_none() {
            // The card isn't in the library any more.
            self.show_character(None);
        }
        self.tend_colors();
        self.lay_out_characters();
    }
}

/// What the page about somebody is called.
fn page(card: &str) -> String {
    format!("page about {card}")
}

/// Every part of somebody's picture that is seen anywhere.
#[cfg(any(debug_assertions, test))]
pub fn cuts(person: &Person) -> impl Iterator<Item = Cut> {
    use crate::reader::{SIZES, cut};
    [list::strip(person), sheet::whole(person)].into_iter().chain(SIZES.map(cut))
}

/// The tags on somebody's card, but for those nobody wants to see.
pub fn tags<'p>(person: &'p Person, hidden: &'p [String]) -> impl Iterator<Item = &'p str> {
    let shown = |tag: &&String| !hidden.iter().any(|hidden| hidden.to_lowercase() == tag.to_lowercase());
    person.facts.tags.iter().filter(shown).map(String::as_str)
}

pub fn title(app: &App) -> String {
    match &app.characters.page {
        None => "Characters".into(),
        Some(card) => app.person(card).map_or_else(|| "Character".into(), |person| person.who.name.clone()),
    }
}

/// What is said under that.
pub fn about(app: &App) -> String {
    let Some(card) = &app.characters.page else {
        return format!("{} in your library", grouped(app.view.people.len() as u64));
    };
    match app.person(card).map(|person| &person.facts) {
        Some(facts) if !facts.creator.is_empty() => format!("by {}", facts.creator),
        Some(facts) => facts.folder.clone(),
        None => String::new(),
    }
}

pub fn view(app: &App) -> El {
    let whole = col().w_full().pt(8.0).pr(BEFORE).pl(AFTER);
    let Some(card) = &app.characters.page else {
        return list::view(app, whole.key("characters tool").h_full().pb(32.0));
    };
    let whole = whole.key(page(card)).pb(60.0).on_escape(|app: &mut App, tx: &mut Tx| app.list_characters(tx));
    // In from the side of the list it takes the place of.
    let insertion = Effect { offset: Vec2::new(-10.0, 0.0), ..Effect::opacity(0.4) };
    scrolls(sheet::view(app, whole), &app.look.theme)
        .transition(Transition { insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.35, SETTLE), Anim::INSTANT)
}
