//! Somebody's page: their picture, name and description, their colours, and where they go in a
//! prompt.

use rune::{
    Anim, Color, Cursor, El, FileDialogOptions, Icon, TextEdit, TextStyle, Tx, col, el, oklcha, row, text, text_input,
};
use wackchatter_engine::{Recast, Somebody};
use wackchatter_library::PICTURES;
use wackchatter_story::prompt::{PersonaPlace, Role};

use super::list::said;
use super::roster::versions;
use super::{Armed, Page, readable, version};
use crate::app::App;
use crate::choice::{Choices, deep, opens, word};
use crate::colors;
use crate::controls::{self, QUICK, back, heading, hint, refill, solid};
use crate::faces::tile;
use crate::icons::{self, icon};
use crate::island::Notice;
use crate::island::count;
use crate::spelling::spelled;
use crate::theme::{Theme, body, display, mono};

pub const NAME: &str = "persona name";
pub const LABEL: &str = "persona label";
const DESCRIPTION: &str = "persona description";
const BOOK: &str = "persona lorebook";

const ROLES: [Role; 3] = [Role::System, Role::User, Role::Assistant];
/// Where a description can go, as the end of "Sent …".
const PLACES: [&str; 5] = [
    "in the prompt, at the persona marker",
    "above the Author’s Note",
    "below the Author’s Note",
    "into the chat",
    "nowhere",
];

/// What is in the fields.
pub struct Editor {
    id: String,
    name: TextEdit,
    label: TextEdit,
    description: TextEdit,
    /// Somebody is in the name's field. It may be empty for as long as they are.
    naming: bool,
}

impl Editor {
    pub fn new(one: &Somebody) -> Self {
        // Both are something else in a moment, for somebody who was just made.
        let typed_over = |words: &str| {
            let mut edit = TextEdit::new(words);
            edit.set_selection(0, words.len());
            edit
        };
        Self {
            id: one.id.to_string(),
            name: typed_over(&one.who.name),
            label: typed_over(one.label.as_deref().unwrap_or_default()),
            description: TextEdit::new(&*one.description),
            naming: false,
        }
    }

    /// Has the fields say what the persona does. Spaces are on their way to another word.
    pub fn follow(&mut self, one: &Somebody) {
        if self.id != *one.id {
            *self = Self::new(one);
        }
        let name = self.name.text.trim();
        if name != one.who.name.trim() && !(self.naming && name.is_empty()) {
            refill(&mut self.name, one.who.name.as_str());
        }
        let label = one.label.as_deref().unwrap_or_default();
        if self.label.text.trim() != label {
            refill(&mut self.label, label);
        }
        let nothing = self.description.text.trim().is_empty() && one.description.is_empty();
        if *self.description.text != *one.description && !nothing {
            refill(&mut self.description, &*one.description);
        }
    }
}

impl App {
    fn change_persona(&mut self, what: impl FnOnce(&Editor) -> Option<Recast>) {
        let Some(editor) = &self.personas.editor else { return };
        let id = editor.id.clone();
        if let Some(what) = what(editor) {
            self.recast(&id, what);
        }
    }

