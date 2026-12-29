//! The lorebooks: which of them this chat draws on, what the last reply took from each, and the
//! place to write in them. Whatever is changed counts for the next reply at once.

mod book;
mod entry;
mod find;
mod why;

pub use self::book::{ENTRIES, in_studio};

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use rune::{Cursor, El, FileDialogOptions, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::SortableState;
use serde_json::Value;
use wackchatter_engine::{Command, Leaf, Person, Shelve, Tome};
use wackchatter_story::js;
use wackchatter_story::lore::{Entry, Lore, Owner};

use self::entry::Editor;
use self::why::Mark;
use crate::app::App;
use crate::controls::{
    self, digits, fold, follow_number, heading, hint, in_a_number, quiet, refill, scrolls, tag, toggle,
};
use crate::faces::tile;
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::island::Notice;
use crate::margin::{AFTER, BEFORE, Tool};
use crate::theme::{LEADING, Theme, body, mono};

/// What somebody is doing with them. As with the preset, what is written here is newer than what the
/// engine says until the engine has heard of all of it.
#[derive(Default)]
pub struct Lorebooks {
    /// The last thing the engine was told to do with them ([`App::heard`]).
    sent: u64,
    /// The book that was open last, to begin with the next time.
    book: Option<Tome>,
    filter: Filter,
    /// The filter to open the next book with.
    wanted: Option<Filter>,
    /// What the last reply did with the book that is open, and what that was worked out from.
    marks: HashMap<u64, Mark>,
    marked: Option<(Tome, Option<Arc<Lore>>)>,
    /// The entries that are listed, and a number that is another one whenever they are.
    shown: Rc<[Arc<Entry>]>,
    laid: u64,
    /// The entry that was open last, which is where the list is.
    last: Option<u64>,
    /// The list that was brought there: of which book, and whether an entry is beside it.
    brought: Option<(Tome, Option<u64>)>,
    /// The name of the book, and the last one it was asked to have.
    name: TextEdit,
    named: Option<String>,
    editor: Option<Editor>,
    /// What is in the field of each number, and the one somebody types in.
    numbers: HashMap<&'static str, TextEdit>,
    typing: Option<&'static str>,
    sorting: SortableState,
    unfolded: HashSet<&'static str>,
    /// What another press deletes.
    armed: Option<Armed>,
    /// The command that adds an entry to a card's book.
    added: Option<u64>,
}

/// Where somebody was in the tool.
#[derive(Default)]
pub struct Bookmark(Option<Tome>, Option<u64>);

/// Which entries of a book are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Fired,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Armed {
    Book,
    Entry,
}

/// How lore is looked for: what each number is called, what it is about, and the least it can be. The
/// share is one of a hundred.
const SCAN: [(&str, &str, &str, f64); 4] = [
    ("depth", "Scan depth", "Recent messages searched for keys", 0.0),
    ("budget", "Budget", "How much of the model’s room lore keeps once a chat fills it (%)", 0.0),
    ("budgetCap", "Budget cap", "Tokens, always; 0 means no cap", 0.0),
    ("maxRecursionSteps", "Max recursion steps", "How many times entries may set off others", 1.0),
];
const SCANNING: &str = "Scan settings";
/// What is folded away about an entry, and has words in it.
const MATCHING: &str = "Matching";
const CHANCES: &str = "Chance and groups";

/// This number, or as near to it as its field goes.
fn nearest(field: &str, number: f64) -> f64 {
    match field {
        "budget" | "probability" => number.clamp(0.0, 100.0),
        "maxRecursionSteps" => number.max(1.0),
        "order" => number,
        _ => number.max(0.0),
    }
}

fn count(entries: usize) -> String {
    format!("{} {}", grouped(entries as u64), if entries == 1 { "entry" } else { "entries" })
}

fn files(title: &str) -> FileDialogOptions {
    let filters = vec![("Lorebooks".into(), vec!["json".into()])];
    FileDialogOptions { title: title.into(), filters, ..FileDialogOptions::default() }
}

impl App {
    fn shelve(&mut self, what: Shelve) {
        self.lorebooks.sent = self.order(Command::Lore(what));
    }

