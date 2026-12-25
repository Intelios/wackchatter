//! Welcome: nobody is here yet, and these are the ways to change that.

use std::borrow::Cow;
use std::f32::consts::PI;

use rune::{Color, Cursor, Cx, El, FileDialogOptions, Icon, TextStyle, Tx, col, el, oklcha, row, text};
use wackchatter_engine::models::{Running, Server};
use wackchatter_engine::{Choose, Command, Older};

use super::foot::{LIME, pill, version};
use super::ground;
use super::lineup::{ABOVE, GAP};
use crate::app::App;
use crate::controls::QUICK;
use crate::icons::{self, icon};
use crate::island::{Notice, count};
use crate::theme::{Tint, body, display};

const ROUND: f32 = 22.0;
/// How much more room the way with the most behind it has.
const FIRST: f32 = 1.32;
/// From how much room on the ways stand side by side, and what is said about them beside the title.
const WIDE: f32 = 860.0;
const ROOMY: f32 = 1080.0;
/// A window less tall than this has only what somebody has to press.
const LOW: f32 = 700.0;
/// So does one of the ways.
const SHORT: f32 = 300.0;

/// Somebody who isn't there, a dotted line around where they would be. Only their hair says who.
macro_rules! somebody {
    ($name:literal, $hair:literal) => {{
        static SOMEBODY: Icon = Icon {
            name: concat!("wc-somebody-", $name),
            view: 620.0,
            body: concat!(
                r#"<g transform="translate(310 240)" fill="none" stroke="currentColor" stroke-width="5" "#,
                r#"stroke-dasharray="3 14" stroke-linecap="round">"#,
                r#"<path d="M-86,-34 C-90,-128 90,-128 86,-34 C84,30 56,96 0,116 C-56,96 -84,30 -86,-34Z"/>"#,
                r#"<path d="M-52,128 C-120,168 -232,190 -268,318 L-290,380 M52,128 C120,168 232,190 268,318 L290,380 "#,
                r#"M-52,128 C-34,176 34,176 52,128 V104 M-52,128 V104"/><path d=""#,
                $hair,
                r#""/></g>"#,
            ),
        };
        &SOMEBODY
    }};
}

/// A way for somebody to get here.
struct Way {
    key: &'static str,
    tint: Tint,
    who: &'static Icon,
    title: &'static str,
    about: Cow<'static, str>,
    button: &'static str,
    goes: fn(&mut App, &mut Tx),
    /// It can't be gone yet.
    later: bool,
}

fn copy(older: &Older) -> Way {
    let found = match older.holds {
        Some((people, chats)) => {
            let found = format!("{} and {} found.", count(people, "character"), count(chats, "chat"));
            format!("{found} They’re copied, and version 3 stays as it is.")
        }
        None => "Your library is on this Mac. It’s copied, and version 3 stays as it is.".into(),
    };
    Way {
        key: "way of 3.x",
        tint: Tint { hue: 55.0, chroma: 1.0 },
        who: somebody!(
            "bun",
            "M-108,-20 C-130,-150 130,-150 110,-18 C118,60 96,120 74,140 M-108,-20 C-114,50 -100,112 -78,140 M-26,-150 a52,52 0 1 1 104,0"
        ),
        title: "Bring WackChatter 3\u{a0}along",
        about: found.into(),
        button: "Copy my library",
        goes: App::bring_older,
        later: false,
    }
}

fn tavern() -> Way {
    Way {
        key: "way of the tavern",
        tint: Tint { hue: 205.0, chroma: 1.0 },
        who: somebody!(
            "cap",
            "M-122,-86 C-134,-170 -60,-196 0,-196 C60,-196 134,-170 122,-86 C60,-112 -60,-112 -122,-86Z"
        ),
        title: "Come from SillyTavern",
        about: "Point at its folder. Your cards, presets and lorebooks come along.".into(),
        button: "Choose the folder",
        goes: App::come_from_tavern,
        later: false,
    }
}

fn cards() -> Way {
    Way {
        key: "way of cards",
        tint: Tint { hue: 145.0, chroma: 1.0 },
        who: somebody!(
            "curls",
            "M-96,-16 C-120,-60 -100,-150 -40,-150 C0,-190 60,-170 70,-140 C120,-130 130,-60 96,-16"
        ),
        title: "Drop in some cards",
        about: "Let go of them anywhere on this window, as many as you like.".into(),
        button: "Choose files",
        goes: App::pick_cards,
        later: false,
    }
}

