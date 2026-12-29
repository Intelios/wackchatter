//! "Previously on…": the island opened into a title card, with what happened in the chat so far.

use rune::{Cx, El, ScrollSpec, TextStyle, Tx, col, row, text};
use wackchatter_engine::memory::Recap;
use wackchatter_engine::{Command, Retell};

use super::options::{count, foot, pill};
use super::pane;
use crate::app::App;
use crate::icons;
use crate::theme::{body, display};

/// How much of the window what happened may take before it scrolls.
const SHARE: f32 = 0.52;

pub fn view(app: &App, recap: &Recap, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let over = text("PREVIOUSLY ON").font(TextStyle { tracking: 2.07, ..body(11.5, 600.0) }).color(theme.accent);
    let title = TextStyle { tracking: -0.42, line_height: 36.4, ..display(28.0, 750.0) };
    let title = text(&*recap.title).font(title).color(theme.text).wrap().wrap_anywhere().w_full();
    let prose = TextStyle { line_height: 26.35, ..body(15.5, 400.0) };
    let why = recap.ended.as_ref().and_then(|ended| ended.as_ref().err());
    let said = match (&recap.ended, recap.text.is_empty()) {
        (_, false) => Some(&*recap.text),
        (None, true) => Some("Reading back through the chat…"),
        (Some(Ok(())), true) => Some("The recap came back empty."),
        (Some(Err(_)), true) => None,
    };
    let said = said.map(|said| text(said).font(prose).color(theme.soft).wrap().w_full().selectable(true));
    // What there is of it can still be read when it broke off.
    let why = why.map(|why| text(&**why).font(prose).color(theme.danger).wrap().w_full().role("alert"));
    let words = col()
        .key("what happened")
        .w_full()
        .min_h(2.0 * prose.line_height)
        .max_h(SHARE * cx.window_height())
        .mt(4.0)
        .mb(6.0)
        .gap(8.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .children(said)
        .children(why);
    let by = recap.model.as_ref().map(|model| format!("Written by {model} from this chat alone."));
    let by = by.unwrap_or_else(|| "From this chat alone.".into());
    let old = (recap.dropped > 0).then(|| format!(" The oldest {} did not fit.", count(recap.dropped, "message")));
    let end = if recap.ended.is_some() {
        pill(&icons::CHAT, "Back to the scene", theme).on_press(|app: &mut App, tx: &mut Tx| app.fold_island(tx))
    } else {
        pill(&icons::STOP, "Stop", theme).on_press(|app: &mut App, _: &mut Tx| app.send(Command::Recap(Retell::Stop)))
    };
    let feet = row().w_full().items_center().justify_between().gap(8.0).pt(2.0).px(4.0);
    pane(620.0)
        .pt(22.0)
        .px(24.0)
        .pb(16.0)
        .gap(8.0)
        .child(over)
        .child(title)
        .child(words)
        .child(feet.child(foot(format!("{by}{}", old.unwrap_or_default()), theme).grow(1.0)).child(end))
}
