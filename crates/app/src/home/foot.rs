//! Under the line: the tools that need the whole page, which version this is, and the way to every
//! chat there is.

use rune::{Color, Cursor, El, Icon, Tx, col, el, oklcha, row, text};
use wackchatter_engine::Command;
use wackchatter_engine::cocreator::Kind;
use wackchatter_story::color::Rgb;

use crate::app::App;
use crate::controls::QUICK;
use crate::icons::{self, icon};
use crate::island::{Notice, count};
use crate::settings::Chapter;
use crate::theme::{Theme, body, display, solid};

/// The app's own colour, whoever is on screen.
pub const LIME: Rgb = [194.0, 238.0, 74.0];
/// From how much room on the tools say what they are, and there is a way to somebody new beside them.
const WORDS: f32 = 1010.0;
const SOMEBODY: f32 = 470.0;

/// What needs all of the page.
struct Tool {
    sign: &'static Icon,
    name: &'static str,
    about: &'static str,
    /// Where it leads, unless it isn't here yet.
    goes: Option<fn(&mut App, &mut Tx)>,
}

const MAKE: [Tool; 3] = [
    Tool {
        sign: &icons::SPARKLES,
        name: "Character Co-Creator",
        about: "Builds a card by talking it through",
        goes: Some(|app, tx| app.list_sessions(Some(Kind::Card), tx)),
    },
    Tool {
        sign: &icons::SLIDERS,
        name: "Preset Co-Creator",
        about: "Edits and tests a preset with you",
        goes: Some(|app, tx| app.list_sessions(Some(Kind::Preset), tx)),
    },
    Tool {
        sign: &icons::STUDIO,
        name: "Studio",
        about: "Writes a card by hand",
        goes: Some(|app, tx| app.come_to_studio(None, tx)),
    },
];
const TEST: [Tool; 2] = [
    Tool { sign: &icons::ARENA, name: "Arena", about: "Finds the model that writes them best", goes: None },
    Tool {
        sign: &icons::STATS,
        name: "Stats",
        about: "What you spend, in TokenTrail",
        goes: Some(|app, _| app.send(Command::Stats)),
    },
];

/// A pill over the page.
pub fn pill(sign: Option<&'static Icon>, label: &str, theme: &Theme, tall: f32) -> El {
    let words = text(label).font(body(14.0, 500.0)).color(theme.soft).group_color(theme.text).nowrap();
    ground(theme, tall)
        .gap(9.0)
        .pl(if sign.is_some() { 13.0 } else { 16.0 })
        .pr(16.0)
        .label(label)
        .children(sign.map(|sign| icon(sign, 17.0, theme.soft).group_color(theme.text)))
        .child(words)
}

fn ground(theme: &Theme, tall: f32) -> El {
    let dark = |alpha| Color::srgb_u8(12, 9, 13).alpha(alpha);
    row()
        .h(tall)
        .items_center()
        .radius(tall / 2.0)
        .fill(dark(0.55))
        .border(1.0, oklcha(1.0, 0.0, 0.0, 0.1))
        .hover_group()
        .hover_fill(dark(0.85))
        .hover_border(theme.character.at(0.77, 0.15, 0.5))
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
}

fn tool(of: &'static Tool, wordy: bool, theme: &Theme) -> El {
    const TALL: f32 = 40.0;
    let Tool { sign, name, about, goes } = of;
    let pill = if wordy {
        pill(Some(sign), name, theme, TALL)
    } else {
        let sign = icon(sign, 17.0, theme.soft).group_color(theme.text);
        ground(theme, TALL).w(TALL).justify_center().label_static(name).child(sign)
    };
    let pill = pill.key(*name);
    match goes {
        // Without its name, it has to say that too.
        Some(goes) if wordy => pill.help(*about).on_press(*goes),
        Some(goes) => pill.help(format!("{name}. {about}")).on_press(*goes),
        // They are all built, one after the other, and are where they are going to be until then.
        None => pill
            .opacity(0.5)
            .cursor(Cursor::Default)
            .help(format!("{name}. {about}. Not in this version yet."))
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.tell(Notice::new(sign, *name, "isn’t in this version yet"), tx.clock());
            }),
    }
}

