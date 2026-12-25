//! One of them in the line: their portrait, their name up the side of it, and what they said last
//! once somebody points at them.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;

use rune::live::Binding;
use rune::{
    Align, AnimExt, Beat, Color, Cursor, Curve, Easing, El, LoopSpec, Pixels, PointerPress, PopupItem, PopupMenu,
    Sequence, SurfaceFit, TextStyle, Tx, col, el, oklcha, row, text,
};
use wackchatter_engine::{CROP, Command, Cut, Person, Speaker, State};

use super::Moves;
use super::lineup::{Fit, GAP, Guest};
use crate::app::App;
use crate::controls::QUICK;
use crate::icons::{self, icon};
use crate::island::{Notice, count};
use crate::settings::Chapter;
use crate::theme::{Tint, body, display, tint};

/// The button that goes on where it was left.
pub const GO: &str = "go on";
const ROUND: f32 = 22.0;
/// How dark those are nobody points at.
const SHADE: f32 = 0.2;
/// How large names are, up the side of a strip and on an open one.
const SIDEWAYS: f32 = 27.0;
const NAME: f32 = 32.0;
/// Pictures are cut to a multiple of this. Somebody who drags the window to another size would have
/// every one of them cut again and again otherwise.
const STEP: f32 = 32.0;
/// Before and after the words on an open strip.
const INSIDE: [f32; 2] = [22.0, 14.0];

/// What moves about a strip, on its way to where it is going.
pub struct Bound {
    wide: Binding<f32>,
    /// How much of what is said about them is seen, and how much of their name alone.
    open: Binding<f32>,
    shut: Binding<f32>,
    /// How much of the light somebody has who is pointed at.
    lit: Binding<f32>,
    /// How much of the picture has come, and how much of what is there without one is left.
    seen: Binding<f32>,
    bare: Binding<f32>,
}

impl Bound {
    pub fn of(moves: &Moves) -> Self {
        let fades = |after: f32| Curve::tween(0.22, Easing::EASE).delay(after);
        Self {
            wide: moves.wide.smooth_with(Curve::tween(0.38, Easing::cubic(0.22, 0.9, 0.28, 1.0))),
            open: moves.open.smooth_with(fades(0.05)),
            shut: moves.shut.smooth_with(fades(0.0)),
            lit: moves.lit.smooth_with(Curve::tween(0.18, Easing::EASE)),
            seen: moves.seen.smooth_with(Curve::tween(0.25, Easing::EASE)),
            bare: moves.bare.smooth_with(Curve::tween(0.25, Easing::EASE).delay(0.15)),
        }
    }
}

/// How a strip that isn't the one in front stands there.
pub struct Stands<'a> {
    pub picture: Option<&'a Pixels>,
    pub fit: Fit,
    pub tall: f32,
    /// There is room for them.
    pub seen: bool,
}

/// The colours of somebody in the line, whoever the app has its own from.
struct Colors {
    tint: Tint,
    /// Around whoever is pointed at, and what is written on it.
    light: Color,
    ink: Color,
    speech: Color,
}

impl Colors {
    fn of(who: &Speaker) -> Self {
        let tint = tint(&who.colors.aura);
        let [light, ink, speech] = [tint.at(0.77, 0.15, 1.0), tint.at(0.2, 0.06, 1.0), tint.at(0.85, 0.11, 1.0)];
        Self { tint, light, ink, speech }
    }
}

/// What words stand on, over a picture.
fn shade(alpha: f32) -> Color {
    Color::srgb_u8(6, 4, 8).alpha(alpha)
}

fn all() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

fn name(size: f32) -> TextStyle {
    TextStyle { line_height: size * 1.02, tracking: size * -0.02, ..display(size, 800.0) }
}

fn steps(size: [f32; 2]) -> [f32; 2] {
    size.map(|length| (length / STEP).ceil() * STEP)
}