    /// The name of the file that is open.
    fn file_name(&self) -> Option<Arc<str>> {
        match &self.view.books.open.as_ref()?.tome {
            Tome::Shelf(name) => Some(Arc::clone(name)),
            Tome::Card | Tome::Studio => None,
        }
    }

    /// The book that is open, if it can be written in here. The one in a card can in the Studio only.
    fn writable(&self) -> Option<Tome> {
        let open = self.view.books.open.as_ref()?;
        (open.tome != Tome::Card).then(|| open.tome.clone())
    }

    /// Opens the lorebook in the card that is worked on in the Studio, at its first entry. Returns
    /// where the tool was, for [`Self::leave_card_book`].
    pub fn begin_card_book(&mut self) -> Bookmark {
        let first = self.crafted().and_then(|card| card.work.book().entries().first().map(|entry| entry.uid()));
        let before = std::mem::take(&mut self.lorebooks);
        self.shelve(Shelve::Look(Some(Leaf { book: Some(Tome::Studio), entry: first })));
        Bookmark(before.book, before.last)
    }

    pub fn leave_card_book(&mut self, Bookmark(book, last): Bookmark) {
        self.lorebooks = Lorebooks { book, last, ..Lorebooks::default() };
        self.shelve(Shelve::Look(None));
    }

    pub fn add_card_entry(&mut self) {
        self.shelve(Shelve::Add(Tome::Studio));
        self.lorebooks.added = Some(self.lorebooks.sent);
    }

    /// Puts the caret in the name of an entry that was added beside another one. Before the engine has
    /// made it, that would be the field of the other.
    pub fn name_new_entry(&mut self, tx: &mut Tx) {
        if self.lorebooks.added.is_some_and(|number| self.heard(number)) {
            self.lorebooks.added = None;
            if let Some(editor) = &self.lorebooks.editor {
                tx.focus_when_shown_in(format!("entry {}", editor.uid), entry::MEMO, false);
            }
        }
    }

    /// Reads them for as long as somebody looks.
    pub fn begin_lorebooks(&mut self) {
        let book = self.lorebooks.book.clone();
        self.shelve(Shelve::Look(Some(Leaf { book, entry: None })));
    }

    pub fn leave_lorebooks(&mut self) {
        let left = std::mem::take(&mut self.lorebooks);
        (self.lorebooks.book, self.lorebooks.last) = (left.book, left.last);
        self.shelve(Shelve::Look(None));
    }

    pub fn open_book(&mut self, book: Option<Tome>) {
        if book.is_none() {
            (self.lorebooks.book, self.lorebooks.last) = (None, None);
        }
        self.shelve(Shelve::Look(Some(Leaf { book, entry: None })));
    }

    /// Has the list be where the last entry is. Rune can do that by itself, and leaves it out when the pointer
    /// happens to be over something else in that very frame.
    pub fn follow_entry(&mut self, tx: &mut Tx) {
        let state = &mut self.lorebooks;
        let Some(open) = self.view.books.open.as_ref().filter(|_| state.book.is_some()) else { return };
        let beside = state.editor.as_ref().map(|editor| editor.uid);
        let now = Some((open.tome.clone(), beside));
        if state.brought == now {
            return;
        }
        let was = std::mem::replace(&mut state.brought, now);
        let same = was.is_some_and(|(tome, was)| tome == open.tome && was.is_some() == beside.is_some());
        let Some(last) = state.last else { return };
        let page = if beside.is_some() { book::RAIL } else { book::PAGE };
        // A list that can be sorted has names of its own for its rows. The other one isn't there then, and asking
        // for what isn't there does nothing.
        for row in [last.to_string(), format!("{}-item-{last}", book::ENTRIES)] {
            if same {
                tx.scroll_center_unless_visible_in(page, row);
            } else {
                // It has only just come, and is there from the start.
                tx.scroll_center_in_instant(page, row);
            }
        }
    }

    /// Opens an entry of the book that is open, or closes the one that is.
    pub fn turn_entry(&mut self, uid: Option<u64>) {
        let Some(open) = &self.view.books.open else { return };
        let entry = uid.filter(|uid| open.entry != Some(*uid));
        let book = Some(open.tome.clone());
        self.shelve(Shelve::Look(Some(Leaf { book, entry })));
    }

