//! The card of whoever the chat is with, to look something up in: at a glance from their portrait, or
//! all of it beside the chat. Both are at the same place in it, so one goes on where the other was.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use rune::text::SpanBox;
use rune::{
    Align, Anim, Cursor, El, Key, KeyEvent, Shadow, Side, Span, SurfaceFit, TextEdit, TextStyle, Tx, col, el, memo,
    oklcha, rich, row, text, text_input,
};
use wackchatter_engine::{Cut, Reading, Transcript};
use wackchatter_story::card::reading::{Hits, Section, first};

use crate::app::App;
use crate::chat::{After, Setting, face_of, selectable};
use crate::controls::{QUICK, hint, plain, refill, scrolls};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::margin::{AFTER, BEFORE, Tool};
use crate::popup::{Popup, beneath, beside};
use crate::theme::{LEADING, Theme, body, display, mono};

/// What somebody is reading.
#[derive(Default)]
pub struct Reader {
    /// What is looked for.
    words: TextEdit,
    /// Where that is, and in what.
    found: Option<(Arc<Reading>, Hits)>,
    /// The section that was open last in each card, by the name of its file.
    places: HashMap<Arc<str>, String>,
}

/// The fields to look for something with: beside a chat, and at a glance.
pub const FIND: &str = "find in the card";
pub const FIND_AT_A_GLANCE: &str = "find at a glance";

/// Where a card is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Glance,
    Margin,
}

impl Place {
    /// What the field to look for something is called there, and the row of sections.
    const fn keys(self) -> [&'static str; 2] {
        match self {
            Self::Glance => [FIND_AT_A_GLANCE, "sections at a glance"],
            Self::Margin => [FIND, "sections of the card"],
        }
    }
}

/// Which sections there are, and which of them is open.
fn opened<'c>(app: &App, chat: &'c Transcript) -> (&'c [Section], usize) {
    let sections = &chat.reading.sections;
    (sections, first(sections, app.reader.places.get(&chat.card).map(String::as_str)))
}

impl App {
    /// Shows somebody's card at a glance, at the portrait that was pressed.
    pub fn glance_at(&mut self, message: &Arc<str>, tx: &mut Tx) {
        let open = Popup::Glance(Arc::clone(message));
        if self.popup.as_ref() == Some(&open) {
            self.popup = None;
            return;
        }
        if self.margin.tool != Some(Tool::Card) {
            self.look_for_in_card("");
        }
        self.popup = Some(open);
        if tx.press_point().is_none() {
            tx.focus_when_shown(Place::Glance.keys()[0], true);
        }
    }

    /// Opens the whole card beside the chat, with these words looked for in it. Without any it is
    /// where the glance was.
    pub fn read_card(&mut self, words: Option<&str>, tx: &mut Tx) {
        self.popup = None;
        if self.margin.tool != Some(Tool::Card) {
            self.open_tool(Some(Tool::Card), tx);
        }
        if let Some(words) = words {
            self.look_for_in_card(words);
        }
        tx.focus_when_shown(Place::Margin.keys()[0], false);
    }

    /// The card is closed. It is opened at the same section the next time.
    pub fn leave_card(&mut self) {
        (self.reader.words, self.reader.found) = (TextEdit::default(), None);
    }

    pub fn look_for_in_card(&mut self, words: &str) {
        refill(&mut self.reader.words, words);
        self.find_in_card();
    }

    /// Looks for the words, and goes to where the first of them are if there are none in what is open.
    fn find_in_card(&mut self) {
        self.reader.found = None;
        let Some(chat) = self.view.chat.clone() else { return };
        let (sections, open) = opened(self, &chat);
        let Some(hits) = Hits::of(&self.reader.words.text, sections) else { return };
        if let Some(there) = hits.elsewhere(open) {
            self.open_section(&sections[there].id);
        }
        self.reader.found = Some((Arc::clone(&chat.reading), hits));
    }

    /// The name of the section that is open.
    #[cfg(test)]
    pub fn reader_place(&self) -> String {
        let chat = self.view.chat.as_ref().expect("a chat");
        let (sections, open) = opened(self, chat);
        sections[open].label.clone()
    }

