//! A persona drafted from a character's card. Every draft is kept, with whatever was changed in it,
//! and none is written down before somebody says so.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use rune::{Anim, Cursor, El, GrowthSpec, TextEdit, TextStyle, Tx, col, el, row, text};
use wackchatter_engine::{Command, Person, Recast, Sketching, Sought};

use super::Page;
use crate::app::App;
use crate::controls::{
    FIELD, back, disarms, field, hint, labelled, lines, off, plain, scrolls, seek, solid, sought, words,
};
use crate::faces::tile;
use crate::island::count;
use crate::theme::{Theme, body, mono};

const SEARCH: &str = "search characters";
const NAME: &str = "draft name";
const TEXT: &str = "draft description";
/// More than this is a lot to send with every message.
const LONG: usize = 200;

#[derive(Default)]
pub struct Drafting {
    search: TextEdit,
    /// Whose card it is made from.
    card: Option<Arc<str>>,
    takes: Vec<Take>,
    at: usize,
    /// The number of the last answer that is among them.
    seen: u64,
    /// The last thing the engine was told about it ([`App::heard`]).
    sent: u64,
    /// The take whose tokens are being counted, and the command that says so.
    counting: Option<(usize, u64)>,
    /// Another press drops what was written.
    sure: bool,
}

/// One answer, and what somebody made of it.
struct Take {
    name: TextEdit,
    text: TextEdit,
    changed: bool,
    tokens: Option<usize>,
}

impl Drafting {
    pub fn takes(&self) -> usize {
        self.takes.len()
    }

    fn take(&mut self) -> Option<&mut Take> {
        self.takes.get_mut(self.at)
    }
}

/// How far a draft has got.
enum Stage {
    /// Nobody was asked, or nobody wants to know any more.
    Idle,
    Asked,
    Failed(Arc<str>),
}

impl App {
    pub fn begin_draft(&mut self, tx: &mut Tx) {
        self.show_personas(Page::FromCard);
        if self.personas.drafting.card.is_none() {
            tx.focus_when_shown(SEARCH, false);
        }
    }

    /// Asks for a draft.
    fn draft(&mut self) {
        let card = self.personas.drafting.card.as_ref().map(ToString::to_string);
        if card.is_some() {
            self.personas.drafting.sent = self.order(Command::Sketch(card));
        }
    }

    /// Nobody waits for one any more.
    pub fn stop_drafting(&mut self) {
        if self.view.sketch.is_some() || !self.heard(self.personas.drafting.sent) {
            self.personas.drafting.sent = self.order(Command::Sketch(None));
        }
    }

    fn drafting_stage(&self) -> Stage {
        let state = &self.personas.drafting;
        if !self.heard(state.sent) {
            return Stage::Asked;
        }
        match self.view.sketch.as_deref() {
            Some(Sketching { card, came, .. }) if Some(card) == state.card.as_ref() => match came {
                None => Stage::Asked,
                Some(Err(why)) => Stage::Failed(Arc::clone(why)),
                Some(Ok(_)) => Stage::Idle,
            },
            _ => Stage::Idle,
        }
    }

    pub fn draft_from(&mut self, card: &Arc<str>) {
        let search = std::mem::take(&mut self.personas.drafting.search);
        let seen = self.personas.drafting.seen;
        self.personas.drafting = Drafting { search, seen, card: Some(Arc::clone(card)), ..Drafting::default() };
        self.draft();
    }

    /// Picks somebody else. What was changed in a draft is only dropped the second time.
    fn change_card(&mut self, tx: &mut Tx) {
        let state = &mut self.personas.drafting;
        if state.takes.iter().any(|take| take.changed) && !state.sure {
            state.sure = true;
            return;
        }
        self.stop_drafting();
        let state = &mut self.personas.drafting;
        let search = std::mem::take(&mut state.search);
        *state = Drafting { search, seen: state.seen, sent: state.sent, ..Drafting::default() };
        tx.focus_when_shown(SEARCH, false);
    }

