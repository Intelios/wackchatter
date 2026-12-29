//! How the app looks behind a story: how replies arrive, what hangs behind them and what moves over
//! that, and the colour of speech.

use std::sync::Arc;

use rune::{
    Anim, Color, Cursor, Curve, El, FileDialogOptions, Shadow, Shape, Span, SurfaceFit, TextStyle, Tx, col, el, oklcha,
    rich, row, text,
};
use wackchatter_engine::{Command, Cut, Effect, Hang, Hung};
use wackchatter_library::PICTURES;

use super::{Place, group, hint, lede};
use crate::app::App;
use crate::backdrop;
use crate::controls::{QUICK, disarms, few, quiet, range, setting, small_switch, words};
use crate::icons::{self, icon};
use crate::island::Notice;
use crate::margin::Tool;
use crate::theme::{GLIDE, SETTLE, body};

/// How things step back while somebody holds a slider, and come forward again.
const STEPS_BACK: Curve = Curve::tween(0.3, SETTLE);
/// How many tiles there are beside each other, and what is left between them.
const ACROSS: usize = 4;
const APART: f32 = 6.0;
const ROUND: f32 = 11.0;
/// How high the tile of a background and that of an effect are.
const PICTURE: f32 = 58.0;
const EFFECT: f32 = 54.0;

/// What is seen of a background on its tile.
pub fn background_cut() -> Cut {
    Cut::of([91.0, PICTURE], 50.0)
}

/// What somebody is doing in this chapter.
#[derive(Default)]
pub struct Look {
    /// The slider that is held. Everything else in the margin steps back, so that the chat shows
    /// what it does.
    held: Option<&'static str>,
    /// The background under the pointer.
    over: Option<Arc<str>>,
    /// The one another press throws away.
    sure: Option<Arc<str>>,
}

impl App {
    /// Something in the margin that steps back while somebody holds a slider.
    pub fn steps_aside(&self, part: El) -> El {
        let shows = if self.settings.look.held.is_some() { 0.0 } else { 1.0 };
        part.opacity(shows).opacity_motion(STEPS_BACK)
    }

    #[cfg(test)]
    pub fn is_held(&self) -> bool {
        self.settings.look.held.is_some()
    }

    fn slide_look(&mut self, slider: &'static str, place: &str, value: f64, held: bool) {
        self.settings.look.held = held.then_some(slider);
        self.set_to(place, value);
    }

    fn hang(&self, what: Hang) {
        self.send(Command::Gallery(what));
    }

