//! The wings: the tools, folded out of the island's sides for as long as somebody is there.

use rune::{Cursor, Curve, Easing, El, Live as Bound, Tx, el, row};

use super::{HEIGHT, over, surface};
use crate::app::{App, timers};
use crate::controls::QUICK;
use crate::icons::{self, icon};
use crate::margin::Tool;
use crate::theme::GLIDE;

/// How long they stay once nobody is there, in seconds. Enough to cross from the island to one.
const STAY: f64 = 0.45;
/// Between them and the island.
const APART: f32 = 8.0;
/// How far in they are folded.
const FOLDED: f32 = 46.0;

pub struct Wings {
    /// Whether the pointer is on the island and on a wing, and whether the keyboard is.
    here: [bool; 3],
    out: bool,
    /// When they fold.
    folds: Option<f64>,
    seen: Bound<f32>,
    size: Bound<f32>,
    from: Bound<[f32; 2]>,
}

/// Where somebody can be to keep them out.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    Island,
    Wing,
    Keyboard,
}

impl Default for Wings {
    fn default() -> Self {
        Self {
            here: [false; 3],
            out: false,
            folds: None,
            seen: Bound::new(0.0),
            size: Bound::new(0.4),
            from: Bound::new([-FOLDED, 0.0]),
        }
    }
}

impl App {
    /// Somebody came to the island, or left it.
    pub fn visit(&mut self, place: Place, here: bool, tx: &Tx) {
        let wings = &mut self.island.wings;
        wings.here[place as usize] = here;
        if wings.here.contains(&true) {
            (wings.out, wings.folds) = (true, None);
        } else if wings.out {
            wings.folds = Some(tx.clock() + STAY);
        }
        self.wake();
    }

    /// Folds them when it is time, and keeps them out beside a tool that is open.
    pub fn move_wings(&mut self, tx: &mut Tx) {
        let pinned = self.margin.tool.is_some();
        let wings = &mut self.island.wings;
        if let Some(folds) = wings.folds {
            if tx.clock() >= folds {
                (wings.out, wings.folds) = (false, None);
            } else {
                tx.wake_at_key(timers::WINGS, folds);
            }
        }
        let out = wings.out || pinned;
        wings.seen.set(f32::from(u8::from(out)));
        wings.size.set(if out { 1.0 } else { 0.4 });
        wings.from.set([if out { 0.0 } else { -FOLDED }, 0.0]);
    }
}

/// The one on the right. It hangs on whatever shape the island has.
pub fn right(app: &App) -> El {
    let theme = &app.look.theme;
    let glide = || Curve::tween(0.5, GLIDE);
    let wings = &app.island.wings;
    let button = |tool: Tool| {
        let open = app.margin.tool == Some(tool);
        let color = if open { theme.accent } else { theme.muted };
        let button = el()
            .key(tool.name())
            .w(38.0)
            .h(38.0)
            .center()
            .radius(19.0)
            .hover_group()
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .label_static(tool.name())
            .checked(open)
            .help(tool.name())
            .on_focus_change(|app: &mut App, on, tx| app.visit(Place::Keyboard, on, tx))
            .on_press(move |app: &mut App, tx: &mut Tx| {
                // Folded, it lies under the island, where nobody points at it on purpose.
                if app.island.wings.seen.get() > 0.0 || tx.press_point().is_none() {
                    app.turn_tool(tool);
                }
            })
            .child(icon(tool.sign(), icons::MEDIUM, color).group_color(if open { color } else { theme.text }));
        if open { button.fill(theme.accent_soft) } else { button.hover_fill(over()).hover_motion(QUICK, QUICK) }
    };
    let wing = surface(theme, HEIGHT / 2.0)
        .h(HEIGHT)
        .items_center()
        .gap(2.0)
        // A pixel of this is the line around it.
        .px(7.0)
        .origin(0.0, 0.5)
        .live_opacity(wings.seen.smooth_with(Curve::tween(0.22, Easing::EASE)))
        .live_scale(wings.size.smooth_with(glide()))
        .live_offset(wings.from.smooth_with(glide()))
        .on_hover_change(|app: &mut App, on, tx| app.visit(Place::Wing, on, tx))
        .child(button(Tool::Inspect));
    row().pin_frac(Some(1.0), Some(0.0), None, None).pl(APART).child(wing)
}
