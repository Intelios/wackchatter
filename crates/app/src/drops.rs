//! Files held over the window, and let go there. Whatever they are, they go where they belong, and
//! while they are held it says where that is.

use std::cell::RefCell;
use std::path::PathBuf;

use rune::{Anim, Curve, Effect, El, Icon, TextStyle, Transition, Tx, col, el, row, text};
use wackchatter_engine::{Arrived, Command, Library, Offer};
use wackchatter_library::Parcel;

use crate::app::App;
use crate::icons::{self, icon};
use crate::island::{Notice, count};
use crate::margin::Tool;
use crate::settings::Chapter;
use crate::theme::{SETTLE, Theme, body, display};

/// More than this many are only counted.
const NAMED: usize = 5;

#[derive(Default)]
pub struct Drops {
    /// They are over the window, and not over something in it that takes them itself.
    pub over: bool,
    /// What the engine was asked about.
    asked: RefCell<Vec<PathBuf>>,
}

/// Where each kind goes, on its own and among others.
fn kind(parcel: Parcel) -> (&'static Icon, &'static str, &'static str) {
    match parcel {
        Parcel::Character => (&icons::USERS, "Joins your characters", "character"),
        Parcel::Chat => (&icons::CHAT, "Opens as a chat of its own", "chat"),
        Parcel::Preset => (&icons::SLIDERS, "Joins your presets, and is used from here on", "preset"),
        Parcel::Lorebook => (&icons::BOOK, "Joins your lorebooks", "lorebook"),
        Parcel::Scripts => (&icons::LINES, "Joins your regex scripts", "regex script"),
        Parcel::Picture => (&icons::BRUSH, "Hangs behind the chat", "background"),
        Parcel::Unknown => (&icons::ALERT, "Nothing WackChatter can read", "file"),
    }
}

impl App {
    /// Has the engine look at what is held, once for the same files.
    fn hold(&self, files: &[PathBuf]) -> bool {
        if files.is_empty() || !matches!(self.view.library, Library::Open(_)) {
            return false;
        }
        let mut asked = self.drops.asked.borrow_mut();
        if *asked != files {
            files.clone_into(&mut asked);
            self.send(Command::Offer(Some(files.to_vec())));
        }
        true
    }

    fn hold_over(&mut self, over: bool) {
        self.drops.over = over;
        if !over {
            self.drops.asked.borrow_mut().clear();
            self.send(Command::Offer(None));
        }
    }

    fn drop_files(&mut self, files: &[PathBuf]) {
        self.drops.over = false;
        self.drops.asked.borrow_mut().clear();
        self.send(Command::TakeIn(files.to_vec()));
    }
}

/// Has the window take files anywhere.
pub fn takes(window: El) -> El {
    window
        .accepts_drag(|app: &App, files| app.hold(files))
        .on_drop_hover(|app: &mut App, over, _: &mut Tx| app.hold_over(over))
        .on_drop_files(|app: &mut App, files, _: &mut Tx| app.drop_files(files))
}

/// Says over everything else what would become of them.
pub fn view(app: &App) -> Option<El> {
    if !app.drops.over {
        return None;
    }
    let theme = &app.look.theme;
    let all = |inset: f32| el().pin(Some(inset), Some(inset), Some(inset), Some(inset));
    let edge = all(10.0).radius(18.0).fill(theme.accent_soft).border(2.0, theme.accent_line).border_dash(6.0, 6.0);
    // Until they were looked at, which takes a moment.
    let offer = app.view.offer.as_ref().filter(|offer| offer.files == *app.drops.asked.borrow());
    let insertion = Effect::opacity(0.0);
    let whole = all(0.0)
        .key("held over the window")
        .inert()
        .transition(Transition { insertion, removal: insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.18, SETTLE), Anim::new(Curve::tween(0.12, SETTLE)));
    let card = offer.map(|offer| all(0.0).center().child(card(offer, theme)));
    Some(whole.child(edge).children(card))
}

fn card(offer: &Offer, theme: &Theme) -> El {
    let line = |(parcel, name): &(Parcel, String)| {
        let (sign, goes, _) = kind(*parcel);
        let ink = if *parcel == Parcel::Unknown { theme.danger } else { theme.accent };
        let name = text(name.clone()).font(TextStyle { line_height: 19.0, ..display(15.0, 650.0) }).color(theme.text);
        let goes = text(goes).font(body(12.5, 400.0)).color(theme.muted);
        row()
            .items_center()
            .gap(12.0)
            .child(el().size(36.0, 36.0).radius(11.0).center().fill(theme.accent_soft).child(icon(
                sign,
                icons::MEDIUM,
                ink,
            )))
            .child(col().min_w(0.0).shrink().child(name.truncate()).child(goes.truncate()))
    };
    let named = if offer.parcels.len() > NAMED { NAMED - 1 } else { NAMED };
    let more = offer.parcels.len().saturating_sub(named);
    let more = (more > 0).then(|| {
        let more = format!("and {}", totals(&offer.parcels[named..]));
        text(more).font(body(12.5, 400.0)).color(theme.muted).pl(48.0)
    });
    col()
        .min_w(260.0)
        .max_w(440.0)
        .gap(12.0)
        .px(20.0)
        .py(18.0)
        .radius(20.0)
        .fill(theme.island)
        .border(1.0, theme.island_edge)
        .box_shadow(crate::popup::shadow())
        .children(offer.parcels.iter().take(named).map(line))
        .children(more)
}

/// How many there are of each kind.
fn totals(parcels: &[(Parcel, String)]) -> String {
    let mut kinds: Vec<(Parcel, usize)> = Vec::new();
    for (parcel, _) in parcels {
        match kinds.iter_mut().find(|(kind, _)| kind == parcel) {
            Some((_, many)) => *many += 1,
            None => kinds.push((*parcel, 1)),
        }
    }
    kinds.sort();
    kinds.into_iter().map(|(parcel, many)| count(many, kind(parcel).2)).collect::<Vec<_>>().join(", ")
}

impl Notice {
    /// What came into the library, with the way there.
    pub fn arrived(arrived: &Arrived) -> Self {
        let (first, _) = &arrived.parcels[0];
        let same = arrived.parcels.iter().all(|(parcel, _)| parcel == first);
        let opens: Option<fn(&mut App, &mut Tx)> = match first {
            _ if !same => None,
            Parcel::Character => Some(|app, tx| app.open_tool(Some(Tool::Characters), tx)),
            Parcel::Preset => Some(|app, tx| app.open_tool(Some(Tool::Preset), tx)),
            Parcel::Lorebook => Some(|app, tx| app.open_tool(Some(Tool::Lorebooks), tx)),
            Parcel::Scripts => Some(|app, tx| app.open_chapter(Chapter::Text, tx)),
            Parcel::Picture => Some(|app, tx| app.open_chapter(Chapter::Look, tx)),
            // It is on screen by now.
            Parcel::Chat | Parcel::Unknown => None,
        };
        let what = match &*arrived.parcels {
            [(_, name)] => name.clone(),
            many => totals(many),
        };
        Self::new(&icons::UPLOAD, "Imported", what).leads(opens)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_counted_by_what_they_are() {
        let of = |parcel, many| std::iter::repeat_n((parcel, String::new()), many);
        let all: Vec<_> =
            of(Parcel::Lorebook, 1).chain(of(Parcel::Character, 3)).chain(of(Parcel::Lorebook, 1)).collect();
        assert_eq!(totals(&all), "3 characters, 2 lorebooks");
    }
}
