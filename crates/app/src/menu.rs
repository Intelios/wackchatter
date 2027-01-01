//! What a right click opens, wherever that is: a menu of our own, and never the Mac's.
//!
//! Rune puts every one of them together, for a field, for selected words, and for whatever here asks for one with
//! [`Tx::popup_menu`], and it knows what becomes of what is picked. It is told to hand them to the app, which draws
//! them. What somebody does most is in a strip right beside the pointer, each with a sign and a word. The rest is a
//! short list after it. Where there is no room below the pointer all of it is turned round, so that everything is as
//! near as it always is.
//!
//! A menu never takes the keyboard from where somebody writes. It only hears the keys before that does.

use std::cell::Cell;
use std::sync::Arc;

use rune::text::{RichLayoutOptions, measure_styled};
use rune::{
    Anim, Cursor, Cx, El, Icon, Key, KeyEvent, PopupEntry, PopupItem, PopupMenu, PopupMenuRequest, SelectionChange,
    TextStyle, Tx, col, el, row, text,
};

use crate::app::App;
use crate::controls::off;
use crate::icons::{self, icon};
use crate::island::Notice;
use crate::popup::shadow;
use crate::theme::{Theme, body};

/// Copies what is selected, as Rune does it.
pub const COPY: &str = "copy";
/// Copies all of a message. So does Copy in the strip while nothing in it is selected, and this isn't there.
pub const COPY_ALL: &str = "copy message";
/// What Rune calls the other things it knows how to do.
const PASTE: &str = "paste";
const OPEN_LINK: &str = "open-link";
const COPY_LINK: &str = "copy-link";
/// What can be done about a marked word: put in one of a few others, by their number, add it, or leave it as it is.
pub const GUESS: &str = "guess ";
pub const NO_GUESSES: &str = "no guesses";
pub const ADD_WORD: &str = "add word";
pub const LEAVE_IT: &str = "leave it";

/// How wide one is, and the most it gets for a long name in it.
const WIDE: [f32; 2] = [224.0, 340.0];
/// How tall a button of the strip and an item of the list are, and the line between two blocks with the room around it.
const QUICK: f32 = 46.0;
const ITEM: f32 = 30.0;
const LINE: f32 = 9.0;
/// Around all of it, and at both ends of an item.
const PAD: f32 = 5.0;
const INSIDE: f32 = 8.0;
/// Between an item's sign and its name, and how large signs are.
const GAP: f32 = 9.0;
const SIGN: f32 = 16.0;
/// How near it gets to the edge of the window.
const EDGE: f32 = 8.0;
/// How far one that is about a word stays above or below the pointer, so that the word can still be read.
const AWAY: f32 = 16.0;

const NAME: TextStyle = TextStyle { line_height: 18.0, ..body(13.0, 400.0) };
const WORD: TextStyle = TextStyle { line_height: 14.0, ..body(11.0, 400.0) };
/// The first guess at a word, which is nearly always the one.
const BEST: TextStyle = TextStyle { line_height: 18.0, ..body(15.0, 600.0) };

/// Marks what goes in the strip. Rune hands it on without looking at it.
const STRIP: &str = "strip";

/// Something for the strip, where there is room for a word.
pub fn quick(id: &str, word: &str) -> PopupItem {
    PopupItem::new(id, word).symbol(STRIP)
}

/// The sign of whatever can be in a menu, whoever offers it.
fn sign(id: &str) -> Option<&'static Icon> {
    let sign = match id {
        "cut" => &icons::CUT,
        COPY | COPY_ALL | "duplicate" => &icons::COPY,
        PASTE => &icons::PASTE,
        OPEN_LINK => &icons::LEAVE,
        COPY_LINK => &icons::LINK,
        ADD_WORD => &icons::BOOK,
        LEAVE_IT => &icons::CHECK,
        "edit" => &icons::PENCIL,
        "reply" => &icons::REFRESH,
        "another" => &icons::CHEVRON_RIGHT,
        "continue" => &icons::FORWARD,
        "branch" => &icons::BRANCH,
        "hide" => &icons::EYE_OFF,
        "show" => &icons::EYE,
        "go on" => &icons::CHAT,
        "new" => &icons::PLUS,
        "about" => &icons::CARD,
        "studio" => &icons::STUDIO,
        "export" => &icons::DOWNLOAD,
        "delete" => &icons::TRASH,
        _ => return None,
    };
    Some(sign)
}

/// What an item is called. Rune has names of its own for what it offers, as a Mac's menus write them.
fn name(item: &PopupItem) -> &str {
    match item.id() {
        OPEN_LINK => "Open link",
        COPY_LINK => "Copy link",
        _ => item.title(),
    }
}

