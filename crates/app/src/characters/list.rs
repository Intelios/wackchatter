//! The list: everybody on a strip cut out of their portrait, in the folder their card is in.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;
use std::sync::Arc;

use rune::{
    Align, Anim, Color, Current, Cursor, Curve, El, FileDialogOptions, GrowthSpec, Icon, Key, KeyEvent, Live,
    LiveRegion, PayloadHover, PayloadHoverPhase, PointerPress, PopupItem, PopupMenu, Shadow, Side, SurfaceFit,
    TextEdit, TextStyle, Tx, col, el, oklcha, row, text, text_input,
};
use wackchatter_engine::{Arrange, CROP, Cabinet, Cut, Person};

use super::tags;
use super::tree::{Line, free, lines, name, parent};
use crate::app::App;
use crate::choice::{Choices, opens};
use crate::controls::{QUICK, disarms, refill, scrolls};
use crate::faces::tile;
use crate::icons::{self, icon};
use crate::island::Notice;
use crate::margin::Tool;
use crate::menu::quick;
use crate::popup::{Popup, beside, shadow};
use crate::theme::{LEADING, SETTLE, Theme, body, display, mono};

const LIST: &str = "characters";
pub const SEARCH: &str = "search characters";
const SORT: &str = "sort characters";
/// The field a folder is named in.
const NAME: &str = "folder name";
const MENU: &str = "folder menu";

/// How wide the list is, and how tall a character and a folder are in it.
const ACROSS: f32 = 382.0;
const PERSON: f32 = 58.0;
const FOLDER: f32 = 51.0;
/// The room above a folder, and between any two of them.
const ABOVE: f32 = 8.0;
const APART: f32 = 4.0;
/// How much further in begins what is in a folder.
const DEEPER: f32 = 16.0;
/// How far a portrait moves under the pointer. It is this much wider than what it is behind, or there
/// would be nothing left of it at the end.
const SLIDES: f32 = 6.0;

/// A card on its way to another folder.
struct Carried(Arc<str>);

/// Everybody, their folders, and what is looked for among them.
type From = (Arc<[Arc<Person>]>, Arc<Cabinet>, String);

/// What somebody is doing in the list.
#[derive(Default)]
pub struct List {
    search: TextEdit,
    lines: Rc<[Line]>,
    /// Goes up whenever the lines are others.
    laid: u64,
    /// What they were made of.
    from: Option<From>,
    /// How far down it is scrolled.
    down: f32,
    naming: Option<Naming>,
    /// Another press removes the folder whose menu is open.
    sure: bool,
    /// The card the menu that is open is about.
    asked: Option<Arc<str>>,
    /// The card that is being dragged, and the folder it is over. The top has no name.
    carried: Option<Arc<str>>,
    over: Option<Arc<str>>,
    /// Where each portrait is on its way to and from the pointer.
    slides: RefCell<HashMap<Arc<str>, Live<[f32; 2]>>>,
}

/// A folder whose name is being typed.
struct Naming {
    folder: Arc<str>,
    edit: TextEdit,
    /// The list has it, and was scrolled to where it is.
    seen: bool,
}

/// What a line is called on the page.
fn key(line: &Line) -> String {
    match line {
        Line::Folder { path, .. } => folder_key(path),
        Line::Person { who, .. } => format!("character {}", who.card),
    }
}

fn folder_key(path: &str) -> String {
    format!("folder {path}")
}

fn toggle(path: &str) -> String {
    format!("unfold {path}")
}

/// The button with what can be done with a folder.
fn actions(path: &str) -> String {
    format!("actions for {path}")
}

/// The button that opens the page about somebody.
pub fn about_button(card: &str) -> String {
    format!("about {card}")
}

impl List {
    /// Another page is open, or none: whatever was begun is over.
    pub fn put_away(&mut self) {
        (self.naming, self.sure, self.carried, self.over) = (None, false, None, None);
    }

    pub fn forget_search(&mut self) {
        refill(&mut self.search, "");
    }