    fn open_section(&mut self, id: &str) {
        if let Some(chat) = &self.view.chat {
            self.reader.places.insert(Arc::clone(&chat.card), id.to_owned());
        }
    }

    /// Looks again when the card is another one, or says something else now. Nobody is taken anywhere
    /// for that.
    pub fn tend_card(&mut self) {
        let Some((reading, _)) = &self.reader.found else { return };
        match &self.view.chat {
            Some(chat) if Arc::ptr_eq(&chat.reading, reading) => {}
            Some(chat) => {
                let hits = Hits::of(&self.reader.words.text, &chat.reading.sections);
                self.reader.found = hits.map(|hits| (Arc::clone(&chat.reading), hits));
            }
            None => self.leave_card(),
        }
    }
}

/// The whole card, beside the chat.
pub fn view(app: &App) -> El {
    let Some(chat) = &app.view.chat else { return el() };
    let theme = &app.look.theme;
    let portrait = portrait(app, chat, [110.0, 150.0], 16.0);
    let name = TextStyle { tracking: -1.76, line_height: 39.6, ..display(44.0, 800.0) };
    let edit = plain(Some(&icons::PENCIL), "Edit card", theme);
    let card = Arc::clone(&chat.card);
    let who = col()
        .grow(1.0)
        .min_w(0.0)
        .items_start()
        .gap(8.0)
        .child(text(chat.character.name.as_str()).font(name).color(theme.text).wrap().w_full())
        .children(line(chat, theme))
        .child(edit.on_press(move |app: &mut App, tx: &mut Tx| app.read_about(&card, tx)));
    let head = row().w_full().items_end().gap(18.0).mb(16.0).children(portrait).child(who);
    let whole = col().key("card").w_full().pt(8.0).pr(AFTER).pb(32.0).pl(BEFORE).child(head);
    scrolls(whole.child(contents(app, chat, Place::Margin, 0.0)), theme)
}

/// The card at a glance, over everything.
pub fn over(app: &App, window: f32) -> Vec<El> {
    let (Some(Popup::Glance(message)), Some(chat)) = (&app.popup, &app.view.chat) else { return Vec::new() };
    if app.row(message).is_none() {
        return Vec::new();
    }
    /// How tall it gets, and how much of that isn't the text.
    const TALLEST: f32 = 460.0;
    const AROUND: f32 = 260.0;
    let theme = &app.look.theme;
    let kicker = TextStyle { tracking: 0.84, line_height: 10.5 * LEADING, ..mono(10.5) };
    let name = TextStyle { tracking: -0.78, line_height: 26.0, ..display(26.0, 800.0) };
    let who = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(text("CARD").font(kicker).color(theme.faint))
        .child(text(chat.character.name.as_str()).font(name).color(theme.text).wrap())
        .children(line(chat, theme));
    let top = row().w_full().items_end().gap(14.0).pt(14.0).px(14.0).pb(10.0);
    let top = top.children(portrait(app, chat, [64.0, 86.0], 14.0)).child(who);
    let room = (window * 0.64).min(TALLEST) - AROUND;

    let read = row()
        .h(32.0)
        .items_center()
        .px(15.0)
        .radius(16.0)
        .fill(theme.accent)
        .hover_brightness(1.08)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("Read the whole card")
        .on_press(|app: &mut App, tx: &mut Tx| app.read_card(None, tx))
        .child(text("Read the whole card").font(body(12.5, 650.0)).color(theme.accent_ink).nowrap());
    let card = Arc::clone(&chat.card);
    let edit = plain(Some(&icons::PENCIL), "Edit", theme).help("Edit this card").on_press(
        move |app: &mut App, tx: &mut Tx| {
            app.popup = None;
            app.read_about(&card, tx);
        },
    );
    let foot = row().w_full().gap(6.0).mt(12.0).pt(11.0).px(12.0).pb(12.0);
    let foot = foot.border_sides([1.0, 0.0, 0.0, 0.0], theme.line).child(read).child(edit);
    let shadow = Shadow { y: 30.0, blur: 70.0, spread: -10.0, color: oklcha(0.0, 0.0, 0.0, 0.85), ..Shadow::default() };
    let whole = col()
        .key("glance")
        .w(400.0)
        .radius(22.0)
        .fill(theme.island)
        .border(1.0, theme.line_strong)
        .box_shadow(shadow)
        .role("dialog")
        .label(card_of(chat))
        .child(top)
        .child(contents(app, chat, Place::Glance, room.max(60.0)).px(14.0))
        .child(foot);
    beneath(app).into_iter().chain([beside(whole, face_of(message), Side::Bottom, Align::Start, 4.0)]).collect()
}

