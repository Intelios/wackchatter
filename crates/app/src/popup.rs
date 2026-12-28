//! What opens over the page. There is one at a time, and Escape or a press beside it closes it.

use std::sync::Arc;

use rune::{
    Align, Anim, Cursor, Curve, Effect, El, HelpLook, Icon, Shadow, Side, Transition, Tx, Vec2, col, el, oklcha, row,
    text,
};

use wackchatter_library::Job;

use crate::app::App;
use crate::controls::off;
use crate::icons::{self, icon};
use crate::theme::{GLIDE, Theme, body};

/// Which one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Popup {
    /// The island itself, opened on something.
    Island(Pane),
    /// What else can be done with a message.
    More(Arc<str>),
    /// The buttons beside what is written, where there is no room for them.
    Acts,
    /// Quick commands, to pick one and to change them.
    Commands,
    EditCommands,
    /// What goes with every reply of the chat.
    Guides,
    /// The ways to make a persona.
    NewPersona,
    /// The card of whoever wrote this message, at a glance.
    Glance(Arc<str>),
    /// What a card's creator says about its greetings, at this one.
    Notes(Arc<str>),
    /// What can be done with a folder of characters.
    Folder(Arc<str>),
    /// Which card to work on with the Co-Creator.
    WhichCard,
    /// Which preset to.
    WhichPreset,
    /// Who a preset is tried with next.
    NewTest,
    /// Quick commands for the Co-Creators, to pick one and to change them.
    CreatorCommands,
    EditCreatorCommands,
    /// What a Co-Creator learns from.
    Learn,
    /// How it works, in this session and in all of them.
    Setup,
    /// What the Co-Creators are told about how to work.
    Instructions,
    /// How something should get onto a card that has none of it.
    Blank(&'static str),
    /// Whether to save a card before it is opened in the Studio, or from there in the Co-Creator.
    SaveFirst,
    /// Which character the Arena compares models on: beside each other, or in a stage of a new tournament.
    ArenaCard(Option<usize>),
}

/// What the island opens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// Who the chat is with, and their other chats.
    Cast,
    /// Who you are.
    Persona,
    /// The model that does something.
    Model(Job),
    /// Anything, by its name.
    Search,
    /// What happened in the chat so far.
    Recap,
    /// Sessions with a Co-Creator.
    Sessions,
    /// How much of the Co-Creator's model the one that is open takes.
    Room,
    /// What was changed about the card in the Studio.
    Changes,
    /// The models the Arena draws from.
    Pool,
    /// Any model, to put it there.
    Entrant,
}

/// How it comes in. It is simply gone when it closes.
pub const OPEN: Anim = Anim::new(Curve::tween(0.26, GLIDE));

/// Lies under what is open and over everything else, for the press beside it.
pub fn beneath(app: &App) -> Option<El> {
    let all = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().cursor(Cursor::Default);
    app.popup.is_some().then(|| all.on_press(|app: &mut App, _: &mut Tx| app.popup = None))
}

/// Puts something beside the button that opened it.
pub fn beside(open: El, button: impl Into<String>, side: Side, align: Align, gap: f32) -> El {
    let button = button.into();
    let open = open.anchored_fit(button.clone(), side, align, gap).focus_return(button);
    comes(open, side).on_escape(|app: &mut App, _: &mut Tx| app.popup = None)
}

/// Has what hangs on this side of a button come out of it.
pub fn comes(open: El, side: Side) -> El {
    let from = if side == Side::Top { 4.0 } else { -4.0 };
    let insertion = Effect { offset: Vec2::new(0.0, from), scale: 0.98, ..Effect::opacity(0.0) };
    open.transition(Transition { insertion, ..Transition::none() }).transition_motion(OPEN, Anim::INSTANT)
}

/// The shadow under everything that floats, but for the island.
pub fn shadow() -> Shadow {
    Shadow { y: 18.0, blur: 50.0, spread: -12.0, color: oklcha(0.0, 0.0, 0.0, 0.6), ..Shadow::default() }
}

/// The shadow under what opens as the island does.
fn deep() -> Shadow {
    Shadow { y: 24.0, blur: 60.0, spread: -10.0, color: oklcha(0.0, 0.0, 0.0, 0.8), ..Shadow::default() }
}

/// What says more about something under the pointer.
pub fn help(theme: &Theme) -> HelpLook {
    HelpLook::system(true)
        .fill(theme.island)
        .ink(theme.soft)
        .ring(1.0, theme.line)
        .radius(8.0)
        .padding(9.0, 4.0)
        .font(body(12.0, 400.0))
        .max_width(Some(320.0))
        .gap(10.0)
        .delay(0.3)
}

/// Something with a page of its own, made as the island is.
pub fn sheet(theme: &Theme, width: f32, room: f32) -> El {
    col().w(width).padding(room).radius(20.0).fill(theme.island).border(1.0, theme.line_strong).box_shadow(deep())
}

/// Things to do, one under another.
pub fn menu(theme: &Theme, choices: impl IntoIterator<Item = El>) -> El {
    col()
        .w(220.0)
        .padding(5.0)
        .radius(16.0)
        .fill(theme.solid)
        .border(1.0, theme.line_strong)
        .box_shadow(shadow())
        .children(choices)
}

/// One that can't be done now, with why.
pub fn no_choice(sign: &'static Icon, label: &'static str, why: &str, theme: &Theme) -> El {
    off(choice(sign, label, why.to_owned(), theme, |_, _| ()))
}

/// One of them, with what comes of it.
pub fn choice(
    sign: &'static Icon,
    label: &'static str,
    about: impl Into<String>,
    theme: &Theme,
    act: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let about: String = about.into();
    let about = text(about).font(rune::TextStyle { line_height: 14.85, ..body(11.0, 400.0) }).color(theme.faint);
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .padding(8.0)
        .radius(12.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .press_scale(0.98)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.popup = None;
            act(app, tx);
        })
        .child(icon(sign, icons::SMALL, theme.faint).group_color(theme.text))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(label).font(body(13.0, 400.0)).color(theme.text))
                .child(about.wrap()),
        )
}