    /// It begins at the top the next time.
    pub fn forget_place(&mut self) {
        self.down = 0.0;
    }

    /// Scrolls to where it was left.
    pub fn go_back(&self, tx: &mut Tx) {
        tx.scroll_to_instant(LIST, 0.0, self.down);
    }

    fn has(&self, folder: &str) -> bool {
        self.lines.iter().any(|line| matches!(line, Line::Folder { path, .. } if **path == *folder))
    }

    fn slide(&self, card: &Arc<str>) -> Live<[f32; 2]> {
        let mut slides = self.slides.borrow_mut();
        slides.entry(Arc::clone(card)).or_insert_with(|| Live::new([0.0, 0.0])).clone()
    }
}

impl App {
    /// Read the outgoing list before the card or another tool takes its place.
    pub fn remember_characters(&self, tx: &mut Tx) {
        if self.margin.tool == Some(Tool::Characters) && self.characters.page.is_none() {
            tx.read_scroll_offset(LIST, |app: &mut App, at, tx| {
                if let Some(at) = at {
                    app.characters.list.down = at.offset[1];
                }
                tx.live_only();
            });
        }
    }

    /// Puts everybody in their places, if anything about them is another way than it was.
    pub fn lay_out_characters(&mut self) {
        if self.margin.tool != Some(Tool::Characters) {
            return;
        }
        let (people, cabinet) = (&self.view.people, &self.view.cabinet);
        let gone = self
            .characters
            .list
            .naming
            .as_ref()
            .is_some_and(|naming| !cabinet.folders.iter().any(|folder| **folder == *naming.folder));
        if gone && self.heard(self.characters.sent) {
            // It couldn't be made, and the list says why.
            self.characters.list.naming = None;
        }
        let list = &mut self.characters.list;
        let same = list.from.as_ref().is_some_and(|(those, laid, query)| {
            Arc::ptr_eq(those, people) && Arc::ptr_eq(laid, cabinet) && *query == list.search.text
        });
        if !same {
            list.lines = lines(people, cabinet, &list.search.text).into();
            list.from = Some((Arc::clone(people), Arc::clone(cabinet), list.search.text.clone()));
            list.laid += 1;
        }
    }

    /// Scrolls to a folder that is to be named, once it is there.
    pub fn show_new_folder(&mut self, tx: &mut Tx) {
        let list = &mut self.characters.list;
        let there = list.naming.as_ref().is_some_and(|naming| !naming.seen && list.has(&naming.folder));
        if let Some(naming) = list.naming.as_mut().filter(|_| there) {
            naming.seen = true;
            tx.scroll_into_view_in(LIST, folder_key(&naming.folder));
        }
    }

    fn search_characters(&mut self, tx: &mut Tx) {
        self.lay_out_characters();
        // The best of what is found is at the top.
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    }

    fn fold(&mut self, folder: &str) {
        let mut folded = self.view.cabinet.folded.to_vec();
        match folded.iter().position(|one| one == folder) {
            Some(at) => _ = folded.remove(at),
            None => folded.push(folder.to_owned()),
        }
        self.arrange(Arrange::Fold(folded));
    }

    /// Makes a folder in another one, or at the top, and has it named: nobody wants one that is
    /// called "New folder".
    fn add_folder(&mut self, inside: &str, tx: &mut Tx) {
        let path = if inside.is_empty() { "New folder".to_owned() } else { format!("{inside}/New folder") };
        let path = free(&path, &self.view.cabinet.folders);
        // Nothing of it could be seen otherwise.
        self.characters.list.search = TextEdit::default();
        if self.view.cabinet.folded.iter().any(|folded| folded == inside) {
            self.fold(inside);
        }
        self.arrange(Arrange::AddFolder(path.clone()));
        self.begin_naming_folder(&path.into(), tx);
        self.lay_out_characters();
    }

