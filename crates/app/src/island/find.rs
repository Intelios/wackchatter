//! Finding words on the page somebody is at. The island is a field meanwhile, and says where in all that
//! was found somebody is. The chat is what the engine looks through, and everything else is `crate::find`'s.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use rune::{Cursor, El, Icon, Key, KeyEvent, TextEdit, TextHighlight, TextStyle, Tx, el, row, text};
use wackchatter_engine::{Command, Finding, Hit, Row};

use super::options::field;
use super::{HEIGHT, apart, over};
use crate::app::App;
use crate::chat::{self, Place};
use crate::controls::QUICK;
use crate::find::{Area, HERE, Looks};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::theme::{Theme, body};

/// The field's key.
const FIELD: &str = "find on the page";
/// How wide it is, and beside the names of what there is to look through.
const WIDE: [f32; 2] = [210.0, 170.0];

#[derive(Default)]
pub struct Find {
    /// What was looked for last is still in it the next time.
    pub edit: TextEdit,
    pub open: bool,
    /// It has only just opened, with what was looked for last. Nobody is taken anywhere for that before they ask.
    pub begins: bool,
    /// What is looked through.
    pub area: Area,
    /// Where it all is, in anything but a chat.
    pub looks: RefCell<Looks>,
    /// The same in the chat.
    found: Option<Arc<Finding>>,
    /// Which of them somebody is at.
    at: usize,
    /// They have to be taken there.
    goes: bool,
    /// The rows of the chat that are on screen.
    pub seen: Range<usize>,
}

impl Find {
    /// What to mark in a piece of a message.
    pub fn marks(&self, said: &Row, place: Place) -> Marks<'_> {
        let Some(found) = self.found.as_ref().filter(|_| self.open) else { return Marks::default() };
        let hits = &found.hits;
        let here = (place.message, place.piece);
        let from = hits.partition_point(|hit| (hit.message, hit.piece) < here);
        let to = from + hits[from..].partition_point(|hit| (hit.message, hit.piece) == here);
        // A message that was changed a moment ago is looked through again in the next.
        if from == to || hits[from].revision != said.revision {
            return Marks::default();
        }
        let now = (from..to).contains(&self.at).then(|| self.at - from);
        Marks { number: found.number, hits: &hits[from..to], now }
    }

    /// Takes in what the engine has found by now.
    fn follow(&mut self, found: Option<Arc<Finding>>, seen: Option<Range<(usize, usize)>>) {
        let Some(new) = found.filter(|new| self.found.as_ref().is_none_or(|old| old.number != new.number)) else {
            return;
        };
        let was = self.found.as_ref().and_then(|old| old.hits.get(self.at));
        let place = |hit: &Hit| (hit.message, hit.piece, hit.text, hit.range.start);
        let same = self.found.as_ref().is_some_and(|old| old.words == new.words);
        self.at = match was {
            // Typing on stays where it is, if the longer word is there too.
            Some(was) => {
                let after = new.hits.partition_point(|hit| place(hit) < place(was));
                nearest(&new.hits, after, was.message)
            }
            None => {
                let seen = seen.unwrap_or_default();
                let first = new.hits.partition_point(|hit| (hit.message, hit.piece) < seen.start);
                let on_screen = new.hits.get(first).is_some_and(|hit| (hit.message, hit.piece) < seen.end);
                // Most people look for what was said before.
                if on_screen { first } else { first.saturating_sub(1) }
            }
        };
        // New messages take nobody anywhere.
        self.goes |= !same && !new.hits.is_empty();
        self.found = Some(new);
    }
}

/// Which of two neighbours is nearer: the one before `after`, or that one.
fn nearest(hits: &[Hit], after: usize, message: usize) -> usize {
    let far = |at: usize| hits.get(at).map(|hit| hit.message.abs_diff(message));
    match (after.checked_sub(1).and_then(far), far(after)) {
        (Some(before), Some(next)) if before < next => after - 1,
        (Some(_), None) => after - 1,
        _ => after,
    }
}

/// What was found in a piece of a message.
#[derive(Clone, Copy, Debug, Default)]
pub struct Marks<'a> {
    number: u64,
    hits: &'a [Hit],
    /// Which of them somebody is at.
    now: Option<usize>,
}

impl Marks<'_> {
    /// Different whenever something else is marked.
    pub fn stamp(&self) -> Option<(u64, Option<usize>)> {
        (!self.hits.is_empty()).then_some((self.number, self.now))
    }

    /// Those in one of its texts.
    pub fn of(&self, text: usize, theme: &Theme) -> Vec<TextHighlight> {
        let hits = self.hits.iter().enumerate().filter(|(_, hit)| hit.text == text);
        let mark = |(n, hit): (usize, &Hit)| {
            if self.now == Some(n) {
                TextHighlight::new(hit.range.clone(), theme.accent).color(theme.accent_ink).key(HERE)
            } else {
                TextHighlight::new(hit.range.clone(), theme.accent_line)
            }
        };
        hits.map(mark).collect()
    }
}