pub fn tools(app: &App, room: f32) -> El {
    let theme = &app.look.theme;
    let wordy = room >= WORDS;
    let of = |tools: &'static [Tool]| tools.iter().map(move |one| tool(one, wordy, theme));
    let apart = el().w(1.0).h(22.0).mx(6.0).fill(oklcha(1.0, 0.0, 0.0, 0.16));
    let tools = row().items_center().gap(8.0).children(of(&MAKE)).child(apart).children(of(&TEST));
    row()
        .w(room)
        .h(40.0)
        .mt(22.0)
        .items_center()
        .justify_between()
        .child(tools)
        .children((room >= SOMEBODY).then(|| somebody(app)).flatten())
}

/// The way to somebody new, and back from them.
fn somebody(app: &App) -> Option<El> {
    let theme = &app.look.theme;
    let one = |label: &str| pill(Some(&icons::USERS), label, theme, 40.0).key("somebody");
    if app.home.met.is_some() {
        let back = app.home.line.get(1).filter(|guest| guest.last.is_some());
        let back = back.map_or_else(|| "Back".into(), |guest| format!("Back to {}", guest.who.name));
        return Some(one(&back).on_press(|app: &mut App, _: &mut Tx| app.put_in_front(None)));
    }
    let talked_to = app.view.chats.iter().map(|line| &*line.chat.character);
    let talked_to: std::collections::HashSet<&str> = talked_to.collect();
    let strangers = app.view.people.iter().any(|person| !talked_to.contains(&*person.card));
    // Without a chat, whoever is in front is somebody nobody has met.
    let met = !app.view.chats.is_empty();
    (strangers && met).then(|| one("Someone you haven’t met").on_press(|app: &mut App, _: &mut Tx| app.meet_somebody()))
}

/// What this is, and which one.
pub fn version(app: &App) -> El {
    let theme = &app.look.theme;
    let font = rune::TextStyle { tracking: -0.38, ..display(19.0, 800.0) };
    let name = row()
        .child(text("Wack").font(font).color(theme.text).nowrap())
        .child(text("Chatter").font(font).color(solid(LIME)).nowrap());
    let which = env!("CARGO_PKG_VERSION");
    row()
        .key("version")
        .h(44.0)
        .items_center()
        .gap(11.0)
        .cursor(Cursor::Pointer)
        .label(format!("WackChatter {which}. Read what is new"))
        .child(name)
        .child(text(which).font(body(14.0, 600.0)).color(theme.text).nowrap())
        .on_press(|app: &mut App, tx: &mut Tx| app.open_chapter(Chapter::Hood, tx))
}

/// The last row of the page.
pub fn view(app: &App, room: f32) -> El {
    let theme = &app.look.theme;
    let many = app.view.chats.len();
    let chats = (many > 0).then(|| {
        let label = if many == 1 { "Your one chat".into() } else { format!("All {}", count(many, "chat")) };
        row()
            .key("all chats")
            .h(44.0)
            .items_center()
            .gap(6.0)
            .hover_group()
            .cursor(Cursor::Pointer)
            .label(label.clone())
            .child(text(label).font(body(14.0, 500.0)).color(theme.soft).group_color(theme.text).nowrap())
            .child(icon(&icons::CHEVRON_RIGHT, 16.0, theme.soft).group_color(theme.text))
            .on_press(|app: &mut App, tx: &mut Tx| app.search_chats(tx))
    });
    let row = row().w(room).h(44.0).mt(28.0).items_center().justify_between();
    col().child(row.child(version(app)).child(chats.unwrap_or_else(el)))
}
