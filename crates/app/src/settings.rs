//! The settings: a chapter at a time, in the margin.

mod adding;
mod connections;
mod hood;
mod look;
mod safe;
mod texts;

use std::borrow::Cow;

use rune::{
    Anim, Beat, Cursor, Curve, Easing, Effect, El, Icon, Sequence, TextStyle, Transition, Tx, Vec2, col, el, oklcha,
    row, text,
};
use serde_json::Value;
use wackchatter_engine::Command;

pub use self::connections::Connections;
use self::hood::Hood;
use self::look::Look;
#[cfg(any(debug_assertions, test))]
pub use self::look::background_cut;
use self::safe::Safe;
use self::texts::Text;
use crate::app::App;
use crate::controls::{QUICK, scrolls};
use crate::icons::{self, icon};
use crate::margin::{AFTER, BEFORE, Tool};
use crate::theme::{SETTLE, Theme, body, mono};

/// What somebody is doing there.
#[derive(Default)]
pub struct Settings {
    pub chapter: Chapter,
    pub connections: Connections,
    pub text: Text,
    pub look: Look,
    safe: Safe,
    hood: Hood,
    /// What somebody has just looked for, and how many times they have.
    found: Option<(Place, u32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Chapter {
    #[default]
    Connections,
    Look,
    Text,
    Library,
    Hood,
}

impl Chapter {
    const ALL: [Self; 5] = [Self::Connections, Self::Look, Self::Text, Self::Library, Self::Hood];

    const fn name(self) -> &'static str {
        match self {
            Self::Connections => "Connections",
            Self::Look => "Look",
            Self::Text => "Text",
            Self::Library => "Library",
            Self::Hood => "Under the hood",
        }
    }

    const fn sign(self) -> &'static Icon {
        match self {
            Self::Connections => &icons::PLUG,
            Self::Look => &icons::BRUSH,
            Self::Library => &icons::BOX,
            Self::Hood => &icons::GEAR,
            Self::Text => &icons::LINES,
        }
    }
}

/// Something in the settings that can be looked for and gone to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    NewConnection,
    Connection(String),
    Streaming,
    Background,
    Blur,
    Dim,
    Effect,
    Speech,
    Spelling,
    Regex,
    HiddenTags,
    Backup,
    Bin,
    Folder,
    Origin,
    Counter,
    Usage,
    Version,
}

impl Place {
    const fn chapter(&self) -> Chapter {
        match self {
            Self::NewConnection | Self::Connection(_) => Chapter::Connections,
            Self::Streaming | Self::Background | Self::Blur | Self::Dim | Self::Effect | Self::Speech => Chapter::Look,
            Self::Spelling | Self::Regex | Self::HiddenTags => Chapter::Text,
            Self::Backup | Self::Bin | Self::Folder | Self::Origin => Chapter::Library,
            Self::Counter | Self::Usage | Self::Version => Chapter::Hood,
        }
    }

    /// What it is called on the page.
    fn key(&self) -> String {
        format!("setting {self:?}")
    }
}

/// What can be looked for besides the connections, and more words each of them answers to.
const PLACES: [(Place, &str, &str); 16] = [
    (Place::Streaming, "Streaming", "stream reveal replies whole finished written words"),
    (Place::Background, "Background", "image wallpaper upload picture"),
    (Place::Blur, "Blur", "background"),
    (Place::Dim, "Dim", "background dark"),
    (Place::Effect, "Background effect", "rain snow petals leaves fireflies embers dust particles animated"),
    (Place::Speech, "Dialogue colour", "quotes color speech"),
    (
        Place::Spelling,
        "Spelling",
        "spell check misspelled words typos mistakes red amber line dictionary learned forget",
    ),
    (Place::Regex, "Regex scripts", "find replace"),
    (Place::HiddenTags, "Hidden tags", "cards"),
    (Place::Backup, "Back up the library", "backup zip export"),
    (Place::Bin, "Recently deleted", "trash bin restore chats"),
    (Place::Folder, "Library location", "data folder move"),
    (Place::Origin, "Bring it up to date with WackChatter 3", "copy renew import 3.3"),
    (Place::Counter, "Token counter", "tokenizer"),
    (Place::Usage, "Record usage for TokenTrail", "stats log"),
    (Place::Version, "What’s new", "version update about licences"),
];