/// What the app knows of menus: the one that is open, and the one that is about to be.
#[derive(Default)]
pub struct Menus {
    open: Option<Menu>,
    /// One about some words is on its way, and whether somebody had selected any of them.
    comes: Cell<Option<bool>>,
}

struct Menu {
    /// A scene has none.
    asked: Option<PopupMenuRequest>,
    at: [f32; 2],
    offers: PopupMenu,
    /// Somebody selected words before, and Copy is about those.
    selected: bool,
    /// What the pointer is on, and what the keyboard went to from there. Only one of them is lit.
    pointed: Option<Arc<str>>,
    lit: Option<Arc<str>>,
    /// Another press does what can't be taken back.
    armed: bool,
}

/// What stands together, with a line before the next.
enum Block<'a> {
    Strip(Vec<&'a PopupItem>),
    List(Vec<&'a PopupItem>),
}

/// The items of a menu one after another, and nothing where a line goes. A menu in a menu is part of the list.
fn flat(menu: &PopupMenu) -> Vec<Option<&PopupItem>> {
    let mut all = Vec::new();
    for entry in menu.entries() {
        match entry {
            PopupEntry::Item(item) => all.push(Some(item)),
            PopupEntry::Submenu { menu, .. } => {
                all.push(None);
                all.extend(flat(menu));
                all.push(None);
            }
            _ => all.push(None),
        }
    }
    all
}

impl Menu {
    /// Whether it is about all of a message, and nothing in it is selected.
    fn is_about_all(&self) -> bool {
        !self.selected && self.offers.find(COPY_ALL).is_some()
    }

    fn is_about_word(&self) -> bool {
        [ADD_WORD, LEAVE_IT].iter().any(|id| self.offers.find(id).is_some())
    }

    /// Everything in it, as it is when it opens downwards.
    fn blocks(&self) -> Vec<Block<'_>> {
        let writes = self.offers.find(PASTE).is_some();
        let mut blocks: Vec<Block> = Vec::new();
        let mut apart = true;
        for item in flat(&self.offers) {
            let Some(item) = item else {
                apart = true;
                continue;
            };
            let quick = item.symbol_name() == Some(STRIP) || writes && matches!(item.id(), "cut" | COPY | PASTE);
            // Copy waits for a selection in the strip of a field. In a list it would only be in the way.
            let idle = item.id() == COPY && !quick && !item.is_enabled();
            if idle || item.id() == COPY_ALL && self.is_about_all() {
                continue;
            }
            match blocks.last_mut() {
                Some(Block::Strip(items)) if quick && !apart => items.push(item),
                Some(Block::List(items)) if !quick && !apart => items.push(item),
                _ => blocks.push(if quick { Block::Strip(vec![item]) } else { Block::List(vec![item]) }),
            }
            apart = false;
        }
        blocks
    }

    /// Lets go of what the pointer or the keyboard was at, and says whether that was to be seen.
    fn moves(&mut self) -> bool {
        self.lit.take().is_some() | std::mem::take(&mut self.armed)
    }
}

/// How large all of it is.
fn size(blocks: &[Block]) -> [f32; 2] {
    let (mut wide, mut tall) = (WIDE[0], 2.0 * PAD + LINE * blocks.len().saturating_sub(1) as f32);
    for block in blocks {
        match block {
            Block::Strip(_) => tall += QUICK,
            Block::List(items) => {
                tall += ITEM * items.len() as f32;
                wide = items.iter().map(|item| needs(item)).fold(wide, f32::max);
            }
        }
    }
    [wide.min(WIDE[1]), tall]
}

/// How wide a menu has to be for this one.
fn needs(item: &PopupItem) -> f32 {
    let words = measure_styled(name(item), &[], &[], style(item), None, RichLayoutOptions::new()).0;
    let sign = if sign(item.id()).is_some() { SIGN + GAP } else { 0.0 };
    (words + sign).ceil() + 2.0 * (PAD + INSIDE)
}

fn style(item: &PopupItem) -> TextStyle {
    if item.id().strip_prefix(GUESS) == Some("0") { BEST } else { NAME }
}

