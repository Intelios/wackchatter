//! What is on screen when there is no chat to show. Plain for now: Home and Welcome are designed
//! later.

use rune::{Align, Cursor, El, Tx, col, el, text};
use wackchatter_engine::{Library, View};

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
        Library::Copying(done) => page.child(title("Copying your library", theme)).child(
            el().w(280.0)
                .h(6.0)
                .radius(3.0)
                .fill(theme.line)
                .child(el().h_full().w_frac(done.clamp(0.0, 1.0)).radius(3.0).fill(theme.accent)),
        ),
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

fn button(label: &'static str, theme: &Theme) -> El {
    el().h(38.0)
        .px(18.0)
        .center()
        .radius(19.0)
        .fill(theme.accent)
        .cursor(Cursor::Pointer)
        .child(text(label).font(body(13.5, 650.0)).color(theme.background))
}
