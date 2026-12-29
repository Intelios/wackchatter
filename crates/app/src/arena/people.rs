//! Picking a character: the button that says who it is, and the list under it.

use std::sync::Arc;

use rune::{Align, Anim, Cursor, El, Side, TextEdit, Tx, col, el, row, text};
use wackchatter_engine::Person;

use super::{face_of, one_line};
use crate::app::App;
use crate::controls::{QUICK, scrolls};
use crate::icons::{self, icon};
use crate::popup::{self, Popup};
use crate::theme::body;

/// How many are listed. Whoever isn't among them is found by name.
const MOST: usize = 80;
const FIELD: &str = "find a character to compare on";

fn key(stage: Option<usize>) -> String {
    match stage {
        Some(stage) => format!("character of stage {stage}"),
        None => "character to compare on".into(),
    }
}

impl App {
    fn turn_people(&mut self, stage: Option<usize>, tx: &mut Tx) {
        let popup = Popup::ArenaCard(stage);
        if self.popup.as_ref() == Some(&popup) {
            self.popup = None;
            return;
        }
        self.arena.seek = TextEdit::default();
        self.popup = Some(popup);
        tx.focus_when_shown(FIELD, false);
    }

    fn take_person(&mut self, stage: Option<usize>, card: &Arc<str>) {
        self.popup = None;
        match stage {
            None => self.arena.room.compare_on(card),
            Some(stage) => self.arena.cups.set_stage(stage, card),
        }
    }

    /// Whoever answers to what is typed.
    fn sought_people(&self) -> Vec<&Arc<Person>> {
        let wanted = self.arena.seek.text.trim().to_lowercase();
        let fits = |person: &&Arc<Person>| person.who.name.to_lowercase().contains(&wanted);
        self.view.people.iter().filter(fits).take(MOST).collect()
    }
}

/// The button with who it is.
pub fn picks(app: &App, stage: Option<usize>, card: Option<&str>) -> El {
    let theme = &app.look.theme;
    let open = app.popup == Some(Popup::ArenaCard(stage));
    let round = match card {
        Some(card) => face_of(app, card, 40.0),
        None => {
            let sign = icon(&icons::USERS, icons::SMALL, theme.faint);
            el().size(40.0, 40.0).center().radius(20.0).fill(theme.raised).child(sign)
        }
    };
    let name = card.map_or_else(|| "Pick a character".to_owned(), |card| app.card_name(card));
    row()
        .key(key(stage))
        .h(46.0)
        .items_center()
        .gap(10.0)
        .pl(3.0)
        .pr(12.0)
        .radius(23.0)
        .fill(if open { theme.hover } else { theme.raised })
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .role("combobox")
        .label_static("Character")
        .a11y_value(name.clone())
        .expanded(open)
        .on_press(move |app: &mut App, tx: &mut Tx| app.turn_people(stage, tx))
        .child(round)
        .child(text(name).font(body(13.5, 600.0)).color(theme.text).truncate().max_w(200.0))
        .child(icon(&icons::CHEVRON_DOWN, icons::TINY, theme.muted))
}

/// The list, and what lies under it for the press beside it.
pub fn over(app: &App) -> Vec<El> {
    let Some(Popup::ArenaCard(stage)) = app.popup.clone().filter(|_| app.is_in_arena()) else { return Vec::new() };
    let theme = &app.look.theme;
    let found = app.sought_people();
    let first = found.first().map(|person| Arc::clone(&person.card));
    let picked = match stage {
        None => app.arena.room.card(),
        Some(stage) => app.arena.cups.stage(stage),
    };
    let field = one_line(&app.arena.seek, FIELD, 13.0, 36.0, theme)
        .w_full()
        .placeholder("Find a character", theme.faint)
        .label_static("Find a character")
        .on_edit(|app: &mut App| &mut app.arena.seek)
        .on_submit(move |app: &mut App, _: &mut Tx| {
            if let Some(first) = &first {
                app.take_person(stage, first);
            }
        });
    let rows = found.iter().map(|person| {
        let card = Arc::clone(&person.card);
        let here = picked == Some(&card);
        let name = text(person.who.name.as_str()).font(body(13.0, 400.0));
        let one = row()
            .key(format!("compare on {card}"))
            .w_full()
            .items_center()
            .gap(10.0)
            .px(8.0)
            .py(5.0)
            .radius(10.0)
            .hover_fill(theme.hover)
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .cursor(Cursor::Pointer)
            .role("option")
            .checked(here)
            .label(person.who.name.clone())
            .on_press({
                let card = Arc::clone(&card);
                move |app: &mut App, _: &mut Tx| app.take_person(stage, &card)
            })
            .child(face_of(app, &card, 28.0))
            .child(name.color(if here { theme.text } else { theme.soft }).truncate().shrink().min_w(0.0));
        if here { one.fill(theme.hover) } else { one }
    });
    let rows: Vec<El> = rows.collect();
    let none = rows
        .is_empty()
        .then(|| text("No character by that name.").font(body(12.5, 400.0)).color(theme.faint).px(8.0).py(6.0));
    let list = col().key("characters").w_full().max_h(320.0).gap(1.0).children(rows).children(none);
    let sheet = popup::sheet(theme, 300.0, 10.0)
        .radius(18.0)
        .gap(8.0)
        .role("dialog")
        .label_static("Pick a character")
        // What is found is there at once: it changes with every letter.
        .child(field)
        .child(scrolls(list, theme).instant_changes());
    let sheet = popup::beside(sheet, key(stage), Side::Bottom, Align::Start, 6.0);
    popup::beneath(app).into_iter().chain([sheet]).collect()
}