/// The part of somebody's picture that fills a place of this size.
pub fn cut(person: &Person, size: [f32; 2]) -> Cut {
    Cut::of(steps(size), person.crop.unwrap_or(CROP))
}

/// Somebody's picture for a place of this size, or the last one there was of them until that is cut.
pub fn picture(app: &App, guest: &Guest, size: [f32; 2]) -> Option<Pixels> {
    let person = guest.person.as_ref()?;
    let mut pictures = app.home.pictures.borrow_mut();
    if let Some(new) = app.picture(person, cut(person, size)) {
        pictures.insert(Arc::clone(&guest.card), new);
    }
    pictures.get(&guest.card).cloned()
}

/// Fills a place of this size with somebody, from the top and out of the middle. What moves is only
/// how much of it can be seen.
fn portrait(
    guest: &Guest,
    picture: Option<&Pixels>,
    size: [f32; 2],
    colors: &Colors,
    [seen, bare]: [Binding<f32>; 2],
) -> [El; 2] {
    let [wide, tall] = steps(size);
    let room = col().pin_frac(Some(0.5), Some(0.0), None, None).ml(-wide / 2.0).w(wide).h(tall);
    // Whose picture isn't there yet has their colour, and whose card is gone a letter as well.
    let without =
        room.linear_gradient(PI, [(0.0, colors.tint.at(0.36, 0.08, 1.0)), (1.0, colors.tint.at(0.16, 0.03, 1.0))]);
    let without = match &guest.person {
        Some(_) => without,
        None => {
            let letter = guest.who.name.trim().chars().next().map(|first| first.to_uppercase().collect::<String>());
            let letter = text(letter.unwrap_or_default()).font(name(170.0)).color(colors.tint.at(0.62, 0.13, 0.5));
            without.items_center().pt(tall * 0.12).child(letter)
        }
    };
    let picture = picture.map(|picture| {
        el().pin_frac(Some(0.5), Some(0.0), None, None)
            .ml(-wide / 2.0)
            .w(wide)
            .h(tall)
            .pixels_fit(picture, SurfaceFit::Fill)
            .live_opacity(seen)
    });
    [without.live_opacity(bare).inert(), picture.unwrap_or_else(el).inert()]
}

/// Whoever is in front, with all there is to say about them.
pub fn lead(app: &App, guest: &Guest, picture: Option<&Pixels>, bound: Bound, [wide, tall]: [f32; 2]) -> El {
    let theme = &app.look.theme;
    let colors = Colors::of(&guest.who);
    let small = tall < 440.0;
    let met = guest.last.is_some();

    let size = match guest.who.name.chars().count() {
        _ if small => 34.0,
        ..=14 => 56.0,
        15..=26 => 46.0,
        _ => 36.0,
    };
    let size = if wide < 380.0 { f32::min(size, 40.0) } else { size };
    let title = text(guest.who.name.as_str()).font(name(size)).color(theme.text).wrap_anywhere().max_lines(3);
    let when = text(told(app, guest)).font(body(13.5, 500.0)).color(colors.speech).wrap().max_lines(2);
    let quote = said(guest, &colors, app, 18.0).map(|quote| quote.max_lines(if small { 2 } else { 6 }));

    let card = Arc::clone(&guest.card);
    let key = el().w(24.0).h(22.0).center().radius(6.0).border(1.0, colors.ink).opacity(0.65).child(icon(
        &icons::RETURN,
        13.0,
        colors.ink,
    ));
    let go = if met { "Continue" } else { "Start a chat" };
    let go = row()
        .key(GO)
        .h(46.0)
        .items_center()
        .gap(12.0)
        .pl(20.0)
        .pr(12.0)
        .radius(23.0)
        .fill(colors.light)
        .hover_brightness(1.1)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(format!("{go} with {}", guest.who.name))
        .child(text(go).font(body(15.0, 600.0)).color(colors.ink).nowrap())
        .child(key.a11y_hidden())
        .on_press(move |app: &mut App, tx: &mut Tx| app.visit_guest(&card, tx));
    let other = if met { "New chat" } else { "Someone else" };
    let other = super::foot::pill(None, other, theme, 46.0).key("other");
    // Nobody starts over with somebody whose card is gone, or meets another when this is the only one.
    let card = Arc::clone(&guest.card);
    let other = other
        .on_press(move |app: &mut App, tx: &mut Tx| if met { app.start_with(&card, tx) } else { app.meet_somebody() });
    let there = if met { guest.person.is_some() } else { app.home.met.is_some() };
    let other = there.then_some(other);

    let words = col()
        .pin(Some(28.0), None, Some(28.0), Some(if small { 20.0 } else { 28.0 }))
        .gap(if small { 9.0 } else { 14.0 })
        .child(when)
        .child(title.role("heading"))
        .children(quote)
        .child(row().items_center().gap(10.0).mt(6.0).child(go).children(other));
    let from = if small { 0.05 } else { 0.3 };
    let veil = all().linear_gradient(PI, [(from, shade(0.0)), (0.78, shade(0.93))]).inert();
    let whole = el().h_full().live_width(bound.wide).radius(ROUND).clip_rounded(ROUND);
    let whole = whole
        .children(portrait(guest, picture, [wide, tall], &colors, [bound.seen, bound.bare]))
        .child(veil)
        .child(edge());
    offers(whole.child(words).children(badge(guest, &colors, app)), guest).key("in front")
}

