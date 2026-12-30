//! The Studio: cards that somebody writes by hand.
//!
//! It is a place of its own, in the colours of the card on it. [`desk`] is every card there is, and
//! [`bench`] the one that is worked on, a section at a time. What somebody does to it shows at once,
//! and is with the engine at the same time, which keeps it until they save.

mod bench;
mod book;
mod desk;
mod details;
mod examples;
mod field;
mod find;
mod greetings;
mod side;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use rune::{Align, Color, Cursor, Cx, El, FileDialogOptions, Icon, Pixels, Side, TextEdit, Tx, col, el, row, text};
use rune_kit::SortableState;
use wackchatter_engine::studio::{Crafted, Greeting, Saving};
use wackchatter_engine::{Command, Craft, Cut, Library, Person};
use wackchatter_library::PICTURES;
use wackchatter_story::card::talk::{self, Line};
use wackchatter_story::card::work::{Edit, LISTS, Section, Work};

pub use self::desk::SEARCH;
pub use self::field::Spot;
use crate::app::App;
use crate::controls::{QUICK, refill};
use crate::icons::{self, icon};
use crate::island::Notice;
use crate::lorebooks::Bookmark;
use crate::popup::{self, Popup};
use crate::theme::{Theme, body};

#[cfg(any(debug_assertions, test))]
pub use self::bench::cuts;

/// Everything over the page: the island, and the ways out beside it.
const ABOVE: f32 = 74.0;
/// How the page comes in, from this far below.
const COMES: f32 = 6.0;

/// What somebody has open here, and what they type.
#[derive(Default)]
pub struct Studio {
    /// Somebody is here: with a card open or at all of them.
    pub here: bool,
    /// The last thing the engine was told on the way here. Until then there may still be a chat.
    came: u64,
    /// A card was asked for then, and nothing is shown before it is there.
    waits: bool,
    /// The chat somebody came from.
    from: Option<String>,
    /// Which opening of a card everything below is about.
    turn: Option<u64>,
    /// The card with everything on it that the engine was only just told.
    work: Option<Arc<Work>>,
    sent: u64,
    section: Section,
    /// The part the next card is opened at.
    first: Section,
    fields: HashMap<Spot, TextEdit>,
    /// Somebody is in the field of its name, and it had this one when they got there.
    names: Option<String>,
    /// Texts that say nothing and are there all the same, because somebody means to write them.
    opened: HashSet<&'static str>,
    greeting: Greeting,
    reads: bool,
    /// The examples as they are in the card, and as what they are, if they can be read as that.
    raw: bool,
    talks: Option<Vec<Vec<Line>>>,
    sorting: [SortableState; 2],
    /// Where somebody was in the Lorebooks tool, while the card's own book is open.
    marked: Option<Bookmark>,
    armed: Option<Armed>,
    /// What another card is about to be told of.
    tells: Option<(u64, Told)>,
    /// The card is being saved, and opened in the Co-Creator after that.
    hands: Option<u64>,
    desk: desk::State,
}

/// What another press does for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Armed {
    Card,
    Greeting(u32),
    Update(u32),
    /// Puts something back as it is in the library, by its place in the list.
    Back(String),
    /// The same for all of it.
    AllBack,
}

/// What to say once it is done.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Told {
    /// The card that has this name.
    Duplicated(String),
    Imported(usize),
    /// The card in this file, which had this name.
    Deleted(String, String),
    /// Somebody went away from this card, which has this name, and may not have saved it.
    Left(Arc<str>, String),
}

impl Studio {
    /// Goes on to another card, or to all of them.
    fn turn_to(&mut self, turn: Option<u64>) {
        *self = Self {
            here: self.here,
            came: self.came,
            waits: self.waits,
            from: self.from.take(),
            turn,
            sent: self.sent,
            tells: self.tells.take(),
            desk: std::mem::take(&mut self.desk),
            ..Self::default()
        };
    }

    /// Opens the card that was asked for at this part of it.
    pub fn begins_at(&mut self, section: Section) {
        self.first = section;
    }