    /// Takes in what a model answered, and how long what somebody typed is.
    pub fn tend_draft(&mut self) {
        let state = &mut self.personas.drafting;
        if let Some(Sketching { number, card, came: Some(Ok(sketch)) }) = self.view.sketch.as_deref()
            && *number != state.seen
            && Some(card) == state.card.as_ref()
        {
            state.seen = *number;
            state.at = state.takes.len();
            state.takes.push(Take {
                name: TextEdit::new(sketch.name.as_str()),
                text: TextEdit::new(sketch.description.as_str()),
                changed: false,
                tokens: None,
            });
            self.count_draft();
        }
        if let Some((take, number)) = self.personas.drafting.counting
            && self.heard(number)
        {
            let tokens = self.view.counted;
            let state = &mut self.personas.drafting;
            state.counting = None;
            if let Some(take) = state.takes.get_mut(take) {
                take.tokens = Some(tokens);
            }
        }
    }

    fn count_draft(&mut self) {
        let at = self.personas.drafting.at;
        if let Some(take) = self.personas.drafting.takes.get(at) {
            let number = self.order(Command::Count(take.text.text.clone()));
            self.personas.drafting.counting = Some((at, number));
        }
    }

    fn change_draft(&mut self, counts: bool) {
        if let Some(take) = self.personas.drafting.take() {
            take.changed = true;
        }
        if counts {
            self.count_draft();
        }
    }

    /// Makes the persona that is drafted.
    fn keep_draft(&mut self, tx: &mut Tx) {
        let state = &self.personas.drafting;
        let (Some(card), Some(take)) = (&state.card, state.takes.get(state.at)) else { return };
        let named = match take.name.text.trim() {
            "" => self.person(card).map(|person| person.who.name.clone()).unwrap_or_default(),
            name => name.to_owned(),
        };
        let description = take.text.text.trim().to_owned();
        let what = Recast::New { name: named, description, like: Some(card.to_string()) };
        self.make_persona(what, None, tx);
    }

    fn person(&self, card: &str) -> Option<&Arc<Person>> {
        self.view.people.iter().find(|person| *person.card == *card)
    }
}

pub fn view(app: &App, page: El) -> El {
    let theme = &app.look.theme;
    let state = &app.personas.drafting;
    let back = back("All personas", theme).on_press(|app: &mut App, tx: &mut Tx| app.list_personas(tx));
    match &state.card {
        None => pick(app, page.h_full().child(back)),
        Some(card) => scrolls(made(app, card, page.pb(60.0), back), theme),
    }
}

/// Whom to become.
fn pick(app: &App, page: El) -> El {
    const TALL: f32 = 54.0;
    let theme = &app.look.theme;
    let state = &app.personas.drafting;
    let people = &app.view.people;
    let words = "Pick a character to become. Their name, age and appearance are boiled down into a persona you can \
                 write as — nothing the card does not say gets invented.";
    let words = text(words).font(TextStyle { line_height: 20.925, ..body(13.5, 400.0) }).color(theme.muted).wrap();
    let field = seek(
        &state.search,
        SEARCH,
        "Search characters",
        format!("Search {}…", count(people.len(), "character")),
        theme,
    )
    .on_edit(|app: &mut App| &mut app.personas.drafting.search);
    let wanted = Sought::read(&state.search.text);
    let found: Vec<Arc<Person>> = people.iter().filter(|person| wanted.finds(person)).cloned().collect();
    let list = if found.is_empty() {
        let none = match state.search.text.trim() {
            "" => "No characters yet.".to_owned(),
            wanted => format!("No character matches “{wanted}”."),
        };
        hint(none, theme)
    } else {
        // What it holds, as a number: the list only asks for its rows again when that is another.
        let version = found.iter().fold(app.look.revision, |hash, person| {
            hash.wrapping_mul(31).wrapping_add(Arc::as_ptr(person).addr() as u64)
        });
        let (count, found): (_, Rc<[Arc<Person>]>) = (found.len(), found.into());
        let (keys, hidden, theme) = (Rc::clone(&found), Arc::clone(&app.view.desk.hidden_tags), theme.clone());
        let list = col()
            .w_full()
            .gap(2.0)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                TALL,
                move |_: &App, n| Cow::from(format!("become {}", keys[n].card)),
                move |_: &App, n| candidate(&found[n], &hidden, &theme),
            )
            .virtual_rows_version(version);
        let list = col().key("characters to become").w_full().grow(1.0).min_h(0.0).pb(40.0).child(list);
        scrolls(list, &app.look.theme)
    };
    page.child(words).child(row().w_full().child(sought(field, theme))).child(list)
}

