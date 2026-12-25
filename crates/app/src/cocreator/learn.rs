//! What a Co-Creator learns from: cards to write like, or presets to look things up in.

use std::sync::Arc;

use rune::{Align, Anim, Cursor, El, FileDialogOptions, TextEdit, Tx, col, el, row, text};
use serde_json::{Value, json};
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{Session, Talk};
use wackchatter_engine::workshop::{Example, ExampleSet, PARTS, switched};
use wackchatter_engine::{Command, Person, Sit, Work};
use wackchatter_story::random::Random;

use super::Armed;
use crate::app::App;
use crate::controls::{self, FIELD, act, act_again, chip, disarms, few, field, hint, plain, scrolls, seek, sought};
use crate::faces::tile;
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::island::Notice;
use crate::popup::{self, Popup};
use crate::theme::{Theme, body, display};

const SEEK: &str = "find something to learn from";
const NAME: &str = "name of the set";
/// The most there is to pick from at once.
const MOST: usize = 40;
const WIDTH: f32 = 380.0;

#[derive(Default)]
pub struct State {
    seek: TextEdit,
    /// The name of a set, while it is typed: of a new one, or of the one with this id.
    naming: Option<(Option<Arc<str>>, TextEdit)>,
    /// The sets are shown in place of what was picked.
    sets: bool,
}

/// What was picked, to be changed.
struct Picked {
    ids: Vec<(String, bool)>,
    parts: Vec<&'static str>,
}

pub fn title(kind: Kind) -> &'static str {
    match kind {
        Kind::Card => "Cards to write like",
        Kind::Preset => "Presets to learn from",
    }
}

impl App {
    pub fn open_learn(&mut self, tx: &mut Tx) {
        self.disarm_creation();
        if self.popup == Some(Popup::Learn) {
            self.popup = None;
            return;
        }
        self.cocreator.learn = State::default();
        self.popup = Some(Popup::Learn);
        tx.focus_when_shown(SEEK, false);
    }

    fn learn(&mut self, change: impl FnOnce(&mut Picked)) {
        let Some(session) = self.session().cloned() else { return };
        let ids = session.examples.picked.iter().map(|one| (one.id.to_string(), one.kept)).collect();
        let mut picked = Picked { ids, parts: session.examples.parts.clone() };
        change(&mut picked);
        let named = |kept: bool| -> Vec<&String> {
            picked.ids.iter().filter(|(_, is_kept)| *is_kept == kept).map(|(id, _)| id).collect()
        };
        let to = match session.kind {
            Kind::Card => json!({ "cards": named(false), "fields": switched(&picked.parts) }),
            Kind::Preset if picked.ids.is_empty() => Value::Null,
            Kind::Preset => json!({ "presets": named(false), "kept": named(true) }),
        };
        self.work(Work::Set { what: "examples".into(), to });
    }

    fn learn_from(&mut self, id: String, kept: bool) {
        controls::refill(&mut self.cocreator.learn.seek, "");
        self.learn(|picked| {
            if !picked.ids.contains(&(id.clone(), kept)) {
                picked.ids.push((id, kept));
            }
        });
    }

    /// Changes the sets, which every session has.
    fn change_sets(&mut self, change: impl FnOnce(&mut Vec<ExampleSet>)) {
        let mut sets = self.view.desk.workshop.sets.to_vec();
        change(&mut sets);
        let value = sets.iter().map(ExampleSet::write).collect();
        self.send(Command::Set { place: "coCreator/exampleSets".into(), value });
    }

    /// Keeps what is picked as a set, or gives one another name.
    fn name_set(&mut self) {
        let Some((id, edit)) = self.cocreator.learn.naming.take() else { return };
        let Some(session) = self.session().cloned() else { return };
        let typed = edit.text.trim().to_owned();
        self.cocreator.learn.sets = true;
        self.change_sets(|sets| match id {
            Some(id) => {
                if let Some(set) = sets.iter_mut().find(|set| set.id == id && !typed.is_empty()) {
                    set.name = typed.into();
                }
            }
            None => {
                let is_free = |name: &String| !sets.iter().any(|set| *set.name == **name);
                let free = (1..).map(|n| format!("Set {n}")).find(is_free).unwrap_or_default();
                sets.push(ExampleSet {
                    id: Random::new().uuid().into(),
                    name: if typed.is_empty() { free } else { typed }.into(),
                    cards: session.examples.picked.iter().map(|one| one.id.to_string()).collect(),
                    parts: session.examples.parts.clone(),
                });
            }
        });
    }