    /// Shows what the last reply took from the book that gave it most.
    pub fn show_lore(&mut self, tx: &mut Tx) {
        let lore = self.view.chat.as_ref().and_then(|chat| chat.lore.clone());
        if let Some(busiest) = lore.and_then(|lore| why::busiest(&lore)) {
            (self.lorebooks.book, self.lorebooks.wanted) = (Some(busiest.clone()), Some(Filter::Fired));
            if self.margin.tool == Some(Tool::Lorebooks) {
                self.lorebooks.filter = Filter::Fired;
                return self.open_book(Some(busiest));
            }
        }
        self.open_tool(Some(Tool::Lorebooks), tx);
    }

    fn filter_entries(&mut self, filter: Filter) {
        self.lorebooks.filter = filter;
        self.lay_entries();
    }

    /// Works out which entries are listed.
    fn lay_entries(&mut self) {
        let state = &mut self.lorebooks;
        let all = self.view.books.open.as_ref().map(|open| &open.entries);
        let shown = |entry: &&Arc<Entry>| match state.filter {
            Filter::All => true,
            Filter::Fired => matches!(state.marks.get(&entry.uid()), Some(Mark::Fired(_))),
            Filter::Skipped => matches!(state.marks.get(&entry.uid()), Some(Mark::Skipped(_))),
        };
        state.shown = all.into_iter().flat_map(|all| all.iter()).filter(shown).cloned().collect();
        state.laid += 1;
    }

    /// Takes in what became of the books, and of the reply that drew on them last.
    pub fn tend_lorebooks(&mut self) {
        let in_studio = self.is_on_card_book();
        if !(in_studio || self.margin.tool == Some(Tool::Lorebooks)) || !self.heard(self.lorebooks.sent) {
            return;
        }
        let (case, chat) = (Arc::clone(&self.view.books), self.view.chat.clone());
        let state = &mut self.lorebooks;
        let scan = [case.scan.reach, case.scan.share, case.scan.cap, case.scan.rounds];
        for ((field, ..), number) in SCAN.iter().zip(scan) {
            state.follow(field, number);
        }
        let Some(open) = &case.open else {
            (state.editor, state.marked, state.armed) = (None, None, None);
            return if in_studio { self.lay_entries() } else { self.widen(false) };
        };
        if state.book.as_ref() != Some(&open.tome) || state.marked.is_none() {
            state.filter = state.wanted.take().unwrap_or_default();
            state.book = Some(open.tome.clone());
            state.named = None;
            state.name = TextEdit::new(&*open.name);
        }
        let lore = chat.and_then(|chat| chat.lore.clone());
        let same = state.marked.as_ref().is_some_and(|(tome, was)| {
            *tome == open.tome && was.as_ref().map(Arc::as_ptr) == lore.as_ref().map(Arc::as_ptr)
        });
        if !same {
            state.marks = lore.as_deref().map(|lore| why::marks(lore, &open.tome)).unwrap_or_default();
            state.marked = Some((open.tome.clone(), lore));
        }
        let entry = open.entry.and_then(|uid| open.entry(uid));
        match (entry, &mut state.editor) {
            (Some(entry), Some(editor)) if editor.uid == entry.uid() => editor.follow(entry),
            (Some(entry), _) => {
                state.editor = Some(Editor::new(entry));
                (state.armed, state.typing, state.last) = (None, None, Some(entry.uid()));
            }
            (None, _) => state.editor = None,
        }
        if let Some(entry) = entry {
            let reach = entry.get("scanDepth").and_then(Value::as_f64).unwrap_or(case.scan.reach);
            state.follow("scanDepth", reach);
            for field in ["order", "probability", "groupWeight"] {
                state.follow(field, entry.number(field));
            }
        }
        let wide = entry.is_some();
        self.lay_entries();
        if !in_studio {
            self.widen(wide);
        }
    }