impl App {
    /// Looks for words in this from now on.
    pub fn find_in(&mut self, area: Area, tx: &mut Tx) {
        if area != Area::Sheet {
            self.popup = None;
        }
        let find = &mut self.island.find;
        let long = find.edit.text.len();
        find.edit.set_selection(0, long);
        let was = std::mem::replace(&mut find.open, true);
        let before = std::mem::replace(&mut find.area, area);
        find.begins = !was || find.begins && before == area;
        if !was {
            self.island.from = tx.focused().map(str::to_owned);
        }
        if !was || before != area {
            (find.found, find.goes, find.looks) = (None, false, RefCell::default());
            if area == Area::Chat {
                self.look_for_words();
            } else if was && before == Area::Chat {
                self.send(Command::Find(None));
            }
        }
        tx.focus_when_shown(FIELD, false);
    }

    /// For the pictures of it.
    #[cfg(any(debug_assertions, test))]
    pub fn find_words(&mut self, area: Area, words: &str) {
        crate::controls::refill(&mut self.island.find.edit, words);
        let find = &mut self.island.find;
        (find.open, find.area, find.begins) = (true, area, false);
        self.tend_find();
    }

    /// Leaves somebody where the words are if they can write there, or else where they came from.
    pub fn close_find(&mut self, tx: &mut Tx) {
        let stays = !self.island.find.begins && self.stay_at_found(tx);
        self.leave_find();
        if let Some(from) = self.island.from.take().filter(|_| !stays) {
            tx.return_focus(from, tx.focus_visible());
        }
    }

    /// The same when what was looked through is gone.
    pub fn leave_find(&mut self) {
        let find = &mut self.island.find;
        if std::mem::take(&mut find.open) {
            (find.found, find.goes, find.looks) = (None, false, RefCell::default());
            if find.area == Area::Chat {
                self.send(Command::Find(None));
            }
        }
    }

    /// Somebody typed. Everything but the chat is looked through when it is drawn.
    fn look_for_words(&self) {
        if self.island.find.area == Area::Chat {
            self.send(Command::Find(Some(self.island.find.edit.text.as_str().into())));
        }
    }

    /// Goes on to the next one down the page, or back up. After the last comes the first.
    pub fn find_next(&mut self, down: bool, tx: &mut Tx) {
        if !self.is_finding() {
            return self.find(tx);
        }
        let find = &mut self.island.find;
        let begins = std::mem::take(&mut find.begins);
        if find.area != Area::Chat {
            let looks = find.looks.get_mut();
            if begins {
                looks.go()
            } else {
                looks.step(down)
            }
            return self.wake();
        }
        let many = find.found.as_ref().map_or(0, |found| found.hits.len());
        if many > 0 {
            if !begins {
                find.at = (find.at + if down { 1 } else { many - 1 }) % many;
            }
            find.goes = true;
            self.wake();
        }
    }

