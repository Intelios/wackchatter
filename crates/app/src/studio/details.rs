//! Who a card is about, what it says about them, and what it says about itself.

use std::rc::Rc;
use std::sync::LazyLock;

use rune::{Cursor, El, SurfaceFit, TextEdit, TextStyle, Tx, col, el, oklcha, row, text};
use rune_kit::{Kit, SortableItem, SortableLiftStyle, SortableList, SortableMove};
use wackchatter_engine::studio::Crafted;
use wackchatter_engine::{Command, Craft, Cut};
use wackchatter_library::PICTURES;
use wackchatter_story::alphabet::Alphabetical;
use wackchatter_story::card::work::{Edit, Section, Update, Work};

use super::field::{self, Spot, Way, folding, head, labelled, writes};
use super::{Armed, bench, desk, small};
use crate::app::App;
use crate::controls::{QUICK, disarms};
use crate::icons::{self, icon};
use crate::theme::{Theme, body};

/// Only for how a list behaves. What it looks like is up to its rows.
pub static KIT: LazyLock<Kit> = LazyLock::new(|| Kit::neutral(true));
pub const UPDATES: &str = "updates";

/// The portrait, and the least room for that and the fields beside each other.
const FACE: [f32; 2] = [170.0, 255.0];
const BESIDE: f32 = 520.0;

pub fn cut() -> Cut {
    Cut::of(FACE, 15.0)
}

impl App {
    /// Adds an update for today, at the top where the newest is.
    fn add_update(&mut self, tx: &mut Tx) {
        let label = self.dates.borrow().stamp();
        self.recraft(Edit::AddUpdate(Update { label, text: String::new() }));
        if let Some((id, _)) = self.studio.work.as_ref().and_then(|work| work.updates().first()) {
            tx.focus_when_shown(Spot::Update(*id).key(), false);
        }
    }

    fn drop_update(&mut self, id: u32) {
        if self.sure_to_craft(Armed::Update(id)) {
            self.recraft(Edit::DropUpdate(id));
        }
    }

    fn move_update(&mut self, moved: &SortableMove) {
        let Some(work) = &self.studio.work else { return };
        let ids = work.updates().iter().map(|(id, _)| *id).collect();
        if let Some(ids) = carried(ids, moved) {
            self.recraft(Edit::OrderUpdates(ids));
        }
    }
}

/// These in their new order, once one of them was carried somewhere else.
pub fn carried(mut ids: Vec<u32>, moved: &SortableMove) -> Option<Vec<u32>> {
    let from = ids.iter().position(|id| id.to_string() == moved.item_id)?;
    let id = ids.remove(from);
    ids.insert(moved.to_index.min(ids.len()), id);
    Some(ids)
}

pub fn identity(app: &App, open: &Crafted, width: f32) -> Vec<El> {
    let theme = &app.look.theme;
    let line = |key: &'static str, label: &'static str, hint| {
        labelled(label, None, field::line(app, Spot::Text(key), label, hint), theme).grow(1.0).flex_basis(0.0)
    };
    let both = row().w_full().gap(14.0).child(line("creator", "Creator", "Who made it")).child(line(
        "character_version",
        "Version",
        "1.0",
    ));
    let cabinet = &app.view.cabinet.folders;
    let mut folders: Vec<&str> = cabinet.iter().map(String::as_str).chain([&*open.folder]).collect();
    folders.retain(|folder| !folder.is_empty());
    folders.sort_by_cached_key(|folder| (Alphabetical::of(folder), *folder));
    folders.dedup();
    let folders = std::iter::once("").chain(folders).map(|folder| {
        let label = if folder.is_empty() { "Top level" } else { folder };
        let goes = folder.to_owned();
        desk::folder_chip(label, *folder == *open.folder, theme)
            .key(format!("folder {folder}"))
            .label(label.to_owned())
            .on_press(move |app: &mut App, _: &mut Tx| app.send(Command::Studio(Craft::Place(goes.clone()))))
    });
    let folders = row().w_full().flex_wrap().gap(4.0).children(folders.collect::<Vec<_>>());
    let fields = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(16.0)
        .child(labelled("Name", None, field::name(app), theme))
        .child(both)
        .child(labelled("Folder", None, folders, theme));
    let whole = if width >= BESIDE { row().items_start().gap(26.0) } else { col().gap(22.0) };
    vec![whole.key("identity").w_full().child(portrait(app, open)).child(fields)]
}