    fn begin_naming_folder(&mut self, folder: &Arc<str>, tx: &mut Tx) {
        let mut edit = TextEdit::new(name(folder));
        edit.set_selection(0, name(folder).len());
        self.characters.list.naming = Some(Naming { folder: Arc::clone(folder), edit, seen: false });
        tx.focus_when_shown(NAME, false);
    }

    /// Takes the name that was typed, unless it is no other.
    fn finish_naming_folder(&mut self, tx: &mut Tx) {
        let Some(Naming { folder, edit, .. }) = self.characters.list.naming.take() else { return };
        let typed = edit.text.trim();
        let mut to = Arc::clone(&folder);
        if !typed.is_empty() && typed != name(&folder) {
            let path =
                if parent(&folder).is_empty() { typed.to_owned() } else { format!("{}/{typed}", parent(&folder)) };
            self.arrange(Arrange::RenameFolder { from: folder.to_string(), to: path.clone() });
            to = path.into();
        }
        if tx.press_point().is_none() {
            tx.focus_when_shown(toggle(&to), true);
        }
    }

    fn carry(&mut self, card: &Arc<str>, folder: &str) {
        let there = self.person(card).is_none_or(|person| person.facts.folder == folder);
        if !there {
            self.arrange(Arrange::Place { card: Arc::clone(card), folder: folder.to_owned() });
        }
    }

