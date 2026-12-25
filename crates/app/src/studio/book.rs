//! The lorebook in the card, and the one of the library's that it names.

use rune::{El, Tx, col, row, text};
use wackchatter_engine::Command;
use wackchatter_story::card::work::{Edit, Section, Work};

use super::field::head;
use super::{bench, small};
use crate::app::App;
use crate::choice::{Choices, word};
use crate::icons::{self, icon};
use crate::theme::body;

/// How much of the window the text of an entry gets, as it does in the tool.
pub fn view(app: &App, work: &Work, window: f32) -> Vec<El> {
    let theme = &app.look.theme;
    let linked = work.link().filter(|name| !name.is_empty()).map(str::to_owned);
    let books: Vec<String> = app.view.books.books.iter().map(|(name, _)| name.to_string()).collect();
    let missing = linked.as_ref().filter(|name| !books.contains(name));
    let shown = match (&linked, missing) {
        (None, _) => "None".to_owned(),
        (Some(name), None) => name.clone(),
        (Some(name), Some(_)) => format!("{name} (missing)"),
    };
    let choose = word("linked lorebook", "Linked lorebook", shown, 13.5, app, move |app| {
        let linked = app.studio.work.as_ref().and_then(|work| work.link()).filter(|name| !name.is_empty());
        let linked = linked.map(str::to_owned);
        let mut names: Vec<Option<String>> = vec![None];
        let books = app.view.books.books.iter().map(|(name, _)| name.to_string());
        let books: Vec<String> = books.collect();
        names.extend(linked.iter().filter(|name| !books.contains(name)).cloned().map(Some));
        names.extend(books.iter().cloned().map(Some));
        let at = names.iter().position(|name| *name == linked);
        let words = names.iter().map(|name| match name {
            None => "None".to_owned(),
            Some(name) if books.contains(name) => name.clone(),
            Some(name) => format!("{name} (missing)"),
        });
        let words: Vec<String> = words.collect();
        Choices::new(words, at, move |app, n, _| app.recraft(Edit::Link(names[n].clone())))
    });
    let link = row()
        .key("linked")
        .w_full()
        .items_center()
        .gap(10.0)
        .py(8.0)
        .pr(10.0)
        .pl(14.0)
        .radius(12.0)
        .fill(theme.raised)
        .child(icon(&icons::BOOK, icons::SMALL, theme.accent))
        .child(text("Linked lorebook").font(body(13.5, 400.0)).color(theme.soft).nowrap().grow(1.0))
        .child(choose);
    let many = work.book().len();
    let title = format!("{many} {} in the card", if many == 1 { "entry" } else { "entries" });
    let add = small(Some(&icons::PLUS), "Entry", false, theme)
        .key("add an entry")
        .on_press(|app: &mut App, _: &mut Tx| app.add_card_entry());
    let top = row().w_full().items_center().gap(12.0).child(head(&title, None, theme).grow(1.0)).child(add);
    let refused = app.view.books.refused.as_ref().map(|why| {
        let retry =
            small(None, "Retry save", false, theme).on_press(|app: &mut App, _: &mut Tx| app.send(Command::Save));
        let why = text(&**why).font(body(12.5, 400.0)).color(theme.danger).wrap().grow(1.0).min_w(0.0);
        row().w_full().items_center().gap(10.0).child(why).child(retry)
    });
    let entries = crate::lorebooks::in_studio(app, bench::page(Section::Lorebook), window);
    vec![col().w_full().min_w(0.0).gap(14.0).child(link).children(refused).child(top).child(entries)]
}
