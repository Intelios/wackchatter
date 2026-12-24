//! What can be done with a whole preset, and whether it is saved.

use rune::{
    Anim, Cursor, Curve, Effect, El, FileDialogOptions, Icon, Key, KeyEvent, TextEdit, Transition, Tx, col, el, row,
    text, text_input,
};
use wackchatter_engine::Tune;
use wackchatter_story::draft::Part;

use super::{Armed, disarms};
use crate::app::App;
use crate::controls::QUICK;
use crate::icons::{self, icon};
use crate::island::Notice;
use crate::theme::{SETTLE, Theme, body, mono};

const NAME: &str = "preset name";
/// How tall everything in it is.
const TALL: f32 = 32.0;

/// The files a preset is in.
fn files(title: &str) -> FileDialogOptions {
    let filters = vec![("Presets".into(), vec!["json".into()])];
    FileDialogOptions { title: title.into(), filters, ..FileDialogOptions::default() }
}

impl App {
    fn begin_naming(&mut self, tx: &mut Tx) {
        let Some(name) = &self.view.bench.name else { return };
        let mut edit = TextEdit::new(&**name);
        edit.set_selection(0, name.len());
        self.preset.naming = Some(edit);
        tx.focus_when_shown(NAME, false);
    }

    fn finish_naming(&mut self) {
        let Some(edit) = self.preset.naming.take() else { return };
        let name = edit.text.trim();
        if !name.is_empty() && Some(name) != self.view.bench.name.as_deref() {
            self.tune(Tune::Rename(name.to_owned()));
        }
    }

