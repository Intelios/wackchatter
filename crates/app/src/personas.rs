//! The personas: who you are, everybody else you can be, and a page for each of them. What is
//! changed there counts at once, and is written down a moment later.

mod draft;
mod list;
mod page;
mod roster;

use std::sync::Arc;

use rune::{Effect, El, TextEdit, Transition, Tx, Vec2, col, row, text};
use wackchatter_engine::{Command, Recast, Somebody};
use wackchatter_story::card::named;
use wackchatter_story::random::Random;

use self::draft::Drafting;
pub use self::list::over;
use self::page::Editor;
use crate::app::App;
use crate::colors::Whose;
use crate::controls::{scrolls, words};
use crate::island::count;
use crate::margin::{AFTER, BEFORE, Tool};
use crate::theme::{SETTLE, Theme, body};

/// What somebody is doing with them.
#[derive(Default)]
pub struct Personas {
    page: Page,
    /// What is looked for in the list.
    search: TextEdit,
    /// The last thing the engine was told to do with one ([`App::heard`]).
    sent: u64,
    /// The one that was just made, until the engine has it.
    making: Option<String>,
    /// What is in the fields of the one that is open.
    editor: Option<Editor>,
    drafting: Drafting,
    /// What another press does for good.
    armed: Option<Armed>,
}

/// What it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Everybody,
    /// The persona with this id, to be changed.
    One(String),
    /// A model making one out of a character's card.
    FromCard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Armed {
    Remove,
    Unlink,
}

impl Personas {
    /// The field the list has to find one with.
    pub fn search_field(&self) -> Option<&'static str> {
        (self.page == Page::Everybody).then_some(list::SEARCH)
    }
}

const PAGE: &str = "personas";

impl App {
    /// Has the engine do something with a persona.
    fn recast(&mut self, id: &str, what: Recast) {
        self.personas.sent = self.order(Command::Persona { id: id.to_owned(), what });
    }

    fn persona(&self, id: &str) -> Option<&Somebody> {
        self.view.desk.personas.iter().find(|one| *one.id == *id)
    }

    /// The one whose page is open.
    fn edited(&self) -> Option<&Somebody> {
        match &self.personas.page {
            Page::One(id) => self.persona(id),
            _ => None,
        }
    }

    /// Makes somebody, and opens their page once they are there with this field to be typed over.
    fn make_persona(&mut self, what: Recast, field: Option<&'static str>, tx: &mut Tx) {
        let id = Random::new().uuid();
        self.recast(&id, what);
        self.personas.making = Some(id);
        if let Some(field) = field {
            tx.focus_when_shown(field, false);
        }
    }

    pub fn new_persona(&mut self, tx: &mut Tx) {
        let what = Recast::New { name: "You".into(), description: String::new(), like: None };
        self.make_persona(what, Some(page::NAME), tx);
    }

    fn vary_persona(&mut self, of: &str, tx: &mut Tx) {
        self.make_persona(Recast::Vary(of.to_owned()), Some(page::LABEL), tx);
    }

    pub fn show_personas(&mut self, page: Page) {
        self.color_for(match &page {
            Page::One(id) => Some(Whose::Persona(id.as_str().into())),
            _ => None,
        });
        if page != Page::FromCard {
            self.stop_drafting();
        }
        (self.personas.page, self.personas.editor, self.personas.armed) = (page, None, None);
        self.follow_persona();
    }

    /// Back to the list. Whoever came by the keyboard finds themselves where they left it.
    fn list_personas(&mut self, tx: &mut Tx) {
        if tx.press_point().is_none() {
            let field = match &self.personas.page {
                Page::One(id) => list::pencil(id),
                _ => list::SEARCH.to_owned(),
            };
            tx.focus_when_shown(field, true);
        }
        self.show_personas(Page::Everybody);
    }

    /// The tool is closed. What was drafted is kept, and nothing more is asked for.
    pub fn leave_personas(&mut self) {
        self.show_personas(Page::Everybody);
        self.personas.search = TextEdit::default();
    }

    /// Takes in what became of them.
    pub fn tend_personas(&mut self) {
        self.tend_colors();
        self.tend_draft();
        if !self.heard(self.personas.sent) {
            return;
        }
        if let Some(id) = self.personas.making.take() {
            // If it isn't there, the island says why, and everything is as it was.
            if self.persona(&id).is_some() {
                if self.personas.page == Page::FromCard {
                    self.personas.drafting = Drafting::default();
                }
                self.show_personas(Page::One(id));
            }
        }
        self.follow_persona();
    }