    fn import_characters(&mut self, tx: &mut Tx) {
        let cards = ["png", "json"].map(str::to_owned);
        let filters = vec![("Character cards".into(), cards.into())];
        let options = FileDialogOptions { title: "Import characters".into(), filters, ..FileDialogOptions::default() };
        tx.open_files(options, |app: &mut App, picked, tx| match picked {
            Ok(Some(files)) => app.arrange(Arrange::Import(files)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }
}

pub fn view(app: &App, page: El) -> El {
    let theme = &app.look.theme;
    let state = &app.characters.list;
    let trouble = app.view.cabinet.trouble.as_ref().map(|trouble| {
        let words = text(&**trouble).font(body(13.0, 400.0)).color(theme.danger).wrap().wrap_anywhere();
        col()
            .key("trouble")
            .mx(12.0)
            .my(12.0)
            .padding(13.0)
            .radius(8.0)
            .fill(theme.danger_soft)
            .border(1.0, theme.danger)
            .live_region(LiveRegion::Assertive)
            .child(words.w_full())
    });
    // Out of all folders, for somebody who is in one.
    let carried = state.carried.as_ref().and_then(|card| app.person(card));
    let leave = carried.filter(|person| !person.facts.folder.is_empty()).map(|_| {
        let words = text("Move to top level").font(body(13.0, 400.0)).color(theme.faint);
        let strip = row().key("to the top").w_full().center().px(12.0).py(8.0).radius(8.0).child(words);
        let strip = if state.over.as_deref() == Some("") {
            strip.fill(theme.accent_soft).border(1.0, theme.accent)
        } else {
            strip.border(1.0, theme.line).border_dash(4.0, 3.0)
        };
        takes(strip, &"".into()).mb(4.0)
    });
    page.child(tools(app)).children(trouble).children(leave).child(everybody(app)).child(foot(theme))
}

/// The search, and the order they stand in.
fn tools(app: &App) -> El {
    const TALL: f32 = 40.5;
    let theme = &app.look.theme;
    let font = body(15.0, 400.0);
    let field = text_input(&app.characters.list.search, font)
        .key(SEARCH)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .h(TALL)
        .px(13.0)
        .py((TALL - font.line_height) / 2.0)
        .radius(4.0)
        .fill(theme.background)
        .border(1.0, theme.line)
        .focus_ring(1.0, -1.0, theme.accent)
        .focus_ring_always()
        .color(theme.text)
        .placeholder("Search — name, creator, or #tag", theme.faint)
        .caret(theme.text, theme.selection)
        .label_static("Search characters")
        .on_edit(|app: &mut App| &mut app.characters.list.search)
        .on_input_change(|app: &mut App, tx: &mut Tx| app.search_characters(tx))
        .on_input_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| {
            let clears = event.key == Key::Escape && !app.characters.list.search.text.is_empty();
            if clears {
                app.characters.list.forget_search();
                app.search_characters(tx);
            }
            clears
        });
    let value = if app.view.cabinet.by_rating { "Rating" } else { "Name" };
    let sort = row()
        .h(TALL)
        .items_center()
        .gap(8.0)
        .px(13.0)
        .radius(4.0)
        .fill(theme.background)
        .border(1.0, if app.is_choosing(SORT) { theme.accent } else { theme.line })
        .child(text(value).font(font).color(theme.text).nowrap())
        .child(icon(&icons::CHEVRON_DOWN, 14.0, theme.faint));
    let sort = opens(sort, SORT, "Sort characters", value, app, |app| {
        let now = usize::from(app.view.cabinet.by_rating);
        Choices::new(["Name", "Rating"], Some(now), |app, n, _| app.arrange(Arrange::ByRating(n == 1)))
    });
    row().w_full().gap(8.0).pt(2.0).pb(10.0).child(field).child(sort)
}

fn everybody(app: &App) -> El {
    let theme = &app.look.theme;
    let state = &app.characters.list;
    let place = col().key(LIST).w_full().grow(1.0).min_h(0.0);
    if state.lines.is_empty() {
        let said = |words: String| text(words).font(body(13.0, 400.0)).color(theme.faint).wrap().align(Align::Center);
        let nothing = col().w_full().items_center().gap(8.0).px(16.0).py(32.0);
        return place.child(if app.view.people.is_empty() {
            let how = "Import a SillyTavern card to get started.";
            nothing.child(said("No characters yet.".into())).child(said(how.into()))
        } else {
            nothing.child(said(format!("No characters match “{}”.", state.search.text)))
        });
    }
    let [keys, heights, lines] = [(); 3].map(|()| Rc::clone(&state.lines));
    let all = col()
        .w_full()
        .gap(APART)
        .growth(GrowthSpec::default())
        .virtual_rows(
            lines.len(),
            PERSON,
            move |_: &App, n| Cow::from(key(&keys[n])),
            move |app: &App, n| match &lines[n] {
                Line::Folder { path, depth, people, folded } => folder(app, path, *depth, *people, *folded),
                Line::Person { who, depth } => person(app, who, *depth),
            },
        )
        .virtual_rows_version(state.laid)
        .virtual_row_heights(move |_: &App, n| match &heights[n] {
            Line::Folder { .. } => ABOVE + FOLDER,
            Line::Person { .. } => PERSON,
        })
        .virtual_row_heights_version(state.laid);
    scrolls(place.pb(12.0).child(all), theme)
}

/// Lets a card be dropped here to go into this folder.
fn takes(place: El, folder: &Arc<str>) -> El {
    let (over, into) = (Arc::clone(folder), Arc::clone(folder));
    place
        .on_payload_hover(move |app: &mut App, hover: &PayloadHover, _: &mut Tx| {
            let list = &mut app.characters.list;
            if hover.phase() != PayloadHoverPhase::Leave {
                list.over = Some(Arc::clone(&over));
            } else if list.over.as_ref() == Some(&over) {
                list.over = None;
            }
        })
        .on_payload_drop_as(move |app: &mut App, Carried(card): &Carried, _, _: &mut Tx| app.carry(card, &into))
}

/// A heading and the line it runs on in, for what is in the folder under it.
fn folder(app: &App, path: &Arc<str>, depth: usize, people: usize, folded: bool) -> El {
    let theme = &app.look.theme;
    let state = &app.characters.list;
    let called = name(path).to_owned();
    let font = TextStyle { line_height: 13.0 * LEADING, ..display(13.0, 650.0) };
    let turn = if folded { 0.0 } else { FRAC_PI_2 };
    let chevron = icon(&icons::UNFOLD, 13.0, theme.faint).rotate(turn).rotate_motion(QUICK);
    let heading = row().grow(1.0).min_w(0.0).items_center().gap(8.0).px(4.0).child(chevron);
    let line = || el().grow(1.0).h(1.0).fill(theme.line);
    let heading = match state.naming.as_ref().filter(|naming| naming.folder == *path) {
        Some(naming) => {
            let field = text_input(&naming.edit, font)
                .key(NAME)
                .single_line()
                .w(148.0)
                .h(37.5)
                .px(13.0)
                .py(9.0)
                .radius(4.0)
                .fill(theme.background)
                .border(1.0, theme.line)
                .focus_ring(1.0, -1.0, theme.accent)
                .focus_ring_always()
                .color(theme.text)
                .caret(theme.text, theme.selection)
                .label(format!("Rename {called}"))
                .on_edit_opt(|app: &mut App| app.characters.list.naming.as_mut().map(|naming| &mut naming.edit))
                .on_submit(|app: &mut App, tx: &mut Tx| app.finish_naming_folder(tx))
                .on_focus_change(|app: &mut App, here, tx: &mut Tx| {
                    if !here {
                        app.finish_naming_folder(tx);
                    }
                })
                .on_input_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| {
                    let stops = event.key == Key::Escape;
                    if stops && let Some(naming) = app.characters.list.naming.take() {
                        tx.focus(toggle(&naming.folder), true);
                    }
                    stops
                });
            heading.child(field).child(line())
        }
        None => {
            let words = text(called.as_str()).font(font).color(theme.muted).group_color(theme.text);
            let words = words.group_motion(Anim::INSTANT, Anim::INSTANT).truncate().max_w_frac(0.7);
            let many = text(people.to_string()).font(mono(10.5)).color(theme.faint).nowrap();
            let turned = Arc::clone(path);
            heading
                .key(toggle(path))
                .h(31.5)
                .hover_group()
                .cursor(Cursor::Pointer)
                .label(format!("{called}, {people}"))
                .expanded(!folded)
                .on_press(move |app: &mut App, _: &mut Tx| app.fold(&turned))
                .child(words)
                .child(many)
                .child(line())
        }
    };
    let open = matches!(&app.popup, Some(Popup::Folder(of)) if of == path);
    let of = Arc::clone(path);
    let more = el()
        .key(actions(path))
        .w(41.0)
        .h(33.0)
        .center()
        .radius(4.0)
        .hover_group()
        .hover_fill(lit(theme))
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(format!("Actions for {called}"))
        .help(format!("Actions for {called}"))
        .expanded(open)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.characters.list.sure = false;
            let open = Popup::Folder(Arc::clone(&of));
            app.popup = (app.popup.as_ref() != Some(&open)).then_some(open);
            if tx.press_point().is_none() {
                tx.focus_next_in(MENU, true);
            }
        })
        .child(icon(&icons::DOTS, 15.0, theme.faint).group_color(theme.text));
    // It only shows for whoever is at the folder.
    let more = if open { more.fill(lit(theme)) } else { more.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK) };
    let more = el().w(67.0).h(FOLDER).center().child(more);
    let whole = row().w_full().h(FOLDER).items_center().gap(8.0).radius(8.0).hover_group().child(heading).child(more);
    let whole =
        if state.over.as_ref() == Some(path) { whole.fill(theme.accent_soft).border(1.0, theme.accent) } else { whole };
    col().w_full().pt(ABOVE).pl(DEEPER * depth as f32).child(takes(whole, path))
}