    /// Whose colours the page has while no card is open.
    pub fn pointed(&self) -> Option<&Arc<str>> {
        self.desk.pointed.as_ref()
    }
}

impl App {
    /// The card that is worked on.
    pub fn crafted(&self) -> Option<&Arc<Crafted>> {
        self.view.studio.open.as_ref().filter(|_| self.view.chat.is_none())
    }

    /// Whether the Studio is what is on screen.
    pub fn is_crafting(&self) -> bool {
        let open = matches!(self.view.library, Library::Open(_));
        let there = self.studio.here || self.view.studio.open.is_some() && !self.cocreator.here;
        open && self.view.chat.is_none() && there && !self.is_for_arena()
    }

    /// Whether the lorebook in the card is what somebody has before them.
    pub fn is_on_card_book(&self) -> bool {
        self.studio.marked.is_some()
    }

    /// Whom the page has its colours from.
    pub fn crafted_person(&self) -> Option<&Arc<Person>> {
        let open = self.crafted().map(|card| &card.card);
        let last = self.view.studio.last.as_ref().map(|(card, _)| card);
        self.person(open.or(self.studio.pointed()).or(last)?)
    }

    /// Goes to the Studio, to every card there is or to one of them.
    pub fn come_to_studio(&mut self, card: Option<String>, tx: &mut Tx) {
        if !matches!(self.view.library, Library::Open(_)) {
            return;
        }
        let chat = self.view.chat.as_ref().map(|chat| chat.chat.to_string());
        self.leave_cocreator();
        self.leave_arena();
        self.fold_island(tx);
        self.popup = None;
        if self.margin.tool.is_some() {
            self.open_tool(None, tx);
        }
        if !self.studio.here {
            (self.studio.here, self.studio.from) = (true, None);
            self.studio.came = self.order(Command::Studio(Craft::Look(true)));
        }
        if chat.is_some() {
            self.studio.from = chat;
            self.studio.came = self.order(Command::CloseChat);
        }
        self.studio.waits = card.is_some();
        self.take_card(card);
    }

    /// Opens another card, or goes back to all of them.
    pub fn take_card(&mut self, card: Option<String>) {
        self.leave_section();
        self.studio.came = self.order(Command::Studio(Craft::Open(card)));
    }

    /// Goes wherever somebody came from.
    pub fn leave_for_chat(&mut self, tx: &mut Tx) {
        let from = self.studio_came_from();
        self.go_home(tx);
        if let Some(chat) = from {
            self.open_chat(chat, tx);
        }
    }

    /// The chat somebody left for this, while there is one.
    pub fn studio_came_from(&self) -> Option<String> {
        let from = self.studio.from.as_ref()?;
        self.view.chats.iter().any(|line| line.chat.id == *from).then(|| from.clone())
    }

    /// Goes away from here, wherever that is. What isn't saved is here the next time.
    pub fn leave_studio(&mut self) {
        if !self.studio.here && self.view.studio.open.is_none() {
            return;
        }
        self.leave_section();
        self.studio.here = false;
        let left = self.crafted().map(|open| Told::Left(Arc::clone(&open.card), open.work.name().to_owned()));
        self.send(Command::Studio(Craft::Open(None)));
        self.studio.came = self.order(Command::Studio(Craft::Look(false)));
        self.studio.tells = left.map(|left| (self.studio.came, left));
    }

    /// Has the library say everything that was done to the card.
    pub fn save_card(&mut self) {
        if self.crafted().is_none() {
            return;
        }
        // Nor is a word lost that somebody didn't press Return after.
        for (list, ..) in LISTS {
            self.add_word(list);
        }
        self.craft(Craft::Save);
    }

    /// Goes to another part of the card.
    pub fn show_section(&mut self, section: Section) {
        self.leave_section();
        self.studio.section = section;
        if section == Section::Lorebook {
            self.studio.marked = Some(self.begin_card_book());
        }
    }

