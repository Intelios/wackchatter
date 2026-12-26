//! The wings: the tools, folded out of the island's sides for as long as somebody is there.

use rune::{Cursor, Curve, Easing, El, Icon, Live as Bound, Tx, col, el, row};

use super::{CLEAR, HEIGHT, IN, Stand, apart, over, surface};
use crate::app::{App, timers};
use crate::cocreator::learn;
use crate::controls::QUICK;
use crate::icons::{self, icon};
use crate::margin::{Side, Tool};
use crate::popup::Popup;
use crate::theme::GLIDE;

/// How long they stay once nobody is there, in seconds. Enough to cross from the island to one.
const STAY: f64 = 0.45;
/// Between them and the island.
const APART: f32 = 8.0;
/// How far in they are folded.
const FOLDED: f32 = 46.0;
const BUTTON: f32 = 38.0;
/// Between two buttons.
const GAP: f32 = 2.0;
/// Before the first and after the last, a pixel of which is the line around it.
const ENDS: f32 = 7.0;

pub struct Wings {
    /// Whether the pointer is on the island and on a wing, and whether the keyboard is.
    here: [bool; 3],
    out: bool,
    /// Whether they were out when they were last drawn.
    shown: bool,
    /// When they fold.
    folds: Option<f64>,
    seen: Bound<f32>,
    size: Bound<f32>,
    /// Where the left one, the right one, and one that hangs below come from.
    from: [Bound<[f32; 2]>; 3],
    /// How much room one that hangs below takes.
    tall: Bound<f32>,
}

/// Where somebody can be to keep them out.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    Island,
    Wing,
    Keyboard,
}

/// Where the three come from: from under the island, whichever side they are on.
const FROM: [[f32; 2]; 3] = [[FOLDED, 0.0], [-FOLDED, 0.0], [0.0, -FOLDED]];

impl Default for Wings {
    fn default() -> Self {
        Self {
            here: [false; 3],
            out: false,
            shown: false,
            folds: None,
            seen: Bound::new(0.0),
            size: Bound::new(0.4),
            from: FROM.map(Bound::new),
            tall: Bound::new(0.0),
        }
    }
}

impl App {
    /// Somebody came to the island, or left it.
    pub fn visit(&mut self, place: Place, here: bool, tx: &Tx) {
        let wings = &mut self.island.wings;
        if here && matches!(place, Place::Wing) && wings.seen.get() == 0.0 {
            // Folded, a wing with many tools reaches out from under the island all the same, and
            // whoever comes past there can't see it.
            return;
        }
        wings.here[place as usize] = here;
        if wings.here.contains(&true) {
            (wings.out, wings.folds) = (true, None);
        } else if wings.out {
            wings.folds = Some(tx.clock() + STAY);
        }
        self.wake();
    }

    /// Has them be where they belong now, and says whether that is out.
    pub fn spread_wings(&self) -> bool {
        // Home has room for them, and so have the Co-Creators.
        let roomy = self.is_home() || self.is_creating();
        let open = matches!(self.popup, Some(Popup::Learn | Popup::Setup));
        let pinned = self.margin.tool.is_some() || open || roomy && self.stand().seats(self.island.size.wide.get());
        let wings = &self.island.wings;
        let out = wings.out || pinned;
        wings.seen.set(f32::from(u8::from(out)));
        wings.size.set(if out { 1.0 } else { 0.4 });
        wings.tall.set(if out { APART + HEIGHT } else { 0.0 });
        for (at, from) in wings.from.iter().zip(FROM) {
            at.set(if out { [0.0; 2] } else { from });
        }
        out
    }

    /// Folds them when it is time, and keeps them out beside a tool that is open. Says whether they
    /// were folded or unfolded.
    pub fn move_wings(&mut self, tx: &mut Tx) -> bool {
        let wings = &mut self.island.wings;
        if let Some(folds) = wings.folds {
            if tx.clock() >= folds {
                (wings.out, wings.folds) = (false, None);
            } else {
                tx.wake_at_key(timers::WINGS, folds);
            }
        }
        let out = self.spread_wings();
        std::mem::replace(&mut self.island.wings.shown, out) != out
    }
}

fn tools(app: &App, side: Side) -> impl Iterator<Item = Tool> + '_ {
    // The Co-Creators have some of their own.
    let has = !app.is_creating() && !app.is_crafting() && !app.is_in_arena();
    Tool::all().filter(move |tool| has && tool.side() == side && app.has(*tool))
}

/// How far each of them reaches out, with what is between it and the island.
pub fn reach(app: &App) -> [f32; 2] {
    if app.is_crafting() {
        // There are none in the Studio, and the ways out of it stand in their place.
        return crate::studio::ways_out(app).map(|wide| if wide > 0.0 { wide + 2.0 * APART } else { 0.0 });
    }
    if app.is_in_arena() {
        // Its tabs begin where the page does, and the island keeps clear of them and of an open tool.
        let (window, clear) = (app.window.get(), CLEAR / app.zoomed.get());
        let (left, room) = app.margin.room(window);
        let before = (left + IN - clear).max(0.0) + crate::arena::ways_out(app) + 2.0 * APART;
        return [before, window - left - room];
    }
    [Side::Left, Side::Right].map(|side| match tools(app, side).count() + own(app, side).len() {
        0 => 0.0,
        many => APART + 2.0 * ENDS + many as f32 * (BUTTON + GAP) - GAP,
    })
}