/// What it is called: whose card it is.
pub fn card_of(chat: &Transcript) -> String {
    format!("{}'s card", chat.character.name)
}

/// Their portrait, once it is there. Until then there is room for it.
fn portrait(app: &App, chat: &Transcript, size: [f32; 2], corner: f32) -> Option<El> {
    let place = el().w(size[0]).h(size[1]).radius(corner);
    let person = app.person(&chat.card).filter(|person| person.who.portrait.is_some())?;
    Some(match app.picture(person, cut(size)) {
        Some(portrait) => place.pixels_fit(&portrait, SurfaceFit::Fill),
        None => place.fill(app.look.theme.raised),
    })
}

/// Their face is near the top of most portraits.
pub fn cut(size: [f32; 2]) -> Cut {
    Cut::of(size, 15.0)
}

/// Every size one is seen at here.
#[cfg(any(debug_assertions, test))]
pub const SIZES: [[f32; 2]; 2] = [[110.0, 150.0], [64.0, 86.0]];

/// One line about them.
fn line(chat: &Transcript, theme: &Theme) -> Option<El> {
    let font = TextStyle { line_height: 18.9, ..body(13.5, 400.0) };
    let slanted = vec![Span::new(0, chat.intro.len()).italic()];
    (!chat.intro.is_empty()).then(|| rich(&*chat.intro, slanted).font(font).color(theme.soft).wrap().w_full())
}

/// The way to find something, the sections, and the one that is open.
fn contents(app: &App, chat: &Arc<Transcript>, place: Place, room: f32) -> El {
    let theme = &app.look.theme;
    let (sections, open) = opened(app, chat);
    let found = app.reader.found.as_ref().map(|(_, hits)| hits);
    let whole = col().w_full().gap(if place == Place::Glance { 10.0 } else { 16.0 });
    let whole = whole.child(find(app, found, place));
    // With one there is nothing to choose from.
    let index = (sections.len() > 1).then(|| index(sections, open, found, place, theme));
    let whole = whole.children(index);
    let text = reads(app, chat, open, found, place);
    whole.child(match place {
        // Another section begins at its top.
        Place::Glance => {
            let key = format!("glance at {}", sections.get(open).map_or("", |section| &section.id));
            scrolls(col().key(key).w_full().min_h(90.0_f32.min(room)).max_h(room).child(text), theme)
        }
        Place::Margin => text,
    })
}

fn find(app: &App, found: Option<&Hits>, place: Place) -> El {
    let theme = &app.look.theme;
    let field = text_input(&app.reader.words, TextStyle { line_height: 19.5, ..body(13.0, 400.0) })
        .key(place.keys()[0])
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .placeholder("Find in card", theme.faint)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .label_static("Find in card")
        .on_edit(|app: &mut App| &mut app.reader.words)
        .on_input_change(|app: &mut App, _: &mut Tx| app.find_in_card())
        // The first Escape only goes back to all of it.
        .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let clears = event.key == Key::Escape && !app.reader.words.text.is_empty();
            if clears {
                app.look_for_in_card("");
            }
            clears
        });
    let count = found.map(|hits| {
        let count = hits.count();
        let words = match count {
            0 => "no matches".to_owned(),
            1 => "1 hit".to_owned(),
            count => format!("{} hits", grouped(count as u64)),
        };
        text(words).font(mono(11.0)).color(if count == 0 { theme.faint } else { theme.accent }).nowrap()
    });
    row()
        .w_full()
        .h(36.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .radius(12.0)
        .fill(theme.raised)
        .border(1.0, theme.line)
        .focus_within_ring(1.0, -1.0, theme.accent_line)
        .child(icon(&icons::SEARCH, 14.0, theme.faint))
        .child(field)
        .children(count)
}

