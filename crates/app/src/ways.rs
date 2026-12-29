//! The ways out of the Studio and the Co-Creators, in words, at either end of the top of the window: back to where
//! somebody came from, and home. The Arena has its own, with its tabs beside it.

use rune::{Cursor, El, Icon, Tx, row, text};

use crate::app::App;
use crate::controls::QUICK;
use crate::icons::{self, icon};
use crate::theme::body;

/// How tall one is, and how wide without its words.
pub const WAY: f32 = 36.0;

/// How far down they stand: on one line with the Mac's own buttons, which stay where they are however large
/// everything else is.
pub fn top(app: &App) -> f32 {
    (crate::BAR / 2.0 / app.zoomed.get() - WAY / 2.0).max(0.0)
}

struct Way {
    sign: &'static Icon,
    label: &'static str,
    goes: fn(&mut App, &mut Tx),
}

fn has_words(app: &App) -> bool {
    app.window.get() >= 1_000.0
}

fn of(app: &App) -> [Option<Way>; 2] {
    let back = |label, goes| Some(Way { sign: &icons::CHEVRON_LEFT, label, goes });
    let home = |label, goes| Some(Way { sign: &icons::HOME, label, goes });
    if app.is_crafting() {
        let from = if app.studio_came_from().is_some() { "Back to chat" } else { "Home" };
        return match app.crafted() {
            Some(_) => [back("Library", |app, _| app.take_card(None)), home(from, App::leave_for_chat)],
            None => [back(from, App::leave_for_chat), None],
        };
    }
    if app.session().is_some() {
        return [back("Back to sessions", App::back_to_sessions), home("Home", App::go_home)];
    }
    if app.is_creating() { [back("Home", App::go_home), None] } else { [None, None] }
}

/// How wide they are, on either side of the island.
pub fn wide(app: &App) -> [f32; 2] {
    let words = has_words(app);
    let wide = |way: Way| if words { 31.0 + 7.4 * way.label.len() as f32 } else { WAY };
    of(app).map(|way| way.map_or(0.0, wide))
}

/// They come before the island in the tree, whose strip is as wide as the window: macOS would find that under the
/// pointer, and nothing in it.
pub fn view(app: &App) -> impl Iterator<Item = El> {
    let theme = &app.look.theme;
    let words = has_words(app);
    let one = |Way { sign, label, goes }| {
        let way = row()
            .key(format!("way {label}"))
            .h(WAY)
            .items_center()
            .gap(7.0)
            .radius(WAY / 2.0)
            .hover_group()
            .hover_fill(theme.hover)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static(label)
            .on_press(goes)
            .child(icon(sign, icons::SMALL, theme.muted).group_color(theme.text));
        if words {
            let label = text(label).font(body(13.5, 400.0)).color(theme.muted).group_color(theme.text).nowrap();
            way.pl(10.0).pr(14.0).child(label)
        } else {
            way.w(WAY).justify_center().help(label)
        }
    };
    let ([before, after], top) = (app.stand().ends(), Some(top(app)));
    let [left, right] = of(app).map(|way| way.map(one));
    let left = left.map(|left| left.pin(Some(before), top, None, None).paint_order(1));
    let right = right.map(|right| right.pin(None, top, Some(after), None).paint_order(1));
    left.into_iter().chain(right)
}