/// What is seen of somebody there.
pub fn strip(who: &Person) -> Cut {
    Cut::strip([ACROSS + SLIDES, PERSON], who.crop.unwrap_or(CROP))
}

/// Somebody, on their own portrait.
fn person(app: &App, who: &Arc<Person>, depth: usize) -> El {
    let theme = &app.look.theme;
    let state = &app.characters.list;
    let facts = &who.facts;
    let looks = !state.search.text.trim().is_empty();
    let here = app.view.chat.as_ref().is_some_and(|chat| chat.card == who.card);
    // Whoever is found isn't seen in their folder.
    let from = match (looks, facts.folder.as_str(), facts.creator.as_str()) {
        (true, "", _) => "Top level".to_owned(),
        (true, folder, _) => folder.to_owned(),
        (_, _, "") => "Unknown creator".to_owned(),
        (_, _, creator) => format!("by {creator}"),
    };
    let about = tags(who, &app.view.desk.hidden_tags).take(2).fold(from, |about, tag| about + " · " + tag);
    let called = who.who.name.as_str();
    let black = |alpha| oklcha(0.0, 0.0, 0.0, alpha);
    let font = TextStyle { line_height: 15.5 * LEADING, ..body(15.5, 650.0) };
    let words = text(called).font(font).color(theme.text).truncate().text_shadow(0.0, 1.0, 8.0, black(0.6));
    let small = TextStyle { line_height: 15.0, ..mono(10.0) };
    let about = text(about).font(small).color(theme.soft).truncate().text_shadow(0.0, 1.0, 6.0, black(0.7));
    let words = col().grow(1.0).min_w(0.0).gap(1.0).child(words).child(about);

    let slide = state.slide(&who.card);
    let portrait = app.picture(who, strip(who)).map(|portrait| {
        el().key("portrait")
            .pin(Some(0.0), Some(0.0), Some(-SLIDES), Some(0.0))
            .pixels_fit(&portrait, SurfaceFit::Fill)
            .live_offset(slide.smooth_with(Curve::tween(0.5, SETTLE)))
            .inert()
    });
    let card = Arc::clone(&who.card);
    let chat = row()
        .key("chat")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .items_center()
        .gap(10.0)
        .pl(14.0)
        .pr(4.0)
        .cursor(Cursor::Pointer)
        .label(format!("Chat with {called}"))
        .help(format!("Chat with {called}"))
        .on_press(move |app: &mut App, _: &mut Tx| app.go_to(card.to_string()))
        .child(words)
        // 3.x keeps room for the stars of those who have none.
        .child(who.rating.map_or_else(el, |rating| stars(rating, theme)).key("stars"));
    let chat = if here { chat.current(Current::True) } else { chat };
    // Among those who were found there is no folder to drop anybody into. Otherwise they are dragged by
    // whatever part of them is pressed, and a button hears a press before what it is on.
    let carries = |part: El| if looks { part } else { carries(part, who, depth) };
    let chat = carries(chat);
    let card = Arc::clone(&who.card);
    let about = el()
        .key(about_button(&card))
        .w(41.0)
        .h(33.0)
        .center()
        .radius(8.0)
        .fill(behind(theme))
        .hover_group()
        .hover_fill(lit(theme))
        .hover_motion(QUICK, QUICK)
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(format!("About {called}"))
        .help(format!("About {called}"))
        .on_press(move |app: &mut App, tx: &mut Tx| app.read_about(&card, tx))
        .child(icon(&icons::EDIT, 15.0, theme.soft).group_color(theme.text));

    let whole = row()
        .w_full()
        .h(PERSON)
        .items_center()
        .gap(4.0)
        .pr(8.0)
        .clip_rounded(12.0)
        .radius(12.0)
        .fill(theme.character.at(0.13, 0.02, 1.0))
        .hover_group()
        .hover_fill(theme.character.at(0.17, 0.03, 1.0))
        .hover_motion(QUICK, QUICK)
        .on_hover_change(move |_: &mut App, here, tx: &mut Tx| {
            slide.set([if here { -SLIDES } else { 0.0 }, 0.0]);
            tx.live_only();
        })
        .children(portrait)
        .child(chat)
        .child(about);
    let whole = if here {
        let edge = el().key("here").pin(Some(0.0), Some(0.0), None, Some(0.0)).w(3.0).fill(theme.accent).inert();
        whole.border(1.0, theme.accent_line).child(edge)
    } else {
        whole
    };
    let whole = if state.carried.as_ref() == Some(&who.card) { whole.opacity(0.4) } else { whole };
    // The pointer is in the menu then, and it is still to be seen whom that is about.
    let asked = state.asked.as_ref() == Some(&who.card);
    let whole = if asked { whole.border(1.0, theme.line_strong) } else { whole };
    col().w_full().pl(DEEPER * depth as f32).child(offers(carries(whole), who))
}

