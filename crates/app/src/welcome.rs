//! What is on screen when there is no chat to show. Plain for now: Home and Welcome are designed
//! later.

use rune::{Align, Cursor, El, Tx, col, el, row, text};
use wackchatter_engine::{Care, Command, Library, View};

use crate::app::App;
use crate::theme::{Theme, body, display};

pub fn view(app: &App) -> El {
    let View { library, chats, problem, .. } = &app.view;
    let theme = &app.look.theme;
    let page = col().w_full().h_full().center().gap(14.0);
    let page = match library {
        // It opens in a blink, and words that come and go would only flicker.
        Library::Opening => page,
        Library::Missing { root, from_3x: Some(from) } => {
            let (from, to) = (from.clone(), root.clone());
            page.child(title("Welcome to WackChatter 4", theme))
                .child(words("Start with a copy of your 3.3 library. Your 3.3 library stays as it is.", theme))
                .child(button("Copy my library", theme).mt(10.0).on_press(move |app: &mut App, _: &mut Tx| {
                    app.copy_library(from.clone(), to.clone());
                }))
        }
        Library::Missing { from_3x: None, .. } => page
            .child(title("Welcome to WackChatter 4", theme))
            .child(words("There is no 3.3 library on this Mac to copy.", theme)),
        // It is moved, brought up to date or copied for the first time.
        Library::Copying(done) => page.child(title("Working on your library", theme)).child(
            el().w(280.0)
                .h(6.0)
                .radius(3.0)
                .fill(theme.line)
                .child(el().h_full().w_frac(done.clamp(0.0, 1.0)).radius(3.0).fill(theme.accent)),
        ),
        Library::Away(root) => {
            let (there, usual) = (root.clone(), root.display().to_string());
            let about = format!(
                "It should be at {usual}. If that is on another disk or in a folder that is synced, connect it and \
                 look again. Nothing was changed."
            );
            let again = button("Look again", theme).on_press(move |app: &mut App, _: &mut Tx| {
                app.send(Command::OpenLibrary(there.clone()));
            });
            let other = quiet("Use the default folder instead", theme)
                .on_press(|app: &mut App, _: &mut Tx| app.send(Command::Library(Care::GoHome)));
            page.child(title("Your library isn’t there", theme))
                .child(words(&about, theme))
                .child(row().mt(10.0).gap(10.0).child(again).child(other))
        }
        Library::Failed(why) => page.child(title("The library didn't open", theme)).child(words(why, theme)),
        Library::Open(_) if chats.is_empty() => page,
        Library::Open(_) => page.child(words("⌘K finds any character or chat.", theme)),
    };
    match problem {
        Some(problem) => page.child(words(problem, theme).color(theme.danger)),
        None => page,
    }
}

fn title(words: &'static str, theme: &Theme) -> El {
    text(words).font(display(26.0, 750.0)).color(theme.text)
}

fn words(words: &str, theme: &Theme) -> El {
    text(words).font(body(14.5, 400.0)).color(theme.muted).wrap().align(Align::Center).max_w(460.0)
}

fn quiet(label: &'static str, theme: &Theme) -> El {
    el().h(38.0)
        .px(18.0)
        .center()
        .radius(19.0)
        .border(1.0, theme.line_strong)
        .hover_fill(theme.hover)
        .cursor(Cursor::Pointer)
        .child(text(label).font(body(13.5, 500.0)).color(theme.soft))
}

fn button(label: &'static str, theme: &Theme) -> El {
    el().h(38.0)
        .px(18.0)
        .center()
        .radius(19.0)
        .fill(theme.accent)
        .cursor(Cursor::Pointer)
        .child(text(label).font(body(13.5, 650.0)).color(theme.background))
}