/// What the search says of it.
pub struct Entry<'a> {
    pub place: Place,
    pub label: Cow<'a, str>,
    pub about: String,
    /// More words it answers to.
    pub words: &'static str,
    pub sign: &'static Icon,
}

impl App {
    /// Everything there is to look for, in the order it is shown.
    pub fn settings(&self) -> impl Iterator<Item = Entry<'_>> {
        let entry = |place: Place, label, words| {
            let chapter = place.chapter();
            Entry { place, label, about: format!("Settings · {}", chapter.name()), words, sign: chapter.sign() }
        };
        let new = entry(Place::NewConnection, "New connection".into(), "api endpoint provider key");
        let each = self.view.market.connections.iter().map(move |source| {
            let one = &source.connection;
            entry(Place::Connection(one.id.clone()), one.name.as_str().into(), "")
        });
        let copied = self.view.safe.origin.is_some();
        let rest = PLACES.iter().filter(move |(place, ..)| copied || *place != Place::Origin);
        let rest = rest.map(move |(place, label, words)| entry(place.clone(), (*label).into(), words));
        let there = self.has(Tool::Settings);
        std::iter::once(new).chain(each).chain(rest).filter(move |_| there)
    }

    /// Opens the settings where this is.
    pub fn show_setting(&mut self, place: &Place, tx: &mut Tx) {
        match place {
            Place::NewConnection => self.add_connection(tx),
            Place::Connection(id) => self.show_connection(id, tx),
            _ => {
                self.open_chapter(place.chapter(), tx);
                let times = self.settings.found.as_ref().map_or(0, |(_, times)| *times);
                self.settings.found = Some((place.clone(), times + 1));
                tx.scroll_into_view_in("margin", place.key());
            }
        }
    }

    /// Opens the settings at a chapter.
    pub fn open_chapter(&mut self, chapter: Chapter, tx: &mut Tx) {
        self.popup = None;
        if self.margin.tool != Some(Tool::Settings) {
            self.open_tool(Some(Tool::Settings), tx);
        }
        self.turn_chapter(chapter);
    }

    fn turn_chapter(&mut self, chapter: Chapter) {
        if self.settings.chapter != chapter {
            self.keep_connection();
            self.settings = Settings { chapter, ..Settings::default() };
            self.tend_safe();
        }
    }

    /// Has a setting be this.
    pub fn set_to(&mut self, place: impl Into<String>, value: impl Into<Value>) {
        self.send(Command::Set { place: place.into(), value: value.into() });
    }

    /// Writes down what was being changed, and forgets about the rest.
    pub fn leave_settings(&mut self) {
        self.keep_connection();
        // It opens at the same chapter the next time.
        self.settings = Settings { chapter: self.settings.chapter, ..Settings::default() };
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let chapter = app.settings.chapter;
    let inside = match chapter {
        Chapter::Connections => connections::view(app),
        Chapter::Look => look::view(app),
        Chapter::Text => texts::view(app),
        Chapter::Library => safe::view(app),
        Chapter::Hood => hood::view(app),
    };
    let comes = Effect { offset: Vec2::new(10.0, 0.0), ..Effect::opacity(0.0) };
    let page = col().key(chapter.name()).w_full().pt(14.0).pr(AFTER).pb(68.0).pl(BEFORE).child(inside);
    let page = scrolls(page, theme)
        .grow(1.0)
        .min_h(0.0)
        .transition(Transition { insertion: comes, ..Transition::none() })
        .transition_motion(Curve::tween(0.35, SETTLE), Anim::INSTANT);
    let bar = el().w_full().pt(8.0).pr(AFTER - 6.0).pl(BEFORE - 6.0).child(bar(chapter, theme));
    let bar = app.steps_aside(bar);
    col().w_full().child(bar).child(page)
}