/// The two that have room beside the island. They hang on whatever shape it has.
pub fn beside(app: &App, stand: Stand) -> Vec<El> {
    if !stand.seats(app.island.size.wide.get()) {
        return Vec::new();
    }
    let one = |side: Side| {
        let buttons: Vec<El> = buttons(app, side).collect();
        let wing = |origin: f32| wing(app, side as usize).origin(origin, 0.5);
        (!buttons.is_empty()).then(|| match side {
            Side::Left => {
                let wing = wing(1.0).children(buttons);
                row().pin_frac(None, Some(0.0), Some(1.0), None).pr(APART).child(wing)
            }
            Side::Right => {
                let wing = wing(0.0).children(buttons);
                row().pin_frac(Some(1.0), Some(0.0), None, None).pl(APART).child(wing)
            }
        })
    };
    [one(Side::Left), one(Side::Right)].into_iter().flatten().collect()
}

/// All of it in one, under an island with no room beside it.
pub fn below(app: &App, stand: Stand) -> Option<El> {
    if stand.seats(app.island.size.wide.get()) {
        return None;
    }
    let of = |side: Side| buttons(app, side).collect();
    let (left, right): (Vec<El>, Vec<El>) = (of(Side::Left), of(Side::Right));
    let between = (!left.is_empty() && !right.is_empty()).then(apart);
    let wing = wing(app, 2).origin(0.5, 0.0).children(left).children(between).children(right);
    let tall = app.island.wings.tall.smooth_with(Curve::tween(0.5, GLIDE));
    Some(col().key("wing below").items_center().live_height(tall).child(wing.mt(APART)))
}

fn wing(app: &App, which: usize) -> El {
    let glide = || Curve::tween(0.5, GLIDE);
    let wings = &app.island.wings;
    surface(&app.look.theme, HEIGHT / 2.0)
        .h(HEIGHT)
        .items_center()
        .gap(GAP)
        .px(ENDS)
        .live_opacity(wings.seen.smooth_with(Curve::tween(0.22, Easing::EASE)))
        .live_scale(wings.size.smooth_with(glide()))
        .live_offset(wings.from[which].smooth_with(glide()))
        .on_hover_change(|app: &mut App, on, tx| app.visit(Place::Wing, on, tx))
}

/// What stands before the tools: the way out of wherever somebody is.
fn own(app: &App, side: Side) -> Vec<El> {
    let home = || button(app, "Home", &icons::HOME, false, App::go_home);
    match side {
        Side::Left if app.session().is_some() => {
            vec![home(), button(app, "All sessions", &icons::LIST, false, App::show_sessions)]
        }
        Side::Left if app.view.chat.is_some() || app.is_creating() => vec![home()],
        Side::Right => {
            let Some(session) = app.session() else { return Vec::new() };
            let is_open = |popup: Popup| app.popup.as_ref() == Some(&popup);
            let learn = learn::title(session.kind);
            vec![
                button(app, learn, &icons::LAYERS, is_open(Popup::Learn), App::open_learn),
                button(app, "Setup", &icons::GEAR, is_open(Popup::Setup), App::open_setup),
            ]
        }
        _ => Vec::new(),
    }
}

fn buttons(app: &App, side: Side) -> impl Iterator<Item = El> + '_ {
    let tools = tools(app, side).map(move |tool| {
        let open = app.margin.tool == Some(tool);
        button(app, tool.name(), tool.sign(), open, move |app, tx| app.turn_tool(tool, tx))
    });
    own(app, side).into_iter().chain(tools)
}

fn button(
    app: &App,
    name: &'static str,
    sign: &'static Icon,
    open: bool,
    does: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let theme = &app.look.theme;
    let color = if open { theme.accent } else { theme.muted };
    let button = el()
        .key(name)
        .w(BUTTON)
        .h(BUTTON)
        .center()
        .radius(BUTTON / 2.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .label_static(name)
        .checked(open)
        .on_focus_change(|app: &mut App, on, tx| app.visit(Place::Keyboard, on, tx))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            // Folded, it lies under the island, where nobody points at it on purpose.
            if app.island.wings.seen.get() > 0.0 || tx.press_point().is_none() {
                does(app, tx);
            }
        })
        .child(icon(sign, icons::MEDIUM, color).group_color(if open { color } else { theme.text }));
    // Folded, there is nothing to see that could be explained.
    let button = if app.island.wings.shown { button.help(name) } else { button };
    if open { button.fill(theme.accent_soft) } else { button.hover_fill(over()).hover_motion(QUICK, QUICK) }
}