/// One of the others.
pub fn other(app: &App, guest: &Guest, bound: Bound, stands: &Stands<'_>) -> El {
    let theme = &app.look.theme;
    let colors = Colors::of(&guest.who);
    let Stands { picture, fit, tall, seen } = *stands;

    // Up the side of it: the name is laid out as if it lay there, and turned about where it begins.
    let long = (tall - 90.0).max(80.0);
    let font = name(SIDEWAYS);
    let sideways = text(guest.who.name.as_str())
        .font(font)
        .color(theme.text)
        .truncate()
        .w(long)
        .origin(0.0, 1.0)
        .rotate(-FRAC_PI_2);
    let sideways = el().pin_frac(Some(0.5), None, None, Some(0.0)).ml(font.line_height / 2.0).mb(51.0).child(sideways);
    let when = guest.last.as_ref().map(|last| app.dates.borrow().brief(last.at).unwrap_or_default());
    let when = when.unwrap_or_else(|| STRANGER.into());
    let small = |words: String, size: f32| text(words).font(TextStyle { line_height: size * 1.4, ..body(size, 400.0) });
    let when = small(when, 12.5).color(theme.soft).nowrap().align(Align::Center);
    let when = row().pin(Some(0.0), None, Some(0.0), Some(20.0)).justify_center().child(when);
    // One shade does for all of it: every layer over a picture costs the graphics chip its size.
    let from = 1.0 - tall.min(430.0) / tall;
    let full = from + (1.0 - from) * 0.74;
    let below = all().linear_gradient(PI, [(from, shade(SHADE)), (full, shade(SHADE + (1.0 - SHADE) * 0.86))]);
    let shut = all().live_opacity(bound.shut).child(below).child(sideways).child(when).inert().a11y_hidden();

    let lines = ((tall - 170.0) / (15.5 * 1.42)).clamp(0.0, 7.0) as usize;
    let quote = said(guest, &colors, app, 15.5).filter(|_| lines > 0).map(|quote| quote.max_lines(lines.max(1)));
    let title = text(guest.who.name.as_str()).font(name(NAME)).color(theme.text).wrap_anywhere().max_lines(3);
    let words = col()
        .pin(Some(0.0), None, None, Some(0.0))
        .w(fit.open)
        .pl(INSIDE[0])
        .pr(INSIDE[1])
        .pb(INSIDE[0])
        .gap(9.0)
        .child(title)
        .children(quote)
        .child(small(told(app, guest), 13.0).color(theme.soft).wrap().mt(5.0));
    let veil = all().linear_gradient(PI, [(0.38, shade(0.0)), (0.78, shade(0.92))]);
    let open = all().live_opacity(bound.open).child(veil).child(words).inert().a11y_hidden();

    let light = all().radius(ROUND).border(2.0, colors.light).live_opacity(bound.lit).inert();
    let card = Arc::clone(&guest.card);
    let (points, focuses) = (Arc::clone(&card), Arc::clone(&card));
    let about = guest.last.as_ref().map_or_else(|| STRANGER.to_owned(), |last| left(app, last.at));
    let about = match guest.state {
        State::Quiet => about,
        State::Writing => format!("{about}, is writing"),
        State::Unread => format!("{about}, has something new"),
    };
    let strip = el()
        .key(guest.key())
        .pin(Some(GAP), Some(0.0), Some(0.0), Some(0.0))
        .radius(ROUND)
        .clip_rounded(ROUND)
        .cursor(Cursor::Pointer)
        .label(format!("{}, {about}", guest.who.name))
        .focus_ring(2.0, 2.0, colors.light)
        .children(portrait(guest, picture, [fit.open, tall], &colors, [bound.seen, bound.bare]))
        .child(shut)
        .child(open)
        .child(edge())
        .child(light)
        .children(badge(guest, &colors, app))
        .on_focus_change(move |app: &mut App, on, _: &mut Tx| {
            let home = &mut app.home;
            if on {
                home.focused = Some(Arc::clone(&focuses));
            } else if home.focused.as_ref() == Some(&focuses) {
                home.focused = None;
            }
        })
        .on_press(move |app: &mut App, tx: &mut Tx| app.visit_guest(&card, tx));
    // The room before it is part of it: whoever goes along the line never points at nobody.
    let place = el().key(format!("place of {}", guest.card)).h_full().live_width(bound.wide);
    let place = place.child(offers(strip, guest)).on_hover_change(move |app: &mut App, on, _: &mut Tx| {
        let home = &mut app.home;
        if on {
            home.pointed = Some(Arc::clone(&points));
        } else if home.pointed.as_ref() == Some(&points) {
            home.pointed = None;
        }
    });
    if seen { place } else { place.inert().a11y_hidden() }
}

