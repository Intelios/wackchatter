//! One book: its name, and its entries with what the last reply did with each.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use rune::{
    Align, Anim, Cursor, Curve, Effect, El, FileDialogOptions, GrowthSpec, Key, KeyEvent, Span, TextStyle, Transition,
    Tx, Vec2, col, el, rich, row, text,
};
use rune_kit::{Kit, SortableItem, SortableLiftStyle, SortableList, SortableMove, watch_scroll_viewport};
use wackchatter_engine::{OpenBook, Shelve, Tome};
use wackchatter_story::card::work::Section;
use wackchatter_story::js;
use wackchatter_story::lore::{Entry, position};

use super::why::{Mark, group};
use super::{Armed, Filter, disarms, entry, files};
use crate::app::App;
use crate::controls::{
    QUICK, act, act_again, back, chip, hint, quiet, refill, scrolls, small_switch, tag, title_field,
};
use crate::find::Area;
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::island::Notice;
use crate::margin::{AFTER, BEFORE, Tool};
use crate::theme::{LEADING, SETTLE, Theme, body, display, mono};

/// Only for how a list behaves. What it looks like is up to its rows.
static KIT: LazyLock<Kit> = LazyLock::new(|| Kit::neutral(true));

const NAME: &str = "book name";
pub const ENTRIES: &str = "entries";
pub(super) const PAGE: &str = "entries page";
/// The same beside an entry that is open.
pub(super) const RAIL: &str = "rail";

/// How tall an entry is, with its keys and beside one that is open.
const TALL: f32 = 51.0;
const SHORT: f32 = 35.0;
const APART: f32 = 1.0;

impl App {
    fn name_book(&mut self) {
        let Some(book) = self.file_name() else { return };
        let to = self.lorebooks.name.text.trim().to_owned();
        if to.is_empty() || to == *book {
            self.lorebooks.name = rune::TextEdit::new(&*book);
        } else if self.lorebooks.named.as_ref() != Some(&to) {
            // Leaving the field after a press of Return asks for the same once more.
            self.lorebooks.named = Some(to.clone());
            self.shelve(Shelve::Rename { book, to });
        }
    }