    /// Takes in the number in a field, or one that is this much more.
    fn count_in(&mut self, field: &'static str, step: Option<f64>) {
        let Some(edit) = self.lorebooks.numbers.get_mut(field) else { return };
        let Some(typed) = js::number(&edit.text) else { return };
        let number = nearest(field, typed + step.unwrap_or(0.0));
        if step.is_some() {
            refill(edit, js::number_to_string(number));
        }
        let value = js::json_number(number);
        if SCAN.iter().any(|(scan, ..)| *scan == field) {
            self.shelve(Shelve::Scan { what: field, value });
        } else {
            self.put_entry(field, value);
        }
    }

    fn turn_lore_fold(&mut self, fold: &'static str) {
        if !self.lorebooks.unfolded.remove(fold) {
            self.lorebooks.unfolded.insert(fold);
        }
    }

    /// For the pictures of it.
    #[cfg(any(debug_assertions, test))]
    pub fn unfold_lore(&mut self, folds: &[&'static str]) {
        self.lorebooks.unfolded.extend(folds);
    }

    pub fn import_lorebook(&mut self, tx: &mut Tx) {
        tx.open_file(files("Import a lorebook"), |app: &mut App, picked, tx| match picked {
            Ok(Some(path)) => app.shelve(Shelve::Import(path)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    /// Whether another press means it. The first one only asks.
    fn sure_to(&mut self, what: Armed) -> bool {
        let sure = self.lorebooks.armed == Some(what);
        self.lorebooks.armed = (!sure).then_some(what);
        sure
    }
}

impl Lorebooks {
    fn follow(&mut self, field: &'static str, number: f64) {
        let typing = self.typing == Some(field);
        follow_number(self.numbers.entry(field).or_default(), number, typing, |typed| nearest(field, typed));
    }
}

/// Whoever goes elsewhere has thought better of it.
fn disarms(button: El) -> El {
    controls::disarms(button, |app| app.lorebooks.armed = None)
}

/// Has a field take in a number as it is typed, and step up and down.
fn counts(field: El, name: &'static str) -> El {
    field
        .on_edit_opt(move |app: &mut App| app.lorebooks.numbers.get_mut(name))
        .on_input_key(move |app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let step = match &event.key {
                Key::Up => 1.0,
                Key::Down => -1.0,
                Key::Text(typed) if !event.mods.cmd && !event.mods.ctrl => return !in_a_number(typed),
                _ => return false,
            };
            app.count_in(name, Some(step));
            true
        })
        .on_input_change(move |app: &mut App, _: &mut Tx| app.count_in(name, None))
        .on_focus_change(move |app: &mut App, on, _: &mut Tx| {
            app.lorebooks.typing = on.then_some(name);
            if !on {
                app.tend_lorebooks();
            }
        })
}

/// A number with what it is about.
fn number(app: &App, field: &'static str, name: &'static str, about: String) -> El {
    let theme = &app.look.theme;
    let empty = TextEdit::default();
    let edit = app.lorebooks.numbers.get(field).unwrap_or(&empty);
    let about = text(about).font(body(11.5, 400.0)).color(theme.faint).wrap().min_w(0.0);
    let name_of = text(name).font(body(13.0, 400.0)).color(theme.soft).wrap();
    let words = col().grow(1.0).min_w(0.0).child(name_of).child(about);
    let edit = counts(digits(edit, 76.0, theme).key(field).label_static(name), field);
    row().w_full().items_center().gap(10.0).py(3.0).child(words).child(edit)
}

pub fn title(app: &App) -> String {
    app.view.books.open.as_ref().map_or_else(|| "Lorebooks".into(), |open| open.name.to_string())
}

/// What is said under that.
pub fn about(app: &App) -> String {
    let case = &app.view.books;
    match &case.open {
        None => {
            let books = case.books.len();
            let books = format!("{} {}", grouped(books as u64), if books == 1 { "book" } else { "books" });
            format!("{books} · what each reply drew on")
        }
        Some(open) if open.tome != Tome::Shelf(Arc::clone(&open.name)) => "Inside the card".into(),
        Some(open) => {
            let people = app.view.people.iter().map(|person| &**person);
            linked(people.filter(|one| one.facts.linked.as_deref() == Some(&*open.name)))
        }
    }
}

/// Who asks for a book, in words.
fn linked<'a>(people: impl Iterator<Item = &'a Person>) -> String {
    let names: Vec<&str> = people.map(|person| person.who.name.as_str()).collect();
    match names.as_slice() {
        [] => "Not linked to a card".into(),
        [one] => format!("Linked to {one}"),
        [one, other] => format!("Linked to {one} and {other}"),
        [one, other, rest @ ..] => format!("Linked to {one}, {other} and {} more", rest.len()),
    }
}

pub fn view(app: &App, window: f32) -> El {
    let whole = col().key("lorebooks tool").w_full().pt(8.0);
    let whole = match app.view.books.refused.as_ref() {
        Some(why) => whole.child(refused(why, &app.look.theme)),
        None => whole,
    };
    whole.child(match &app.view.books.open {
        Some(open) => book::view(app, open, window),
        None => shelf(app),
    })
}

/// That something isn't on the disk.
fn refused(why: &str, theme: &Theme) -> El {
    let words = text(why).font(body(12.5, 400.0)).color(theme.danger).wrap().shrink().min_w(0.0).grow(1.0);
    let retry = controls::ghost("Retry save", theme).on_press(|app: &mut App, _: &mut Tx| app.send(Command::Save));
    let said = row().w_full().items_center().gap(10.0).child(words).child(retry).role("alert");
    col().w_full().pr(BEFORE).pb(12.0).pl(AFTER).child(said)
}

/// All of them, those this chat draws on first.
fn shelf(app: &App) -> El {
    let theme = &app.look.theme;
    let (case, chat) = (&app.view.books, app.view.chat.as_ref());
    let lore = chat.and_then(|chat| chat.lore.as_deref());
    let mut faces: HashMap<&str, Vec<&Person>> = HashMap::new();
    for person in app.view.people.iter() {
        if let Some(book) = person.facts.linked.as_deref() {
            faces.entry(book).or_default().push(person);
        }
    }
    let fired = |tome: &Tome| lore.map_or(0, |lore| why::fired(lore, tome));
    let drawn = chat.map(|chat| &*chat.books).unwrap_or_default();
    let own = drawn.iter().find(|book| book.owner == Owner::Card);
    let own = own.map(|book| one(app, Tome::Card, &book.name, Some(book.entries), &[], fired(&Tome::Card)));
    let feeds = |name: &str| drawn.iter().any(|book| book.owner != Owner::Card && *book.name == *name);
    let row_of = |(name, entries): &(Arc<str>, Option<usize>)| {
        let tome = Tome::Shelf(Arc::clone(name));
        let fired = fired(&tome);
        one(app, tome, name, *entries, faces.get(&**name).map_or(&[], |all| all), fired)
    };
    let here: Vec<El> = own.into_iter().chain(case.books.iter().filter(|(name, _)| feeds(name)).map(row_of)).collect();
    let others: Vec<El> = case.books.iter().filter(|(name, _)| !feeds(name)).map(row_of).collect();

    let group = |key: &'static str| col().key(key).w_full().gap(8.0);
    let rows = |rows: Vec<El>| col().w_full().gap(2.0).children(rows);
    let some = !here.is_empty();
    let here = some.then(|| {
        let last = lore.map(|lore| format!("last reply: {} fired", count(lore.fired.len())));
        group("this chat").child(heading("This chat", last, theme)).child(rows(here))
    });
    let nothing = if case.books.is_empty() { "No lorebooks yet." } else { "Every book is in use here." };
    let others = if others.is_empty() { hint(nothing, theme) } else { rows(others) };
    let new = quiet(&icons::PLUS, "New book", theme.muted, theme)
        .on_press(|app: &mut App, _: &mut Tx| app.shelve(Shelve::New));
    let import = quiet(&icons::UPLOAD, "Import", theme.muted, theme)
        .on_press(|app: &mut App, tx: &mut Tx| app.import_lorebook(tx));
    let books = group("books")
        .child(heading(if some { "Other books" } else { "Your books" }, None, theme))
        .child(others)
        .child(row().w_full().flex_wrap().gap(6.0).child(new).child(import));
    let page = col().key("shelf").w_full().grow(1.0).min_h(0.0).pr(BEFORE).pb(60.0).pl(AFTER).gap(16.0);
    scrolls(page.children(here).child(books).child(scanning(app)), theme)
}

/// A book in the list.
fn one(app: &App, tome: Tome, name: &str, entries: Option<usize>, people: &[&Person], fired: usize) -> El {
    let theme = &app.look.theme;
    let card = tome == Tome::Card;
    const LINE: TextStyle = TextStyle { line_height: 12.0 * LEADING, ..body(12.0, 400.0) };
    let faces = el().w(40.0).h(40.0);
    let faces = if people.is_empty() {
        let sign = icon(&icons::BOOK, icons::SMALL, theme.faint);
        faces.child(el().absolute(4.0, 4.0).w(32.0).h(32.0).radius(10.0).center().fill(theme.raised).child(sign))
    } else {
        let ring = |face: El| face.focus_ring(0.0, 0.0, theme.island).border(0.0, theme.island);
        faces.children(people.iter().take(2).enumerate().map(|(n, person)| {
            let at = 9.0 * n as f32 - 2.0;
            // The line around it is what tells it from the one it lies on.
            let face = ring(tile(theme, &person.who, 32.0, 10.0, 14.0));
            el().absolute(at, at).padding(2.0).radius(12.0).fill(theme.island).child(face)
        }))
    };
    let whose = if card { "Inside the card".to_owned() } else { linked(people.iter().copied()) };
    let said = match entries {
        Some(entries) => format!("{whose} · {}", count(entries)),
        None => "Can’t be read".into(),
    };
    let title = TextStyle { line_height: 14.0 * LEADING, ..body(14.0, 550.0) };
    let title = text(name).font(title).color(theme.text).truncate().shrink().min_w(0.0);
    let title = row().w_full().items_center().gap(7.0).child(title);
    let title = title.children(card.then(|| tag("card", theme.faint, theme)));
    let said = text(said).font(LINE).color(theme.faint).truncate();
    let fired = (fired > 0).then(|| {
        row()
            .items_center()
            .gap(6.0)
            .px(8.0)
            .py(2.0)
            .radius(10.0)
            .fill(theme.lore_soft)
            .help("Fired on the last reply")
            .child(el().w(6.0).h(6.0).radius(3.0).fill(theme.lore))
            .child(text(format!("{fired} fired")).font(mono(10.0)).color(theme.lore).nowrap())
    });
    row()
        .key(if card { "the card’s book".into() } else { format!("book {name}") })
        .w_full()
        .items_center()
        .gap(12.0)
        .padding(8.0)
        .radius(14.0)
        .hover_fill(theme.hover)
        .hover_motion(controls::QUICK, controls::QUICK)
        .cursor(Cursor::Pointer)
        .label(name)
        .on_press(move |app: &mut App, _: &mut Tx| app.open_book(Some(tome.clone())))
        .child(faces)
        .child(col().grow(1.0).min_w(0.0).child(title).child(said))
        .children(fired)
}

/// How lore is looked for, whatever the chat.
fn scanning(app: &App) -> El {
    let theme = &app.look.theme;
    let scan = &app.view.books.scan;
    let reach = js::number_to_string(scan.reach);
    let messages = if scan.reach == 1.0 { "message" } else { "messages" };
    let about = format!("Every chat · {reach} {messages}, {}%", js::number_to_string(scan.share));
    let inside = app.lorebooks.unfolded.contains(SCANNING).then(|| {
        let numbers = SCAN.map(|(field, name, about, _)| number(app, field, name, about.into()));
        let switch = |what: &'static str, name, on: bool| {
            toggle(name, "", on, theme, move |app| app.shelve(Shelve::Scan { what, value: (!on).into() }))
        };
        col()
            .children(numbers)
            .child(switch("recursive", "Entries can set off other entries", scan.chained))
            .child(switch("caseSensitive", "Case sensitive by default", scan.case))
            .child(switch("matchWholeWords", "Whole words by default", scan.words))
    });
    fold(SCANNING, about, None, inside, theme, |app| app.turn_lore_fold(SCANNING))
}