/// Their picture, which can be another one.
fn portrait(app: &App, open: &Crafted) -> El {
    let theme = &app.look.theme;
    let place = el().size(FACE[0], FACE[1]).radius(16.0);
    let picture = app.person(&open.card).and_then(|person| app.picture(person, cut()));
    let place = match picture {
        Some(picture) => place.pixels_fit(&picture, SurfaceFit::Fill),
        None => place.fill(theme.raised),
    };
    let label = "Replace the portrait";
    let replace = row()
        .pin(Some(8.0), None, Some(8.0), Some(8.0))
        .h(30.0)
        .center()
        .gap(6.0)
        .radius(15.0)
        .fill(oklcha(0.0, 0.0, 0.0, 0.7))
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
        .inert()
        .child(icon(&icons::UPLOAD, icons::TINY, rune::Color::WHITE))
        .child(text("Replace").font(body(12.0, 400.0)).color(rune::Color::WHITE).nowrap());
    place
        .key("portrait")
        .hover_group()
        .cursor(Cursor::Pointer)
        .label_static(label)
        .on_press(|app: &mut App, tx: &mut Tx| app.pick_card_face(tx))
        .accepts_extensions(&PICTURES)
        .on_drop_files(|app: &mut App, files, _: &mut Tx| {
            if let Some(picture) = files.first() {
                app.give_card_face(picture.clone());
            }
        })
        .child(replace)
}

/// One of the card's texts under its name.
fn written(app: &App, open: &Crafted, key: &'static str, label: &'static str, way: Way) -> El {
    let hint = match key {
        "description" => "Who they are, and what anybody would notice first",
        "creator_notes" => "For whoever finds this card. No model reads it",
        _ => "",
    };
    let tokens = (key != "creator_notes").then(|| open.cost.texts.get(key).copied().unwrap_or(0));
    labelled(label, tokens, writes(app, Spot::Text(key), label, way, hint), &app.look.theme)
}

pub fn definition(app: &App, open: &Crafted) -> Vec<El> {
    let first = written(app, open, "description", "Description", Way::Prose).key("text description");
    let others = [("personality", "Personality"), ("scenario", "Scenario")];
    let others = folding(app, &others, |key, label| written(app, open, key, label, Way::Prose));
    std::iter::once(first).chain(others).collect()
}

pub fn prompts(app: &App, open: &Crafted) -> Vec<El> {
    let all = [("system_prompt", "System prompt"), ("post_history_instructions", "Post-history instructions")];
    folding(app, &all, |key, label| written(app, open, key, label, Way::Notes))
}

pub fn metadata(app: &App, open: &Crafted, work: &Work) -> Vec<El> {
    let theme = &app.look.theme;
    let tags = labelled("Tags", None, field::words(app, "tags", "Add a tag", "Add a tag"), theme).key("tags");
    let notes = written(app, open, "creator_notes", "Creator notes", Way::Notes).key("notes");
    let rest = folding(app, &[("nickname", "Nickname"), ("source", "Source")], |key, label| {
        let field = if key == "source" {
            field::words(app, "source", "Add a source", "A link or where it came from")
        } else {
            field::line(app, Spot::Text("nickname"), label, "What {{char}} becomes when it is set")
        };
        labelled(label, None, field, theme)
    });
    [tags, notes, updates(app, work)].into_iter().chain(rest).collect()
}

