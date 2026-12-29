//! Other chats that something goes on in, and sessions with a Co-Creator: a portrait each, with a ring that
//! goes out from it while a reply is written, and a dot once there is one to read.

use std::sync::Arc;

use rune::{Beat, Cursor, Easing, El, LoopSpec, Sequence, Tx, el, row, text};
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::SessionLine;
use wackchatter_engine::{ChatLine, Speaker, State};

use super::{apart, over};
use crate::app::App;
use crate::controls::QUICK;
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::theme::{SETTLE, Theme, body, tint};

pub const FACE: Size = Size { across: 26.0, letter: 12.5 };
/// More than these are only counted.
const SHOWN: usize = 6;

const PING: &[Beat] =
    &[Beat::new(0.0).opacity(1.0).scale(0.85), Beat::new(1.6).opacity(0.0).scale(1.25).easing(Easing::EASE_OUT)];

/// Somewhere else that something goes on.
enum Other<'a> {
    Chat(&'a ChatLine),
    Session(&'a SessionLine),
}

impl Other<'_> {
    fn state(&self) -> State {
        match self {
            Self::Chat(line) => line.state,
            Self::Session(line) => line.state,
        }
    }

    fn says(&self) -> String {
        let writes = self.state() == State::Writing;
        match self {
            Self::Chat(line) => {
                let what = if writes { "is writing" } else { "has something new" };
                format!("{} {what} · {}", line.character.name, line.chat.title)
            }
            Self::Session(line) => {
                let what = if writes { "is working on" } else { "is done for now with" };
                format!("The Co-Creator {what} {}", line.who.name)
            }
        }
    }
}

impl App {
    /// Every chat and session but the one on screen that a reply is written in, or that has one to read.
    pub fn busy_elsewhere(&self) -> impl Iterator<Item = &str> {
        let chat = self.view.chat.as_ref().map(|chat| &*chat.chat);
        let session = self.session().map(|session| &*session.id);
        let chats = self.view.chats.iter().map(|line| (&*line.chat.id, line.state));
        let chats = chats.filter(move |(id, _)| chat != Some(id));
        let sessions = self.view.sessions.iter().map(|line| (&*line.id, line.state));
        let sessions = sessions.filter(move |(id, _)| session != Some(id));
        chats.chain(sessions).filter(|(_, state)| *state != State::Quiet).map(|(id, _)| id)
    }
}

/// All of them, after a line that sets them apart. Pressing one goes there.
pub fn view(app: &App) -> Option<El> {
    let theme = &app.look.theme;
    let lists_sessions = app.is_creating() && app.session().is_none();
    let find = |id: &Arc<str>| {
        let chat = app.view.chats.iter().find(|line| *line.chat.id == **id);
        // Home says it of whoever stands in the line there, and the list of sessions of each of them.
        let chat = chat.filter(|line| !app.is_in_line(&line.chat.character)).map(Other::Chat);
        let session = app.view.sessions.iter().find(|line| line.id == *id && !lists_sessions);
        chat.or_else(|| session.map(Other::Session))
    };
    let others: Vec<Other<'_>> = app.island.others.iter().filter_map(find).collect();
    if others.is_empty() {
        return None;
    }
    let faces = others.iter().take(SHOWN).map(|other| {
        let what = other.says();
        let button = button().w(36.0).label(what.clone()).help(what);
        match other {
            Other::Chat(line) => {
                let id = line.chat.id.clone();
                let button = button.key(format!("other {id}")).child(portrait(line, FACE, theme, app.still.get()));
                button.on_press(move |app: &mut App, tx: &mut Tx| app.open_chat(id.clone(), tx))
            }
            Other::Session(line) => {
                let id = Arc::clone(&line.id);
                let face = match line.kind {
                    Kind::Card => face(theme, line.who.portrait.as_deref(), &line.who.name, false, FACE),
                    Kind::Preset => {
                        let round = el().size(FACE.across, FACE.across).radius(FACE.across / 2.0).center();
                        round.fill(theme.accent_soft).child(icon(&icons::SLIDERS, 14.0, theme.accent))
                    }
                };
                let face = goes_on(el().child(face), &line.who, line.state, FACE, theme, app.still.get());
                let button = button.key(format!("other {id}")).child(face);
                button.on_press(move |app: &mut App, tx: &mut Tx| app.open_session(&id, tx))
            }
        }
    });
    let more = others.len().saturating_sub(SHOWN);
    let more = (more > 0).then(|| {
        let count = text(format!("+{more}")).font(body(12.0, 600.0)).color(theme.muted);
        let count = button().key("more").px(8.0).label(format!("{more} more")).child(count);
        // They are wherever they are: the search has every chat there is.
        count.on_press(|app: &mut App, tx: &mut Tx| app.search(tx))
    });
    Some(row().items_center().gap(4.0).child(apart()).children(faces).children(more))
}

fn button() -> El {
    el().h(36.0).center().radius(18.0).hover_fill(over()).hover_motion(QUICK, QUICK).cursor(Cursor::Pointer)
}

/// Who a chat is with, and what goes on in it.
pub fn portrait(line: &ChatLine, size: Size, theme: &Theme, still: bool) -> El {
    let who = &line.character;
    let whole = el().child(face(theme, who.portrait.as_deref(), &who.name, false, size));
    goes_on(whole, who, line.state, size, theme, still)
}

fn goes_on(whole: El, who: &Speaker, state: State, size: Size, theme: &Theme, still: bool) -> El {
    match state {
        State::Quiet => whole,
        State::Writing => {
            let accent = tint(&who.colors.aura).at(0.77, 0.15, 1.0);
            whole.child(ring(size.across, 2.0, accent, PING, still))
        }
        State::Unread => {
            let dot = el().w(9.0).h(9.0).radius(4.5).fill(theme.soft);
            whole.child(
                el().pin(None, Some(-3.0), Some(-3.0), None)
                    .w(13.0)
                    .h(13.0)
                    .radius(6.5)
                    .center()
                    .fill(theme.island)
                    .child(dot),
            )
        }
    }
}

/// A ring that goes out from around something this wide, over and over.
pub fn ring(across: f32, width: f32, color: rune::Color, ping: &'static [Beat], still: bool) -> El {
    const OUT: f32 = 4.0;
    let ring = el()
        .pin(Some(-OUT), Some(-OUT), Some(-OUT), Some(-OUT))
        .radius(across / 2.0 + OUT)
        .border(width, color)
        .inert();
    if still { ring } else { ring.looping(LoopSpec::sequence(Sequence::new(ping).repeating())) }
}

/// The one around whoever writes in the chat on screen.
pub const WIDER: &[Beat] =
    &[Beat::new(0.0).opacity(0.9).scale(0.8), Beat::new(1.6).opacity(0.0).scale(1.35).easing(SETTLE)];