fn candidate(person: &Person, hidden: &[String], theme: &Theme) -> El {
    let shown = |tag: &&String| !hidden.iter().any(|hidden| hidden.to_lowercase() == tag.to_lowercase());
    let tags: Vec<&str> = person.facts.tags.iter().filter(shown).take(3).map(String::as_str).collect();
    let tags = if tags.is_empty() { "No tags".to_owned() } else { tags.join(" · ") };
    let name = text(person.who.name.as_str()).font(body(13.0, 500.0)).color(theme.text).truncate();
    let tags = text(tags).font(body(11.0, 400.0)).color(theme.faint).truncate();
    let card = Arc::clone(&person.card);
    row()
        .w_full()
        .items_center()
        .gap(12.0)
        .px(8.0)
        .py(7.0)
        .radius(14.0)
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label(person.who.name.clone())
        .help(format!("Make a persona from {}", person.who.name))
        .on_press(move |app: &mut App, _: &mut Tx| app.draft_from(&card))
        .child(tile(theme, &person.who, 40.0, 12.0, 17.0))
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(name).child(tags))
}

/// What a model made of a card.
fn made(app: &App, card: &Arc<str>, page: El, back: El) -> El {
    let theme = &app.look.theme;
    let state = &app.personas.drafting;
    let person = app.person(card);
    let name = person.map_or("this character", |person| &person.who.name);
    let label = if state.sure { "Discard draft?" } else { "Change card" };
    let why = if state.sure { "Click again to discard this draft" } else { "Pick a different card" };
    let other = row()
        .px(10.0)
        .py(4.0)
        .radius(14.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .help(why)
        .on_press(|app: &mut App, tx: &mut Tx| app.change_card(tx))
        .child(text(label).font(body(13.0, 400.0)).color(theme.muted).group_color(theme.text).nowrap());
    let other = disarms(other, |app| app.personas.drafting.sure = false);
    let top = row().w_full().items_center().justify_between().child(back).child(other);

    let kicker = text("MADE FROM").font(TextStyle { tracking: 0.66, ..body(11.0, 400.0) }).color(theme.faint);
    let only = "Only what the card actually states — anything it leaves out is left blank.";
    let texts = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(kicker)
        .child(text(name).font(body(13.0, 500.0)).color(theme.text).truncate())
        .child(text(only).font(body(11.0, 400.0)).color(theme.faint).wrap());
    let from = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .padding(10.0)
        .radius(16.0)
        .fill(theme.raised)
        .children(person.map(|person| tile(theme, &person.who, 44.0, 13.0, 19.0)))
        .child(texts);

    let stage = app.drafting_stage();
    let waits = matches!(stage, Stage::Asked);
    let boxed = || row().w_full().items_center().gap(10.0).px(12.0).py(8.0).radius(12.0).min_h(36.0);
    let font = body(13.0, 400.0);
    let going = match &stage {
        Stage::Asked => {
            let model = app.view.desk.model.as_ref().map(|model| format!(" with {}", model.name)).unwrap_or_default();
            let cancel = words("Cancel", font, theme.muted).on_press(|app: &mut App, _: &mut Tx| app.stop_drafting());
            let reading = text(format!("Reading {name}’s card{model}…")).font(font).color(theme.muted).wrap();
            let reading = reading.grow(1.0).shrink().min_w(0.0);
            Some(boxed().key("reading").fill(theme.raised).border(1.0, theme.line).child(reading).child(cancel))
        }
        Stage::Failed(why) => {
            let again = words("Try again", font, theme.danger).on_press(|app: &mut App, _: &mut Tx| app.draft());
            let why = text(&**why).font(font).color(theme.danger).wrap().grow(1.0).shrink().min_w(0.0);
            Some(boxed().key("failed").fill(theme.danger_soft).border(1.0, theme.danger_line).child(why).child(again))
        }
        Stage::Idle if state.takes.is_empty() => {
            let convert = plain(None, "Convert", theme).label(format!("Convert {name}"));
            Some(row().key("convert").child(convert.on_press(|app: &mut App, _: &mut Tx| app.draft())))
        }
        Stage::Idle => None,
    };
    let page = page.child(top).child(from).children(going);
    let Some(take) = state.takes.get(state.at) else { return page };

    let takes = (state.takes.len() > 1).then(|| {
        let takes = state.takes.iter().enumerate().map(|(n, take)| number(n, n == state.at, take.changed, theme));
        let kept = text("Every take is kept, edits too").font(body(11.0, 400.0)).color(theme.muted).nowrap().ml(4.0);
        row().key("takes").w_full().flex_wrap().items_center().gap(8.0).children(takes).child(kept)
    });
    let called = field(&take.name, NAME, FIELD, "", theme)
        .single_line()
        .label_static("Name")
        .on_edit_opt(|app: &mut App| app.personas.drafting.take().map(|take| &mut take.name))
        .on_input_change(|app: &mut App, _: &mut Tx| app.change_draft(false));
    let called = labelled("Name", called, Some("What {{user}} expands to, and the label on your messages."), theme);
    let about = lines(field(&take.text, TEXT, FIELD, "", theme), FIELD, 8.0)
        .label_static("Description")
        .on_edit_opt(|app: &mut App| app.personas.drafting.take().map(|take| &mut take.text))
        .on_input_change(|app: &mut App, _: &mut Tx| app.change_draft(true));
    let about = labelled("Description", about, Some("Available as {{persona}} wherever it is positioned."), theme);
    let tokens = take.tokens.map(|tokens| {
        let tokens = count(tokens, "token");
        text(tokens).font(body(11.0, 400.0)).color(theme.faint).nowrap().pin(None, Some(2.0), Some(0.0), None)
    });
    let long = take.tokens.is_some_and(|tokens| tokens > LONG).then(|| {
        let words = "Longer than a persona usually needs — this rides in every request. Trimming a line or two is \
                     worth it.";
        hint(words, theme)
    });

    let making = app.personas.making.is_some();
    // As tall as the button beside it.
    let keep =
        solid(if making { "Saving…" } else { "Save as persona" }, theme.accent, theme.accent_ink).h(32.0).radius(16.0);
    let keep = if making || waits || take.text.text.trim().is_empty() {
        off(keep)
    } else {
        keep.on_press(|app: &mut App, tx: &mut Tx| app.keep_draft(tx))
    };
    let again = plain(None, "Ask again", theme).help("Ask again — this keeps the take you have");
    let again = if making || waits { off(again) } else { again.on_press(|app: &mut App, _: &mut Tx| app.draft()) };
    let buttons = row().w_full().items_center().gap(8.0).child(keep).child(again);
    let draft = col().key("draft").w_full().min_w(0.0).gap(12.0).children(takes).child(called);
    page.child(draft.child(el().w_full().child(about).children(tokens)).children(long).child(buttons))
}

/// The way to one of the takes.
fn number(n: usize, here: bool, changed: bool, theme: &Theme) -> El {
    let words = text((n + 1).to_string()).font(mono(10.0));
    let ink = if here { theme.text } else { theme.muted };
    let number = row()
        .key(format!("take {n}"))
        .min_w(24.0)
        .h(24.0)
        .center()
        .px(6.0)
        .radius(7.0)
        .border(1.0, if here { theme.accent_line } else { theme.line })
        .hover_group()
        .cursor(Cursor::Pointer)
        .checked(here)
        .label(format!("Take {}{}", n + 1, if changed { ", edited" } else { "" }))
        .on_press(move |app: &mut App, _: &mut Tx| app.personas.drafting.at = n)
        .child(words.color(ink).group_color(theme.text));
    if here { number.fill(theme.accent_soft) } else { number }
}