    fn export_book(&mut self, tx: &mut Tx) {
        let Some(book) = self.file_name() else { return };
        let options = FileDialogOptions { file_name: Some(format!("{book}.json")), ..files("Export lorebook") };
        tx.save_file(options, move |app: &mut App, picked, tx| match picked {
            Ok(Some(to)) => app.shelve(Shelve::Export { book: Arc::clone(&book), to }),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn add_entry(&mut self, tx: &mut Tx) {
        let Some(book) = self.writable() else { return };
        self.lorebooks.filter = Filter::All;
        self.shelve(Shelve::Add(book));
        tx.focus_when_shown(entry::MEMO, false);
    }

    fn move_entry(&mut self, moved: &SortableMove) {
        let Some(book) = self.writable() else { return };
        let mut shown = self.lorebooks.shown.to_vec();
        let Some(from) = shown.iter().position(|entry| entry.uid().to_string() == moved.item_id) else { return };
        let entry = shown.remove(from);
        shown.insert(moved.to_index.min(shown.len()), entry);
        let entries = shown.iter().map(|entry| entry.uid()).collect();
        // It stays where it was dropped, before the engine has heard of it.
        self.lorebooks.shown = shown.into();
        self.lorebooks.laid += 1;
        self.shelve(Shelve::Arrange { book, entries });
    }
}

pub fn view(app: &App, open: &OpenBook, window: f32) -> El {
    let theme = &app.look.theme;
    let card = open.tome == Tome::Card;
    let editor = app.lorebooks.editor.as_ref().filter(|editor| open.entry == Some(editor.uid));
    let back = row().w_full().child(back("All lorebooks", theme, |app, _| app.open_book(None)));
    let head = col().key("book").w_full().pr(BEFORE).pl(AFTER).gap(12.0).child(back);
    let head = if card {
        let words = "This book lives inside the card. Read it here; change it in the Studio.";
        let words = text(words).font(body(12.5, 400.0)).color(theme.muted).wrap().grow(1.0).min_w(0.0);
        let studio = app.view.chat.as_ref().map(|chat| chat.card.to_string()).map(|card| {
            row()
                .key("open in studio")
                .h(28.0)
                .items_center()
                .gap(6.0)
                .px(12.0)
                .radius(14.0)
                .fill(theme.accent)
                .hover_brightness(1.08)
                .cursor(Cursor::Pointer)
                .label_static("Open in Studio")
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    app.come_to_studio(Some(card.clone()), tx);
                    app.studio.begins_at(Section::Lorebook);
                })
                .child(icon(&icons::STUDIO, icons::TINY, theme.accent_ink))
                .child(text("Open in Studio").font(body(12.0, 600.0)).color(theme.accent_ink).nowrap())
        });
        let note = row().w_full().items_center().gap(10.0).px(12.0).py(10.0).radius(12.0).fill(theme.raised);
        head.child(note.child(words).children(studio))
    } else if editor.is_none() {
        head.child(tools(app))
    } else {
        head
    };
    let head = if editor.is_none() { head.child(filters(app, open)) } else { head };

    let insertion = Effect { offset: Vec2::new(-10.0, 0.0), ..Effect::opacity(0.4) };
    let whole = col()
        .key(format!("the book {}", open.name))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_escape(|app: &mut App, _: &mut Tx| app.open_book(None))
        .transition(Transition { insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.35, SETTLE), Anim::INSTANT)
        .child(head);
    if let Some(editor) = editor
        && let Some(open) = open.entry(editor.uid)
    {
        let place = col().key(format!("entry {}", editor.uid)).grow(1.0).min_w(0.0);
        let place = place.pt(12.0).pr(BEFORE).pb(60.0).pl(11.0).gap(14.0);
        let comes = Effect { offset: Vec2::new(16.0, 0.0), ..Effect::opacity(0.0) };
        let editor = scrolls(entry::view(app, editor, open, place, window), theme)
            .transition(Transition { insertion: comes, ..Transition::none() })
            .transition_motion(Curve::tween(0.4, SETTLE), Anim::INSTANT);
        let split = row().key("split").w_full().grow(1.0).min_h(0.0).items_stretch();
        return whole.child(split.child(rail(app, card)).child(editor));
    }
    whole.child(list(app, card))
}

/// What can be done with the whole book.
fn tools(app: &App) -> El {
    let theme = &app.look.theme;
    let font = TextStyle { line_height: 24.0, ..display(18.0, 700.0) };
    let name = title_field(&app.lorebooks.name, font, 34.0, 8.0, theme)
        .key(NAME)
        .label_static("Book name")
        .help("The file name too. Cards link to a book by name, so a rename follows them.")
        .on_edit(|app: &mut App| &mut app.lorebooks.name)
        .on_submit(|app: &mut App, tx: &mut Tx| {
            app.name_book();
            tx.blur();
        })
        .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let book = app.file_name().filter(|book| *app.lorebooks.name.text != **book);
            match book {
                Some(book) if event.key == Key::Escape => {
                    refill(&mut app.lorebooks.name, &*book);
                    true
                }
                _ => false,
            }
        })
        .on_focus_change(|app: &mut App, on, _: &mut Tx| {
            if !on {
                app.name_book();
            }
        });
    let export =
        act(&icons::DOWNLOAD, "Export", None, theme).on_press(|app: &mut App, tx: &mut Tx| app.export_book(tx));
    let delete = if app.lorebooks.armed == Some(Armed::Book) {
        act_again("Click again to delete the book", theme)
    } else {
        act(&icons::TRASH, "Delete book", None, theme)
    };
    let delete = disarms(delete).key("delete the book").on_press(|app: &mut App, _: &mut Tx| {
        if let Some(book) = app.file_name()
            && app.sure_to(Armed::Book)
        {
            app.shelve(Shelve::Remove(book));
        }
    });
    row().key("tools").w_full().items_center().gap(2.0).child(name).child(export).child(delete)
}

fn filters(app: &App, open: &OpenBook) -> El {
    let theme = &app.look.theme;
    let state = &app.lorebooks;
    let count = |fired: bool| state.marks.values().filter(|mark| matches!(mark, Mark::Fired(_)) == fired).count();
    let one = |filter: Filter, name: &'static str, count: usize| {
        let label = format!("{name} {}", grouped(count as u64));
        let chip = chip(label.clone(), state.filter == filter, theme).label(label);
        chip.on_press(move |app: &mut App, _: &mut Tx| app.filter_entries(filter))
    };
    let add = (open.tome != Tome::Card).then(|| {
        quiet(&icons::PLUS, "Entry", theme.muted, theme).on_press(|app: &mut App, tx: &mut Tx| app.add_entry(tx))
    });
    row()
        .key("filters")
        .w_full()
        .min_h(30.0)
        .items_center()
        .gap(4.0)
        .child(one(Filter::All, "All", open.entries.len()))
        .child(one(Filter::Fired, "Fired", count(true)).help("Went into the last reply"))
        .child(one(Filter::Skipped, "Skipped", count(false)).help("Matched the last reply but were left out"))
        .child(el().grow(1.0))
        .children(add)
}