    /// Has the model look at all of them before it writes anything.
    fn analyse(&mut self, tx: &mut Tx) {
        self.popup = None;
        self.cocreator.side.open = false;
        self.to_the_end_of_talk(tx);
        self.work(Work::Say(self.view.desk.workshop.analysis.text.to_string()));
    }

    fn add_reference(&mut self, tx: &mut Tx) {
        let filters = vec![("Presets".into(), vec!["json".into()])];
        let title = "Add a preset to learn from".into();
        tx.open_file(
            FileDialogOptions { title, filters, ..FileDialogOptions::default() },
            |app: &mut App, picked, tx| match picked {
                Ok(Some(path)) => app.send(Command::Sessions(Sit::Keep(path))),
                Ok(None) => {}
                Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
            },
        );
    }
}

/// How much something comes to.
fn tokens(count: usize) -> String {
    format!("{} tokens", grouped(count as u64))
}

/// A line of a list, with its picture and its name.
fn line(key: String, name: &str, picture: El, about: Option<String>, theme: &Theme) -> El {
    let about = about.map(|about| text(about).font(body(12.0, 400.0)).color(theme.faint).nowrap());
    row()
        .key(key)
        .w_full()
        .min_h(42.0)
        .items_center()
        .gap(11.0)
        .px(8.0)
        .radius(12.0)
        .child(picture)
        .child(text(name.to_owned()).font(body(14.0, 500.0)).color(theme.text).truncate().grow(1.0).min_w(0.0))
        .children(about)
}

fn sign(theme: &Theme) -> El {
    let round = el().size(30.0, 30.0).center().radius(9.0).fill(theme.accent_soft);
    round.child(icon(&icons::SLIDERS, 14.0, theme.accent))
}

/// Something that was picked.
fn chosen(session: &Session, one: &Example, theme: &Theme) -> El {
    let picture = match session.kind {
        Kind::Card => tile(theme, &one.who, 30.0, 9.0, 13.0),
        Kind::Preset => sign(theme),
    };
    let about = match (one.tokens, session.kind) {
        (None, _) => Some("Not there any more".to_owned()),
        (Some(count), Kind::Card) => Some(tokens(count)),
        _ => None,
    };
    let (id, kept) = (one.id.to_string(), one.kept);
    let off = act(&icons::CLOSE, "Don’t learn from this", None, theme);
    let off = off.on_press(move |app: &mut App, _: &mut Tx| {
        app.learn(|picked| picked.ids.retain(|(other, is_kept)| *other != id || *is_kept != kept));
    });
    let whole = line(format!("learns from {}", one.id), &one.who.name, picture, about, theme).pr(3.0);
    whole.fill(theme.raised).child(off)
}