    fn find_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        match event.key {
            Key::Enter => self.find_next(!event.mods.shift, tx),
            _ => return false,
        }
        true
    }

    /// Marks what was found by now.
    pub fn tend_find(&mut self) {
        let here = self.view.chat.as_ref().map(|chat| &chat.chat);
        let found = self.view.finding.clone().filter(|found| here == Some(&found.chat));
        if !self.island.find.open || self.island.find.area != Area::Chat {
            return;
        }
        if self.view.finding.is_none() {
            self.island.find.found = None;
            return;
        }
        let rows = &self.island.find.seen;
        let place = |row: usize| self.plan.at(row).map(|(_, place)| (place.message, place.piece));
        let seen = place(rows.start).map(|from| from..place(rows.end).unwrap_or((usize::MAX, 0)));
        self.island.find.follow(found, seen);
        self.island.find.goes &= !self.island.find.begins;
    }

    /// Takes somebody to the one they are at.
    pub fn follow_find(&mut self, tx: &mut Tx) -> bool {
        if !std::mem::take(&mut self.island.find.goes) {
            return false;
        }
        let find = &self.island.find;
        let hit = find.found.as_ref().and_then(|found| found.hits.get(find.at));
        if let (Some(hit), Some(chat)) = (hit, &self.view.chat)
            && let Some(row) = self.plan.name_of(Place { message: hit.message, piece: hit.piece })
        {
            tx.scroll_center_highlight_unless_visible_in(chat::name(chat), row, HERE);
        }
        true
    }

    /// Which one somebody is at, and how many there are.
    fn found_so_far(&self) -> Option<(usize, usize)> {
        let find = &self.island.find;
        if find.area != Area::Chat {
            return find.looks.borrow().so_far();
        }
        find.found.as_ref().map(|found| (find.at, found.hits.len()))
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let find = &app.island.find;
    let hint = find.area.hint(app);
    let areas = app.areas();
    let field = field(&find.edit, FIELD, hint, hint, theme)
        .on_edit(|app: &mut App| &mut app.island.find.edit)
        .on_input_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| app.find_key(event, tx))
        .on_input_change(|app: &mut App, _: &mut Tx| {
            app.island.find.begins = false;
            app.look_for_words();
        });
    let font = TextStyle { line_height: 16.25, ..body(12.5, 400.0) };
    let found = app.found_so_far();
    let words = match found {
        Some((_, 0)) => "Not found".into(),
        Some((at, many)) => format!("{} of {}", grouped(at as u64 + 1), grouped(many as u64)),
        None => String::new(),
    };
    let count = text(words).font(font).color(theme.muted).font_features([(*b"tnum", 1)]).nowrap();
    let count = count.role("status").live_region(rune::LiveRegion::Polite);
    let some = found.is_some_and(|(_, many)| many > 0);
    let go = |label, sign, down| {
        let button = button(label, sign, theme);
        if some {
            button.on_press(move |app: &mut App, tx: &mut Tx| app.find_next(down, tx))
        } else {
            button.disabled(true).opacity(0.4).cursor(Cursor::Default)
        }
    };
    // Where there are several things side by side, which of them it is, and the way to the others.
    let several = areas.len() > 1;
    let ways = several.then(|| {
        let ways = areas.iter().map(|&area| {
            let here = area == find.area;
            let ink = if here { theme.text } else { theme.faint };
            let words = text(area.name(app)).font(body(12.5, 500.0)).color(ink).group_color(theme.text).nowrap();
            let way = row().key(area.name(app)).h(28.0).items_center().px(10.0).radius(14.0).hover_group();
            let way = way.cursor(Cursor::Pointer).role("radio").checked(here).label_static(area.name(app)).child(words);
            let way = way.preserve_focus_on_press(true);
            let way = way.on_press(move |app: &mut App, tx: &mut Tx| app.find_in(area, tx));
            if here { way.fill(over()) } else { way }
        });
        row().items_center().px(5.0).role("radiogroup").label_static("Where to look").children(ways.collect::<Vec<_>>())
    });
    row()
        .h(HEIGHT)
        .items_center()
        .gap(2.0)
        .pl(17.0)
        .pr(8.0)
        .role("search")
        .on_escape(|app: &mut App, tx: &mut Tx| app.close_find(tx))
        .child(icon(&icons::SEARCH, icons::MEDIUM, theme.muted))
        .child(el().w(WIDE[usize::from(several)]).px(8.0).child(field.w_full()))
        .child(row().min_w(72.0).justify_end().pr(8.0).child(count))
        .child(go("Previous", &icons::CHEVRON_UP, false).shortcut_hint("⇧⌘G"))
        .child(go("Next", &icons::CHEVRON_DOWN, true).shortcut_hint("⌘G"))
        .children(ways.map(|ways| row().items_center().child(apart()).child(ways)))
        .child(apart())
        .child(button("Done", &icons::CLOSE, theme).on_press(|app: &mut App, tx: &mut Tx| app.close_find(tx)))
}

fn button(label: &'static str, sign: &'static Icon, theme: &Theme) -> El {
    el().size(34.0, 34.0)
        .center()
        .radius(17.0)
        .hover_group()
        .hover_fill(over())
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .label_static(label)
        .help(label)
        .child(icon(sign, icons::MEDIUM, theme.muted).group_color(theme.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(number: u64, words: &str, messages: &[usize]) -> Option<Arc<Finding>> {
        let hit = |message: &usize| Hit { message: *message, revision: 0, piece: 0, text: 0, range: 0..words.len() };
        let hits = messages.iter().map(hit).collect();
        Some(Arc::new(Finding { number, chat: "a chat".into(), words: words.into(), hits }))
    }

    #[test]
    fn it_begins_where_somebody_is() {
        let at = |seen: Range<usize>, messages: &[usize]| {
            let mut find = Find::default();
            find.follow(finding(1, "lamp", messages), Some((seen.start, 0)..(seen.end, 0)));
            (messages[find.at], find.goes)
        };
        // What is on screen, or what was said before it, or else after.
        assert_eq!(at(40..50, &[3, 38, 42, 47, 60]), (42, true));
        assert_eq!(at(40..50, &[3, 38, 60]), (38, true));
        assert_eq!(at(40..50, &[60, 70]), (60, true));
    }

    #[test]
    fn it_stays_there_while_somebody_types_on() {
        let mut find = Find::default();
        find.follow(finding(1, "la", &[3, 38, 42, 47]), Some((40, 0)..(50, 0)));
        find.follow(finding(2, "lam", &[3, 42, 47]), None);
        assert_eq!(find.at, 1);
        find.follow(finding(3, "lamp", &[3, 47]), None);
        assert_eq!(find.at, 1, "the nearest that is left");
        find.goes = false;
        // A new message has it too.
        find.follow(finding(4, "lamp", &[3, 47, 51]), None);
        assert_eq!((find.at, find.goes), (1, false));
        find.follow(finding(5, "lampo", &[]), None);
        assert_eq!((find.at, find.goes), (0, false));
    }
}