/// The sections, each with how often the words are in it. One without them is still there: it might
/// be what somebody wants after all.
fn index(sections: &[Section], open: usize, found: Option<&Hits>, place: Place, theme: &Theme) -> El {
    let each = sections.iter().enumerate().map(|(n, section)| {
        let here = n == open;
        let count = found.map_or(0, |hits| hits.places[n].len());
        let quiet = found.is_some_and(|hits| count == 0 && !hits.labels[n]);
        let ink = if here { theme.accent } else { theme.muted };
        let (size, pad) = if place == Place::Glance { (12.0, 10.0) } else { (13.0, 12.0) };
        let id = section.id.clone();
        let chip = row()
            .key(format!("section {}", section.id))
            .h(26.0)
            .items_center()
            .gap(4.0)
            .px(pad)
            .radius(13.0)
            .border(1.0, if here { theme.accent_line } else { theme.line })
            .opacity(if quiet { 0.45 } else { 1.0 })
            .hover_group()
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .cursor(Cursor::Pointer)
            .role("tab")
            .a11y_selected(here)
            .label(section.label.clone())
            .on_press(move |app: &mut App, _: &mut Tx| app.open_section(&id))
            .child(text(section.label.as_str()).font(body(size, 400.0)).color(ink).group_color(if here {
                theme.accent
            } else {
                theme.text
            }))
            .children((count > 0).then(|| text(count.to_string()).font(mono(10.0)).color(theme.accent).nowrap()));
        if here { chip.fill(theme.accent_soft) } else { chip.hover_fill(theme.hover) }
    });
    let all = row().gap(4.0).role("tablist").label_static("Card sections").children(each);
    match place {
        Place::Glance => {
            // In one row that goes on to the side, so that the text gets the room.
            let row = row().key(place.keys()[1]).w_full().h(26.0).scroll_x().scroll_x_wheel(true).child(all.pr(48.0));
            row.mask_fade_x(0.0, 0.15)
        }
        Place::Margin => all.key(place.keys()[1]).w_full().flex_wrap(),
    }
}

/// What the open section says.
fn reads(app: &App, chat: &Arc<Transcript>, open: usize, found: Option<&Hits>, place: Place) -> El {
    let theme = &app.look.theme;
    let nothing = || hint("This card has nothing written here.", theme);
    let Some(section) = chat.reading.sections.get(open).filter(|section| !section.text.trim().is_empty()) else {
        return nothing();
    };
    let (size, leading, width) = match place {
        Place::Glance => (13.5, 1.65, 370.0),
        Place::Margin => (14.5, 1.75, app.margin.width(app.window.get()) - BEFORE - AFTER),
    };
    let Some(hits) = found else {
        let same = (Arc::as_ptr(&chat.reading) as usize, open, app.look.revision, width.to_bits());
        return memo("text", same, || {
            let texts = Cell::new(0);
            let blocks = &chat.reading.blocks[open];
            let drawn = Setting::card(theme, size, leading, &texts).draw(blocks, After::Else(0.0), true, width);
            col().w_full().selection_group(true).children(drawn)
        });
    };
    // As it was typed: a mark's place is only known in that.
    let places = &hits.places[open];
    let font = TextStyle { line_height: size * leading, ..body(size, 400.0) };
    let ink = places.iter().map(|place| Span::new(place.start, place.end).color(theme.text)).collect();
    let mark = |place: &std::ops::Range<usize>| {
        (place.clone(), SpanBox::new().bg(theme.accent_soft).pad(2.0).corners([3.0; 4]))
    };
    let words = rich(section.text.as_str(), ink).span_boxes(places.iter().map(mark).collect::<Vec<_>>());
    let words = words.font(font).color(theme.soft).wrap().wrap_anywhere();
    col().key("found").w_full().child(selectable(words, theme).w_full())
}