const STRANGER: &str = "Not met yet";

fn edge() -> El {
    all().radius(ROUND).border(1.0, oklcha(1.0, 0.0, 0.0, 0.1)).inert()
}

fn left(app: &App, at: i64) -> String {
    app.dates.borrow().words(at).unwrap_or_default()
}

/// When it was left and how much there is, and what it is called if somebody gave it a name.
fn told(app: &App, guest: &Guest) -> String {
    let Some(last) = &guest.last else { return STRANGER.into() };
    // A line never ends between a number and what there is so many of.
    let count = |many, of| count(many, of).replace(' ', "\u{a0}");
    let chats = (guest.chats > 1).then(|| count(guest.chats, "chat"));
    let when = left(app, last.at).replace(' ', "\u{a0}");
    let parts = [last.title.clone(), Some(when), Some(count(last.messages, "message")), chats];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// What they said last, or what somebody says about them.
fn said(guest: &Guest, colors: &Colors, app: &App, size: f32) -> Option<El> {
    let font = TextStyle { line_height: size * 1.42, ..body(size, 400.0) };
    let words = |words: String, color| text(words).font(font).color(color).wrap();
    if !guest.said.is_empty() {
        return Some(words(format!("“{}”", guest.said), colors.speech));
    }
    let intro = guest.person.as_ref().map(|person| &person.intro).filter(|intro| !intro.is_empty())?;
    Some(words(intro.to_string(), app.look.theme.soft))
}

/// What goes on in their chat, at the top.
fn badge(guest: &Guest, colors: &Colors, app: &App) -> Option<El> {
    let words = |words: &'static str, size: f32, color| text(words).font(body(size, 600.0)).color(color).nowrap();
    let badge = match guest.state {
        State::Quiet => return None,
        State::Writing => row()
            .h(24.0)
            .items_center()
            .gap(5.0)
            .px(8.0)
            .radius(12.0)
            .fill(shade(0.82))
            .child(dots(colors.speech, app.still.get()))
            .child(words("Writing", 12.0, colors.speech)),
        State::Unread => {
            row().h(26.0).items_center().px(10.0).radius(13.0).fill(colors.light).child(words("New", 12.5, colors.ink))
        }
    };
    Some(row().pin(Some(0.0), Some(14.0), Some(0.0), None).justify_center().child(badge).inert().a11y_hidden())
}

/// Three of them, one after the other.
fn dots(color: Color, still: bool) -> El {
    /// How bright one is on the way, `HOPS` seconds from one time to the next.
    const HOPS: f64 = 1.1;
    macro_rules! beats {
        ($($before:expr)?; $late:expr) => {
            &[
                $($before,)?
                Beat::new($late).opacity(0.35),
                Beat::new($late + 0.33).opacity(1.0).easing(Easing::EASE_IN_OUT),
                Beat::new($late + 0.66).opacity(0.35).easing(Easing::EASE_IN_OUT),
                Beat::new(HOPS).opacity(0.35),
            ]
        };
    }
    const REST: Beat = Beat::new(0.0).opacity(0.35);
    const BEATS: [&[Beat]; 3] = [beats!(; 0.0), beats!(REST; 0.14), beats!(REST; 0.28)];
    let dots = BEATS.map(|beats| {
        let dot = el().w(4.0).h(4.0).radius(2.0).fill(color);
        if still { dot } else { dot.looping(LoopSpec::sequence(Sequence::new(beats).repeating())) }
    });
    row().gap(2.0).children(dots)
}

const CONTINUE: &str = "continue";
const NEW: &str = "new";
const ABOUT: &str = "about";
const DELETE: &str = "delete";

/// What a right click offers.
fn offers(strip: El, guest: &Guest) -> El {
    let card = Arc::clone(&guest.card);
    strip.on_secondary_press(move |app: &mut App, at: PointerPress, tx: &mut Tx| {
        let Some(guest) = app.home.line.iter().find(|guest| guest.card == card) else { return };
        let there = guest.person.is_some();
        let go = if guest.last.is_some() { "Continue" } else { "Start a Chat" };
        let mut menu = PopupMenu::new().item(PopupItem::new(CONTINUE, go));
        if guest.last.is_some() {
            menu = menu.item(PopupItem::new(NEW, "New Chat").enabled(there));
        }
        menu = menu.separator().item(PopupItem::new(ABOUT, format!("About {}", guest.who.name)).enabled(there));
        if let Some(last) = &guest.last {
            let which = left(app, last.at);
            // It goes to the bin, and still is never where a click could land by accident.
            let sure = PopupItem::new(DELETE, format!("Delete the Chat ({which})")).destructive(true);
            menu = menu.separator().submenu("Delete", PopupMenu::new().item(sure));
        }
        let (card, last) = (Arc::clone(&card), guest.last.as_ref().map(|last| last.id.clone()));
        tx.popup_menu(menu, at, move |app: &mut App, picked, tx: &mut Tx| match picked {
            Some(CONTINUE) => app.visit_guest(&card, tx),
            Some(NEW) => app.start_with(&card, tx),
            Some(ABOUT) => app.read_about(&card, tx),
            Some(DELETE) => {
                if let Some(chat) = last {
                    app.send(Command::DeleteChat(chat));
                    let told = Notice::new(&icons::TRASH, "Chat deleted", "it is in the trash bin for now");
                    app.tell(told.leads(Some(|app, tx| app.open_chapter(Chapter::Library, tx))), tx.clock());
                }
            }
            _ => {}
        });
    })
}