fn make() -> Way {
    Way {
        key: "way of making",
        tint: Tint { hue: 285.0, chroma: 0.9 },
        who: somebody!(
            "long",
            "M-140,60 C-164,-176 164,-176 140,60 C136,130 110,176 62,190 M-140,60 C-136,130 -110,176 -62,190"
        ),
        title: "Make somebody up",
        about: "Talk it through with the Co‑Creator, and it writes the card.".into(),
        button: "Start talking",
        goes: |app, tx| {
            app.tell(Notice::new(&icons::SPARKLES, "The Co-Creator", "isn’t in this version yet"), tx.clock())
        },
        later: true,
    }
}

impl App {
    fn bring_older(&mut self, _: &mut Tx) {
        let Some(from) = self.view.beginning.as_ref().and_then(|beginning| beginning.from_3x.as_ref()) else { return };
        self.copy_library(from.root.clone(), self.view.safe.root.clone());
    }

    fn come_from_tavern(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Where is your SillyTavern?".into(), ..FileDialogOptions::default() };
        tx.open_folder(options, |app: &mut App, picked, tx| match picked {
            Ok(Some(folder)) => app.send(Command::ComeFromTavern(folder)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn pick_cards(&mut self, tx: &mut Tx) {
        let cards = ["png", "json"].map(str::to_owned);
        let filters = vec![("Character cards".into(), cards.into())];
        let options = FileDialogOptions { title: "Choose your cards".into(), filters, ..FileDialogOptions::default() };
        tx.open_files(options, |app: &mut App, picked, tx| match picked {
            Ok(Some(files)) => app.send(Command::TakeIn(files)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    /// Looks once for a server on this Mac that could make them speak.
    pub fn tend_welcome(&mut self) {
        let wanted = self.view.beginning.is_some() && self.is_mute();
        if wanted && !self.home.looked {
            self.send(Command::Models(Choose::LookAround));
        }
        self.home.looked = wanted;
    }

    /// Nobody has picked a model yet.
    fn is_mute(&self) -> bool {
        self.view.desk.model.is_none()
    }
}

fn shown(size: f32) -> TextStyle {
    TextStyle { line_height: size * 1.05, tracking: size * -0.02, ..display(size, 800.0) }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let (room, side) = ground(app);
    let from_3x = app.view.beginning.as_ref().and_then(|beginning| beginning.from_3x.as_ref());
    let mut ways: Vec<Way> = from_3x.map(copy).into_iter().chain([tavern(), cards(), make()]).collect();
    if room < WIDE {
        // It says that it can't be gone yet, which needs no room of its own in a narrow window.
        ways.retain(|way| !way.later);
    }

    let low = cx.window_height() < LOW;
    let title = if low || room < WIDE { 40.0 } else { 60.0 };
    let title = text("Nobody here yet").font(shown(title)).color(theme.text).nowrap();
    let about = "Bring the characters you have, or start with a new one. You can do the others later, in any order.";
    let about = text(about).font(TextStyle { line_height: 24.0, ..body(16.0, 400.0) }).color(theme.soft).wrap();
    let head = if low {
        col().w(room).child(title)
    } else if room < ROOMY {
        col().w(room).gap(8.0).child(title).child(about)
    } else {
        row().w(room).items_end().justify_between().child(title).child(about.w(440.0).pb(6.0))
    };

    // Everything has its place in the window, so what is left is how tall they are.
    let taken = if low {
        300.0
    } else if room < ROOMY {
        490.0
    } else {
        430.0
    };
    let tall = (cx.window_height() - taken).clamp(190.0, 640.0);
    let shares: f32 = ways.iter().enumerate().map(|(n, _)| share(n, ways.len())).sum();
    let each = (room - GAP * (ways.len() - 1) as f32) / shares;
    let many = ways.len();
    let ways = ways.into_iter().enumerate().map(|(n, one)| {
        let wide = each * share(n, many);
        way(app, one, [wide, tall], n == 0)
    });
    let ways = row().key("ways").w(room).h(tall).mt(if low { 14.0 } else { 38.0 }).gap(GAP).children(ways);
    let voice = voice(app, room).map(|voice| voice.mt(if low { 14.0 } else { 28.0 }));
    let foot = row().pin(Some(side), None, None, Some(if low { 8.0 } else { 22.0 })).h(44.0).child(version(app));
    let top = if low { ABOVE - 16.0 } else { ABOVE + 12.0 };
    col().w_full().h_full().pl(side).pt(top).child(head).child(ways).children(voice).child(foot)
}

fn share(at: usize, of: usize) -> f32 {
    if at == 0 && of > 2 { FIRST } else { 1.0 }
}

/// Beside somebody who is alone in the line, for as long as there is nearly nobody.
pub fn beside(app: &App, many: usize, wide: f32) -> Vec<El> {
    let ways = [cards(), tavern(), make()].into_iter().take(many);
    ways.map(|one| el().h_full().w(wide + GAP).pl(GAP).child(way(app, one, [wide, 0.0], false))).collect()
}

fn way(app: &App, way: Way, [wide, tall]: [f32; 2], first: bool) -> El {
    let theme = &app.look.theme;
    let Way { key, tint, who, title, about, button, goes, later } = way;
    let light = tint.at(0.77, 0.15, 1.0);
    let who = icon(who, 310.0, light).mask_linear(PI, [(0.42, 1.0), (0.72, 0.0)]).opacity(0.5);
    let who = row().pin(Some(0.0), Some(26.0), Some(0.0), None).justify_center().child(who).inert();

    // `beside` has as much of it as there is in the line, which is always enough.
    let roomy = tall == 0.0 || tall >= SHORT;
    let who = roomy.then_some(who);
    let size = if first && roomy && wide > 260.0 { 34.0 } else { 26.0 };
    let title = text(title).font(shown(size)).color(theme.text).wrap();
    let about = text(about.into_owned()).font(TextStyle { line_height: 21.75, ..body(15.0, 400.0) });
    let press = if first {
        row()
            .h(46.0)
            .items_center()
            .px(20.0)
            .radius(23.0)
            .fill(light)
            .hover_brightness(1.1)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static(button)
            .child(text(button).font(body(15.0, 600.0)).color(tint.at(0.2, 0.06, 1.0)).nowrap())
    } else {
        pill(None, button, theme, 46.0).px(20.0)
    };
    let press = press.key(button).on_press(goes);
    let press = if later { press.opacity(0.5).cursor(Cursor::Default).help("Not in this version yet") } else { press };
    let words = col()
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .px(24.0)
        .py(24.0)
        .gap(10.0)
        .child(title)
        .children(roomy.then(|| about.color(theme.soft).wrap().mb(8.0)))
        .child(row().child(press));
    let edge = |width: f32, color: Color| {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(ROUND).border(width, color).inert()
    };
    let whole = el().key(key).w(wide);
    let whole = if tall > 0.0 { whole.h(tall) } else { whole.h_full() };
    whole
        .radius(ROUND)
        .clip_rounded(ROUND)
        .linear_gradient(PI, [(0.0, tint.at(0.3, 0.06, 0.62)), (1.0, tint.at(0.13, 0.02, 0.92))])
        .hover_group()
        .children(who)
        .child(words)
        .child(edge(1.0, oklcha(1.0, 0.0, 0.0, 0.1)))
        .child(edge(2.0, light).group_opacity(0.0, 1.0).group_motion(QUICK, QUICK))
}

/// Where the voice of whoever comes is from.
fn voice(app: &App, room: f32) -> Option<El> {
    if !app.is_mute() {
        return None;
    }
    let theme = &app.look.theme;
    let near = app.view.market.nearby.iter().find(|server| matches!(server.running, Running::Yes(1..)));
    let about = match near {
        Some(server) => format!("{} is running on this Mac.", server.name),
        None => "One you have a key for, or one that runs on this Mac.".into(),
    };
    let line = |words: &str, size: f32, weight: f32| text(words).font(body(size, weight)).wrap();
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(line("They need a model to speak", 15.5, 600.0).color(theme.text))
        .child(line(&about, 13.5, 400.0).color(theme.soft));
    let use_near = near.map(|server: &Server| {
        let near = server.clone();
        let label = format!("Use {}", server.name);
        pill(None, &label, theme, 40.0)
            .key("use what is near")
            .on_press(move |app: &mut App, tx: &mut Tx| app.speak_through(&near, tx))
    });
    let other = if near.is_some() { "Connect something else" } else { "Connect one" };
    let other = pill(None, other, theme, 40.0).key("connect");
    let other = other.on_press(|app: &mut App, tx: &mut Tx| app.add_connection(tx));
    let bar = row()
        .key("voice")
        .w(room)
        .min_h(68.0)
        .items_center()
        .gap(16.0)
        .pl(24.0)
        .pr(16.0)
        .py(14.0)
        .radius(ROUND)
        .fill(Color::srgb_u8(12, 9, 13).alpha(0.6))
        .border(1.0, oklcha(1.0, 0.0, 0.0, 0.1))
        .child(icon(&icons::PLUG, 22.0, crate::theme::solid(LIME)))
        .child(words)
        .children(use_near)
        .child(other);
    Some(bar)
}
