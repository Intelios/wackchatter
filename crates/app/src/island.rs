//! The island, for now only the way from chat to chat. Everything else it does in 3.x comes with the
//! rest of the shell.

use rune::{Anim, Cursor, El, ScrollSpec, Shadow, Tx, col, el, memo, oklcha, row, text};
use wackchatter_engine::ChatLine;

use crate::app::App;
use crate::dates::Dates;
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::theme::{Theme, body, display};

const HEIGHT: f32 = 50.0;

/// Under the open list and over the rest: a press anywhere else closes it.
pub fn beneath(app: &App) -> Option<El> {
    let all = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden();
    app.picking.then(|| all.cursor(Cursor::Default).on_press(|app: &mut App, _: &mut Tx| app.picking = false))
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let anchor = col().pin(Some(0.0), Some(12.0), Some(0.0), None).items_center().gap(10.0);
    let Some(chat) = &app.view.chat else { return anchor };
    let who = &chat.character;
    let stack = col()
        .min_w(0.0)
        .child(line(&who.name, rune::TextStyle { line_height: 17.0, ..display(14.5, 650.0) }, theme.text))
        .child(line(&chat.title, rune::TextStyle { line_height: 13.5, ..body(11.5, 400.0) }, theme.muted));
    let button = row()
        .key("chats")
        .h(38.0)
        .max_w(280.0)
        .items_center()
        .gap(9.0)
        .pl(6.0)
        .pr(10.0)
        .radius(19.0)
        .hover_fill(over())
        .cursor(Cursor::Pointer)
        .label_static("Chats")
        .on_press(|app: &mut App, _: &mut Tx| app.picking = !app.picking)
        .child(face(theme, who.portrait.as_deref(), &who.name, false, Size::SMALL))
        .child(stack.shrink())
        .child(icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.muted));
    let island = surface(theme, HEIGHT / 2.0).h(HEIGHT).items_center().justify_center().px(6.0).child(button);
    let mut anchor = anchor.child(island);
    if app.picking {
        anchor = anchor.child(chats(app).key("list").on_escape(|app: &mut App, _: &mut Tx| app.picking = false));
    }
    anchor
}

/// Every chat, the last one used first.
fn chats(app: &App) -> El {
    let theme = &app.look.theme;
    let dates = app.dates.borrow();
    let open = app.view.chat.as_ref().map(|chat| &*chat.chat);
    let lines = app.view.chats.iter().map(|line| {
        let here = open == Some(line.chat.id.as_str());
        memo(line.chat.id.as_str(), (line.chat.modified, &*line.character.name, here, app.look.revision), || {
            option(line, here, &dates, theme)
        })
    });
    surface(theme, 28.0).w(440.0).child(
        col().w_full().max_h(520.0).padding(14.0).gap(2.0).scroll(ScrollSpec { stick_bottom: false }).children(lines),
    )
}

fn option(chat: &ChatLine, here: bool, dates: &Dates, theme: &Theme) -> El {
    let ChatLine { chat, character, .. } = chat;
    let name = &character.name;
    let count = if chat.messages == 1 { "1 message".into() } else { format!("{} messages", chat.messages) };
    let used = dates.short(chat.modified);
    let id = chat.id.clone();
    let mut option = row()
        .w_full()
        .items_center()
        .gap(11.0)
        .px(10.0)
        .py(8.0)
        .radius(12.0)
        .hover_fill(over())
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, tx: &mut Tx| app.open_chat(id.clone(), tx))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(line(&format!("{name} · {}", chat.title), body(13.5, 500.0), theme.text))
                .child(line(&count, body(11.5, 400.0), theme.muted)),
        )
        .child(text(used.unwrap_or_default()).font(body(11.0, 400.0)).color(theme.faint));
    if here {
        option = option.fill(over());
    }
    option
}

fn line(words: &str, font: rune::TextStyle, color: rune::Color) -> El {
    text(words).font(font).color(color).truncate()
}

fn surface(theme: &Theme, radius: f32) -> El {
    let shade = |y: f32, blur: f32, spread: f32, alpha: f32| Shadow {
        y,
        blur,
        spread,
        color: oklcha(0.0, 0.0, 0.0, alpha),
        ..Shadow::default()
    };
    el().radius(radius)
        .fill(theme.island)
        .border(1.0, theme.island_edge)
        .box_shadow(shade(10.0, 30.0, -10.0, 0.7))
        .box_shadow(shade(0.0, 0.0, 1.0, 0.5))
}

fn over() -> rune::Color {
    oklcha(1.0, 0.0, 0.0, 0.07)
}