/// Where one of this size goes when the pointer is here: beside it, on the side there is room, and so far above or below
/// it. The last says whether that is above.
fn place(at: [f32; 2], size: [f32; 2], window: [f32; 2], away: f32) -> ([f32; 2], bool) {
    let fits = |n: usize, from: f32| from + size[n] + EDGE <= window[n];
    let left = if fits(0, at[0]) { at[0] } else { at[0] - size[0] };
    let up = !fits(1, at[1] + away) && at[1] > window[1] / 2.0;
    let top = if up { at[1] - away - size[1] } else { at[1] + away };
    let inside = |from: f32, n: usize| from.min(window[n] - size[n] - EDGE).max(EDGE);
    ([inside(left, 0), inside(top, 1)], up)
}

/// What the keyboard gets to from here, line by line and along the strip.
fn step(lines: &[Vec<Arc<str>>], from: Option<&Arc<str>>, key: &Key) -> Option<Arc<str>> {
    let here = from.and_then(|from| {
        let find = |line: &Vec<Arc<str>>| line.iter().position(|id| id == from);
        lines.iter().enumerate().find_map(|(n, line)| Some((n, find(line)?)))
    });
    let (many, last) = (lines.len(), lines.len().checked_sub(1)?);
    let (line, along) = match (here, key) {
        (None, Key::Up) => (last, 0),
        (None, _) => (0, 0),
        (Some((line, _)), Key::Up) => ((line + many - 1) % many, 0),
        (Some((line, _)), Key::Down) => ((line + 1) % many, 0),
        (Some((line, along)), Key::Left) => (line, (along + lines[line].len() - 1) % lines[line].len()),
        (Some((line, along)), _) => (line, (along + 1) % lines[line].len()),
    };
    lines[line].get(along).cloned()
}

/// Has Rune hand every menu to the app.
pub fn ours(app: rune::App<App>) -> rune::App<App> {
    app.in_window_popup_menus(true).on_popup_menu(|app, asked, _| app.open_menu(asked))
}

impl Menus {
    /// Somebody clicked on a message, or on words in it, and whether they had selected any there.
    pub fn is_about(&self, selected: bool) {
        self.comes.set(Some(selected));
    }

    /// Whether one is there to be seen. Rune closes it without a word once another window is in front.
    pub fn is_open(&self) -> bool {
        self.open.as_ref().is_some_and(|menu| menu.asked.as_ref().is_none_or(PopupMenuRequest::is_open))
    }

    #[cfg(any(debug_assertions, test))]
    pub fn show(&mut self, at: [f32; 2], offers: PopupMenu) {
        let selected = self.comes.take().unwrap_or(true);
        self.open = Some(Menu { asked: None, at, offers, selected, pointed: None, lit: None, armed: false });
    }
}

impl App {
    fn open_menu(&mut self, asked: PopupMenuRequest) {
        let (point, offers) = (asked.point(), asked.menu().clone());
        let selected = self.menu.comes.take().unwrap_or(true);
        let (at, asked) = ([point.x, point.y], Some(asked));
        self.menu.open = Some(Menu { asked, at, offers, selected, pointed: None, lit: None, armed: false });
    }

    fn close_menu(&mut self, tx: &mut Tx) {
        self.menu.open = None;
        tx.resolve_popup_menu(None);
    }

    /// Forgets one that Rune closed.
    pub fn tend_menu(&mut self) {
        if self.menu.open.is_some() && !self.menu.is_open() {
            self.menu.open = None;
        }
    }

    /// Does what was picked. What can't be taken back asks for another press first.
    fn pick_offer(&mut self, id: &str, tx: &mut Tx) {
        let Some(menu) = &mut self.menu.open else { return };
        let Some(item) = menu.offers.find(id).filter(|item| item.is_enabled()) else { return };
        if item.is_destructive() && !std::mem::replace(&mut menu.armed, true) {
            return;
        }
        let writes = menu.offers.find(PASTE).is_some();
        let id = if id == COPY && menu.is_about_all() { COPY_ALL } else { id };
        self.menu.open = None;
        tx.resolve_popup_menu(Some(id));
        if matches!(id, COPY | COPY_LINK) && !writes {
            self.tell(Notice::copied(), tx.clock());
        }
    }

    /// A key while one is open. Whatever it has no use for closes it and goes on to where somebody writes.
    fn menu_key(&mut self, lines: &[Vec<Arc<str>>], event: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(menu) = &mut self.menu.open else { return false };
        let at = menu.lit.clone().or_else(|| menu.pointed.clone());
        match &event.key {
            Key::Modifier { .. } => return false,
            Key::Up | Key::Down | Key::Left | Key::Right => {
                menu.moves();
                menu.lit = step(lines, at.as_ref(), &event.key);
            }
            Key::Escape => self.close_menu(tx),
            Key::Enter => match at {
                Some(id) => self.pick_offer(&id, tx),
                None => self.close_menu(tx),
            },
            _ => {
                self.close_menu(tx);
                return false;
            }
        }
        true
    }