    fn add_backgrounds(&mut self, tx: &mut Tx) {
        let kinds = PICTURES.map(str::to_owned).to_vec();
        let options = FileDialogOptions {
            title: "Add backgrounds".into(),
            filters: vec![("Pictures".into(), kinds)],
            ..FileDialogOptions::default()
        };
        tx.open_files(options, |app: &mut App, picked, tx| match picked {
            Ok(Some(pictures)) => app.hang(Hang::Add(pictures)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn import_backgrounds(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Where is your SillyTavern?".into(), ..FileDialogOptions::default() };
        tx.open_folder(options, |app: &mut App, picked, tx| match picked {
            Ok(Some(folder)) => app.hang(Hang::Import(folder)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let about = "How the app looks behind your story. Drag a slider and the margin steps aside.";
    let parts = [lede(about, theme), streaming(app), backgrounds(app), softening(app), effects(app), speech(app)];
    col().w_full().gap(20.0).children(parts.into_iter().enumerate().map(|(n, part)| {
        // The one with the sliders does it by itself, but for the one that is held.
        if n == 3 { part } else { app.steps_aside(part) }
    }))
}

fn streaming(app: &App) -> El {
    let theme = &app.look.theme;
    let on = app.view.desk.reveals;
    let about = if on {
        "On: replies appear word by word as they’re written"
    } else {
        "Off: replies appear whole when finished. The island still counts words and time"
    };
    let switch = small_switch(on, theme).label_static("Streaming").on_press(move |app: &mut App, _: &mut Tx| {
        app.set_to("revealReplies", if on { "finished" } else { "written" });
    });
    let cannot = *app.view.bench.draft.get("stream_openai") == false;
    let cannot = cannot.then(|| {
        let why = "This preset has “Endpoint can stream” turned off, so replies always arrive whole and the island \
                   can’t count words.";
        let open = words("Open the preset", body(12.0, 500.0), theme.accent)
            .on_press(|app: &mut App, tx: &mut Tx| app.open_tool(Some(Tool::Preset), tx));
        col().key("cannot stream").w_full().items_start().gap(4.0).child(hint(why, theme)).child(open)
    });
    group(app, Place::Streaming, "", None).child(setting("Streaming", about, switch, theme)).children(cannot)
}

fn backgrounds(app: &App) -> El {
    let theme = &app.look.theme;
    let gallery = &app.view.gallery;
    let all = Some(0.0);
    let none = tile(app, None, PICTURE)
        .border(1.0, theme.line)
        .label_static("No background")
        .checked(gallery.chosen.is_none())
        .on_press(|app: &mut App, _: &mut Tx| app.set_to("background", serde_json::Value::Null))
        .child(el().pin(all, all, all, all).clip_rounded(ROUND).shape_with(hatched(theme.raised)).inert())
        .child(named("None", theme.muted));
    let add = el()
        .key("add your own")
        .h(PICTURE)
        .center()
        .radius(ROUND)
        .border(1.0, theme.line_strong)
        .border_dash(3.0, 3.0)
        .hover_group()
        .hover_fill(theme.hover)
        .cursor(Cursor::Pointer)
        .label_static("Add your own")
        .help("Add your own")
        .on_press(|app: &mut App, tx: &mut Tx| app.add_backgrounds(tx))
        .child(icon(&icons::UPLOAD, icons::SMALL, theme.muted).group_color(theme.text));
    let tiles = std::iter::once(none).chain(gallery.pictures.iter().map(|hung| picture(app, hung))).chain([add]);
    let import = quiet(&icons::UPLOAD, "Import from SillyTavern", theme.muted, theme)
        .on_press(|app: &mut App, tx: &mut Tx| app.import_backgrounds(tx));
    let told = gallery.told.as_ref().map(|told| hint(&**told, theme).key("told"));
    let name = gallery.picture().map_or("None", |hung| &hung.name);
    group(app, Place::Background, "Background", Some(name.to_owned()))
        .child(tiles_of(tiles))
        .child(row().w_full().flex_wrap().items_center().gap(8.0).child(import).children(told))
}

/// Tiles beside and under each other, all as wide as the next one.
fn tiles_of(tiles: impl Iterator<Item = El>) -> El {
    let mut tiles = tiles.map(|tile| tile.grow(1.0).flex_basis(0.0).min_w(0.0)).peekable();
    let mut rows = Vec::new();
    while tiles.peek().is_some() {
        let mut line: Vec<El> = tiles.by_ref().take(ACROSS).collect();
        while line.len() < ACROSS {
            line.push(el().grow(1.0).flex_basis(0.0));
        }
        rows.push(row().key(format!("tiles {}", rows.len())).w_full().gap(APART).children(line));
    }
    col().w_full().gap(APART).children(rows)
}

/// Where one of them is shown. The one in use has a line around it.
fn tile(app: &App, hung: Option<&Hung>, tall: f32) -> El {
    let theme = &app.look.theme;
    let id = hung.map(|hung| Arc::clone(&hung.id));
    let over = app.settings.look.over.is_some() && app.settings.look.over == id;
    let tile = el()
        .h(tall)
        .radius(ROUND)
        .hover_group()
        .cursor(Cursor::Pointer)
        .offset(0.0, if over { -2.0 } else { 0.0 })
        .offset_motion(Anim::new(Curve::tween(0.25, GLIDE)));
    if app.view.gallery.chosen != id {
        return tile;
    }
    let lift = Shadow { y: 6.0, blur: 18.0, color: oklcha(0.0, 0.0, 0.0, 0.45), ..Shadow::default() };
    let around = Some(-2.0);
    let ring = el().pin(around, around, around, around).radius(ROUND + 2.0).border(2.0, theme.accent).inert();
    tile.box_shadow(lift).child(ring)
}

fn named(name: &str, ink: Color) -> El {
    let name = text(name.to_owned()).font(TextStyle { line_height: 15.75, ..body(10.5, 400.0) }).color(ink).truncate();
    name.pin(Some(6.0), None, Some(6.0), Some(5.0))
}

/// Lines from one side to the other, for what has nothing on it.
fn hatched(ink: Color) -> impl Fn([f32; 2], f32) -> Shape {
    move |[wide, tall], _| {
        /// How wide one of them is, along the side they begin at.
        const LINE: f32 = 6.0 * std::f32::consts::SQRT_2;
        let lines = (0..).map(|n| n as f32 * 2.0 * LINE).take_while(|from| *from < wide + tall);
        lines.fold(Shape::new(), |shape, from| {
            let to = from + LINE;
            shape.fill([[from, 0.0], [to, 0.0], [to - tall, tall], [from - tall, tall]], ink)
        })
    }
}

fn picture(app: &App, hung: &Hung) -> El {
    let theme = &app.look.theme;
    let here = app.view.gallery.chosen.as_ref() == Some(&hung.id);
    let cut = app.pictures.as_ref().and_then(|pictures| pictures.get(&hung.path, hung.changed, background_cut()));
    // The ones that don't hang there are a little darker, until the pointer is over them.
    let dims = |part: El| if here { part } else { part.group_opacity(0.8, 1.0).group_motion(QUICK, QUICK) };
    let cut = cut.map(|picture| {
        let place = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).clip_rounded(ROUND).inert();
        dims(place.pixels_fit(&picture, SurfaceFit::Fill))
    });
    // Something moves over it.
    let dot = hung.effect.map(|_| {
        let glow = Shadow { blur: 6.0, color: Color::WHITE, ..Shadow::default() };
        el().pin(None, Some(6.0), Some(6.0), None).w(6.0).h(6.0).radius(3.0).fill(Color::WHITE).box_shadow(glow).inert()
    });
    let (picked, over) = (Arc::clone(&hung.id), Arc::clone(&hung.id));
    let tile = tile(app, Some(hung), PICTURE)
        .key(hung.id.to_string())
        .fill(theme.raised)
        .label(hung.name.to_string())
        .help(hung.name.to_string())
        .checked(here)
        .on_hover_change(move |app: &mut App, here: bool, _: &mut Tx| {
            let look = &mut app.settings.look;
            if here {
                look.over = Some(Arc::clone(&over));
            } else if look.over.as_ref() == Some(&over) {
                look.over = None;
            }
        })
        .on_press(move |app: &mut App, _: &mut Tx| app.set_to("background", &*picked))
        .children(cut)
        .child(dims(named(&hung.name, Color::WHITE).text_shadow(0.0, 1.0, 4.0, Color::BLACK)))
        .children(dot);
    let Some(file) = hung.file() else { return tile };

    let sure = app.settings.look.sure.as_ref() == Some(&hung.id);
    let (file, id) = (file.to_owned(), Arc::clone(&hung.id));
    let delete = el()
        .key("delete")
        .pin(Some(4.0), Some(4.0), None, None)
        .w(22.0)
        .h(22.0)
        .center()
        .radius(7.0)
        .fill(if sure { theme.danger } else { oklcha(0.0, 0.0, 0.0, 0.55) })
        .cursor(Cursor::Pointer)
        .label(if sure { format!("Click again to delete {file}") } else { format!("Delete {file}") })
        .help(if sure { "Click again to delete" } else { "Delete" })
        .on_press(move |app: &mut App, _: &mut Tx| {
            let look = &mut app.settings.look;
            if look.sure.take().as_ref() == Some(&id) {
                app.hang(Hang::Remove(file.clone()));
            } else {
                look.sure = Some(Arc::clone(&id));
            }
        })
        .child(icon(&icons::TRASH, icons::TINY, Color::WHITE));
    let delete = if sure { delete } else { delete.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK) };
    tile.child(disarms(delete, |app| app.settings.look.sure = None))
}

/// How soft and how dark it is. While somebody holds one of the two, only that one is there.
fn softening(app: &App) -> El {
    let theme = &app.look.theme;
    let background = &app.view.background;
    let (blur, dim) = (f64::from(background.blur), f64::from(background.dim));
    let blur = range("Blur", blur, 0.0..=40.0, 1.0, format!("{blur:.0}px"), theme, |app, value, held| {
        app.slide_look("Blur", "backgroundBlur", value, held);
    });
    let shown = format!("{:.0}%", dim * 100.0);
    let dim = range("Dim", dim, 0.0..=1.0, 0.01, shown, theme, |app, value, held| {
        app.slide_look("Dim", "backgroundDim", value, held);
    });
    let one = |slider: El, name: &'static str, place: Place| {
        let held = app.settings.look.held == Some(name);
        let plate = el()
            .pin(Some(-8.0), Some(0.0), Some(-8.0), Some(0.0))
            .radius(14.0)
            .fill(oklcha(0.1, 0.02 * theme.character.chroma, theme.character.hue, 0.85))
            .box_shadow(Shadow { y: 8.0, blur: 30.0, color: oklcha(0.0, 0.0, 0.0, 0.5), ..Shadow::default() })
            .opacity(if held { 1.0 } else { 0.0 })
            .opacity_motion(Curve::tween(0.25, SETTLE))
            .inert();
        let whole = super::found(app, place).child(plate).child(slider);
        if held { whole } else { app.steps_aside(whole) }
    };
    col().w_full().gap(8.0).child(one(blur, "Blur", Place::Blur)).child(one(dim, "Dim", Place::Dim))
}

fn effects(app: &App) -> El {
    let theme = &app.look.theme;
    let gallery = &app.view.gallery;
    let hung = gallery.picture();
    let moves = |effect: Option<Effect>, name: &'static str| {
        let here = hung.is_some_and(|hung| hung.effect == effect);
        let ink = if here { theme.text } else { theme.muted };
        let sample = effect.filter(|_| gallery.moves && !app.still.get()).map(|effect| backdrop::sample(effect, ROUND));
        let line = if here { (1.5, theme.accent) } else { (1.0, theme.line) };
        let name_of = text(name).font(TextStyle { line_height: 16.5, ..body(11.0, 400.0) }).color(ink).truncate();
        let tile = el()
            .key(name)
            .h(EFFECT)
            .radius(ROUND)
            .fill(oklcha(0.16, 0.03 * theme.character.chroma, theme.character.hue, 1.0))
            .label_static(if effect.is_none() { "No effect" } else { name })
            .checked(here)
            .children(sample)
            .child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(ROUND).border(line.0, line.1).inert())
            .child(name_of.pin(Some(7.0), None, Some(7.0), Some(5.0)));
        if hung.is_none() {
            return tile.disabled(true).opacity(0.45);
        }
        tile.cursor(Cursor::Pointer).on_press(move |app: &mut App, _: &mut Tx| app.hang(Hang::Pair(effect)))
    };
    let all = std::iter::once((None, "None")).chain(Effect::ALL.map(|effect| (Some(effect), called(effect))));
    let on = gallery.moves;
    let switch = small_switch(on, theme)
        .label_static("Animated effects")
        .on_press(move |app: &mut App, _: &mut Tx| app.set_to("backgroundEffectEnabled", !on));
    let places = [("Behind", !gallery.in_front), ("In front", gallery.in_front)];
    let places = few("Where the effect is drawn", places, theme, |app, n, _| {
        app.set_to("backgroundEffectLayer", if n == 1 { "front" } else { "behind" });
    });
    let paused = "Paused while the window is hidden, and with reduced motion";
    let where_about = "Behind softens it under the chat; in front is busier";
    let aside = hung.map_or("pick a background first".to_owned(), |hung| format!("paired with {}", hung.name));
    group(app, Place::Effect, "Effect", Some(aside))
        .child(tiles_of(all.map(|(effect, name)| moves(effect, name))))
        .child(setting("Animated effects", paused, switch, theme))
        .child(setting("Where it’s drawn", where_about, places, theme))
}

const fn called(effect: Effect) -> &'static str {
    match effect {
        Effect::Rain => "Rain",
        Effect::Snow => "Snow",
        Effect::Leaves => "Leaves",
        Effect::Petals => "Petals",
        Effect::Dust => "Dust motes",
        Effect::Embers => "Embers",
        Effect::Fireflies => "Fireflies",
    }
}

fn speech(app: &App) -> El {
    /// Two people talking, and which of them says what.
    const TALK: [(&str, Option<bool>); 4] = [
        ("“Can we go to the tavern after?”", Some(true)),
        (" you ask. ", None),
        ("“Only if you’re buying,”", Some(false)),
        (" comes the answer.", None),
    ];
    let theme = &app.look.theme;
    let on = app.view.desk.coloured;
    let switch = small_switch(on, theme)
        .label_static("Colour quoted dialogue")
        .on_press(move |app: &mut App, _: &mut Tx| app.set_to("dialogueColors/enabled", !on));
    let mut said = String::new();
    let mut spans = Vec::new();
    for (words, yours) in TALK {
        if let Some(yours) = yours.filter(|_| on) {
            let ink = if yours { theme.me } else { theme.accent };
            spans.push(Span::new(said.len(), said.len() + words.len()).color(ink));
        }
        said.push_str(words);
    }
    let said = rich(said, spans).font(TextStyle { line_height: 20.15, ..body(13.0, 400.0) });
    let sample = el()
        .w_full()
        .px(12.0)
        .py(10.0)
        .radius(12.0)
        .fill(oklcha(0.5, 0.02 * theme.character.chroma, theme.character.hue, 0.08))
        .child(said.color(theme.soft).wrap().w_full());
    group(app, Place::Speech, "Dialogue colour", None)
        .child(setting("Colour quoted dialogue", "Each speaker in their own colour", switch, theme))
        .child(sample)
}