/// The chapters, side by side.
fn bar(open: Chapter, theme: &Theme) -> El {
    let font = TextStyle { line_height: 13.2, ..body(11.0, 400.0) };
    let all = Chapter::ALL.map(|chapter| {
        let on = chapter == open;
        let ink = if on { theme.text } else { theme.faint };
        let sign = icon(chapter.sign(), icons::MEDIUM, if on { theme.accent } else { theme.faint });
        let sign = if on { sign } else { sign.group_color(theme.text) };
        let words = text(chapter.name()).font(font).color(ink).group_color(theme.text).wrap();
        let button = col()
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .min_h(47.0)
            .items_center()
            .gap(3.0)
            .pt(7.0)
            .px(2.0)
            .pb(6.0)
            .radius(11.0)
            .hover_group()
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .role("tab")
            .a11y_selected(on)
            .label_static(chapter.name())
            .on_press(move |app: &mut App, _: &mut Tx| app.turn_chapter(chapter))
            .child(sign)
            .child(words.align(rune::Align::Center));
        if on { button.fill(theme.accent_soft).border(1.0, theme.accent_line) } else { button.hover_fill(theme.hover) }
    });
    row()
        .w_full()
        .items_stretch()
        .gap(2.0)
        .padding(6.0)
        .radius(16.0)
        .fill(oklcha(0.13, 0.02 * theme.character.chroma, theme.character.hue, 0.92))
        .role("tablist")
        .label_static("Settings")
        .children(all)
}

/// What a chapter is about.
fn lede(words: &'static str, theme: &Theme) -> El {
    text(words).font(body(13.0, 400.0)).color(theme.muted).wrap()
}

/// Small print.
fn hint(words: impl Into<String>, theme: &Theme) -> El {
    let font = TextStyle { line_height: 18.0, ..body(12.0, 400.0) };
    text(words.into()).font(font).color(theme.faint).wrap().shrink().min_w(0.0)
}

/// Small letters over a few things that belong together.
fn heading(words: &str, theme: &Theme) -> El {
    text(words.to_uppercase()).font(TextStyle { tracking: 0.8, ..mono(10.0) }).color(theme.faint).nowrap()
}

/// A few settings that belong together, under what they are called and something short about them.
fn group(app: &App, place: Place, words: &str, aside: Option<String>) -> El {
    let theme = &app.look.theme;
    let aside = aside.map(|aside| text(aside).font(mono(10.0)).color(theme.faint).truncate().shrink().min_w(0.0));
    let head = (!words.is_empty()).then(|| {
        row().w_full().items_baseline().justify_between().gap(8.0).child(heading(words, theme)).children(aside)
    });
    found(app, place).gap(8.0).children(head)
}

/// Where a setting is, which glows for a moment for somebody who looked for it.
fn found(app: &App, place: Place) -> El {
    const GLOWS: &[Beat] = &[Beat::new(0.0), Beat::new(1.08), Beat::new(1.8).opacity(0.0).easing(Easing::EASE_OUT)];
    let theme = &app.look.theme;
    let found = app.settings.found.as_ref().filter(|(found, _)| *found == place);
    let glow = found.map(|(_, times)| {
        el().key(format!("found {times}"))
            .pin(Some(-8.0), Some(-8.0), Some(-8.0), Some(-8.0))
            .radius(12.0)
            .fill(theme.accent_soft)
            .border(1.0, theme.accent_line)
            .opacity(0.0)
            .sequence(Sequence::new(GLOWS))
            .inert()
    });
    col().key(place.key()).w_full().children(glow)
}