    pub fn import_preset(&mut self, tx: &mut Tx) {
        tx.open_file(files("Import a preset"), |app: &mut App, picked, tx| match picked {
            Ok(Some(path)) => app.tune(Tune::Import(path)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn export_preset(&mut self, tx: &mut Tx) {
        let Some(name) = &self.view.bench.name else { return };
        let options = FileDialogOptions { file_name: Some(format!("{name}.json")), ..files("Export preset") };
        tx.save_file(options, |app: &mut App, picked, tx| match picked {
            Ok(Some(path)) => app.tune(Tune::Export(path)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let bench = &app.view.bench;
    let whole = row().w_full().h(TALL).items_center().gap(2.0);
    if let Some(naming) = &app.preset.naming {
        return whole.child(name(naming, theme));
    }
    let (there, changes) = (bench.name.is_some(), bench.changes.count());
    let none = (!there).then_some("No preset selected.");
    let first = |why| none.or((changes > 0).then_some(why));

    let rename = act(&icons::PENCIL, "Rename preset", first("Save or revert your changes before renaming."), theme)
        .on_press(|app: &mut App, tx: &mut Tx| app.begin_naming(tx));
    let duplicate = act(&icons::COPY, "Duplicate preset", none, theme)
        .on_press(|app: &mut App, _: &mut Tx| app.tune(Tune::Duplicate));
    let why = (changes > 0).then_some("Save or revert your changes before importing.");
    let import =
        act(&icons::UPLOAD, "Import a preset", why, theme).on_press(|app: &mut App, tx: &mut Tx| app.import_preset(tx));
    let export = act(&icons::DOWNLOAD, "Export preset", none, theme)
        .on_press(|app: &mut App, tx: &mut Tx| app.export_preset(tx));
    let last =
        (bench.names.len() < 2).then_some("The last preset cannot be deleted. Duplicate or import another first.");
    let why = first("Save or revert your changes before deleting.").or(last);
    let delete = if app.preset.armed == Some(Armed::Preset) {
        let sure = text("Click again").font(body(12.0, 400.0)).color(theme.danger).nowrap();
        button()
            .fill(theme.danger_soft)
            .border(1.0, theme.danger_line)
            .cursor(Cursor::Pointer)
            .label_static("Click again to delete the preset")
            .help("Click again to delete")
            .child(icon(&icons::TRASH, icons::SMALL, theme.danger))
            .child(sure)
    } else {
        act(&icons::TRASH, "Delete preset", why, theme)
    };
    let delete = disarms(delete).key("delete").on_press(|app: &mut App, _: &mut Tx| {
        if app.sure_of(Armed::Preset) {
            app.tune(Tune::Delete);
        }
    });
    let state = if changes > 0 {
        unsaved(changes, bench.changes.moved, app.preset.open.is_some(), theme)
    } else {
        let said = bench.said.as_deref().unwrap_or(if there { "Saved" } else { "" });
        text(said).key("saved").font(body(12.0, 400.0)).color(theme.faint).truncate().shrink().min_w(0.0).ml(8.0)
    };
    whole.children([rename, duplicate, import, export, delete]).child(el().grow(1.0)).child(state)
}

/// What the preset is called, while that is being changed.
fn name(naming: &TextEdit, theme: &Theme) -> El {
    text_input(naming, body(14.0, 400.0))
        .key(NAME)
        .single_line()
        .grow(1.0)
        .h(TALL)
        .px(10.0)
        .py(5.5)
        .radius(10.0)
        .fill(theme.raised)
        .border(1.0, theme.accent_line)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .label_static("Preset name")
        .on_edit_opt(|app: &mut App| app.preset.naming.as_mut())
        .on_submit(|app: &mut App, _: &mut Tx| app.finish_naming())
        .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let stops = event.key == Key::Escape;
            if stops {
                app.preset.naming = None;
            }
            stops
        })
        .on_focus_change(|app: &mut App, on, _: &mut Tx| {
            if !on {
                app.finish_naming();
            }
        })
}

fn button() -> El {
    row().h(30.0).min_w(30.0).center().gap(6.0).px(7.0).radius(9.0)
}

/// One of the buttons, or why it can't be used now.
fn act(sign: &'static Icon, label: &'static str, why_not: Option<&'static str>, theme: &Theme) -> El {
    let button = button().label_static(label).help(why_not.unwrap_or(label));
    let sign = icon(sign, icons::SMALL, theme.faint);
    if why_not.is_some() {
        return button.disabled(true).opacity(0.4).cursor(Cursor::Default).child(sign);
    }
    let button = button.hover_group().hover_fill(theme.hover).hover_motion(QUICK, QUICK).cursor(Cursor::Pointer);
    button.child(sign.group_color(theme.text).group_motion(QUICK, QUICK))
}

/// How much isn't saved, and what can be done about it.
fn unsaved(changes: usize, moved: bool, wide: bool, theme: &Theme) -> El {
    // With nothing else changed, reverting does the same.
    let order = moved && changes > 1;
    let words = format!("{changes} {}", if changes == 1 { "change" } else { "changes" });
    // All of it has room beside the other buttons only while a prompt is open.
    let count = if order && !wide { changes.to_string() } else { words.clone() };
    let count = row()
        .items_center()
        .gap(6.0)
        .mr(6.0)
        .label(words.clone())
        .help(format!("{words}, not saved yet"))
        .child(el().w(6.0).h(6.0).radius(3.0).fill(theme.accent))
        .child(text(count).font(body(12.5, 400.0)).color(theme.soft).nowrap());
    let quiet = |label: &'static str| {
        let words = text(label).font(body(12.5, 400.0)).color(theme.muted).group_color(theme.text).nowrap();
        pill(label).hover_group().hover_fill(theme.hover).hover_motion(Anim::INSTANT, Anim::INSTANT).child(words)
    };
    let order = order.then(|| {
        let order = quiet("Order").help("Put the order back as saved");
        order.on_press(|app: &mut App, _: &mut Tx| app.tune(Tune::Back(Part::Order)))
    });
    let save = pill("Save")
        .fill(theme.accent)
        .hover_brightness(1.08)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .child(text("Save").font(body(12.5, 600.0)).color(theme.accent_ink).nowrap());
    let comes = Effect { scale: 0.96, ..Effect::opacity(0.0) };
    row()
        .key("unsaved")
        .h(TALL)
        .items_center()
        .gap(4.0)
        .pl(12.0)
        .pr(4.0)
        .radius(TALL / 2.0)
        .fill(theme.accent_soft)
        .border(1.0, theme.accent_line)
        .role("status")
        .child(count)
        .children(order)
        .child(quiet("Revert").on_press(|app: &mut App, _: &mut Tx| app.tune(Tune::Revert)))
        .child(save.on_press(|app: &mut App, _: &mut Tx| app.tune(Tune::Save)))
        .transition(Transition { insertion: comes, ..Transition::none() })
        .transition_motion(Curve::tween(0.25, SETTLE), Anim::INSTANT)
}

fn pill(label: &'static str) -> El {
    row().h(24.0).items_center().px(10.0).radius(12.0).cursor(Cursor::Pointer).label_static(label)
}

/// The macros nobody knows, which go to the model as they stand.
pub fn warnings(app: &App) -> Option<El> {
    let theme = &app.look.theme;
    let unknown = &app.view.bench.weight.as_ref()?.unknown;
    if unknown.is_empty() {
        return None;
    }
    let open = app.preset.unfolded.contains("warnings");
    let count = format!("{} unresolved {}", unknown.len(), if unknown.len() == 1 { "macro" } else { "macros" });
    let head = row()
        .w_full()
        .items_center()
        .gap(6.0)
        .cursor(Cursor::Pointer)
        .label(count.clone())
        .expanded(open)
        .on_press(|app: &mut App, _: &mut Tx| app.turn_fold("warnings"))
        .child(super::sent::chevron(open, theme.danger))
        .child(text(count).font(body(12.5, 400.0)).color(theme.danger));
    let each = unknown.iter().map(|(what, place)| {
        let place = text(format!("in {place}")).font(body(12.5, 400.0)).color(theme.danger);
        row()
            .w_full()
            .flex_wrap()
            .items_baseline()
            .gap(5.0)
            .child(text(what.as_str()).font(mono(12.0)).color(theme.danger).wrap_anywhere().shrink().min_w(0.0))
            .child(place.wrap().shrink().min_w(0.0))
    });
    let list = open.then(|| col().w_full().mt(6.0).pl(18.0).gap(2.0).children(each));
    let box_ = col().key("warnings").w_full().px(12.0).py(8.0).radius(12.0).fill(theme.danger_soft);
    Some(box_.child(head).children(list))
}
