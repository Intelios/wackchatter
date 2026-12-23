//! The settings: a chapter at a time, in the margin.

mod adding;
mod connections;

use std::borrow::Cow;

use rune::{El, Icon, TextStyle, Tx, col, text};

pub use self::connections::Connections;
use crate::app::App;
use crate::controls::scrolls;
use crate::icons;
use crate::margin::Tool;
use crate::theme::{Theme, body, mono};

/// What somebody is doing there.
#[derive(Default)]
pub struct Settings {
    pub connections: Connections,
}

/// Something in the settings that can be looked for and gone to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    NewConnection,
    Connection(String),
}

/// What the search says of it.
pub struct Entry<'a> {
    pub place: Place,
    pub label: Cow<'a, str>,
    pub about: &'static str,
    /// More words it answers to.
    pub words: &'static str,
    pub sign: &'static Icon,
}

impl App {
    /// Everything there is to look for, in the order it is shown.
    pub fn settings(&self) -> impl Iterator<Item = Entry<'_>> {
        let entry = |place, label, words| {
            let about = "Settings · Connections";
            Entry { place, label, about, words, sign: &icons::PLUG }
        };
        let new = entry(Place::NewConnection, "New connection".into(), "api endpoint provider key");
        let each = self.view.market.connections.iter().map(move |source| {
            let one = &source.connection;
            entry(Place::Connection(one.id.clone()), one.name.as_str().into(), "")
        });
        self.has(Tool::Settings).then_some(new).into_iter().chain(each)
    }

    /// Opens the settings where this is.
    pub fn show_setting(&mut self, place: &Place, tx: &mut Tx) {
        match place {
            Place::NewConnection => self.add_connection(tx),
            Place::Connection(id) => self.show_connection(id, tx),
        }
    }

    /// Writes down what was being changed, and forgets about the rest.
    pub fn leave_settings(&mut self) {
        self.keep_connection();
        self.settings = Settings::default();
    }
}

/// What is said of it under its name.
pub fn about(_: &App) -> String {
    "Where replies come from".into()
}

pub fn view(app: &App) -> El {
    let whole = col().w_full().pt(8.0).pr(18.0).pb(40.0).pl(40.0).gap(20.0);
    scrolls(whole.child(connections::view(app)), &app.look.theme)
}

/// What a chapter is about.
fn lede(words: &'static str, theme: &Theme) -> El {
    text(words).font(body(13.0, 400.0)).color(theme.muted).wrap()
}

/// Small print.
fn hint(words: impl Into<String>, theme: &Theme) -> El {
    text(words.into()).font(body(12.0, 400.0)).color(theme.faint).wrap().shrink().min_w(0.0)
}

/// Small letters over a few things that belong together.
fn heading(words: &str, theme: &Theme) -> El {
    text(words.to_uppercase()).font(TextStyle { tracking: 0.8, ..mono(10.0) }).color(theme.faint).nowrap()
}