/// The card's changelog, the newest at the top. It is for people, and no model reads it.
fn updates(app: &App, work: &Work) -> El {
    let theme = &app.look.theme;
    let add = row()
        .key("add an update")
        .h(28.0)
        .items_center()
        .gap(6.0)
        .px(12.0)
        .radius(14.0)
        .fill(theme.accent_soft)
        .border(1.0, theme.accent_line)
        .hover_group()
        .hover_border(theme.accent)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("Add update")
        .on_press(|app: &mut App, tx: &mut Tx| app.add_update(tx))
        .child(icon(&icons::PLUS, icons::TINY, theme.soft).group_color(theme.text))
        .child(text("Add update").font(body(12.5, 400.0)).color(theme.soft).group_color(theme.text).nowrap());
    let top = row().w_full().items_center().gap(10.0).child(head("Updates", None, theme).grow(1.0)).child(add);
    let whole = col().key("updates of the card").w_full().gap(8.0).child(top);
    let all = work.updates();
    if all.is_empty() {
        return whole;
    }
    let items = all.iter().enumerate().map(|(n, (id, _))| {
        let (id, last) = (*id, n + 1 == all.len());
        let rows = Rc::new(update(app, id, n, theme));
        let (accent, theme) = (theme.accent, theme.clone());
        SortableItem::with_handle(id.to_string(), format!("Update {}", n + 1), move |handle| {
            let grip = grip(format!("Move update {}", n + 1), 30.0, &theme);
            let [label, remove, words] = std::array::from_fn(|at| rows[at].clone());
            let top = row().w_full().items_center().gap(8.0);
            let top = top.child(handle.bind(grip).focus_ring(2.0, 2.0, accent)).child(label).child(remove);
            let whole = col().w_full().gap(8.0).py(10.0).hover_group().child(top).child(words);
            if last { whole } else { whole.border_sides([0.0, 0.0, 1.0, 0.0], theme.line) }
        })
    });
    let list = SortableList::new(UPDATES)
        .label("Updates")
        .items(items)
        .scroll_viewport_key(bench::page(Section::Metadata))
        .clamp_drag_to_viewport(true)
        .lift_style(SortableLiftStyle::flat_with(1.0))
        .state(&app.studio.sorting[1], |app: &mut App| &mut app.studio.sorting[1])
        .on_move_tx(|app: &mut App, moved: SortableMove, _: &mut Tx| app.move_update(&moved))
        .build(&KIT);
    whole.child(list)
}

/// Its label, the way to be rid of it, and what it says.
fn update(app: &App, id: u32, n: usize, theme: &Theme) -> [El; 3] {
    let nothing = TextEdit::default();
    let font = TextStyle { line_height: 19.5, ..body(13.0, 400.0) };
    let spot = Spot::Label(id);
    let edit = app.studio.fields.get(&spot).unwrap_or(&nothing);
    let hint = "Label — a date, a version, or a title";
    let label = field::short(edit, spot, font, [30.0, 10.0, 8.0], hint, theme)
        .grow(1.0)
        .label(format!("Update {} label", n + 1))
        .on_input_change(move |app: &mut App, _: &mut Tx| app.typed_on_card(spot))
        .on_submit(move |_: &mut App, tx: &mut Tx| tx.focus(Spot::Update(id).key(), false));
    let armed = app.is_armed_craft(&Armed::Update(id));
    let remove = small(Some(&icons::TRASH), if armed { "Click again to remove" } else { "Remove" }, armed, theme);
    let remove = disarms(remove.key(format!("remove update {id}")), App::disarm_craft)
        .on_press(move |app: &mut App, _: &mut Tx| app.drop_update(id));
    let words = writes(app, Spot::Update(id), format!("Update {}", n + 1), Way::Notes, "What changed");
    [label, remove, words]
}

/// What something in a list is held by.
pub fn grip(label: String, tall: f32, theme: &Theme) -> El {
    el().w(14.0)
        .h(tall)
        .center()
        .cursor(Cursor::Grab)
        .role("button")
        .label(label)
        .child(icon(&icons::GRIP, 14.0, theme.faint).group_opacity(0.35, 1.0).group_motion(QUICK, QUICK))
}