/// Its entries, to be sorted as long as all of them are there.
fn list(app: &App, card: bool) -> El {
    let theme = &app.look.theme;
    let state = &app.lorebooks;
    let page = col().key(PAGE).w_full().grow(1.0).min_h(0.0).pt(12.0).pr(BEFORE).pb(60.0).pl(AFTER);
    if state.shown.is_empty() {
        return page.child(hint(
            match state.filter {
                Filter::Fired => "Nothing from this book went into the last reply.",
                Filter::Skipped => "Nothing from this book was skipped on the last reply.",
                Filter::All => "No entries yet.",
            },
            theme,
        ));
    }
    if state.filter != Filter::All || card {
        return scrolls(page.child(plain(app, card, false)), theme);
    }
    watch_scroll_viewport(scrolls(page.child(sorted(app, false, PAGE)), theme), ENTRIES)
}

/// The entries of the card that is worked on in the Studio, on a page that scrolls by itself, and
/// beside them the one that is open.
pub fn in_studio(app: &App, page: &'static str, window: f32) -> El {
    let theme = &app.look.theme;
    let state = &app.lorebooks;
    if state.shown.is_empty() {
        return text("No entries yet.").font(body(15.0, 400.0)).color(theme.faint);
    }
    let books = app.view.books.open.as_ref().filter(|open| open.tome == Tome::Studio);
    let editor = state.editor.as_ref().zip(books).and_then(|(editor, open)| Some((editor, open.entry(editor.uid)?)));
    let Some((editor, entry)) = editor else { return sorted(app, false, page) };
    let names = col().w(210.0).sticky_top(0.0).child(sorted(app, true, page));
    let place = col().key(format!("entry {}", editor.uid)).grow(1.0).min_w(0.0).gap(14.0);
    row().w_full().items_start().gap(22.0).child(names).child(entry::view(app, editor, entry, place, window))
}

/// The entries, to be sorted.
fn sorted(app: &App, rail: bool, page: &'static str) -> El {
    let (theme, state) = (&app.look.theme, &app.lorebooks);
    let [ids, entries] = [(); 2].map(|()| Rc::clone(&state.shown));
    let accent = theme.accent;
    SortableList::new(ENTRIES)
        .label("Entries")
        .gap(APART)
        .virtual_rows(
            state.shown.len(),
            if rail { SHORT } else { TALL },
            move |_: &App, n| Cow::from(ids[n].uid().to_string()),
            move |app: &App, n| {
                let entry = &entries[n];
                let (theme, label) = (&app.look.theme, entry.label());
                let (whole, parts) = one(app, entry, false, rail);
                let grip = el()
                    .w(14.0)
                    .h(24.0)
                    .center()
                    .cursor(Cursor::Grab)
                    .role("button")
                    .label(format!("Move {label}"))
                    .child(icon(&icons::GRIP, 14.0, theme.faint).group_opacity(0.0, 0.8).group_motion(QUICK, QUICK));
                SortableItem::with_handle(entry.uid().to_string(), label, move |handle| {
                    whole.child(handle.bind(grip).focus_ring(2.0, 2.0, accent)).children(parts)
                })
            },
        )
        .virtual_rows_version(state.laid)
        .scroll_viewport_key(page)
        .clamp_drag_to_viewport(true)
        .lift_style(SortableLiftStyle::flat_with(1.0))
        .state(&state.sorting, |app: &mut App| &mut app.lorebooks.sorting)
        .on_move_tx(|app: &mut App, moved: SortableMove, _: &mut Tx| app.move_entry(&moved))
        .build(&KIT)
}

/// The names of the entries, beside one that is open.
fn rail(app: &App, card: bool) -> El {
    let place = col().key(RAIL).w(AFTER + 210.0 + 11.0).pt(12.0).pr(11.0).pb(40.0).pl(AFTER);
    scrolls(place.child(plain(app, card, true)), &app.look.theme)
}

/// The entries as they are, however many there are.
fn plain(app: &App, card: bool, rail: bool) -> El {
    let state = &app.lorebooks;
    let [ids, entries] = [(); 2].map(|()| Rc::clone(&state.shown));
    col()
        .key("entries")
        .w_full()
        .gap(APART)
        .role("list")
        .label_static("Entries")
        .growth(GrowthSpec::default())
        .virtual_rows(
            state.shown.len(),
            if rail { SHORT } else { TALL },
            move |_: &App, n| Cow::from(ids[n].uid().to_string()),
            move |app: &App, n| {
                let (whole, parts) = one(app, &entries[n], card, rail);
                whole.children(parts)
            },
        )
        .virtual_rows_version(state.laid)
}