    fn pick_face(&mut self, tx: &mut Tx) {
        let Some(id) = self.personas.editor.as_ref().map(|editor| editor.id.clone()) else { return };
        let pictures = PICTURES.map(str::to_owned);
        let filters = vec![("Pictures".into(), pictures.into())];
        let options = FileDialogOptions { title: "Pick a picture".into(), filters, ..FileDialogOptions::default() };
        tx.open_file(options, move |app: &mut App, picked, tx| match picked {
            Ok(Some(path)) => app.recast(&id, Recast::Face(path)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }
}

fn disarms(button: El) -> El {
    controls::disarms(button, |app| app.personas.armed = None)
}

pub fn view(app: &App, page: El) -> El {
    let theme = &app.look.theme;
    let back = back("All personas", theme, App::list_personas);
    let page = page.child(back);
    let (Some(one), Some(editor)) = (app.edited(), &app.personas.editor) else {
        return page.child(hint("This persona is no longer in your library.", theme));
    };
    page.child(identity(app, one, editor))
        .child(part(heading("Description", None, theme)).children(description(app, one, editor)))
        .child(part(heading("Colour", None, theme)).children(colors::view(app)))
        .child(part(heading("In the prompt", None, theme)).child(place(app, one)))
        .child(part(heading("Lorebook", None, theme)).children(book(app, one)))
        .child(part(heading("Variants", None, theme)).children(others(app, one)))
        .child(end(app, one))
}

/// What belongs together, under its name.
fn part(heading: El) -> El {
    col().w_full().min_w(0.0).gap(10.0).child(heading)
}

/// A field without a line until somebody writes in it.
fn field(edit: &TextEdit, key: &'static str, font: TextStyle, theme: &Theme) -> El {
    text_input(edit, font)
        .key(key)
        .min_w(0.0)
        .radius(10.0)
        .fill(theme.raised)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .color(theme.text)
        .caret(theme.text, theme.selection)
}

/// The picture, the name, and whether this is who you are.
fn identity(app: &App, one: &Somebody, editor: &Editor) -> El {
    let theme = &app.look.theme;
    let (words, about) = match one.who.portrait {
        Some(_) => ("Replace", "Replace the picture"),
        None => ("Upload", "Add a picture"),
    };
    let shade = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .radius(22.0)
        .fill(oklcha(0.1, 0.01, theme.character.hue, 0.6))
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
        .child(text(words).font(body(11.5, 400.0)).color(theme.text));
    let face = tile(theme, &one.who, 84.0, 22.0, 36.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label_static(about)
        .help(about)
        .on_press(|app: &mut App, tx: &mut Tx| app.pick_face(tx))
        .key("portrait")
        .accepts_extensions(&PICTURES)
        .on_drop_files(|app: &mut App, files, _: &mut Tx| {
            app.change_persona(|_| Some(Recast::Face(files.first()?.clone())))
        })
        .child(shade);

    let name = field(&editor.name, NAME, TextStyle { line_height: 28.0, ..display(19.0, 700.0) }, theme)
        .single_line()
        .w_full()
        .h(40.0)
        .px(12.0)
        .py(6.0)
        .label_static("Name")
        .help("What {{user}} becomes, and the name on your messages")
        .on_edit_opt(|app: &mut App| app.personas.editor.as_mut().map(|editor| &mut editor.name))
        .on_input_change(|app: &mut App, _: &mut Tx| {
            app.change_persona(|editor| {
                let name = editor.name.text.trim();
                (!name.is_empty()).then(|| Recast::Name(name.to_owned()))
            });
        })
        .on_submit(|_: &mut App, tx: &mut Tx| tx.focus(DESCRIPTION, false))
        .on_focus_change(|app: &mut App, on, _: &mut Tx| {
            if let Some(editor) = &mut app.personas.editor {
                editor.naming = on;
            }
            if !on {
                app.tend_personas();
            }
        });
    let label = one.base.is_some().then(|| {
        field(&editor.label, LABEL, body(13.0, 400.0), theme)
            .single_line()
            .grow(1.0)
            .h(32.0)
            .px(12.0)
            .py(6.0)
            .placeholder("Variant label", theme.faint)
            .label_static("Variant label")
            .help("How lists tell this variant apart. Never sent to the model.")
            .on_edit_opt(|app: &mut App| app.personas.editor.as_mut().map(|editor| &mut editor.label))
            .on_input_change(|app: &mut App, _: &mut Tx| {
                app.change_persona(|editor| Some(Recast::Label(editor.label.text.trim().to_owned())));
            })
            .on_submit(|_: &mut App, tx: &mut Tx| tx.focus(DESCRIPTION, false))
    });
    let id = one.id.to_string();
    let state = if app.you() == Some(&*one.id) {
        text("Writing as this").key("in use").font(body(12.5, 400.0)).color(theme.accent).nowrap()
    } else {
        solid("Write as this", theme.accent, theme.accent_ink)
            .key("write as this")
            .on_press(move |app: &mut App, _: &mut Tx| app.play_as(Some(id.clone())))
    };
    let under = row().w_full().items_center().gap(8.0).children(label).child(state);
    let fields = col().grow(1.0).min_w(0.0).gap(8.0).child(name).child(under);
    row().w_full().items_center().gap(14.0).child(face).child(fields)
}

fn description(app: &App, one: &Somebody, editor: &Editor) -> [El; 2] {
    let theme = &app.look.theme;
    let field = field(&editor.description, DESCRIPTION, TextStyle { line_height: 22.4, ..body(14.0, 400.0) }, theme)
        .w_full()
        .min_h(170.0)
        .px(14.0)
        .py(12.0)
        .radius(13.0)
        .wrap_anywhere()
        .placeholder("Who you are in the story.", theme.faint)
        .label_static("Description");
    let typed = |app: &mut App, _: &mut Tx| {
        app.change_persona(|editor| Some(Recast::Describe(editor.description.text.clone())));
    };
    let field = spelled(
        field,
        app,
        DESCRIPTION,
        &editor.description,
        |app| app.personas.editor.as_mut().map(|editor| &mut editor.description),
        typed,
    );
    let small = TextStyle { line_height: 15.0, ..mono(10.0) };
    let becomes = row().min_w(0.0).shrink().child(text("{{user}}").font(small).color(theme.soft).nowrap()).child(
        text(format!(" becomes {}", one.who.name)).font(small).color(theme.faint).truncate().shrink().min_w(0.0),
    );
    let tokens = text(count(one.tokens, "token")).font(small).color(theme.faint).nowrap();
    [field, row().w_full().justify_between().gap(12.0).child(becomes).child(tokens)]
}

/// Where the description goes, in a sentence whose words can be changed.
fn place(app: &App, one: &Somebody) -> El {
    const SIZE: f32 = 14.5;
    let theme = &app.look.theme;
    let say = |words: &'static str| {
        text(words).font(TextStyle { line_height: 2.1 * SIZE, ..body(SIZE, 400.0) }).color(theme.soft)
    };
    // What stands behind a word stays with it.
    let ends = |key: &'static str, word: El, end: &'static str| {
        row().key(key).items_center().mr(4.0).child(word).child(say(end).nowrap())
    };
    let change = |app: &mut App, place: PersonaPlace| app.change_persona(|_| Some(Recast::Place(place)));
    let (depth, role) = one.deep;
    let at = match one.place {
        PersonaPlace::Prompt => 0,
        PersonaPlace::NoteTop => 1,
        PersonaPlace::NoteBottom => 2,
        PersonaPlace::Depth(..) => 3,
        PersonaPlace::Nowhere => 4,
    };
    let place = word("persona place", "Where the description goes", PLACES[at].into(), SIZE, app, move |_| {
        Choices::new(PLACES, Some(at), move |app, n, _| {
            let place = [
                PersonaPlace::Prompt,
                PersonaPlace::NoteTop,
                PersonaPlace::NoteBottom,
                PersonaPlace::Depth(depth, role),
                PersonaPlace::Nowhere,
            ];
            change(app, place[n]);
        })
    });
    let line = row().w_full().flex_wrap().items_center().child(say("Sent").nowrap().mr(4.0));
    match one.place {
        PersonaPlace::Depth(depth, role) => {
            let whose = word("persona role", "Role", said(role).into(), SIZE, app, move |_| {
                let chosen = ROLES.iter().position(|one| *one == role);
                Choices::new(ROLES.map(said), chosen, move |app, n, _| {
                    change(app, PersonaPlace::Depth(depth, ROLES[n]));
                })
            });
            let depth = depth.max(0).unsigned_abs();
            let deep = word("persona depth", "Depth", deep(depth), SIZE, app, move |_| {
                // Somebody may have gone deeper by hand than anybody is offered to.
                let depths = (0..=20).chain((depth > 20).then_some(depth)).collect::<Vec<u64>>();
                let chosen = depths.iter().position(|one| *one == depth);
                Choices::new(depths.clone().into_iter().map(deep), chosen, move |app, n, _| {
                    change(app, PersonaPlace::Depth(i64::try_from(depths[n]).unwrap_or(i64::MAX), role));
                })
            });
            line.child(place)
                .child(say("as a").nowrap().mx(4.0))
                .child(whose)
                .child(say("message,").nowrap().mx(4.0))
                .child(ends("how deep", deep, "."))
        }
        PersonaPlace::Nowhere => {
            line.child(ends("where", place, ".")).child(say("Only {{persona}} reads it.").wrap().shrink().min_w(0.0))
        }
        _ => line.child(ends("where", place, ".")),
    }
}

/// The lorebook that is on with them.
fn book(app: &App, one: &Somebody) -> [El; 2] {
    let theme = &app.look.theme;
    let books = &app.view.desk.books;
    let missing = one.book.as_ref().filter(|book| !books.iter().any(|one| **one == ***book));
    let shown = match (&one.book, missing) {
        (_, Some(book)) => format!("Missing: {book}"),
        (Some(book), None) => book.to_string(),
        (None, None) => "None".into(),
    };
    let open = app.is_choosing(BOOK);
    let chevron = icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.faint);
    let field = row()
        .w_full()
        .h(40.0)
        .items_center()
        .gap(8.0)
        .px(13.0)
        .radius(10.0)
        .fill(theme.raised)
        .border(1.0, if open { theme.accent_line } else { Color::TRANSPARENT })
        .child(text(shown.as_str()).font(body(15.0, 400.0)).color(theme.text).truncate().grow(1.0).min_w(0.0))
        .child(chevron.rotate(if open { std::f32::consts::PI } else { 0.0 }).rotate_motion(QUICK));
    let missed = missing.map(|book| book.to_string());
    let now = one.book.as_ref().map(ToString::to_string);
    let field = opens(field, BOOK, "Persona lorebook", &shown, app, move |app| {
        let books: Vec<Option<String>> = std::iter::once(None)
            .chain(app.view.desk.books.iter().cloned().map(Some))
            .chain(missed.clone().map(Some))
            .collect();
        let names = books.iter().map(|book| match book {
            None => "None".to_owned(),
            Some(book) if Some(book) == missed.as_ref() => format!("Missing: {book}"),
            Some(book) => book.clone(),
        });
        let names: Vec<String> = names.collect();
        let chosen = books.iter().position(|book| *book == now);
        Choices::new(names, chosen, move |app, n, _| {
            let book = books[n].clone();
            app.change_persona(|_| Some(Recast::Book(book)));
        })
    });
    let about = match missing {
        Some(_) => "That lorebook is gone. Replies carry on without it.",
        None => "Loaded ahead of character and global lore whenever this persona is in use.",
    };
    [field, hint(about, theme)]
}

/// The same person in other settings.
fn others(app: &App, one: &Somebody) -> Vec<El> {
    let theme = &app.look.theme;
    let personas = &app.view.desk.personas;
    let base = one.base.as_deref().unwrap_or(&one.id);
    let versions = versions(personas, base);
    let list = if versions.is_empty() {
        let words = "The same you in another setting: a variant keeps the name and changes the rest.";
        hint(words, theme).key("no variants")
    } else {
        let all = personas.iter().find(|one| *one.id == *base).into_iter().chain(versions);
        let rows = all.map(|other| row_of(other, other.id == one.id, theme));
        col().key("variants").w_full().gap(2.0).children(rows)
    };
    let of = base.to_owned();
    let add = ghost(Some(&icons::PLUS), "Add a variant", false, theme)
        .key("add a variant")
        .on_press(move |app: &mut App, tx: &mut Tx| app.vary_persona(&of, tx));
    let alone = one.base.is_some().then(|| {
        let armed = app.personas.armed == Some(Armed::Unlink);
        let label = if armed { "Click again to unlink" } else { "Make it its own persona" };
        disarms(ghost(None, label, armed, theme))
            .key("unlink")
            .help("This variant becomes a persona of its own")
            .on_press(|app: &mut App, _: &mut Tx| {
                if app.certain(Armed::Unlink) {
                    app.change_persona(|_| Some(Recast::Unlink));
                }
            })
    });
    let buttons = row().w_full().flex_wrap().gap(8.0).child(add).children(alone);
    vec![list, buttons]
}

fn row_of(one: &Somebody, here: bool, theme: &Theme) -> El {
    let id = one.id.to_string();
    let about = readable(one, 300);
    let about = if about.is_empty() { "No description".to_owned() } else { about };
    let here_ =
        here.then(|| text("EDITING").font(TextStyle { tracking: 0.57, ..mono(9.5) }).color(theme.accent).nowrap());
    let row = row()
        .key(format!("variant {id}"))
        .w_full()
        .min_w(0.0)
        .items_center()
        .gap(10.0)
        .px(8.0)
        .py(6.0)
        .radius(12.0)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .checked(here)
        .label(format!("Edit {}", version(one)))
        .help(format!("Edit {}", one.title()))
        .on_press(move |app: &mut App, _: &mut Tx| app.show_personas(Page::One(id.clone())))
        .child(tile(theme, &one.who, 30.0, 15.0, 13.0))
        .child(text(version(one)).font(body(13.5, 550.0)).color(theme.text).nowrap())
        .child(text(about).font(body(12.0, 400.0)).color(theme.faint).truncate().grow(1.0).min_w(0.0))
        .children(here_);
    if here { row.fill(theme.raised) } else { row.hover_fill(theme.hover) }
}

/// A pill with only a line around it, which turns red when another press does it.
fn ghost(sign: Option<&'static Icon>, label: &'static str, armed: bool, theme: &Theme) -> El {
    let (ink, over) = if armed { (theme.danger, theme.danger) } else { (theme.muted, theme.text) };
    row()
        .h(32.0)
        .items_center()
        .gap(7.0)
        .px(12.0)
        .radius(16.0)
        .border(1.0, if armed { theme.danger_line } else { theme.line })
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .children(sign.map(|sign| icon(sign, icons::TINY, ink).group_color(over)))
        .child(text(label).font(body(13.0, 400.0)).color(ink).group_color(over).nowrap())
}

/// The way to be rid of them.
fn end(app: &App, one: &Somebody) -> El {
    let theme = &app.look.theme;
    let armed = app.personas.armed == Some(Armed::Remove);
    let versions = versions(&app.view.desk.personas, &one.id).len();
    let label = if armed { "Click again to delete" } else { "Delete persona" };
    let delete = disarms(ghost(Some(&icons::TRASH), label, armed, theme)).key("delete the persona").on_press(
        |app: &mut App, tx: &mut Tx| {
            if app.certain(Armed::Remove) {
                app.change_persona(|_| Some(Recast::Remove));
                app.list_personas(tx);
            }
        },
    );
    let delete = match versions {
        1.. if armed => {
            let become_ = if versions == 1 { "becomes a persona" } else { "become personas" };
            delete.help(format!("Its {} {become_} of their own", count(versions, "variant")))
        }
        _ => delete,
    };
    let line = el().w_full().h(1.0).fill(theme.line);
    col().w_full().gap(10.0).child(line).child(row().child(delete))
}