const NEW: &str = "new";
const STUDIO: &str = "studio";
const DUPLICATE: &str = "duplicate";
const EXPORT: &str = "export";
const DELETE: &str = "delete";

/// What can be done with somebody's card.
fn menu() -> PopupMenu {
    PopupMenu::new()
        .item(quick(NEW, "New chat"))
        .item(quick(STUDIO, "Studio"))
        .item(quick(DUPLICATE, "Duplicate"))
        .item(quick(EXPORT, "Export"))
        .separator()
        .item(PopupItem::new(DELETE, "Delete character").destructive(true))
}

#[cfg(any(debug_assertions, test))]
impl App {
    /// Opens it for somebody, as a right click on them does.
    pub fn show_person_menu(&mut self, card: &str, at: [f32; 2]) {
        self.characters.list.asked = Some(card.into());
        self.menu.show(at, menu());
    }
}

/// What a right click on somebody offers.
fn offers(whole: El, who: &Arc<Person>) -> El {
    let who = Arc::clone(who);
    whole.on_secondary_press(move |app: &mut App, at: PointerPress, tx: &mut Tx| {
        app.characters.list.asked = Some(Arc::clone(&who.card));
        let who = Arc::clone(&who);
        tx.popup_menu(menu(), at, move |app: &mut App, picked, tx: &mut Tx| {
            app.characters.list.asked = None;
            let card = who.card.to_string();
            match picked {
                Some(NEW) => app.start_with(&card, tx),
                Some(STUDIO) => app.come_to_studio(Some(card), tx),
                Some(DUPLICATE) => app.duplicate_card(card),
                Some(EXPORT) => app.export_craft(&card, &who.who.name, "png", tx),
                Some(DELETE) => app.delete_person(&who),
                _ => {}
            }
        });
    })
}