pub fn sheet(app: &App, session: &Session, tall: f32) -> El {
    let theme = &app.look.theme;
    let state = &app.cocreator.learn;
    let is_card = session.kind == Kind::Card;
    let examples = &session.examples;
    let name = text(title(session.kind)).font(display(16.0, 700.0)).color(theme.text).nowrap();
    let sum = (examples.tokens > 0).then(|| {
        text(tokens(examples.tokens)).font(body(12.0, 400.0)).color(theme.faint).nowrap().font_features([(*b"tnum", 1)])
    });
    let sets = &app.view.desk.workshop.sets;
    let which = (is_card && (!sets.is_empty() || !examples.picked.is_empty())).then(|| {
        let sides = [("Cards", !state.sets), ("Sets", state.sets)];
        few("What is shown", sides, theme, |app, n, _| app.cocreator.learn.sets = n == 1)
    });
    let head = row().key("head").w_full().items_center().gap(10.0).px(4.0).child(name).children(sum);
    let head = head.child(el().grow(1.0)).children(which);
    let sheet = popup::sheet(theme, WIDTH, 14.0).gap(12.0).role("dialog").label_static(title(session.kind)).child(head);
    if is_card && state.sets {
        return sheet.children(sets_page(app, session));
    }
    let about = if is_card {
        "The Co-Creator reads them whole, for how they are written and not for what is in them."
    } else {
        "The Co-Creator can look things up in them, a block at a time. It never changes them."
    };
    let about = (examples.picked.is_empty()).then(|| hint(about, theme).key("about").px(4.0));
    let picked = (!examples.picked.is_empty()).then(|| {
        let picked = examples.picked.iter().map(|one| chosen(session, one, theme));
        col()
            .key("what was picked")
            .w_full()
            .child(scrolls(col().key("picked").w_full().max_h(180.0).gap(4.0).children(picked), theme))
    });
    // The lists scroll by themselves, and in a very low window all of it does.
    let all =
        col().key("all of it").w_full().max_h((tall - 190.0).max(200.0)).gap(12.0).children(about).children(picked);
    let all = if is_card {
        all.child(cards(app, session)).child(sees(session, theme)).child(foot(app, session, theme))
    } else {
        let add = plain(Some(&icons::PLUS), "Add a file", theme);
        let add = add.help("A preset that is only there to learn from. Your chats don’t list it");
        let add = add.on_press(|app: &mut App, tx: &mut Tx| app.add_reference(tx));
        all.child(presets(app, session)).child(row().w_full().justify_end().child(add))
    };
    sheet.child(scrolls(all, theme))
}

/// A list to pick from, with a field over it.
fn picks(app: &App, hint: &'static str, found: Vec<El>, first: Option<(String, bool)>, more: Option<String>) -> El {
    let theme = &app.look.theme;
    let field = seek(&app.cocreator.learn.seek, SEEK, hint, format!("{hint} …"), theme)
        .on_edit(|app: &mut App| &mut app.cocreator.learn.seek)
        .on_submit(move |app: &mut App, _: &mut Tx| {
            if let Some((id, kept)) = first.clone() {
                app.learn_from(id, kept);
            }
        });
    let nothing = app.cocreator.learn.seek.text.trim().is_empty();
    let none = if nothing { "There are no others." } else { "Nothing by that name." };
    let none = found.is_empty().then(|| controls::hint(none, theme).px(8.0).py(6.0));
    let more = more.map(|more| controls::hint(more, theme).px(8.0).py(6.0));
    let list = col().key("to pick from").w_full().max_h(176.0).children(found).children(none).children(more);
    let whole = col().key("others").w_full().gap(6.0);
    whole.child(row().w_full().child(sought(field, theme))).child(scrolls(list, theme))
}

fn takes(line: El, id: String, kept: bool, theme: &Theme) -> El {
    line.cursor(Cursor::Pointer)
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .hover_group()
        .on_press(move |app: &mut App, _: &mut Tx| app.learn_from(id.clone(), kept))
}

fn cards(app: &App, session: &Session) -> El {
    let theme = &app.look.theme;
    let looks_for = app.cocreator.learn.seek.text.trim().to_lowercase();
    let free = |person: &&Arc<Person>| {
        // A card has nothing to learn from itself.
        session.file.as_deref() != Some(&*person.card)
            && !session.examples.picked.iter().any(|one| one.id == person.card)
            && person.who.name.to_lowercase().contains(&looks_for)
    };
    let mut found: Vec<&Arc<Person>> = app.view.people.iter().filter(free).collect();
    let more = found.len().saturating_sub(MOST);
    found.truncate(MOST);
    let first = found.first().map(|person| (person.card.to_string(), false));
    let rows = found.iter().map(|person| {
        let picture = tile(theme, &person.who, 30.0, 9.0, 13.0);
        let line = line(format!("could learn from {}", person.card), &person.who.name, picture, None, theme);
        takes(line.label(person.who.name.clone()), person.card.to_string(), false, theme)
    });
    let rows = rows.collect();
    let more = (more > 0).then(|| format!("{} more. Type a name to find them.", grouped(more as u64)));
    picks(app, "Add a card", rows, first, more)
}