    /// A Mac selects the word under a right click. Here Copy is about all of a message then, so nobody needs that, and
    /// it is let go of before it is seen. Nothing else selects words while a menu comes or is open.
    pub fn let_go_of_word(&mut self, change: &SelectionChange, tx: &mut Tx) {
        if change.dragging() {
            self.menu.comes.set(None);
            return tx.live_only();
        }
        if self.menu.comes.get().is_some() {
            self.menu.comes.set(Some(false));
        } else if let Some(menu) = &mut self.menu.open {
            menu.selected = false;
        } else {
            return tx.live_only();
        }
        if !change.cleared() {
            tx.clear_text_selection();
        }
    }
}

/// The menu, and what hears a press beside it.
pub fn view(app: &App, cx: &Cx<App>) -> Option<[El; 2]> {
    let menu = app.menu.open.as_ref().filter(|_| app.menu.is_open())?;
    let theme = &app.look.theme;
    let mut blocks = menu.blocks();
    let [wide, tall] = size(&blocks);
    let away = if menu.is_about_word() { AWAY } else { 0.0 };
    let ([left, top], up) = place(menu.at, [wide, tall], [cx.window_width(), cx.window_height()], away);
    if up {
        blocks.reverse();
        blocks.iter_mut().for_each(|block| match block {
            Block::Strip(_) => {}
            Block::List(items) => items.reverse(),
        });
    }

    // A press beside it does nothing else, a right click opens the next one where it lands, and whoever scrolls has
    // thought better of it.
    let beside = el()
        .key("beside the menu")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .a11y_hidden()
        .cursor(Cursor::Default)
        .keeps_text_selection()
        .on_press(|app: &mut App, tx: &mut Tx| app.close_menu(tx))
        .on_secondary_press(|app: &mut App, _, tx: &mut Tx| app.close_menu(tx))
        .modal_secondary_repost(true)
        .wheel_dismiss_below(true);

    let open = |items: &[&PopupItem]| -> Vec<Arc<str>> {
        items.iter().filter(|item| item.is_enabled()).map(|item| item.id().into()).collect()
    };
    let lines = blocks.iter().flat_map(|block| match block {
        Block::Strip(items) => vec![open(items)],
        Block::List(items) => open(items).into_iter().map(|id| vec![id]).collect(),
    });
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    let between = || {
        let line = el().w_full().h(1.0).fill(theme.line);
        col().w_full().h(LINE).px(INSIDE).justify_center().child(line)
    };
    let all = blocks.iter().enumerate().flat_map(|(n, block)| {
        let block = match block {
            Block::Strip(items) => {
                vec![row().w_full().gap(2.0).children(items.iter().map(|one| button(one, menu, theme)))]
            }
            Block::List(items) => items.iter().map(|one| item(one, menu, theme)).collect(),
        };
        (n > 0).then(between).into_iter().chain(block)
    });
    let open = col()
        .key("menu")
        .pin(Some(left), Some(top), None, None)
        .w(wide)
        .h(tall)
        .padding(PAD)
        .radius(14.0)
        // It lies over text more than anything else does, and none of that may shine through.
        .fill(theme.solid.alpha(1.0))
        .border(1.0, theme.line_strong)
        .box_shadow(shadow())
        .role("menu")
        .cursor(Cursor::Default)
        .keeps_text_selection()
        // A press between two items, or on one that can't be used now, isn't one beside it.
        .on_press(|_: &mut App, tx: &mut Tx| tx.live_only())
        .focusable(false)
        .instant_changes()
        .key_layer(move |app: &mut App, event: &KeyEvent, tx: &mut Tx| app.menu_key(&lines, event, tx))
        .children(all);
    Some([beside, open])
}

/// One in the strip.
fn button(item: &PopupItem, menu: &Menu, theme: &Theme) -> El {
    let ink = if menu.is_at(item) { theme.text } else { theme.soft };
    let sign = sign(item.id()).map(|sign| icon(sign, SIGN, theme.muted).group_color(theme.text));
    let word = text(name(item).to_owned()).font(WORD).color(ink).group_color(theme.text).nowrap();
    let inside = col().grow(1.0).flex_basis(0.0).min_w(0.0).h(QUICK).center().gap(3.0).children(sign).child(word);
    pressed(inside.label(name(item)), item, menu, theme)
}

