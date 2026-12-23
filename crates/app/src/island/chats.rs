//! The island opened: every chat, the last one used first. A stand-in until the characters come with
//! the rest of the shell.

use rune::{Anim, Cursor, Curve, Easing, Effect, El, ScrollSpec, TextStyle, Transition, Tx, col, memo, row, text};
use wackchatter_engine::{ChatLine, Command, Transcript};

use super::others::portrait;
use super::{over, stack};
use crate::app::App;
use crate::controls::plain;
use crate::dates::Dates;
use crate::faces::Size;
use crate::icons;
use crate::theme::{GLIDE, Theme, body};

pub fn view(app: &App, chat: &Transcript) -> El {
    let theme = &app.look.theme;
    let dates = app.dates.borrow();
    let still = app.still.get();
    let lines = app.view.chats.iter().map(|line| {
        let here = *chat.chat == *line.chat.id;
        let portrait = line.character.portrait.is_some();
        let seen = (line.chat.modified, line.state, portrait, here, still, app.look.revision, &*line.chat.title);
        memo(line.chat.id.as_str(), seen, || option(line, here, still, &dates, theme))
    });
    let title = TextStyle { tracking: 0.92, ..body(11.5, 600.0) };
    let card = chat.card.to_string();
    let new = plain(Some(&icons::PLUS), "New chat", theme).on_press(move |app: &mut App, _: &mut Tx| {
        app.popup = None;
        app.send(Command::NewChat(card.clone()));
    });
    let new = new.help(format!("Start over with {}", chat.character.name));
    let head = row().w_full().items_center().justify_between().pl(6.0).pr(4.0);
    let head = head.child(text("CHATS").font(title).color(theme.faint)).child(new);
    let list = col().key("list").w_full().max_h(420.0).gap(2.0).scroll(ScrollSpec { stick_bottom: false });
    let insertion = Effect { scale: 0.94, blur: 4.0, ..Effect::opacity(0.0) };
    let fades = |after: f32| rune::AnimExt::delay(Curve::tween(0.2, Easing::EASE), after);
    col()
        .w(440.0)
        .padding(14.0)
        .gap(10.0)
        .child(head)
        .child(list.children(lines))
        .on_escape(|app: &mut App, _: &mut Tx| app.popup = None)
        .transition(Transition { insertion, removal: insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.5, GLIDE), Curve::tween(0.5, GLIDE))
        .transition_opacity_motion(fades(0.07), fades(0.0))
}

fn option(line: &ChatLine, here: bool, still: bool, dates: &Dates, theme: &Theme) -> El {
    let ChatLine { chat, character, .. } = line;
    let used = dates.short(chat.modified);
    let id = chat.id.clone();
    let option = row()
        .w_full()
        .items_center()
        .gap(11.0)
        .px(10.0)
        .py(8.0)
        .radius(12.0)
        .hover_fill(over())
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label(format!("{} · {}", chat.title, character.name))
        .on_press(move |app: &mut App, tx: &mut Tx| app.open_chat(id.clone(), tx))
        .child(portrait(line, Size::SMALL, theme, still))
        .child(
            stack(
                text(chat.title.as_str())
                    .font(TextStyle { line_height: 16.9, ..body(13.5, 500.0) })
                    .color(theme.text)
                    .truncate(),
                text(character.name.as_str())
                    .font(TextStyle { line_height: 14.4, ..body(11.5, 400.0) })
                    .color(theme.muted)
                    .truncate(),
            )
            .grow(1.0),
        )
        .child(text(used.unwrap_or_default()).font(body(11.0, 400.0)).color(theme.faint).nowrap());
    if here { option.fill(over()) } else { option }
}