/// An entry as a row, and what is in it. The list puts something to hold it by before that.
fn one(app: &App, entry: &Arc<Entry>, card: bool, rail: bool) -> (El, Vec<El>) {
    let theme = &app.look.theme;
    let state = &app.lorebooks;
    let uid = entry.uid();
    let open = state.editor.as_ref().is_some_and(|editor| editor.uid == uid);
    let (label, on) = (entry.label(), !entry.flag("disable"));
    let mark = state.marks.get(&uid);

    let switch = small_switch(on, theme).label(format!("Use {label}"));
    let switch = if card {
        switch.disabled(true).opacity(0.35).cursor(Cursor::Default).help("This is up to the card.")
    } else {
        switch.on_press(move |app: &mut App, _: &mut Tx| {
            if let Some(book) = app.writable() {
                app.shelve(Shelve::Put { book, entry: uid, field: "disable", value: on.into() });
            }
        })
    };
    let font = TextStyle { line_height: 13.5 * LEADING, ..body(13.5, 500.0) };
    let name = text(label.as_str()).font(font).color(theme.text).truncate().shrink().min_w(0.0);
    let area = if app.is_on_card_book() { Area::Studio } else { Area::Tool(Tool::Lorebooks) };
    let name = name.text_highlights(app.marks_in(area, &label));
    let group = Some(group(entry)).filter(|group| !group.is_empty());
    let tags = [
        entry.flag("constant").then(|| "always".to_owned()),
        (entry.number("position") == f64::from(position::AT_DEPTH))
            .then(|| format!("@{}", js::number_to_string(entry.number("depth")))),
        group.map(str::to_owned),
    ];
    let tags = tags.into_iter().flatten().filter(|_| !rail).map(|words| tag(words, theme.faint, theme));
    let marked = mark.map(|mark| {
        let (words, ink, fill) = inks(mark, theme);
        el().px(6.0).py(1.0).radius(5.0).fill(fill).child(text(words).font(mono(9.5)).color(ink).nowrap())
    });
    let title = row().w_full().items_baseline().gap(7.0).child(name).children(tags).children(marked);
    let main = col()
        .key("name")
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .py(2.0)
        .opacity(if on { 1.0 } else { 0.45 })
        .opacity_motion(QUICK)
        .cursor(Cursor::Pointer)
        .label(label)
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| app.turn_entry(Some(uid)))
        .child(title)
        .children((!rail).then(|| keys(entry, mark.and_then(Mark::key), theme)));
    let order = (!rail).then(|| {
        let font = TextStyle { line_height: 15.0, ..mono(10.0) };
        let order = text(js::number_to_string(entry.number("order"))).font(font).color(theme.faint).nowrap();
        order.align(Align::End).min_w(26.0)
    });
    let stripe = mark.map(|mark| {
        el().key("stripe")
            .pin(Some(-10.0), Some(9.0), None, Some(9.0))
            .w(3.0)
            .radius(2.0)
            .fill(inks(mark, theme).1)
            .inert()
    });
    let whole = row()
        .w_full()
        .h(if rail { SHORT } else { TALL })
        .items_center()
        .gap(9.0)
        .pr(8.0)
        .pl(if rail { 8.0 } else { 2.0 })
        .radius(12.0)
        .hover_group();
    let whole = if open {
        whole.fill(theme.accent_soft).border(1.0, theme.accent_line)
    } else {
        whole.hover_fill(theme.hover).hover_motion(QUICK, QUICK)
    };
    (whole, stripe.into_iter().chain([switch, main]).chain(order).collect())
}

/// What a mark is called, and its colours.
pub fn inks(mark: &Mark, theme: &Theme) -> (&'static str, rune::Color, rune::Color) {
    match mark {
        Mark::Fired(_) => ("fired", theme.lore, theme.lore_soft),
        Mark::Skipped(_) => ("skipped", theme.skip, theme.skip_soft),
    }
}

/// What sets an entry off, with the one that did.
fn keys(entry: &Entry, found: Option<&str>, theme: &Theme) -> El {
    let font = TextStyle { line_height: 10.5 * LEADING, ..mono(10.5) };
    let (mut line, mut spans) = (String::new(), Vec::new());
    if entry.flag("constant") {
        line.push_str("always on");
    } else {
        for key in entry.texts("key").into_iter().filter(|key| !js::trim(key).is_empty()) {
            if !line.is_empty() {
                line.push_str(", ");
            }
            let from = line.len();
            line.push_str(key);
            if found.is_some_and(|found| js::trim(found) == js::trim(key)) {
                spans.push(Span::new(from, line.len()).color(theme.lore));
            }
        }
        if line.is_empty() {
            line.push_str("no keys");
        }
    }
    rich(line, spans).font(font).color(theme.faint).truncate()
}