fn presets(app: &App, session: &Session) -> El {
    let theme = &app.look.theme;
    let looks_for = app.cocreator.learn.seek.text.trim().to_lowercase();
    let own =
        app.view.bench.names.iter().filter(|name| session.file.as_deref() != Some(name)).map(|name| (name, false));
    let kept = app.view.desk.workshop.kept.iter().map(|name| (name, true));
    let free = |(name, kept): &(&String, bool)| {
        !session.examples.picked.iter().any(|one| *one.id == ***name && one.kept == *kept)
            && name.to_lowercase().contains(&looks_for)
    };
    let found: Vec<(&String, bool)> = own.chain(kept).filter(free).collect();
    let first = found.first().map(|(name, kept)| ((*name).clone(), *kept));
    let rows = found.iter().map(|(name, kept)| {
        let about = kept.then(|| "Only to learn from".to_owned());
        let key = format!("could learn from {name}{}", if *kept { ", kept" } else { "" });
        let line = line(key, name, sign(theme), about, theme).label((*name).clone());
        let line = takes(line, (*name).clone(), *kept, theme);
        if *kept { line.pr(3.0).child(throws(app, name, theme)) } else { line }
    });
    let rows = rows.collect();
    picks(app, "Add a preset", rows, first, None)
}

/// Deletes a preset that was only there to learn from.
fn throws(app: &App, name: &str, theme: &Theme) -> El {
    let armed = Armed::Reference(name.to_owned());
    let is_armed = app.cocreator.armed.as_ref() == Some(&armed);
    let button =
        if is_armed { act_again("Click again to delete", theme) } else { act(&icons::TRASH, "Delete it", None, theme) };
    let button = button.on_press(move |app: &mut App, _: &mut Tx| {
        if app.cocreator.armed.as_ref() == Some(&armed) {
            app.disarm_creation();
            if let Armed::Reference(name) = &armed {
                app.send(Command::Sessions(Sit::Drop(name.clone())));
            }
        } else {
            app.cocreator.armed = Some(armed.clone());
        }
    });
    disarms(button, App::disarm_creation)
}

/// Which parts of the cards the model is shown.
fn sees(session: &Session, theme: &Theme) -> El {
    let label = text("What it sees of each, besides the name").font(body(12.0, 600.0)).color(theme.muted).px(4.0);
    let chips = PARTS.iter().map(|(part, name, _)| {
        let on = session.examples.parts.contains(part);
        chip(*name, on, theme).on_press(move |app: &mut App, _: &mut Tx| {
            app.learn(|picked| if on { picked.parts.retain(|other| other != part) } else { picked.parts.push(part) });
        })
    });
    let chips = row().w_full().flex_wrap().gap(6.0).px(4.0).children(chips);
    col().key("what it sees").w_full().gap(8.0).child(label).child(chips)
}

/// What there is to do with the cards that are picked.
fn foot(app: &App, session: &Session, theme: &Theme) -> El {
    if let Some((None, edit)) = &app.cocreator.learn.naming {
        return names(edit, theme);
    }
    let none = session.examples.picked.is_empty();
    let asks = &app.view.desk.workshop.analysis.text;
    let done = session.talk.iter().any(|talk| matches!(talk, Talk::You { text, .. } if text == asks));
    let analyse = plain(Some(&icons::SPARKLES), if done { "Analyse them again" } else { "Analyse them" }, theme);
    let analyse = analyse.help("Has the Co-Creator say what it takes from each of them, before it writes anything");
    let analyse = if none || session.live.is_some() || session.model.is_none() {
        controls::off(analyse)
    } else {
        analyse.on_press(|app: &mut App, tx: &mut Tx| app.analyse(tx))
    };
    let save = plain(None, "Save as a set", theme);
    let save = if none {
        controls::off(save)
    } else {
        save.on_press(|app: &mut App, tx: &mut Tx| {
            app.cocreator.learn.naming = Some((None, TextEdit::default()));
            tx.focus_when_shown(NAME, false);
        })
    };
    row().key("foot").w_full().items_center().justify_between().child(save).child(analyse)
}