    /// Whatever only counts once somebody leaves it does now.
    fn leave_section(&mut self) {
        self.finish_name();
        self.studio.armed = None;
        if self.studio.reads {
            self.read_greeting_as(false);
        }
        if let Some(mark) = self.studio.marked.take() {
            self.leave_card_book(mark);
        }
    }

    /// Goes back on what another press would do.
    pub fn disarm_craft(&mut self) {
        self.studio.armed = None;
    }

    /// Whether another press means it. The first one only asks.
    pub fn sure_to_craft(&mut self, what: Armed) -> bool {
        let sure = self.studio.armed.as_ref() == Some(&what);
        self.studio.armed = (!sure).then_some(what);
        sure
    }

    pub fn is_armed_craft(&self, what: &Armed) -> bool {
        self.studio.armed.as_ref() == Some(what)
    }

    /// Changes something about the card, here at once and in the engine a moment later.
    fn recraft(&mut self, edit: Edit) {
        if let Some(work) = self.studio.work.as_mut().filter(|_| !matches!(edit, Edit::PutBack(_))) {
            // Only putting something back asks how it was.
            let nothing = Work::new(wackchatter_story::card::Card::blank());
            Arc::make_mut(work).edit(edit.clone(), &nothing);
            // Whatever is new has a field at once, for whoever types on.
            self.follow_card();
        }
        self.craft(Craft::Edit(edit));
    }

    fn craft(&mut self, what: Craft) {
        self.studio.sent = self.order(Command::Studio(what));
    }

    /// Puts something back as it is in the library.
    pub fn put_back(&mut self, edit: Edit) {
        self.recraft(edit);
    }

    pub fn put_all_back(&mut self) {
        self.craft(Craft::PutBack);
    }

    /// Takes in what became of the cards and of the one that is open.
    pub fn tend_studio(&mut self, now: f64) {
        if self.view.chat.is_some() && self.studio.here && self.heard(self.studio.came) {
            // Somebody went to a chat from here.
            self.leave_studio();
        }
        let open = self.crafted().cloned();
        let turn = open.as_ref().map(|card| card.turn);
        if self.studio.turn != turn {
            if let Some(mark) = self.studio.marked.take() {
                self.leave_card_book(mark);
            }
            let first = std::mem::take(&mut self.studio.first);
            self.studio.turn_to(turn);
            if turn.is_some() && first != Section::default() {
                self.show_section(first);
            }
            if self.is_crafting() {
                self.popup = None;
            }
        }
        self.studio.waits &= !self.heard(self.studio.came);
        if self.studio.here {
            self.lay_desk();
        }
        if let Some((_, told)) = self.studio.tells.take_if(|(number, _)| self.view.heard >= *number) {
            self.tell_craft(told, now);
        }
        let Some(open) = open else { return };
        if !self.heard(self.studio.sent) {
            return;
        }
        self.studio.work = Some(Arc::clone(&open.work));
        if let Greeting::Other(_) = self.studio.greeting
            && self.studio.greeting.of(&open.work).is_none()
        {
            self.studio.greeting = Greeting::First;
        }
        let examples = open.work.text("mes_example");
        // What somebody types there may read as more than one line, which it only becomes later.
        if self.studio.talks.as_ref().is_none_or(|talks| talk::write(talks) != examples) {
            self.studio.talks = talk::read(examples);
        }
        self.follow_card();
    }

    /// Has the fields say what the card does.
    fn follow_card(&mut self) {
        let Studio { work, talks, fields, names, .. } = &mut self.studio;
        let Some(work) = work.as_deref() else { return };
        let talks = talks.as_deref().unwrap_or_default();
        let spots = Spot::all(work, talks);
        fields.retain(|spot, _| matches!(spot, Spot::Adding(_)) || spots.contains(spot));
        for spot in spots {
            let Some(says) = spot.says(work, talks) else { continue };
            match fields.get_mut(&spot) {
                Some(edit) if *edit.text != *says && !(spot == Spot::Name && names.is_some()) => refill(edit, says),
                Some(_) => {}
                None => _ = fields.insert(spot, TextEdit::new(says)),
            }
        }
    }