/// Lets somebody be dragged into another folder.
fn carries(part: El, who: &Arc<Person>, depth: usize) -> El {
    let (card, person) = (Arc::clone(&who.card), Arc::clone(who));
    part.drag_payload(Carried(Arc::clone(&who.card)))
        .drag_threshold(4.0)
        .drag_preview(move |app: &App| ghost(&person, &app.look.theme).w(ACROSS - DEEPER * depth as f32))
        .on_payload_drag_start(move |app: &mut App, _, _: &mut Tx| {
            app.characters.list.carried = Some(Arc::clone(&card))
        })
        .on_payload_drag_end(|app: &mut App, _, _: &mut Tx| {
            (app.characters.list.carried, app.characters.list.over) = (None, None);
        })
}

/// What follows the pointer: just enough to know who it is.
fn ghost(who: &Person, theme: &Theme) -> El {
    let shadow = Shadow { y: 4.0, blur: 16.0, color: oklcha(0.0, 0.0, 0.0, 0.3), ..Shadow::default() };
    row()
        .items_center()
        .gap(8.0)
        .padding(9.0)
        .radius(8.0)
        .fill(theme.character.at(0.18, 0.025, 0.7))
        .border(1.0, theme.accent)
        .box_shadow(shadow)
        .child(tile(theme, &who.who, 44.0, 8.0, 18.0))
        .child(text(who.who.name.as_str()).font(body(15.0, 500.0)).color(theme.text).truncate().min_w(0.0))
}

/// Under the pointer.
fn lit(theme: &Theme) -> Color {
    theme.character.at(0.3, 0.04, 0.7)
}

/// Behind what is on a portrait.
fn behind(theme: &Theme) -> Color {
    theme.character.at(0.1, 0.01, 0.7)
}