/// The field for the name of a set.
fn names(edit: &TextEdit, theme: &Theme) -> El {
    let field = field(edit, NAME, FIELD, "What to call this set", theme)
        .single_line()
        .grow(1.0)
        .label_static("Name of the set")
        .on_edit_opt(|app: &mut App| app.cocreator.learn.naming.as_mut().map(|(_, edit)| edit))
        .on_submit(|app: &mut App, _: &mut Tx| app.name_set())
        .on_escape(|app: &mut App, _: &mut Tx| app.cocreator.learn.naming = None);
    let save = plain(None, "Save", theme).on_press(|app: &mut App, _: &mut Tx| app.name_set());
    row().key("naming").w_full().items_center().gap(8.0).child(field).child(save)
}

/// The sets there are, each to be used here.
fn sets_page(app: &App, session: &Session) -> Vec<El> {
    let theme = &app.look.theme;
    let state = &app.cocreator.learn;
    let sets = &app.view.desk.workshop.sets;
    let naming =
        |id: &Arc<str>| state.naming.as_ref().filter(|(naming, _)| naming.as_ref() == Some(id)).map(|(_, edit)| edit);
    let rows = sets.iter().map(|set| {
        if let Some(edit) = naming(&set.id) {
            return names(edit, theme).key(format!("naming {}", set.id));
        }
        let ids = session.examples.picked.iter().map(|one| &*one.id);
        let here = ids.eq(set.cards.iter().map(String::as_str)) && session.examples.parts.len() == set.parts.len();
        let cards = set.cards.iter().map(|card| {
            let person = app.view.people.iter().find(|person| *person.card == **card);
            person.map_or_else(|| card.trim_end_matches(".png").to_owned(), |person| person.who.name.clone())
        });
        let cards = cards.collect::<Vec<_>>().join(", ");
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(1.0)
            .child(text(&*set.name).font(body(14.0, 600.0)).color(theme.text).truncate().w_full())
            .child(text(cards).font(body(12.5, 400.0)).color(theme.faint).truncate().w_full());
        let uses = set.clone();
        let (id, called) = (Arc::clone(&set.id), Arc::clone(&set.name));
        let rename = act(&icons::PENCIL, "Rename this set", None, theme).on_press(move |app: &mut App, tx: &mut Tx| {
            app.cocreator.learn.naming = Some((Some(Arc::clone(&id)), TextEdit::new(&*called)));
            tx.focus_when_shown(NAME, true);
        });
        let line = row()
            .key(format!("set {}", set.id))
            .w_full()
            .items_center()
            .gap(4.0)
            .pl(12.0)
            .pr(5.0)
            .py(8.0)
            .radius(14.0)
            .cursor(Cursor::Pointer)
            .label(format!("Use {}", set.name))
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.cocreator.learn.sets = false;
                app.learn(|picked| {
                    picked.ids = uses.cards.iter().map(|card| (card.clone(), false)).collect();
                    picked.parts.clone_from(&uses.parts);
                });
            });
        let line = if here { line.fill(theme.accent_soft) } else { line.fill(theme.raised).hover_fill(theme.hover) };
        line.child(words).child(rename).child(forgets(app, &set.id, theme))
    });
    let rows: Vec<El> = rows.collect();
    if rows.is_empty() {
        let none = "Cards you like to learn from together can be kept as a set, for every session.";
        return vec![hint(none, theme).align(Align::Center).w_full().py(20.0)];
    }
    vec![scrolls(col().key("sets").w_full().max_h(360.0).gap(5.0).children(rows), theme)]
}

fn forgets(app: &App, id: &Arc<str>, theme: &Theme) -> El {
    let is_armed = app.cocreator.armed == Some(Armed::Set(Arc::clone(id)));
    let button = if is_armed {
        act_again("Click again to delete", theme)
    } else {
        act(&icons::TRASH, "Delete this set", None, theme)
    };
    let id = Arc::clone(id);
    let button = button.on_press(move |app: &mut App, _: &mut Tx| {
        if app.cocreator.armed == Some(Armed::Set(Arc::clone(&id))) {
            app.disarm_creation();
            app.change_sets(|sets| sets.retain(|set| set.id != id));
        } else {
            app.cocreator.armed = Some(Armed::Set(Arc::clone(&id)));
        }
    });
    disarms(button, App::disarm_creation)
}

#[cfg(any(debug_assertions, test))]
impl App {
    pub fn show_sets(&mut self) {
        self.cocreator.learn.sets = true;
    }
}