    /// Says what was done, unless it wasn't: then the engine has said why.
    fn tell_craft(&mut self, told: Told, now: f64) {
        let name = self.crafted().map(|card| card.work.name().to_owned());
        let notice = match told {
            Told::Deleted(card, name) if self.person(&card).is_none() => Notice::new(&icons::TRASH, "Deleted", name),
            Told::Duplicated(of) if self.view.problem.is_none() => {
                Notice::new(&icons::COPY, "Duplicated", name.unwrap_or(of))
            }
            Told::Imported(many) if self.view.problem.is_none() => match name {
                Some(name) if many == 1 => Notice::new(&icons::UPLOAD, "Imported", name),
                Some(_) => Notice::new(&icons::UPLOAD, "Imported", crate::island::count(many, "card")),
                None => return,
            },
            Told::Left(card, name) if self.view.studio.waiting.iter().any(|(waits, _)| *waits == card) => {
                let notice = Notice::new(&icons::STUDIO, "Not saved yet", name);
                notice.leads(Some(|app, tx| app.come_to_studio(None, tx)))
            }
            _ => return,
        };
        self.tell(notice, now);
    }

    pub fn new_craft(&mut self) {
        self.leave_section();
        self.studio.waits = false;
        self.studio.came = self.order(Command::Studio(Craft::New));
    }

    pub fn duplicate_card(&mut self, card: String) {
        self.leave_section();
        let name = self.person(&card).map(|person| person.who.name.clone()).unwrap_or_default();
        let sent = self.order(Command::Studio(Craft::Duplicate(card)));
        self.studio.tells = Some((sent, Told::Duplicated(name)));
    }

    /// Deletes a card from wherever it is listed, once that asked twice.
    pub fn delete_person(&mut self, who: &Person) {
        let sent = self.order(Command::Studio(Craft::Delete(who.card.to_string())));
        self.studio.tells = Some((sent, Told::Deleted(who.card.to_string(), who.who.name.clone())));
    }

    /// Deletes the card that is open, once it was asked twice.
    fn delete_card(&mut self) {
        let Some((card, name)) = self.crafted().map(|open| (open.card.to_string(), open.work.name().to_owned())) else {
            return;
        };
        if self.sure_to_craft(Armed::Card) {
            // Whatever is written there goes with it.
            self.studio.names = None;
            if let Some(mark) = self.studio.marked.take() {
                self.leave_card_book(mark);
            }
            let sent = self.order(Command::Studio(Craft::Delete(card.clone())));
            self.studio.tells = Some((sent, Told::Deleted(card, name)));
        }
    }