/// One in the list.
fn item(item: &PopupItem, menu: &Menu, theme: &Theme) -> El {
    let (best, sure) = (style(item) == BEST, menu.armed && item.is_destructive());
    let [ink, faint] = match item.is_destructive() {
        true => [theme.danger; 2],
        false => [if best { theme.accent } else { theme.text }, theme.faint],
    };
    let sign = sign(item.id()).map(|sign| icon(sign, SIGN, faint));
    let name = if sure { "Click again to delete" } else { name(item) };
    let words = text(name.to_owned()).font(style(item)).color(ink).truncate().min_w(0.0);
    let inside = row().w_full().h(ITEM).items_center().gap(GAP).px(INSIDE).children(sign).child(words).label(name);
    let inside = if sure { inside.fill(theme.danger_soft).border(1.0, theme.danger_line) } else { inside };
    pressed(inside, item, menu, theme)
}

impl Menu {
    /// The keyboard went to this one.
    fn is_at(&self, item: &PopupItem) -> bool {
        self.lit.as_deref() == Some(item.id())
    }
}

/// What all of them have in common: what lights up, and what comes of a press.
fn pressed(inside: El, item: &PopupItem, menu: &Menu, theme: &Theme) -> El {
    let id: Arc<str> = item.id().into();
    let inside = inside.key(format!("offers {id}")).radius(9.0).role("menuitem");
    if !item.is_enabled() {
        return off(inside);
    }
    let lit = if item.is_destructive() { theme.danger_soft } else { theme.hover };
    // The keyboard takes the light away from the pointer until that moves on.
    let inside = match &menu.lit {
        Some(_) if menu.is_at(item) => inside.fill(lit),
        Some(_) => inside,
        None => inside.hover_group().hover_fill(lit).hover_motion(Anim::INSTANT, Anim::INSTANT),
    };
    let points = Arc::clone(&id);
    inside
        .cursor(Cursor::Pointer)
        .on_hover_change(move |app: &mut App, here, tx: &mut Tx| {
            let Some(menu) = &mut app.menu.open else { return tx.live_only() };
            menu.pointed = here.then(|| Arc::clone(&points));
            if !menu.moves() {
                tx.live_only();
            }
        })
        .on_press(move |app: &mut App, tx: &mut Tx| app.pick_offer(&id, tx))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: [f32; 2] = [1000.0, 700.0];

    #[test]
    fn it_opens_beside_the_pointer_where_there_is_room() {
        let place = |at: [f32; 2], window: [f32; 2], away: f32| place(at, [224.0, 200.0], window, away);
        assert_eq!(place([100.0, 100.0], WINDOW, 0.0), ([100.0, 100.0], false));
        // At the bottom, where somebody writes, it ends at the pointer.
        assert_eq!(place([100.0, 650.0], WINDOW, 0.0), ([100.0, 450.0], true));
        assert_eq!(place([950.0, 650.0], WINDOW, 0.0), ([726.0, 450.0], true));
        // One about a word leaves that to be read.
        assert_eq!(place([100.0, 100.0], WINDOW, 16.0), ([100.0, 116.0], false));
        assert_eq!(place([100.0, 480.0], WINDOW, 16.0), ([100.0, 264.0], true));
        // In a window that is hardly larger, all of it is seen.
        assert_eq!(place([100.0, 140.0], [300.0, 220.0], 0.0), ([8.0, 8.0], true));
        assert_eq!(place([5.0, 2.0], WINDOW, 0.0), ([8.0, 8.0], false));
    }

    #[test]
    fn the_arrows_go_along_the_strip_and_down_the_list() {
        let lines: Vec<Vec<Arc<str>>> = vec![vec!["copy".into(), "edit".into()], vec!["hide".into()]];
        let goes = |from: Option<&str>, key: Key| {
            let from: Option<Arc<str>> = from.map(Into::into);
            step(&lines, from.as_ref(), &key).map(|id| id.to_string())
        };
        assert_eq!(goes(None, Key::Down).as_deref(), Some("copy"));
        assert_eq!(goes(None, Key::Up).as_deref(), Some("hide"));
        assert_eq!(goes(Some("copy"), Key::Right).as_deref(), Some("edit"));
        assert_eq!(goes(Some("copy"), Key::Left).as_deref(), Some("edit"));
        assert_eq!(goes(Some("edit"), Key::Down).as_deref(), Some("hide"));
        assert_eq!(goes(Some("hide"), Key::Down).as_deref(), Some("copy"));
        assert_eq!(goes(Some("hide"), Key::Right).as_deref(), Some("hide"));
        assert_eq!(step(&[], None, &Key::Down), None);
    }
}