/// What somebody was given, out of five.
fn stars(rating: u8, theme: &Theme) -> El {
    let stars = (1..=5).map(|star| {
        let (sign, color): (&'static Icon, _) = if star <= rating {
            (&icons::EARNED, Color::srgb(0xe0_b5_3c))
        } else {
            (&icons::UNEARNED, Color::srgb(0x3a_3a_40))
        };
        icon(sign, 12.75, color)
    });
    row()
        .items_center()
        .gap(1.0)
        .px(7.0)
        .py(4.0)
        .radius(10.4)
        .fill(behind(theme))
        .role("img")
        .label(format!("Rated {rating} out of 5"))
        .help(format!("Rated {rating} out of 5"))
        .children(stars)
}

fn foot(theme: &Theme) -> El {
    let button = |sign: &'static Icon, label: &'static str| {
        row()
            .grow(1.0)
            .flex_basis(0.0)
            .h(37.5)
            .items_center()
            .justify_center()
            .gap(8.0)
            .radius(4.0)
            .fill(theme.character.at(0.23, 0.03, 0.8))
            .border(1.0, theme.line)
            .hover_fill(lit(theme))
            .hover_border(theme.line_strong)
            .hover_motion(QUICK, QUICK)
            .press_scale(0.97)
            .cursor(Cursor::Pointer)
            .label_static(label)
            .child(icon(sign, 15.0, theme.text))
            .child(text(label).font(body(13.0, 500.0)).color(theme.text).nowrap())
    };
    let import = button(&icons::IMPORT, "Import").on_press(|app: &mut App, tx: &mut Tx| app.import_characters(tx));
    let folder = button(&icons::FOLDER, "Folder").label_static("New folder").help("New folder");
    let folder = folder.on_press(|app: &mut App, tx: &mut Tx| app.add_folder("", tx));
    let line = [1.0, 0.0, 0.0, 0.0];
    row().w_full().gap(8.0).padding(12.0).border_sides(line, theme.line).child(import).child(folder)
}

/// What can be done with a folder, over everything.
pub fn over(app: &App) -> Option<El> {
    let Some(Popup::Folder(path)) = &app.popup else { return None };
    let theme = &app.look.theme;
    let ink = theme.text;
    let entry = |label: &'static str, ink: Color, lit: Color| {
        row()
            .w_full()
            .h(35.5)
            .items_center()
            .pl(31.0)
            .pr(8.0)
            .radius(4.0)
            .hover_group()
            .hover_fill(lit)
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .press_scale(0.98)
            .cursor(Cursor::Pointer)
            .role("menuitem")
            .label_static(label)
            .child(text(label).font(body(13.0, 500.0)).color(theme.text).group_color(ink).nowrap())
    };
    let lit = lit(theme);
    let of = Arc::clone(path);
    let add = entry("New subfolder", ink, lit).on_press(move |app: &mut App, tx: &mut Tx| {
        app.popup = None;
        app.add_folder(&of, tx);
    });
    let of = Arc::clone(path);
    let rename = entry("Rename", ink, lit).on_press(move |app: &mut App, tx: &mut Tx| {
        app.popup = None;
        app.begin_naming_folder(&of, tx);
    });
    let of = Arc::clone(path);
    let sure = app.characters.list.sure;
    let remove = entry(if sure { "Really delete folder?" } else { "Delete folder" }, theme.danger, theme.danger_soft)
        .key("delete folder")
        .on_press(move |app: &mut App, _: &mut Tx| {
            if std::mem::replace(&mut app.characters.list.sure, true) {
                app.popup = None;
                app.arrange(Arrange::RemoveFolder(of.to_string()));
            }
        });
    let remove = disarms(remove, |app| app.characters.list.sure = false);
    let menu = col()
        .key(MENU)
        .w(220.0)
        .padding(5.0)
        .radius(8.0)
        .fill(theme.solid)
        .border(1.0, theme.line)
        .box_shadow(shadow())
        .role("menu")
        .label(format!("Actions for {}", name(path)))
        .focus_group()
        .child(add)
        .child(rename)
        .child(el().w_full().h(1.0).my(4.0).fill(theme.line))
        .child(remove);
    Some(beside(menu, actions(path), Side::Bottom, Align::End, 4.0))
}