    pub fn export_craft(&mut self, card: &str, name: &str, kind: &'static str, tx: &mut Tx) {
        let file = name.replace(['/', ':', '\\'], "_");
        let file = if file.trim().is_empty() { "Character".to_owned() } else { file };
        let options = FileDialogOptions {
            title: "Export this card".into(),
            filters: vec![("Character card".into(), vec![kind.into()])],
            file_name: Some(format!("{file}.{kind}")),
            ..FileDialogOptions::default()
        };
        let card = card.to_owned();
        tx.save_file(options, move |app: &mut App, picked, tx| match picked {
            Ok(Some(to)) => app.send(Command::Studio(Craft::Export { card: card.clone(), to })),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    pub fn import_craft(&mut self, tx: &mut Tx) {
        let filters = vec![("Character cards".into(), vec!["png".into(), "json".into()])];
        let options = FileDialogOptions { title: "Import cards".into(), filters, ..FileDialogOptions::default() };
        let folder = self.studio.desk.folder.as_deref().unwrap_or_default().to_owned();
        tx.open_files(options, move |app: &mut App, picked, tx| match picked {
            Ok(Some(files)) => {
                let many = files.len();
                let sent = app.order(Command::Studio(Craft::Import { files, folder: folder.clone() }));
                app.studio.tells = Some((sent, Told::Imported(many)));
            }
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn pick_card_face(&mut self, tx: &mut Tx) {
        let filters = vec![("Pictures".into(), PICTURES.map(str::to_owned).into())];
        let options = FileDialogOptions { title: "Pick a portrait".into(), filters, ..FileDialogOptions::default() };
        tx.open_file(options, |app: &mut App, picked, tx| match picked {
            Ok(Some(path)) => app.give_card_face(path),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn give_card_face(&mut self, picture: PathBuf) {
        self.craft(Craft::Face(picture));
    }

    /// Goes on with this card in the Co-Creator, once it is clear what becomes of the changes here.
    fn hand_to_cocreator(&mut self, tx: &mut Tx) {
        match self.crafted() {
            Some(open) if open.saving == Saving::Done => {
                let card = open.card.to_string();
                self.create_card(Some(card), tx);
            }
            Some(_) => self.popup = Some(Popup::SaveFirst),
            None => {}
        }
    }

    /// Goes there after all, now that the card is saved. One that couldn't be stays where it says why.
    pub fn follow_to_cocreator(&mut self, tx: &mut Tx) -> bool {
        if !self.studio.hands.is_some_and(|sent| self.heard(sent)) {
            return false;
        }
        self.studio.hands = None;
        let there = self.crafted().filter(|open| open.saving == Saving::Done).map(|open| open.card.to_string());
        let saved = there.is_some();
        if saved {
            self.create_card(there, tx);
        }
        saved
    }

    /// The part of the card's picture that fills a place: the one it gets, or the one it has.
    pub fn crafted_picture(&self, open: &Crafted, cut: Cut) -> Option<Pixels> {
        match &open.face {
            Some(face) => self.pictures.as_ref()?.get(&face.path, face.changed, cut),
            None => self.picture(self.person(&open.card)?, cut),
        }
    }

    /// Whether what is typed has got to the engine and back.
    #[cfg(test)]
    pub fn follows_card(&self) -> bool {
        self.heard(self.studio.sent) && self.heard(self.studio.came)
    }
}

/// What to do with the changes before somebody goes on in the Co-Creator.
pub fn over(app: &App) -> Vec<El> {
    if app.popup != Some(Popup::SaveFirst) || !app.is_crafting() {
        return Vec::new();
    }
    let Some(open) = app.crafted() else { return Vec::new() };
    let theme = &app.look.theme;
    let card = open.card.to_string();
    let saves = popup::choice(&icons::CHECK, "Save and open", "Your changes come along", theme, |app: &mut App, _| {
        app.save_card();
        app.studio.hands = Some(app.studio.sent);
    });
    let about = "The card as it is in your library. Your changes wait here";
    let without = popup::choice(&icons::SPARK, "Open without them", about, theme, move |app: &mut App, tx| {
        app.create_card(Some(card.clone()), tx);
        // They have just read that.
        app.studio.tells = None;
    });
    let menu = popup::menu(theme, [saves, without]).w(250.0).fill(theme.solid.alpha(1.0));
    let menu = popup::beside(menu, bench::TO_COCREATOR, Side::Top, Align::Start, 8.0);
    popup::beneath(app).into_iter().chain([menu]).collect()
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let page = match (app.crafted(), &app.studio.work) {
        (Some(open), Some(work)) => bench::view(app, open, work, cx).key("the card on the bench"),
        _ if app.studio.waits => el(),
        _ => desk::view(app, cx).key("every card"),
    };
    col().w_full().h_full().pt(ABOVE).child(page)
}

/// The pill that does what the page is about.
fn pill(sign: Option<&'static Icon>, label: &'static str, end: Option<&'static Icon>, theme: &Theme) -> El {
    row()
        .h(38.0)
        .items_center()
        .gap(7.0)
        .px(16.0)
        .radius(19.0)
        .fill(theme.accent)
        .children(sign.map(|sign| icon(sign, icons::SMALL, theme.accent_ink)))
        .child(text(label).font(body(13.5, 650.0)).color(theme.accent_ink).nowrap())
        .children(end.map(|sign| icon(sign, icons::SMALL, theme.accent_ink)))
}

/// One beside it, with only a line around it.
fn ghost(sign: &'static Icon, label: &'static str, theme: &Theme) -> El {
    row()
        .h(38.0)
        .items_center()
        .gap(7.0)
        .px(15.0)
        .radius(19.0)
        .border(1.0, theme.line_strong)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(icon(sign, icons::SMALL, theme.soft).group_color(theme.text))
        .child(text(label).font(body(13.5, 400.0)).color(theme.soft).group_color(theme.text).nowrap())
}

/// A smaller one. It is red once another press does something for good.
pub fn small(sign: Option<&'static Icon>, label: &'static str, armed: bool, theme: &Theme) -> El {
    let ink = if armed { theme.text } else { theme.soft };
    let whole = row()
        .h(30.0)
        .items_center()
        .gap(7.0)
        .px(12.0)
        .radius(15.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label_static(label)
        .children(sign.map(|sign| icon(sign, icons::TINY, ink).group_color(theme.text)))
        .child(text(label).font(body(12.5, 400.0)).color(ink).group_color(theme.text).nowrap());
    if armed {
        whole.fill(theme.danger_soft).border(1.0, theme.danger)
    } else {
        whole.border(1.0, theme.line_strong).hover_fill(theme.hover).hover_motion(QUICK, QUICK)
    }
}

/// The dashed one that adds something.
fn adds(label: impl Into<String>, size: f32, tall: f32, theme: &Theme) -> El {
    let label: String = label.into();
    row()
        .h(tall)
        .items_center()
        .gap(8.0)
        .pl(13.0)
        .pr(16.0)
        .radius(12.0)
        .border(1.0, theme.line_strong)
        .border_dash(3.0, 3.0)
        .hover_group()
        .hover_fill(theme.accent_soft)
        .hover_border(theme.accent_line)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(label.clone())
        .child(icon(&icons::PLUS, icons::TINY, theme.faint).group_color(theme.text))
        .child(text(label).font(body(size, 400.0)).color(theme.faint).group_color(theme.text).nowrap())
}

/// A round button with only a sign, for something small beside a text.
fn round(sign: &'static Icon, label: impl Into<String>, theme: &Theme) -> El {
    el().size(28.0, 28.0)
        .center()
        .radius(14.0)
        .hover_group()
        .hover_fill(theme.hover)
        .cursor(Cursor::Pointer)
        .label(label.into())
        .child(icon(sign, icons::TINY, theme.faint).group_color(theme.text))
}

/// How a card stands, with the light for it.
pub fn stands(saving: &Saving, theme: &Theme) -> (&'static str, Color) {
    match saving {
        Saving::Done => ("Saved", rune::oklcha(0.8, 0.14, 150.0, 1.0)),
        Saving::Waits => ("Not saved yet", rune::oklcha(0.85, 0.13, 85.0, 1.0)),
        Saving::Failed(_) => ("Couldn’t be saved", theme.danger),
    }
}

/// So many tokens, where there is hardly any room.
fn roughly(tokens: usize) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    let tenths = if tokens < 10_000 { (tokens + 50) / 100 } else { (tokens + 500) / 1_000 * 10 };
    match (tenths / 10, tenths % 10) {
        (whole, 0) => format!("{whole}k"),
        (whole, tenth) => format!("{whole}.{tenth}k"),
    }
}

/// Everything that is listed on the desk.
type Cards = Rc<[Arc<Person>]>;

#[cfg(test)]
mod tests {
    use super::roughly;

    #[test]
    fn a_number_of_tokens_is_as_short_as_in_3_x() {
        let said = [0, 999, 1_000, 1_049, 1_250, 9_960, 10_000, 12_499].map(roughly);
        assert_eq!(said, ["0", "999", "1k", "1k", "1.3k", "10k", "10k", "12k"]);
    }
}