    /// Has the fields say what the persona does.
    fn follow_persona(&mut self) {
        let one = self.edited().cloned();
        let state = &mut self.personas;
        match (one, &mut state.editor) {
            (Some(one), Some(editor)) => editor.follow(&one),
            (Some(one), editor) => *editor = Some(Editor::new(&one)),
            (None, editor) => *editor = None,
        }
    }

    /// Whether another press means it. The first one only asks.
    fn certain(&mut self, what: Armed) -> bool {
        let certain = self.personas.armed == Some(what);
        self.personas.armed = (!certain).then_some(what);
        certain
    }

    /// What is drawn in the tool that comes in moving when news of it does.
    pub fn persona_shown(&self) -> Option<(String, usize)> {
        let state = &self.personas;
        let shown = match &state.page {
            Page::Everybody => self.you().unwrap_or_default().to_owned(),
            Page::One(id) => state.editor.as_ref().map(|_| id.clone()).unwrap_or_default(),
            Page::FromCard => String::new(),
        };
        (self.margin.tool == Some(Tool::Personas)).then(|| (shown, state.drafting.takes()))
    }
}

/// Some of a description on one line, as it reads outside of a prompt.
fn readable(one: &Somebody, letters: usize) -> String {
    let text = &*one.description;
    // A macro that is cut in two is only cut a little earlier than everything else.
    let text = text.char_indices().nth(letters).map_or(text, |(end, _)| &text[..end]);
    let text = named(text, "{{char}}", &one.who.name);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a version is called among the others.
fn version(one: &Somebody) -> &str {
    if one.base.is_none() { "Base" } else { one.label.as_deref().unwrap_or("Unlabelled") }
}

pub fn title(app: &App) -> String {
    match &app.personas.page {
        Page::Everybody => "Personas".into(),
        Page::One(_) => app.edited().map_or_else(|| "Persona".into(), |one| one.who.name.clone()),
        Page::FromCard => "From a character".into(),
    }
}

/// What is said under that.
pub fn about(app: &App) -> String {
    let personas = &app.view.desk.personas;
    match &app.personas.page {
        Page::Everybody => {
            let versions = personas.iter().filter(|one| one.base.is_some()).count();
            let people = count(personas.len() - versions, "persona");
            if versions == 0 { people } else { format!("{people} · {}", count(versions, "variant")) }
        }
        Page::One(id) => match app.edited() {
            Some(one) if one.base.is_some() => format!("{} · a variant", version(one)),
            _ => match personas.iter().filter(|one| one.base.as_deref() == Some(id)).count() {
                0 => "Persona".into(),
                versions => count(versions, "variant"),
            },
        },
        Page::FromCard => "A persona drafted from a card".into(),
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let refused = app.view.desk.refused.as_ref().map(|why| refused(why, theme));
    let whole = col().w_full().pt(8.0).pr(BEFORE).pl(AFTER);
    let comes = |page: El| {
        let insertion = Effect { offset: Vec2::new(0.0, 6.0), ..Effect::opacity(0.0) };
        let page = page.transition(Transition { insertion, ..Transition::none() });
        page.transition_motion(rune::Curve::tween(0.35, SETTLE), rune::Anim::INSTANT)
    };
    match &app.personas.page {
        Page::Everybody => {
            let page = whole.key(PAGE).pb(60.0).gap(14.0).children(refused);
            scrolls(list::view(app, page), theme)
        }
        Page::One(id) => {
            let page = whole.key(format!("persona page {id}")).pb(60.0).gap(20.0).children(refused);
            let page = page.on_escape(|app: &mut App, tx: &mut Tx| app.list_personas(tx));
            comes(scrolls(page::view(app, page), theme))
        }
        Page::FromCard => {
            let page = whole.key("from a character").gap(16.0).children(refused);
            comes(draft::view(app, page.on_escape(|app: &mut App, tx: &mut Tx| app.list_personas(tx))))
        }
    }
}

/// Something isn't on the disk, and why.
fn refused(why: &Arc<str>, theme: &Theme) -> El {
    let font = body(13.0, 400.0);
    let again = words("Retry save", font, theme.danger).on_press(|app: &mut App, _: &mut Tx| app.send(Command::Save));
    row()
        .key("refused")
        .w_full()
        .items_center()
        .gap(10.0)
        .px(12.0)
        .py(8.0)
        .radius(12.0)
        .fill(theme.danger_soft)
        .live_region(rune::LiveRegion::Assertive)
        .child(text(&**why).font(font).color(theme.danger).wrap().grow(1.0).shrink().min_w(0.0))
        .child(again)
}
